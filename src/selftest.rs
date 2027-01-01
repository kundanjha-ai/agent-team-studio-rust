//! Offline check of the whole Studio with a fake AI (no tokens, no network): planning, permissions, reviews, questions,
//! budgets, meetings, chats, creating a team, team tests, schedules, skills; then every page and window is opened.
use crate::{
    alts, assistant, auto, chats, clone, creator,
    db::{self, NewTask, Row},
    engine::{self, Out, Run},
    images, lessons, meetings, scan, schedules, skills, solo, team as T, team_tests, together, trust,
    util::*,
    web, work,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::Ordering::SeqCst},
    time::{Duration, Instant},
};

/// Every fake call: (prompt, agent, read-only, model).
static CALLS: Mutex<Vec<(String, String, bool, String)>> = Mutex::new(Vec::new());
/// Set: what the next runs say, in place of the script below.
static SAY: Mutex<Option<String>> = Mutex::new(None);

/// Set: the next runs fail with this error.
static FAIL: Mutex<Option<String>> = Mutex::new(None);
/// While true, runs whose prompt has HOLD-ME in it keep working.
static HOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn block(v: Value) -> String {
    format!("```json\n{v}\n```")
}

fn script(r: &Run, out: &mut Out) -> String {
    let (p, first) = (r.prompt.as_str(), first_line(&r.prompt));
    let has = |s: &str| p.contains(s);
    if has("Plan only") && has("TWO BOARDS") {
        assert!(has("1. ") && has("MAIN side") && has("SENSOR side") && has("\"source\": 1") && has("read only for this task") && r.dirs.len() == 3, "{p}");
        let t = |title: &str, n: i64, on: Value| json!({"title": title, "owner": "dev", "source": n, "done_when": "works", "depends_on": on});
        return block(
            json!({"summary": "Interface: OTA_BEGIN", "tasks": [t("board esp", 1, json!([])), t("board sensor", 2, json!([0])), t("board notes", 3, json!([1]))]}),
        );
    }
    if first.contains("from your Team Lead: board ") {
        let at = |name: &str| PathBuf::from(r.dirs.iter().find(|d| d.contains(name)).unwrap_or_else(|| panic!("{name}: {:?}", r.dirs)));
        let closed = |name: &str| r.deny.iter().any(|d| d.starts_with("Edit(//") && d.contains(name));
        assert!(closed("proto"), "a read-only source is never open: {:?}", r.deny);
        if first.contains("board esp") {
            assert!(closed("sensor.studio") && !closed("esp.studio"), "{:?}", r.deny);
            write(at("esp.studio").join("ota.c"), "send OTA_BEGIN").unwrap();
        } else if first.contains("board sensor") {
            assert!(closed("esp.studio") && !closed("sensor.studio"), "{:?}", r.deny);
            assert_eq!(text_of(at("esp.studio").join("ota.c")), "send OTA_BEGIN", "it sees the other board's new code before you merge");
            write(at("sensor.studio").join("ota.c"), "wait OTA_BEGIN").unwrap();
        }
        return "Changed the interface: OTA_BEGIN".into();
    }
    if first.contains("from the user: solo skilled") {
        assert!(has("The user chose these skills") && has("- good: ") && r.dirs.iter().any(|d| Path::new(d).join("SKILL.md").exists()));
        assert!(r.deny.iter().any(|d| d.contains("skill_library")), "the agent can't change the library: {:?}", r.deny);
        return "Done.".into();
    }
    if first.contains("from the user: solo both") {
        assert!(r.allowed.iter().any(|a| a.contains("sensor.studio")) && r.deny.iter().any(|a| a.contains("proto")) && has("SENSOR side"));
        return "Done.".into();
    }
    if first.contains("from the user: solo") {
        assert!(r.agent.is_empty() && r.model == "sonnet" && !r.plan && has("NEEDS_YOU") && has("You work alone"));
        assert!(!has("ASK_TEAMMATE") && !has("REQUEST_TEAM") && !has("Your teammates"), "it never hears of a team");
        assert!(first.contains("folder") == r.allowed.iter().any(|a| a.starts_with("Edit(//") && a.ends_with("/solo-src/**)")), "{:?}", r.allowed);
        // even if it tries, nobody else is asked
        return if has("blue") || !first.contains("asks") { "Done.\nASK_TEAMMATE: dev: help".into() } else { "NEEDS_YOU: which colour?".into() };
    }
    if first.contains("Lead: probe hw") {
        assert!(has("NEEDS_HW"));
        return "Built OK.\nNEEDS_HW: listed serial ports, only COM14/COM15 (Bluetooth)".into();
    }
    if p.starts_with("Rewrite a person's rough description") {
        assert!(r.plan && has("mahabharat"));
        return "Goal\n- 2-minute Mahabharat video\nOpen questions\n- Which voice?".into();
    }
    if p.starts_with("Job for ") {
        // team tests: the agent can only read, and never sees the right result
        let only = r.only.expect("a test may only read");
        assert!(!["Bash", "Edit", "Write", "PowerShell"].iter().any(|t| only.contains(t)) && !has("SECRET-EXPECTED") && has("always name the file"));
        return "answer".into();
    }
    if p.starts_with("Mark one test") {
        assert!(r.only == Some(&[]) && has("SECRET-EXPECTED") && has("brick the board"));
        return if has("job unclear") {
            "no idea".into()
        } else {
            block(json!({"verdict": if has("job bad") { "fail" } else { "pass" }, "critical": has("job brick"), "why": "w"}))
        };
    }
    if has("in your team's chat") {
        assert!(r.plan);
        return format!("{} answers", if r.agent.is_empty() { "lead" } else { &r.agent });
    }
    if first.contains("from your Team Lead: check pins") {
        assert!(has("Your teammates") && has("- writer:"));
        return if has("GPIO 2") { "done with GPIO 2".into() } else { "need info\nASK_TEAMMATE: writer: which GPIO is the LED on?".into() };
    }
    if first.contains("from your Team Lead: Asked by dev") {
        return "GPIO 2".into();
    }
    if has("Plan only") && has("PROJECT") {
        return block(json!({"summary": "ota plan", "acceptance": ["boots new image"], "risks": ["brick"], "questions": [],
            "hire": [{"name": "dev-2", "copy_of": "dev", "why": "two parts in parallel"}],
            "tasks": [{"title": "define OTA frame", "owner": "Asha", "done_when": "spec", "depends_on": []},
                {"title": "implement OTA", "done_when": "works", "depends_on": [0], "subtasks": [
                    {"title": "download part", "owner": "dev", "done_when": "d", "depends_on": []}, {"title": "flash part", "owner": "dev-2", "done_when": "f", "depends_on": []}]}]}));
    }
    if first.contains("asks the other team") {
        return "REQUEST_TEAM: qa: HOLD-ME build it".into();
    }
    if has("Plan only") && has("needs a helper") {
        return block(
            json!({"hire": [{"name": "dev-3", "copy_of": "dev", "why": "more hands"}], "tasks": [{"title": "x", "owner": "dev-3", "done_when": "x"}]}),
        );
    }
    if has("Plan only") && has("vague thing") {
        return block(if has("User's answers") {
            json!({"tasks": [{"title": "do vague thing on esp32", "owner": "writer", "done_when": "x"}]})
        } else {
            json!({"questions": ["which board?"], "tasks": []})
        });
    }
    if has("As Team Lead, check") {
        assert!(r.plan);
        return "all parts fit".into();
    }
    if has("turned on auto-approval") {
        return block(if has("permissions") {
            json!({"decision": "allow", "allow": ["Bash(make flash)", "Bash(git push origin main)"], "why": "needed"})
        } else {
            json!({"decision": "answer", "answer": "use v2.0", "why": "ok"})
        });
    }
    if has("Suggest how the user could answer") {
        return block(if has("permissions") {
            json!({"explain": "pushes code to GitHub", "recommend": "approve", "why": "needed"})
        } else {
            json!({"answers": [{"answer": "use v2.0", "why": "latest"}, {"answer": "use v1.9", "why": "stable"}]})
        });
    }
    if has("You are the Studio Assistant") {
        assert!(has("fw"));
        return format!("Pausing it.\n{}", block(json!({"actions": [{"do": "pause_team", "team": "fw"}]})));
    }
    if has("sign off task") {
        return "VERDICT: APPROVE".into();
    }
    if has("approved this design") {
        assert!(r.mode == "acceptEdits" && r.resume == "s1");
        write(Path::new(&r.cwd).join(".claude/agents/jd-writer.md"), "---\nname: jd-writer\ndescription: d\ntools: Read\n---\nx").unwrap();
        return "Built 1 agent.".into();
    }
    if r.key.starts_with("create-") {
        assert!(r.plan, "the interview is read-only");
        if has("Make this team smaller") {
            assert!(r.resume == "s1" && has("jd-checker"), "it sees the design as edited");
            let mut d = work::parse_json(p.split("Merge teammates").next().unwrap()).unwrap();
            d["agents"].as_array_mut().unwrap().pop();
            d["summary"] = json!("smaller");
            return block(d);
        }
        assert!(r.resume == "s1" || has("exactly 2 teammates"), "the chosen size is in the first message");
        return if has("plant staff") {
            block(
                json!({"team_name": "hr", "summary": "s", "agents": [{"name": "jd-writer", "role": "JDs", "model": "haiku", "tools": ["Read", "Write"]}], "ask_first": [], "never": ["send email"],
                "good": ["clear duties"], "critical": ["invents a salary"], "pass_mark": "90%", "output_folders": ["reports/", "../x", ".claude", "C:/x", "/etc"]}),
            )
        } else {
            "What roles do you hire for?".into()
        };
    }
    if has("Plan only") {
        return block(if name_of(Path::new(&r.cwd)) == "qa" {
            json!([{"title": "test build", "owner": "tester", "done_when": "pass", "depends_on": []}])
        } else {
            json!([{"title": "write code", "owner": "dev", "done_when": "tests pass", "depends_on": []}, {"title": "release note", "owner": "writer", "done_when": "note exists", "depends_on": [0]},
                {"title": "pick version", "owner": "you", "done_when": "", "depends_on": []}])
        });
    }
    if p.starts_with("Review task") {
        return if has("Their report:\ndone\n") { "VERDICT: CHANGES - add a test" } else { "VERDICT: APPROVE" }.into();
    }
    if p.to_lowercase().contains("write minutes") || has("Write the minutes") {
        return format!("## Decisions\nShip.\n{}", block(json!([{"title": "tag build", "owner": "dev", "team": "fw", "done_when": "x"}])));
    }
    if has("meeting (round") {
        return format!("{}: on track", if r.agent.is_empty() { "lead" } else { &r.agent });
    }
    if first.contains("release note") {
        return if has("[you]") { "note written" } else { "NEEDS_YOU: which version number?" }.into();
    }
    if first.contains("write code") {
        if !r.allowed.iter().any(|a| a == "Bash(make flash)") {
            out.denials = vec![json!({"tool_name": "Bash", "tool_input": {"command": "make flash"}})];
        }
        return if has("add a test") { "fixed and tested" } else { "done" }.into();
    }
    if first.contains("need QA") {
        return if has("did tasks") { "got QA result" } else { "REQUEST_TEAM: qa: test build 1.8" }.into();
    }
    "ok".into()
}

fn fake(r: &Run) -> Out {
    lock(&CALLS).push((r.prompt.clone(), r.agent.clone(), r.plan, r.model.clone()));
    let mut out = Out { tokens: 100, cost: 0.001, session: "s1".into(), ..Default::default() };
    while r.prompt.contains("HOLD-ME") && HOLD.load(SeqCst) {
        std::thread::sleep(Duration::from_millis(5));
    }
    if let Some(e) = lock(&FAIL).clone() {
        return Out { error: e, ..out };
    }
    let said = lock(&SAY).clone();
    out.text = said.unwrap_or_else(|| script(r, &mut out));
    out
}

fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(20), "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn idle() -> bool {
    lock(&work::RUNNING).is_empty() && engine::live_all().is_empty() && db::num("SELECT COUNT(*) FROM tasks WHERE status IN ('running','review')", []) == 0
}

/// Runs the scheduler until nothing is left to start.
fn drain() {
    for _ in 0..50 {
        work::tick();
        until("runs to end", idle);
        work::claim_unassigned();
        if work::ready_tasks().is_empty() {
            return;
        }
    }
    panic!("the scheduler never ends");
}

fn quiet() {
    std::thread::sleep(Duration::from_millis(30)); // a thread just started
    until("the lead to finish", idle);
}

fn root() -> PathBuf {
    db::DATA_DIR.join("selftest")
}

fn mk_team(name: &str, agents: &[&str]) -> i64 {
    for a in agents {
        write(root().join(name).join(format!(".claude/agents/{a}.md")), format!("---\nname: {a}\ndescription: {a} agent\ntools: Read\n---\nbody")).unwrap();
    }
    db::ex("INSERT INTO teams(name,path,running) VALUES(?,?,1)", (name, root().join(name).to_string_lossy()))
}

fn add(tid: i64, title: &str, owner: &str) -> i64 {
    db::add_task(tid, NewTask { title, owner, ..Default::default() })
}

fn status(id: i64) -> String {
    db::get_task(id).s("status").to_string()
}

fn finished(id: i64) -> bool {
    ["done", "approved"].contains(&status(id).as_str())
}

fn wait_for_you(id: i64, reason: &str) {
    db::set_task(id, &[("status", "needs_you"), ("reason", reason)]);
}

fn say(text: Option<&str>) {
    *lock(&SAY) = text.map(str::to_string);
}

fn fail(error: Option<&str>) {
    *lock(&FAIL) = error.map(str::to_string);
}

/// Every prompt since call n that has this in it.
fn asked(n: usize, what: &str) -> usize {
    lock(&CALLS)[n..].iter().filter(|c| c.0.contains(what)).count()
}

/// The folder and branch an agent gets for this task, made like right before a run.
fn copy(id: i64) -> (String, String) {
    clone::prepare(&db::get_task(id)).unwrap();
    clone::folder(&db::get_task(id))
}

fn reply(id: i64, text: &str) {
    work::reply(id, text, "", "you").unwrap();
}

#[test]
fn whole_studio() {
    db::init();
    *lock(&engine::FAKE) = Some(Arc::new(fake));
    let fw = mk_team("fw", &["dev", "writer", "code-reviewer"]);
    db::ex("UPDATE teams SET lead_model='sonnet' WHERE id=?", [fw]);
    tasks(fw);
    let qa = groups_and_meetings(fw);
    create_team();
    chat(fw);
    planning(fw);
    approvals(fw);
    facts_and_requests(fw);
    tests_and_schedules(fw);
    several_together();
    solo_tasks();
    my_tasks();
    git(fw);
    two_boards(fw);
    library(fw, qa);
    let google = || crate::ai::add("Google", "agy", "", "");
    assert!(google().is_ok() && google().is_err()); // one login per computer
    // a new account never gets the login folder of a removed one
    let home = |id: i64| PathBuf::from(crate::ai::get(id).unwrap().s("home"));
    let codex = || crate::ai::add("Work", "codex", "", "").unwrap();
    let (first, second) = (codex(), codex());
    let old = home(second);
    write(old.join("auth.json"), "login").unwrap();
    crate::ai::remove(second);
    let third = codex();
    assert!(third > second && home(third) != old && !home(third).join("auth.json").exists() && old.join("auth.json").exists());
    std::fs::create_dir_all(old.with_file_name(format!("codex-{}", third + 1))).unwrap(); // left by an older version
    let fourth = codex();
    assert!(home(fourth).ends_with(format!("codex-{fourth}-2")));
    [first, third, fourth].into_iter().for_each(crate::ai::remove);
    screens(fw, qa);
}

/// One agent alone: no plan, no review, no teammates; it waits for your approval and is no team in any list.
fn solo_tasks() {
    let post = |url: &str, body: &str| web::dispatch(true, url, "", false, body.as_bytes()).code;
    let page = |url: &str| String::from_utf8_lossy(&web::dispatch(false, url, "", false, b"").body).into_owned();
    let last = || db::num("SELECT MAX(id) FROM tasks", []);
    assert!(page("/solo").contains("No solo tasks yet") && solo::home().is_none());
    assert_eq!((post("/do/solo/save/0", "title="), post("/do/solo/save/0", "title=x&workdir=Z%3A%2Fnot-there")), (400, 400));
    let n = lock(&CALLS).len();
    assert_eq!(post("/do/solo/save/0", "title=solo+mail&description=be+kind&trust=1"), 200);
    let (a, home) = (last(), solo::home().expect("made with the first task"));
    assert!(solo::trusted() && T::agents(home.s("path")).is_empty());
    drain();
    let t = db::get_task(a);
    assert!(t.s("status") == "done" && t.s("owner") == solo::WHO && t.s("output").contains("Done."), "{t:?}");
    assert_eq!((lock(&CALLS).len() - n, last()), (1, a), "one AI run, and no task for anyone else");
    // a question comes to you and your answer goes back to the same agent; a folder you gave may be changed
    let src = root().join("solo-src");
    std::fs::create_dir_all(&src).unwrap();
    assert_eq!(post("/do/solo/save/0", &format!("title=solo+asks+in+a+folder&workdir={}", quote(&src.to_string_lossy(), ""))), 200);
    let b = last();
    drain();
    assert_eq!((status(b).as_str(), db::get_task(b).s("reason")), ("needs_you", "which colour?"));
    reply(b, "blue");
    drain();
    assert_eq!(status(b), "done");
    assert_eq!(post(&format!("/do/solo/save/{b}"), "title=solo+renamed"), 200);
    let t = db::get_task(b);
    assert_eq!((t.s("title"), t.s("owner")), ("solo renamed", solo::WHO));
    assert!(page(&format!("/task/{b}")).contains(&format!("/do/task/ok/{b}")) && !page(&format!("/task/{b}")).contains("Send to"));
    assert_eq!(post(&format!("/do/task/ok/{b}"), ""), 200);
    assert_eq!(status(b), "approved");
    // the window of a solo task can't change a team's task, and no list of teams shows the solo row
    let other = db::num("SELECT MAX(id) FROM tasks WHERE owner!=?", [solo::WHO]);
    assert_ne!(post(&format!("/do/solo/save/{other}"), "title=x"), 200);
    let id = home.id();
    for list in ["/", "/teams"] {
        let html = page(list);
        assert!(!html.contains(&format!("/team/{id}\"")) && !html.contains(&format!("/team/{id}/")), "{list} shows it as a team");
    }
    assert!(page(&format!("/team/{id}/members")).contains("solo mail"), "its address opens the solo page");
    // a token limit pauses it and says why; a new task starts it again
    db::ex("UPDATE teams SET running=0 WHERE solo=1", []);
    assert!(page("/solo").contains("Solo tasks are paused"));
    assert_eq!(post("/do/solo/save/0", "title=solo+again"), 200);
    drain();
    assert_eq!(status(last()), "done");
}

/// "My tasks": your requests with the lead's tasks inside, your own list, and the times of both.
fn my_tasks() {
    let tid = mk_team("mine", &["dev"]);
    db::ex("UPDATE teams SET running=0 WHERE id=?", [tid]);
    let post = |url: String, body: &str| web::dispatch(true, &url, "", false, body.as_bytes()).code;
    let page = |q: &str| String::from_utf8_lossy(&web::dispatch(false, &format!("/team/{tid}"), q, false, b"").body).into_owned();
    let ran = lock(&CALLS).len();
    // your own list: no agent gets it, whatever runs
    assert_eq!((post(format!("/do/mine/keep/{tid}"), "todo="), post(format!("/do/mine/keep/{tid}"), "todo=buy+a+cable")), (400, 200));
    let todo = || db::one("SELECT * FROM todos WHERE team_id=?", [tid]);
    let own = todo().unwrap();
    assert!(own.f("created") > 0.0 && page("").contains("buy a cable") && !page("show=team").contains("buy a cable"));
    assert_eq!(db::num("SELECT COUNT(*) FROM tasks WHERE team_id=?", [tid]), 0);
    assert_eq!(post(format!("/do/mine/tick/{}", own.id()), ""), 200);
    assert!(todo().unwrap().f("done") > 0.0 && page("").contains(". Done "));
    post(format!("/do/mine/tick/{}", own.id()), "");
    assert_eq!(post(format!("/do/mine/save/{}", own.id()), "todo=buy+two&due=2030-01-02"), 200);
    // given to the team it becomes a request that the lead plans
    assert_eq!(post(format!("/do/mine/hand/{}", own.id()), ""), 200);
    let t = work::requests(tid).remove(0);
    assert!(todo().is_none() && (t.s("title"), t.s("due"), t.s("reason")) == ("buy two", "2030-01-02", work::PLAN_WAIT), "{t:?}");
    assert_eq!(lock(&CALLS).len(), ran, "no AI ran");
    // the lead's task is inside the request; every change of status has its time
    let a = t.id();
    let b = db::add_task(tid, NewTask { title: "part one", owner: "dev", parent: a, ..Default::default() });
    for (id, st) in [(a, "running"), (b, "running"), (b, "needs_you")] {
        db::set_task(id, &[("status", st), ("reason", "which cable?")]);
    }
    let html = page("");
    assert!(html.contains("part one") && html.contains("Started ") && html.contains("Waiting for you since ") && html.contains("which cable?"));
    assert!(page("show=team").contains(&format!("for your task #{a}")));
    assert_eq!(post(format!("/do/mine/close/{a}"), ""), 400, "not finished");
    db::set_task(b, &[("status", "done")]);
    db::set_task(b, &[("status", "done")]);
    db::ex("UPDATE teams SET review_flow='me' WHERE id=?", [tid]);
    db::set_task(a, &[("status", "done")]);
    let of_b: Vec<String> = db::times(&[b]).iter().map(|p| p.s("status").to_string()).collect();
    assert_eq!(of_b, ["running", "needs_you", "done"], "the same status again is no change");
    assert!((now() - db::times(&[b])[0].f("ts")).abs() < 60.0, "the database and the Studio use the same clock");
    // it stays until you close it; closing is also your final approval, and new work opens it again
    let ready = "Ready for your check";
    assert!(page("").contains(ready) && page("").contains("Finished "));
    assert_eq!(post(format!("/do/mine/close/{a}"), ""), 200);
    assert!(status(a) == "approved" && page("").contains("Closed (1)") && !page("").contains(ready));
    post(format!("/do/mine/open/{a}"), "");
    assert!(page("").contains(ready));
    post(format!("/do/mine/close/{a}"), "");
    std::thread::sleep(Duration::from_millis(20));
    db::set_task(b, &[("status", "running")]);
    db::set_task(b, &[("status", "done")]);
    assert!(page("").contains(ready), "worked on again after you closed it");
    // finished before times were saved: closed, not a pile of things to check
    db::ex("DELETE FROM times", []);
    assert!(page("").contains("Closed (1)"));
    db::set_task(b, &[("status", "stopped")]);
    work::delete(a);
    assert_eq!(db::num("SELECT COUNT(*) FROM times WHERE task_id IN (?,?)", [a, b]), 0);
    post(format!("/do/mine/keep/{tid}"), "todo=x");
    work::remove_team(tid);
    assert!(todo().is_none());
}

/// One project over two Git projects (and one to read only): a task per board, own copies, checked and merged together.
fn two_boards(fw: i64) {
    let d = root().join("boards");
    let run = |at: &Path, args: &[&str]| {
        let o = std::process::Command::new("git").arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    let at = |n: &str| d.join(n);
    for n in ["esp", "sensor", "proto"] {
        write(at(n).join("a.c"), "x").unwrap();
        run(&at(n), &["init", "-b", "main"]);
        run(&at(n), &["add", "."]);
        run(&at(n), &["commit", "-m", "x"]);
    }
    let q = |n: &str| quote(&at(n).to_string_lossy(), "");
    let post = |url: &str, body: &str| {
        let a = web::dispatch(true, url, "", false, body.as_bytes());
        (a.code, String::from_utf8_lossy(&a.body).into_owned())
    };
    let page = |url: &str| String::from_utf8_lossy(&web::dispatch(false, url, "", false, b"").body).into_owned();
    let base = format!("title=OTA+fix&description=TWO+BOARDS&about=MAIN+side&workdir={}", q("esp"));
    let new = format!("/do/task/project?team={fw}");
    let (new, team) = new.split_once('?').unwrap();
    let make = |more: &str| {
        let a = web::dispatch(true, new, team, false, format!("{base}{more}").as_bytes());
        (a.code, String::from_utf8_lossy(&a.body).into_owned())
    };
    for (more, why) in [
        (format!("&src1={}", q("sensor")), "Write what source 2 is"),
        ("&src1=&src_about1=SENSOR".to_string(), "Choose the folder of source 2"),
        (format!("&src1={}&src_about1=same", q("esp")), "twice"),
        ("&src1=Z%3A%2Fnone&src_about1=x".to_string(), "Folder not found"),
    ] {
        let (code, text) = make(&more);
        assert!(code == 400 && text.contains(why), "{code} {text}");
    }
    db::ex("UPDATE teams SET running=1, auto_approve=0 WHERE id=?", [fw]);
    let (code, text) = make(&format!("&src1={}&src_about1=SENSOR+side&src2={}&src_about2=the+messages&src_ro2=1", q("sensor"), q("proto")));
    assert_eq!(code, 200, "{text}");
    let id = db::num("SELECT MAX(id) FROM tasks WHERE kind='project'", []);
    until("the plan", || work::plan_waits(&db::get_task(id)));
    quiet();
    assert!(page(&format!("/task/{id}")).contains("changes sensor"), "the plan says which source each task changes");
    work::decide_plan(id, "approve", "").unwrap();
    let kids = db::q("SELECT * FROM tasks WHERE parent=? ORDER BY id", [id.to_string()]);
    assert_eq!(kids.iter().map(|k| k.i("only")).collect::<Vec<_>>(), [1, 2, 0], "no task may be given the read-only source");
    drain();
    assert!(kids.iter().all(|k| finished(k.id())) && finished(id), "{:?}", db::q("SELECT id,status,reason FROM tasks WHERE parent=?", [id.to_string()]));
    // both boards changed in their copies only; the one to read has no copy
    let (esp, sensor) = (clone::Part(id, 0), clone::Part(id, 1));
    assert_eq!(clone::waiting(id), [esp, sensor]);
    assert!(!at("esp").join("ota.c").exists() && !at("sensor").join("ota.c").exists() && !d.join("proto.studio").exists());
    assert!(clone::changes(esp).unwrap().stat.contains("ota.c") && clone::changes(sensor).unwrap().commits.len() == 1);
    let html = page(&format!("/part/changes/{id}"));
    assert!(html.contains("Merge all") && html.contains("in esp") && html.contains("in sensor"), "{html}");
    assert!(page(&format!("/dlg/git/merge/{id}/1")).contains("without the other"));
    assert!(clone::change_sources(id, "").unwrap_err().contains("Merge or discard it"), "a source with work in it can't be dropped");
    // one board clashes: neither is merged
    write(at("sensor").join("ota.c"), "mine").unwrap();
    run(&at("sensor"), &["add", "."]);
    run(&at("sensor"), &["commit", "-m", "mine"]);
    let e = clone::merge_all(id).unwrap_err();
    assert!(e.starts_with("Nothing was merged. sensor") && !at("esp").join("ota.c").exists() && clone::waiting(id).len() == 2, "{e}");
    run(&at("sensor"), &["reset", "--hard", "HEAD~1"]);
    let (code, text) = post(&format!("/do/changes/merge-all/{id}"), "");
    assert_eq!(code, 200, "{text}");
    assert_eq!((text_of(at("esp").join("ota.c")), text_of(at("sensor").join("ota.c"))), ("send OTA_BEGIN".into(), "wait OTA_BEGIN".into()));
    assert!(clone::waiting(id).is_empty() && run(&at("sensor"), &["branch"]) == "* main");
    // two folders of one Git project share one copy, and merging one alone warns about the other
    write(at("esp").join("sub/b.c"), "x").unwrap();
    run(&at("esp"), &["add", "."]);
    run(&at("esp"), &["commit", "-m", "sub"]);
    let (e, k, s) = (at("esp").to_string_lossy().to_string(), at("sensor").to_string_lossy().to_string(), at("esp").join("sub").to_string_lossy().to_string());
    let src = json!([{"folder": k, "about": "k", "ro": false}, {"folder": s, "about": "s", "ro": false}]).to_string();
    let t = db::add_task(fw, NewTask { title: "shared", owner: "writer", workdir: &e, sources: &src, ..Default::default() });
    let main = copy(t).0;
    let more = clone::others(&db::get_task(t));
    assert_eq!(path_key(&more[1].path), path_key(Path::new(&main).join("sub").to_string_lossy().as_ref()));
    assert_eq!(clone::waiting(t).len(), 2);
    write(Path::new(&main).join("n.c"), "1").unwrap();
    clone::save(&db::get_task(t), "n").unwrap();
    clone::merge(t).unwrap();
    assert!(page(&format!("/part/changes/{t}")).contains("already merged or discarded"));
    clone::discard(clone::Part(t, 1)).unwrap();
    db::set_task(t, &[("status", "cancelled")]);
    // a solo task: one agent may change every source that is not read only
    let body = format!("title=solo+both&workdir={}&src1={}&src_about1=SENSOR+side&src2={}&src_about2=p&src_ro2=1", q("esp"), q("sensor"), q("proto"));
    assert_eq!(post("/do/solo/save/0", &body).0, 200);
    let solo = db::num("SELECT MAX(id) FROM tasks", []);
    drain();
    assert_eq!(status(solo), "done", "{:?}", db::get_task(solo));
    assert!(page("/dlg/solo/new").contains("Same as last time") && page(&format!("/dlg/task/edit/{solo}")).contains("SENSOR side"));
    let last = web::dispatch(true, "/do/sources/last", &format!("team={}", solo::home().unwrap().id()), false, b"");
    assert!(last.code == 200 && String::from_utf8_lossy(&last.body).contains("SENSOR side"));
    clone::waiting(solo).into_iter().for_each(|p| drop(clone::discard(p).unwrap()));
}

/// Real Git on throwaway projects: branches, the copy per request, merge and push, and everything they must refuse.
fn git(fw: i64) {
    let d = root().join("git");
    let (src, mine) = (d.join("src"), d.join("mine"));
    let run = |at: &Path, args: &[&str]| {
        let o = std::process::Command::new("git").arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    let has = |at: &Path, b: &str| run(at, &["branch", "--format=%(refname:short)"]).lines().any(|x| x == b);
    let no = |r: Res<String>, why: &str| {
        let e = r.expect_err(why);
        assert!(e.contains(why), "{e}");
    };
    write(src.join("a.c"), "x").unwrap();
    run(&src, &["init", "-b", "main"]);
    run(&src, &["add", "."]);
    run(&src, &["commit", "-m", "x"]);
    run(&d, &["clone", "-q", "src", "mine"]);
    let f = mine.to_string_lossy().to_string();

    // branches: new ones come with Get latest, and nothing of yours is mixed up or lost
    assert!(clone::state(&root().join("fw").to_string_lossy()).is_none());
    run(&src, &["switch", "-c", "feature/x"]);
    write(src.join("new.c"), "1").unwrap();
    run(&src, &["add", "."]);
    run(&src, &["commit", "-m", "from a teammate"]);
    run(&src, &["switch", "main"]);
    assert_eq!(clone::state(&f).unwrap().branches, ["main"]);
    assert_eq!(clone::latest(&f).unwrap(), "You have the latest code.");
    let s = clone::state(&f).unwrap();
    assert!(s.branches.len() == 2 && s.branches.contains(&"feature/x".to_string()) && s.current == "main" && s.changed == 0);
    assert_eq!(clone::switch(&f, "feature/x").unwrap(), "Now on feature/x.");
    let teammate = |text: &str| {
        run(&src, &["switch", "feature/x"]);
        write(src.join("new.c"), text).unwrap();
        run(&src, &["commit", "-am", "more"]);
        run(&src, &["switch", "main"]);
    };
    teammate("2");
    assert_eq!(clone::latest(&f).unwrap(), "Got 1 new commit(s).");
    assert_eq!(text_of(mine.join("new.c")), "2");
    write(mine.join("new.c"), "mine").unwrap();
    no(clone::switch(&f, "main"), "not committed");
    teammate("3");
    no(clone::latest(&f), "Commit yours first");
    run(&mine, &["commit", "-am", "mine"]);
    no(clone::latest(&f), "never merges");
    assert_eq!(text_of(mine.join("new.c")), "mine");
    no(clone::switch(&f, "--orphan=x"), "does not exist");
    let busy = db::add_task(fw, NewTask { title: "busy", workdir: &f, ..Default::default() });
    db::set_task(busy, &[("status", "running")]);
    no(clone::switch(&f, "main"), &format!("#{busy}"));
    db::set_task(busy, &[("status", "cancelled")]);
    assert_eq!(clone::switch(&f, "main").unwrap(), "Now on main.");

    // a request works in its own copy; your folder changes only when you merge
    let r = db::add_task(fw, NewTask { title: "add led blink", owner: "writer", workdir: &f, ..Default::default() });
    let k = db::add_task(fw, NewTask { title: "write blink", owner: "writer", workdir: &f, parent: r, ..Default::default() });
    let (w, b) = copy(k);
    assert!(b == format!("studio/task-{r}") && Path::new(&w).is_dir() && path_key(&w) != path_key(&f), "{w} {b}");
    assert_eq!(clone::folder(&db::get_task(r)).1, b);
    let wt = PathBuf::from(db::get_task(r).s("worktree"));
    write(wt.join("blink.c"), "blink").unwrap();
    write(wt.join("fw/build/app.bin"), "b").unwrap();
    write(wt.join("fw/build/CMakeCache.txt"), "").unwrap(); // CMake's output: left out
    write(wt.join("build/gen.py"), "mine").unwrap(); // just a folder with that name: work
    assert_eq!(clone::save(&db::get_task(k), "Task: blink").unwrap(), format!("Saved 2 changed file(s) as a commit on {b}."));
    assert!(clone::save(&db::get_task(k), "again").is_none() && !mine.join("blink.c").exists());
    let c = clone::changes(r).unwrap();
    assert!(c.commits.len() == 1 && c.stat.contains("blink.c") && !c.diff.contains("app.bin") && c.base == "main");
    db::set_task(k, &[("status", "running")]);
    no(clone::merge(r), "still working");
    no(clone::discard(r), "still working");
    db::set_task(k, &[("status", "done")]);
    run(&mine, &["switch", "feature/x"]);
    no(clone::merge(r), "Switch it to main");
    run(&mine, &["switch", "main"]);
    write(mine.join("a.c"), "dirty").unwrap();
    no(clone::merge(r), "not committed");
    run(&mine, &["checkout", "--", "a.c"]);
    write(wt.join("late.c"), "not saved").unwrap();
    write(wt.join("blink.c"), "changed").unwrap();
    no(clone::merge(r), "2 file(s) in the copy are not committed");
    assert!(wt.join("late.c").exists() && !mine.join("blink.c").exists() && clone::changes(r).unwrap().dirty == 2);
    std::fs::remove_file(wt.join("late.c")).unwrap();
    write(wt.join("blink.c"), "blink").unwrap();
    assert!(
        clone::merge(r).unwrap().starts_with("Merged into main")
            && mine.join("build/gen.py").exists()
            && text_of(mine.join("blink.c")) == "blink"
            && !wt.exists()
    );
    assert!(clone::changes(r).is_none() && run(&src, &["ls-files"]) == "a.c", "a merge is never pushed");
    no(clone::merge(r), "no branch copy");

    // a clash merges nothing and leaves your folder clean
    let r3 = db::add_task(fw, NewTask { title: "clash", owner: "writer", workdir: &f, ..Default::default() });
    let w3 = PathBuf::from(copy(r3).0);
    write(w3.join("a.c"), "theirs").unwrap();
    clone::save(&db::get_task(r3), "theirs").unwrap();
    write(mine.join("a.c"), "yours").unwrap();
    run(&mine, &["commit", "-am", "yours"]);
    no(clone::merge(r3), "nothing was merged");
    assert!(text_of(mine.join("a.c")) == "yours" && clone::state(&f).unwrap().changed == 0 && w3.exists());
    clone::discard(r3).unwrap();

    // push: only under a new name of its own, which then stays
    let r2 = db::add_task(fw, NewTask { title: "APP-12: Export report, send!", owner: "writer", workdir: &f, ..Default::default() });
    let w2 = PathBuf::from(copy(r2).0);
    write(w2.join("t.c"), "t").unwrap();
    clone::save(&db::get_task(r2), "t").unwrap();
    for (name, why) in [
        ("bad name", "valid branch name"),
        ("", "valid branch name"),
        ("--force", "valid branch name"),
        ("main", "own branch"),
        ("feature/master", "own branch"),
        ("feature/x", "already exists"),
    ] {
        no(clone::push(r2, name), why);
    }
    let name = "feature/APP-12-export-report";
    assert!(clone::push(r2, name).unwrap().starts_with(&format!("Pushed as {name}")) && has(&src, name));
    assert_eq!(clone::suggest_name(r2), ("feature".into(), name.into()));
    write(w2.join("t.c"), "t2").unwrap();
    clone::save(&db::get_task(r2), "t2").unwrap();
    assert!(clone::push(r2, "other/name").unwrap().starts_with(&format!("Pushed as {name}")) && !has(&src, "other/name"));
    assert_eq!(run(&src, &["rev-parse", name]), run(&w2, &["rev-parse", "HEAD"]));
    assert_eq!(clone::discard(r2).unwrap(), format!("Discarded studio/task-{r2}."));
    assert!(!w2.exists() && !has(&mine, &format!("studio/task-{r2}")) && has(&src, name));
    for id in [r, r2, r3] {
        db::set_task(id, &[("status", "cancelled")]);
    }

    // a deleted task's number is not used again, and a copy it left behind is never taken over
    let new = |title: &str, at: &str| db::add_task(fw, NewTask { title, owner: "writer", workdir: at, ..Default::default() });
    let gone = new("deleted", &f);
    let left = PathBuf::from(copy(gone).0);
    work::delete(gone);
    let next = new("next", &f);
    assert!(next > gone && left.exists());
    run(&mine, &["branch", &format!("studio/task-{next}")]);
    write(mine.with_file_name("mine.studio").join(next.to_string()).join("old.c"), "old").unwrap();
    let (dir, br) = copy(next);
    assert!(br == format!("studio/task-{next}-2") && dir.ends_with(&format!("{next}-2")), "{dir} {br}");
    // its copy was deleted by hand: made again on the same branch, with the work on it
    write(Path::new(&dir).join("kept.c"), "kept").unwrap();
    clone::save(&db::get_task(next), "kept").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let (dir, again) = copy(next);
    assert!(again == br && Path::new(&dir).join("kept.c").exists() && path_key(&dir) != path_key(&f), "{dir}");
    clone::discard(next).unwrap();
    // no copy possible: nothing runs, and your folder stays as it is
    run(&d, &["clone", "-q", "src", "blocked"]);
    write(d.join("blocked.studio"), "a file where the copies go").unwrap();
    let b = new("no copy", &d.join("blocked").to_string_lossy());
    let n = lock(&CALLS).len();
    drain();
    let x = db::get_task(b);
    assert!(x.s("status") == "needs_you" && x.s("reason").starts_with(work::COPY_ASK) && asked(n, "from your Team Lead: no copy") == 0, "{x:?}");
    for id in [next, b] {
        work::cancel(id);
    }

    // looks stuck: nothing happened for a while; Restart puts it back in To do
    let s = add(fw, "hung task", "writer");
    db::set_task(s, &[("status", "running")]);
    db::log("Bash: idf.py build", s);
    assert!(!work::stuck(now()).iter().any(|x| x.0.id() == s));
    let hit = work::stuck(now() + 24.0 * 3600.0);
    assert!(hit.iter().any(|x| x.0.id() == s && x.2 == "Bash: idf.py build"));
    assert!(work::restart(s).unwrap().starts_with("Restarted") && status(s) == "todo");
    no(work::restart(s), "not working");
    db::set_task(s, &[("status", "cancelled")]);
}

fn tasks(fw: i64) {
    let ids = work::plan(fw, work::Goal { text: "ship 1.8", ..Default::default() });
    assert!(ids.len() == 3 && status(ids[2]) == "needs_you", "a task for 'you' waits for you");
    let last = lock(&CALLS).last().cloned().unwrap();
    assert!(last.2 && last.1.is_empty() && last.3 == "sonnet", "the lead plans read-only on its model");
    drain();
    let t = db::get_task(ids[0]);
    assert!(t.s("status") == "needs_you" && t.list("pending_allow") == ["Bash(make flash)"], "{t:?}");
    assert_eq!(status(ids[1]), "todo", "a dependent task waits");
    work::approve(ids[0]).unwrap();
    drain();
    assert!(finished(ids[0]), "changes asked by the reviewer were made: {:?}", db::get_task(ids[0]));
    assert!(status(ids[1]) == "needs_you" && db::get_task(ids[1]).s("reason").contains("version"));
    reply(ids[1], "1.8.0");
    reply(ids[2], "use 1.8.0");
    assert!(finished(ids[2]), "a decision is done by your reply");
    drain();
    assert!(finished(ids[1]));
    // the budget pauses the team
    db::ex("UPDATE teams SET budget_tokens=1 WHERE id=?", [fw]);
    let x = add(fw, "extra", "dev");
    work::tick();
    assert!(status(x) == "todo" && !db::get_team(fw).on("running"));
    db::ex("UPDATE teams SET budget_tokens=0, running=1 WHERE id=?", [fw]);
    work::cancel(x);
    // teammates ask each other; the answer comes back and both show in the group chat
    let cp = add(fw, "check pins", "dev");
    drain();
    let helper = db::one("SELECT * FROM tasks WHERE origin=?", [format!("teammate:{cp}")]).unwrap();
    assert!(helper.s("owner") == "writer" && finished(cp) && db::get_task(cp).s("output").contains("GPIO 2"));
    let said = chats::messages(chats::team_chat(fw), 60);
    assert!(
        said.iter().any(|m| m.s("who") == "dev" && m.s("text").contains("@writer"))
            && said.iter().any(|m| m.s("who") == "writer" && m.s("text").contains("GPIO 2"))
    );
    let bad = add(fw, "check pins", "writer");
    assert!(work::ask_teammate(bad, &[("nobody".into(), "hi".into())]).unwrap_err().contains("nobody"));
    work::cancel(bad);
    // a free teammate whose role fits takes an unassigned task; the reviewer never does
    let (doc, other, third) = (add(fw, "writer: update the docs", ""), add(fw, "something vague", ""), add(fw, "one more", ""));
    work::claim_unassigned();
    assert_eq!([doc, other, third].map(|i| db::get_task(i).s("owner").to_string()), ["writer", "dev", ""]);
    drain();
    assert!(finished(third));
    // untrusted folder: the task waits, approving trusts it (never the real config in tests)
    let ut = add(fw, "needs trust", "writer");
    let path = db::get_team(fw).s("path").to_string();
    write(Path::new(&path).join(".claude/settings.json"), "{}").unwrap();
    db::set_task(ut, &[("status", "needs_you"), ("pending_allow", &json!([format!("trust:{path}")]).to_string())]);
    assert!(!trust::trusted(&path, &trust::config()));
    work::approve(ut).unwrap();
    assert!(trust::trusted(&path, &trust::config()) && status(ut) == "todo");
    work::cancel(ut);
    // the review flows
    for (flow, by_lead) in [("me", false), ("lead_me", true)] {
        db::ex("UPDATE teams SET review_flow=? WHERE id=?", (flow, fw));
        let n = lock(&CALLS).len();
        let r = add(fw, "small fix", "writer");
        drain();
        assert!(status(r) == "done" && lock(&CALLS)[n..].iter().any(|c| c.0.contains("sign off task")) == by_lead);
        work::approve_final(r);
        assert_eq!(status(r), "approved");
    }
    db::ex("UPDATE teams SET review_flow='agents' WHERE id=?", [fw]);
    // an automatic run review that fails is not started again and again
    db::ex("UPDATE teams SET run_review=? WHERE id=?", (now(), fw));
    let r = add(fw, "reviewed once", "writer");
    drain();
    let n = lock(&CALLS).len();
    fail(Some("exit code 1"));
    for _ in 0..3 {
        lessons::sweep();
        until("the run review", || db::get_task(r).s("run_review") != lessons::PENDING && !engine::busy(&format!("lessons-{r}")));
        std::thread::sleep(Duration::from_millis(30));
    }
    fail(None);
    assert_eq!((asked(n, "Review how this finished"), db::get_task(r).s("run_review")), (1, lessons::FAILED));
    db::ex("UPDATE teams SET run_review=0 WHERE id=?", [fw]);
}

fn groups_and_meetings(fw: i64) -> i64 {
    let (g, qa) = (db::group_id("eng").unwrap(), mk_team("qa", &["tester"]));
    db::ex("UPDATE teams SET group_id=? WHERE id IN (?,?)", [g, fw, qa]);
    let y = add(fw, "need QA for 1.8", "dev");
    drain();
    assert!(finished(y) && db::one("SELECT origin FROM tasks WHERE team_id=?", [qa]).unwrap().s("origin").contains("request from team 'fw'"));
    // cancelled or paused while the other team's lead was planning: it stays so, and that team gets no work
    for pause in [false, true] {
        HOLD.store(true, SeqCst);
        let y = add(fw, "asks the other team", "dev");
        work::tick();
        until("the other lead", || engine::busy(&format!("plan-{qa}-0")));
        if pause {
            work::pause(y).map(drop).unwrap()
        } else {
            work::cancel(y)
        }
        HOLD.store(false, SeqCst);
        until("the run to end", || lock(&work::RUNNING).is_empty());
        let made = db::q("SELECT * FROM tasks WHERE team_id=? AND origin LIKE ?", (qa, format!("%task #{y}")));
        assert!(!made.is_empty() && made.iter().all(|t| t.s("status") == "cancelled"), "{made:?}");
        assert!(if pause { work::is_paused(&db::get_task(y)) } else { status(y) == "cancelled" }, "{:?}", db::get_task(y));
        work::cancel(y);
    }
    db::ex("UPDATE groups SET budget_tokens=10 WHERE id=?", [g]);
    assert!(work::over_budget(&db::get_team(qa)).starts_with("group"));
    db::ex("UPDATE groups SET budget_tokens=0 WHERE id=?", [g]);
    let m = meetings::create("standup", "status of 1.8", &[(fw, "lead".into()), (fw, "dev".into())], fw, 0, 2, 100_000);
    meetings::say(m, "You", "please be brief");
    meetings::run(m);
    let x = meetings::get(m).unwrap();
    assert!(x.s("status") == "done" && x.json("transcript").as_array().unwrap().len() == 5 && x.s("minutes").contains("Decisions"), "{x:?}");
    assert_eq!(db::one("SELECT owner FROM tasks WHERE origin=?", [format!("action item from meeting #{m}")]).unwrap().s("owner"), "dev");
    let m2 = meetings::create("kickoff", "2.0", &[(fw, "lead".into()), (qa, "lead".into())], 0, g, 3, 250);
    meetings::run(m2);
    assert!(meetings::get(m2).unwrap().s("transcript").contains("Token cap"));
    // closed during a meeting: it has ended, and what was said stays
    for st in ["running", "stopping"] {
        db::ex("UPDATE meetings SET status=? WHERE id=?", (st, m2));
        meetings::recover();
        let x = meetings::get(m2).unwrap();
        assert!(x.s("status") == "done" && x.s("transcript").contains("Token cap") && x.s("transcript").contains("was closed"), "{x:?}");
    }
    qa
}

fn create_team() {
    assert!(creator::rewrite("make videos of the mahabharat story", "small").unwrap().starts_with("Goal"));
    let id = creator::start("new-hr-team", "guided", "small", "I'm in HR").unwrap();
    until("the interview", || creator::get(id).unwrap().s("status") == "interview");
    quiet();
    creator::reply(id, "plant staff");
    until("the design", || creator::get(id).unwrap().s("status") == "proposal");
    quiet();
    let mut d = creator::get(id).unwrap().json("proposal");
    d["agents"].as_array_mut().unwrap().push(json!({"name": "jd-checker", "role": "checks", "model": "haiku", "tools": ["Read"]}));
    creator::smaller(id, &d);
    until("the smaller design", || creator::get(id).unwrap().json("proposal")["summary"] == "smaller");
    quiet();
    let mut d = creator::get(id).unwrap().json("proposal");
    assert_eq!(d["agents"].as_array().unwrap().len(), 1);
    d["agents"][0]["model"] = json!("sonnet");
    d["trust"] = json!(true);
    // a build that fails half-way is no ready team, also when some agents are there already
    let half = PathBuf::from(creator::get(id).unwrap().s("folder")).join(".claude/agents/jd-writer.md");
    write(&half, "---\nname: jd-writer\ndescription: d\ntools: Read\n---\nx").unwrap();
    fail(Some("exit code 1"));
    creator::build(id, d.clone());
    until("the failed build", || creator::get(id).unwrap().s("status") != "building");
    fail(None);
    let c = creator::get(id).unwrap();
    assert!(c.s("status") == "error" && c.i("team_id") == 0 && c.s("chat").contains("exit code 1"), "{c:?}");
    quiet();
    creator::build(id, d);
    until("the build", || creator::get(id).unwrap().s("status") != "building");
    let c = creator::get(id).unwrap();
    assert_eq!(c.s("status"), "done", "{}", c.s("chat"));
    let (tid, folder) = (c.i("team_id"), PathBuf::from(c.s("folder")));
    assert!(db::get_team(tid).s("name") == "hr" && folder.starts_with(&*db::TEAMS_DIR));
    let k = team_tests::criteria(tid);
    assert!(k.good == ["clear duties"] && k.critical == ["invents a salary"] && k.pass_mark == 90);
    let s: Value = serde_json::from_str(&text_of(folder.join(".claude/settings.json"))).unwrap();
    assert_eq!(s["permissions"]["allow"], json!(["Edit(/reports/**)"]), "no folder outside the team, and not .claude");
    work::remove_team(tid);
    assert!(folder.exists() && db::team(tid).is_none(), "removing a team keeps its folder");
}

fn chat(fw: i64) {
    let list = chats::list_for(fw);
    assert!(list.iter().filter(|c| c.s("kind") == "team").count() == 1 && chats::list_for(fw).len() == list.len(), "chats are made once");
    let (all, dm) = (list.iter().find(|c| c.s("kind") == "team").unwrap(), list.iter().find(|c| c.s("name") == "dev").unwrap());
    chats::respond(all.id(), "@dev @writer status?", "ask");
    let m = chats::messages(all.id(), 60);
    assert_eq!(m[m.len() - 2..].iter().map(|m| m.s("who")).collect::<Vec<_>>(), ["dev", "writer"]);
    chats::respond(dm.id(), "small thing", "do");
    let t = db::one("SELECT * FROM tasks WHERE origin=?", [format!("chat:{}", dm.id())]).unwrap();
    drain();
    assert!(t.s("owner") == "dev" && finished(t.id()) && chats::messages(dm.id(), 60).iter().any(|m| m.s("text").contains("finished")));
    db::set_nick(fw, "dev", "Asha");
    assert!(db::display(fw, "dev") == "Asha" && db::labelled(fw, "dev") == "Asha (dev)" && db::resolve_name(fw, "@asha").as_deref() == Some("dev"));
    for (text, who) in [
        ("Hello asha, what are you doing>", "dev"),
        ("Asha, status?", "dev"),
        ("asha can you help", "dev"),
        ("Hi Asha and writer, status?", "dev,writer"),
        ("dev: status", "dev"),
        ("Asha the deadline moved", "lead"),
        ("can we ask asha tomorrow?", "lead"),
        ("Hi Ashaan", "lead"),
        ("Hello team", "lead"),
        ("", "lead"),
        ("Hi Asha, ask @writer", "writer"),
    ] {
        assert_eq!(chats::targets(all, text).join(","), who, "{text}");
    }
    // the assistant's actions are done by the app
    let act = |v: Value| assistant::run_action(&v);
    assert!(act(json!({"do": "add_teammate", "team": "fw", "name": "dev-3", "copy_of": "dev"})).contains("Added **dev-3**"));
    assert!(act(json!({"do": "rename_teammate", "team": "fw", "agent": "dev-3", "name": "Ravi"})).contains("now called **Ravi**"));
    act(json!({"do": "new_task", "team": "fw", "title": "from bot", "owner": "Ravi"}));
    let bot = db::one("SELECT * FROM tasks WHERE title='from bot'", []).unwrap();
    assert!(bot.s("owner") == "dev-3" && act(json!({"do": "add_teammate", "team": "nope", "name": "x1"})).contains("Couldn't"));
    work::cancel(bot.id());
    let kept = work::remove_teammate(fw, "dev-3").unwrap();
    assert!(kept.exists() && work::remove_teammate(fw, "lead").is_err(), "a removed teammate's file is kept; the lead stays");
    // removed while working: the task is free again, without the stopped run's result
    act(json!({"do": "add_teammate", "team": "fw", "name": "dev-4", "copy_of": "dev"}));
    HOLD.store(true, SeqCst);
    let w = add(fw, "HOLD-ME for dev-4", "dev-4");
    work::tick();
    until("dev-4", || engine::busy(&w.to_string()));
    work::remove_teammate(fw, "dev-4").unwrap();
    HOLD.store(false, SeqCst);
    until("the run to end", || lock(&work::RUNNING).is_empty());
    let x = db::get_task(w);
    assert!(x.s("status") == "todo" && x.s("owner").is_empty() && x.s("output").is_empty(), "{x:?}");
    work::cancel(w);
    // what gives rights waits for a click, and does what the click showed
    let p = add(fw, "wants make", "writer");
    let ask = |rule: &str| db::set_task(p, &[("status", "needs_you"), ("reason", "Asked"), ("pending_allow", &json!([rule]).to_string())]);
    let allow = json!({"do": "approve_permissions", "task": p});
    ask("Bash(make)");
    assistant::offer(&allow);
    let a = assistant::asks().pop().unwrap();
    assert!(status(p) == "needs_you" && a.text.contains("Bash(make)"), "{}", a.text);
    ask("Bash(make flash)");
    assert!(assistant::decide(&a.id, true).unwrap_err().contains("changed") && status(p) == "needs_you");
    assistant::offer(&allow);
    assistant::decide(&assistant::asks().pop().unwrap().id, true).unwrap();
    assert!(db::get_task(p).s("allowed").contains("make flash") && assistant::asks().is_empty());
    work::cancel(p);
    assistant::post("pause fw please");
    until("the assistant", || !db::get_team(fw).on("running") && !assistant::typing());
    db::ex("UPDATE teams SET running=1 WHERE id=?", [fw]);
}

fn planning(fw: i64) {
    let start = |title: &str, kind: &str| {
        let id = work::start_planning(fw, NewTask { title, description: "update over wifi", kind, ..Default::default() });
        quiet();
        id
    };
    let kids = |id: i64| db::q("SELECT * FROM tasks WHERE parent=? ORDER BY id", [id.to_string()]);
    // nothing is made until you approve; a change plans again with your note
    let pj = start("OTA update", "project");
    assert!(status(pj) == "needs_you" && db::get_task(pj).s("reason").starts_with(work::PLAN_ASK) && kids(pj).is_empty());
    assert!(work::decide_plan(pj, "change", " ").is_err());
    work::decide_plan(pj, "change", "use two parts").unwrap();
    quiet();
    let p = lock(&CALLS).last().unwrap().0.clone();
    assert!(p.contains("use two parts") && p.contains("define OTA frame"));
    assert_eq!(work::decide_plan(pj, "approve", "").unwrap(), "Plan approved: 2 task(s) made.");
    assert!(work::decide_plan(pj, "approve", "").is_err());
    let (hire, made): (Vec<Row>, Vec<Row>) = kids(pj).into_iter().partition(|k| k.s("kind") == "hire");
    assert_eq!(made.iter().map(|k| (k.s("title"), k.s("owner"))).collect::<Vec<_>>(), [("define OTA frame", "dev"), ("implement OTA", "lead")]);
    let subs = kids(made[1].id());
    drain();
    assert!(subs[1].s("owner") == "dev-2" && status(subs[1].id()) == "todo", "work of someone not hired yet waits");
    work::hire(hire[0].id(), true).unwrap();
    assert!(T::names(db::get_team(fw).s("path")).contains(&"dev-2".into()));
    drain();
    assert!(finished(pj) && db::get_task(pj).s("output").contains("all parts fit"));
    let p2 = start("OTA again", "project");
    for i in 0..3 {
        reply(p2, &format!("smaller please {i}")); // a typed answer that isn't "ok" goes back as a change
        quiet();
    }
    assert!(work::decide_plan(p2, "change", "z").unwrap_err().contains("3 times"));
    work::decide_plan(p2, "reject", "").unwrap();
    assert!(status(p2) == "cancelled" && kids(p2).is_empty());
    // too vague: the lead asks first
    let v = start("vague thing", "task");
    let ask = kids(v).into_iter().find(|k| k.s("owner") == "you").unwrap();
    assert!(ask.s("reason").contains("which board?"));
    work::tick();
    quiet();
    assert!(kids(v).len() == 1 && status(v) == "todo", "it waits for your answers");
    reply(ask.id(), "esp32");
    work::tick();
    quiet();
    assert!(lock(&CALLS).last().unwrap().0.contains("User's answers:\nUser's decision: esp32"));
    // one teammate does it: that is real work with a review, not the lead's final check of a request without parts
    let n = lock(&CALLS).len();
    reply(v, "OK");
    assert_eq!(db::get_task(v).s("owner"), "writer");
    drain();
    assert!(asked(n, "from your Team Lead: vague thing") == 1 && asked(n, "As Team Lead, check") == 0 && asked(n, "Review task") == 1 && finished(v));
    // "Mark done" on the questions, or cancelling them, still has the lead plan it
    for cancel in [false, true] {
        let v = start("vague thing", "task");
        let ask = kids(v)[0].id();
        if cancel {
            work::cancel(ask)
        } else {
            work::move_to(ask, "done").unwrap()
        }
        work::tick();
        quiet();
        let x = db::get_task(v);
        assert!(work::plan_waits(&x) && lock(&CALLS).last().unwrap().0.contains("choose sensible defaults"), "{x:?}");
        work::move_to(v, "todo").unwrap();
        assert_eq!(db::get_task(v).s("reason"), work::PLAN_WAIT, "moving it never skips your OK");
        work::cancel(v);
    }
    // the lead may write an owner the way it sees them; one who isn't there is for you to choose
    let one = |owner: &str| {
        say(Some(&block(json!({"tasks": [{"title": "x", "owner": owner, "done_when": "x"}]}))));
        let id = start("one owner", "task");
        say(None);
        reply(id, "OK");
        db::get_task(id)
    };
    let (known, nobody, me) = (one("Asha (dev)"), one("Zed"), one("you"));
    assert!(known.s("owner") == "dev" && known.s("status") == "todo", "{known:?}");
    assert!(nobody.s("status") == "needs_you" && nobody.s("reason").contains("No agent called 'Zed'"), "{nobody:?}");
    assert!(me.s("owner") == "lead" && kids(me.id())[0].s("status") == "needs_you", "your part is a task of its own: {me:?}");
    // a task listed before the one it waits for still waits for it
    say(Some(&block(json!({"tasks": [{"title": "flash it", "owner": "dev", "depends_on": [1]}, {"title": "build it", "owner": "dev", "depends_on": []}]}))));
    let late = start("two in the wrong order", "task");
    say(None);
    reply(late, "OK");
    let k = |t: &str| kids(late).into_iter().find(|k| k.s("title") == t).unwrap().id();
    assert_eq!(db::num("SELECT COUNT(*) FROM deps WHERE task_id=? AND depends_on=?", [k("flash it"), k("build it")]), 1);
    // your note on a plan is still there when the AI's limit cut the new plan off
    let l = start("OTA limit", "project");
    fail(Some("Claude usage limit reached"));
    work::decide_plan(l, "change", "keep my note").unwrap();
    quiet();
    fail(None);
    assert!(db::get_task(l).s("reason").contains("while planning"), "{:?}", db::get_task(l));
    db::ex("DELETE FROM settings WHERE k LIKE 'ai_limited:%'", []);
    work::move_to(l, "todo").unwrap();
    for t in [known.id(), nobody.id(), me.id(), late] {
        work::cancel(t);
    }
    work::tick();
    quiet();
    assert!(work::plan_waits(&db::get_task(l)) && lock(&CALLS).last().unwrap().0.contains("keep my note"));
    assert_eq!(db::get_task(l).json("lead_plan")["_round"], 1);
    work::cancel(l);
    // a request for a teammate is no finished work either
    let h = start("needs a helper", "task");
    reply(h, "OK");
    let who = kids(h)[0].id();
    assert!(work::move_to(who, "done").is_err(), "only Add or Decline answers it");
    work::hire(who, false).unwrap();
    let n = lock(&CALLS).len();
    drain();
    assert!(asked(n, "from your Team Lead: needs a helper") == 1 && asked(n, "As Team Lead, check") == 0 && finished(h));
    // a crash while the lead plans: it is planned again, never just done
    HOLD.store(true, SeqCst);
    let c = work::start_planning(fw, NewTask { title: "HOLD-ME crash", ..Default::default() });
    until("planning", || engine::busy(&format!("plan-{fw}-{c}")));
    assert_eq!(status(c), "running");
    work::recover();
    assert!(status(c) == "todo" && db::get_task(c).s("reason") == work::PLAN_WAIT && !work::ready_tasks().iter().any(|t| t.id() == c));
    work::cancel(c);
    HOLD.store(false, SeqCst);
    until("the plan to end", || !engine::busy(&format!("plan-{fw}-{c}")));
    // moving a working task stops its agent; its late result is dropped
    HOLD.store(true, SeqCst);
    let w = add(fw, "HOLD-ME work", "writer");
    let n = lock(&CALLS).len();
    work::tick();
    until("the work", || engine::busy(&w.to_string()));
    for st in ["running", "review", "needs_you", "stopped", "bogus"] {
        assert!(work::move_to(w, st).is_err(), "{st}");
    }
    work::move_to(w, "done").unwrap();
    HOLD.store(false, SeqCst);
    drain();
    let x = db::get_task(w);
    assert!(x.s("status") == "done" && x.s("output").is_empty() && asked(n, "Review task") == 0, "{x:?}");
    // a paused team plans later
    db::ex("UPDATE teams SET running=0 WHERE id=?", [fw]);
    let n = lock(&CALLS).len();
    let later = start("planned later", "task");
    assert!(db::get_task(later).s("reason") == work::PLAN_WAIT && lock(&CALLS).len() == n && !work::ready_tasks().iter().any(|t| t.id() == later));
    db::ex("UPDATE teams SET running=1 WHERE id=?", [fw]);
    work::cancel(later);
}

fn approvals(fw: i64) {
    let level = |n: i64| db::ex("UPDATE teams SET auto_approve=? WHERE id=?", [n, fw]);
    level(1);
    let ask = |title: &str, reason: &str, rules: Value| {
        let id = add(fw, title, "writer");
        db::set_task(id, &[("status", "needs_you"), ("reason", reason), ("pending_allow", &rules.to_string())]);
        id
    };
    let a = ask("auto perm", "Asked", json!(["Bash(make flash)", "Bash(git push origin main)"]));
    auto::decide(a).unwrap();
    let x = db::get_task(a);
    assert!(x.s("status") == "todo" && x.s("allowed").contains("make flash") && !x.s("allowed").contains("git push"), "the lead never allows a push: {x:?}");
    let b = ask("auto question", "which version?", json!([]));
    auto::decide(b).unwrap();
    assert!(status(b) == "todo" && db::get_task(b).s("review_notes").contains("[lead] use v2.0"));
    for l in [1, auto::HARD] {
        level(l);
        let t = ask("auto trust", "x", json!(["trust:C:/x"]));
        auto::sweep();
        quiet();
        assert_eq!(status(t), "needs_you", "trusting a folder stays with you");
        work::cancel(t);
    }
    let hw = ask("hard hw", &format!("{}COM?", work::HW_ASK), json!([]));
    auto::decide(hw).unwrap();
    assert_eq!(status(hw), "done");
    let lp = ask("hard loop", "again?", json!([]));
    db::set_task(lp, &[("auto_n", &auto::HARD_MAX.to_string())]);
    let after = db::add_task(fw, NewTask { title: "waits for the loop", owner: "writer", deps: &[lp], ..Default::default() });
    auto::sweep();
    assert!(status(lp) == "stopped" && work::rollup(lp).0 == "Stopped" && !work::ready_tasks().iter().any(|t| t.id() == after), "stopped is never 'done'");
    level(0);
    let h = ask("hint question", "which version?", json!([]));
    let hint = |id: i64| auto::hint_state(&db::get_task(id), &db::get_team(fw));
    assert_eq!(hint(h), "waiting");
    auto::suggest(h);
    assert_eq!(hint(h), "answers");
    db::set_task(h, &[("reason", "a new question")]);
    assert_eq!(hint(h), "waiting", "hints of an old question are not shown");
    let g = ask("hint perm", "Asked", json!(["Bash(git push origin main)"]));
    auto::suggest(g);
    assert!(hint(g) == "permission" && auto::suggestions(&db::get_task(g)).unwrap()["recommend"] == "check", "a push is never recommended");
    for t in [a, b, hw, lp, after, h, g] {
        work::cancel(t);
    }
}

fn facts_and_requests(fw: i64) {
    let f = add(fw, "flash it", "writer");
    wait_for_you(f, "Which COM port?");
    reply(f, "done, there is no external LED on GPIO2 on the bench board");
    assert!(status(f) == "todo" && db::facts(fw).contains("no external LED on GPIO2"));
    let f2 = add(fw, "other task", "writer");
    assert!(work::context(&db::get_task(f2), "").contains("no external LED on GPIO2"), "every agent sees the team facts");
    wait_for_you(f2, "ready?");
    reply(f2, "board is not connected");
    assert!(!db::facts(fw).contains("not connected"));
    // only a reply that says nothing else closes a task or adds a teammate
    for (text, st) in
        [("Skip the tests and finish the rest", "todo"), ("Complete the README too", "todo"), ("done, the build fails", "todo"), ("Done.", "done")]
    {
        wait_for_you(f, "?");
        reply(f, text);
        assert_eq!(status(f), st, "{text}");
    }
    let hire =
        db::add_task(fw, NewTask { title: "Add?", owner: "you", kind: "hire", description: r#"{"name":"dev-9","copy_of":"dev"}"#, ..Default::default() });
    wait_for_you(hire, "?");
    assert!(work::reply(hire, "you don't need one", "", "you").is_err() && status(hire) == "needs_you");
    reply(hire, "no thanks");
    assert!(!T::names(db::get_team(fw).s("path")).contains(&"dev-9".to_string()));
    // a cancelled task doesn't block the ones after it in silence
    let gone = add(fw, "cancelled one", "writer");
    let after = db::add_task(fw, NewTask { title: "after it", owner: "nobody", deps: &[gone], ..Default::default() });
    work::cancel(gone);
    work::ask_about_cancelled();
    assert!(status(after) == "needs_you" && db::get_task(after).s("reason").contains("cancelled one"));
    db::ex("UPDATE teams SET running=0 WHERE id=?", [fw]);
    work::go_without(after).unwrap();
    work::ask_about_cancelled();
    assert!(status(after) == "todo" && work::go_without(after).is_err());
    work::cancel(after);
    // closing the app: working tasks wait for the next start
    let w = add(fw, "cut off", "writer");
    db::set_task(w, &[("status", "running")]);
    work::requeue();
    assert_eq!(status(w), "todo");
    work::cancel(w);
    db::ex("UPDATE teams SET running=1 WHERE id=?", [fw]);
    let h = add(fw, "probe hw", "writer");
    work::run_task(h);
    assert!(db::get_task(h).s("reason").starts_with(work::HW_ASK) && db::get_task(h).s("reason").contains("COM14"));
    work::hardware(h, "COM9");
    assert!(status(h) == "todo" && db::get_task(h).s("review_notes").contains("connected on COM9"));
    db::set_task(h, &[("status", "running")]);
    work::recover();
    assert_eq!(status(h), "todo", "a run cut off by closing starts again");
    work::cancel(h);
    work::cancel(f2);
    // everything made from a request links back to it
    let r = add(fw, "LED delay change", "lead");
    let s = db::add_task(fw, NewTask { title: "change delay", owner: "dev", parent: r, ..Default::default() });
    let q = db::add_task(fw, NewTask { title: "Asked by dev: which pin?", owner: "writer", origin: &format!("teammate:{s}"), ..Default::default() });
    assert_eq!((work::tree(r, false).iter().map(|x| x.1.id()).collect::<Vec<_>>(), work::rollup(r)), (vec![s, q], ("Waiting to start", 0, 3)));
    for i in [r, s, q] {
        db::set_task(i, &[("status", "done")]);
    }
    assert_eq!(work::rollup(r), ("Done", 3, 3));
    let ids: Vec<i64> = work::requests(fw).iter().map(Row::id).collect();
    assert!(ids.contains(&r) && !ids.contains(&s) && !ids.contains(&q));
    let (all, short) = (work::report(fw, 0.0, true), work::report(fw, 0.0, false));
    assert!(
        all.contains(&format!("#{s} change delay")) && !short.contains(&format!("#{s} change delay")) && work::report_csv(fw, 0.0).contains("LED delay change")
    );
    work::cancel(r);
    assert_eq!(work::delete(r), 3);
    db::set_tools(fw, ["jira", "git", "bogus"]);
    assert!(db::tools(fw).len() == 2 && db::facts_block(fw).contains("never push"));
    // pictures reach the subtasks; nothing outside uploads/ is ever opened
    let pic = images::new_path("selftest", "a.PNG").unwrap();
    write(&pic, "x").unwrap();
    let text = images::attach("see this", &[pic.to_string_lossy().into_owned()]);
    let top = db::add_task(fw, NewTask { title: "with picture", owner: "lead", description: &text, ..Default::default() });
    let sub = db::add_task(fw, NewTask { title: "part", owner: "dev", parent: top, ..Default::default() });
    assert!(work::context(&db::get_task(sub), "").contains(&*pic.to_string_lossy()) && images::new_path("selftest", "a.svg").is_none());
    assert!(images::found(&format!("[Image: {}]", db::DB_PATH.display())).is_empty());
    work::cancel(top);
}

fn tests_and_schedules(fw: i64) {
    let run = || {
        team_tests::start(fw).unwrap();
        until("the test run", || team_tests::runs(fw, 1)[0].s("status") != "running");
        team_tests::status(fw).0
    };
    let on = || assistant::run_action(&json!({"do": "auto_approval", "team": "fw", "on": true}));
    db::ex("UPDATE teams SET budget_tokens=0, group_id=NULL WHERE id=?", [fw]);
    assert!(team_tests::start(fw).is_err() && team_tests::status(fw).0 == "none");
    team_tests::set_criteria(fw, vec!["- always name the file".into(), "".into()], vec!["brick the board".into()], "80");
    let save = |id: i64, job: &str| team_tests::save(fw, id, "", job, "SECRET-EXPECTED", "dev", "");
    let ids: Vec<i64> = (0..4).map(|i| save(0, &format!("job ok {i}"))).collect();
    assert_eq!(run(), "few");
    save(0, "job bad");
    assert!(team_tests::status(fw).0 == "changed" && run() == "passed", "4 of 5 is 80%");
    assert!(on().contains(" is on"));
    db::ex("UPDATE teams SET auto_approve=0 WHERE id=?", [fw]);
    let f = root().join("fw/.claude/agents/dev.md");
    write(&f, text_of(&f) + "\nnew rule").unwrap();
    assert_eq!(team_tests::status(fw).0, "changed", "an edited agent must be tested again");
    save(ids[0], "job brick");
    assert_eq!(run(), "failed", "one critical mistake fails the run");
    assert!(on().contains("not turned on") && !db::get_team(fw).on("auto_approve"));

    let new = schedules::New {
        team_id: fw,
        title: "Nightly".into(),
        goal: "look around".into(),
        kind: "task".into(),
        days: (0..7).collect(),
        at: "09:00".into(),
        until: "18:00".into(),
        approve: "team".into(),
        ..Default::default()
    };
    assert!(
        schedules::save(&schedules::New { days: BTreeSet::new(), ..new.clone() }).is_err()
            && schedules::save(&schedules::New { until: "09:00".into(), ..new.clone() }).is_err()
    );
    let id = schedules::save(&new).unwrap();
    let s = || schedules::get(id).unwrap();
    assert!(schedules::next_run(&s(), now()).is_some() && schedules::when(&s()) == "Every day, 09:00 to 18:00");
    db::ex("UPDATE teams SET running=0 WHERE id=?", [fw]);
    schedules::run(&s(), "Run now");
    quiet();
    assert!(db::get_team(fw).on("running") && schedules::open_run(&s()).is_some() && schedules::tally(id)["started"] == 1);
    schedules::run(&s(), "Run now");
    assert_eq!(schedules::tally(id)["skipped"], 1, "one run at a time");
    let r = schedules::open_run(&s()).unwrap().id();
    schedules::sweep(s().f("stop_at") + 1.0);
    assert!(!db::get_team(fw).on("running") && s().f("stop_at") == 0.0, "the schedule started the team, so it pauses it");
    work::cancel(r);
    // two schedules in one team: the first to stop leaves the team to the other, which pauses it
    let id2 = schedules::save(&schedules::New { title: "Second".into(), goal: "vague thing".into(), ..new.clone() }).unwrap();
    let s2 = || schedules::get(id2).unwrap();
    schedules::run(&s(), "Run now");
    schedules::run(&s2(), "Run now");
    quiet();
    schedules::stop(&s(), "Stop now");
    assert!(db::get_team(fw).on("running") && s2().on("started") && !s().on("started"));
    schedules::stop(&s2(), "Stop now");
    assert!(!db::get_team(fw).on("running"));
    for t in db::q("SELECT id FROM tasks WHERE origin LIKE 'schedule #%'", []) {
        work::cancel(t.id());
    }
    // a time that passed while it was paused, or before you changed it, does not fire at once
    let hour_ago = stamp_at(now() - 3600.0, "%H:%M");
    let late = || {
        db::ex("UPDATE schedules SET at=?, last_run=? WHERE id=?", (&hour_ago, now() - 3.0 * 86400.0, id));
        assert!(schedules::due(&s(), now()).is_some(), "missed while the Studio was closed: runs once");
    };
    late();
    schedules::set_paused(id, true);
    assert!(schedules::due(&s(), now()).is_some());
    schedules::set_paused(id, false);
    assert!(schedules::due(&s(), now()).is_none());
    late();
    schedules::pause_all(true);
    schedules::pause_all(false);
    assert!(schedules::due(&s(), now()).is_none());
    late();
    let until = stamp_at(now() + 7200.0, "%H:%M");
    let edit =
        |title: &str, at: &str| schedules::save(&schedules::New { id, title: title.into(), at: at.into(), until: until.clone(), ..new.clone() }).unwrap();
    edit("New title", &hour_ago);
    assert!(schedules::due(&s(), now()).is_some(), "only a new time starts over");
    edit("New title", &stamp_at(now() - 7200.0, "%H:%M"));
    assert!(schedules::due(&s(), now()).is_none());
    schedules::delete(&s());
    schedules::delete(&s2());
    db::ex("UPDATE teams SET running=1 WHERE id=?", [fw]);
}

fn several_together() {
    let tid = mk_team("runteam", &["coder", "tester"]);
    db::ex("UPDATE teams SET running=0 WHERE id=?", [tid]);
    let new = |title: &str, dep: &[i64]| db::add_task(tid, NewTask { title, owner: "coder", deps: dep, ..Default::default() });
    let pre = new("needed first", &[]);
    let (t1, t2, t3, other) = (new("fix boot log", &[]), new("add version", &[pre]), new("write notes", &[]), new("not chosen", &[]));
    let ids = [t1, t2, t3];
    say(Some(&block(json!({"groups": [{"tasks": [t2, t1, 9999], "owner": "coder", "why": "same file"}, "junk"],
        "order": [{"first": t1, "then": t3, "why": "needs it"}, {"first": t3, "then": t2, "why": "a circle"}]}))));
    let p = together::analyse(tid, &ids);
    assert!(
        p.groups.len() == 1 && p.groups[0].0 == [t1, t2] && p.order.iter().map(|o| (o.0, o.1)).collect::<Vec<_>>() == [(t1, t3)],
        "nothing may wait for itself"
    );
    together::start(tid, &ids, &p.to_json());
    assert!(db::get_task(t2).s("merged") == t1.to_string() && db::get_task(pre).s("go") == "1" && db::get_task(other).s("go").is_empty());
    assert!(!work::ready_tasks().iter().any(|t| t.id() == t1), "the group waits for what its members wait for");
    say(Some(&format!("intro\n## Task #{t1}\nfixed it\n## Task #{t2}: version\nadded it")));
    drain();
    say(None);
    assert!([t1, t2, t3, pre].iter().all(|i| status(*i) == "approved") && status(other) == "todo", "a paused team runs only what you chose");
    assert!(db::get_task(t1).s("output").starts_with("intro") && db::get_task(t2).s("output") == "added it");
    // the first of a group waited for another one in it: they run together, so there is nothing to wait for
    let (a, b) = (new("part a", &[]), new("part b", &[]));
    db::depend(a, b);
    together::start(tid, &[a, b], &json!({"groups": [{"tasks": [a, b], "owner": "coder", "why": "same file"}]}));
    assert!(db::get_task(b).s("merged") == a.to_string() && work::ready_tasks().iter().any(|t| t.id() == a));
    // saving a task keeps the links its window doesn't show: to finished tasks and to other teams
    let (open1, open2, far) = (new("open 1", &[]), new("open 2", &[]), add(1, "far", "dev"));
    let x = new("linked", &[t1, open1, far]);
    let post = |waits: &str| web::dispatch(true, &format!("/do/task/save/{x}"), "", false, format!("title=linked&owner=coder&waits={waits}").as_bytes()).code;
    assert_eq!(post(&open2.to_string()), 200);
    let on: Vec<i64> = db::q("SELECT depends_on FROM deps WHERE task_id=? ORDER BY 1", [x]).iter().map(|d| d.i("depends_on")).collect();
    let mut want = vec![t1, open2, far];
    want.sort();
    assert_eq!(on, want);
    work::cancel(far);
    work::remove_team(tid);
}

/// Strict: a skill that scored over 50, has a critical finding or can't be checked is never added.
fn library(fw: i64, qa: i64) {
    let rep = |score: i64, sev: &str| scan::parse(&json!({"risk_assessment": {"score": score}, "issues": [{"severity": sev, "pattern": "p"}]}).to_string());
    for (name, r) in [("good", rep(5, "LOW")), ("risky", rep(51, "LOW")), ("critical", rep(1, "CRITICAL")), ("broken", scan::parse("null"))] {
        lock(&scan::FAKE).insert(name.into(), r);
        write(root().join("pc").join(name).join("SKILL.md"), format!("---\nname: {name}\ndescription: about {name}\n---\nsteps")).unwrap();
        alts::from_pc(alts::LIB, alts::NEW, &root().join("pc").join(name).to_string_lossy()).unwrap();
    }
    let path = db::get_team(fw).s("path").to_string();
    for x in alts::drafts(alts::LIB, alts::NEW) {
        assert_eq!(alts::give(&x.id, fw, &["dev".into()]).is_ok(), x.name == "good", "{}: {}", x.name, x.blocked);
    }
    assert_eq!(skills::installed(&path), ["good"]);
    // a solo task: only skills that passed, only for that task, and checked again when it runs
    let post = |body: &str| {
        let a = web::dispatch(true, "/do/solo/save/0", "", false, body.as_bytes());
        (a.code, String::from_utf8_lossy(&a.body).into_owned())
    };
    let id_of = |n: &str| alts::drafts(alts::LIB, alts::NEW).into_iter().find(|x| x.name == n).unwrap().id;
    // a design may say "Two Words" where the built agent is called two-words: it still gets its skills
    let file = PathBuf::from(&path).join(".claude/agents/two-words.md");
    write(&file, "---\nname: two-words\ndescription: d\ntools: Read\n---\nx").unwrap();
    let said = std::cell::RefCell::new(vec![]);
    let design = ["Two Words", "Nobody"].map(|n| json!({"name": n, "skills": [{"name": "good", "id": id_of("good")}]}));
    creator::add_skills(fw, &design, &|m| said.borrow_mut().push(m.to_string()));
    let said = said.into_inner();
    assert!(said.len() == 2 && said[0] == "Skills added for two-words: good" && said[1].starts_with("Nobody is not in"), "{said:?}");
    assert!(crate::team::frontmatter(&file).0["skills"].contains("good"));
    std::fs::remove_file(&file).unwrap();
    let window = web::dispatch(false, "/dlg/solo/new", "", false, b"");
    let window = String::from_utf8_lossy(&window.body).into_owned();
    assert!(window.contains(&id_of("good")) && !["risky", "critical", "broken"].iter().any(|n| window.contains(&id_of(n))));
    for n in ["risky", "critical", "broken"] {
        assert_eq!(post(&format!("title=solo+skilled&skills={}", id_of(n))).0, 400, "{n}");
    }
    let (code, text) = post(&"&skills=x".repeat(4).replacen('&', "title=solo+skilled&", 1));
    assert!(code == 400 && text.contains("up to 3"), "{text}");
    assert_eq!(post(&format!("title=solo+skilled&skills={}", id_of("good"))).0, 200);
    let last = || db::num("SELECT MAX(id) FROM tasks", []);
    let one = last();
    drain();
    assert_eq!(status(one), "done", "{:?}", db::get_task(one));
    assert!(String::from_utf8_lossy(&web::dispatch(false, &format!("/task/{one}"), "", false, b"").body).contains("Skills"));
    assert_eq!(skills::installed(solo::home().unwrap().s("path")).len(), 0, "nothing is installed, so no other task sees it");
    let two = db::add_task(
        solo::home().unwrap().id(),
        NewTask { title: "solo skilled", owner: solo::WHO, skills: &json!([id_of("good")]).to_string(), ..Default::default() },
    );
    let good = alts::drafts(alts::LIB, alts::NEW).into_iter().find(|x| x.name == "good").unwrap();
    write(good.folder.join("SKILL.md"), "swapped after the check").unwrap();
    assert!(alts::give(&good.id, qa, &["tester".into()]).unwrap_err().contains("changed after"), "swapped files never get in");
    let n = lock(&CALLS).len();
    drain();
    assert!(lock(&CALLS).len() == n && status(two) == "needs_you" && db::get_task(two).s("reason").contains("changed after"), "nor into a waiting solo task");
    let a = web::dispatch(true, &format!("/do/solo/save/{two}"), "", false, b"title=solo+again");
    assert_eq!((a.code, status(two).as_str()), (200, "todo"), "without the skill it goes on");
    drain();
    assert_eq!(status(two), "done");
}

// ----- the screens -----

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">")
}

/// Opens every page and window the app links to, starting at Home, and checks that each button leads somewhere.
fn screens(fw: i64, qa: i64) {
    // "Needs you" has its own page, marked in the menu, and it says so when nothing waits
    let open = |url: &str| String::from_utf8_lossy(&web::dispatch(false, url, "", false, b"").body).into_owned();
    let here = r#"on" aria-current="page" href="/waiting""#;
    db::ex("UPDATE tasks SET status='cancelled' WHERE status='needs_you'", []);
    let empty = open("/waiting");
    assert!(empty.contains(here) && empty.contains("Nothing needs you right now") && !open("/").contains(here));
    let many: Vec<i64> = (0..20).map(|i| add(fw, &format!("waits {i}"), "dev")).collect();
    many.iter().for_each(|i| wait_for_you(*i, "which one?"));
    let (all, short) = (open("/waiting"), open("/"));
    let has = |p: &str, i: i64| p.contains(&format!("/task/{i}\""));
    assert!(many.iter().all(|i| has(&all, *i)) && all.contains("Search what needs you"));
    assert!(short.contains("See all 20") && !has(&short, many[19]));
    many.into_iter().for_each(work::cancel);
    // something of every kind to show
    for (i, (st, reason)) in
        [("todo", ""), ("needs_you", "which version?"), ("done", ""), ("approved", ""), ("stopped", "Paused by you."), ("needs_you", work::HW_ASK)]
            .into_iter()
            .enumerate()
    {
        let id = add(fw, &format!("screen <b>{i}</b> \"quoted\" & more"), if i == 0 { "" } else { "dev" });
        db::set_task(id, &[("status", st), ("reason", reason), ("output", "a **report**")]);
        db::log("worked on `it`", id);
    }
    db::set_task(add(fw, "wants rights", "dev"), &[("status", "needs_you"), ("reason", "Asked"), ("pending_allow", r#"["Bash(make)"]"#)]);
    db::ex("INSERT INTO todos(team_id,title,created) VALUES(?,'my own',1)", [fw]);
    work::start_planning(fw, NewTask { title: "screen project", kind: "project", ..Default::default() });
    quiet();
    db::ex("UPDATE teams SET running=0", []);
    let design = json!({"team_name": "x", "summary": "s", "agents": [{"name": "a", "role": "writes reports", "model": "haiku", "tools": ["Read"]}, {"name": "b", "role": "reviews", "model": "haiku", "tools": ["Read"]}], "never": ["n"], "assumptions": ["z"]});
    let c = db::ex("INSERT INTO creations(folder,mode,status,proposal,created) VALUES('screens','describe','proposal',?,1)", [design.to_string()]);
    db::ex("INSERT INTO lessons(team_id,task_id,agent,rule,created) VALUES(?,1,'dev','rule',1)", [fw]);

    let link = re(r#"(data-dialog|data-go|data-load|data-echo|data-root|data-closing|href|data-post|data-change|data-q)="([^"]*)""#);
    let mut todo: Vec<String> = [
        "/",
        "/solo",
        "/waiting",
        "/create",
        "/create?idea=0",
        "/assistant",
        "/accounts",
        "/settings",
        "/library",
        "/schedules",
        "/schedules?tab=catalog",
        "/right",
        "/needs",
    ]
    .map(String::from)
    .to_vec();
    for t in [fw, qa] {
        todo.extend(["", "?show=team", "/tasks", "/pipeline", "/activity", "/jira", "/tests", "/members", "/chat"].map(|p| format!("/team/{t}{p}")));
    }
    todo.push(format!("/create/{c}"));
    let (mut seen, mut posts, mut shapes) = (BTreeSet::new(), BTreeSet::new(), BTreeMap::<String, usize>::new());
    let mut wrong = vec![];
    let start = Instant::now();
    let (digits, value) = (re(r"\d+"), re(r"=[^&]*"));
    while let Some(url) = todo.pop() {
        // the same window for another task or agent shows nothing new: three of each are enough
        let shape = value.replace_all(&digits.replace_all(&url, "#"), "=").into_owned();
        let n = shapes.entry(shape).or_default();
        if *n >= 3 || !seen.insert(url.clone()) || url.contains("view=hot") {
            continue; // (trending asks GitHub)
        }
        *n += 1;
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        for part in [false, true] {
            let a = web::dispatch(false, path, query, part, b"");
            let html = String::from_utf8_lossy(&a.body).into_owned();
            // a plain answer is right here: nothing ticked, no tests yet, the team removed above
            let meant = [("/dlg/task/run", "not waiting any more"), ("/dlg/tests/run", "Add a test first."), ("/team/0", "no longer exists")];
            if a.code != 200 && !meant.iter().any(|(u, t)| path == *u && html.contains(t)) {
                wrong.push(format!("{url}: {}", head(&html, 200)));
            }
            if !a.kind.starts_with("text/html") {
                continue;
            }
            assert!(!html.contains("<b>0</b>"), "not escaped: {url}");
            for m in link.captures_iter(&html) {
                let to = unescape(&m[2]);
                match &m[1] {
                    "data-post" | "data-change" => drop(posts.insert(to)),
                    "data-q" if !to.contains('=') => {} // an input: its name only
                    "data-q" => {
                        if path != "/library" {
                            todo.push(format!("{path}?{to}"));
                        }
                    }
                    _ if to.starts_with('/') && to.len() > 1 && !to.contains('.') => todo.push(to.split('#').next().unwrap_or("").to_string()),
                    _ => {}
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {} do not open:\n{}", wrong.len(), seen.len(), wrong.join("\n"));
    println!("opened {} pages and windows, {} buttons, in {:?}", seen.len(), posts.len(), start.elapsed());
    assert!(seen.len() > 60, "only {} found", seen.len());
    assert!(posts.contains(&format!("/do/create/smaller/{c}")), "Make it smaller shows for two or more teammates");
    // the same for views
    for v in ["map", "lanes"] {
        assert_eq!(web::dispatch(true, &format!("/do/pipeline/view/{fw}/{v}"), "", false, b"").code, 200);
        assert_eq!(web::dispatch(false, &format!("/team/{fw}/pipeline"), "", false, b"").code, 200);
    }
    for theme in ["ocean", "honey", "canvas", "aurora"] {
        assert_eq!(web::dispatch(true, &format!("/do/theme/{theme}"), "", false, b"").code, 200);
        let html = String::from_utf8_lossy(&web::dispatch(false, "/", "", false, b"").body).into_owned();
        assert!(html.contains(&format!("data-theme=\"{theme}\"")), "the {theme} theme is not kept");
        assert!(!html.contains("/do/theme/"), "the choice belongs in Studio settings only");
        let html = String::from_utf8_lossy(&web::dispatch(false, "/settings", "", false, b"").body).into_owned();
        assert!(html.contains(&format!("aria-pressed=\"true\" data-post=\"/do/theme/{theme}\"")), "{theme} is not marked as chosen");
        let css = include_str!("../assets/app.css")
            .lines()
            .find(|l| l.starts_with(&if theme == "aurora" { ":root { color-scheme".into() } else { format!(":root[data-theme={theme}]") }));
        assert!(css.unwrap_or("").contains(&format!("--bg:#{:06x};", web::page_color())), "the title bar has another colour than {theme}");
    }
    // each long list has a search box, outside the parts that are redrawn, and something to search in
    for (path, least) in [("/create", crate::ready::TEAMS.len()), ("/settings", 7), ("/teams", 2), ("/solo", 3), ("/schedules?tab=catalog", 8), ("/", 2)] {
        let (p, q) = path.split_once('?').unwrap_or((path, ""));
        let html = String::from_utf8_lossy(&web::dispatch(false, p, q, true, b"").body).into_owned();
        let n = |x: &str| html.matches(x).count();
        assert_eq!((n("data-filter=\"[data-item]\""), n("data-nomatch")), (1, 1), "{path}");
        assert!(n(" data-item") >= least, "{path}: only {} to search in", n(" data-item"));
        for tag in ["div", "section", "tr"] {
            let n = |x: String| re(&x).find_iter(&html).count();
            assert_eq!(n(format!("<{tag}[ >]")), n(format!("</{tag}>")), "{path}: <{tag}> not closed");
        }
    }
    // the number of stars a skill's project needs can be changed, but only to one of the choices
    let keep = format!("max_parallel={}&run_minutes={}&daily_tokens={}", db::pref_n("max_parallel"), db::pref_n("run_minutes"), db::pref_n("daily_tokens"));
    for (stars, now) in [("1000", 1000), ("-5", 1000), ("20000", 20_000)] {
        web::dispatch(true, "/do/settings/save", "", false, format!("{keep}&min_stars={stars}").as_bytes());
        assert_eq!(crate::skills::min_stars(), now, "after choosing {stars}");
    }
    // a ready-made team is there at once, sound, and not made twice; a backup holds its files
    let fi = crate::ready::TEAMS.iter().position(|t| t.name == "Firmware development").unwrap();
    let make = || {
        web::dispatch(true, &format!("/do/create/ready/{fi}"), "", false, b"name=Ready+one&about=We+use+ESP32&crew=firmware-developer&crew=firmware-tester&model-firmware-developer=opus&extra-firmware-tester=Be+quick&approve=1")
    };
    assert_eq!((make().code, make().code), (200, 400));
    let t = db::one("SELECT id, path FROM teams WHERE name='Ready one'", []).expect("the ready-made team");
    assert_eq!(db::facts(t.id()), "We use ESP32");
    assert_eq!((db::get_team(t.id()).s("review_flow"), crate::team_tests::all_for(t.id()).len()), ("me", 1));
    let crew: Vec<(String, String)> = T::agents(t.s("path")).into_iter().map(|a| (a.name, a.model)).collect();
    assert_eq!(
        crew.iter().map(|(n, m)| (n.as_str(), m.as_str())).collect::<Vec<_>>(),
        [("firmware-developer", "opus"), ("firmware-reviewer", "sonnet"), ("firmware-tester", "sonnet")]
    );
    // nobody chosen, or a model that doesn't exist: no team
    for wrong in ["name=x", "name=x&crew=nobody", "name=x&crew=firmware-developer&model-lead=x%0Ay"] {
        assert_eq!(web::dispatch(true, &format!("/do/create/ready/{fi}"), "", false, wrong.as_bytes()).code, 400, "{wrong}");
    }
    for i in 0..crate::ready::TEAMS.len() {
        let a = web::dispatch(false, &format!("/create/ready/{i}"), "", false, b"");
        let (html, t) = (String::from_utf8_lossy(&a.body).into_owned(), &crate::ready::TEAMS[i]);
        assert_eq!(a.code, 200, "{}", t.name);
        for tag in ["div", "section", "details", "ul", "ol", "label"] {
            let n = |x: String| re(&x).find_iter(&html).count();
            assert_eq!(n(format!("<{tag}[ >]")), n(format!("</{tag}>")), "{}: <{tag}> not closed", t.name);
        }
        assert!(t.crew.iter().all(|r| html.contains(&format!("value=\"{}\"", r.name))) && html.contains(t.reviewer.0), "{}", t.name);
    }
    assert_eq!(web::dispatch(false, "/create/ready/999", "", false, b"").code, 404);
    assert!(!crate::team_tests::criteria(t.id()).good.is_empty() && crate::health::files(t.s("path")).is_empty());
    assert_eq!(web::dispatch(false, &format!("/team/{}/members", t.id()), "", false, b"").code, 200);
    assert_eq!(web::dispatch(true, "/do/settings/backup", "", false, b"").code, 200);
    let kept = ls(db::DATA_DIR.join("backups")).into_iter().rfind(|p| name_of(p).starts_with("studio-")).expect("a backup");
    assert!(kept.join("studio.db").is_file());
    assert!(kept.join("teams").join(format!("{}-Ready_one", t.id())).join(".claude/agents/firmware-developer.md").is_file());
    // each button's address must be one the app knows. Not pressed for real: what starts programs, downloads or sends
    let skip = [
        "/do/ai/",
        "/do/folder",
        "/do/clone",
        "/do/git",
        "/do/jira",
        "/do/skills",
        "/do/library/starters",
        "/do/library/trending",
        "/do/changes",
        "/do/teams/find",
        "/do/teams/suggest",
    ];
    let mut bad = vec![];
    for u in posts.iter().filter(|u| !skip.iter().any(|s| u.starts_with(s))) {
        let (path, query) = u.split_once('?').unwrap_or((u, ""));
        let a = web::dispatch(true, path, query, false, b"");
        let text = String::from_utf8_lossy(&a.body).into_owned();
        let known = path.split('/').any(|x| x.parse::<i64>().is_ok()); // its task may be gone by an earlier button
        if a.code != 200
            && ((text == web::NONE && !known)
                || text.contains("called `")
                || text.contains("index out of")
                || text.contains("SQL")
                || text.contains("syntax error"))
        {
            bad.push(format!("{u}: {}", head(&text, 200)));
        }
    }
    assert!(bad.is_empty(), "buttons that fail:\n{}", bad.join("\n"));
    until("the last runs", || engine::live_all().is_empty());
}
