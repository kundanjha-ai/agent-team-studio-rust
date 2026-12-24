//! Team chats: one group chat per team, a direct chat with each agent, and your own group chats.
//! Ask = agents just answer (read-only) · Do = the agent does it now as a task · Delegate = the lead splits it into tasks.
use crate::db::{self, NewTask, Row, q, set_task};
use crate::engine::{self, Run};
use crate::{images, team as T, util::*, work};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// chat id -> who is answering
pub static TYPING: LazyLock<Mutex<HashMap<i64, String>>> = LazyLock::new(Default::default);

pub fn members_of(team: &Row) -> Vec<String> {
    std::iter::once("lead".to_string()).chain(T::names(team.s("path"))).collect()
}

/// The team's chats, creating the group chat and one direct chat per agent the first time.
pub fn list_for(team_id: i64) -> Vec<Row> {
    static ONE: Mutex<()> = Mutex::new(()); // two pages opening at once must not make two group chats
    let _one = lock(&ONE);
    let team = db::get_team(team_id);
    let have = |kind: &str, name: &str| db::one("SELECT 1 x FROM chats WHERE team_id=? AND kind=? AND name=?", (team_id, kind, name)).is_some();
    let all = members_of(&team);
    if !have("team", "Group chat") {
        create(team_id, "Group chat", &all, "team");
    }
    for m in &all {
        if !have("direct", m) {
            create(team_id, m, std::slice::from_ref(m), "direct");
        }
    }
    q("SELECT * FROM chats WHERE team_id=? ORDER BY CASE kind WHEN 'team' THEN 0 WHEN 'group' THEN 1 ELSE 2 END, id", [team_id])
}

pub fn team_chat(team_id: i64) -> i64 {
    list_for(team_id).iter().find(|c| c.s("kind") == "team").map_or(0, |c| c.id())
}

pub fn create(team_id: i64, name: &str, members: &[String], kind: &str) -> i64 {
    db::ex("INSERT INTO chats(team_id,name,members,kind) VALUES(?,?,?,?)", (team_id, name, json!(members).to_string(), kind))
}

pub fn say(chat_id: i64, who: &str, text: &str, mode: &str) {
    db::ex("INSERT INTO messages(chat_id,who,text,mode,ts) VALUES(?,?,?,?,?)", (chat_id, who, text, mode, now()));
}

pub fn messages(chat_id: i64, limit: i64) -> Vec<Row> {
    q("SELECT * FROM (SELECT * FROM messages WHERE chat_id=? ORDER BY id DESC LIMIT ?) ORDER BY id", [chat_id, limit])
}

const GREETING: &str = r"(?:hi+|hello|hey+|dear|namaste|thanks|thank you|ok|okay|good (?:morning|afternoon|evening))";
/// Without a greeting or a comma, only these words after a name mean you are talking to that person: "Leo can you…",
/// not "Leo the deadline".
const ASKING: &str = r"(?:what|how|why|where|when|who|which|can|could|will|would|are|is|do|did|have|please|you)";

/// Teammates named at the start of a message without @: "Hi Leo, …", "Asha and Leo: …", "Leo can you …".
fn addressed(team_id: i64, members: &[String], text: &str) -> Vec<String> {
    let mut names = HashMap::new();
    for m in members {
        names.insert(m.to_lowercase(), m.clone());
        names.insert(db::display(team_id, m).to_lowercase(), m.clone());
    }
    let mut alt: Vec<&String> = names.keys().filter(|k| !k.is_empty()).collect();
    alt.sort_by_key(|k| std::cmp::Reverse(k.len()));
    let one = format!(r"(?:{})(?![\w-])", alt.iter().map(|k| regex::escape(k)).collect::<Vec<_>>().join("|"));
    let many = format!(r"{one}(?:\s*(?:,|&|\band\b)\s*{one})*");
    let pat = format!(r"(?i)^\s*(?:{GREETING}[\s,!.]+({many})|({many})(?=\s*(?:[,:?!]|$)|\s+{ASKING}\b))");
    let (Ok(p), Ok(each)) = (fancy_regex::Regex::new(&pat), fancy_regex::Regex::new(&format!("(?i){one}"))) else { return vec![] };
    let Ok(Some(c)) = p.captures(text) else { return vec![] };
    let part = c.get(1).or(c.get(2)).map_or("", |m| m.as_str());
    each.find_iter(part).flatten().filter_map(|m| names.get(&m.as_str().to_lowercase()).cloned()).collect()
}

pub fn targets(chat: &Row, text: &str) -> Vec<String> {
    let (members, tid) = (chat.list("members"), chat.i("team_id"));
    let direct = chat.s("kind") == "direct";
    // @Asha or @fw-developer
    let mut named: Vec<String> = re(r"@([\w-]+)").captures_iter(text).map(|c| db::role(tid, &c[1])).filter(|m| members.contains(m)).collect();
    if named.is_empty() && !direct {
        named = addressed(tid, &members, text);
    }
    let mut out: Vec<String> = vec![];
    named.into_iter().for_each(|n| {
        if !out.contains(&n) {
            out.push(n)
        }
    });
    if !out.is_empty() {
        out
    } else if direct {
        members
    } else {
        vec!["lead".into()]
    }
}

/// Your message: it shows at once, and the answers come in the background.
pub fn post(chat_id: i64, text: &str, mode: &str) {
    say(chat_id, "You", text, mode);
    let (text, mode) = (text.to_string(), mode.to_string());
    std::thread::spawn(move || {
        if let Err(e) = guarded(|| respond(chat_id, &text, &mode)) {
            let _ = guarded(|| say(chat_id, "app", &format!("Error: {e}"), ""));
        }
        lock(&TYPING).remove(&chat_id);
    });
}

fn history(chat_id: i64, team_id: i64) -> String {
    let v: Vec<String> = messages(chat_id, 12).iter().map(|m| format!("{}: {}", db::display(team_id, m.s("who")), images::clip(m.s("text"), 800))).collect();
    if v.is_empty() { "(empty)".into() } else { v.join("\n\n") }
}

pub fn respond(chat_id: i64, text: &str, mode: &str) {
    let chat = db::one("SELECT * FROM chats WHERE id=?", [chat_id]).expect("this chat no longer exists");
    let team = db::get_team(chat.i("team_id"));
    let tid = team.id();
    let who = targets(&chat, text);
    let typing = |w: &str| lock(&TYPING).insert(chat_id, w.to_string());
    let paused = || if db::get_team(tid).on("running") { "" } else { " (The team is paused: turn on 'Team running' so agents start.)" };
    let (title, origin) = (head(first_line(text), 200), format!("chat:{chat_id}"));
    if mode == "delegate" || (mode == "do" && who == ["lead"]) {
        typing("lead");
        let rid = db::add_task(tid, NewTask { title, owner: "lead", origin: &origin, description: text, ..Default::default() });
        set_task(rid, &[("status", "running")]); // while the lead plans
        let ids = work::plan(tid, work::Goal { text, origin: &origin, parent: rid, gate: true, kind: "task", ..Default::default() });
        let Some(t) = db::task(rid) else { return };
        if work::plan_waits(&t) {
            say(chat_id, "lead", &format!("My plan is ready. Open task #{rid} to approve it, ask for changes or reject it."), "");
        } else if !ids.is_empty() && t.s("status") != "needs_you" {
            say(chat_id, "lead", &format!("I split this into tasks {}. Results will come back here.{}", work::hashes(&ids), paused()), "");
        }
        return;
    }
    if mode == "do" {
        for w in who.iter().filter(|w| *w != "lead") {
            let id = db::add_task(tid, NewTask { title, owner: w, origin: &origin, ..Default::default() });
            set_task(id, &[("review_notes", &format!("[you] {text}"))]);
            say(chat_id, w, &format!("On it: task #{id}. I'll report back here.{}", paused()), "");
        }
        return;
    }
    for w in &who {
        // ask: answer only, read-only
        typing(w);
        let r = engine::run(Run {
            cwd: team.s("path").into(),
            prompt: format!(
                "You are {} in your team's chat \"{}\". Answer the user's latest message briefly.\n{}\nThis is a question, not a task: you may \
                 read files to answer, but do not change anything.\nIf it needs real work, say so and suggest they press \"Do\" or \
                 \"Delegate\".\n\nChat so far:\n{}",
                db::labelled(tid, w),
                chat.s("name"),
                db::facts_block(tid),
                history(chat_id, tid)
            ),
            agent: w.clone(),
            plan: true,
            model: if w == "lead" { team.s("lead_model").into() } else { String::new() },
            key: format!("chat-{chat_id}"),
            ..Default::default()
        });
        work::record(tid, w, &r, 0, "chat");
        let a = if r.text.is_empty() { format!("(no answer: {})", head(&r.error, 300)) } else { r.text };
        say(chat_id, w, &a, "");
    }
}

/// Called when a task from a chat finishes or needs you: posts the result back into that chat.
pub fn report(task: &Row, new_status: &str) {
    let (origin, tid, id) = (task.s("origin"), task.i("team_id"), task.id());
    if let Some(asked_by) = origin.strip_prefix("teammate:") {
        if new_status != "needs_you" && db::team(tid).is_some() {
            // a teammate's answer, shown in the Group chat
            let asker = asked_by.parse().ok().and_then(db::task).map_or("team".into(), |a| db::display(tid, a.s("owner")));
            say(team_chat(tid), task.s("owner"), &format!("@{asker} {}  _(answer to task #{id})_", tail(task.s("output"), 2000)), "");
        }
        return;
    }
    let Some(chat) = origin.strip_prefix("chat:").and_then(|c| c.parse().ok()) else { return };
    let msg = if new_status == "needs_you" {
        head(&format!("Task #{id} needs you: {}", task.s("reason")), 2000).to_string()
    } else {
        format!("Task #{id} finished.\n\n{}", tail(task.s("output"), 3000))
    };
    say(chat, task.s("owner"), &msg, "");
}
