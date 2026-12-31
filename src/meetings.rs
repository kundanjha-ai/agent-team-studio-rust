//! Team meetings and leads' meetings. Agents speak in turns (read-only), you can join, the chair writes minutes, and
//! action items become tasks on the right team's board.
use crate::db::{self, NewTask, Row, get_team, one, q, set_task};
use crate::engine::{self, Run};
use crate::{team as T, util::*, work};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

pub const KINDS: [(&str, &str); 4] = [
    ("kickoff", "Kickoff: plan the goal in the agenda together. Say what you would do, what you need from others, and risks."),
    ("standup", "Stand-up: report briefly what is done, what you do next, and what blocks you. Use the board below."),
    (
        "review",
        "Review / decision: give your options and concerns on the question in the agenda. The chair decides, or leaves it to the user if it \
         is the user's call.",
    ),
    ("retro", "Retro: what went wrong or was slow, and what to change in the team's rules, agents or skills."),
];
static ONE: Mutex<()> = Mutex::new(());

/// parts: (team, agent); agent 'lead' is the team's lead (main session). team_id or group_id is 0 when it has none.
pub fn create(kind: &str, agenda: &str, parts: &[(i64, String)], team_id: i64, group_id: i64, rounds: i64, cap: i64) -> i64 {
    let some = |n: i64| (n != 0).then_some(n);
    db::ex(
        "INSERT INTO meetings(team_id,group_id,kind,agenda,participants,rounds,token_cap,created) VALUES(?,?,?,?,?,?,?,?)",
        (some(team_id), some(group_id), kind, agenda, json!(parts).to_string(), rounds, cap, now()),
    )
}

pub fn get(id: i64) -> Option<Row> {
    one("SELECT * FROM meetings WHERE id=?", [id])
}

fn must(id: i64) -> Row {
    get(id).unwrap_or_else(|| panic!("this meeting no longer exists"))
}

pub fn say(id: i64, who: &str, text: &str) {
    let _one = lock(&ONE);
    let mut tr = must(id).json("transcript").as_array().cloned().unwrap_or_default();
    tr.push(json!({"who": who, "text": text}));
    db::ex("UPDATE meetings SET transcript=? WHERE id=?", (Value::from(tr).to_string(), id));
}

/// ponytail: older turns are clipped to 300 characters instead of summarised by an AI; summarise if meetings get long
fn transcript(m: &Row) -> String {
    let tr = m.json("transcript").as_array().cloned().unwrap_or_default();
    let line = |(i, e): (usize, &Value)| {
        let t = e["text"].as_str().unwrap_or("");
        format!("{}: {}", e["who"].as_str().unwrap_or(""), if i + 8 >= tr.len() { t } else { head(t, 300) })
    };
    let v: Vec<String> = tr.iter().enumerate().map(line).collect();
    if v.is_empty() { "(nobody has spoken yet)".into() } else { v.join("\n\n") }
}

fn board(teams: &[i64]) -> String {
    let rows = q(
        &format!(
            "SELECT t.id,t.title,t.owner,t.status,m.name team FROM tasks t JOIN teams m ON m.id=t.team_id WHERE t.team_id IN ({}) AND \
             t.status!='cancelled' ORDER BY t.id DESC LIMIT 40",
            db::marks(teams.len())
        ),
        db::ids(teams),
    );
    let v: Vec<String> = rows.iter().map(|r| format!("#{} [{}] {}: {} ({})", r.id(), r.s("team"), r.s("status"), r.s("title"), r.s("owner"))).collect();
    if v.is_empty() { "(empty)".into() } else { v.join("\n") }
}

pub fn tokens(id: i64) -> i64 {
    db::num("SELECT COALESCE(SUM(tokens),0) FROM usage WHERE meeting_id=?", [id])
}

pub fn start(id: i64) {
    std::thread::spawn(move || {
        if let Err(e) = guarded(|| run(id)) {
            let _ = guarded(|| {
                say(id, "app", &format!("Meeting stopped by an error: {e}"));
                db::ex("UPDATE meetings SET status='done' WHERE id=?", [id]);
            });
        }
    });
}

pub fn run(id: i64) {
    let m = must(id);
    let parts: Vec<(i64, String)> = serde_json::from_str(m.s("participants")).unwrap_or_default();
    let teams: Vec<i64> = parts.iter().map(|p| p.0).collect::<BTreeSet<_>>().into_iter().collect();
    let (multi, rounds, cap) = (teams.len() > 1, m.i("rounds"), m.i("token_cap"));
    let what = KINDS.iter().find(|(k, _)| *k == m.s("kind")).map_or("", |(_, w)| w);
    db::ex("UPDATE meetings SET status='running' WHERE id=?", [id]);
    'talk: for round in 1..=rounds {
        for (tid, agent) in &parts {
            let m = must(id);
            if m.s("status") == "stopping" {
                break 'talk;
            }
            if tokens(id) >= cap {
                say(id, "app", &format!("Token cap ({}) reached: going to minutes.", fmt(cap)));
                break 'talk;
            }
            let team = get_team(*tid);
            let who = if multi { format!("{}/{agent}", team.s("name")) } else { agent.clone() };
            let r = engine::run(Run {
                cwd: team.s("path").into(),
                prompt: format!(
                    "You are {who} in a {} meeting (round {round} of {rounds}).\n{what}\n\nAgenda:\n{}\n\nBoard:\n{}\n\nMeeting so far:\n{}\n\n\
                     Speak as yourself in under 150 words. Respond to others where useful; don't repeat what was said.\nThis is a meeting: you \
                     may read files to check facts, but do not change anything. The read-only mode applies\nonly to this meeting. Tasks agreed \
                     here run later with your normal permissions, so don't list it as a blocker.\nOn the board, \"done\" means the task already \
                     passed the team's reviewer (if the team has one).",
                    m.s("kind"),
                    m.s("agenda"),
                    board(&teams),
                    transcript(&m)
                ),
                agent: agent.clone(),
                plan: true,
                model: if agent == "lead" { team.s("lead_model").into() } else { String::new() },
                key: format!("meeting-{id}"),
                ..Default::default()
            });
            work::record_for(*tid, agent, &r, 0, id, "meeting");
            say(id, &who, &if r.text.is_empty() { format!("(no reply: {})", head(&r.error, 200)) } else { r.text });
        }
    }
    minutes(id, &teams);
}

fn minutes(id: i64, team_ids: &[i64]) {
    let m = must(id);
    let chair = get_team(if m.on("team_id") { m.i("team_id") } else { team_ids[0] });
    let teams: BTreeMap<String, i64> = team_ids.iter().map(|t| (get_team(*t).s("name").to_string(), *t)).collect();
    let agents = |t: i64| T::names(get_team(t).s("path"));
    let roster: Vec<String> = teams.iter().map(|(n, t)| format!("- team '{n}': {}", agents(*t).join(", "))).collect();
    let r = engine::run(Run {
        cwd: chair.s("path").into(),
        prompt: format!(
            "You chaired this {} meeting. Agenda: {}\n\nTranscript:\n{}\n\nWrite the minutes in markdown with sections: Decisions, Open \
             questions (say which need the user), Action items.\nThen add a ```json block with the action items:\n{}\nOwners must come \
             from:\n{}\nUse owner \"you\" only for real decisions the user must make. The meeting's read-only mode is not a blocker.\nDon't add \
             review or \"fix review comments\" items: the app sends every finished task to the team's reviewer\nand back to its owner for \
             fixes. Do not change any files.",
            m.s("kind"),
            m.s("agenda"),
            transcript(&m),
            r#"[{"title": "...", "owner": "<agent name>", "team": "<team name>", "done_when": "..."}]"#,
            roster.join("\n")
        ),
        plan: true,
        key: format!("meeting-{id}"),
        model: chair.s("lead_model").into(),
        ..Default::default()
    });
    work::record_for(chair.id(), "lead", &r, 0, id, "meeting");
    let mut made = vec![];
    for it in work::parse_json(&r.text).as_ref().and_then(Value::as_array).into_iter().flatten().filter(|i| i.is_object()) {
        let team = teams.get(it["team"].as_str().unwrap_or("")).copied().unwrap_or(chair.id());
        let (title, owner, done) = (it["title"].as_str().unwrap_or("?"), work::text(&it["owner"]).trim().to_string(), work::text(&it["done_when"]));
        let origin = format!("action item from meeting #{id}");
        let t = db::add_task(team, NewTask { title: head(title, 300), owner: &owner, done_when: &done, origin: &origin, ..Default::default() });
        if !agents(team).contains(&owner) {
            let why = if owner == "you" { "Decision for you from the meeting.".into() } else { format!("No agent called '{owner}': pick an owner.") };
            set_task(t, &[("status", "needs_you"), ("reason", &why)]);
        }
        made.push(t);
    }
    let mut text = if r.text.is_empty() { format!("(chair could not write minutes: {})", head(&r.error, 300)) } else { r.text };
    if !made.is_empty() {
        text += &format!("\n\n_Tasks created: {}_", work::hashes(&made));
    }
    db::ex("UPDATE meetings SET status='done', minutes=? WHERE id=?", (text, id));
}

/// At startup: a meeting cut off by closing the Studio has ended; what was said stays.
pub fn recover() {
    for m in q("SELECT id FROM meetings WHERE status IN ('running','stopping')", []) {
        say(m.id(), "app", "The Studio was closed during this meeting, so it ended here without minutes.");
        db::ex("UPDATE meetings SET status='done' WHERE id=?", [m.id()]);
    }
}

pub fn stop(id: i64) {
    db::ex("UPDATE meetings SET status='stopping' WHERE id=? AND status='running'", [id]);
}
