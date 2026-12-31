//! Run review and team lessons: after a request finishes, a cheap model reviews how it went and suggests rules.
//! You decide each one: Apply (written into the agent's file or the team's CLAUDE.md, old file kept), Mark done, Dismiss.
use crate::db::{self, Row, get_task, get_team, q, set_task};
use crate::engine::{self, Run};
use crate::{team as T, util::*, work};
use serde_json::json;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

const HEAD: &str = "## Lessons learned";
pub const PENDING: &str = "…"; // tasks.run_review while the review is being written
pub const FAILED: &str = "failed"; // ... and after one that failed: only you start it again, or it would run for ever
static BUSY: LazyLock<Mutex<HashSet<i64>>> = LazyLock::new(Default::default);

/// What happened in a request, from the database only (no tokens).
fn facts(rid: i64) -> String {
    let t = get_task(rid);
    let fam: Vec<Row> = std::iter::once(t.clone()).chain(work::tree(rid, true).into_iter().map(|(_, k)| k)).collect();
    let ids: Vec<i64> = fam.iter().map(Row::id).collect();
    let m = db::marks(ids.len());
    let logs = q(&format!("SELECT task_id, ts, text FROM logs WHERE task_id IN ({m}) ORDER BY id"), db::ids(&ids));
    let by = q(&format!("SELECT COALESCE(NULLIF(phase,''),'other') p, SUM(tokens) t FROM usage WHERE task_id IN ({m}) GROUP BY p"), db::ids(&ids));
    let mins = logs.last().map_or(0, |l| ((l.f("ts") - logs[0].f("ts")) / 60.0) as i64);
    let by: Vec<String> = by.iter().map(|u| format!("{} {}", u.s("p"), u.i("t"))).collect();
    let dash = |s: &str| if s.is_empty() { "-".to_string() } else { s.to_string() };
    let mut out = vec![
        format!("Request #{rid}: {}", t.s("title")),
        format!("Description: {}", dash(head(t.s("description"), 800))),
        format!("Took {mins} min. Tokens by phase: {}", if by.is_empty() { "none".into() } else { by.join(", ") }),
        "Tasks:".into(),
    ];
    for k in &fam {
        let n = k.s("review_notes");
        let n = if n.is_empty() { String::new() } else { format!("; review notes: {}", head(n, 400)) };
        out.push(format!("- #{} {} [{}] {}; review rounds {}{n}", k.id(), k.s("owner"), k.s("status"), head(k.s("title"), 90), k.i("rounds")));
    }
    out.push(format!("Restarted because stuck: {} time(s).", logs.iter().filter(|l| l.s("text").contains("looked stuck")).count()));
    let log = logs.iter().map(|l| format!("#{} {}", l.i("task_id"), head(l.s("text"), 200))).collect::<Vec<_>>().join("\n");
    format!("{}\n\nActivity log (last part):\n{}\n\nFinal report:\n{}", out.join("\n"), tail(&log, 9000), dash(tail(t.s("output"), 2500)))
}

/// Write the review of a request (one small call) and store its suggested lessons.
pub fn review(rid: i64) {
    let team = get_team(get_task(rid).i("team_id"));
    let names = T::names(team.s("path"));
    set_task(rid, &[("run_review", PENDING)]);
    let r = engine::run(Run {
        cwd: team.s("path").into(),
        prompt: format!(
            "Review how this finished piece of work went, like a short retro. Be concrete and brief.\nTeam agents: {}. \"team\" means a rule \
             for everyone (the team's CLAUDE.md).\n\n{}\n\nAnswer with JSON only:\n{}\nAt most 3 lessons, only ones this run really shows; [] if \
             it went fine. Never a rule that weakens a safety or approval step.",
            names.join(", "),
            facts(rid),
            r#"{"well": ["at most 3 short points"], "problems": ["at most 3 short points: what went wrong or was slow, with the task id"],
 "lessons": [{"agent": "one of the agent names or team", "rule": "one imperative sentence the agent should follow next time",
 "why": "what happened here that shows it"}]}"#
        ),
        plan: true,
        model: crate::auto::HINT_MODEL.into(),
        key: format!("lessons-{rid}"),
        ..Default::default()
    });
    work::record(team.id(), "run review", &r, rid, "retro");
    let Some(got) = work::parse_json(&r.text).filter(|g| g.is_object() && r.error.is_empty()) else {
        return failed(rid, if r.error.is_empty() { "no answer" } else { &r.error });
    };
    for x in got["lessons"].as_array().into_iter().flatten().take(3) {
        let who = work::text(&x["agent"]);
        let who = if names.contains(&who) { &who } else { "team" };
        let (rule, why) = (work::text(&x["rule"]), work::text(&x["why"]));
        // one line: it becomes a line in an agent's file
        let rule = rule.split_whitespace().collect::<Vec<_>>().join(" ");
        if !rule.is_empty() {
            db::ex(
                "INSERT INTO lessons(team_id,task_id,agent,rule,why,status,created) VALUES(?,?,?,?,?,'new',?)",
                (team.id(), rid, who, head(&rule, 400), head(why.trim(), 400), now()),
            );
        }
    }
    let v = json!({"well": work::texts(&got["well"]), "problems": work::texts(&got["problems"])});
    set_task(rid, &[("run_review", &v.to_string())]);
    db::log("Run review written. Its suggested lessons are on this page and on the Team tab.", rid);
}

fn failed(rid: i64, why: &str) {
    // cut off by closing the Studio: that is no failure, the next start may do it
    let closing = engine::CLOSING.load(std::sync::atomic::Ordering::SeqCst);
    set_task(rid, &[("run_review", if closing { "" } else { FAILED })]);
    db::log(&format!("Run review failed: {why}"), rid);
}

pub fn start(rid: i64) {
    if !lock(&BUSY).insert(rid) {
        return;
    }
    set_task(rid, &[("run_review", PENDING)]); // the page shows 'writing' at once
    std::thread::spawn(move || {
        if let Err(e) = guarded(|| review(rid)) {
            let _ = guarded(|| failed(rid, &e));
        }
        lock(&BUSY).remove(&rid);
    });
}

/// Teams with automatic run reviews: review each request that finished after it was turned on, one at a time.
pub fn sweep() {
    if !lock(&BUSY).is_empty() {
        return;
    }
    let ended = |id: i64| db::one("SELECT MAX(ts) ts FROM logs WHERE task_id=?", [id]).map_or(0.0, |r| r.f("ts"));
    for team in q("SELECT * FROM teams WHERE run_review>0", []) {
        let hit = work::requests(team.id())
            .into_iter()
            .find(|r| r.s("run_review").is_empty() && ended(r.id()) > team.f("run_review") && work::rollup(r.id()).0 == "Done");
        if let Some(r) = hit {
            return start(r.id());
        }
    }
}

fn file(team: &Row, who: &str) -> Res<PathBuf> {
    if who == "team" {
        return Ok(Path::new(team.s("path")).join("CLAUDE.md"));
    }
    T::agents(team.s("path")).into_iter().find(|a| a.name == who).map(|a| a.file).ok_or_else(|| format!("{who} is no longer in the team."))
}

fn get(id: i64, status: &str, else_: &str) -> Res<Row> {
    db::one("SELECT * FROM lessons WHERE id=? AND status=?", (id, status)).ok_or_else(|| else_.into())
}

/// Add the rule to the agent's file (or CLAUDE.md) under 'Lessons learned'. The old file is kept to undo.
pub fn apply(id: i64) -> Res<String> {
    let ls = get(id, "new", "This lesson was already handled.")?;
    let team = get_team(ls.i("team_id"));
    let f = file(&team, ls.s("agent"))?;
    let old = if f.exists() { read(&f)? } else { String::new() };
    let keep = Path::new(team.s("path")).join(work::REMOVED).join("lessons").join(format!("{id}-{}", name_of(&f)));
    if f.exists() {
        write(&keep, "")?; // makes the folder
        std::fs::copy(&f, &keep).map_err(|e| e.to_string())?;
    }
    let line = format!("- {} (from request #{})", ls.s("rule"), ls.i("task_id"));
    let mark = format!("{HEAD}\n");
    let new = if old.contains(&mark) {
        old.replacen(&mark, &format!("{mark}{line}\n"), 1)
    } else {
        format!("{}{}{mark}{line}\n", old.trim_end_matches('\n'), if old.trim().is_empty() { "" } else { "\n\n" })
    };
    write(&f, &new)?;
    let kept = if old.is_empty() { String::new() } else { keep.to_string_lossy().into_owned() };
    db::ex("UPDATE lessons SET status='applied', backup=?, after=? WHERE id=?", (kept, new, id));
    Ok(format!("Added to {}. Undo puts the old file back.", name_of(&f)))
}

pub fn undo(id: i64) -> Res<String> {
    let ls = get(id, "applied", "Only an applied lesson can be undone.")?;
    let f = file(&get_team(ls.i("team_id")), ls.s("agent"))?;
    if f.exists() && read(&f)? != ls.s("after") {
        return Err(format!("{} was changed since. Remove the line by hand: {}", name_of(&f), head(ls.s("rule"), 80)));
    }
    if ls.s("backup").is_empty() {
        let _ = std::fs::remove_file(&f);
    } else {
        std::fs::copy(ls.s("backup"), &f).map_err(|e| e.to_string())?;
    }
    db::ex("UPDATE lessons SET status='new', backup='', after='' WHERE id=?", [id]);
    Ok(format!("{} is back as it was.", name_of(&f)))
}

pub fn mark(id: i64, status: &str) {
    if ["done", "dismissed", "new"].contains(&status) {
        db::ex("UPDATE lessons SET status=? WHERE id=? AND status!='applied'", (status, id));
    }
}

pub fn of_team(id: i64) -> Vec<Row> {
    q("SELECT * FROM lessons WHERE team_id=? ORDER BY id DESC", [id])
}

pub fn of_task(id: i64) -> Vec<Row> {
    q("SELECT * FROM lessons WHERE task_id=? ORDER BY id DESC", [id])
}
