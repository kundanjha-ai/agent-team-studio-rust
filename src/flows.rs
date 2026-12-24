//! Create Flow: animated, step-by-step flow diagrams of a team or of the whole Studio, for presenting. The diagram is
//! FlowStory JSON (https://github.com/noyitz/flowstory, Apache-2.0); the saved HTML file loads FlowStory's player and
//! style from noyitz.github.io, so it needs the internet when it opens. Built from Studio data (free), or designed by the
//! team's lead from your description (costs tokens).
use crate::db::{self, Row, q};
use crate::engine::{self, Run};
use crate::{skills, team as T, util::*, work};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const BLUE: &str = "#58a6ff";
const GREEN: &str = "#3fb950";
const ORANGE: &str = "#f0883e";
const RED: &str = "#f85149";
const PURPLE: &str = "#d2a8ff";
const GRAY: &str = "#8b949e";
const LIGHT: &str = "#79c0ff";
const SCHEMA: &str = include_str!("../assets/flow_schema.txt");
const PAGE_SPEC: &str = include_str!("../assets/flow_page.txt");

/// Where flows are saved: next to the database.
pub fn folder() -> PathBuf {
    let f = db::DATA_DIR.join("flows");
    let _ = std::fs::create_dir_all(&f);
    f
}

/// Numbered steps of one flow.
#[derive(Default)]
struct Steps(Vec<Value>);
impl Steps {
    fn arrow(mut self, text: &str, a: &str, b: &str, color: &str, edge: Value) -> Self {
        let mut s = json!({"text": text, "mode": "arrow", "from": a, "to": b, "color": color, "num": self.0.len() + 1});
        for (k, v) in edge.as_object().into_iter().flatten() {
            s[k] = v.clone();
        }
        self.0.push(s);
        self
    }
    fn light(mut self, text: &str, node: &str) -> Self {
        self.0.push(json!({"text": text, "mode": "lightup", "target": node, "badge": self.0.len() + 1}));
        self
    }
}

fn diagram(title: String, height: i64, nodes: Map<String, Value>, tips: Map<String, Value>, flows: Vec<(&str, &str, Steps)>) -> Value {
    let order: Vec<&str> = flows.iter().map(|f| f.0).collect();
    let all: Map<String, Value> = flows.into_iter().map(|(k, l, s)| (k.to_string(), json!({"label": l, "steps": s.0}))).collect();
    json!({
        "meta": {"title": title}, "canvas": {"width": 1250, "height": height}, "nodes": nodes, "tooltips": tips, "flows": all, "flowOrder": order,
        "legend": [{"label": "Request / work", "color": BLUE}, {"label": "Approved", "color": GREEN}, {"label": "Your step", "color": ORANGE},
                   {"label": "Changes asked", "color": RED}]
    })
}

/// The team's real setup: you, the lead and its plan gate, each teammate, the review (one reviewer or three checks in
/// parallel), the final approval, merge by you, and the team's schedules.
pub fn team_diagram(tid: i64) -> Value {
    let team = db::get_team(tid);
    let agents = T::agents(team.s("path"));
    let rev = T::reviewer(team.s("path"));
    let checks = work::reviewers(&team, "");
    let many = checks.len() > 1;
    let mut doers: Vec<&str> = agents.iter().map(|a| a.name.as_str()).filter(|n| Some(*n) != rev.as_deref()).collect();
    if doers.is_empty() {
        doers = if agents.is_empty() { vec!["teammate"] } else { vec![&agents[0].name] };
    }
    let flow = if team.s("review_flow").is_empty() { "agents" } else { team.s("review_flow") };
    let auto = team.on("auto_approve");
    let show = |n: &str| db::display(tid, n);
    let kind = |c: &str| match c {
        "review" => "Code review",
        "test" => "Tester",
        _ => "Security check",
    };
    let sch = q("SELECT * FROM schedules WHERE team_id=?", [tid]);
    let (box_h, gap, top) = (46, 10, 110);
    let mates_h = doers.len() as i64 * (box_h + gap) - gap;
    let mid = top + 30 + mates_h / 2;
    let (mut nodes, mut tips) = (Map::new(), Map::new());
    let mut node = |k: &str, v: Value| nodes.insert(k.into(), v);
    node("you", json!({"x": 10, "y": mid - 30, "w": 120, "h": 60, "label": "You", "type": "icon"}));
    node("lead", json!({"x": 200, "y": mid - 40, "w": 180, "h": 80, "label": "Team Lead", "color": ORANGE, "sublabel": "plans & assigns"}));
    node("mates", json!({"x": 450, "y": top, "w": 260, "h": mates_h + 60, "label": "Teammates", "type": "container", "color": GREEN}));
    for (i, n) in doers.iter().enumerate() {
        node(
            &format!("m{i}"),
            json!({"x": 470, "y": top + 40 + i as i64 * (box_h + gap), "w": 220, "h": box_h, "label": show(n), "color": GREEN, "inner": true, "fontSize": 14}),
        );
    }
    let reviewer = rev.as_deref().map(show);
    if many {
        node("review", json!({"x": 780, "y": mid - 95, "w": 200, "h": 190, "label": "Parallel review", "type": "container", "color": PURPLE}));
        for (i, (c, a)) in checks.iter().enumerate() {
            node(
                &format!("c{i}"),
                json!({"x": 795, "y": mid - 60 + i as i64 * 52, "w": 170, "h": 44, "inner": true, "fontSize": 13, "label": kind(c), "sublabel": show(a),
                       "color": PURPLE, "type": "plugin"}),
            );
        }
    } else {
        let (l, s, c) = reviewer.as_ref().map_or(("No reviewer", "work goes straight on", GRAY), |r| ("Review", r, PURPLE));
        node("review", json!({"x": 780, "y": mid - 40, "w": 200, "h": 80, "label": l, "sublabel": s, "color": c}));
    }
    let last = match flow {
        "agents" => "Reviewer approves",
        _ if auto => "Lead approves",
        "me" => "You approve",
        _ => "Lead, then you",
    };
    node("approve", json!({"x": 1050, "y": mid - 110, "w": 180, "h": 60, "label": last, "color": GREEN}));
    node("merge", json!({"x": 1050, "y": mid + 50, "w": 180, "h": 60, "label": "You merge & push", "color": ORANGE}));
    if !sch.is_empty() {
        let s = format!("{} set", sch.len());
        node("sched", json!({"x": 10, "y": top + mates_h + 110, "w": 180, "h": 56, "label": "Schedules", "sublabel": s, "color": LIGHT}));
    }
    let mut tip = |k: &str, v: Value| tips.insert(k.into(), v);
    tip("you", json!({"title": "You", "description": "You give the team requests, answer its questions, and are the only one who merges and pushes."}));
    let model = if team.s("lead_model").is_empty() { "default" } else { team.s("lead_model") };
    tip(
        "lead",
        json!({"title": "Team Lead", "description": "Plans each request into tasks, assigns teammates and checks the result.",
               "details": [["Model", model], ["Plan approval", if auto { "automatic" } else { "you approve" }]]}),
    );
    let mut details: Vec<Value> = checks.iter().map(|(c, a)| json!([kind(c), show(a)])).collect();
    if details.is_empty() {
        details.push(json!(["Reviewer", reviewer.unwrap_or("none".into())]));
    }
    tip(
        "review",
        json!({"title": "Review", "description": "Changes asked send the task back to its teammate, up to 2 rounds, then to you.", "details": details}),
    );
    let desc = match flow {
        "agents" => "The reviewer's OK is final.",
        "me" => "You give the final approval.",
        _ => "The lead signs off, then you give the final approval.",
    };
    tip("approve", json!({"title": last, "description": desc}));
    tip("merge", json!({"title": "Merge & push", "description": "Agents never merge or push. You press Merge and Push."}));
    for (i, n) in doers.iter().enumerate() {
        let d = agents.iter().find(|a| a.name == *n).map_or("", |a| head(&a.description, 300));
        tip(&format!("m{i}"), json!({"title": show(n), "description": d, "details": [["Agent", n]]}));
    }
    if !sch.is_empty() {
        let name = |s: &Row| if s.s("title").is_empty() { "Team tests".to_string() } else { s.s("title").into() };
        let d: Vec<Value> = sch.iter().take(6).map(|s| json!([name(s), format!("{}–{}", s.s("at"), s.s("until"))])).collect();
        tip("sched", json!({"title": "Schedules", "details": d}));
    }
    let no = || Value::Null;
    let mut main = Steps::default()
        .arrow("You give the team a request", "you", "lead", BLUE, json!({"toLeft": true}))
        .light("The lead plans it: splits it into tasks and picks teammates", "lead");
    if !auto {
        main = main.arrow("The plan waits for your OK", "lead", "you", ORANGE, json!({"yOff": 12})).arrow(
            "You approve the plan",
            "you",
            "lead",
            ORANGE,
            json!({"yOff": -12}),
        );
    }
    main = main.arrow("Tasks go to the teammates, each on its own branch", "lead", "m0", BLUE, json!({"glow": "mates"})).arrow(
        "A finished task goes to review",
        "m0",
        if many { "c0" } else { "review" },
        PURPLE,
        json!({"glow": "review"}),
    );
    for (i, (c, _)) in checks.iter().enumerate().skip(1) {
        main = main.light(&format!("{} checks it at the same time", kind(c)), &format!("c{i}"));
    }
    main = main.arrow(if many { "All checks pass" } else { "The reviewer approves" }, "review", "approve", GREEN, no()).arrow(
        "You merge and push the branch",
        "approve",
        "merge",
        ORANGE,
        no(),
    );
    let back = Steps::default()
        .arrow("A finished task goes to review", "m0", "review", PURPLE, no())
        .arrow("Changes asked: back to the teammate", "review", "m0", RED, json!({"yOff": 14}))
        .arrow("Fixed and sent to review again", "m0", "review", PURPLE, no())
        .arrow(
            "Still not right after 2 rounds: it comes to you",
            "review",
            "you",
            RED,
            json!({"waypoints": [{"x": 880, "y": top - 40}, {"x": 70, "y": top - 40}]}),
        );
    let mut flows = vec![("main", "Request → merge", main), ("changes", "Changes asked", back)];
    if !sch.is_empty() {
        let s = Steps::default()
            .light("At the start time a schedule makes the request", "sched")
            .arrow("The request goes to the lead (the team is started if it was paused)", "sched", "lead", BLUE, no())
            .light("The lead plans it as usual", "lead")
            .arrow("At the stop time the team is paused again", "sched", "mates", GRAY, no());
        flows.push(("sched", "Scheduled run", s));
    }
    let h = top + mates_h + if sch.is_empty() { 110 } else { 190 };
    diagram(format!("{} — how work flows", team.s("name")), h, nodes, tips, flows)
}

/// The whole Studio: you, the Studio app and its scheduler, the teams (by group), Claude, git and Jira.
pub fn studio_diagram() -> Value {
    let teams = q("SELECT t.*, g.name grp FROM teams t LEFT JOIN groups g ON g.id=t.group_id WHERE t.hidden=0 ORDER BY g.name, t.name", []);
    let mut shown: Vec<(&str, &str)> = teams.iter().take(8).map(|t| (t.s("name"), t.s("grp"))).collect();
    if shown.is_empty() {
        shown.push(("Your teams", ""));
    }
    let (box_h, gap, top) = (50, 12, 120);
    let th = shown.len() as i64 * (box_h + gap) - gap;
    let mid = top + 30 + th / 2;
    let (mut nodes, mut tips) = (Map::new(), Map::new());
    let mut node = |k: &str, v: Value| nodes.insert(k.into(), v);
    node("you", json!({"x": 10, "y": mid - 30, "w": 120, "h": 60, "label": "You", "type": "icon"}));
    node("studio", json!({"x": 190, "y": mid - 45, "w": 200, "h": 90, "label": "Agent Team Studio", "sublabel": "desktop app", "color": BLUE, "fontSize": 17}));
    node("loop", json!({"x": 190, "y": top + th + 170, "w": 200, "h": 60, "label": "Scheduler loop", "sublabel": "schedules, queue", "color": LIGHT}));
    node("teams", json!({"x": 460, "y": top, "w": 280, "h": th + 60, "label": "Teams", "type": "container", "color": GREEN}));
    node("claude", json!({"x": 830, "y": mid - 45, "w": 200, "h": 90, "label": "Claude Code", "sublabel": "claude -p per agent", "color": PURPLE}));
    node("git", json!({"x": 830, "y": top + th + 90, "w": 200, "h": 60, "label": "Git branches", "sublabel": "one per task", "color": GRAY}));
    for (i, (n, g)) in shown.iter().enumerate() {
        let y = top + 40 + i as i64 * (box_h + gap);
        node(&format!("t{i}"), json!({"x": 480, "y": y, "w": 240, "h": box_h, "label": n, "sublabel": g, "color": GREEN, "inner": true, "fontSize": 14}));
        tips.insert(format!("t{i}"), json!({"title": n, "details": [["Group", if g.is_empty() { "none" } else { g }]]}));
    }
    let jira = teams.iter().any(|t| !t.s("jira_jql").is_empty());
    if jira {
        node("jira", json!({"x": 1060, "y": top, "w": 170, "h": 56, "label": "Jira", "sublabel": "tickets", "color": LIGHT}));
    }
    let mut tip = |k: &str, v: Value| tips.insert(k.into(), v);
    let n = db::num("SELECT COUNT(*) FROM schedules", []).to_string();
    tip(
        "studio",
        json!({"title": "Agent Team Studio", "description": "Runs your AI teams on this PC: plans, tasks, reviews, approvals, schedules, tests and token budgets.",
               "details": [["Teams", shown.len().max(teams.len()).to_string()], ["Schedules", n]]}),
    );
    tip(
        "loop",
        json!({"title": "Scheduler loop", "description": "Every few seconds: starts ready tasks, runs due schedules, stops what reached its stop time, and checks budgets."}),
    );
    tip("claude", json!({"title": "Claude Code", "description": "Each agent works as its own claude -p run in the team's folder."}));
    tip("git", json!({"title": "Git", "description": "Each task works on its own branch. Only you merge and push."}));
    let no = || Value::Null;
    let main = Steps::default()
        .arrow("You give a team a request", "you", "studio", BLUE, no())
        .arrow("The Studio hands it to the team's lead", "studio", "t0", BLUE, json!({"glow": "teams"}))
        .arrow("The lead and teammates work as Claude Code agents", "t0", "claude", PURPLE, no())
        .arrow("Each task is done on its own branch", "claude", "git", PURPLE, no())
        .arrow(
            "Review and approval come back to the Studio",
            "git",
            "studio",
            GREEN,
            json!({"fromLeft": true, "toBottom": true, "waypoints": [{"x": 290, "y": top + th + 120}]}),
        )
        .arrow("You merge and push", "studio", "you", ORANGE, json!({"yOff": 14}));
    let sched = Steps::default()
        .light("The scheduler loop runs all the time", "loop")
        .arrow("A schedule is due: the request goes to its team", "loop", "t0", LIGHT, json!({"glow": "teams"}))
        .arrow("The team works as usual", "t0", "claude", PURPLE, no())
        .arrow("At the stop time the team is paused", "loop", "teams", GRAY, no());
    let mut flows = vec![("main", "A request", main), ("sched", "A scheduled run", sched)];
    if jira {
        let j = Steps::default()
            .arrow("Open tickets are read from Jira", "jira", "studio", LIGHT, json!({"waypoints": [{"x": 1145, "y": top - 40}, {"x": 290, "y": top - 40}]}))
            .arrow("A ticket becomes a request for the team", "studio", "t0", BLUE, json!({"glow": "teams"}))
            .arrow("The result is posted back to the ticket", "studio", "jira", GREEN, json!({"yOff": -14}));
        flows.push(("jira", "Jira tickets", j));
    }
    diagram("Agent Team Studio — how it works".into(), top + th + 250, nodes, tips, flows)
}

/// (the team, its folder or the Studio's, what it is called in a prompt, its diagram)
fn subject(team_id: i64) -> (Option<Row>, String, String, Value) {
    let team = db::team(team_id);
    let base = if team.is_some() { team_diagram(team_id) } else { studio_diagram() };
    let path = team.as_ref().map_or(db::APP_DIR.to_string_lossy().into(), |t| t.s("path").to_string());
    let name = team.as_ref().map_or("the Agent Team Studio".into(), |t| format!("team {}", t.s("name")));
    (team, path, name, base)
}

fn lead_model(team: &Option<Row>) -> String {
    team.as_ref().map_or(String::new(), |t| t.s("lead_model").into())
}

/// The lead designs a flow from your description, starting from the Studio-data diagram. Costs one lead run.
pub fn custom_diagram(team_id: i64, description: &str) -> Res<Value> {
    let (team, cwd, name, base) = subject(team_id);
    let r = engine::run(Run {
        cwd,
        prompt: format!(
            "Design an animated flow diagram for a presentation. Do not change any files; reply with only JSON.\n{SCHEMA}\n\nWhat to \
             show:\n{description}\n\nThe current diagram of {name}, for reference\n(reuse its nodes where they fit, add what the description \
             needs, drop what it doesn't):\n```json\n{base}\n```\nReply with the complete diagram in one ```json block."
        ),
        plan: true,
        model: lead_model(&team),
        key: format!("flow-{team_id}-{}", short_id()),
        ..Default::default()
    });
    work::record(team_id, "", &r, 0, "flow");
    let d = work::parse_json(&r.text)
        .ok_or_else(|| format!("The lead did not reply with a diagram. {}", head(if r.error.is_empty() { &r.text } else { &r.error }, 300)))?;
    check(d).map_err(|e| format!("The lead's diagram is not usable: {e}"))
}

/// Skills Claude can use to design a page: the team's own, and the user's own (~/.claude/skills).
pub fn page_skills(team_id: i64) -> Vec<String> {
    let mut all: BTreeSet<String> = ls(home().join(".claude").join("skills")).iter().filter(|p| p.join("SKILL.md").exists()).map(name_of).collect();
    if let Some(t) = db::team(team_id) {
        all.extend(skills::installed(t.s("path")));
    }
    all.into_iter().collect()
}

fn file_name(name: &str, kind: &str) -> PathBuf {
    let slug = re("[^A-Za-z0-9_-]+").replace_all(name, "_").trim_matches('_').to_string();
    let slug = if slug.is_empty() { "flow" } else { head(&slug, 60) };
    folder().join(format!("{slug}{kind}_{}{:03}.html", stamp("%Y%m%d_%H%M%S"), (now() * 1000.0) as i64 % 1000))
}

/// Claude writes a whole flow page itself, optionally matching a style reference file and using a skill. Writes into the
/// flows folder; returns the file's path. Costs one run.
pub fn custom_page(team_id: i64, description: &str, style: &str, skill: &str) -> Res<PathBuf> {
    let (team, cwd, name, base) = subject(team_id);
    let out = file_name(team.as_ref().map_or("Studio", |t| t.s("name")), "_page");
    let style = style.trim().trim_matches('"');
    if !style.is_empty() && !Path::new(style).is_file() {
        return Err(format!("Style reference not found: {style}"));
    }
    let like = if style.is_empty() {
        String::new()
    } else {
        format!(
            "\nStyle reference: read {style} with the Read tool first. Match its look, layout and player behaviour closely; you may\nreuse its \
             player code, but replace all of its diagrams and text with this one.\n"
        )
    };
    let with = if skill.is_empty() { String::new() } else { format!("\nUse the {skill} skill to design it.\n") };
    let dir = |p: &Path| p.parent().map_or(String::new(), |d| d.to_string_lossy().into_owned());
    let r = engine::run(Run {
        cwd,
        prompt: format!(
            "Make an animated flow diagram page for a presentation.\n{PAGE_SPEC}\n\nWhat to show:\n{description}\n{like}{with}\nFacts about {name} \
             you can use (JSON):\n```json\n{base}\n```\nWrite the finished page to {} with the Write tool. If it is long, write the first part with \
             Write and add the\nrest with Edit. Do not change any other file. When done, reply with one line: DONE.",
            out.display()
        ),
        mode: "acceptEdits",
        model: lead_model(&team),
        key: format!("flowpage-{team_id}-{}", short_id()),
        dirs: vec![dir(&out), if style.is_empty() { String::new() } else { dir(Path::new(style)) }],
        only: Some(&["Read", "Write", "Edit", "Glob", "Grep", "Skill"]),
        ..Default::default()
    });
    work::record(team_id, "", &r, 0, "flow");
    let text = text_of(&out).to_lowercase();
    if !text.contains("<html") || !text.contains("</html>") {
        return Err(format!("Claude did not finish the page. {}", tail(if r.error.is_empty() { &r.text } else { &r.error }, 300)));
    }
    Ok(out)
}

/// Make sure a diagram can be drawn: required keys, steps that point at real nodes, numbered steps.
pub fn check(mut d: Value) -> Res<Value> {
    if d["nodes"].as_object().is_none_or(|n| n.is_empty()) || !d["flows"].is_object() {
        return Err("it needs nodes and flows".into());
    }
    if !d["meta"]["title"].is_string() {
        d["meta"] = json!({"title": "Flow"});
    }
    for (k, n) in d["nodes"].as_object_mut().into_iter().flatten() {
        if !["x", "y", "w", "h"].iter().all(|f| n[f].is_number()) {
            return Err(format!("node {k} has no position or size"));
        }
        if n["label"].is_null() {
            n["label"] = json!(k);
        }
    }
    let nodes = d["nodes"].clone();
    let known = |v: &Value| v.as_str().is_some_and(|k| nodes.get(k).is_some());
    for (id, f) in d["flows"].as_object_mut().into_iter().flatten() {
        if f["label"].is_null() {
            f["label"] = json!(id);
        }
        let Some(steps) = f["steps"].as_array_mut().filter(|s| !s.is_empty() && s.iter().all(Value::is_object)) else {
            return Err(format!("flow {id} has no steps"));
        };
        for (i, s) in steps.iter_mut().enumerate() {
            let i = i + 1;
            if s["text"].is_null() {
                s["text"] = json!(format!("Step {i}"));
            }
            if s["mode"] == "lightup" {
                if !known(&s["target"]) {
                    return Err(format!("flow {id} step {i} lights up an unknown node"));
                }
                s["badge"] = json!(i);
            } else {
                if !known(&s["from"]) || !known(&s["to"]) {
                    return Err(format!("flow {id} step {i} points at an unknown node"));
                }
                (s["mode"], s["num"]) = (json!("arrow"), json!(i));
                if s["color"].is_null() {
                    s["color"] = json!(BLUE);
                }
            }
        }
    }
    let mut order = work::texts(&d["flowOrder"]);
    order.retain(|f| d["flows"].get(f).is_some());
    if order.is_empty() {
        order = d["flows"].as_object().into_iter().flatten().map(|(k, _)| k.clone()).collect();
    }
    d["flowOrder"] = json!(order);
    Ok(d)
}

/// One HTML file: FlowStory's page layout with the diagram inside, auto-playing in a loop.
fn html(d: &Value) -> String {
    let title = d["meta"]["title"].as_str().unwrap_or("Flow").replace(['<', '>', '&'], "");
    // the data can't close the script early
    include_str!("../assets/flow.html").replace("%TITLE%", &title).replace("%DATA%", &d.to_string().replace("</", "<\\/"))
}

/// Write the flow's HTML (and its JSON, to edit later) into the flows folder. Returns the HTML path.
pub fn save(d: &Value, name: &str) -> Res<PathBuf> {
    let p = file_name(name, "");
    write(&p, html(d))?;
    write(p.with_extension("json"), serde_json::to_string_pretty(d).unwrap_or_default())?;
    Ok(p)
}

#[test]
fn diagrams() {
    let n = json!({"a": {"x": 0, "y": 0, "w": 1, "h": 1}, "b": {"x": 9, "y": 0, "w": 1, "h": 1}});
    assert!(check(json!({"nodes": n, "flows": {"f": {"steps": [{"from": "a", "to": "zz"}]}}})).is_err());
    let mut ok = check(json!({"nodes": n, "flows": {"f": {"steps": [{"from": "a", "to": "b"}, {"mode": "lightup", "target": "b"}]}}})).unwrap();
    assert_eq!(ok["flows"]["f"]["steps"][1]["badge"], 2);
    ok["meta"]["title"] = json!("x</script><b>");
    assert_eq!(html(&ok).matches("</script>").count(), 1);
}
