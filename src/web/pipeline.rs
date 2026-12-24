//! The Pipeline tab: the team at work. Lanes per teammate, how work flows through the team, or a live map.
use super::{Do, Form, NONE, Reply, common::*, full, html::*, live, tasks::chip, team, there};
use crate::{
    db::{self, Row},
    team as T,
    util::*,
    work,
};

const LANES: [(&str, &str); 6] =
    [("todo", "Waiting"), ("running", "Working"), ("review", "Review"), ("needs_you", "Needs you"), ("stopped", "Stopped"), ("done", "Done")];
const VIEWS: [(&str, &str, &str, &str, &str); 3] = [
    ("lanes", "Lanes", "Tasks by teammate and stage", "view_agenda", "Every teammate's tasks by stage, with the latest handoffs"),
    ("flow", "Flow", "How work moves", "east", "How work moves through this team, drawn from its agents and settings"),
    ("map", "Map", "Lead, list and teammates", "account_tree", "Live: the lead, the shared task list and each teammate"),
];

fn is_open(x: &Row) -> bool {
    ["todo", "running", "review", "needs_you"].contains(&x.s("status"))
}

/// A teammate's name to show; empty = nobody yet.
fn who(tid: i64, n: &str) -> String {
    if n.is_empty() { "Anyone".into() } else { db::display(tid, n) }
}

fn face(tid: i64, n: &str, size: i64) -> Html {
    if n.is_empty() { avatar("anyone", size, "", "?") } else { avatar(n, size, "", &db::display(tid, n)) }
}

pub fn page(tid: i64, r: &Form) -> Res<Reply> {
    let t = db::get_team(tid);
    let saved = db::setting(&format!("pipeview{tid}"));
    let view = VIEWS.iter().find(|v| v.0 == saved).unwrap_or(&VIEWS[0]);
    let rows = db::q("SELECT * FROM tasks WHERE team_id=? AND status!='cancelled' ORDER BY id", [tid]);
    let names = T::names(t.s("path"));
    let strip = || {
        h!(
            r#"<div style="display:grid;gap:12px;grid-template-columns:repeat(auto-fit,minmax(150px,1fr))">{}</div>"#,
            each(COLS, |(st, label)| h!(
                r#"<div class="panel row" style="padding:10px 14px">{}<span class="tx2 t13 sp">{}</span><span class="b t20" style="color:{}">{}</span></div>"#,
                dot(color(st)),
                label,
                color(st),
                rows.iter().filter(|x| x.s("status") == st).count()
            ))
        )
    };
    full(
        &format!("Pipeline · {}", t.s("name")),
        &format!("team{tid}"),
        3,
        h!(
            r#"{}<div class="fill scroll" data-keep="pipe"><div class="col" style="padding:20px 24px;gap:20px"><div class="row low g12"><div class="grow" style="flex-basis:300px"><div class="b t18">Team at work</div><div class="muted t13">{}</div></div><nav class="pseg" aria-label="Pipeline view">{}</nav></div>{}</div></div>"#,
            team::head(tid, "Pipeline"),
            view.4,
            each(VIEWS, |(k, label, hint, ic, _)| h!(
                r#"<button type="button" class="btn flat pseg-btn{}" aria-pressed="{}" data-post="/do/pipeline/view/{}/{}">{}<span class="col g0" style="align-items:flex-start"><span class="pseg-l">{}</span><span class="pseg-h">{}</span></span></button>"#,
                if k == view.0 { " on" } else { "" },
                (k == view.0).to_string(),
                tid,
                k,
                icon(ic, 20, ""),
                label,
                hint
            )),
            match view.0 {
                "flow" => live("pipe", flow(&t, &names)),
                "map" => live("pipe", h!(r#"<div class="col" style="gap:20px">{}{}</div>"#, strip(), map(tid, &names, &rows))),
                // the search box stays outside the part that is redrawn
                _ => h!(
                    "{}<div>{}</div>{}",
                    live("strip", strip()),
                    input("q", "", r.s("q")).a("aria-label", "Search").ph("Search tasks by title or #id").sty("width:256px").q("q"),
                    live("lanes", lanes(tid, names, rows, r))
                ),
            }
        ),
    )
}

// ----- lanes -----

/// `list` (joined with |) with `x` added, or taken out when it is there.
fn toggled(list: &[&str], x: &str) -> String {
    let mut v: Vec<&str> = list.iter().copied().filter(|y| *y != x).collect();
    if v.len() == list.len() {
        v.push(x);
    }
    quote(&v.join("|"), "")
}

/// One lane per teammate across the stages. What is folded, capped or hidden is kept in the address.
fn lanes(tid: i64, names: Vec<String>, mut rows: Vec<Row>, r: &Form) -> Html {
    let q = r.s("q").to_lowercase();
    rows.retain(|x| q.is_empty() || x.s("title").to_lowercase().contains(&q) || q.trim_start_matches('#') == x.id().to_string());
    let list = |k: &str| -> Vec<&str> { r.s(k).split('|').filter(|x| !x.is_empty()).collect() };
    let (closed, more, wide, hide) = (list("closed"), list("more"), r.s("wide") == "1", r.s("hide") != "0");
    let cap = r.s("cap").parse::<usize>().unwrap_or(5).max(1);
    let mut people = vec!["lead".to_string()];
    people.extend(names);
    // work of someone who left the team still shows
    for x in &rows {
        if !x.s("owner").is_empty() && !people.iter().any(|p| p == x.s("owner")) {
            people.push(x.s("owner").into());
        }
    }
    if rows.iter().any(|x| x.s("owner").is_empty()) {
        people.push(String::new());
    }
    let cell = |n: &str, st: &str| -> Vec<&Row> {
        rows.iter().filter(|x| x.s("owner") == n && (x.s("status") == st || st == "done" && x.s("status") == "approved")).collect()
    };
    let mut cols: Vec<(&str, &str)> = LANES.iter().copied().filter(|(st, _)| !hide || people.iter().any(|n| !cell(n, st).is_empty())).collect();
    if cols.is_empty() {
        cols.push(LANES[0]);
    }
    let hidden = LANES.len() - cols.len();
    // "-" stands for nobody in the address
    let key = |n: &str| if n.is_empty() { "-".to_string() } else { n.to_string() };
    let shut_all = closed.len() < people.len();
    let all = if shut_all { quote(&people.iter().map(|n| key(n)).collect::<Vec<_>>().join("|"), "") } else { String::new() };
    let grid = format!("display:grid;grid-template-columns:180px repeat({},minmax(0,1fr));gap:10px", cols.len());
    let lane = |n: &String| {
        let k = key(n);
        let shut = closed.contains(&k.as_str());
        h!(
            r#"<div style="{};padding:10px 14px;border-bottom:1px solid #1A1F28;align-items:start"><button type="button" class="row nw link" style="background:none;border:0;padding:0;color:inherit;text-align:left;min-width:0" aria-expanded="{}" data-q="closed={}">{}{}<span style="min-width:0"><span class="sb t13 trunc" style="display:block">{}</span><span class="muted t11">{} tasks</span></span></button>{}</div>"#,
            grid,
            (!shut).to_string(),
            toggled(&closed, &k),
            icon(if shut { "chevron_right" } else { "expand_more" }, 18, "#8B94A3"),
            face(tid, n, 26),
            who(tid, n),
            LANES.iter().map(|(st, _)| cell(n, st).len()).sum::<usize>(),
            each(&cols, |(st, _)| {
                let mut items = cell(n, st);
                if *st == "done" {
                    items.reverse(); // newest first
                }
                if shut {
                    return h!(
                        "<div>{}</div>",
                        when(!items.is_empty(), || h!(r#"<span class="lcount" style="background:{}22;color:{}">{}</span>"#, color(st), color(st), items.len()))
                    );
                }
                let spot = format!("{k}:{st}");
                let full = more.contains(&spot.as_str());
                let shown = if full { items.len() } else { cap };
                h!(
                    r#"<div class="col g4">{}{}</div>"#,
                    each(items.iter().take(shown), |x| chip(x)),
                    when(items.len() > cap, || btn(&if full { "Show less".to_string() } else { format!("Show {} more", items.len() - cap) }, "")
                        .cls("flat small start")
                        .q(format!("more={}", toggled(&more, &spot)))
                        .into_html())
                )
            })
        )
    };
    h!(
        r#"<div class="col g12"><div class="row"><div style="width:130px">{}</div>{}<span class="sp"></span>{}{}</div><div class="{}"><div class="panel x-scroll{}"><div style="min-width:{}px"><div style="{};padding:12px 14px;border-bottom:1px solid #1E242E">{}{}</div>{}{}</div></div>{}</div></div>"#,
        select("cap", "", &[("5", "5 per cell"), ("10", "10 per cell"), ("999", "All")], &cap.to_string()).a("aria-label", "Tasks per cell").q("cap"),
        switch("hide", &if hidden > 0 { format!("Hide empty columns ({hidden} hidden)") } else { "Hide empty columns".into() }, hide).q("hide"),
        btn(if shut_all { "Collapse all" } else { "Expand all" }, if shut_all { "unfold_less" } else { "unfold_more" })
            .cls("flat small")
            .q(format!("closed={all}")),
        btn(if wide { "Normal width" } else { "Expand table" }, if wide { "close_fullscreen" } else { "open_in_full" })
            .cls("flat small")
            .q(if wide { "wide=" } else { "wide=1" })
            .tip("Give the table the full width; Handoffs & activity moves below it"),
        if wide { "col g16" } else { "row nw top g16" },
        if wide { "" } else { " grow" },
        180 + 170 * cols.len(),
        grid,
        eyebrow("Teammate"),
        each(&cols, |(st, l)| h!(
            r#"<div class="row nw">{}{}<span class="muted t11">{}</span></div>"#,
            dot(color(st)),
            eyebrow(l),
            people.iter().map(|n| cell(n, st).len()).sum::<usize>()
        )),
        each(&people, lane),
        when(rows.is_empty(), || h!(r#"<div class="muted p16">{}</div>"#, if q.is_empty() { "No tasks yet." } else { "No tasks match." })),
        feed(tid, wide)
    )
}

/// Handoffs & activity: the latest log lines of the team's tasks.
fn feed(tid: i64, wide: bool) -> Html {
    let logs =
        db::q("SELECT l.id, l.ts, l.text, l.task_id, x.owner FROM logs l JOIN tasks x ON x.id=l.task_id WHERE x.team_id=? ORDER BY l.id DESC LIMIT 30", [tid]);
    h!(
        r#"<div class="panel col" style="{}padding:14px 16px;max-height:720px;overflow-y:auto;overflow-x:hidden" data-keep="feed"><div class="row"><span class="b t14 sp">Handoffs & activity</span>{}<span class="muted t12">live</span></div>{}<div style="{}">{}</div></div>"#,
        if wide { "" } else { "width:340px;flex:none;" },
        dot("#3DD68C"),
        when(logs.is_empty(), || h!(r#"<div class="muted">Nothing yet.</div>"#)),
        if wide { "display:grid;grid-template-columns:repeat(auto-fill,minmax(300px,1fr));gap:4px 16px" } else { "" },
        each(&logs, |l| h!(
            r#"<div class="row nw top g12" style="padding:5px 0;border-bottom:1px solid #161B23"><span class="mono muted t11 no-shrink" style="padding-top:2px">{}</span><div class="grow"><div class="row nw g4"><span class="sb t12" style="color:{}">{}</span><a class="mono t11" href="/task/{}">#{}</a></div>
<details data-k="log{}"><summary class="tx2 t12 clamp2 any link" title="Click to show all / less">{}</summary></details></div></div>"#,
            stamp_at(l.f("ts"), "%H:%M"),
            av_colors(if l.s("owner").is_empty() { "x" } else { l.s("owner") }).1,
            who(tid, l.s("owner")),
            l.i("task_id"),
            l.i("task_id"),
            l.id(),
            head(l.s("text").replace(['*', '`'], "").trim(), 600)
        ))
    )
}

// ----- flow -----

/// How work moves through this team: you, the lead's plan, the teammates, the review, the final approval, the merge.
fn flow(t: &Row, names: &[String]) -> Html {
    let (tid, auto) = (t.id(), t.on("auto_approve"));
    let rev = T::reviewer(t.s("path"));
    let way = if t.s("review_flow").is_empty() { "agents" } else { t.s("review_flow") };
    let checks = if rev.is_some() { work::reviewers(t, "") } else { vec![] };
    let mut doers: Vec<&str> = names.iter().map(String::as_str).filter(|n| Some(*n) != rev.as_deref()).collect();
    if doers.is_empty() {
        doers = names.iter().map(String::as_str).collect();
    }
    let many = checks.len() > 1;
    let step = |n: i64, ic: &str, title: &str, sub: &str, col: &str, people: &[&str], tagged: &str, extra: Html| {
        h!(
            r#"<div class="col" style="min-width:145px;max-width:230px;flex:1;padding:12px 14px;border-radius:12px;background:{}14;border:1px solid {}55"><div class="row nw"><span class="no-shrink b t11" style="width:22px;height:22px;border-radius:6px;background:{};color:#0B0E13;display:flex;align-items:center;justify-content:center">{}</span><span class="b t13 grow">{}</span>{}</div><div class="tx2 t12" style="line-height:1.35">{}</div>{}{}{}</div>"#,
            col,
            col,
            col,
            n,
            title,
            icon(ic, 16, col),
            sub,
            when(!tagged.is_empty(), || h!(
                r#"<span class="start sb t10" style="padding:2px 8px;border-radius:9px;background:{}33;color:{}">{}</span>"#,
                col,
                col,
                tagged
            )),
            when(!people.is_empty(), || h!(
                r#"<div class="row g4">{}</div>"#,
                each(people.iter().take(6), |n| h!(r#"<span title="{}">{}</span>"#, db::display(tid, n), avatar(n, 22, "", &db::display(tid, n))))
            )),
            extra
        )
    };
    let arrow = |label: &str| {
        h!(
            r#"<div class="col g0" style="min-width:34px;align-items:center;justify-content:center">{}<span class="muted t10">{}</span></div>"#,
            icon("arrow_forward", 20, "#5B6473"),
            label
        )
    };
    let none = Html::default;
    let last = match way {
        _ if auto && way != "agents" => ("Lead approves", "Auto-approval: the lead gives the final OK in your place"),
        "me" => ("You approve", "You give the final approval"),
        "lead_me" => ("Lead, then you", "The lead signs off, then you give the final approval"),
        _ => ("Approved", "The reviewer's OK is final"),
    };
    let plan = format!(
        "Splits it into tasks and assigns teammates. {}",
        if auto { "With auto-approval the lead approves its own plan." } else { "The plan waits for your OK." }
    );
    let merge = format!("Agents never merge or push; you press Merge and Push{}", if t.on("run_review") { ". A run review then suggests lessons" } else { "" });
    let on = |b: bool| if b { "on" } else { "off" };
    h!(
        r#"<div class="panel col g12" style="padding:16px 18px"><div class="row">{}<span class="b t15">How work flows in this team</span><span class="muted t12 sp">Drawn from the team's agents and settings</span>{}</div><div class="row g4 stretch">{}{}{}{}{}{}{}{}{}{}{}</div><div class="row t12" style="gap:4px 20px;color:#9AA3B2;border-top:1px solid #1E242E;padding-top:10px">{}</div></div>"#,
        icon("account_tree", 20, "#9d9dff"),
        btn("Change in Settings", "tune").cls("flat small").dlg(format!("/dlg/team/{tid}/settings")),
        step(1, "person", "You", "Give the team a task or a project", "#6E7BFF", &[], "", none()),
        arrow(""),
        step(2, "psychology", "Lead plans", &plan, "#FF7A9A", &["lead"], if auto { "Auto-approved" } else { "Waits for your OK" }, none()),
        arrow(if auto { "auto" } else { "your OK" }),
        step(3, "engineering", "Teammates work", "Each task on its own branch, one at a time per teammate", "#3DD68C", &doers, "", none()),
        arrow(""),
        match &rev {
            None => step(4, "rate_review", "No review", "The team has no reviewer agent, so work goes straight on", "#8B93A1", &[], "", none()),
            Some(_) if many => step(
                4,
                "rate_review",
                "Parallel review",
                "Three checks at once; any change asked sends it back (up to 2 rounds, then to you)",
                "#C49BFF",
                &[],
                "",
                each(&checks, |(c, a)| {
                    let (ic, word) = match *c {
                        "test" => ("science", "Tester"),
                        "security" => ("shield", "Security check"),
                        _ => ("rate_review", "Code review"),
                    };
                    h!(
                        r#"<div class="row nw t11" style="padding:4px 8px;border-radius:8px;background:rgba(255,255,255,.04)">{}<span class="sp">{}</span><span class="muted trunc">{}</span></div>"#,
                        icon(ic, 14, "#C49BFF"),
                        word,
                        db::display(tid, a)
                    )
                })
            ),
            Some(rev) => step(
                4,
                "rate_review",
                "Review",
                "The reviewer checks the files; changes asked send it back (up to 2 rounds, then to you)",
                "#C49BFF",
                &[rev],
                "",
                none()
            ),
        },
        arrow(""),
        step(5, "verified", last.0, last.1, "#FFB547", &[], if way != "agents" && !auto { "Your step" } else { "" }, none()),
        arrow(""),
        step(6, "merge", "You merge & push", &merge, "#6E7BFF", &[], "Your step", none()),
        each(
            [
                ("Parallel review", on(many)),
                (
                    "Final approval",
                    match way {
                        "me" => "you",
                        "lead_me" => "lead, then you",
                        _ => "reviewer",
                    }
                ),
                ("Auto-approval", on(auto)),
                ("Run review", on(t.on("run_review"))),
            ],
            |(k, v)| h!(r#"<span>{}: <b style="color:#E6E9EF">{}</b></span>"#, k, v)
        )
    )
}

// ----- map -----

/// What a teammate does now: (word, background, colour, ring, sign) and the task it is on.
fn state<'a>(mine: &[&'a Row]) -> ((&'static str, &'static str, &'static str, &'static str, &'static str), Option<&'a Row>) {
    for (st, look) in [
        ("running", ("Working", "#13233A", "#7FB0FF", "#6E7BFF", "▶")),
        ("review", ("In review", "#251C38", "#C79BFF", "#C79BFF", "◎")),
        ("needs_you", ("Waiting for you", "#2A1E0E", "#FFB547", "#FFB547", "⏸")),
    ] {
        if let Some(x) = mine.iter().find(|x| x.s("status") == st) {
            return (look, Some(x));
        }
    }
    (("Idle", "#1A1F28", "#8B94A3", "#1E242E", ""), None)
}

fn mate(tid: i64, n: &str, rows: &[Row]) -> Html {
    let mine: Vec<&Row> = rows.iter().filter(|x| x.s("owner") == n && is_open(x)).collect();
    let done = rows.iter().filter(|x| x.s("owner") == n && ["done", "approved"].contains(&x.s("status"))).count();
    let ((word, bg, fg, ring, sign), cur) = state(&mine);
    let next = mine.iter().find(|x| x.s("status") == "todo");
    h!(
        r#"<div class="col w100" style="padding:12px;border-radius:10px;background:#0F1319;border:1px solid {}"><div class="row nw">{}<div style="min-width:0"><div class="sb t13 trunc">{}</div><div class="muted t11 trunc">{}</div></div></div><span class="tag start" style="background:{};color:{}">{}</span>{}<div class="muted t11">{} queued · {} done</div></div>"#,
        ring,
        avatar(n, 34, if word == "Working" { "#3DD68C" } else { "" }, &db::display(tid, n)),
        db::display(tid, n),
        n,
        bg,
        fg,
        word,
        match (cur, next) {
            (Some(c), _) =>
                h!(r#"<a class="tx2 t12" style="line-height:1.4;min-height:34px" href="/task/{}">{} #{} {}</a>"#, c.id(), sign, c.id(), head(c.s("title"), 70)),
            (_, Some(x)) => h!(r#"<div class="muted t12" style="line-height:1.4;min-height:34px">Next: #{} {}</div>"#, x.id(), head(x.s("title"), 60)),
            _ => h!(r#"<div class="muted t12" style="line-height:1.4;min-height:34px">Nothing assigned</div>"#),
        },
        mine.iter().filter(|x| x.s("status") == "todo").count(),
        done
    )
}

/// Lead -> shared task list <-> teammates, who also ask each other directly.
fn map(tid: i64, names: &[String], rows: &[Row]) -> Html {
    let link = |label: &str, both: bool| {
        h!(
            r#"<div class="col g0" style="align-items:center">{}<span class="muted t11">{}</span>{}</div>"#,
            icon("north", 14, if both { "#5B6473" } else { "transparent" }),
            label,
            icon("south", 14, "#5B6473")
        )
    };
    let open: Vec<&Row> = rows.iter().filter(|x| is_open(x)).collect();
    let lead: Vec<&Row> = open.iter().copied().filter(|x| x.s("owner") == "lead").collect();
    let ((word, bg, fg, ..), cur) = state(&lead);
    let talks: Vec<(&Row, &Row)> = rows
        .iter()
        .rev()
        .filter_map(|x| {
            let asker = x.s("origin").strip_prefix("teammate:")?.split(':').next()?.parse::<i64>().ok()?;
            Some((rows.iter().find(|y| y.id() == asker)?, x))
        })
        .collect();
    h!(
        r#"<div class="panel" style="padding:20px"><div class="row nw g12" style="padding:12px 16px;border-radius:10px;background:#2A1A22;border:1px solid #6B2E3E">{}<div class="sp"><div class="b t14">Main agent (Team Lead)</div><div class="muted t12">Plans the work, puts tasks on the shared list, checks the result</div></div><span class="tag" style="background:{};color:{}">{}{}</span></div>{}
<div class="col" style="padding:12px 16px;border-radius:10px;background:#0F2233;border:1.5px dashed #2F6A9A"><div class="row">{}<span class="b t14">Shared task list</span><span class="muted t12">{} open · {} waiting to be claimed</span></div><div class="row">{}{}{}</div></div>{}</div>"#,
        avatar("lead", 34, if word == "Working" { "#3DD68C" } else { "" }, ""),
        bg,
        fg,
        word,
        cur.map_or(String::new(), |c| format!(" · #{} {}", c.id(), head(c.s("title"), 50))),
        link("Plans & assigns tasks", false),
        icon("checklist", 18, "#7FB0FF"),
        open.len(),
        open.iter().filter(|x| x.s("owner").is_empty()).count(),
        each(open.iter().take(18), |x| h!(
            r#"<a class="lchip row nw g4" style="border-left-color:{};width:auto;max-width:320px;padding:4px 8px 4px 5px" href="/task/{}">{}<span class="trunc"><span class="mono muted t11">#{}</span> {}</span>{}</a>"#,
            color(x.s("status")),
            x.id(),
            face(tid, x.s("owner"), 18),
            x.id(),
            x.s("title"),
            status_badge(x)
        )),
        when(open.len() > 18, || h!(r#"<span class="muted t11">+{} more</span>"#, open.len() - 18)),
        when(open.is_empty(), || small("Empty: give the team a task or project.")),
        when(!names.is_empty(), || h!(
            r#"<div style="display:grid;gap:12px;grid-template-columns:repeat({},minmax(0,1fr))">{}</div><div class="row mt12" style="padding:10px 14px;border-radius:10px;background:#151A22;border:1px solid #1E242E">{}<span class="sb t13">Teammates talk directly</span>{}{}</div>"#,
            names.len().min(5),
            each(names, |n| h!(r#"<div class="col g0" style="align-items:center">{}{}</div>"#, link("claim & update", true), mate(tid, n, rows))),
            icon("forum", 16, "#C79BFF"),
            when(talks.is_empty(), || small("No questions between teammates yet (they use ASK_TEAMMATE).")),
            each(talks.iter().take(6), |(a, x)| h!(
                r#"<a class="row nw g4 t12" style="padding:3px 10px;border-radius:12px;background:#1E1830;color:#E6E9EF" href="/task/{}"><span class="sb">{} ⇄ {}</span><span class="mono muted t11">#{}</span></a>"#,
                x.id(),
                who(tid, a.s("owner")),
                who(tid, x.s("owner")),
                x.id()
            ))
        ))
    )
}

pub fn act(p: &[&str], _: &Form) -> Res<Do> {
    match p {
        ["view", tid, v] if VIEWS.iter().any(|x| x.0 == *v) => {
            db::set_setting(&format!("pipeview{}", there("teams", super::id(tid))?.id()), v);
            Ok(Do::new().reload())
        }
        _ => Err(NONE.into()),
    }
}
