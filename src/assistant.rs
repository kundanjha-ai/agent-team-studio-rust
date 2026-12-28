//! Studio Assistant: one chat for the whole app. Ask about your teams, or tell it to create a team, add or rename
//! teammates, give work, start/pause teams, switch auto-approval or answer waiting items. It replies with text plus
//! actions; the app carries out the actions (it can't delete anything or change Claude Code trust). It reads text written
//! by agents, which could try to steer it, so what gives rights or answers for you waits for your click: see needs_ok.
use crate::db::{self, NewTask, Row, q};
use crate::engine::{self, Run};
use crate::{chats, creator, images, selfupdate, team as T, team_tests, util::*, work};
use serde_json::Value;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

static TYPING: AtomicUsize = AtomicUsize::new(0);

/// An action that waits for your OK. `text` is made from the Studio's own data, never from what the AI says about it.
#[derive(Clone)]
pub struct Ask {
    pub id: String,
    pub text: String,
    action: Value,
}
static ASKS: Mutex<Vec<Ask>> = Mutex::new(vec![]); // ponytail: in memory, a restart forgets them; ask the assistant again

pub fn asks() -> Vec<Ask> {
    lock(&ASKS).clone()
}

pub fn typing() -> bool {
    TYPING.load(SeqCst) > 0
}

pub fn chat_id() -> i64 {
    db::one("SELECT id FROM chats WHERE team_id=0 AND kind='studio'", [])
        .map_or_else(|| db::ex("INSERT INTO chats(team_id,name,members,kind) VALUES(0,'Studio assistant','[]','studio')", []), |c| c.id())
}

pub fn say(who: &str, text: &str) {
    chats::say(chat_id(), who, text, "");
}

pub fn messages(limit: i64) -> Vec<Row> {
    chats::messages(chat_id(), limit)
}

/// What the assistant knows about the studio right now (cheap: from the database and agent files).
fn snapshot() -> String {
    let mut out = vec![];
    for t in q("SELECT * FROM teams WHERE solo=0 ORDER BY name", []) {
        let id = t.id();
        let c = q("SELECT status, COUNT(*) n FROM tasks WHERE team_id=? GROUP BY status", [id]);
        let c: Vec<String> = c.iter().map(|r| format!("{} {}", r.i("n"), r.s("status"))).collect();
        let ag = if std::path::Path::new(t.s("path")).is_dir() {
            T::names(t.s("path")).iter().map(|n| db::labelled(id, n)).collect()
        } else {
            vec!["(folder missing)".to_string()]
        };
        out.push(format!(
            "- Team {} (id {id}): {}{}; members: lead, {}; tasks: {}; tokens used {}",
            t.s("name"),
            if t.on("running") { "running" } else { "paused" },
            if t.on("auto_approve") { ", auto-approval on" } else { "" },
            ag.join(", "),
            if c.is_empty() { "none".into() } else { c.join(", ") },
            db::team_tokens(id)
        ));
        for x in q(
            "SELECT id, title, owner, status, reason FROM tasks WHERE team_id=? AND status IN ('needs_you','running','review','todo') ORDER BY \
             CASE status WHEN 'needs_you' THEN 0 ELSE 1 END, id DESC LIMIT 8",
            [id],
        ) {
            let who = if x.s("owner").is_empty() { "anyone".into() } else { db::display(id, x.s("owner")) };
            let why = if x.s("status") == "needs_you" { format!(" — {}", head(x.s("reason"), 120)) } else { String::new() };
            out.push(format!("    #{} [{}] {who}: {}{why}", x.id(), x.s("status").replace('_', " "), head(x.s("title"), 80)));
        }
    }
    if out.is_empty() { "(no teams yet)".into() } else { out.join("\n") }
}

const ACTIONS: &str = r#"Actions you can ask the app to do (only when the user asks for it; ask first if something is unclear):
{"do": "create_team", "name": "Folder_or_team_name", "description": "what the team is for, roles, tools"}
{"do": "add_teammate", "team": "<team>", "name": "role-name", "copy_of": "<existing role>"}
{"do": "add_teammate", "team": "<team>", "name": "role-name", "description": "what it does", "tools": "Read, Grep, Glob, Edit, Write, Bash", "model": "sonnet"}
{"do": "rename_teammate", "team": "<team>", "agent": "<role>", "name": "Asha"}
{"do": "new_task", "team": "<team>", "title": "...", "description": "...", "owner": "<name/role, or empty = lead plans it>", "workdir": ""}
{"do": "new_project", "team": "<team>", "title": "...", "description": "...", "workdir": ""}
{"do": "start_team" | "pause_team", "team": "<team>"}
{"do": "auto_approval", "team": "<team>", "on": true}
{"do": "answer", "task": 12, "text": "the user's answer"}
{"do": "approve_permissions", "task": 12}
{"do": "update_studio", "request": "the change to the Studio app itself, in the user's words plus details"}
(create_team, answer, approve_permissions and turning auto_approval on wait until the user presses Do it: say so.)
(update_studio = the user wants a new feature or a UI/behaviour change in this Studio app. The app then plans the
code change and the user approves it with Apply; you don't write code yourself.)"#;

pub fn post(text: &str) {
    say("You", text);
    TYPING.fetch_add(1, SeqCst);
    std::thread::spawn(|| {
        if let Err(e) = guarded(respond) {
            let _ = guarded(|| say("app", &format!("Error: {e}")));
        }
        TYPING.fetch_sub(1, SeqCst);
    });
}

fn respond() {
    let hist: Vec<String> = messages(14).iter().map(|m| format!("{}: {}", m.s("who"), images::clip(m.s("text"), 600))).collect();
    let r = engine::run(Run {
        cwd: db::APP_DIR.to_string_lossy().into(),
        prompt: format!(
            "You are the Studio Assistant inside \"Agent Team Studio\", an app where the user runs AI agent teams.\nYou help them manage \
             everything: answer questions about teams and tasks from the status below, and when they ask\nyou to change something, add actions \
             for the app to do. Be brief and plain.\n\nCurrent status of the studio:\n{}\n\n{ACTIONS}\n\nTo do actions, end your reply with a \
             ```json block: {{\"actions\": [ ... ]}}. Use team names exactly as listed.\nIf the user attached a picture a task needs, copy its \
             [Image: path] line into the task's description.\nDon't promise anything the actions can't do (you can't delete teams or files, or \
             change folder trust).\n\nConversation:\n{}",
            snapshot(),
            hist.join("\n\n")
        ),
        plan: true,
        key: "assistant".into(),
        ..Default::default()
    });
    work::record(0, "assistant", &r, 0, "");
    let reply = re(r"(?s)```(?:json)?\s*\{.*?\}\s*```").replace_all(&r.text, "").trim().to_string();
    let none = if r.error.is_empty() { "Done.".into() } else { format!("(no answer: {})", head(&r.error, 300)) };
    say("Assistant", if reply.is_empty() { &none } else { &reply });
    let got = r.text.contains("```").then(|| work::parse_json(&r.text)).flatten().unwrap_or(Value::Null);
    let done: Vec<String> = got["actions"].as_array().into_iter().flatten().take(10).map(offer).collect();
    if !done.is_empty() {
        say("app", &db::bullets(&done));
    }
}

/// What you are asked before this action, or None when it needs no OK.
fn needs_ok(a: &Value) -> Res<Option<String>> {
    let s = |k: &str| work::text(&a[k]).trim().to_string();
    let what = s("do");
    Ok(Some(match what.as_str() {
        "create_team" => format!("Design a new team called {}? This uses tokens.\n{}", s("name"), s("description")),
        "auto_approval" if a["on"] == true => {
            format!("Turn on auto-approval for {}? Its lead then approves permissions and answers questions in your place.", s("team"))
        }
        "answer" | "approve_permissions" => {
            let id = s("task").trim_start_matches('#').parse().map_err(|_| "that is not a task number")?;
            let t = db::task(id).ok_or_else(|| format!("no task #{id}"))?;
            let at = format!("task #{id} ({}, {})", t.s("title"), db::get_team(t.i("team_id")).s("name"));
            if what == "answer" {
                format!("Send this answer to {at}?\nIt asks: {}\nAnswer: {}", t.s("reason"), s("text"))
            } else {
                let rules = t.list("pending_allow");
                if t.s("status") != "needs_you" || rules.is_empty() || rules.iter().any(|r| r.starts_with("trust:")) {
                    return Ok(None); // nothing it can allow: act() says why
                }
                let rule = |r: &String| if engine::whole_tool(r) { format!("{r} (every use of it)") } else { r.clone() };
                format!("Allow this for {at}, for this task only?\n{}", db::bullets(&rules.iter().map(rule).collect::<Vec<_>>()))
            }
        }
        _ => return Ok(None),
    }))
}

/// Does the action, or keeps it for your OK.
pub fn offer(a: &Value) -> String {
    match guarded(|| needs_ok(a)).and_then(|r| r) {
        Err(e) => format!("Couldn't do {}: {e}", work::text(&a["do"])),
        Ok(None) => run_action(a),
        Ok(Some(text)) => {
            let mut v = lock(&ASKS);
            if !v.iter().any(|x| x.text == text) {
                v.push(Ask { id: short_id(), text, action: a.clone() });
            }
            "Waits for your OK below.".into()
        }
    }
}

/// Your click on an action that waits. What you saw must still be what happens.
pub fn decide(id: &str, yes: bool) -> Res<()> {
    let x = {
        let mut v = lock(&ASKS);
        let i = v.iter().position(|x| x.id == id).ok_or("This is no longer waiting.")?;
        v.remove(i)
    };
    if !yes {
        say("app", "Not done: you said no.");
        return Ok(());
    }
    if needs_ok(&x.action)?.as_ref() != Some(&x.text) {
        return Err("This changed in the meantime, so nothing was done. Ask the assistant again.".into());
    }
    say("app", &run_action(&x.action));
    Ok(())
}

/// Carry out one action; returns a line for the chat. Errors are reported, not raised.
pub fn run_action(a: &Value) -> String {
    guarded(|| act(a)).and_then(|r| r).unwrap_or_else(|e| format!("Couldn't do {}: {e}", work::text(&a["do"])))
}

fn act(a: &Value) -> Res<String> {
    let s = |k: &str| work::text(&a[k]).trim().to_string();
    let need = |k: &str| Some(s(k)).filter(|v| !v.is_empty()).ok_or_else(|| format!("'{k}' is missing"));
    let what = s("do");
    match what.as_str() {
        "create_team" => {
            let (name, d) = (need("name")?, s("description"));
            let id = creator::start(&name, "describe", "", if d.is_empty() { &name } else { &d })?;
            return Ok(format!("Started designing team **{name}**. Review it and press Build: [open](/create/{id})"));
        }
        "update_studio" => {
            if selfupdate::busy().is_some() {
                return Ok("A Studio change is already in progress.".into());
            }
            let req = need("request")?;
            selfupdate::run_bg(move || selfupdate::propose(&req));
            return Ok("Planning the change to the Studio (nothing is changed until you press Apply)…".into());
        }
        "answer" | "approve_permissions" => {
            let id = need("task")?.trim_start_matches('#').parse().map_err(|_| "that is not a task number")?;
            let x = db::task(id).ok_or_else(|| format!("no task #{id}"))?;
            if what == "answer" {
                work::reply(id, &need("text")?, "", "you")?;
                return Ok(format!("Answered task #{id}."));
            }
            if x.s("pending_allow").contains("trust:") {
                return Ok(format!("Task #{id} needs folder trust: press 'Trust this folder' on [its page](/task/{id}) yourself."));
            }
            if x.s("status") != "needs_you" || x.list("pending_allow").is_empty() {
                return Err(format!("task #{id} is not asking for a permission"));
            }
            work::approve(id)?;
            return Ok(format!("Allowed what task #{id} asked for (that task only)."));
        }
        _ => {}
    }
    let want = s("team");
    let t = db::one("SELECT * FROM teams WHERE solo=0 AND (lower(name)=lower(?1) OR CAST(id AS TEXT)=?1)", [&want])
        .ok_or_else(|| format!("no team called '{want}'"))?;
    let (tid, name, path) = (t.id(), t.s("name"), t.s("path"));
    let names = T::names(path);
    let (title, desc, wd) = (s("title"), s("description"), s("workdir"));
    let new = NewTask { title: head(&title, 300), description: &desc, workdir: &wd, ..Default::default() };
    Ok(match what.as_str() {
        "add_teammate" => {
            let n = need("name")?.to_lowercase().replace(' ', "-");
            if !T::valid_name(&n) || names.contains(&n) {
                return Err(format!("'{n}' isn't a free role name"));
            }
            if !s("copy_of").is_empty() {
                let src = db::role(tid, &s("copy_of"));
                T::copy_agent(path, &src, &n)?;
                return Ok(format!("Added **{n}** to {name} (a copy of {src})."));
            }
            let or = |k: &str, d: &str| Some(s(k)).filter(|v| !v.is_empty()).unwrap_or_else(|| d.into());
            let d = or("description", &n);
            let text = format!("You are the team's {n}. {d}\nFollow the team lead's instructions and the team's rules.");
            T::write_agent(path, &n, &d, &or("tools", "Read, Grep, Glob"), &or("model", "inherit"), &text)?;
            format!("Added **{n}** to {name}. Check its tools and skills on the [Team tab](/team/{tid}/members).")
        }
        "rename_teammate" => {
            let ag = db::role(tid, &need("agent")?);
            if ag != "lead" && !names.contains(&ag) {
                return Err(format!("no teammate '{ag}' in {name}"));
            }
            let to = need("name")?;
            db::set_nick(tid, &ag, &to);
            format!("{ag} in {name} is now called **{to}**.")
        }
        "new_task" => {
            need("title")?;
            let owner = db::role(tid, &s("owner"));
            if owner == "lead" || names.contains(&owner) {
                let i = db::add_task(tid, NewTask { owner: &owner, origin: "asked via the Studio assistant", ..new });
                format!("Task [#{i}](/task/{i}) added to {name}")
            } else {
                let i = work::start_planning(tid, new);
                format!("Task [#{i}](/task/{i}) added to {name} (the lead plans it).")
            }
        }
        "new_project" => {
            need("title")?;
            let i = work::start_planning(tid, NewTask { kind: "project", ..new });
            format!("Project [#{i}](/task/{i}) created in {name}; the lead is planning it.")
        }
        "start_team" | "pause_team" => {
            let on = what == "start_team";
            work::set_running(tid, on);
            format!("{name} is {}.", if on { "running" } else { "paused" })
        }
        "auto_approval" => {
            let on = a["on"] == true;
            let (state, why) = team_tests::status(tid);
            if on && !t.on("auto_approve") && state != "passed" {
                return Ok(format!("Auto-approval for {name} was not turned on: {why} Run its tests first, or turn it on yourself in the team's Settings."));
            }
            db::ex("UPDATE teams SET auto_approve=? WHERE id=?", [on as i64, tid]);
            format!("Auto-approval for {name} is {}.", if on { "on" } else { "off" })
        }
        x => format!("Unknown action: {x}"),
    })
}
