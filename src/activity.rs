//! Activity by agent: who is doing what right now, from the runs in progress (engine::live_all). No tokens.
use crate::db::{self, Row, get_team, one, task};
use crate::{engine, team as T, util::*, work};
use std::collections::BTreeSet;

/// ponytail: Claude's usual context window; "[1m]" models get 1M. Read it from the API if that ever varies more
pub fn window(model: &str) -> i64 {
    if model.contains("[1m]") { 1_000_000 } else { 200_000 }
}

#[derive(Clone, Debug)]
pub struct Now {
    pub team: i64,
    pub agent: String,
    pub what: String,
    pub task_id: i64, // 0 = no task
    pub tokens: i64,
    pub ctx: i64,
    pub window: i64,
    pub model: String,
    pub since: f64,
}

/// (team, agent, what, task) for one run key, or None if it is not a team agent's run.
fn describe(k: &str) -> Option<(i64, String, String, i64)> {
    let lead = || "lead".to_string();
    if let Ok(id) = k.parse() {
        let t = task(id)?;
        let who = if t.s("owner").is_empty() { "?" } else { t.s("owner") };
        return Some((t.i("team_id"), who.into(), format!("Working on #{id}"), id));
    }
    let mut p = k.split('-');
    let (kind, id, more) = (p.next()?, p.next()?.parse::<i64>().ok()?, p.next().unwrap_or(""));
    match kind {
        "review" => {
            let t = task(id)?;
            let team = get_team(t.i("team_id"));
            let (check, what) = match more {
                "test" => ("test", "Testing"),
                "security" => ("security", "Security check of"),
                _ => ("review", "Reviewing"),
            };
            let who = work::reviewers(&team, t.s("owner")).into_iter().find(|(c, _)| *c == check).map(|(_, a)| a);
            let who = who.or_else(|| T::reviewer(team.s("path"))).unwrap_or("reviewer".into());
            Some((team.id(), who, format!("{what} #{id}"), id))
        }
        "signoff" | "auto" | "suggest" | "lessons" => {
            let what = match kind {
                "signoff" => "Signing off",
                "auto" => "Deciding on",
                "suggest" => "Suggesting for",
                _ => "Writing the run review of",
            };
            Some((task(id)?.i("team_id"), lead(), format!("{what} #{id}"), id))
        }
        "plan" => {
            let t = more.parse().unwrap_or(0);
            Some((id, lead(), if t != 0 { format!("Planning #{t}") } else { "Planning".into() }, t))
        }
        "chat" => {
            let c = one("SELECT * FROM chats WHERE id=?", [id])?;
            Some((c.i("team_id"), if c.s("kind") == "direct" { c.s("name").into() } else { lead() }, "Answering in chat".into(), 0))
        }
        "test" => Some((id, "tests".into(), "Running the team's tests".into(), 0)),
        "together" => Some((id, lead(), "Grouping tasks".into(), 0)),
        _ => None,
    }
}

/// Runs in progress, of one team or (0) all.
pub fn runs(team_id: i64) -> Vec<Now> {
    engine::live_all()
        .into_iter()
        .filter_map(|(k, i)| {
            let (t, agent, what, task_id) = describe(&k)?;
            (team_id == 0 || t == team_id).then(|| Now {
                team: t,
                agent,
                what,
                task_id,
                tokens: i.tokens,
                ctx: i.ctx,
                window: window(&i.model),
                model: i.model,
                since: i.since,
            })
        })
        .collect()
}

pub struct Who {
    pub name: String,
    pub description: String,
    pub runs: Vec<Now>,
    pub last: Option<Row>,
    pub today: i64,
}

/// Every agent of the team with its runs now, last task, and tokens today.
pub fn agents(team_id: i64) -> Vec<Who> {
    let (all, now) = (T::agents(get_team(team_id).s("path")), runs(team_id));
    let mut names = vec!["lead".to_string()];
    names.extend(all.iter().map(|a| a.name.clone()));
    let extra: BTreeSet<String> = now.iter().map(|r| r.agent.clone()).filter(|a| !names.contains(a)).collect();
    names.extend(extra);
    names
        .into_iter()
        .map(|n| Who {
            description: if n == "lead" {
                "Plans work, assigns it and signs it off".into()
            } else {
                all.iter().find(|a| a.name == n).map_or(String::new(), |a| a.description.clone())
            },
            runs: now.iter().filter(|r| r.agent == n).cloned().collect(),
            last: one("SELECT id, title, status, created FROM tasks WHERE team_id=? AND owner=? ORDER BY id DESC LIMIT 1", (team_id, &n)),
            today: db::num("SELECT COALESCE(SUM(tokens),0) FROM usage WHERE team_id=? AND agent=? AND ts>=?", (team_id, &n, midnight())),
            name: n,
        })
        .collect()
}
