//! Auto-approval: when a team has it on, the Team Lead decides "needs you" items in your place (permissions, questions,
//! decisions, extra teammates, final approval). Some things always stay with you: see NEVER and SKIP.
//! And suggested answers: hints shown on "needs you" items of the other teams.
use crate::db::{self, Row, get_task, get_team, q, set_task};
use crate::engine::{self, Run};
use crate::{ai, util::*, work};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

/// After this many decisions by the lead in one task, it comes to you.
const MAX_DECISIONS: i64 = 3;
/// Short hints and reviews: the cheapest model is enough.
pub const HINT_MODEL: &str = "haiku";
/// teams.auto_approve: 0 off, 1 the lead approves (with the limits below), 2 hard: never asks you.
pub const HARD: i64 = 2;
pub const HARD_MAX: i64 = 8; // hard: after this many lead decisions on one task it is stopped, not finished
pub const LEVELS: [(i64, &str); 3] = [
    (0, "Off: everything waits for you"),
    (1, "Auto-approve: the lead decides, hard cases come to you"),
    (HARD, "Hard auto-approve: never ask me, decide everything"),
];
/// A blocklist, not a sandbox. Claude Code's own deny rules and hooks still apply on top of this.
const NEVER: &str = r"(?is)rm\s+-\w*[rf]|rmdir\s+/s|\bdel\s+/[sqf]|Remove-Item[^)]*-Recurse|\bformat\b|mkfs|\bgit\b.*\bpush\b|--force|reset\b.*--hard|clean\s+-\w*f|curl[^)]*\|\s*\w*sh|\bsudo\b|shutdown|\breg\s+(add|delete)|\.env\b|credential|password|secret|token|api[_-]?key|\bchmod\b|\bchown\b";
const SKIP: [&str; 9] = [
    "Agent stopped with an error",
    "App error",
    "Planning failed",
    "Claude Code doesn't trust",
    work::HW_ASK,   // only you can see the bench
    work::GONE_ASK, // you cancelled it
    work::COPY_ASK, // only you can see what is wrong with the folder
    work::PLAN_ASK, // the lead doesn't approve its own plan
    ai::LIMIT_ASK,
];
static DECIDING: LazyLock<Mutex<HashSet<i64>>> = LazyLock::new(Default::default);
static SUGGESTING: LazyLock<Mutex<HashSet<i64>>> = LazyLock::new(Default::default);

/// Rules the lead never allows: dangerous ones, and any for a whole tool.
fn never(rule: &str) -> bool {
    engine::whole_tool(rule) || re(NEVER).is_match(rule)
}

fn skipped(reason: &str) -> bool {
    SKIP.iter().any(|s| reason.starts_with(s))
}

/// Called by the scheduler: hands one waiting item at a time to its lead.
pub fn sweep() {
    if !lock(&DECIDING).is_empty() {
        return;
    }
    for t in q(
        "SELECT t.*, m.auto_approve lvl FROM tasks t JOIN teams m ON m.id=t.team_id WHERE t.status='needs_you' AND m.auto_approve>=1 \
         AND (m.running=1 OR t.go='1') ORDER BY t.id",
        [],
    ) {
        if !lead_takes(&t, t.i("lvl")) {
            continue;
        }
        if t.i("lvl") >= HARD && t.i("auto_n") >= HARD_MAX {
            give_up(&t);
            continue;
        }
        let id = t.id();
        lock(&DECIDING).insert(id);
        std::thread::spawn(move || {
            if let Err(e) = guarded(|| decide(id)).and_then(|r| r) {
                let _ = guarded(|| {
                    db::log(&format!("Auto-approval error: {e}"), id);
                    set_task(id, &[("auto_n", &MAX_DECISIONS.to_string())]); // leave it to you
                });
            }
            lock(&DECIDING).remove(&id);
        });
        return;
    }
}

/// True when auto-approval at this level handles this waiting item, so it isn't yours. Folder trust always stays with
/// you: it changes Claude Code's security settings.
pub fn lead_takes(t: &Row, level: i64) -> bool {
    if level == 0 || t.s("pending_allow").contains("trust:") || t.s("reason").starts_with(ai::LIMIT_ASK) {
        return false; // an AI out of tokens can't decide either: the switch is yours (or automatic, see work::limit_hit)
    }
    if level < HARD && pending(t).iter().any(|p| engine::whole_tool(p)) {
        return false; // it would allow every use of that tool
    }
    level >= HARD || (t.i("auto_n") < MAX_DECISIONS && !skipped(t.s("reason")))
}

/// Stopped is not done: tasks that wait for this one don't start. A reply, or Move to To do, starts it again.
fn give_up(t: &Row) {
    let last = head(t.s("reason"), 300);
    let out = format!(
        "{}\n\n## Stopped by hard auto-approve\nThe lead decided {HARD_MAX} times and it still wasn't finished, so it was stopped. Last question: {last}",
        t.s("output")
    );
    set_task(
        t.id(),
        &[
            ("status", "stopped"),
            ("go", ""),
            ("auto_n", "0"),
            ("pending_allow", "[]"),
            ("reason", &format!("Not finished: stopped after {HARD_MAX} lead decisions. Last question: {last}")),
            ("output", &out),
        ],
    );
    db::log(&format!("Hard auto-approve: stopped, not finished, after {HARD_MAX} lead decisions."), t.id());
}

/// The rules an agent asks for, without folder trust.
fn pending(t: &Row) -> Vec<String> {
    t.list("pending_allow").into_iter().filter(|p| !p.starts_with("trust:")).collect()
}

fn asked(t: &Row, pend: &[String]) -> String {
    if pend.is_empty() {
        return format!("The agent stopped and waits for an answer or decision:\n{}", t.s("reason"));
    }
    format!("The agent was blocked and asks for these permissions (Claude Code rules):\n{}", db::bullets(pend))
}

/// What both the lead's decision and the suggestions need to know.
fn situation(t: &Row) -> String {
    let tid = t.i("team_id");
    let notes = if t.s("review_notes").is_empty() { "(none)" } else { tail(t.s("review_notes"), 1500) };
    format!(
        "Task #{} ({}): {}\n{}\nLatest report from the agent:\n{}\n\n{}\nEarlier replies on this task (from the user, reviewer and the \
         lead):\n{notes}\nIf the facts or the user's replies already answer it, answer from them. If the user said to skip something (for\n\
         example no board connected), the agent must skip it and finish the rest.",
        t.id(),
        db::labelled(tid, t.s("owner")),
        t.s("title"),
        tail(t.s("description"), 1500),
        tail(t.s("output"), 2000),
        db::facts_block(tid)
    )
}

pub fn decide(id: i64) -> Res<()> {
    let t = get_task(id);
    let team = get_team(t.i("team_id"));
    let hard = team.i("auto_approve") >= HARD;
    set_task(id, &[("auto_n", &(t.i("auto_n") + 1).to_string())]);
    if hard && work::plan_waits(&t) {
        db::log("Hard auto-approve: the lead's plan was approved.", id);
        db::log(&work::decide_plan(id, "approve", "")?, id);
        return Ok(());
    }
    if hard && t.s("reason").starts_with(work::HW_ASK) {
        work::hardware(id, ""); // only you can see the bench: no port known, so skip the test
        return Ok(());
    }
    let pend = pending(&t);
    let is_hire = t.s("kind") == "hire";
    let (what, shape) = if is_hire {
        (format!("A teammate (or you, while planning) asked to add a teammate: {}", t.s("description")), r#"{"decision": "allow" or "deny", "why": "..."}"#)
    } else if !pend.is_empty() {
        (
            asked(&t, &pend),
            "{\"decision\": \"allow\" or \"deny\", \"allow\": [\"only the rules from the list you allow\"], \"why\": \"...\"}\n\
             or {\"decision\": \"finished\", \"why\": \"...\"} if the report shows the task is complete and only a check or a look-up was \
             refused: nothing is allowed and the work goes on to its review, without another run",
        )
    } else if hard {
        (asked(&t, &pend), r#"{"decision": "answer", "answer": "your answer/decision for the agent", "why": "..."}"#)
    } else {
        (asked(&t, &pend), r#"{"decision": "answer" or "escalate", "answer": "your answer/decision for the agent", "why": "..."}"#)
    };
    let last = if hard {
        "The user chose HARD auto-approval: never escalate. Always decide: if something is unsafe or impossible, tell the agent to skip it or \
         do it another safe way and finish the rest."
    } else {
        "If you can't decide safely, or it needs the user's own knowledge, escalate."
    };
    let r = engine::run(Run {
        cwd: team.s("path").into(),
        prompt: format!(
            "You are the Team Lead. The user turned on auto-approval: you decide in their place, carefully.\n{}\n\n{what}\n\nRules: allow only \
             what this task really needs and is safe and reversible. Never allow deleting files outside the\ntask's project, git \
             push/force/reset, touching credentials or tokens, installing system software, spending money,\nor contacting anyone outside the \
             team. {last}\nReply with only JSON in a ```json block:\n{shape}",
            situation(&t)
        ),
        plan: true,
        model: team.s("lead_model").into(),
        key: format!("auto-{id}"),
        dirs: vec![t.s("workdir").into()],
        ..Default::default()
    });
    work::record(team.id(), "", &r, id, "auto");
    if db::task(id).is_none_or(|n| n.s("status") != "needs_you" || n.s("reason") != t.s("reason")) {
        return Ok(()); // you answered it yourself meanwhile
    }
    if ai::is_limit(&r.error) && (hard || team.s("on_limit") == "auto") {
        // no decision was made: ask again on the next AI (or when you start the team again)
        set_task(id, &[("auto_n", t.s("auto_n"))]);
        if team.s("on_limit") == "pause" || !work::next_ai(&team, r.account, &r.error, id) {
            work::set_running(team.id(), false);
        }
        return Ok(());
    }
    let d = work::parse_json(&r.text).unwrap_or(Value::Null);
    let why = head(d["why"].as_str().unwrap_or(""), 300).to_string();
    let dec = d["decision"].as_str().unwrap_or("");
    if is_hire && ["allow", "deny"].contains(&dec) {
        db::log(&format!("Lead (auto-approval) {} the new teammate: {why}", if dec == "allow" { "approved" } else { "declined" }), id);
        return work::hire(id, dec == "allow");
    }
    if !pend.is_empty() && dec == "finished" && !t.s("output").is_empty() && !is_hire {
        // the review checks it, so no rerun here
        db::log(&format!("Lead (auto-approval): the work is finished without the refused commands: {why}"), id);
        set_task(id, &[("status", "running"), ("pending_allow", "[]"), ("reason", "")]);
        lock(&DECIDING).remove(&id); // the review can take minutes: let the lead decide other tasks meanwhile
        if let Err(e) = guarded(|| work::after_run(id, t.s("output"))) {
            set_task(id, &[("status", "needs_you"), ("reason", &format!("App error while running: {e}"))]);
        }
        return Ok(());
    }
    if !pend.is_empty() && dec == "allow" {
        let chosen = d["allow"].as_array().filter(|a| !a.is_empty()).map_or(pend.clone(), |a| a.iter().map(work::text).collect());
        let (ok, refused): (Vec<String>, Vec<String>) = pend.iter().cloned().partition(|p| chosen.contains(p) && !never(p));
        if !ok.is_empty() {
            set_task(id, &[("pending_allow", &json!(ok).to_string())]);
            db::log(&format!("Lead (auto-approval) allowed {}: {why}", ok.join(", ")), id);
            if !refused.is_empty() {
                db::log(&format!("Never auto-allowed (left out): {}", refused.join(", ")), id);
            }
            return work::approve(id);
        }
    }
    if !pend.is_empty() && ["allow", "deny"].contains(&dec) {
        // denied (or only unsafe rules asked): the agent must find another way
        let w = if why.is_empty() { "not safe" } else { &why };
        let msg = format!("The lead didn't allow {} ({w}). Do it another way, or stop with NEEDS_YOU if it's impossible.", pend.join(", "));
        return work::reply(id, &msg, "", "lead");
    }
    let answer = work::text(&d["answer"]);
    if pend.is_empty() && dec == "answer" && !answer.is_empty() {
        db::log(&format!("Lead (auto-approval) answered: {}", head(&answer, 300)), id);
        return work::reply(id, &answer, "", "lead");
    }
    if hard {
        // never comes to you: the agent goes on with the safest choice
        return work::reply(
            id,
            "No clear decision was possible. Choose the safest sensible option yourself and continue; skip what isn't possible and say so in your report.",
            "",
            "lead",
        );
    }
    set_task(id, &[("auto_n", &MAX_DECISIONS.to_string())]); // escalate: it stays with you
    let w = [why.as_str(), &r.error, "no clear decision"].into_iter().find(|s| !s.is_empty()).unwrap_or("").to_string();
    db::log(&format!("Lead passed this to you: {}", head(&w, 300)), id);
    Ok(())
}

// ----- suggested answers: hints shown on "needs you" items; you still decide and send -----

/// The saved hints for this task's current question, or None if there are none yet (or they're for an old one).
pub fn suggestions(t: &Row) -> Option<Value> {
    let s = t.json("suggestions");
    (s["for"].as_str() == Some(t.s("reason"))).then_some(s)
}

/// What the screen shows for this task's hints: '', 'answers', 'permission', 'waiting' or 'paused'.
/// Same skip rules as suggest_sweep, so it never says 'coming' for hints that won't come.
pub fn hint_state(t: &Row, team: &Row) -> &'static str {
    if t.s("status") != "needs_you" || t.s("kind") == "hire" || t.s("pending_allow").contains("trust:") || skipped(t.s("reason")) {
        return "";
    }
    if let Some(s) = suggestions(t) {
        return if s["answers"].as_array().is_some_and(|a| !a.is_empty()) {
            "answers"
        } else if !work::text(&s["explain"]).is_empty() || !work::text(&s["recommend"]).is_empty() {
            "permission"
        } else {
            ""
        };
    }
    if team.on("auto_approve") {
        ""
    } else if team.on("running") {
        "waiting"
    } else {
        "paused"
    }
}

/// Called by the scheduler: writes hints for one waiting item at a time. Skips trust and hire items (clear buttons
/// already), paused teams, and teams with auto-approval (the lead decides those).
pub fn suggest_sweep() {
    if !lock(&SUGGESTING).is_empty() {
        return;
    }
    let rows = q(
        "SELECT t.* FROM tasks t JOIN teams m ON m.id=t.team_id WHERE t.status='needs_you' AND m.auto_approve=0 AND (m.running=1 OR \
         t.go='1') AND t.kind!='hire' ORDER BY t.id",
        [],
    );
    let Some(t) = rows.into_iter().find(|t| !t.s("pending_allow").contains("trust:") && !skipped(t.s("reason")) && suggestions(t).is_none()) else { return };
    let id = t.id();
    lock(&SUGGESTING).insert(id);
    std::thread::spawn(move || {
        if let Err(e) = guarded(|| suggest(id)) {
            let _ = guarded(|| {
                db::log(&format!("Couldn't make suggested answers: {e}"), id);
                set_task(id, &[("suggestions", &json!({"for": t.s("reason")}).to_string())]); // empty: don't retry in a loop
            });
        }
        lock(&SUGGESTING).remove(&id);
    });
}

pub fn suggest(id: i64) {
    let t = get_task(id);
    let team = get_team(t.i("team_id"));
    let pend = pending(&t);
    let shape = if pend.is_empty() {
        "{\"answers\": [{\"answer\": \"a reply the user could send to the agent\", \"why\": \"one short line\"}]}\n(1 to 3 answers, best first)"
    } else {
        r#"{"explain": "one plain sentence: what this would do on the computer", "recommend": "approve" or "deny", "why": "one short line"}"#
    };
    let r = engine::run(Run {
        cwd: team.s("path").into(),
        prompt: format!(
            "Suggest how the user could answer an agent of their AI team. You only advise; the user decides.\n{}\n\n{}\n\nWrite for a \
             non-expert, short and plain. Recommend approve only if it is safe, reversible and the task needs it.\nReply with only JSON in a \
             ```json block:\n{shape}",
            situation(&t),
            asked(&t, &pend)
        ),
        plan: true,
        model: HINT_MODEL.into(),
        key: format!("suggest-{id}"),
        dirs: vec![t.s("workdir").into()],
        ..Default::default()
    });
    work::record(team.id(), "", &r, id, "auto");
    let d = work::parse_json(&r.text).unwrap_or(Value::Null);
    let cut = |v: &Value, n| head(&work::text(v), n).to_string();
    let mut s = json!({"for": t.s("reason")});
    if pend.is_empty() {
        let a = d["answers"].as_array().into_iter().flatten().filter(|a| !work::text(&a["answer"]).is_empty()).take(3);
        s["answers"] = a.map(|a| json!({"answer": cut(&a["answer"], 1000), "why": cut(&a["why"], 200)})).collect();
    } else {
        let mut rec = d["recommend"].as_str().filter(|r| ["approve", "deny"].contains(r)).unwrap_or("");
        if rec != "deny" && pend.iter().any(|p| never(p)) {
            rec = "check"; // never suggest approving what auto-approval would never allow
        }
        s["explain"] = json!(cut(&d["explain"], 300));
        s["recommend"] = json!(rec);
        s["why"] = json!(cut(&d["why"], 200));
    }
    if db::task(id).is_some() {
        set_task(id, &[("suggestions", &s.to_string())]);
    }
}

#[test]
fn never_and_levels() {
    for s in [
        "Bash(git push origin main)",
        "Bash(git -C fw push)",
        "Bash(git --no-pager -c a=\"b;c\" push origin main)",
        "PowerShell(& 'C:/Git/bin/git.exe' push)",
        "Bash(git reset -q --hard)",
        "Bash(rm -rf build)",
        "Read(.env)",
    ] {
        assert!(re(NEVER).is_match(s), "{s}");
    }
    assert!(!re(NEVER).is_match("Bash(idf.py build)") && !re(NEVER).is_match("Bash(make flash)") && !re(NEVER).is_match("Bash(git status)"));
    let row = |reason: &str, n: &str, pend: &str| {
        let mut r = Row::default();
        r.set("reason", reason);
        r.set("auto_n", n);
        r.set("pending_allow", pend);
        r
    };
    let hw = row("Is the hardware connected? COM?", "0", "[]");
    assert!(!lead_takes(&hw, 0) && !lead_takes(&hw, 1) && lead_takes(&hw, HARD));
    assert!(lead_takes(&row("Which port?", "0", "[]"), 1) && !lead_takes(&row("Which?", "3", "[]"), 1));
    assert!(!lead_takes(&row("x", "0", r#"["trust:C:/x"]"#), HARD));
    assert!(!lead_takes(&row("x", "0", r#"["mcp__jira__edit"]"#), 1) && lead_takes(&row("x", "0", r#"["Bash(ls)"]"#), 1));
    assert!(never("PowerShell") && never("PowerShell(Remove-Item x -Recurse)") && !never("PowerShell(Get-Date)"));
}
