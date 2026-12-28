//! Schedules: work that repeats on chosen days, inside a start and stop time.
use super::{Do, Form, NONE, Reply, common::*, confirm, dialog, html::*, live, members::MODELS, page as page_, there};
use crate::{
    db::{self, Row},
    schedules::{self, DAYS, New, Opts},
    util::*,
};
use serde_json::json;

struct Job {
    title: &'static str,
    kind: &'static str,
    goal: &'static str,
    days: &'static str,
    at: &'static str,
    until: &'static str,
    icon: &'static str,
    group: &'static str,
    about: &'static str,
}

/// Ready-made schedules. The first two are the examples shown when there are none yet.
const CATALOG: [Job; 8] = [
    Job {
        title: "Check open Jira bugs",
        kind: "task",
        goal: "Look at the Jira bugs opened since the last run, find the likely cause of each and plan fixes.",
        days: "0,1,2,3,4",
        at: "09:00",
        until: "18:00",
        icon: "bug_report",
        group: "Jira",
        about: "Each working morning the lead looks at new bugs and plans fixes.",
    },
    Job {
        title: "Weekly team tests",
        kind: "tests",
        goal: "",
        days: "4",
        at: "17:00",
        until: "19:00",
        icon: "science",
        group: "Testing",
        about: "Runs the team's tests every Friday evening.",
    },
    Job {
        title: "Nightly build check",
        kind: "task",
        goal: "Build every project in the workspace and report any build failure with its likely cause. Do not change code.",
        days: "0,1,2,3,4,5,6",
        at: "22:00",
        until: "02:00",
        icon: "build",
        group: "Build",
        about: "Catches a broken build overnight.",
    },
    Job {
        title: "Code review sweep",
        kind: "task",
        goal: "Review the changes made since the last run against the coding standards and list the problems found, most serious first.",
        days: "0,1,2,3,4",
        at: "14:00",
        until: "17:00",
        icon: "rate_review",
        group: "Quality",
        about: "A daily review of new changes.",
    },
    Job {
        title: "Test coverage gaps",
        kind: "task",
        goal: "Find code that has no test cases and suggest the most important tests to add, with the reason for each.",
        days: "2",
        at: "10:00",
        until: "13:00",
        icon: "fact_check",
        group: "Testing",
        about: "Weekly list of the tests most worth adding.",
    },
    Job {
        title: "Weekly release notes draft",
        kind: "task",
        goal: "Collect the work finished this week and draft release notes: new features, fixes and known issues.",
        days: "4",
        at: "15:00",
        until: "17:00",
        icon: "description",
        group: "Release",
        about: "A draft of this week's release notes every Friday.",
    },
    Job {
        title: "Dependency and security check",
        kind: "task",
        goal: "Check the components and libraries used for known security issues and outdated versions, and report what should be updated. Do not update anything.",
        days: "0",
        at: "10:00",
        until: "12:00",
        icon: "shield",
        group: "Security",
        about: "A Monday check of libraries for security issues.",
    },
    Job {
        title: "Stale branch report",
        kind: "task",
        goal: "List the git branches with no commits in the last 30 days and suggest which can be deleted. Do not delete or push anything.",
        days: "0",
        at: "09:00",
        until: "10:00",
        icon: "account_tree",
        group: "Git",
        about: "A weekly list of old branches to clean up.",
    },
];

impl Job {
    fn row(&self) -> Row {
        Row(json!({"title": self.title, "kind": self.kind, "goal": self.goal, "days": self.days, "at": self.at, "until": self.until})
            .as_object()
            .cloned()
            .unwrap_or_default())
    }
}

fn result_colors(r: &str) -> (&'static str, &'static str) {
    match r {
        "started" => ("var(--okbg)", "var(--ok)"),
        "skipped" => ("var(--hover)", "var(--ink2)"),
        "failed" => ("var(--badbg)", "var(--bad)"),
        "waiting" => ("var(--askbg)", "var(--ask)"),
        _ => ("var(--hover)", "var(--ink2)"),
    }
}

fn chip(text: &str, bg: &str, fg: &str) -> Html {
    h!(r#"<span class="rchip no-shrink" style="background:{};color:{}">{}</span>"#, bg, fg, text)
}

fn name(s: &Row) -> &str {
    if s.s("title").is_empty() { "Team tests" } else { s.s("title") }
}

// ----- the window to make or change one -----

/// What will happen, in words, for what is chosen in the window.
pub fn hint(r: &Form) -> Html {
    let mut ds: Vec<usize> = r.all("day").iter().filter_map(|d| d.parse().ok()).filter(|d| *d < 7).collect();
    ds.sort_unstable();
    let when = match ds[..] {
        [] => "no days chosen".to_string(),
        [0, 1, 2, 3, 4, 5, 6] => "every day".into(),
        [0, 1, 2, 3, 4] => "every weekday".into(),
        _ => ds.iter().map(|d| DAYS[*d]).collect::<Vec<_>>().join(", "),
    };
    let (a, b) = (r.or("at", "--:--"), r.or("until", "--:--"));
    let next = if b < a { " the next day" } else { "" };
    let text = if r.s("kind") == "tests" {
        format!("On {when} at {a} the team's tests start. If they are still running at {b}{next}, they are stopped.")
    } else {
        format!(
            "On {when} at {a} the team is started and the lead plans this request. At {b}{next} the team is paused again (only if the schedule started it); work already running finishes its current step."
        )
    };
    h!(
        r#"<div class="row nw top" style="background:var(--hover);border:1px solid var(--line);border-radius:10px;padding:10px 12px">{}<div class="col g4"><div class="t13">{}</div><div class="muted t12">Runs only while the Studio is open. The lead's plan waits for your OK unless the team has auto-approval, and every run counts against the budgets.</div></div></div>"#,
        icon("info", 18, "var(--ink2)"),
        text
    )
}

/// `s`: the schedule to change, or what a new one starts with.
fn edit(s: &Row) -> Res<Reply> {
    let teams: Vec<(String, String)> = db::q("SELECT id, name, auto_approve FROM teams WHERE solo=0 ORDER BY name", [])
        .iter()
        .map(|t| (t.id().to_string(), t.s("name").to_string()))
        .collect();
    let first = teams.first().ok_or("Create a team first.")?.0.clone();
    let or = |k: &str, d: &str| if s.s(k).is_empty() { d.to_string() } else { s.s(k).to_string() };
    let (id, kind, days, o) = (s.i("id"), or("kind", "task"), or("days", "0,1,2,3,4"), schedules::opts(s));
    let team = if s.i("team_id") > 0 { s.i("team_id").to_string() } else { first };
    let card = |k: &str, ic: &str, title: &str, text: &str| {
        h!(
            r#"<label class="kindcard{}"><input type="radio" name="kind" value="{}" data-kind{}><div class="row nw">{}<span class="b t14">{}</span></div><div class="muted t12">{}</div></label>"#,
            if kind == k { " on" } else { "" },
            k,
            Html(if kind == k { " checked" } else { "" }.into()),
            icon(ic, 20, "var(--ink2)"),
            title,
            text
        )
    };
    let auto = db::team(super::id(&team)).is_some_and(|t| t.i("auto_approve") > 0);
    let mut models = vec![("", "Team setting")];
    models.extend(MODELS.iter().filter(|m| m.0 != "inherit").copied());
    let plain = o == Opts { approve: "team".into(), model: String::new(), limit: 0, wait: false };
    dialog(
        640,
        0,
        h!(
            r#"<div class="row nw g12">{}<div><h2>{}</h2><div class="muted t14">Work that repeats on its own, in a time window you choose.</div></div></div>{}{}<div class="row g12" style="align-items:stretch">{}{}</div>
<div class="col g12" data-show="kind=task">{}{}{}</div>{}<div class="row">{}<span style="width:8px"></span>{}{}</div><div class="row nw g12">{}{}</div><div data-echo="/part/schedules" data-on="kind,day,at,until"></div><div data-show="kind=task">{}</div><div class="row right">{}{}</div>"#,
            badge_icon("event_repeat", 40, "var(--hover)", "var(--ink2)"),
            if id > 0 { "Edit schedule" } else { "New schedule" },
            eyebrow("1 · What"),
            select("team", "Team", &teams, &team),
            card("task", "assignment", "A request for the lead", "The lead plans it and the team does it"),
            card("tests", "science", "Run the team's tests", "Checks the team still works as expected"),
            input("title", "Title", s.s("title")).ph("e.g. Check open Jira bugs"),
            area("goal", "What should the team do each time?", s.s("goal"))
                .ph("e.g. Look at the Jira bugs opened since the last run, find the cause of each and plan fixes."),
            input("workdir", "Source code folder (optional)", s.s("workdir")),
            eyebrow("2 · When"),
            each(DAYS.iter().enumerate(), |(i, n)| h!(
                r#"<label class="daychip" title="{}"><input type="checkbox" name="day" value="{}"{}>{}</label>"#,
                n,
                i,
                Html(if days.split(',').any(|d| d == i.to_string()) { " checked" } else { "" }.into()),
                &n[..2]
            )),
            btn("Weekdays", "").cls("flat small").post("/do/schedules/days/0,1,2,3,4"),
            btn("Every day", "").cls("flat small").post("/do/schedules/days/0,1,2,3,4,5,6"),
            input("at", "Start time", &or("at", "09:00")).a("type", "time").cls("grow"),
            input("until", "Stop time", &or("until", "18:00")).a("type", "time").cls("grow"),
            fold(
                "opts",
                !plain,
                h!(r#"<span class="eyebrow">3 · Options (optional)</span>"#),
                h!(
                    r#"<div class="col g12"><div class="muted t14">Only for this schedule's requests. Leave them on Team setting to use the team's.</div><div class="row nw g12">{}{}</div>{}{}</div>"#,
                    select(
                        "approve",
                        "Lead's plan",
                        &[
                            ("team", if auto { "Team setting (auto-approve)" } else { "Team setting (asks you)" }),
                            ("auto", "Approve the lead's plan automatically"),
                            ("ask", "Always ask me first"),
                        ],
                        &o.approve
                    )
                    .cls("grow"),
                    select("model", "Lead's model for planning", &models, &o.model).cls("grow"),
                    number("limit", "Token limit per run (0 = no limit)", o.limit, 0, 0)
                        .a("step", "50000")
                        .tip("When the request and its tasks pass this many tokens, they are paused"),
                    switch("wait", "If a budget is reached at the start time, wait and start once there is budget again (until the stop time)", o.wait)
                )
            ),
            btn("Cancel", "").flat().js("close"),
            btn("Save schedule", "check").post(format!("/do/schedules/save/{id}"))
        ),
    )
}

pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    match p {
        ["new"] => edit(&CATALOG.get(r.s("job").parse().unwrap_or(usize::MAX)).map_or_else(Row::default, Job::row)),
        ["edit", id] => edit(&there("schedules", super::id(id))?),
        ["delete", id] => {
            let s = there("schedules", super::id(id))?;
            confirm(
                &format!("Delete the schedule \"{}\"?", name(&s)),
                h!(r#"<div class="tx2 t14">Requests it already made stay.</div>"#),
                btn("Delete", "").cls("red").post(format!("/do/schedules/delete/{}", s.id())),
                "Cancel",
            )
        }
        _ => Err(NONE.into()),
    }
}

// ----- the page -----

fn catalog(rows: &[Row]) -> Html {
    h!(
        r#"<div class="muted t13">Ready-made jobs. Add one, then change its team, days or times before you save. Each run of a task job costs a lead plan plus the work it makes.</div><div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(300px,1fr));gap:14px">{}</div>"#,
        each(CATALOG.iter().enumerate(), |(i, j)| {
            let added = rows.iter().any(|r| if j.kind == "tests" { r.s("kind") == "tests" } else { r.s("title") == j.title });
            h!(
                r#"<div class="panel col p16" data-item style="min-width:0"><div class="row nw">{}<span class="b t14 trunc grow">{}</span>{}</div><div class="tx2 t13">{}</div>{}<div class="row nw">{}<span class="mono t12">{}</span></div><div class="row" style="margin-top:auto;padding-top:6px">{}<span class="sp"></span>{}</div></div>"#,
                icon(j.icon, 20, "var(--ink2)"),
                j.title,
                chip(j.group, "var(--hover)", "var(--ink2)"),
                j.about,
                when(!j.goal.is_empty(), || h!(r#"<div class="muted t12 clamp2" title="{}">{}</div>"#, j.goal, j.goal)),
                icon("schedule", 15, "var(--mut)"),
                schedules::when(&j.row()),
                when(added, || chip("Added", "var(--okbg)", "var(--ok)")),
                btn(if added { "Add again" } else { "Add schedule" }, "add")
                    .cls(if added { "flat small" } else { "small" })
                    .dlg(format!("/dlg/schedules/new?job={i}"))
            )
        })
    )
}

fn nothing() -> Html {
    h!(
        r#"<div class="panel col g12" style="padding:40px;align-items:center">{}<div class="b t18">No schedules yet</div><div class="muted">Start from an example, or press New schedule.</div><div class="row g12" style="align-items:stretch;justify-content:center">{}</div>{}</div>"#,
        icon("event_repeat", 44, "var(--ink2)"),
        each(CATALOG.iter().take(2).enumerate(), |(i, j)| h!(
            r#"<div class="kindcard col g4" style="width:280px;max-width:100%" data-dialog="/dlg/schedules/new?job={}"><div class="row nw">{}<span class="b t14 trunc">{}</span></div><div class="muted t12">{}</div><div class="t12" style="color:var(--ink2);margin-top:auto;padding-top:6px">Use this example →</div></div>"#,
            i,
            icon(if j.kind == "tests" { "science" } else { "assignment" }, 18, "var(--ink2)"),
            j.title,
            schedules::when(&j.row())
        )),
        btn(&format!("Browse the job catalog ({})", CATALOG.len()), "apps").flat().q("tab=catalog")
    )
}

fn line(s: &Row, off: bool, open: bool) -> Html {
    let id = s.id();
    let (running, paused, on) = (s.f("stop_at") > 0.0, s.on("paused") || off, schedules::days_of(s));
    let (task, day) = (s.s("kind") != "tests", |ts: f64| stamp_at(ts, "%a %H:%M"));
    let o = schedules::opts(s);
    let mut chips: Vec<String> = vec![];
    if task {
        chips.extend(match o.approve.as_str() {
            "auto" => Some("auto-approve".into()),
            "ask" => Some("asks you".into()),
            _ => None,
        });
        chips.extend((!o.model.is_empty()).then(|| format!("lead: {}", o.model)));
        chips.extend((o.limit > 0).then(|| format!("limit {}", fmt(o.limit))));
        chips.extend(o.wait.then(|| "waits for budget".to_string()));
    }
    let next = schedules::next_run(s, now());
    let two = |a: &str, col: &str, b: String| h!(r#"<div class="b t13" style="color:{}">{}</div><div class="muted t12">{}</div>"#, col, a, b);
    let (tally, runs) = (schedules::tally(id), schedules::history(id, 10));
    let counts: Vec<_> = ["started", "skipped", "waiting", "failed"].into_iter().filter_map(|k| tally.get(k).filter(|n| **n > 0).map(|n| (k, *n))).collect();
    h!(
        r#"<div class="stab-row{}" data-item><div class="stab-grid"><div class="col g4" style="min-width:0"><div class="row nw">{}<span class="b t14 trunc">{}</span></div><div class="row">{}{}</div>{}<div class="muted t12 trunc">{}</div>{}</div>
<div class="col" style="min-width:0"><div class="row nw g4"><span class="b mono t15" style="color:var(--ink)">{}</span>{}<span class="b mono t15" style="color:var(--ink2)">{}</span></div><div class="dayrow row nw g4">{}</div></div><div>{}</div>
<div class="col g4" style="min-width:0"><div class="row g4">{}</div>{}{}</div><div class="row nw g4">{}{}{}<span class="sp"></span>{}</div></div>{}</div>"#,
        if s.on("paused") { " off" } else { "" },
        icon(if task { "assignment" } else { "science" }, 18, "var(--ink2)"),
        name(s),
        if running {
            chip("Running now", "var(--runbg)", "var(--run)")
        } else if paused {
            chip("Paused", "var(--hover)", "var(--mut)")
        } else {
            chip("Active", "var(--hover)", "var(--ink)")
        },
        chip(if task { "Task" } else { "Tests" }, "var(--hover)", "var(--ink2)"),
        when(!chips.is_empty(), || h!(r#"<div class="row g4">{}</div>"#, each(&chips, |c| chip(c, "var(--hover)", "var(--ink2)")))),
        s.s("team"),
        when(task && !s.s("goal").is_empty(), || h!(r#"<div class="tx2 t12 clamp2" title="{}">{}</div>"#, s.s("goal"), s.s("goal"))),
        s.s("at"),
        icon("arrow_forward", 14, "var(--mut)"),
        if s.s("until").is_empty() { "—" } else { s.s("until") },
        each(DAYS.iter().enumerate(), |(k, n)| h!(r#"<span class="{}" title="{}">{}</span>"#, if on.contains(&k) { "on" } else { "" }, n, &n[..1])),
        match next {
            _ if s.f("wait_until") > 0.0 => two("Waiting for budget", "var(--ask)", format!("until {}", day(s.f("wait_until")))),
            _ if running => two("Running", "var(--run)", format!("stops {}", day(s.f("stop_at")))),
            Some(n) if !paused =>
                h!(r#"<div class="t13">{}</div><div class="b mono t14">{}</div>"#, n.format("%a %d %b").to_string(), n.format("%H:%M").to_string()),
            _ => h!(r#"<span class="muted">—</span>"#),
        },
        if counts.is_empty() {
            h!(r#"<span class="muted t12">No runs yet</span>"#)
        } else {
            each(&counts, |(k, n)| {
                let (bg, fg) = result_colors(k);
                chip(&format!("{n} {k}"), bg, fg)
            })
        },
        when(!s.s("last_note").is_empty(), || h!(r#"<div class="tx2 t12 clamp2" title="{}">{}</div>"#, s.s("last_note"), s.s("last_note"))),
        when(!runs.is_empty(), || h!(
            r#"<div class="link t12" style="color:var(--ink2)" data-q="open={}">{}</div>"#,
            if open { String::new() } else { id.to_string() },
            if open { "Hide recent runs ▴".to_string() } else { format!("Recent runs ({}) ▾", runs.len()) }
        )),
        if running {
            btn("", "stop").cls("outline round small red").tip("Stop now").post(format!("/do/schedules/stop/{id}"))
        } else {
            btn("", "play_arrow").cls("outline round small").tip("Run now; it stops at the next stop time").post(format!("/do/schedules/run/{id}"))
        },
        ibtn("edit", "Edit").cls("small").dlg(format!("/dlg/schedules/edit/{id}")),
        ibtn("delete_outline", "Delete").cls("small").dlg(format!("/dlg/schedules/delete/{id}")),
        switch("on", "", !s.on("paused")).tip("On: runs on its days. Off: paused").change(format!("/do/schedules/on/{id}")),
        when(open && !runs.is_empty(), || h!(
            r#"<div class="col g4" style="padding:0 16px 12px 48px">{}</div>"#,
            each(&runs, |h| {
                let (bg, fg) = result_colors(h.s("result"));
                h!(
                    r#"<div class="row nw"><span class="mono muted t11 no-shrink" style="width:120px">{}</span>{}<span class="tx2 t12 trunc">{}: {}</span></div>"#,
                    stamp_at(h.f("ts"), "%a %d %b %H:%M"),
                    chip(h.s("result"), bg, fg),
                    h.s("why"),
                    h.s("msg")
                )
            })
        ))
    )
}

fn body(r: &Form) -> Html {
    let (rows, off) = (schedules::all_rows(), db::setting(schedules::PAUSE_ALL) == "1");
    let catalogs = r.s("tab") == "catalog";
    let tab = |on: bool, label: String, set: &str| btn(&label, "").cls(if on { "flat stab-tab on" } else { "flat stab-tab" }).q(set);
    let tabs = h!(
        r#"<div class="row g4" style="border-bottom:1px solid var(--line)">{}{}</div>"#,
        tab(!catalogs, format!("Schedules · {}", rows.len()), "tab="),
        tab(catalogs, format!("Job catalog · {}", CATALOG.len()), "tab=catalog")
    );
    if catalogs || rows.is_empty() {
        return h!(r#"<div class="col g16">{}{}</div>"#, tabs, if catalogs { catalog(&rows) } else { nothing() });
    }
    let state = |s: &Row| {
        if s.f("stop_at") > 0.0 {
            "running"
        } else if s.on("paused") || off {
            "paused"
        } else {
            "active"
        }
    };
    let active: Vec<&Row> = rows.iter().filter(|s| !s.on("paused") && !off).collect();
    let next = active.iter().filter_map(|s| schedules::next_run(s, now())).min();
    let week: Vec<i64> = active.iter().filter_map(|s| schedules::per_week(s)).filter(|n| *n > 0).collect();
    let stat = |label: &str, value: String, col: &str| {
        h!(r#"<div style="min-width:120px">{}<div class="b t20" style="color:{}">{}</div></div>"#, eyebrow(label), col, value)
    };
    let filter = r.or("f", "all");
    let shown: Vec<&Row> = rows.iter().filter(|s| filter == "all" || state(s) == filter).collect();
    h!(
        r#"<div class="col g16">{}<div class="panel row" style="padding:14px 20px;gap:32px">{}{}{}{}</div>{}<div class="row">{}</div>
<div class="x-scroll"><div class="stab" style="min-width:960px"><div class="stab-grid stab-head">{}</div>{}{}</div></div></div>"#,
        tabs,
        stat("Schedules", rows.len().to_string(), "var(--ink)"),
        stat("Active", if off { "Paused".into() } else { active.len().to_string() }, "var(--ink)"),
        stat("Next start", next.map_or("—".into(), |n| n.format("%a %H:%M").to_string()), "var(--ink)"),
        stat("Tokens a week", if week.is_empty() { "after 1st run".into() } else { format!("~{}", fmt(week.iter().sum())) }, "var(--ink)"),
        when(off, || h!(r#"<div class="warn t14">Pause all is on: nothing new starts until you turn it off.</div>"#)),
        each([("all", "All"), ("running", "Running"), ("active", "Active"), ("paused", "Paused")], |(k, l)| h!(
            r#"<span class="fchip{}" data-q="f={}">{} · {}</span>"#,
            if filter == k { " on" } else { "" },
            k,
            l,
            if k == "all" { rows.len() } else { rows.iter().filter(|s| state(s) == k).count() }
        )),
        each(["Schedule and team", "When", "Next run", "Last run, 7 days", "Actions, on"], |t| h!("<div>{}</div>", t)),
        when(shown.is_empty(), || h!(r#"<div class="muted p16">No schedules match this filter.</div>"#)),
        each(shown, |s| line(s, off, r.i("open") == s.id()))
    )
}

pub fn page(r: &Form) -> Res<Reply> {
    page_(
        "Schedules",
        "schedules",
        10,
        h!(
            r#"<div class="row g12"><div class="sp" style="min-width:280px"><h1>Schedules</h1><div class="muted">Repeat work on chosen days, inside a start and stop time. They run only while the Studio is open.</div></div>{}{}{}</div>{}{}"#,
            find("Search schedules and jobs"),
            switch("off", "Pause all", db::setting(schedules::PAUSE_ALL) == "1")
                .change("/do/schedules/pauseall")
                .tip("Nothing new starts while this is on. A run already going still stops at its stop time."),
            btn("New schedule", "add").dlg("/dlg/schedules/new"),
            live("sched", body(r)),
            no_match()
        ),
    )
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let d = Do::new();
    match p {
        ["days", v] => Ok(d.set("day", v)),
        ["pauseall"] => {
            db::set_setting(schedules::PAUSE_ALL, if r.on("value") { "1" } else { "0" });
            Ok(d)
        }
        ["save", id] => {
            there("teams", r.i("team"))?;
            let model = Some(r.s("model")).filter(|m| MODELS.iter().any(|x| x.0 == *m)).unwrap_or("");
            let approve = Some(r.s("approve")).filter(|a| ["auto", "ask"].contains(a)).unwrap_or("team");
            schedules::save(&New {
                id: super::id(id).max(0),
                team_id: r.i("team"),
                title: r.s("title").into(),
                goal: r.s("goal").into(),
                kind: r.s("kind").into(),
                days: r.all("day").iter().filter_map(|d| d.parse().ok()).collect(),
                at: r.s("at").into(),
                until: r.s("until").into(),
                workdir: r.path("workdir"),
                approve: approve.into(),
                model: model.into(),
                limit: r.i("limit").max(0),
                wait: r.on("wait"),
            })?;
            Ok(d.close())
        }
        [what, id] => {
            let s = there("schedules", super::id(id))?;
            match *what {
                "run" => Ok(d.ok(&schedules::run(&s, "Run now"))),
                "stop" => {
                    schedules::stop(&s, "Stop now");
                    Ok(d)
                }
                "on" => {
                    db::ex("UPDATE schedules SET paused=? WHERE id=?", (!r.on("value"), s.id()));
                    Ok(d)
                }
                "delete" => {
                    schedules::delete(&s);
                    Ok(d.close())
                }
                _ => Err(NONE.into()),
            }
        }
        _ => Err(NONE.into()),
    }
}
