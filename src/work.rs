//! Task flow: lead planning, the scheduler, the review step, "needs you" items, budgets and cross-team requests.
use crate::db::{self, NewTask, Row, depend, get_task, get_team, one, q, set_task};
use crate::engine::{self, OnText, Run};
use crate::{ai, alts, auto, chats, clone, images, lessons, schedules, solo, team as T, team_tests, together, trust, util::*};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, atomic::Ordering::SeqCst};

pub(crate) static RUNNING: LazyLock<Mutex<HashSet<i64>>> = LazyLock::new(Default::default);
/// Tasks whose agent was stopped by restart() or pause(): their old run ends without saving a result.
static RESTARTED: LazyLock<Mutex<HashSet<i64>>> = LazyLock::new(Default::default);

const RULES: &str = r#"Rules:
- Work within your own rules and permissions. Never try to get around a blocked or denied action.
- Read the team facts first. Never ask the user something the facts already answer.
- Board/hardware: before flashing or a serial/hardware test, look for the board's port yourself (list the serial
  ports; a port named in the team facts or the task is a hint, not proof). Found it: use it. Not found: do all the
  other work first (build, static checks, test cases), then stop with one line:
  NEEDS_HW: <what you looked for and what you found>
  The user then says whether the hardware is connected. If the task notes say it isn't, skip the hardware part and
  write "Hardware test skipped: board not connected" in your report; that counts as done.
- If a question has a sensible default, choose it, write "Assumption: ..." in your report and carry on. Use NEEDS_YOU
  only when no safe default exists.
- Nobody can answer you mid-task. If you need a decision or information only the user can give, stop and end your reply with one line:
  NEEDS_YOU: <your question>
- To ask a teammate a question, or hand them a piece of the work, end your reply with one line per teammate:
  ASK_TEAMMATE: <teammate name>: <your question or request>
  The app gives it to them; when they answer, you get this task back with their answer and continue.
- If a command was refused, do that step another allowed way. If you finished everything without it, add one line:
  FINISHED_WITHOUT: <what was refused>
  Leave that line out if anything is still missing: the user is then asked for the permission.
- If another team must do something first, end your reply with one line:
  REQUEST_TEAM: <team name>: <what you need from them>
- Finish with a short report: what you did and where the results are (file paths)."#;

/// The rules without the lines about teammates and other teams.
fn solo_rules() -> String {
    let own = |r: &&str| !r.contains("ASK_TEAMMATE") && !r.contains("REQUEST_TEAM");
    RULES.split("\n- ").filter(own).collect::<Vec<_>>().join("\n- ")
}

pub fn set_running(team_id: i64, on: bool) {
    db::ex("UPDATE teams SET running=? WHERE id=?", [on as i64, team_id]);
    if on {
        // tasks an AI limit stopped go on: you start the team again once the limit has reset
        for t in q("SELECT id, reason FROM tasks WHERE team_id=? AND status='needs_you' AND reason LIKE ?", (team_id, format!("{}%", ai::LIMIT_ASK))) {
            set_task(t.id(), &[("status", "todo"), ("reason", after_limit(t.s("reason")))]);
        }
    } else {
        // pausing stops everything that hasn't started, also tasks you ran yourself
        db::ex("UPDATE tasks SET go='' WHERE team_id=?", [team_id]);
    }
}

/// Tokens being used right now for these tasks: the work itself, planning, reviews and the lead's decisions.
pub fn live(ids: &[i64]) -> i64 {
    engine::live_all()
        .iter()
        .filter(|(k, _)| {
            let (kind, id) = k.trim_end_matches("-test").trim_end_matches("-security").rsplit_once('-').unwrap_or(("", k));
            ["", "plan", "review", "signoff", "auto", "suggest"].contains(&kind.split('-').next().unwrap_or("")) && id.parse().is_ok_and(|i| ids.contains(&i))
        })
        .map(|(_, i)| i.tokens)
        .sum()
}

pub fn used(ids: &[i64]) -> i64 {
    db::num(&format!("SELECT COALESCE(SUM(tokens),0) FROM usage WHERE task_id IN ({})", db::marks(ids.len())), db::ids(ids))
}

pub const PHASES: [(&str, &str); 13] = [
    ("plan", "Planning"),
    ("work", "Work"),
    ("check", "Lead's final check"),
    ("review", "Review"),
    ("sign-off", "Lead sign-off"),
    ("chat", "Chat"),
    ("meeting", "Meetings"),
    ("test", "Team tests"),
    ("auto", "Auto-approval decisions"),
    ("grouping", "Run-together check"),
    ("retro", "Run reviews"),
    ("flow", "Flow diagrams"), // the feature is gone; names the tokens it used before
    ("other", "Other"),
];

pub fn record_for(team_id: i64, agent: &str, r: &engine::Out, task_id: i64, meeting_id: i64, phase: &str) {
    let some = |n: i64| (n != 0).then_some(n);
    let agent = if agent.is_empty() { "lead" } else { agent };
    let phase = if phase.is_empty() { "other" } else { phase };
    db::ex(
        "INSERT INTO usage(team_id,task_id,meeting_id,agent,tokens,cost,ts,phase,model,cached,account) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
        rusqlite::params![some(team_id), some(task_id), some(meeting_id), agent, r.tokens, r.cost, now(), phase, r.model, r.cached, r.account],
    );
}

pub fn record(team_id: i64, agent: &str, r: &engine::Out, task_id: i64, phase: &str) {
    record_for(team_id, agent, r, task_id, 0, phase);
}

/// Why this team may not start more work right now ('' = it may).
pub fn over_budget(team: &Row) -> String {
    let lim = db::pref_n("daily_tokens");
    if lim > 0 && db::num("SELECT COALESCE(SUM(tokens),0) FROM usage WHERE ts>?", [now() - 86400.0]) >= lim {
        return "Studio daily token limit reached (Studio settings)".into();
    }
    if team.on("budget_tokens") && db::team_tokens(team.id()) >= team.i("budget_tokens") {
        return "team token budget reached".into();
    }
    if let Some(g) = one("SELECT * FROM groups WHERE id=?", [team.i("group_id")])
        && g.on("budget_tokens")
        && db::group_tokens(g.id()) >= g.i("budget_tokens")
    {
        return format!("group '{}' token budget reached", g.s("name"));
    }
    String::new()
}

// ---------- lead planning ----------

const PLAN_STEPS: &str = r#"How to plan (like a senior engineering lead):
1. Acceptance criteria: write what "finished" means, as checks someone can verify. If the request is too vague to
   plan or test, don't guess: put your questions in "questions" and return no tasks.
2. Plan: which parts/modules/files are likely affected, the risks, and anything two people must agree on first
   (an interface, message format, data layout): make that the first task so both use the same spec.
3. Test cases before code: give the test/check task(s) a table of cases (ID, what, how to check, expected result),
   including earlier regression cases if the project keeps a test history.
4. Order: build/code -> test, using depends_on. Only one teammate edits a given folder at a time: if two tasks edit
   the same folder, chain them with depends_on.
5. Assign each task to exactly one teammate whose role fits. Don't add review tasks: the app sends every finished
   task to the team's reviewer automatically and back to the owner for fixes.
6. Only if the work is too much for the current team, propose extra teammates in "hire" (at most 2), each a copy of an
   existing teammate's role. You may assign tasks to them; the user must approve each hire before those tasks start."#;

/// Added to the lead's instructions when a request has several sources.
const PLAN_SOURCES: &str = r#"This request has several sources, numbered above. Rules for them:
- One task changes one source only. Put its number in "source" on every task that changes code. Work that needs two
  sources is two tasks.
- Before anything else, find what the sources exchange for this request: commands, data format, timing, error codes,
  order of steps. Write the exact agreement in "summary" under the heading "Interface", and repeat it in the
  description of every task that builds on it.
- One part may run old code while the other already has the new one (for example when an update stops half-way). Say in
  "risks" what happens then, and plan it so that nothing unsafe can happen.
- Say in "acceptance" what the user must test on the real parts together.
- Never plan a change in a source marked read only."#;

const SHAPE_PROJECT: &str = r#"{"summary": "...", "acceptance": ["..."], "risks": ["..."], "questions": [],
 "hire": [{"name": "role-2", "copy_of": "existing-role", "why": "..."}],
 "tasks": [{"title": "...", "owner": "...", "done_when": "...", "description": "...", "depends_on": [],
            "subtasks": [{"title": "...", "owner": "...", "done_when": "...", "description": "...", "depends_on": []}]}]}"#;
const SHAPE_TASK: &str = r#"{"summary": "...", "acceptance": ["..."], "risks": ["..."], "questions": [],
 "hire": [], "tasks": [{"title": "...", "owner": "...", "done_when": "...", "description": "...", "depends_on": []}]}"#;

/// A list of texts in an AI's JSON answer.
pub fn texts(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().map(text).filter(|s| !s.is_empty()).collect()
}

/// A JSON value as plain text ('' for null).
pub fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

#[derive(Clone, Default)]
pub struct Goal<'a> {
    pub text: &'a str,
    pub origin: &'a str,
    pub parent: i64, // the task/project the new tasks belong to
    pub workdir: &'a str,
    pub kind: &'a str,
    pub gate: bool, // the plan waits on the parent for your OK (decide_plan), unless the team has auto-approval
    pub round: i64,
}

/// The Team Lead (main session, read-only) plans a goal into tasks (and subtasks for a project), assigns teammates, and
/// may propose hires that need your OK. Returns the ids of the new top-level tasks ([parent] while the plan waits).
pub fn plan(team_id: i64, g: Goal) -> Vec<i64> {
    let team = get_team(team_id);
    let roster: Vec<String> =
        T::agents(team.s("path")).iter().map(|a| format!("- {}: {}", db::labelled(team_id, &a.name), head(&a.description, 200))).collect();
    let project = g.kind == "project";
    let what = if project {
        "This is a PROJECT: break it into tasks, and break big tasks into subtasks (a task with subtasks is finished when its subtasks \
         are; you check them together at the end)."
    } else {
        "This is one task: if one teammate can do it, return exactly one task; otherwise split it into a few tasks for different teammates."
    };
    let (mut folder, mut steps) = (if g.workdir.is_empty() { String::new() } else { format!("Source code folder: {}", g.workdir) }, PLAN_STEPS.to_string());
    let shape = if project { SHAPE_PROJECT } else { SHAPE_TASK };
    let mut dirs = vec![g.workdir.to_string()];
    if let Some(t) = db::task(g.parent) {
        let more = clone::others(&t);
        if !more.is_empty() {
            folder = sources_text(&t, g.workdir, "", &more);
            steps += &format!("\n\n{PLAN_SOURCES}");
            dirs.extend(more.into_iter().map(|s| s.path));
        }
    }
    let prompt = format!(
        "You are the Team Lead of this team. Plan only: do not do the work and do not change any files.\n\
         If the project has a team-lead playbook skill, follow it.\n{}\n\n{what}\n\nFrom the user:\n{}\n{folder}\n\n\
         Your team (owners must come from this list, or from your proposed hires):\n{}\n\n{steps}\n\n\
         depends_on holds 0-based indexes into the same list (tasks for tasks, subtasks within their task).\n\
         Reply with only JSON in a ```json block:\n{}",
        db::facts_block(team_id),
        g.text,
        roster.join("\n"),
        if dirs.len() > 1 { shape.replace(r#""owner": "...","#, r#""owner": "...", "source": 1,"#) } else { shape.to_string() }
    );
    let parent = g.parent;
    db::log(&format!("Lead planning: {}", head(g.text, 200)), parent);
    // a schedule's own options override the team's model and plan approval for its requests
    let so = if parent != 0 { schedules::opts_of(get_task(parent).s("origin")) } else { None };
    let auto_ok = match so.as_ref().map(|o| o.approve.as_str()) {
        Some("auto") => true,
        Some("ask") => false,
        _ => team.on("auto_approve"),
    };
    let model = so.map(|o| o.model).filter(|m| !m.is_empty()).unwrap_or_else(|| team.s("lead_model").into());
    let r = engine::run(Run { cwd: team.s("path").into(), prompt, plan: true, key: format!("plan-{team_id}-{parent}"), model, dirs, ..Default::default() });
    record(team_id, "", &r, parent, "plan");
    if parent != 0 && gone(parent) {
        return vec![]; // stopped or restarted while the lead was planning
    }
    if parent != 0 && ai::is_limit(&r.error) {
        limit_hit(parent, &r.error, r.account, true);
        return vec![parent];
    }
    let mut got = parse_json(&r.text).unwrap_or(Value::Null);
    if got.is_array() {
        got = json!({"tasks": got}); // simpler answer: just the task list
    }
    if !got.is_object() {
        got = json!({});
    }
    let why = if r.error.is_empty() { &r.text } else { &r.error };
    let base = NewTask { origin: g.origin, parent, workdir: g.workdir, ..Default::default() };
    if parent != 0 {
        let mut parts = vec![text(&got["summary"])];
        for (k, title) in [("acceptance", "Acceptance criteria"), ("risks", "Risks")] {
            let v = texts(&got[k]);
            if !v.is_empty() {
                parts.push(format!("**{title}**\n{}", db::bullets(&v)));
            }
        }
        parts.retain(|p| !p.is_empty());
        if !parts.is_empty() {
            set_task(parent, &[("output", &format!("## Lead's plan\n{}", parts.join("\n\n")))]);
        }
    }
    let none = got["tasks"].as_array().is_none_or(|a| a.is_empty());
    let questions = texts(&got["questions"]);
    if none && !questions.is_empty() {
        let ql = db::bullets(&questions);
        let title = format!("Lead's questions before planning: {}", head(g.text, 90));
        let tid = db::add_task(team_id, NewTask { title: &title, owner: "you", kind: "ask", priority: "high", description: &ql, ..base });
        set_task(tid, &[("status", "needs_you"), ("reason", &format!("The lead needs answers before planning:\n{ql}"))]);
        if parent != 0 {
            depend(parent, tid);
            set_task(parent, &[("status", "todo"), ("reason", PLAN_WAIT)]); // planned again once you answered
        }
        return vec![tid];
    }
    if none {
        let title = format!("Plan the goal: {}", head(g.text, 120));
        let tid = db::add_task(team_id, NewTask { title: &title, owner: "you", kind: "ask", ..base });
        set_task(tid, &[("status", "needs_you"), ("reason", &format!("The lead could not produce a plan. {}", head(why, 500)))]);
        if parent != 0 {
            set_task(parent, &[("status", "needs_you"), ("reason", &format!("The lead could not plan this. {}", head(why, 400)))]);
        }
        return vec![tid];
    }
    if g.gate && parent != 0 && !auto_ok {
        got["_round"] = json!(g.round);
        got["_origin"] = json!(g.origin);
        let items = got["tasks"].as_array().cloned().unwrap_or_default();
        let who: HashSet<String> = items.iter().map(|i| text(&i["owner"])).collect();
        let n = items.len();
        let reason = format!("{PLAN_ASK}{n} task(s) for {} teammate(s). Nothing starts until you approve.", who.len());
        set_task(parent, &[("lead_plan", &got.to_string()), ("status", "needs_you"), ("reason", &reason)]);
        db::log(&format!("Lead's plan is ready: {n} task(s). Waiting for your OK."), parent);
        return vec![parent];
    }
    apply_plan(team_id, &got, g.origin, parent, g.workdir, g.kind)
}

pub const PLAN_ASK: &str = "The lead's plan is ready for your OK. ";
pub const PLAN_ROUNDS: i64 = 3; // how many times you can send a plan back

pub fn plan_waits(t: &Row) -> bool {
    t.s("status") == "needs_you" && t.s("reason").starts_with(PLAN_ASK)
}

/// Your answer to a waiting plan: 'approve' makes its tasks, 'change' has the lead plan again with your note, 'reject'
/// drops the request.
pub fn decide_plan(id: i64, choice: &str, note: &str) -> Res<String> {
    let t = db::task(id).filter(plan_waits).ok_or("This plan was already decided.")?;
    let got = t.json("lead_plan");
    match choice {
        "approve" => {
            set_task(id, &[("status", "running"), ("reason", "")]);
            db::log("You approved the lead's plan.", id);
            let ids = apply_plan(t.i("team_id"), &got, &text(&got["_origin"]), id, t.s("workdir"), t.s("kind"));
            Ok(if ids == [id] { "Plan approved: the team starts now.".into() } else { format!("Plan approved: {} task(s) made.", ids.len()) })
        }
        "reject" => {
            set_task(id, &[("status", "cancelled"), ("reason", "You rejected the lead's plan.")]);
            db::log("You rejected the lead's plan. Nothing was started.", id);
            Ok("Plan rejected. Nothing was started.".into())
        }
        _ => {
            let (rnd, note) = (got["_round"].as_i64().unwrap_or(0) + 1, note.trim());
            if rnd > PLAN_ROUNDS {
                return Err(format!("The plan was sent back {PLAN_ROUNDS} times already. Approve it, or reject it and write a new request."));
            }
            if note.is_empty() {
                return Err("Write what should change first.".into());
            }
            db::log(&format!("You asked for changes to the plan: {note}"), id);
            let mut old = got;
            (old["_note"], old["_round"]) = (json!(note), json!(rnd));
            set_task(id, &[("lead_plan", &old.to_string())]);
            plan_now(id);
            Ok("Sent back to the lead. The new plan will appear here.".into())
        }
    }
}

fn needs(it: &Value) -> impl Iterator<Item = usize> {
    it["depends_on"].as_array().into_iter().flatten().filter_map(|i| i.as_u64().map(|i| i as usize))
}

/// The order to make planned tasks in: what a task waits for comes before it, also when the lead listed it later. So no
/// task is ever there without what it waits for. In a circle the first one starts.
fn order(items: &[Value]) -> Vec<usize> {
    let mut out: Vec<usize> = vec![];
    while let Some(first) = (0..items.len()).find(|i| !out.contains(i)) {
        let free = |i: &usize| !out.contains(i) && needs(&items[*i]).all(|d| d == *i || d >= items.len() || out.contains(&d));
        out.push((0..items.len()).find(free).unwrap_or(first));
    }
    out
}

/// The tasks this one waits for, of those made so far (0 = not made yet).
fn wait_for(it: &Value, ids: &[i64]) -> Vec<i64> {
    needs(it).filter_map(|i| ids.get(i).copied()).filter(|i| *i != 0).collect()
}

#[test]
fn planned_order() {
    let o = |v: Value| order(v.as_array().unwrap());
    let t = |on: Value| json!({"depends_on": on});
    assert_eq!(o(json!([t(json!([])), t(json!([0])), {}])), [0, 1, 2]);
    assert_eq!(o(json!([t(json!([2])), t(json!([0])), {}])), [2, 0, 1], "listed before what it waits for");
    assert_eq!(o(json!([t(json!([1])), t(json!([0])), t(json!([2, 9]))])), [2, 0, 1], "a circle, itself and nothing");
}

/// Makes the tasks of a plan (and the 'add a teammate?' questions). Returns the ids of the new top-level tasks.
fn apply_plan(team_id: i64, got: &Value, origin: &str, parent: i64, workdir: &str, kind: &str) -> Vec<i64> {
    let team = get_team(team_id);
    let names = T::names(team.s("path"));
    let mut hires = BTreeMap::<String, i64>::new(); // proposed name -> its "add teammate?" task; their tasks wait for your answer
    for h in got["hire"].as_array().into_iter().flatten().take(2) {
        let (n, src) = (text(&h["name"]).trim().to_lowercase(), text(&h["copy_of"]).trim().to_string());
        if T::valid_name(&n) && !names.contains(&n) && names.contains(&src) {
            let (title, why) = (format!("Add teammate {n} (a copy of {src})?"), text(&h["why"]));
            let d = json!({"name": n, "copy_of": src, "why": why}).to_string();
            let id = db::add_task(
                team_id,
                NewTask { title: &title, owner: "you", origin, kind: "hire", priority: "high", description: &d, parent, workdir, ..Default::default() },
            );
            let reason = format!("The lead wants another teammate, {n} (same role as {src}): {why}");
            set_task(id, &[("status", "needs_you"), ("reason", head(&reason, 600))]);
            hires.insert(n, id);
        }
    }
    let owner_of = |it: &Value| db::role(team_id, &text(&it["owner"]));
    let sources = db::task(parent).map_or(vec![], |t| clone::others(&t));
    let only_of = |it: &Value| {
        let n = it["source"].as_i64().or_else(|| text(&it["source"]).trim().parse().ok()).unwrap_or(0);
        if !sources.is_empty() && (n == 1 || sources.iter().any(|s| s.n as i64 == n && !s.ro)) { n } else { 0 }
    };
    let title_of = |it: &Value| head(it["title"].as_str().unwrap_or("?"), 300).to_string();
    let add = |it: &Value, deps: &[i64], par: i64| -> i64 {
        let owner = owner_of(it);
        let (title, done, desc) = (title_of(it), text(&it["done_when"]), text(&it["description"]));
        let id = db::add_task(
            team_id,
            NewTask {
                title: &title,
                owner: &owner,
                done_when: &done,
                origin,
                deps,
                description: head(&desc, 6000),
                parent: par,
                workdir,
                only: only_of(it),
                ..Default::default()
            },
        );
        if let Some(h) = hires.get(&owner) {
            depend(id, *h);
        } else if owner == "you" {
            set_task(id, &[("status", "needs_you"), ("reason", "Decision for you.")]);
        } else if !names.contains(&owner) {
            set_task(id, &[("status", "needs_you"), ("reason", &format!("No agent called '{owner}' in this team: pick an owner."))]);
        }
        id
    };
    let empty = vec![];
    let items = got["tasks"].as_array().unwrap_or(&empty);
    let subs_of = |it: &Value| it["subtasks"].as_array().cloned().unwrap_or_default();
    if parent != 0 && kind != "project" && items.len() == 1 && subs_of(&items[0]).is_empty() && owner_of(&items[0]) != "you" {
        // one teammate can do it: assign the task itself
        let (it, owner) = (&items[0], owner_of(&items[0]));
        let (more, mut desc) = (text(&it["description"]), get_task(parent).s("description").to_string());
        if !more.is_empty() {
            desc += &format!("\n\n{more}");
        }
        let only = only_of(it);
        let only = if only > 0 { only.to_string() } else { String::new() };
        set_task(
            parent,
            &[("owner", &owner), ("done_when", &text(&it["done_when"])), ("status", "todo"), ("reason", ""), ("description", &desc), ("only", &only)],
        );
        if let Some(h) = hires.get(&owner) {
            depend(parent, *h);
        } else if !owner.is_empty() && owner != "lead" && !names.contains(&owner) {
            set_task(parent, &[("status", "needs_you"), ("reason", &format!("No agent called '{owner}' in this team: pick an owner."))]);
        }
        db::log(&format!("Lead assigned this to {}.", db::display(team_id, &owner)), parent);
        return vec![parent];
    }
    let mut ids = vec![0; items.len()];
    for i in order(items) {
        let it = &items[i];
        let deps = wait_for(it, &ids);
        let subs = subs_of(it);
        let id = if subs.is_empty() {
            add(it, &deps, parent)
        } else {
            // a task with subtasks: the lead checks it once they are all finished
            let (title, done, desc) = (title_of(it), text(&it["done_when"]), text(&it["description"]));
            let done = if done.is_empty() { "All subtasks finished and fit together" } else { &done };
            let id = db::add_task(
                team_id,
                NewTask {
                    title: &title,
                    owner: "lead",
                    done_when: done,
                    origin,
                    deps: &deps,
                    description: head(&desc, 6000),
                    parent,
                    workdir,
                    ..Default::default()
                },
            );
            let mut sids = vec![0; subs.len()];
            for j in order(&subs) {
                let d = [wait_for(&subs[j], &sids), deps.clone()].concat();
                sids[j] = add(&subs[j], &d, id);
            }
            sids.iter().for_each(|s| depend(id, *s));
            id
        };
        ids[i] = id;
    }
    if parent != 0 {
        // the project/task itself waits for its tasks, then the lead checks it all together
        ids.iter().for_each(|x| depend(parent, *x));
        set_task(parent, &[("owner", "lead"), ("status", "todo"), ("reason", "")]);
        let ask = if hires.is_empty() { String::new() } else { format!("; asks you to approve {} new teammate(s)", hires.len()) };
        db::log(&format!("Lead planned {} task(s): {}{ask}", ids.len(), hashes(&ids)), parent);
    }
    ids
}

/// "#4, #5"
pub fn hashes(ids: &[i64]) -> String {
    ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(", ")
}

pub const PLAN_WAIT: &str = "Waiting: the lead plans it when you start the team.";
pub const PAUSED: &str = "Paused by you. Press Resume to start it again.";
pub const PAUSED_PLAN: &str = "Paused by you while the lead was planning it. Press Resume to plan it again.";

pub fn is_paused(t: &Row) -> bool {
    [PAUSED, PAUSED_PLAN].contains(&t.s("reason"))
}

/// Creates a task or project owned by the lead and plans it in the background. Returns its id.
/// A paused team spends nothing: the task waits (PLAN_WAIT) and tick() plans it once the team runs.
pub fn start_planning(team_id: i64, t: NewTask) -> i64 {
    let origin = if t.origin.is_empty() { "added by you" } else { t.origin };
    let id = db::add_task(team_id, NewTask { owner: "lead", origin, ..t });
    if get_team(team_id).on("running") {
        plan_now(id);
    } else {
        set_task(id, &[("status", "todo"), ("reason", PLAN_WAIT)]);
    }
    id
}

/// Your note on the last plan and your answers to the lead's questions are read from the database, so they also count
/// when planning was cut off and starts again.
fn plan_now(id: i64) {
    let t = get_task(id);
    let mut old = t.json("lead_plan");
    let (note, round) = (text(&old["_note"]), old["_round"].as_i64().unwrap_or(0));
    if let Some(m) = old.as_object_mut() {
        m.retain(|k, _| !k.starts_with('_'));
    }
    let (extra, round) = if note.is_empty() {
        (String::new(), 0)
    } else {
        let old = old.to_string();
        (format!("\n\nThe user asked for changes to your previous plan:\n{note}\n\nYour previous plan:\n{}", head(&old, 6000)), round)
    };
    // 'running' while the lead plans, so the scheduler doesn't start it; the reason stays, so a crash can't skip the plan
    set_task(id, &[("status", "running"), ("reason", PLAN_WAIT)]);
    let goal = format!("{}{}{extra}", format!("{}\n\n{}", t.s("title"), t.s("description")).trim(), answers(id));
    spawn(
        move || {
            let origin = format!("{} #{id}", t.s("kind"));
            plan(t.i("team_id"), Goal { text: &goal, origin: &origin, parent: id, workdir: t.s("workdir"), kind: t.s("kind"), gate: true, round });
        },
        move |e| {
            let _ = guarded(|| set_task(id, &[("status", "needs_you"), ("reason", &format!("Planning failed: {e}"))]));
        },
    );
}

/// What the lead asked before planning, with your answers.
fn answers(id: i64) -> String {
    // a question you cancelled is answered too: the task must not wait for it
    db::ex("DELETE FROM deps WHERE task_id=? AND depends_on IN (SELECT id FROM tasks WHERE kind='ask' AND status='cancelled')", [id]);
    let asked = "SELECT * FROM tasks WHERE parent=? AND kind='ask' AND description!='' AND status IN ('done','approved','cancelled') ORDER BY id";
    q(asked, [id.to_string()])
        .iter()
        .map(|a| {
            let said = if a.s("output").is_empty() { "(none: choose sensible defaults and write each one down as an assumption)" } else { a.s("output") };
            format!("\n\nThe lead asked:\n{}\n\nUser's answers:\n{said}", a.s("description"))
        })
        .collect()
}

/// Your answer to the lead's 'add a teammate' request. Yes: copy the role's agent file under the new name.
pub fn hire(id: i64, yes: bool) -> Res<()> {
    let t = get_task(id);
    let h = t.json("description");
    let (name, src) = (text(&h["name"]), text(&h["copy_of"]));
    let team = get_team(t.i("team_id"));
    if yes {
        T::copy_agent(team.s("path"), &src, &name)?;
        set_task(id, &[("status", "done"), ("reason", ""), ("output", &format!("You added {name} (copy of {src})."))]);
        db::log(&format!("You approved a new teammate: {name} (copy of {src})."), id);
    } else {
        // no new teammate: their tasks go to the existing one with that role
        db::ex("UPDATE tasks SET owner=? WHERE team_id=? AND owner=?", (&src, team.id(), &name));
        set_task(id, &[("status", "done"), ("reason", ""), ("output", &format!("You declined; {src} does that work instead."))]);
        db::log(&format!("You declined the new teammate {name}; {src} takes the work."), id);
    }
    Ok(())
}

/// The JSON in an AI's answer: its ```json block, else the whole text, else the part between the outer braces.
pub fn parse_json(s: &str) -> Option<Value> {
    let block = re(r"(?s)```(?:json)?\s*(.*?)```").captures(s).map(|c| c[1].to_string());
    if let Some(v) = block.as_deref().and_then(|b| serde_json::from_str(b).ok()) {
        return Some(v);
    }
    // a string in the JSON may hold ``` itself, which cuts the block short
    let braces = s.find('{').zip(s.rfind('}')).filter(|(a, b)| a < b).map(|(a, b)| &s[a..=b]);
    serde_json::from_str(s).ok().or_else(|| braces.and_then(|b| serde_json::from_str(b).ok())).filter(|v: &Value| v.is_object() || v.is_array())
}

// ---------- scheduler ----------

// (a task done in the same run as this one is nothing to wait for)
const WAITING: &str = "NOT EXISTS(SELECT 1 FROM deps d JOIN tasks x ON x.id=d.depends_on WHERE d.task_id=t.id AND x.merged!=t.id AND x.status \
    NOT IN ('done','approved'))";
const ORDER: &str = "ORDER BY CASE t.priority WHEN 'highest' THEN 0 WHEN 'high' THEN 1 WHEN 'low' THEN 3 WHEN 'lowest' THEN 4 ELSE 2 END, \
    CASE WHEN t.due='' THEN 1 ELSE 0 END, t.due, t.id";

pub fn ready_tasks() -> Vec<Row> {
    q(
        &format!(
            "SELECT t.* FROM tasks t JOIN teams m ON m.id=t.team_id WHERE t.status='todo' AND (m.running=1 OR t.go='1') AND t.merged='' \
             AND t.owner!='' AND t.reason NOT IN (?,?,?) AND {WAITING} {ORDER}"
        ),
        [PLAN_WAIT, PAUSED, PAUSED_PLAN],
    )
}

fn word_set(s: &str) -> HashSet<String> {
    re("[a-z0-9]{3,}").find_iter(&s.to_lowercase().replace(['-', '_'], " ")).map(|m| m.as_str().to_string()).collect()
}

/// A free teammate claims the next unassigned, unblocked task: the one whose name and description share the most words
/// with it. No tokens. A keyword match, not understanding: give the task an owner yourself when it matters.
pub(crate) fn claim_unassigned() {
    let rows = q(
        &format!(
            "SELECT t.* FROM tasks t JOIN teams m ON m.id=t.team_id WHERE t.status='todo' AND t.owner='' AND (m.running=1 OR t.go='1') \
             AND t.merged='' AND t.reason NOT IN (?,?) AND {WAITING} {ORDER}"
        ),
        [PAUSED, PAUSED_PLAN],
    );
    for t in rows {
        let team = get_team(t.i("team_id"));
        // paused: tasks that won't start don't keep anyone busy
        let busy: HashSet<String> = q(
            "SELECT DISTINCT owner FROM tasks WHERE team_id=? AND status IN ('todo','running','review') AND (status!='todo' OR go='1' OR ?)",
            [team.id(), team.i("running")],
        )
        .iter()
        .map(|r| r.s("owner").to_string())
        .collect();
        let agents = T::agents(team.s("path"));
        let rev = T::reviewer(team.s("path"));
        let want = word_set(&format!("{} {}", t.s("title"), t.s("description")));
        let score = |a: &T::Agent| word_set(&format!("{} {}", a.name, a.description)).intersection(&want).count();
        let free = agents.iter().filter(|a| !busy.contains(&a.name) && (Some(&a.name) != rev.as_ref() || agents.len() == 1));
        // on a tie, the first one
        if let Some(best) = free.rev().max_by_key(|a| score(a)) {
            set_task(t.id(), &[("owner", &best.name)]);
            db::log(&format!("{} claimed this task (it was unassigned).", best.name), t.id());
        }
    }
}

struct Ends(i64);
impl Drop for Ends {
    fn drop(&mut self) {
        lock(&RUNNING).remove(&self.0);
    }
}

pub const COPY_ASK: &str = "Git could not make a separate copy of the project: ";
pub const GONE_ASK: &str = "It waited for a cancelled task: ";

/// A task that waits for a cancelled one would wait forever, so it asks you.
pub fn ask_about_cancelled() {
    for t in q(
        "SELECT t.id, MIN(x.id) dep, x.title FROM tasks t JOIN teams m ON m.id=t.team_id JOIN deps d ON d.task_id=t.id JOIN tasks x ON \
         x.id=d.depends_on WHERE t.status='todo' AND x.status='cancelled' AND (m.running=1 OR t.go='1') AND t.merged='' AND t.reason NOT IN \
         (?,?,?) GROUP BY t.id",
        [PLAN_WAIT, PAUSED, PAUSED_PLAN],
    ) {
        let reason = format!("{GONE_ASK}#{} {}. Go on without it?", t.i("dep"), head(t.s("title"), 120));
        set_task(t.id(), &[("status", "needs_you"), ("reason", &reason)]);
    }
}

fn forget_cancelled(id: i64) {
    db::ex("DELETE FROM deps WHERE task_id=? AND depends_on IN (SELECT id FROM tasks WHERE status='cancelled')", [id]);
}

/// Your OK to start a task without the cancelled ones it waited for.
pub fn go_without(id: i64) -> Res<()> {
    if !get_task(id).s("reason").starts_with(GONE_ASK) {
        return Err("This task no longer asks for that.".into());
    }
    forget_cancelled(id);
    set_task(id, &[("status", "todo"), ("reason", "")]);
    db::log("You let it start without the cancelled task.", id);
    Ok(())
}

pub fn tick() {
    if engine::CLOSING.load(SeqCst) {
        return;
    }
    ask_about_cancelled();
    for t in q(
        "SELECT t.id FROM tasks t JOIN teams m ON m.id=t.team_id WHERE t.status='todo' AND t.reason=? AND (m.running=1 OR t.go='1') AND NOT \
         EXISTS(SELECT 1 FROM deps d JOIN tasks x ON x.id=d.depends_on WHERE d.task_id=t.id AND x.kind='ask' AND x.status NOT IN \
         ('done','approved','cancelled'))",
        [PLAN_WAIT],
    ) {
        plan_now(t.id()); // added while the team was paused, or you answered the lead's questions
    }
    claim_unassigned();
    auto::sweep(); // teams with auto-approval: their lead decides "needs you" items
    for t in ready_tasks() {
        let id = t.id();
        {
            let r = lock(&RUNNING);
            if r.len() as i64 >= db::pref_n("max_parallel").max(1) {
                break;
            }
            if r.contains(&id) {
                continue; // restarted: its old run is still ending
            }
        }
        let team = get_team(t.i("team_id"));
        let why = over_budget(&team);
        if !why.is_empty() {
            set_running(team.id(), false);
            db::log(&format!("Team '{}' paused: {why}.", team.s("name")), 0);
            continue;
        }
        set_task(id, &[("status", "running")]);
        lock(&RUNNING).insert(id);
        std::thread::spawn(move || {
            let _end = Ends(id);
            if let Err(e) = guarded(|| run_task(id)) {
                let _ = guarded(|| set_task(id, &[("status", "needs_you"), ("reason", &format!("App error while running: {e}"))]));
            }
        });
    }
}

/// The scheduler: every 2 seconds, until the app closes.
pub fn run_loop() {
    db::ex("UPDATE tasks SET status='todo' WHERE status IN ('running','review')", []); // runs cut off by a restart
    loop {
        for f in [tick, auto::suggest_sweep, schedules::sweep_now, lessons::sweep] {
            // keep the scheduler alive; the error shows in the activity log
            if let Err(e) = guarded(f) {
                let _ = guarded(|| db::log(&format!("Scheduler error: {e}"), 0));
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

/// What a teammate sees of the team: who is in it, and the shared task list.
fn team_view(t: &Row) -> String {
    let team = get_team(t.i("team_id"));
    let (tid, me) = (team.id(), t.s("owner"));
    let roster: Vec<String> =
        T::agents(team.s("path")).iter().filter(|a| a.name != me).map(|a| format!("- {}: {}", db::labelled(tid, &a.name), head(&a.description, 120))).collect();
    let rows = q(
        "SELECT id, status, owner, title FROM tasks WHERE team_id=? AND id!=? AND status IN ('todo','running','review','needs_you') ORDER BY id DESC LIMIT 15",
        [tid, t.id()],
    );
    let board: Vec<String> = rows
        .iter()
        .map(|x| {
            let who = if x.s("owner").is_empty() { "anyone".into() } else { db::labelled(tid, x.s("owner")) };
            format!("- #{} [{}] {who}: {}", x.id(), x.s("status").replace('_', " "), head(x.s("title"), 90))
        })
        .collect();
    let board = if board.is_empty() { String::new() } else { format!("\n\nShared task list (open tasks of the team):\n{}", board.join("\n")) };
    format!(
        "{}\n\nYour teammates (you are {}; 'lead' is the Team Lead; people call you by your name):\n- lead: plans and coordinates\n{}{board}",
        db::facts_block(tid),
        db::labelled(tid, me),
        roster.join("\n")
    )
}

/// Each ask becomes a task for that teammate; this task waits for the answers. The exchange is posted in the team's
/// Group chat so you can follow who talks to whom.
pub(crate) fn ask_teammate(id: i64, asks: &[(String, String)]) -> Res<()> {
    let t = get_task(id);
    let team = get_team(t.i("team_id"));
    let me = t.s("owner");
    let mut names = T::names(team.s("path"));
    names.push("lead".into());
    names.retain(|n| n != me);
    let asks: Vec<(String, &str)> = asks.iter().map(|(n, x)| (db::role(team.id(), n), x.as_str())).collect(); // they may use a name, e.g. Asha
    if let Some((bad, _)) = asks.iter().find(|(n, _)| !names.contains(n)) {
        return Err(format!("{me} asked '{bad}', who isn't a teammate here: {}", head(asks[0].1, 300)));
    }
    // stops two agents bouncing questions forever
    if db::num("SELECT COUNT(*) FROM tasks WHERE origin=?", [format!("teammate:{id}")]) + asks.len() as i64 > 4 {
        return Err(format!("Too many teammate questions for one task. Please look at it: {}", head(asks[0].1, 300)));
    }
    let chat = chats::team_chat(team.id());
    for (name, what) in &asks {
        let title = format!("Asked by {me}: {}", head(what, 120));
        let desc = format!("{me} (task #{id}: {}) asks:\n{what}", t.s("title"));
        let i = db::add_task(
            team.id(),
            NewTask {
                title: &title,
                owner: name,
                done_when: "Answer the question or do the request, then report back to your teammate.",
                origin: &format!("teammate:{id}"),
                description: &desc,
                workdir: t.s("workdir"),
                only: t.i("only"),
                priority: t.s("priority"),
                ..Default::default()
            },
        );
        depend(id, i);
        chats::say(chat, me, &format!("@{} {what}  _(task #{i})_", db::display(team.id(), name)), "");
        db::log(&format!("Asked {name}: {what} (task #{i})"), id);
    }
    let notes = format!("{}\n[app] Your teammates' answers are in the results above; continue.", t.s("review_notes"));
    set_task(id, &[("status", "todo"), ("review_notes", &notes)]);
    Ok(())
}

/// All sources of a request: number, folder, what it is, and whether this task may change it.
fn sources_text(t: &Row, main: &str, on_branch: &str, more: &[clone::Source]) -> String {
    let line = |n: usize, path: &str, about: &str, branch: &str, ro: bool| {
        let about = if about.is_empty() { String::new() } else { format!(": {about}") };
        let how = if ro { "read only for this task: never change it".into() } else { "may be changed".to_string() };
        let copy = if branch.is_empty() { String::new() } else { format!("; a separate copy on Git branch {branch}") };
        format!("{n}. {path}{about} [{how}{copy}]")
    };
    let mut v = vec![];
    if !main.is_empty() {
        v.push(line(1, main, clone::root(t).s("about"), on_branch, t.i("only") > 1));
    }
    v.extend(more.iter().map(|s| line(s.n, &s.path, &s.about, &s.branch, s.ro)));
    format!(
        "Source code for this request (use full paths):\n{}\nThese parts work together: read the other sources where your work touches them. \
         What they exchange (commands, data format, timing, error codes) must be the same on both sides. Write in your report exactly what \
         you changed in it, or that you changed nothing.",
        v.join("\n")
    )
}

pub(crate) fn context(t: &Row, on_branch: &str) -> String {
    let mut parts = vec![if solo::is(t.i("team_id")) { db::facts_block(t.i("team_id")) } else { team_view(t) }];
    let wd = t.s("workdir");
    let more = clone::others(t);
    if !more.is_empty() {
        parts.push(sources_text(t, wd, on_branch, &more));
        if !on_branch.is_empty() || more.iter().any(|s| !s.branch.is_empty()) {
            parts.push(
                "Folders marked as a separate copy were made for this request. Commit your work there with clear messages. Don't switch \
                 branches, merge, rebase or push: the user reviews the branches and merges or pushes them."
                    .into(),
            );
        }
    } else if !wd.is_empty() {
        parts.push(format!("Source code for this task is in: {wd}\nWork on the files there (use full paths)."));
    }
    if more.is_empty() && !on_branch.is_empty() {
        parts.push(format!(
            "That folder is a separate copy of the project on Git branch {on_branch}, made for this request. Commit your work there with \
             clear messages. Don't switch branches, merge, rebase or push: the user reviews the branch and merges or pushes it."
        ));
    }
    if !t.s("description").is_empty() {
        parts.push(format!("Details:\n{}", tail(t.s("description"), 4000)));
    }
    let (mut up, mut pics, mut hops) = (t.i("parent"), vec![], 0);
    while let Some(par) = db::task(up).filter(|_| hops < 20) {
        pics.extend(images::found(par.s("description")).iter().map(|p| format!("[Image: {}]", p.display()))); // from the task this one was split from
        (up, hops) = (par.i("parent"), hops + 1);
    }
    if !pics.is_empty() {
        parts.push(format!("Pictures from the user's original request:\n{}", pics.join("\n")));
    }
    if !t.s("jira_key").is_empty() {
        parts.push(format!("Jira issue: {} (the user updates Jira from the app; don't change Jira yourself)", t.s("jira_key")));
    }
    if !t.s("due").is_empty() {
        parts.push(format!("Due: {}", t.s("due")));
    }
    for d in q("SELECT x.* FROM deps JOIN tasks x ON x.id=deps.depends_on WHERE deps.task_id=?", [t.id()]) {
        parts.push(format!("Result of task #{} ({}, by {}):\n{}", d.id(), d.s("title"), d.s("owner"), tail(d.s("output"), 1500)));
    }
    if !t.s("review_notes").is_empty() {
        parts.push(format!("Notes to address from the last round (reviewer / user):\n{}", tail(t.s("review_notes"), 2000)));
    }
    if !t.s("origin").is_empty() {
        parts.push(format!("This task came from: {}", t.s("origin")));
    }
    parts.join("\n\n")
}

/// True when others did this task's work. The lead's questions and requests for a teammate are no work.
fn has_parts(id: i64) -> bool {
    one("SELECT 1 x FROM tasks WHERE parent=? AND status!='cancelled' AND kind NOT IN ('hire','ask')", [id.to_string()]).is_some()
}

/// Writes an agent's steps to the task's activity log, with an optional [who] in front.
pub fn logger(id: i64, tag: &str) -> Option<OnText> {
    let tag = if tag.is_empty() { String::new() } else { format!("[{tag}] ") };
    Some(Arc::new(move |s: &str| db::log(&format!("{tag}{s}"), id)))
}

/// For a run of task t: the folders it may open, the rules to change its own sources, and those that keep it out of the
/// others. A read-only folder around one it may change gets no rule, because that would block both.
fn rights(t: &Row, main: &str, more: &[clone::Source]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let all: Vec<(&str, bool)> =
        [(main, t.i("only") > 1)].into_iter().chain(more.iter().map(|s| (s.path.as_str(), s.ro))).filter(|(p, _)| !p.is_empty()).collect();
    let mine: Vec<&str> = all.iter().filter(|x| !x.1).map(|x| x.0).collect();
    let closed = all.iter().filter(|x| x.1 && !mine.iter().any(|m| resolve(m).starts_with(resolve(x.0))));
    (
        all.iter().map(|x| x.0.to_string()).collect(),
        mine.iter().flat_map(|m| engine::edit_rules(m)).collect(),
        closed.flat_map(|x| engine::edit_rules(x.0)).collect(),
    )
}

pub(crate) fn run_task(id: i64) {
    let mut t = get_task(id);
    let team = get_team(t.i("team_id"));
    lock(&RESTARTED).remove(&id); // the scheduler starts a task again only after its old run has ended
    if let Err(e) = clone::prepare(&t) {
        let reason = format!("{COPY_ASK}{}. Nothing was started and your folder is unchanged. Fix this, then move the task to To do.", e.trim_end_matches('.'));
        return set_task(id, &[("status", "needs_you"), ("reason", &reason)]);
    }
    let (wd, br) = clone::folder(&t); // a Git project: the request's own branch copy, never your folder
    t.set("workdir", wd.clone());
    let more = clone::others(&t);
    let (mut dirs, may, mut deny) = rights(&t, &wd, &more);
    let or = |s: &str, d: &str| if s.is_empty() { d.to_string() } else { s.to_string() };
    let parts = has_parts(id);
    let ctx = context(&t, &br);
    let alone = team.on("solo");
    let skills = match solo::skills(&t) {
        Ok(v) => v,
        Err(e) => {
            let reason = format!("{}{e} Press Edit, choose the skills again and save: the task then goes on.", solo::SKILL_ASK);
            return set_task(id, &[("status", "needs_you"), ("reason", &reason)]);
        }
    };
    let mut prompt = if alone {
        format!("{}{}\n\n{ctx}\n\n{}", solo::job(&t), solo::skills_text(&skills), solo_rules())
    } else if parts {
        // a project or a task with subtasks: the lead checks the finished parts together, read-only
        format!(
            "As Team Lead, check {} #{id}: {}\nAll its tasks are finished; their results are below. Check they fit together and meet the \
             acceptance criteria.\nDon't redo their work and don't change files. Report: what was delivered, where (paths), and anything \
             still open.\n\n{ctx}\n\n{RULES}",
            t.s("kind"),
            t.s("title")
        )
    } else {
        format!(
            "Task #{id} from your Team Lead: {}\nDone when: {}\n\n{ctx}{}\n\n{RULES}",
            t.s("title"),
            or(t.s("done_when"), "(lead gave no check; use judgement)"),
            together::extra(id)
        )
    };
    if !t.s("output").is_empty() && !parts {
        // started again after a permission, an answer, a review or a limit: each run is a new session
        prompt += &format!(
            "\n\nYou already worked on this task. Your last report is below. Check what exists and continue from there: don't do finished \
             work again, and don't overwrite results that are already recorded. Your new report must cover the whole task.\n\
             --- your last report ---\n{}",
            tail(t.s("output"), 6000)
        );
    }
    if t.s("origin").starts_with("teammate:") {
        // questions about questions kept teams talking for hours
        prompt += "\n\nThis is a teammate's question or request. Do it yourself with what you have and answer directly. ASK_TEAMMATE is off \
                   for this task: name anything still missing in your answer.";
    }
    for d in &skills {
        dirs.push(d.folder.to_string_lossy().into()); // to read; the library itself is not the agent's to change
        deny.extend(engine::edit_rules(&d.folder.to_string_lossy()));
    }
    let owner = t.s("owner").to_string();
    db::log(&format!("Started by {}", db::display(team.id(), &owner)), id);
    let r = engine::run(Run {
        cwd: team.s("path").into(),
        prompt,
        agent: if alone { String::new() } else { owner.clone() },
        allowed: t.list("allowed").into_iter().chain(may.into_iter().filter(|_| alone)).collect(),
        deny,
        on_text: logger(id, ""),
        key: id.to_string(),
        chrome: db::tools(team.id()).contains("chrome"),
        dirs,
        model: if owner == "lead" || alone { team.s("lead_model").into() } else { String::new() },
        plan: parts,
        ..Default::default()
    });
    record(team.id(), &owner, &r, id, if parts { "check" } else { "work" });
    if (!br.is_empty() || more.iter().any(|s| !s.branch.is_empty()))
        && let Some(saved) = clone::save(&t, &format!("Task #{id} ({owner}): {}", head(t.s("title"), 70)))
    {
        db::log(&saved, id);
    }
    if gone(id) {
        return;
    }
    let text = r.text;
    if !r.denials.is_empty() && r.error.is_empty() && re("(?m)^FINISHED_WITHOUT:").is_match(&text) {
        db::log("Some commands were refused, but the agent finished without them: no permission needed.", id);
    } else if !r.denials.is_empty() {
        let rules: Vec<String> = r.denials.iter().map(|d| engine::allow_rule(d, team.s("path"))).collect::<BTreeSet<_>>().into_iter().collect();
        // a rule for a whole tool doesn't say what the agent wanted, so the question does
        let wanted: Vec<String> = r
            .denials
            .iter()
            .filter(|d| engine::whole_tool(&engine::allow_rule(d, team.s("path"))))
            .map(|d| format!("{} {}", d["tool_name"].as_str().unwrap_or("?"), head(&d["tool_input"].to_string(), 300)))
            .take(3)
            .collect();
        let wanted = if wanted.is_empty() { String::new() } else { format!(". It wanted: {}", wanted.join(" · ")) };
        let reason = format!("Asked for permission: {}{wanted}", rules.join(", "));
        set_task(id, &[("status", "needs_you"), ("output", &text), ("pending_allow", &json!(rules).to_string()), ("reason", &reason)]);
        return;
    }
    if !r.untrusted.is_empty() {
        let p = json!([format!("trust:{}", r.untrusted)]).to_string();
        set_task(id, &[("status", "needs_you"), ("reason", &r.error), ("pending_allow", &p)]);
    } else if ai::is_limit(&r.error) {
        limit_hit(id, &r.error, r.account, false);
    } else if !r.error.is_empty() {
        let reason = format!("Agent stopped with an error: {}", head(&r.error, 500));
        set_task(id, &[("status", "needs_you"), ("output", &text), ("reason", &reason)]);
    } else {
        after_run(id, &text);
    }
}

/// What happens with a finished run's report: a question, a request to others, the review, or done.
pub fn after_run(id: i64, text: &str) {
    let t = get_task(id);
    let ask = |reason: &str| set_task(id, &[("status", "needs_you"), ("output", text), ("reason", reason)]);
    if let Some(m) = cap(r"(?m)^NEEDS_HW:[ \t]*(.+)$", text, 1) {
        return ask(&format!("{HW_ASK}{m}")); // answered with the Connected / Not connected buttons
    }
    if let Some(m) = cap(r"(?m)^NEEDS_YOU:[ \t]*(.+)$", text, 1) {
        return ask(&m);
    }
    if solo::is(t.i("team_id")) {
        set_task(id, &[("output", text)]);
        return finish(id); // it works alone: no teammates, no other team, no AI review
    }
    let question = t.s("origin").starts_with("teammate:"); // an answer goes back to the one who asked; it can't ask on
    let asks: Vec<(String, String)> = if question {
        vec![]
    } else {
        re(r"(?m)^ASK_TEAMMATE:[ \t]*([^:\n]+):[ \t]*(.+)$").captures_iter(text).map(|c| (c[1].trim().to_string(), c[2].trim().to_string())).collect()
    };
    if !asks.is_empty() {
        if let Err(e) = ask_teammate(id, &asks) {
            ask(&e);
        } else {
            set_task(id, &[("output", text)]);
        }
        return;
    }
    if let Some(c) = re(r"(?m)^REQUEST_TEAM:[ \t]*([^:\n]+):[ \t]*(.+)$").captures(text) {
        set_task(id, &[("output", text)]);
        if let Err(e) = request_team(id, c[1].trim(), c[2].trim()) {
            set_task(id, &[("status", "needs_you"), ("reason", &e)]);
        }
        return;
    }
    if has_parts(id) {
        // its parts were already reviewed one by one
        let old = t.s("output");
        let new = if old.is_empty() || old == text { text.to_string() } else { format!("{old}\n\n## Lead's final check\n{text}") };
        set_task(id, &[("output", &new)]);
        return finish(id);
    }
    if question {
        // no review of its own: the asking task is reviewed, with what came out of this
        return set_task(id, &[("output", text), ("status", "done"), ("reason", "")]);
    }
    set_task(id, &[("output", text)]);
    review(id);
}

/// Parallel review: what each extra check looks at.
fn check_brief(check: &str) -> &'static str {
    match check {
        "test" => "As the tester: check it really works. Run or read the tests that cover it, try the edge cases and error paths, and say what is untested.\n",
        "security" => {
            "As the security check: look only for security problems: secrets or keys in code or logs, unchecked input, buffer overflows, \
             unsafe OTA or update handling, missing authentication or encryption, debug ports left open.\n"
        }
        _ => "",
    }
}

fn review_keys(id: i64) -> [String; 3] {
    [format!("review-{id}"), format!("review-{id}-test"), format!("review-{id}-security")]
}

/// Every key a task's runs can have.
fn all_keys(t: &Row) -> Vec<String> {
    let i = t.id();
    let mut v = vec![i.to_string(), format!("signoff-{i}"), format!("plan-{}-{i}", t.i("team_id"))];
    v.extend(review_keys(i));
    v
}

fn stop_runs(t: &Row) {
    for k in all_keys(t) {
        engine::stop(&k);
    }
}

/// (check, agent) that review a task: the reviewer alone, or with parallel review on also a tester and a security check
/// (a teammate named for it, else the reviewer agent with that brief). Never the task's owner.
pub fn reviewers(team: &Row, owner: &str) -> Vec<(&'static str, String)> {
    let Some(rev) = T::reviewer(team.s("path")).filter(|r| r != owner) else { return vec![] };
    let mut out = vec![("review", rev.clone())];
    if team.on("parallel_review") {
        let names: Vec<String> = T::names(team.s("path")).into_iter().filter(|n| n != owner && *n != rev).collect();
        for (check, word) in [("test", "test"), ("security", "secur")] {
            out.push((check, names.iter().find(|n| n.to_lowercase().contains(word)).unwrap_or(&rev).clone()));
        }
    }
    out
}

enum Verdict {
    Approve,
    Changes(String),
    Limit(String, i64),
    Unclear,
}

fn verdict(r: &engine::Out) -> Verdict {
    if ai::is_limit(&r.error) {
        return Verdict::Limit(r.error.clone(), r.account);
    }
    // the last one, at the start of its line: a reviewer may repeat the instruction or name a verdict in a sentence
    let Some(c) = re(r"(?m)^[^\w\n]*VERDICT:[^\w\n]*(APPROVE|CHANGES)\b(.*)$").captures_iter(&r.text).last() else { return Verdict::Unclear };
    if c[2].contains("VERDICT:") {
        return Verdict::Unclear; // the instruction itself, not an answer
    }
    if &c[1] == "APPROVE" {
        return Verdict::Approve;
    }
    let rest = &r.text[c.get(2).expect("matched").start()..];
    Verdict::Changes(rest.trim_start_matches([' ', '*', '-', '–', '—', ':']).trim().to_string())
}

#[test]
fn verdicts() {
    let v = |s: &str| match verdict(&engine::Out { text: s.into(), ..Default::default() }) {
        Verdict::Approve => "ok".to_string(),
        Verdict::Changes(n) => n,
        _ => "?".into(),
    };
    assert_eq!(v("End with VERDICT: APPROVE or VERDICT: CHANGES.\nIt fails.\nVERDICT: CHANGES - fix it\nand test"), "fix it\nand test");
    assert_eq!(v("VERDICT: CHANGES - x\nLater I would say VERDICT: APPROVE"), "x\nLater I would say VERDICT: APPROVE");
    assert_eq!((v("Fine.\n**VERDICT: APPROVE**").as_str(), v("VERDICT: APPROVE or VERDICT: CHANGES").as_str(), v("looks good").as_str()), ("ok", "?", "?"));
}

fn review(id: i64) {
    let t = get_task(id);
    let team = get_team(t.i("team_id"));
    let who = reviewers(&team, t.s("owner"));
    if who.is_empty() {
        return finish(id);
    }
    set_task(id, &[("status", "review")]);
    let threads: Vec<_> = who.iter().cloned().map(|(c, a)| std::thread::spawn(move || guarded(|| review_one(id, c, &a)).unwrap_or(Verdict::Unclear))).collect();
    let res: Vec<Verdict> = threads.into_iter().map(|h| h.join().unwrap_or(Verdict::Unclear)).collect();
    if gone(id) {
        return;
    }
    if let Some((e, a)) = res.iter().find_map(|v| if let Verdict::Limit(e, a) = v { Some((e, *a)) } else { None }) {
        return limit_hit(id, e, a, false); // the AI ran out: not the owner's fault, and no round is counted
    }
    let t = get_task(id);
    let (mut unclear, mut asks) = (vec![], vec![]);
    for ((c, a), v) in who.iter().zip(&res) {
        match v {
            Verdict::Unclear => unclear.push(format!("{a} ({c})")),
            Verdict::Changes(n) => asks.push(format!("[{a}{}] {n}", if *c == "review" { String::new() } else { format!(" · {c}") })),
            _ => {}
        }
    }
    let rounds = (t.i("rounds") + 1).to_string();
    let notes = format!("{}\n{}", t.s("review_notes"), asks.join("\n"));
    if !unclear.is_empty() {
        let more = if asks.is_empty() { String::new() } else { format!("Others asked for changes: {}", head(&asks.join(" "), 200)) };
        set_task(id, &[("status", "needs_you"), ("reason", &format!("No clear verdict from {}. {more}", unclear.join(", ")))]);
    } else if asks.is_empty() {
        finish(id);
    } else if t.i("rounds") + 1 >= 2 {
        let reason = format!("Review still asks for changes after 2 rounds: {}", head(&asks.join(" "), 300));
        set_task(id, &[("status", "needs_you"), ("rounds", &rounds), ("review_notes", &notes), ("reason", &reason)]);
    } else {
        set_task(id, &[("status", "todo"), ("rounds", &rounds), ("review_notes", &notes)]);
    }
    if who.len() > 1 {
        let mut n: Vec<&str> = vec![];
        who.iter().for_each(|(_, a)| {
            if !n.contains(&a.as_str()) {
                n.push(a)
            }
        });
        let res = if asks.is_empty() && unclear.is_empty() { "all approved".into() } else { format!("{} asked for changes", asks.len()) };
        db::log(&format!("Parallel review by {}: {res}", n.join(" + ")), id);
    }
}

/// The end of a report, longer when the run did several tasks.
fn report_end(t: &Row) -> &str {
    tail(t.s("output"), 3000 * (1 + together::members(t.id()).len()))
}

fn review_one(id: i64, check: &str, rev: &str) -> Verdict {
    let t = get_task(id);
    let wd = clone::folder(&t).0; // the reviewer reads the branch copy the work is in
    let team = get_team(t.i("team_id"));
    let more = clone::others(&t);
    let code = if !more.is_empty() {
        format!(
            "{}\nCompare both sides of what the sources exchange, in the files. If another task of this request still has to change the other \
             side, don't ask for that here: check only that this side follows the agreement in the task.",
            sources_text(&t, &wd, "", &more)
        )
    } else if wd.is_empty() {
        String::new()
    } else {
        format!("Source code is in: {wd}")
    };
    let dirs = rights(&t, &wd, &more).0;
    let prompt = format!(
        "{}Review task #{id} done by {}: {}\nDone when: {}{}\n{}\n(If the user said the board is not connected, a report that skips the \
         hardware test is acceptable.)\n\nTheir report:\n{}\n{code}\n\nCheck the actual files or changes, not only the report. Do not change \
         anything yourself.\nEnd with exactly one line:\nVERDICT: APPROVE\nor\nVERDICT: CHANGES - <what the owner must fix>",
        check_brief(check),
        t.s("owner"),
        t.s("title"),
        t.s("done_when"),
        together::extra(id),
        db::facts_block(team.id()),
        report_end(&t)
    );
    let (tag, key) = if check == "review" { (rev.to_string(), format!("review-{id}")) } else { (format!("{rev} · {check}"), format!("review-{id}-{check}")) };
    let r = engine::run(Run {
        cwd: team.s("path").into(),
        prompt,
        agent: rev.into(),
        on_text: logger(id, &tag),
        key,
        dirs,
        plan: check == "security",
        ..Default::default()
    });
    record(team.id(), rev, &r, id, "review");
    verdict(&r)
}

pub const REVIEW_FLOWS: [(&str, &str); 3] =
    [("agents", "Agents approve (reviewer's OK is final)"), ("me", "I give final approval"), ("lead_me", "Lead signs off, then I approve")];

/// After review: per the team's review flow, approve now or leave it in Done for you.
fn finish(id: i64) {
    let t = get_task(id);
    let team = get_team(t.i("team_id"));
    let auto = team.on("auto_approve");
    let flow = match team.s("review_flow") {
        "" => "agents",
        "me" if auto => "lead_me", // auto-approval: the lead gives the final OK in your place
        f => f,
    };
    if flow == "lead_me" {
        let r = engine::run(Run {
            cwd: team.s("path").into(),
            prompt: format!(
                "As Team Lead, sign off task #{id} ({}): {}\nDone when: {}{}\nReport:\n{}\nCheck it meets the goal. Do not change anything. End \
                 with one line: VERDICT: APPROVE or VERDICT: CHANGES - <what to fix>",
                t.s("owner"),
                t.s("title"),
                t.s("done_when"),
                together::extra(id),
                report_end(&t)
            ),
            plan: true,
            model: team.s("lead_model").into(),
            key: format!("signoff-{id}"),
            dirs: vec![clone::folder(&t).0],
            ..Default::default()
        });
        record(team.id(), "", &r, id, "sign-off");
        if gone(id) {
            return;
        }
        let note = match verdict(&r) {
            Verdict::Limit(e, a) => return limit_hit(id, &e, a, false),
            Verdict::Approve => None,
            Verdict::Changes(n) => Some(n),
            Verdict::Unclear => Some("no clear verdict".into()),
        };
        if let Some(n) = note {
            let notes = format!("{}\n[lead] {n}", t.s("review_notes"));
            return set_task(id, &[("status", "needs_you"), ("reason", &format!("Lead did not sign off: {}", head(&n, 300))), ("review_notes", &notes)]);
        }
    }
    set_task(id, &[("status", if flow == "agents" || auto { "approved" } else { "done" })]);
}

/// What a task that an AI limit stopped goes back to: planned again if the lead was still planning it.
fn after_limit(reason: &str) -> &'static str {
    if reason.contains("while planning") { PLAN_WAIT } else { "" }
}

/// The account `used` is out: move the team to the next one. True if the team now has another account to go on with.
pub fn next_ai(team: &Row, used: i64, err: &str, task_id: i64) -> bool {
    let cur = ai::for_team(&get_team(team.id()));
    let cur_id = cur.as_ref().map_or(0, |a| a.id());
    let aid = if used != 0 { used } else { cur_id };
    ai::mark_limited(aid);
    if cur.is_some() && cur_id != aid && !ai::resting(cur_id) {
        return true; // another task of the team already switched it while this one was running
    }
    let Some(nxt) = ai::next_after(cur.as_ref()) else {
        db::log(&format!("Every AI account is at its limit or not ready: the team is paused. {}", head(err, 200)), task_id);
        return false;
    };
    ai::set_team(team.id(), nxt.id());
    db::ex("UPDATE teams SET ai_model='' WHERE id=?", [team.id()]); // a model name of one AI means nothing to another
    db::log(&format!("Studio switched the team from {} to {} after the limit.", ai::label(cur.as_ref()), nxt.s("name")), task_id);
    true
}

/// The team's AI account ran out of tokens. Per the team's choice (else the Studio setting): switch to the next account
/// and go on, pause the team, or ask you. Hard auto-approve switches. With no account left, the team is paused; starting
/// it again continues the stopped tasks.
fn limit_hit(id: i64, err: &str, used: i64, planning: bool) {
    let t = get_task(id);
    let team = get_team(t.i("team_id"));
    let acct = ai::get(used).or_else(|| ai::for_team(&team));
    let label = ai::label(acct.as_ref());
    let mut how = match team.s("on_limit") {
        "" if db::setting("ai_auto") == "1" => "auto",
        "" => "ask",
        h => h,
    };
    if team.i("auto_approve") >= auto::HARD && how != "pause" {
        how = "auto";
    }
    let reason = format!(
        "{}{label} reached its limit{}{}. {}",
        ai::LIMIT_ASK,
        if planning { " while planning" } else { "" },
        if how != "ask" { " (team paused)" } else { "" },
        head(err, 200)
    );
    if how == "auto" && next_ai(&team, used, err, id) {
        let notes = format!("{}\n[studio] {label} ran out of tokens; continue this task from where it stopped.", t.s("review_notes"));
        return set_task(id, &[("status", "todo"), ("reason", after_limit(&reason)), ("review_notes", &notes)]);
    }
    if let Some(a) = &acct {
        ai::mark_limited(a.id());
    }
    if how != "ask" {
        set_running(team.id(), false);
    }
    set_task(id, &[("status", "needs_you"), ("reason", &reason)]);
    db::log(&format!("{label} reached its limit: {}", head(err, 200)), id);
}

/// Moves the task's team to another AI account and starts the stopped task again there (its notes come along).
pub fn switch_ai(id: i64, account_id: i64) -> Res<()> {
    let t = get_task(id);
    let team = get_team(t.i("team_id"));
    let new = ai::get(account_id).ok_or("That account no longer exists.")?;
    let old = ai::label(ai::for_team(&team).as_ref());
    ai::set_team(team.id(), account_id);
    db::ex("UPDATE teams SET ai_model='' WHERE id=?", [team.id()]);
    let notes = format!("{}\n[studio] {old} ran out of tokens; continue this task on {} from where it stopped.", t.s("review_notes"), new.s("name"));
    set_task(id, &[("status", "todo"), ("reason", after_limit(t.s("reason"))), ("review_notes", &notes)]);
    db::log(&format!("You switched the team from {old} to {} after the limit; the task starts again.", new.s("name")), id);
    Ok(())
}

pub fn approve_final(id: i64) {
    set_task(id, &[("status", "approved")]);
    db::log("You gave final approval.", id);
}

/// Asks another team in the same group: their lead plans it, and this task waits for those tasks.
pub fn request_team(id: i64, name: &str, what: &str) -> Res<()> {
    let t = get_task(id);
    let src = get_team(t.i("team_id"));
    let dst = one("SELECT * FROM teams WHERE lower(name)=lower(?) AND group_id=? AND id!=? AND group_id>0", (name, src.i("group_id"), src.id()))
        .ok_or_else(|| format!("Asked team '{name}', which isn't another team in this group: {}", head(what, 300)))?;
    let origin = format!("request from team '{}', task #{id}", src.s("name"));
    let ids = plan(dst.id(), Goal { text: what, origin: &origin, ..Default::default() });
    if gone(id) {
        // you cancelled, paused or restarted it while the other lead was planning: nobody waits for those tasks
        for t in q("SELECT id FROM tasks WHERE team_id=? AND origin=? AND status NOT IN ('done','approved','cancelled')", (dst.id(), &origin)) {
            cancel(t.id());
        }
        return Ok(());
    }
    ids.iter().for_each(|i| depend(id, *i));
    let notes = format!("{}\n[lead] Team '{}' did tasks {ids:?} for you; continue.", t.s("review_notes"), dst.s("name"));
    set_task(id, &[("status", "todo"), ("review_notes", &notes)]);
    db::log(&format!("Task #{id} waits for team '{}' tasks {ids:?}", dst.s("name")), id);
    Ok(())
}

// ---------- your actions ----------

pub fn approve(id: i64) -> Res<()> {
    let t = get_task(id);
    let (trusts, rules): (Vec<String>, Vec<String>) = t.list("pending_allow").into_iter().partition(|p| p.starts_with("trust:"));
    for p in trusts.iter().map(|p| &p[6..]) {
        // you pressed "Trust this folder"
        trust::trust(p, &ai::claude_config(ai::for_path(p).as_ref()))?;
        db::log(&format!("You trusted this folder in Claude Code: {p}"), id);
    }
    let allowed: Vec<String> = t.list("allowed").into_iter().chain(rules).collect::<BTreeSet<_>>().into_iter().collect();
    set_task(id, &[("allowed", &json!(allowed).to_string()), ("pending_allow", "[]"), ("status", "todo"), ("reason", "")]);
    db::log(&format!("You allowed: {} (this task only)", allowed.join(", ")), id);
    Ok(())
}

/// Only a reply that says nothing else closes a task: "Skip the tests and finish the rest" is an instruction.
const CLOSE: &str = r"(?i)^\s*(done|skip( it)?|close( it)?|closed|finished|completed?|mark (it |this )?(as )?done|no,? done|ok(ay)?,? done)\W*$";
const YES: &str = r"(?i)^\s*(y|yes|yep|ok|okay|sure|approved?|add( it| them)?|yes,? (please|add( it| them)?))\W*$";
const NO: &str = r"(?i)^\s*(n|no|nope|decline|don'?t( add( it| them)?)?|no,? (thanks|thank you))\W*$";
const FACTY: &str = r"(?i)\b(board|device|hardware|com\s?\d+|port|usb|cable|connected|wired|gpio\s?\d*|led|chip|esp32\S*|bench)\b";

/// Your answer (or the lead's, by = "lead") to a waiting task.
pub fn reply(id: i64, text: &str, owner: &str, by: &str) -> Res<()> {
    let t = get_task(id);
    let you = by == "you";
    let who = if you { "You" } else { "The lead" };
    if you && plan_waits(&t) {
        let yes = re(r"(?i)^\s*(yes|ok|okay|approved?|lgtm|looks good)\W*$").is_match(text);
        db::log(&decide_plan(id, if yes { "approve" } else { "change" }, text)?, id);
        return Ok(());
    }
    let closes = re(CLOSE).is_match(text);
    if you {
        // "done, board is not connected" -> tell the whole team once; ports and cables are asked fresh at each test
        let rest = re(r"(?i)^\s*((no|ok|okay),?\s+)?done\b").replace(text, "").into_owned();
        let fact = rest.trim_matches([' ', ',', '.', ';', ':', '-', '(', ')']);
        let live = re(r"(?i)connect|plug|\bcom\s?\d|\bport\b|cable").is_match(fact);
        if fact.chars().count() > 8 && re(FACTY).is_match(fact) && !live && !fact.to_lowercase().starts_with("closed by") {
            db::add_fact(t.i("team_id"), fact);
        }
        if t.s("kind") != "hire" && t.s("owner") != "you" && closes {
            let out = format!("{}\n\n## Closed by you\n{}", t.s("output"), text.trim());
            set_task(id, &[("status", "done"), ("reason", ""), ("pending_allow", "[]"), ("output", &out)]);
            db::log(&format!("You closed it: {}", text.trim()), id);
            return Ok(());
        }
    }
    if t.s("kind") == "hire" {
        // a typed answer to "add a teammate?"
        let yes = re(YES).is_match(text);
        if you && !yes && !re(NO).is_match(text) {
            return Err("Press Add or Decline, or answer just yes or no.".into());
        }
        return hire(id, yes);
    }
    let owner = if owner.is_empty() { t.s("owner") } else { owner };
    if owner == "you" {
        // a decision task: your answer is its result, passed on to the tasks after it
        let out = format!("{}'s decision: {text}", if you { "User" } else { "Lead" });
        set_task(id, &[("status", "done"), ("reason", ""), ("output", &out)]);
        db::log(&format!("{who} decided: {text}"), id); // answers to the lead's questions: tick() has it plan now
        return Ok(());
    }
    let notes = format!("{}\n[{by}] {text}", t.s("review_notes"));
    forget_cancelled(id); // answered: it no longer waits for them
    set_task(id, &[("status", "todo"), ("reason", ""), ("owner", owner), ("review_notes", &notes)]);
    db::log(&format!("{who} replied: {text}"), id);
    Ok(())
}

pub const HW_ASK: &str = "Is the hardware connected? ";

/// Your answer to 'Is the hardware connected?': a port sends it back to test; no port finishes it without the test.
pub fn hardware(id: i64, port: &str) {
    let t = get_task(id);
    if port.is_empty() {
        let out = format!("{}\n\n## Hardware test skipped\nYou said the board is not connected.", t.s("output"));
        set_task(id, &[("status", "done"), ("reason", ""), ("output", &out)]);
        db::log("You said the board is not connected: hardware test skipped, task done.", id);
    } else {
        let notes = format!("{}\n[you] The board is connected on {port}. Flash and run the test now.", t.s("review_notes"));
        set_task(id, &[("status", "todo"), ("reason", ""), ("review_notes", &notes)]);
        db::log(&format!("You said the board is connected on {port}."), id);
    }
}

// ---------- requests: what you asked for, and every task made from it ----------

/// Tasks made from this one: subtasks the lead planned, and questions it sent to a teammate.
pub fn children(id: i64, cancelled: bool) -> Vec<Row> {
    q("SELECT * FROM tasks WHERE (parent=? OR origin=?) AND (? OR status!='cancelled') ORDER BY id", (id.to_string(), format!("teammate:{id}"), cancelled))
}

/// (depth, task) for everything under a task, in order.
pub fn tree(id: i64, cancelled: bool) -> Vec<(usize, Row)> {
    fn walk(id: i64, depth: usize, seen: &mut HashSet<i64>, cancelled: bool, out: &mut Vec<(usize, Row)>) {
        for k in children(id, cancelled) {
            if seen.insert(k.id()) {
                let i = k.id();
                out.push((depth, k));
                walk(i, depth + 1, seen, cancelled, out);
            }
        }
    }
    let mut out = vec![];
    walk(id, 0, &mut HashSet::from([id]), cancelled, &mut out);
    out
}

/// The ids of a request and everything made from it.
pub fn family(id: i64, cancelled: bool) -> Vec<i64> {
    std::iter::once(id).chain(tree(id, cancelled).iter().map(|(_, k)| k.id())).collect()
}

pub fn finished(status: &str) -> bool {
    status == "done" || status == "approved"
}

/// Overall state of a request: (label, done, total) over the task and everything made from it.
pub fn rollup(id: i64) -> (&'static str, usize, usize) {
    let t = get_task(id);
    let mut st: Vec<String> = vec![t.s("status").into()];
    st.extend(tree(id, false).iter().map(|(_, k)| k.s("status").to_string()));
    let has = |s: &str| st.iter().any(|x| x == s);
    let done = st.iter().filter(|s| finished(s)).count();
    let label = if has("needs_you") {
        "Needs you"
    } else if has("stopped") && !has("running") && !has("review") {
        "Stopped" // part of it isn't finished, and what waits for that part won't start
    } else if finished(t.s("status")) && done == st.len() {
        "Done"
    } else if t.s("status") == "running" && st.len() == 1 && t.s("owner") == "lead" {
        "Lead is planning"
    } else if has("running") || has("review") {
        "In progress"
    } else if t.i("merged") != 0 && t.i("merged") != id && db::task(t.i("merged")).is_some() {
        rollup(t.i("merged")).0 // its work happens in the other task
    } else {
        "Waiting to start"
    };
    (label, done, st.len())
}

/// Top-level work you gave the team (not decision items for you, not teammate questions, not hire requests).
pub fn requests(team_id: i64) -> Vec<Row> {
    q(
        "SELECT * FROM tasks WHERE team_id=? AND parent='' AND status!='cancelled' AND owner!='you' AND kind!='hire' AND origin NOT LIKE \
         'teammate:%' ORDER BY id DESC",
        [team_id],
    )
}

/// What is happening in a request right now ('who on #id: the last thing they did'), or ''.
pub fn now_line(id: i64) -> String {
    let all = db::task(id).into_iter().chain(tree(id, false).into_iter().map(|(_, k)| k));
    let Some(k) = all.into_iter().find(|k| ["running", "review"].contains(&k.s("status"))) else { return String::new() };
    let last = one("SELECT text FROM logs WHERE task_id=? ORDER BY id DESC LIMIT 1", [k.id()]).map_or("starting".into(), |r| r.s("text").to_string());
    let owner = if k.s("owner").is_empty() { "lead" } else { k.s("owner") };
    let who = if k.s("status") == "review" { "reviewer".into() } else { db::display(k.i("team_id"), owner) };
    format!("{who} on #{}: {}", k.id(), head(first_line(&last), 140))
}

/// (tokens, API-price estimate in $) of a request: the task and everything made from it.
pub fn spent(id: i64) -> (i64, f64) {
    let ids = family(id, true);
    let r = one(&format!("SELECT COALESCE(SUM(tokens),0) t, COALESCE(SUM(cost),0) c FROM usage WHERE task_id IN ({})", db::marks(ids.len())), db::ids(&ids));
    r.map_or((0, 0.0), |r| (r.i("t"), r.f("c")))
}

/// Counts per stage over all teams, for the Home strip: (stage, count, hint), and how many agents work now.
pub fn pipeline() -> (Vec<(&'static str, i64, &'static str)>, i64) {
    let n = |w: &str| db::num(&format!("SELECT COUNT(*) FROM tasks WHERE kind!='hire' AND {w}"), []);
    let run = q("SELECT id, team_id FROM tasks WHERE status='running'", []);
    let planning = run.iter().filter(|t| engine::busy(&format!("plan-{}-{}", t.i("team_id"), t.id()))).count() as i64;
    let asks = db::num("SELECT COUNT(*) FROM tasks WHERE status='needs_you' AND reason LIKE ?", [format!("{PLAN_ASK}%")]);
    let working = run.len() as i64 - planning;
    let done = db::num("SELECT COUNT(*) FROM tasks WHERE kind!='hire' AND status IN ('done','approved') AND created>?", [now() - 7.0 * 86400.0]);
    let v = vec![
        ("To do", n("status='todo'"), "Waiting to start"),
        ("Planning", planning, "Lead is planning"),
        ("Plan review", asks, "Waiting for your OK"),
        ("Working", working, "Agents at work"),
        ("Review", n("status='review'"), "Being checked"),
        ("Needs you", db::num("SELECT COUNT(*) FROM tasks WHERE status='needs_you'", []) - asks, "Questions, approvals"),
        ("Done", done, "This week"),
    ];
    (v, working)
}

/// One line saying where a request stands or what came out of it (for the Tasks page and the report).
pub fn result_line(t: &Row) -> String {
    if t.i("merged") != 0 && t.s("status") == "todo" {
        return format!("Done together with #{}.", t.s("merged"));
    }
    if t.s("status") == "needs_you" {
        let r = if t.s("reason").is_empty() { "Waiting for your answer" } else { t.s("reason") };
        return head(first_line(r), 200).into();
    }
    let n = now_line(t.id());
    if !n.is_empty() {
        return format!("Now: {n}");
    }
    for line in t.s("output").lines() {
        let l = line.replace(['*', '#', '`', '>'], "");
        let l = l.trim_matches([' ', '-']);
        let low = l.to_lowercase();
        if l.chars().count() > 12 && !low.starts_with("what i found") && !low.starts_with("summary") {
            return head(&re(r"(?i)^status\s*:\s*").replace(l, ""), 200).into();
        }
    }
    match t.s("status") {
        "running" => "The lead is planning it.".into(),
        "todo" => "Waiting for a free teammate.".into(),
        _ => String::new(),
    }
}

/// Plain-text update for Teams or a .md file: your requests since `since`, grouped by state.
pub fn report(team_id: i64, since: f64, subtasks: bool) -> String {
    let team = get_team(team_id);
    let reqs: Vec<Row> = requests(team_id).into_iter().filter(|r| r.f("created") >= since).collect();
    if reqs.is_empty() {
        return format!("{}: no tasks in this period.", team.s("name"));
    }
    let mut out = vec![format!("{} – update {}", team.s("name"), stamp("%d %b %Y")), String::new()];
    let rows: Vec<_> = reqs.iter().map(|r| (r, rollup(r.id()))).collect();
    for (title, labels) in [
        ("Done", &["Done"][..]),
        ("In progress", &["In progress", "Lead is planning"]),
        ("Waiting for me", &["Needs you"]),
        ("Stopped, not finished", &["Stopped"]),
        ("Not started", &["Waiting to start"]),
    ] {
        let g: Vec<_> = rows.iter().filter(|(_, (l, _, _))| labels.contains(l)).collect();
        if g.is_empty() {
            continue;
        }
        out.push(format!("{title} ({})", g.len()));
        for (r, (_, d, n)) in g {
            let res = result_line(r);
            let res = if res.is_empty() { res } else { format!(" – {res}") };
            let prog = if *n > 1 { format!(" ({d} of {n} tasks done)") } else { String::new() };
            out.push(format!("• #{} {}{res}{prog}", r.id(), r.s("title")));
            if subtasks {
                for (dep, k) in tree(r.id(), false) {
                    out.push(format!("    {}◦ #{} {} – {}", "  ".repeat(dep), k.id(), k.s("title"), k.s("status").replace('_', " ")));
                }
            }
        }
        out.push(String::new());
    }
    out.join("\n").trim().to_string()
}

pub fn report_csv(team_id: i64, since: f64) -> String {
    // a cell that starts like a formula would run in Excel
    let cell = |s: &str| {
        let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
        if s.contains(['"', ',', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
    };
    let mut out = String::from("id,request,task,owner,status,progress,folder,given,result\r\n");
    let mut row = |v: [String; 9]| out += &(v.iter().map(|s| cell(s)).collect::<Vec<_>>().join(",") + "\r\n");
    for r in requests(team_id).iter().filter(|r| r.f("created") >= since) {
        let (label, d, n) = rollup(r.id());
        let id = r.id().to_string();
        let given = stamp_at(r.f("created"), "%Y-%m-%d %H:%M");
        row([id.clone(), id.clone(), r.s("title").into(), r.s("owner").into(), label.into(), format!("{d}/{n}"), r.s("workdir").into(), given, result_line(r)]);
        for (_, k) in tree(r.id(), false) {
            let e = String::new;
            row([k.id().to_string(), id.clone(), k.s("title").into(), k.s("owner").into(), k.s("status").into(), e(), k.s("workdir").into(), e(), e()]);
        }
    }
    out
}

// ---------- removing: nothing is deleted from disk ----------
pub const REMOVED: &str = ".studio_removed"; // outside .claude/agents, so Claude no longer loads it; move it back to restore

/// Takes a teammate off the team: its agent file moves to <team>/.studio_removed/agents/, its open tasks go back to
/// 'anyone', its direct chat closes. Returns where the file went.
pub fn remove_teammate(team_id: i64, name: &str) -> Res<PathBuf> {
    let team = get_team(team_id);
    let a = T::agents(team.s("path"))
        .into_iter()
        .find(|a| a.name == name && name != "lead")
        .ok_or("Only teammates with an agent file can be removed (not the lead).")?;
    let dest = Path::new(team.s("path")).join(REMOVED).join("agents").join(format!("{}-{}", stamp("%Y%m%d-%H%M%S"), name_of(&a.file)));
    std::fs::create_dir_all(dest.parent().unwrap_or(&dest)).map_err(|e| e.to_string())?;
    std::fs::rename(&a.file, &dest).map_err(|e| e.to_string())?;
    let working = q("SELECT * FROM tasks WHERE team_id=? AND owner=? AND status IN ('running','review')", (team_id, name));
    lock(&RESTARTED).extend(working.iter().map(Row::id)); // the stopped run ends without saving a result
    db::ex(
        "UPDATE tasks SET owner='', status=CASE WHEN status IN ('running','review') THEN 'todo' ELSE status END \
         WHERE team_id=? AND owner=? AND status NOT IN ('done','approved','cancelled')",
        (team_id, name),
    );
    working.iter().for_each(stop_runs);
    for c in q("SELECT * FROM chats WHERE team_id=?", [team_id]) {
        let mut members = c.list("members");
        if c.s("kind") == "direct" && c.s("name") == name {
            db::ex("DELETE FROM messages WHERE chat_id=?", [c.id()]);
            db::ex("DELETE FROM chats WHERE id=?", [c.id()]);
        } else if members.iter().any(|m| m == name) {
            members.retain(|m| m != name);
            db::ex("UPDATE chats SET members=? WHERE id=?", (json!(members).to_string(), c.id()));
        }
    }
    db::ex("DELETE FROM nicknames WHERE team_id=? AND agent=?", (team_id, name));
    Ok(dest)
}

/// Takes a team out of the Studio: its tasks, chats and history here are deleted; its folder and files stay on disk, so
/// 'Open existing team' brings it back (without the old tasks).
pub fn remove_team(team_id: i64) {
    for t in q("SELECT id, team_id FROM tasks WHERE team_id=? AND status IN ('running','review')", [team_id]) {
        stop_runs(&t);
    }
    engine::stop(&format!("test-{team_id}"));
    for sql in [
        "DELETE FROM deps WHERE task_id IN (SELECT id FROM tasks WHERE team_id=?1) OR depends_on IN (SELECT id FROM tasks WHERE team_id=?1)",
        "DELETE FROM logs WHERE task_id IN (SELECT id FROM tasks WHERE team_id=?1)",
        "DELETE FROM messages WHERE chat_id IN (SELECT id FROM chats WHERE team_id=?1)",
        "DELETE FROM sched_runs WHERE schedule_id IN (SELECT id FROM schedules WHERE team_id=?1)",
    ] {
        db::ex(sql, [team_id]);
    }
    for table in ["tasks", "chats", "nicknames", "usage", "meetings", "tests", "test_runs", "schedules", "lessons", "todos"] {
        db::ex(&format!("DELETE FROM {table} WHERE team_id=?"), [team_id]);
    }
    for k in ["facts", "tools", "criteria", "skillscan"] {
        db::ex("DELETE FROM settings WHERE k=?", [format!("{k}:{team_id}")]);
    }
    // its number may be used again: the card of its design must not open another team
    db::ex("UPDATE creations SET hidden=1, team_id=0 WHERE team_id=?", [team_id]);
    db::ex("DELETE FROM teams WHERE id=?", [team_id]);
    images::remove(&team_id.to_string());
    alts::remove(team_id);
}

/// At startup: no agent survives a restart, so tasks left 'running' go back to To do and run again.
pub fn recover() {
    db::ex("UPDATE test_runs SET status='stopped', note='The Studio was closed.' WHERE status='running'", []);
    crate::meetings::recover();
    db::ex("UPDATE tasks SET run_review='' WHERE run_review=?", [lessons::PENDING]);
    // the lead's questions from before they had a kind of their own, and the tasks that wait for the answers
    db::ex(
        "UPDATE tasks SET kind='ask' WHERE kind='task' AND owner='you' AND (title LIKE 'Lead''s questions before planning:%' OR title LIKE 'Plan the goal:%')",
        [],
    );
    db::ex(
        "UPDATE tasks SET reason=? WHERE status='todo' AND reason='' AND id IN (SELECT d.task_id FROM deps d JOIN tasks x ON x.id=d.depends_on \
         WHERE x.kind='ask' AND x.parent=d.task_id AND x.status='needs_you')",
        [PLAN_WAIT],
    );
    for t in q("SELECT id FROM tasks WHERE status='running'", []) {
        set_task(t.id(), &[("status", "todo")]);
        db::log("The Studio was closed while this ran: it starts again.", t.id());
    }
}

const STUCK_MIN: f64 = 20.0; // a build or flash prints nothing until it ends, so not much lower

/// Tasks working with no new log line and no token use for STUCK_MIN minutes: (task, minutes, last log line).
pub fn stuck(at: f64) -> Vec<(Row, i64, String)> {
    let mut out = vec![];
    for t in q("SELECT * FROM tasks WHERE status IN ('running','review') ORDER BY id", []) {
        let last = one("SELECT ts, text FROM logs WHERE task_id=? ORDER BY id DESC LIMIT 1", [t.id()]).unwrap_or_default();
        let use_ts = one("SELECT MAX(ts) ts FROM usage WHERE task_id=?", [t.id()]).map_or(0.0, |r| r.f("ts"));
        let ts = if last.0.is_empty() { t.f("created") } else { last.f("ts") }.max(use_ts);
        if at - ts >= STUCK_MIN * 60.0 {
            out.push((t, ((at - ts) / 60.0) as i64, head(last.s("text"), 140).to_string()));
        }
    }
    out
}

/// After an agent run: true if the task was cancelled, deleted or restarted meanwhile, so the run's result is dropped.
fn gone(id: i64) -> bool {
    lock(&RESTARTED).remove(&id) || db::task(id).is_none_or(|t| t.s("status") == "cancelled")
}

/// Puts a working task back in To do and stops its agent; the stopped run's result is dropped.
fn start_over(t: &Row) {
    let planning = t.s("reason") == PLAN_WAIT || engine::busy(&format!("plan-{}-{}", t.i("team_id"), t.id()));
    lock(&RESTARTED).insert(t.id());
    set_task(t.id(), &[("status", "todo"), ("reason", if planning { PLAN_WAIT } else { "" })]);
    stop_runs(t);
}

/// The app closes: every working task goes back to To do, for the next start.
pub fn requeue() {
    for t in q("SELECT * FROM tasks WHERE status IN ('running','review')", []) {
        start_over(&t);
        db::log("The Studio was closed while this ran: it starts again next time.", t.id());
    }
}

/// Call right before the program ends: no agent keeps working without the Studio.
pub fn shut_down() {
    engine::CLOSING.store(true, SeqCst);
    let _ = guarded(requeue);
    engine::stop_all(); // also chats, meetings, tests and other runs without a task
}

/// Stops a task's agent and starts it again from the beginning (commits already on its branch stay).
pub fn restart(id: i64) -> Res<String> {
    let t = db::task(id).filter(|t| ["running", "review"].contains(&t.s("status"))).ok_or("This task is not working any more.")?;
    start_over(&t);
    db::log("You restarted it because it looked stuck.", id);
    Ok(if get_team(t.i("team_id")).on("running") { "Restarted." } else { "Restarted. It starts again when the team is running." }.into())
}

/// Whether you may put a task in this column yourself. The others follow from what the agents do.
pub fn can_move(t: &Row, to: &str) -> Res<()> {
    if t.s("kind") == "hire" {
        return Err("Press Add or Decline on this task instead.".into());
    }
    match to {
        "done" | "approved" => Ok(()),
        "todo" if t.s("owner") == "you" => Err("This one is yours: write your answer on the task.".into()),
        "todo" => Ok(()),
        _ => Err("The Studio sets this status itself, from what the agents do.".into()),
    }
}

/// You move a task to another column. An agent working on it is stopped and its result dropped.
pub fn move_to(id: i64, to: &str) -> Res<()> {
    let t = get_task(id);
    can_move(&t, to)?;
    let working = ["running", "review"].contains(&t.s("status"));
    if to == "todo" && working {
        start_over(&t);
    } else if to == "todo" {
        // without a plan you approved, the lead plans it again
        let r = t.s("reason");
        let unplanned = [PLAN_WAIT, PAUSED_PLAN].contains(&r)
            || r.contains("while planning")
            || [PLAN_ASK, "Planning failed", "The lead could not plan"].iter().any(|s| r.starts_with(s));
        set_task(id, &[("status", to), ("reason", if unplanned { PLAN_WAIT } else { "" })]);
    } else {
        if working {
            lock(&RESTARTED).insert(id); // the stopped run ends without saving a result
        }
        set_task(id, &[("status", to), ("reason", "")]);
        stop_runs(&t);
    }
    db::log(&format!("You moved it to {}.", if to == "todo" { "To do" } else { to }), id);
    Ok(())
}

/// Stops a task's agent now (or keeps a waiting one from starting), and every unfinished task made from it. They stay in
/// To do, marked paused, until resume(). Commits already on the branch stay; the agent starts over.
pub fn pause(id: i64) -> Res<usize> {
    let mut n = 0;
    for i in family(id, false) {
        let t = get_task(i);
        if !["todo", "running", "review"].contains(&t.s("status")) || is_paused(&t) {
            continue;
        }
        let planning = t.s("reason") == PLAN_WAIT || engine::busy(&format!("plan-{}-{i}", t.i("team_id")));
        if t.s("status") != "todo" {
            lock(&RESTARTED).insert(i); // the stopped run ends without saving a result
        }
        set_task(i, &[("status", "todo"), ("reason", if planning { PAUSED_PLAN } else { PAUSED })]);
        stop_runs(&t);
        db::log("You paused it.", i);
        n += 1;
    }
    if n == 0 { Err("Nothing to pause: it is finished, cancelled or already paused.".into()) } else { Ok(n) }
}

/// Undoes pause(): the task and the tasks made from it start again when the team runs.
pub fn resume(id: i64) -> String {
    let mut n = 0;
    for i in family(id, true) {
        let t = get_task(i);
        if is_paused(&t) {
            set_task(i, &[("reason", if t.s("reason") == PAUSED_PLAN { PLAN_WAIT } else { "" })]);
            db::log("You resumed it.", i);
            n += 1;
        }
    }
    let running = get_team(get_task(id).i("team_id")).on("running");
    format!("Resumed {n} task(s).{}", if running { "" } else { " The team is paused: they start when you press Start team." })
}

/// Emergency stop: pause the team and every task that is working, waiting tasks included, and stop test runs.
pub fn stop_all(team_id: i64) -> usize {
    set_running(team_id, false);
    let ids = q("SELECT id FROM tasks WHERE team_id=? AND status IN ('running','review') ORDER BY id", [team_id]);
    let n = ids.iter().map(|t| pause(t.id()).unwrap_or(0)).sum(); // 0: already paused as part of an earlier task's tree
    team_tests::stop(team_id);
    n
}

/// Stops a task and every unfinished task made from it (subtasks, teammate questions). Finished ones stay.
pub fn cancel(id: i64) {
    let open = tree(id, false).into_iter().filter(|(_, k)| !finished(k.s("status"))).map(|(_, k)| k);
    for t in db::task(id).into_iter().chain(open) {
        set_task(t.id(), &[("status", "cancelled")]);
        stop_runs(&t);
    }
}

/// Stops it, then removes it and every task made from it from the Studio (files the agents wrote stay on disk).
pub fn delete(id: i64) -> usize {
    let ids = family(id, true);
    cancel(id);
    for i in &ids {
        db::ex("DELETE FROM deps WHERE task_id=?1 OR depends_on=?1", [i]);
        db::ex("DELETE FROM logs WHERE task_id=?", [i]);
        db::ex("DELETE FROM tasks WHERE id=?", [i]);
    }
    ids.len()
}

/// Deletes a group. Its teams stay and become ungrouped; its leads' meetings go.
pub fn remove_group(id: i64) {
    db::ex("UPDATE teams SET group_id=NULL WHERE group_id=?", [id]);
    db::ex("DELETE FROM meetings WHERE group_id=? AND team_id IS NULL", [id]);
    db::ex("DELETE FROM groups WHERE id=?", [id]);
}
