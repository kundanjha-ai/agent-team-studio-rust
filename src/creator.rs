//! Create a team with the Universal Agent Creator skill, from the app: interview (read-only chat) -> proposal you review
//! and edit -> build (writes files in the chosen folder only).
use crate::db::{self, Row, q};
use crate::engine::{self, Run};
use crate::{ai, alts, scan, skills, team as T, team_tests, trust, util::*, work};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// (name, icon, starting description). ponytail: descriptions for the same flow, not separate team definitions
pub const TEMPLATES: [(&str, &str, &str); 10] = [
    (
        "Firmware development",
        "memory",
        "An AI team for embedded firmware (ESP32 / ESP-IDF): implement Jira tickets on feature branches, write unit tests, analyse crash \
         logs, read-only code review, release notes. Never merge to main or flash without asking me.",
    ),
    (
        "QA / testing",
        "bug_report",
        "An AI QA team: write test cases from requirements, run automated tests, log bugs with steps to reproduce, and produce a test \
         report. No changes to production code.",
    ),
    (
        "HR recruitment",
        "groups",
        "An HR recruitment team: screen resumes against criteria, write job descriptions, prepare interview kits and draft candidate \
         emails. Never send anything without my approval.",
    ),
    (
        "HR performance (PMS)",
        "trending_up",
        "An HR performance-management assistant: prepare appraisal forms, summarise goals and self-reviews, draft feedback. Never decide \
         ratings; data stays confidential.",
    ),
    (
        "Plant / utility",
        "factory",
        "A plant utility advisor: read daily utility and equipment logs (Excel), flag abnormal readings and overdue maintenance, write a \
         daily report. Advisory only, never changes settings.",
    ),
    (
        "Sales",
        "sell",
        "A sales assistant team: read the weekly CRM export, draft follow-up emails for stale deals, flag at-risk accounts. Never email a \
         client without my OK.",
    ),
    (
        "Customer support",
        "support_agent",
        "A support team: triage tickets, draft replies from our knowledge base, escalate refunds and angry customers to a human.",
    ),
    (
        "Finance / accounts",
        "payments",
        "A finance assistant: prepare month-end MIS from Tally/Excel exports, reconcile, flag variances. Read-only on source data; never \
         makes payments.",
    ),
    ("Research & reports", "science", "A research team: one researches, one fact-checks sources, one writes a short weekly brief. Reusable every week."),
    (
        "Marketing / content",
        "campaign",
        "A content team: plan posts, draft articles and newsletters in our style, review for accuracy. Nothing is published without my \
         approval.",
    ),
];

const PROPOSAL: &str = r#"When you have enough information, reply with the design ONLY, in one ```json block:
{"team_name": "...", "summary": "one or two sentences",
 "agents": [{"name": "kebab-case", "role": "one line", "model": "haiku|sonnet|opus|inherit", "tools": ["Read", "..."]}],
 "ask_first": ["actions that must ask the user first"], "never": ["actions that are never allowed"],
 "connections": ["e.g. Jira (needs sign-in)"], "assumptions": ["..."],
 "fit": {"team_needed": true, "instead": "", "why": "one plain sentence"},
 "good": ["checks that tell good work from bad, each one someone can verify"],
 "critical": ["mistakes this team must never make"], "pass_mark": 80,
 "output_folders": ["reports"]}
fit: judge honestly, before designing, whether this work needs an agent team. If fixed rules are enough (a script or an
Excel formula), or one ordinary Claude chat or a single agent would do, set team_needed to false and say in "instead" what
to use. Still give the smallest design that works, so the user can choose.
good, critical: 3-6 and 2-5 short lines for this job. pass_mark: % of its test jobs the team must get right (higher when a
mistake is costly).
output_folders: the subfolders of the team folder, relative, where agents save their own work without asking each time.
Never a source code, reference-docs or settings folder, and nothing outside the team folder.
Keep the team as small as the job allows."#;

const BUILD_TOOLS: [&str; 9] =
    ["Read", "Write", "Edit", "Glob", "Grep", "WebFetch", "WebSearch", "Bash(skillspector scan *)", "PowerShell(skillspector scan *)"];

const REWRITE: &str = "Rewrite a person's rough description of an AI agent team into a clear brief that an agent architect can
turn into the best team. Keep every fact they gave (names, tools, accounts, folders, lengths, formats).
If they wrote little (even just a job title such as \"I am a firmware developer\"), fill every section with what a
person in that job normally needs, as sensible defaults marked \"(default)\". Never write \"not given\".
{SIZE}
Always propose the teammates, each with a short kebab-case name, what it does, and what it must never do without asking.
Use exactly these headings, short bullet points, plain words, the same language as the person:
Goal
Teammates (name - what it does - never without asking)
Input I give the team
Steps (in order, which teammate or tool does each)
Tools and accounts the team uses
Output and where it is saved
Must ask me before
Quality checks
Open questions (at most 3, only what really changes the team)
Reply with the brief only, no preamble.

The person's description:
";

/// Team sizes to choose from: (value, label).
pub const SIZES: [(&str, &str); 3] = [("solo", "Solo: 1 worker"), ("small", "Small: 1 worker + 1 reviewer"), ("full", "Full: 3 to 5 specialists")];

/// What the chosen size means for the design. No size chosen (the Assistant): small, unless the request asks for more.
fn size_rule(size: &str) -> &'static str {
    match size {
        "solo" => "Team size: exactly 1 teammate who does the whole job. No reviewer. This wins over any roles listed in the request.",
        "small" => {
            "Team size: exactly 2 teammates, one who does the whole job and one read-only reviewer. This wins over any roles listed in the \
             request: merge them into the worker."
        }
        "full" => {
            "Team size: 3 to 5 teammates, a reviewer included. Each needs a different skill, different permissions or an independent check; \
             merge roles that overlap."
        }
        _ => "Team size: 1 worker and 1 read-only reviewer, unless the request itself asks for more teammates or names them.",
    }
}

/// Better version of a team description, for the person to check before Design my team. Read-only Claude call.
pub fn rewrite(text: &str, size: &str) -> Res<String> {
    let prompt = format!("{}{}", REWRITE.replace("{SIZE}", size_rule(size)), text.trim());
    let r = engine::run(Run { cwd: db::TEAMS_DIR.to_string_lossy().into(), prompt, plan: true, ..Default::default() });
    if !r.error.is_empty() || r.text.trim().is_empty() {
        return Err(if r.error.is_empty() { "No answer from Claude".into() } else { r.error });
    }
    Ok(r.text.trim().into())
}

pub fn get(id: i64) -> Option<Row> {
    db::one("SELECT * FROM creations WHERE id=?", [id])
}

fn must(id: i64) -> Row {
    get(id).unwrap_or_else(|| panic!("this team design no longer exists"))
}

fn say(id: i64, who: &str, text: &str) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    let mut c = must(id).json("chat").as_array().cloned().unwrap_or_default();
    c.push(json!({"who": who, "text": text}));
    db::ex("UPDATE creations SET chat=? WHERE id=?", (Value::from(c).to_string(), id));
}

fn set_status(id: i64, s: &str) {
    db::ex("UPDATE creations SET status=? WHERE id=?", (s, id));
}

/// A plain name like 'HR_Team' goes into the app's teams/ folder, so teams travel with the app.
pub fn resolve_folder(folder: &str) -> PathBuf {
    let f = PathBuf::from(folder.trim().trim_matches('"'));
    if f.is_absolute() { f } else { db::TEAMS_DIR.join(f) }
}

/// mode: 'guided' (it interviews you) or 'describe' (designs straight away with stated assumptions). size: see SIZES.
pub fn start(folder: &str, mode: &str, size: &str, text: &str) -> Res<i64> {
    let folder = resolve_folder(folder);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let f = folder.to_string_lossy();
    let id = db::ex("INSERT INTO creations(folder,mode,created,status,since) VALUES(?1,?2,?3,'thinking',?3)", (&f, mode, now()));
    let how = if mode == "guided" {
        "We are in the discovery phase, in a chat inside an app. Ask me your questions a few at a time, in plain language, and wait for my \
         answers."
    } else {
        "Don't ask me questions: use sensible defaults and list them as assumptions, then reply with the design now."
    };
    let first = format!(
        "Use the agent-creator:universal-agent-creator skill to design an AI agent team for me, to live in this folder:\n{f}\n{how} Do not \
         write or change any files yet: the user reviews the design in the app first.\nYou are running inside the Agent Team Studio app, not an \
         interactive Claude Code window. The app writes nothing until\nthe user presses its \"Build this team\" button, and then it gives you \
         write access and installs the files.\nSo never tell the user to leave plan mode, press Shift+Tab, approve permissions, or copy files by \
         hand; if they ask\nyou to \"go ahead\" or \"provide access\", tell them to review the design and press \"Build this team\".\n{PROPOSAL}\n{}\n\n\
         My request:\n{text}",
        size_rule(size)
    );
    let shown = text.to_string();
    bg(id, move || turn(id, &shown, first));
    Ok(id)
}

pub fn reply(id: i64, text: &str) {
    let t = text.to_string();
    bg(id, move || turn(id, &t, t.clone()));
}

/// Ask for the same design, as edited so far, with fewer teammates.
pub fn smaller(id: i64, design: &Value) {
    let p = format!(
        "Make this team smaller. This is the design now, with my edits:\n```json\n{design}\n```\n\
         Merge teammates whose work one teammate can do, and drop those the job does not really need. Use at least one teammate fewer; \
         one worker and one read-only reviewer is enough for most jobs. A teammate that takes over work also gets the tools and skills \
         it needs from the merged ones. Keep every rule in ask_first and never, and keep everything else unless a merge changes it. \
         Don't ask questions: reply with the whole new design ONLY, in one ```json block with the same fields."
    );
    bg(id, move || turn(id, "Make this team smaller.", p));
}

fn bg(id: i64, f: impl FnOnce() + Send + 'static) {
    spawn(f, move |e| {
        let _ = guarded(|| {
            say(id, "app", &format!("Error: {e}"));
            set_status(id, "error");
        });
    });
}

fn turn(id: i64, shown: &str, prompt: String) {
    let c = must(id);
    say(id, "You", shown);
    db::ex("UPDATE creations SET status='thinking', since=?, hidden=0 WHERE id=?", (now(), id));
    let r = engine::run(Run {
        cwd: c.s("folder").into(),
        prompt,
        plan: true,
        resume: c.s("session").into(),
        key: format!("create-{id}"),
        plugins: vec![db::PLUGIN_DIR.clone()],
        ..Default::default()
    });
    work::record(0, "creator", &r, 0, "");
    if !r.session.is_empty() {
        db::ex("UPDATE creations SET session=? WHERE id=?", (&r.session, id));
    }
    let design = r.text.contains("```").then(|| work::parse_json(&r.text)).flatten().filter(|d| d["agents"].as_array().is_some_and(|a| !a.is_empty()));
    if let Some(d) = design {
        say(id, "Agent Creator", "Here is the proposed team. Review and edit it, then press Build.");
        db::ex("UPDATE creations SET status='proposal', proposal=? WHERE id=?", (d.to_string(), id));
    } else if r.text.is_empty() {
        say(id, "Agent Creator", &format!("(no reply: {})", head(&r.error, 300)));
        set_status(id, "error");
    } else {
        say(id, "Agent Creator", &r.text);
        set_status(id, "interview");
    }
}

/// design: the proposal as you edited it; each agent may carry "skills": [{name, id}].
pub fn build(id: i64, design: Value) {
    if scan::exe().is_none() && !cfg!(test) {
        return say(id, "app", scan::MISSING); // before spending tokens: no skill may be installed without the check
    }
    db::ex("UPDATE creations SET status='building', since=?, hidden=0, proposal=? WHERE id=?", (now(), design.to_string(), id));
    say(id, "You", "Approved. Build it.");
    bg(id, move || run_build(id, &design));
}

/// At start: a design or build that was running when the Studio closed will never finish.
pub fn recover() {
    for c in q("SELECT id, status FROM creations WHERE status IN ('thinking','building')", []) {
        let next = if c.s("status") == "building" { "Press Build this team to start the build again." } else { "Send your message again." };
        say(c.id(), "app", &format!("The Studio was closed while this was running. {next}"));
        set_status(c.id(), "error");
    }
}

/// [(name, library id)] default skills for a designed teammate. An empty id means: fetched during the build.
pub fn suggested(name: &str, role: &str) -> Vec<(String, String)> {
    let lib = alts::all(alts::LIB, alts::NEW); // waiting ones too, so a failed one is never suggested
    skills::defaults_for(name, role)
        .into_iter()
        .filter_map(|k| {
            let known = skills::known(k)?;
            match lib.iter().find(|d| alts::is_from(&d.source, known.repo, known.path)) {
                Some(d) if !d.blocked.is_empty() => None,
                Some(d) => Some((d.name.clone(), if d.pending { String::new() } else { d.id.clone() })),
                None => Some((k.into(), String::new())),
            }
        })
        .collect()
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map_or(&[], Vec::as_slice)
}

/// A name as the builder writes it in an agent file: "Test Writer" -> "test-writer".
fn kebab(name: &str) -> String {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-")
}

/// Give each teammate the skills chosen in the review. One that fails is skipped and told.
pub fn add_skills(tid: i64, agents: &[Value], log: &dyn Fn(&str)) {
    let path = db::get_team(tid).s("path").to_string();
    let have: HashMap<String, (String, PathBuf)> = T::agents(&path).into_iter().map(|a| (kebab(&a.name), (a.name, a.file))).collect();
    let mut bad = BTreeSet::new();
    for a in agents {
        let (who, want) = (work::text(&a["name"]), arr(a, "skills"));
        if want.is_empty() {
            continue;
        }
        let names: Vec<String> = want.iter().map(|s| work::text(&s["name"])).collect();
        let Some((who, file)) = have.get(&kebab(&who)) else {
            log(&format!("{who} is not in the built team, so these skills were not added: {}", names.join(", ")));
            continue;
        };
        let mut got = vec![];
        for (s, name) in want.iter().zip(&names).filter(|(_, n)| !bad.contains(*n)).collect::<Vec<_>>() {
            let id = work::text(&s["id"]);
            let r = if id.is_empty() { skills::install_for(&path, file, name) } else { alts::give(&id, tid, std::slice::from_ref(who)).map(|_| ()) };
            match r {
                Ok(()) => got.push(name.as_str()),
                Err(e) => {
                    // no network, failed check: the team still works without it
                    log(&if e.contains(name) { e } else { format!("{name} was not added: {e}") });
                    bad.insert(name.clone());
                }
            }
        }
        if !got.is_empty() {
            log(&format!("Skills added for {who}: {}", got.join(", ")));
        }
    }
    scan::adopt(tid);
}

fn run_build(id: i64, design: &Value) {
    let c = must(id);
    let folder = PathBuf::from(c.s("folder"));
    let mut shown = design.clone();
    for a in shown["agents"].as_array_mut().into_iter().flatten() {
        let names: Vec<String> = arr(a, "skills").iter().map(|s| work::text(&s["name"])).collect();
        a["skills"] = json!(names);
    }
    let max = scan::MAX_SCORE;
    let prompt = format!(
        "The user reviewed and approved this design in the app (they may have edited it):\n```json\n{}\n```\n\
         Now build it with the agent-creator:universal-agent-creator skill, in this folder only: {}\n\
         Do the file generation (agents, skills, lead playbook, settings.json permissions, .mcp.json if needed, reference-docs,\n\
         design docs). Skip the sample run to save usage.\n\
         Skills: the user chose the ready-made ones, listed under \"skills\" for each agent. The app installs those and adds them to\n\
         the agents right after you finish. So don't research, download, copy or write them, and don't name them in an agent's\n\
         frontmatter. Write only skills this team needs that no listed one covers, in your own words.\n\
         IMPORTANT, file locations: Claude Code does not let you write inside any `.claude` folder here. So write everything\n\
         that belongs in `.claude/` into `{STAGING}/claude/` instead, with the same layout (`{STAGING}/claude/agents/x.md`,\n\
         `{STAGING}/claude/skills/<name>/SKILL.md`, `{STAGING}/claude/settings.json`, ...). Everything else (.mcp.json, README,\n\
         reference-docs, design docs) goes in its normal place. The app moves the staged files into `.claude/` and runs the\n\
         validator itself right after you finish, so don't run the validator or ask the user to copy anything.\n\
         Use \"good\" and \"critical\" from the design as the quality criteria in the agents, the reviewer and the lead playbook.\n\
         The app itself adds the permission to write in \"output_folders\" to settings.json, so don't put a bare \"Edit\" or \"Write\" in\n\
         its ask or deny list; agents save their work in those folders.\n\
         Security: the app scans every staged skill with SkillSpector and leaves out any with a risk score over {max} or a CRITICAL\n\
         finding. Before you put an MCP server in .mcp.json, run `skillspector scan <its source> --no-llm` yourself (it can take\n\
         minutes, so set a long timeout). If the score is over {max}, there is any CRITICAL finding or the scan fails, leave that\n\
         server out and say so in your summary.\n\
         Don't ask questions: use the design and its assumptions. Never write outside this folder.\n\
         Finish with a short summary of what you built and what the user must set up before first use.",
        serde_json::to_string_pretty(&shown).unwrap_or_default(),
        folder.display()
    );
    let r = engine::run(Run {
        cwd: c.s("folder").into(),
        prompt,
        mode: "acceptEdits",
        allowed: BUILD_TOOLS.map(str::to_string).into(),
        resume: c.s("session").into(),
        plugins: vec![db::PLUGIN_DIR.clone()],
        key: format!("create-{id}"),
        on_text: Some(Arc::new(move |s: &str| say(id, "build", head(s, 600)))),
        ..Default::default()
    });
    work::record(0, "creator", &r, 0, "");
    let log = |m: &str| say(id, "build", m);
    if !r.error.is_empty() {
        // half a team must not look finished
        say(id, "Agent Creator", &format!("The build stopped before it was finished, so no team was added. Press Build to try again. {}", tail(&r.error, 800)));
        return set_status(id, "error");
    }
    let mut bad = BTreeMap::new();
    for src in staged(&folder) {
        for f in ls(src.join("skills")).into_iter().filter(|f| f.join("SKILL.md").exists() && !f.join("SOURCE.md").exists()) {
            let _ = write(f.join("SOURCE.md"), format!("{}\n", alts::WRITTEN));
        }
        bad.extend(scan::screen(&src.join("skills"), &folder.join(scan::BLOCKED), &log));
    }
    let moved = install_staged(&folder).unwrap_or_else(|e| panic!("{e}"));
    if moved > 0 {
        log(&format!("Installed {moved} file(s) into .claude/"));
    }
    let ok = allow_folders(&folder, &work::texts(&design["output_folders"]));
    if !ok.is_empty() {
        log(&format!("The team may save its work without asking in: {}", ok.join(", ")));
    }
    if design["trust"] == true {
        match trust::trust(c.s("folder"), &ai::claude_config(ai::for_path(c.s("folder")).as_ref())) {
            Ok(()) => log("Marked this folder as trusted in Claude Code (you ticked that before building)."),
            Err(e) => log(&format!("Could not mark this folder as trusted: {e}")),
        }
    }
    let rep = report(&folder);
    if !rep.is_empty() {
        log(&format!("Validation:\n{}", tail(&rep, 2500)));
    }
    let Some(p) = T::find_teams(&folder, 3).into_iter().next() else {
        say(id, "Agent Creator", &format!("The build finished without a team folder. {}", tail(&r.text, 800)));
        return set_status(id, "error");
    };
    let path = p.to_string_lossy().to_string();
    for a in T::agents(&path) {
        for name in bad.keys() {
            let _ = skills::detach(&a.file, name);
        }
    }
    if !bad.is_empty() {
        let list: Vec<String> = bad.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        say(
            id,
            "Agent Creator",
            &format!("**Not installed, they failed the security check:**\n{}\n\nThey are in `{}` for you to look at.", db::bullets(&list), scan::BLOCKED),
        );
    }
    if let Err(e) = scan::add_rule(&p) {
        log(&format!("Could not add the security rule to CLAUDE.md: {e}"));
    }
    let old = db::one("SELECT id FROM teams WHERE path=?", [&path]);
    let name = Some(work::text(&design["team_name"])).filter(|n| !n.is_empty()).unwrap_or_else(|| name_of(&p));
    let tid = old.as_ref().map_or_else(|| db::ex("INSERT INTO teams(name,path) VALUES(?,?)", (&name, &path)), Row::id);
    scan::adopt(tid);
    add_skills(tid, arr(design, "agents"), &|m| say(id, "Agent Creator", m));
    team_tests::set_criteria(tid, work::texts(&design["good"]), work::texts(&design["critical"]), &work::text(&design["pass_mark"]));
    if old.is_none()
        && let Ok(g) = db::setting(&format!("create_group:{id}")).parse::<i64>()
    {
        db::ex("UPDATE teams SET group_id=? WHERE id=?", [g, tid]);
    }
    if let Some(v) = db::one("SELECT v FROM settings WHERE k=?", [format!("create_tools:{id}")]) {
        db::set_tools(tid, v.s("v").split(',')); // what you ticked when creating it
    }
    say(id, "Agent Creator", if r.text.is_empty() { "Built." } else { &r.text });
    db::ex("UPDATE creations SET status='done', team_id=? WHERE id=?", [tid, id]);
}

const STAGING: &str = "_studio_staging";

fn staged(folder: &Path) -> Vec<PathBuf> {
    let made = ls(folder).into_iter().map(|p| p.join("install").join("claude"));
    std::iter::once(folder.join(STAGING).join("claude")).chain(made).chain([folder.join("install").join("claude")]).filter(|s| s.is_dir()).collect()
}

/// Copy <folder>/_studio_staging/claude/** into <folder>/.claude/ (this app may write there; the agent may not). Also
/// picks up an `install/claude` folder a creator may have made by itself. Returns how many files were copied.
fn install_staged(folder: &Path) -> Res<usize> {
    let mut n = 0;
    for src in staged(folder) {
        n += files(&src).len();
        copy_dir(&src, &folder.join(".claude"))?;
    }
    if n > 0 {
        remove_dir(&folder.join(STAGING));
    }
    Ok(n)
}

/// Let the team write in its own output folders without asking (Claude Code's Edit rules cover Write too). Returns the
/// folders allowed; anything that isn't a plain subfolder is left out.
fn allow_folders(folder: &Path, names: &[String]) -> Vec<String> {
    let p = folder.join(".claude").join("settings.json");
    let mut ok: Vec<String> = vec![];
    for n in names {
        let n = n.trim().replace('\\', "/").trim_end_matches('/').to_string();
        // plain subfolders only: no "..", drive, "*" or dot-folder
        let safe = re(r"^\w[\w .-]*(/\w[\w .-]*)*$").is_match(&n) && !n.split('/').next().unwrap_or("").eq_ignore_ascii_case("reference-docs");
        if safe && !ok.contains(&n) {
            ok.push(n);
        }
    }
    if ok.is_empty() || !folder.join(".claude").is_dir() {
        return vec![];
    }
    let mut data: Value = if p.exists() { serde_json::from_str(&text_of(&p)).unwrap_or(Value::Null) } else { json!({}) };
    if !data.is_object() {
        return vec![]; // the validator reports the broken file
    }
    if !data["permissions"].is_object() {
        data["permissions"] = json!({});
    }
    let mut allow = work::texts(&data["permissions"]["allow"]);
    for n in &ok {
        let r = format!("Edit(/{n}/**)");
        if !allow.contains(&r) {
            allow.push(r);
        }
    }
    data["permissions"]["allow"] = json!(allow);
    if write(p, serde_json::to_string_pretty(&data).unwrap_or_default()).is_ok() { ok } else { vec![] }
}

pub fn stop(id: i64) {
    engine::stop(&format!("create-{id}"));
}

// ---------- the validator of the Universal Agent Creator skill ----------

const TOOLS: [&str; 31] = [
    "Agent",
    "Task",
    "AskUserQuestion",
    "Bash",
    "PowerShell",
    "Edit",
    "Write",
    "Read",
    "Glob",
    "Grep",
    "NotebookEdit",
    "WebFetch",
    "WebSearch",
    "Skill",
    "TodoWrite",
    "TaskCreate",
    "TaskGet",
    "TaskList",
    "TaskUpdate",
    "TaskStop",
    "SendMessage",
    "Monitor",
    "LSP",
    "EnterPlanMode",
    "ExitPlanMode",
    "EnterWorktree",
    "CronCreate",
    "CronDelete",
    "CronList",
    "ToolSearch",
    "ListMcpResourcesTool",
];
const AGENT_KEYS: [&str; 19] = [
    "name",
    "description",
    "tools",
    "disallowedTools",
    "model",
    "permissionMode",
    "skills",
    "mcpServers",
    "hooks",
    "memory",
    "maxTurns",
    "effort",
    "isolation",
    "background",
    "color",
    "initialPrompt",
    "omitClaudeMd",
    "autoCompactWindow",
    "experimental",
];

/// "Read, Bash(a, b)" -> its items; commas inside brackets don't split.
pub fn split_tools(v: &str) -> Vec<String> {
    let (mut out, mut cur, mut deep) = (vec![], String::new(), 0);
    for c in v.chars().chain([',']) {
        match c {
            '(' => deep += 1,
            ')' => deep -= 1,
            _ => {}
        }
        if c == ',' && deep <= 0 {
            out.push(std::mem::take(&mut cur).trim().trim_matches(['"', '\'']).to_string());
        } else {
            cur.push(c);
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

/// Checks the files of a team: (PASS | WARN | FAIL, what).
pub fn validate(root: &Path) -> Vec<(&'static str, String)> {
    let (claude, mut res) = (root.join(".claude"), vec![]);
    let mut have = BTreeSet::new();
    for p in ls(claude.join("skills")).into_iter().map(|p| p.join("SKILL.md")).filter(|p| p.exists()) {
        let name = name_of(p.parent().unwrap_or(&p));
        let (fm, body) = T::frontmatter(&p);
        res.push(if fm.is_empty() {
            ("FAIL", format!("skill {name}: no frontmatter"))
        } else if fm.get("description").is_none_or(|d| d.is_empty()) {
            ("FAIL", format!("skill {name}: missing description"))
        } else if body.lines().count() > 500 {
            ("WARN", format!("skill {name}: body >500 lines"))
        } else {
            ("PASS", format!("skill {name}"))
        });
        have.insert(name);
    }
    let (mut names, mut uses_ref) = (HashMap::<String, String>::new(), false);
    for p in files(claude.join("agents")).into_iter().filter(|p| p.extension().is_some_and(|e| e == "md")) {
        uses_ref |= text_of(&p).contains("reference-docs");
        let (tag, (fm, body)) = (format!("agent {}", name_of(&p)), T::frontmatter(&p));
        if fm.is_empty() {
            res.push(("FAIL", format!("{tag}: no frontmatter")));
            continue;
        }
        let get = |k: &str| fm.get(k).map_or("", String::as_str);
        let (n, mut errs) = (get("name"), vec![]);
        if !re("^[a-z0-9][a-z0-9-]*$").is_match(n) {
            errs.push(format!("bad/missing name '{n}'"));
        }
        if let Some(o) = names.insert(n.into(), name_of(&p)) {
            errs.push(format!("duplicate name with {o}"));
        }
        if get("description").chars().count() < 20 {
            errs.push("description missing or too short to drive delegation".into());
        }
        let mut odd: Vec<&String> = fm.keys().filter(|k| !AGENT_KEYS.contains(&k.as_str())).collect();
        odd.sort();
        res.extend(odd.iter().map(|k| ("WARN", format!("{tag}: unknown key '{k}' (ignored by Claude Code)"))));
        for t in [split_tools(get("tools")), split_tools(get("disallowedTools"))].concat() {
            let base = t.split('(').next().unwrap_or("");
            if !TOOLS.contains(&base) && base != "ReadMcpResourceTool" && !base.starts_with("mcp__") {
                errs.push(format!("unknown tool '{t}'"));
            }
        }
        for s in split_tools(get("skills")) {
            if !have.contains(&s) && !home().join(".claude").join("skills").join(&s).join("SKILL.md").exists() {
                errs.push(format!("skill '{s}' not found"));
            }
        }
        if get("permissionMode") == "bypassPermissions" {
            errs.push("permissionMode bypassPermissions not allowed".into());
        }
        if body.trim().chars().count() < 200 {
            errs.push("system prompt too short".into());
        }
        if get("tools").is_empty() {
            res.push(("WARN", format!("{tag}: no tools list - inherits ALL tools (least privilege?)")));
        }
        res.push(if errs.is_empty() { ("PASS", tag) } else { ("FAIL", format!("{tag}: {}", errs.join("; "))) });
    }
    if names.is_empty() {
        res.push(("WARN", "no agents found in .claude/agents".into()));
    }
    let docs = root.join("reference-docs");
    if uses_ref || docs.exists() {
        if docs.join("README.md").exists() {
            let index = text_of(docs.join("README.md"));
            let cell = |l: &str| l.strip_prefix('|').and_then(|r| r.split('|').next()).map(|c| c.trim().trim_matches('`').to_string());
            let listed: BTreeSet<String> = index.lines().filter_map(cell).filter(|c| c.contains('/') && !c.contains('<')).collect();
            for f in &listed {
                let there = docs.join(f).exists();
                res.push((if there { "PASS" } else { "FAIL" }, format!("reference-docs index entry '{f}'{}", if there { "" } else { " - file not found" })));
            }
            for p in files(&docs).iter().filter(|p| name_of(p) != "README.md") {
                let rel = p.strip_prefix(&docs).unwrap_or(p).to_string_lossy().replace('\\', "/");
                if !listed.contains(&rel) {
                    res.push(("WARN", format!("reference-docs/{rel} not listed in README index")));
                }
            }
        } else {
            res.push(("FAIL", "reference-docs/README.md index missing (agents refer to reference-docs)".into()));
        }
    }
    for f in [".mcp.json", ".claude/settings.json"] {
        let p = root.join(f);
        if !p.exists() {
            continue;
        }
        let text = text_of(&p);
        match serde_json::from_str::<Value>(&text) {
            Err(e) => res.push(("FAIL", format!("{f}: invalid JSON ({e})"))),
            Ok(d) => {
                res.push(("PASS", format!("{f} valid JSON")));
                if re("(sk-|ghp_|xox[bp]-|AKIA)[A-Za-z0-9]{8,}").is_match(&text) {
                    res.push(("FAIL", format!("{f}: looks like an inline secret - use ${{ENV_VAR}}")));
                }
                for (n, s) in d["mcpServers"].as_object().into_iter().flatten() {
                    if s.get("url").is_some() && s.get("type").is_none() {
                        res.push(("FAIL", format!("{f}: server '{n}' has url but no type")));
                    }
                }
            }
        }
    }
    res
}

/// The validator's result as text, "" when there is no team in the folder.
pub fn report(folder: &Path) -> String {
    if !folder.join(".claude").is_dir() {
        return String::new();
    }
    validate(folder).iter().map(|(s, m)| format!("[{s}] {m}")).collect::<Vec<_>>().join("\n")
}

#[test]
fn validator_and_folders() {
    let d = db::DATA_DIR.join("t-valid");
    let a = d.join(".claude").join("agents");
    let body = "x".repeat(250);
    write(
        a.join("good.md"),
        format!("---\nname: good\ndescription: Reviews code for bugs when asked to review.\ntools: Read, Bash(git a, b), mcp__github__get_pr\n---\n{body}"),
    )
    .unwrap();
    write(a.join("bad.md"), "---\nname: Bad_Name\ndescription: short\ntools: Read, Hack\nskills: nope\n---\nhi").unwrap();
    write(a.join("writer.md"), format!("---\nname: writer\ndescription: Writes reports using reference-docs templates.\ntools: Read\n---\n{body}")).unwrap();
    write(d.join(".mcp.json"), r#"{"mcpServers":{"x":{"url":"http://a"}}}"#).unwrap();
    let r = report(&d);
    for want in ["[PASS] agent good.md", "[FAIL] agent bad.md", "no type", "index missing", "unknown tool 'Hack'"] {
        assert!(r.contains(want), "{want}: {r}");
    }
    write(d.join("reference-docs/README.md"), "| File |\n|---|\n| templates/jd.md |\n| templates/<file> |\n").unwrap();
    write(d.join("reference-docs/extra.md"), "x").unwrap();
    let r = report(&d);
    assert!(r.contains("[FAIL] reference-docs index entry 'templates/jd.md'") && r.contains("[WARN] reference-docs/extra.md"));
    let v = ["reports", "../x", "C:/x", "a/b", ".claude", "Reference-Docs/x", "x*"].map(str::to_string);
    assert_eq!(allow_folders(&d, &v), ["reports", "a/b"]);
    assert!(text_of(d.join(".claude/settings.json")).contains("Edit(/a/b/**)"));
}
