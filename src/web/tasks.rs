//! Task cards, the Tasks page, and the windows that make, run, pause and stop tasks. Logic: work.rs.
use super::{Do, Form, NONE, Reply, common::*, confirm, dialog, dialog_with, full, html::*, live, task, team, there};
use crate::{db, db::NewTask, db::Row, engine, images, team as T, together, util::*, work};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

const PLAN: &str = "_plan"; // "the lead plans and assigns it"
const CHOSEN_AT_ONCE: &str = "Select. Shift+click selects all in between";

/// The box that selects a waiting task. The card around it needs data-pick (see pick_attr).
fn pick_box(x: &Row) -> Html {
    when(together::pickable(x), || {
        h!(
            r#"<button type="button" class="pickbox" data-pickbox role="checkbox" aria-checked="false" aria-label="Select #{}" title="{}">check_box_outline_blank</button>"#,
            x.id(),
            CHOSEN_AT_ONCE
        )
    })
}
fn pick_attr(x: &Row) -> Html {
    when(together::pickable(x), || h!(r#" data-pick="{}""#, x.id()))
}

/// Several waiting tasks chosen: the box on a card, Ctrl+click for one, Shift+click for all in between. Then assign or run them.
pub fn pick_bar(tid: i64) -> Html {
    h!(
        r##"<div class="pickbar" data-pickbar="auto" hidden><span class="b no-shrink" data-n="# selected"></span>{}{}{}</div>"##,
        menu(
            "assign",
            btn("Assign to", "person").cls("outline small"),
            each(T::names(db::get_team(tid).s("path")), |n| {
                item(&db::labelled(tid, &n), "").a("data-picks", "").post(format!("/do/task/assign?team={tid}&to={}", quote(&n, ""))).into_html()
            })
        ),
        btn("Run", "play_arrow").cls("small").a("data-picks", "").a("data-many", "Run together").a("data-one", "Run").dlg(format!("/dlg/task/run?team={tid}")),
        ibtn("close", "Clear the selection").js("unpick")
    )
}

fn pausable(x: &Row) -> bool {
    work::is_paused(x) || ["todo", "running", "review"].contains(&x.s("status"))
}
fn pause_url(x: &Row) -> (&'static str, String) {
    let p = work::is_paused(x);
    (if p { "Resume" } else { "Pause" }, format!("/do/task/{}/{}", if p { "resume" } else { "pause" }, x.id()))
}

pub fn card(tid: i64, x: &Row, flow: &str) -> Html {
    let (id, st) = (x.id(), x.s("status"));
    let label = if x.s("jira_key").is_empty() { x.s("labels").split(',').map(str::trim).find(|l| !l.is_empty()).unwrap_or("") } else { x.s("jira_key") };
    let fam = work::tree(id, false);
    let (n, d) = (fam.len(), fam.iter().filter(|(_, k)| work::finished(k.s("status"))).count());
    let (pi, pc) = prio(x.s("priority"));
    let with: Vec<String> = together::members(id).iter().map(|m| format!("#{}", m.id())).collect();
    let (pause, pause_to) = pause_url(x);
    let (top, past) = (crate::clone::root(x).id(), db::times(&[id]));
    let at = past.last().map_or(x.f("created"), |p| p.f("ts"));
    let actions = h!(
        "{}{}{}{}{}{}",
        item("Edit", "").dlg(format!("/dlg/task/edit/{id}")),
        each(moves(x), |(k, l)| item(&format!("Move to {l}"), "").post(format!("/do/task/status/{id}/{k}")).into_html()),
        when(!x.s("merged").is_empty() && st == "todo", || item("Run separately", "").post(format!("/do/task/split/{id}")).into_html()),
        when(pausable(x), || item(pause, "").post(&pause_to).into_html()),
        item("Cancel task", "").dlg(format!("/dlg/task/cancel/{id}")),
        item("Delete task", "").dlg(format!("/dlg/task/delete/{id}"))
    );
    let who = db::display(tid, x.s("owner"));
    h!(
        r#"<div class="tcard" data-go="/task/{}"{}><div class="row nw">{}<span class="mono muted t11">#{}</span>{}{}<span class="ml" title="Priority: {}">{}</span>{}</div>{}<div class="title" title="{}">{}</div>{}{}{}{}
<div class="row nw hr" style="padding-top:8px">{}<span class="tx2 t12 trunc sp">{}</span>{}{}</div>{}</div>"#,
        id,
        pick_attr(x),
        pick_box(x),
        id,
        when(!label.is_empty(), || h!(
            r#"<span class="tag" style="max-width:110px;{}"><span class="trunc">{}</span></span>"#,
            "background:var(--hover);color:var(--ink2)",
            label
        )),
        status_badge(x),
        x.s("priority"),
        icon(pi, 16, pc),
        menu(&format!("c{id}"), ibtn("more_horiz", "More").cls("small"), actions),
        when(["project", "hire"].contains(&x.s("kind")) || top != id, || h!(
            r#"<div class="row nw">{}{}</div>"#,
            match x.s("kind") {
                "project" => tag("Project", "var(--hover)", "var(--ink2)"),
                "hire" => tag("Add teammate?", "var(--askbg)", "var(--ask)"),
                _ => Html::default(),
            },
            when(top != id, || h!(r#"<span class="muted t11">↳ for your task #{}</span>"#, top))
        )),
        x.s("title"),
        x.s("title"),
        when(x.i("merged") > 0 || !with.is_empty(), || h!(
            r#"<div class="t11" style="color:var(--ink2)">{}</div>"#,
            if x.i("merged") > 0 { format!("Done together with #{}", x.i("merged")) } else { format!("Also does {}", with.join(", ")) }
        )),
        when(n > 0, || h!(r#"<div class="row nw">{}<span class="muted t11">{}/{}</span></div>"#, bar((100 * d / n.max(1)) as i64, 4, "var(--ink2)"), d, n)),
        when(st == "needs_you" && !x.s("reason").is_empty(), || h!(
            r#"<div class="t12 warn">{}</div>{}"#,
            head(x.s("reason"), 110),
            when(has_hints(x), || h!(r#"<div class="t11" style="color:var(--ink2)">has suggestions</div>"#))
        )),
        h!(
            r#"{}<div class="muted t11">{} {}</div>"#,
            when(st != "todo" || work::used(&[id]) > 0, || token_label(&[id], ["running", "review"].contains(&st))),
            if past.is_empty() { "Added".to_string() } else { plain(st) },
            date_time(at)
        ),
        if x.s("owner").is_empty() {
            h!(r#"<div class="av" style="width:22px;height:22px;border:1px dashed var(--faint);color:var(--mut)">{}</div>"#, icon("person_outline", 13, ""))
        } else {
            avatar(x.s("owner"), 22, "", &who)
        },
        if who.is_empty() { "Anyone" } else { &who },
        when(!x.s("workdir").is_empty(), || h!(r#"<span title="{}">{}</span>"#, x.s("workdir"), icon("folder", 14, "var(--mut)"))),
        if x.s("due").is_empty() { Html::default() } else { h!(r#"<span class="warn t11" title="Due {}">{}</span>"#, x.s("due"), tail_of(x.s("due"))) },
        when(st == "done" && !["", "agents"].contains(&flow), || btn("Approve", "check").cls("small start").post(format!("/do/task/ok/{id}")).into_html())
    )
}

/// 2026-12-24 -> 12-24
fn tail_of(due: &str) -> &str {
    due.split_once('-').map_or(due, |(_, r)| r)
}

/// One task on the pipeline: '#id title' on one line with its badge; a click opens the details in place.
pub fn chip(x: &Row) -> Html {
    let last = db::one("SELECT ts, text FROM logs WHERE task_id=? ORDER BY id DESC LIMIT 1", [x.id()]);
    let tok = work::spent(x.id()).0;
    let (pause, pause_to) = pause_url(x);
    h!(
        r#"<details class="lchip" data-k="chip{}" style="border-left-color:{}"><summary><span class="t grow"><span class="mono muted t11">#{}</span> {}</span>{}</summary><div class="col g4 mt8">{}{}{}<div class="row g4"><span class="mono muted t11 sp">{}</span>{}{}</div></div></details>"#,
        x.id(),
        color(x.s("status")),
        x.id(),
        x.s("title"),
        status_badge(x),
        when(!x.s("done_when").is_empty(), || h!(r#"<div class="tx2 t11">Done when: {}</div>"#, x.s("done_when"))),
        when(x.s("status") == "needs_you" && !x.s("reason").is_empty(), || h!(r#"<div class="warn t11">{}</div>"#, head(x.s("reason"), 220))),
        each(last, |l| h!(r#"<div class="muted t11 any">{} · {}</div>"#, stamp_at(l.f("ts"), "%H:%M"), head(&l.s("text").replace(['*', '`'], ""), 200))),
        if tok > 0 { format!("{} tokens", fmt(tok)) } else { "No tokens yet".into() },
        when(pausable(x), || btn(pause, "").cls("flat small").post(&pause_to).into_html()),
        btn("Open", "open_in_new").cls("flat small").go(format!("/task/{}", x.id()))
    )
}

// ----- the Tasks page: everything you gave the team, how far it is, what came out; and the report for Teams -----

struct Line {
    r: Row,
    label: &'static str,
    d: usize,
    n: usize,
}

const GRID: &str = "display:grid;grid-template-columns:64px minmax(180px,1fr) 110px 100px 120px 120px 56px;gap:12px;align-items:center";

pub fn page(tid: i64, r: &Form) -> Res<Reply> {
    let t = db::get_team(tid);
    let (period, filter, q, subs) = (r.or("period", "This week"), r.or("filter", "All"), r.s("q").to_lowercase(), r.or("subs", "1") == "1");
    let from = since(period);
    let data: Vec<Line> = work::requests(tid)
        .into_iter()
        .filter(|r| r.f("created") >= from)
        .map(|r| {
            let (label, d, n) = work::rollup(r.id());
            Line { r, label, d, n }
        })
        .collect();
    let count = |l: &[&str]| data.iter().filter(|x| l.contains(&x.label)).count();
    let keep = |x: &&Line| {
        let hay = ["id", "title", "workdir", "jira_key", "description"]
            .map(|k| x.r.0.get(k).map_or(String::new(), |v| v.as_str().map_or(v.to_string(), str::to_string)))
            .join(" ")
            .to_lowercase();
        (match filter {
            "Done" | "Needs you" => x.label == filter,
            "Open" => x.label != "Done",
            _ => true,
        }) && hay.contains(&q)
    };
    let shown: Vec<&Line> = data.iter().filter(keep).collect();
    let cur = shown.iter().find(|x| x.r.id() == r.i("sel")).or(shown.first());
    let kpis = [
        ("Given", data.len(), "var(--ink)"),
        ("In progress", count(&["In progress", "Lead is planning"]), "var(--run)"),
        ("Needs you", count(&["Needs you"]), "var(--ask)"),
        ("Done", count(&["Done"]), "var(--ok)"),
        ("Stopped", count(&["Stopped"]), "var(--bad)"),
        ("Not started", count(&["Waiting to start"]), "var(--ink2)"),
    ];
    let exporting = r.on("export");
    let export = || {
        let text = work::report(tid, from, subs);
        let file = |kind: &str| format!("/file/report/{tid}/{kind}?period={}&subs={}", quote(period, ""), i64::from(subs));
        let save = |label: &str, ic: &str, kind: &str| h!(r#"<a class="btn outline w100" download href="{}">{}{}</a>"#, file(kind), icon(ic, 20, ""), label);
        h!(
            r#"<div class="panel row g16 p16 top" style="border-color:var(--edge)"><div class="col" style="flex:999 1 520px"><div class="eyebrow">Message for Teams · {}</div><pre class="mono t12 pre any sel" style="margin:0;padding:12px 14px;border-radius:8px;background:var(--side);border:1px solid var(--line);max-height:360px;overflow:auto">{}</pre></div>
<div class="col" style="flex:1 1 220px">{}{}{}{}{}</div></div>"#,
            period,
            text,
            eyebrow("Send or save"),
            btn("Copy for Teams", "content_copy").cls("w100").copy(&text, "Report"),
            save("Download .md (report)", "description", "md"),
            save("Download .csv (Excel)", "table_view", "csv"),
            check("subs", "Include subtasks", subs).q("subs")
        )
    };
    let top = h!(
        r#"<div class="col g16"><div class="row g12"><div class="col g0 sp"><div class="b t18">Tasks</div><div class="muted t13">Everything you gave the team, how far each one is, and what came out of it</div></div>{}{}{}</div>
<div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(140px,1fr));gap:10px">{}</div>{}</div>"#,
        seg("period", &PERIODS.map(|p| (p, p)), period),
        btn("Export report", "download").cls("outline").q(format!("export={}", if exporting { "" } else { "1" })),
        btn("New task", "add").dlg(format!("/dlg/task/new?team={tid}")),
        each(kpis, |(l, n, c)| h!(
            r#"<div class="panel col g4" style="padding:12px 14px"><div class="row nw">{}<span class="muted t12">{}</span></div><div class="b t24" style="color:{}">{}</div></div>"#,
            dot(c),
            l,
            c,
            n
        )),
        when(exporting, export)
    );
    let chips = [("All", data.len()), ("Open", data.len() - count(&["Done"])), ("Needs you", count(&["Needs you"])), ("Done", count(&["Done"]))];
    let line = |x: &&Line| {
        let r = &x.r;
        let on = cur.is_some_and(|c| c.r.id() == r.id());
        h!(
            r#"<div class="link hov" style="user-select:none;{};padding:12px 16px;border-bottom:1px solid var(--line);{}" data-q="sel={}"{}><div class="row nw g4">{}<span class="mono t12" style="color:var(--ink2)">#{}</span></div>
<div class="col g0"><div class="sb t13 trunc">{}</div><div class="muted t12 trunc">{}</div></div><span class="mono tx2 t11 trunc">{}</span><div>{}</div><div class="row nw">{}<span class="muted t11">{} of {}</span></div>{}<span class="muted t12">{}</span></div>"#,
            GRID,
            if on { "background:var(--hover)" } else { "" },
            r.id(),
            pick_attr(r),
            pick_box(r),
            r.id(),
            title_of(r),
            work::result_line(r),
            if r.s("workdir").is_empty() { "—".into() } else { name_of(r.s("workdir")) },
            rollup_tag(x.label),
            bar((100 * x.d / x.n.max(1)) as i64, 6, "var(--ink2)"),
            x.d,
            x.n,
            if r.i("merged") > 0 {
                h!(r#"<span class="muted t11" title="Done in the same run">in #{}</span>"#, r.i("merged"))
            } else {
                h!("<span>{}</span>", token_label(&work::family(r.id(), false), ["In progress", "Lead is planning"].contains(&x.label)))
            },
            stamp_at(r.f("created"), "%d %b")
        )
    };
    let details = |x: &&Line| {
        let (r, res, fam) = (&x.r, work::result_line(&x.r), work::tree(x.r.id(), false));
        let mut sum = vec![format!("#{} {} – {} ({} of {} done)", r.id(), r.s("title"), x.label, x.d, x.n), res.clone()];
        sum.extend(fam.iter().map(|(dep, k)| format!("  {}◦ #{} {} – {}", "  ".repeat(*dep), k.id(), k.s("title"), plain(k.s("status")))));
        sum.retain(|l| !l.is_empty());
        let row = |k: &str, v: &str| h!(r#"<span class="muted">{}</span><span class="any{}">{}</span>"#, k, if k == "Folder" { " mono t12" } else { "" }, v);
        h!(
            r#"<div class="row"><span class="mono t12" style="color:var(--ink2)">#{}</span>{}<a class="t12 ml" href="/task/{}">Open task ↗</a></div><div class="b" style="font-size:17px;line-height:1.35">{}</div>{}
<div class="t13" style="display:grid;grid-template-columns:80px minmax(0,1fr);gap:8px 12px">{}{}{}{}</div>{}{}{}<div class="row nw">{}{}</div>"#,
            r.id(),
            rollup_tag(x.label),
            r.id(),
            title_of(r),
            when(!r.s("description").is_empty(), || h!(
                r#"<div class="tx2 t13 pre any">{}</div>"#,
                head(&images::hide(r.s("description"), "(image: open the task to see it)"), 600)
            )),
            row("Folder", if r.s("workdir").is_empty() { t.s("path") } else { r.s("workdir") }),
            row("From", &origin_label(r)),
            row("Given", &stamp_at(r.f("created"), "%a %d %b, %H:%M")),
            row("Progress", &format!("{} of {} tasks done", x.d, x.n)),
            when(!res.is_empty(), || h!(
                r#"<div class="eyebrow">Result</div><div class="t13 any" style="padding:10px 12px;border-radius:8px;background:var(--side);border:1px solid var(--line)">{}</div>"#,
                res
            )),
            eyebrow(if !fam.is_empty() {
                "Tasks the lead made from it"
            } else if x.label == "Done" {
                "No subtasks (the task ran on its own)"
            } else {
                "No subtasks yet"
            }),
            family_rows(tid, &fam),
            btn("Copy summary", "content_copy").cls("outline grow").copy(&sum.join("\n"), "Summary"),
            btn("Open task", "").cls("grow").go(format!("/task/{}", r.id()))
        )
    };
    full(
        &format!("Tasks · {}", t.s("name")),
        &format!("team{tid}"),
        3,
        h!(
            r#"{}<div class="fill scroll" data-keep="tasks"><div class="col g16" style="padding:20px 24px">{}<div class="row g16 top"><div class="panel x-scroll" style="flex:999 1 860px;min-width:0"><div class="row" style="padding:12px 14px;border-bottom:1px solid var(--line)">{}<span class="sp"></span>{}</div>{}</div>
{}</div></div></div>{}"#,
            team::head(tid, "Tasks"),
            live("t-top", top),
            live(
                "t-chips",
                h!(
                    r#"<div class="row">{}</div>"#,
                    each(chips, |(l, n)| btn(&format!("{l}  {n}"), "")
                        .cls(if filter == l { "small on" } else { "flat small" })
                        .sty("border-radius:7px")
                        .q(format!("filter={l}"))
                        .into_html())
                )
            ),
            input("q", "", r.s("q")).ph("Search title, folder, Jira…").a("aria-label", "Search").sty("width:224px").q("q"),
            live(
                "t-list",
                h!(
                    r#"<div style="{};padding:8px 16px;border-bottom:1px solid var(--line)">{}</div>{}{}"#,
                    GRID,
                    each(["Task", "Title", "Folder", "Status", "Progress", "Tokens", "Given"], eyebrow),
                    when(shown.is_empty(), || h!(
                        r#"<div class="muted" style="padding:24px 16px">No tasks here. Press New task, or pick a longer period.</div>"#
                    )),
                    each(&shown, line)
                )
            ),
            super::lively(
                "t-details",
                "panel col g12 p16",
                "flex:1 1 380px",
                cur.map_or_else(|| h!(r#"<div class="muted">Pick a task to see its progress and result.</div>"#), details)
            ),
            pick_bar(tid)
        ),
    )
}

pub fn report_file(p: &[&str], r: &Form) -> Res<Reply> {
    let [tid, kind] = p else { return Err(NONE.into()) };
    let t = there("teams", super::id(tid))?;
    let from = since(r.or("period", "All"));
    let name = format!("{}_tasks_{}.{kind}", t.s("name"), stamp("%Y-%m-%d"));
    match *kind {
        "md" => Ok(Reply::File { kind: "text/markdown; charset=utf-8", name, body: work::report(t.id(), from, r.on("subs")).into_bytes() }),
        // the mark first, so Excel reads it as UTF-8
        "csv" => Ok(Reply::File { kind: "text/csv; charset=utf-8", name, body: format!("\u{feff}{}", work::report_csv(t.id(), from)).into_bytes() }),
        _ => Err(NONE.into()),
    }
}

// ----- making, running and ending tasks -----

/// The overlap check of the tasks a "Run" window shows: None while it runs. One per team.
static CHECKS: LazyLock<Mutex<HashMap<i64, (Vec<i64>, Option<together::Plan>)>>> = LazyLock::new(Default::default);

fn run_dlg(tid: i64, ids: &[i64]) -> Res<Reply> {
    let team = there("teams", tid)?;
    let tasks: Vec<Row> = ids.iter().filter_map(|i| db::task(*i)).filter(|t| t.i("team_id") == tid && together::pickable(t)).collect();
    if tasks.is_empty() {
        return Err("Those tasks are not waiting any more.".into());
    }
    let ids: Vec<i64> = tasks.iter().map(Row::id).collect();
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let name = |i: i64| format!("#{i} {}", tasks.iter().find(|t| t.id() == i).map_or("", |t| t.s("title")));
    let to = |what: &str| format!("/do/task/{what}?team={tid}&ids={list}");
    let cancel = btn("Cancel", "").flat().js("close");
    let checks = lock(&CHECKS);
    let body = match checks.get(&tid).filter(|(x, _)| *x == ids) {
        Some((_, None)) => {
            let n = engine::info(&format!("together-{tid}")).map_or(0, |i| i.tokens);
            h!(r#"<div class="row nw g12">{}<span class="mono t12 good">{} tokens</span></div>"#, spinner("Looking for overlap between the tasks…"), fmt(n))
        }
        Some((_, Some(p))) => h!(
            r#"{}{}{}{}{}<div class="row">{}{}</div>"#,
            if !p.error.is_empty() {
                h!(r#"<div class="t14 warn any">The check didn't work: {}</div>"#, p.error)
            } else {
                when(p.groups.is_empty() && p.order.is_empty() && p.owners.is_empty(), || {
                    h!(r#"<div class="t14">No overlap found. The tasks run separately.</div>"#)
                })
            },
            each(p.groups.iter().enumerate(), |(i, (ts, owner, why))| h!(
                r#"<div class="panel col g4 p12">{}{}<div class="muted t12" style="padding-left:28px">{}</div></div>"#,
                check(
                    "group",
                    &format!("Do these {} in one run{}", ts.len(), if owner.is_empty() { String::new() } else { format!(", by {}", db::display(tid, owner)) }),
                    true
                )
                .value(&i.to_string()),
                each(ts, |i| h!(r#"<div class="t14 trunc" style="padding-left:28px">{}</div>"#, name(*i))),
                why
            )),
            each(&p.order, |(a, b, why)| h!(r#"<div class="t14">#{} first, then #{}: {}</div>"#, *a, *b, why)),
            each(&p.owners, |(i, who)| h!(r#"<div class="t14">#{} goes straight to {}, without a separate planning run.</div>"#, *i, db::display(tid, who))),
            when(!p.groups.is_empty(), || small("Each task still gets its own result. Untick a group to run its tasks separately.")),
            btn("Run", "play_arrow").post(to("go")),
            cancel
        ),
        None => {
            let also: Vec<String> = together::needed(&ids).iter().filter(|i| !ids.contains(i)).map(|i| format!("#{i}")).collect();
            let avg = together::average(tid);
            let many = tasks.iter().filter(|t| together::mergeable(t)).count() > 1;
            h!(
                r#"{}{}<div class="muted t12">{}{}</div>{}<div class="row">{}{}{}</div>"#,
                each(&ids, |i| h!(r#"<div class="t14 trunc">{}</div>"#, name(*i))),
                when(!also.is_empty(), || h!(r#"<div class="t14 warn">These run too, because the ones you chose need them: {}</div>"#, also.join(", "))),
                if team.on("running") { "" } else { "Only these tasks run. The team stays paused. " },
                if avg > 0 { format!("One task of this team used about {} tokens on average.", fmt(avg)) } else { String::new() },
                when(many, || small(
                    "Check overlap finds tasks that share work, so the same thing isn't done twice. The check itself uses about 5–15K tokens, so it pays off when the tasks are related."
                )),
                when(many, || btn("Check overlap first", "hub").post(to("check")).into_html()),
                btn(if many { "Run as they are" } else { "Run" }, "").cls(if many { "outline" } else { "" }).post(to("go")),
                cancel
            )
        }
    };
    dialog_with(
        "data-closing",
        &format!("/do/task/uncheck?team={tid}"),
        700,
        1,
        h!("<h2>Run {} task{}</h2>{}", ids.len(), s(ids.len()), live("run", h!(r#"<div class="col g12">{}</div>"#, body))),
    )
}

fn prios(value: &str) -> W {
    select("priority", "Priority", &same(db::PRIORITIES), if value.is_empty() { "medium" } else { value })
}

/// The tasks that task `id` can be set to wait for.
fn waitable(tid: i64, id: i64) -> Vec<Row> {
    db::q("SELECT id, title FROM tasks WHERE team_id=? AND status NOT IN ('cancelled','done','approved') AND id!=? ORDER BY id DESC LIMIT 100", [tid, id])
}

fn task_dlg(tid: i64, x: Option<Row>) -> Res<Reply> {
    let t = there("teams", tid)?;
    let id = x.as_ref().map_or(0, Row::id);
    let new = x.is_none();
    let x = x.unwrap_or_default();
    let others: Vec<(String, String)> = waitable(tid, id).iter().map(|o| (o.id().to_string(), format!("#{} {}", o.id(), head(o.s("title"), 50)))).collect();
    let deps: Vec<String> = db::q("SELECT depends_on FROM deps WHERE task_id=?", [id]).iter().map(|d| d.i("depends_on").to_string()).collect();
    let mut who = vec![];
    if new {
        who.push((PLAN.to_string(), "Lead plans and assigns it".to_string()));
    }
    who.extend([(String::new(), "Anyone (a free teammate claims it)".into()), ("lead".into(), "lead (does it himself)".into())]);
    who.extend(T::names(t.s("path")).into_iter().map(|n| (n.clone(), db::labelled(tid, &n))));
    let owner = if new { PLAN } else { who.iter().find(|w| w.0 == x.s("owner")).map_or("", |w| w.0.as_str()) };
    let top = new || crate::clone::root(&x).id() == id; // the sources belong to the whole request
    let jira = db::tools(tid).contains("jira") || !x.s("jira_key").is_empty();
    dialog(
        700,
        0,
        h!(
            r#"<h2>{}</h2>{}<div class="row nw">{}{}{}</div>{}{}{}{}<div class="row right">{}{}</div>"#,
            if new { "Create task".to_string() } else { format!("Edit task #{id}") },
            input("title", "Title", x.s("title")).ph("e.g. Add CSV export to the report page").a("autofocus", ""),
            select("owner", "Assignee", &who, owner).sty("flex:2"),
            prios(x.s("priority")).sty("flex:1"),
            input("due", "Due date", x.s("due")).a("type", "date").sty("flex:1"),
            h!("{}{}", folder_field("Source code folder (optional)", x.s("workdir")), when(top, || more_sources(&x, tid, false))), // never pre-filled for a new task: an old folder silently misled the lead
            area("description", "What should be done", x.s("description")).ph("Details, formats, examples. e.g. the format is fw_ver_km_1_2_1_esp_5_0_4"),
            pics(&tid.to_string()),
            fold(
                "more",
                !new,
                h!(r#"<span class="muted">More options: how to check it's done, labels, waits for</span>"#),
                h!(
                    r#"<div class="col g12">{}<div class="row nw">{}{}</div>{}</div>"#,
                    input("done_when", "How to check it's done (optional)", x.s("done_when")).ph("e.g. build passes and the CMS shows the new version"),
                    input("labels", "Labels (comma separated)", x.s("labels")).cls("grow"),
                    when(jira, || input("jira_key", "Jira issue key (optional)", x.s("jira_key")).ph("e.g. FW-123").cls("grow").into_html()),
                    multi("waits", "Waits for (other tasks)", &others, &deps)
                )
            ),
            btn("Cancel", "").flat().js("close"),
            btn(if new { "Create" } else { "Save" }, "").post(if new { format!("/do/task/new?team={tid}") } else { format!("/do/task/save/{id}") })
        ),
    )
}

fn project_dlg(tid: i64) -> Res<Reply> {
    there("teams", tid)?;
    let last = db::one("SELECT workdir FROM tasks WHERE team_id=? AND workdir!='' ORDER BY id DESC LIMIT 1", [tid]).unwrap_or_default();
    dialog(
        700,
        0,
        h!(
            r#"<h2>New project</h2><div class="muted t13">The lead plans it like a project lead: acceptance criteria, risks, test cases, then tasks and subtasks for your teammates. If the team is too small, the lead asks you before adding anyone.</div>
{}{}{}{}<div class="row nw">{}{}</div><div class="t12 warn">Planning uses the lead once (roughly 10–30K tokens); the work itself starts when the team is running.</div><div class="row right">{}{}</div>"#,
            input("title", "Project name", "").ph("e.g. OTA update over Wi-Fi").a("autofocus", ""),
            area("description", "What should be built? Requirements, constraints, how you'll judge it", "")
                .ph("The more precise, the better the plan and the test cases."),
            pics(&tid.to_string()),
            h!("{}{}", folder_field("Source code folder", last.s("workdir")), more_sources(&Row::default(), tid, false)),
            prios("").cls("grow"),
            input("due", "Due date", "").a("type", "date").cls("grow"),
            btn("Cancel", "").flat().js("close"),
            btn("Create project", "account_tree").post(format!("/do/task/project?team={tid}"))
        ),
    )
}

pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    match p {
        ["new"] => task_dlg(r.i("team"), None),
        ["project"] => project_dlg(r.i("team")),
        ["run"] => run_dlg(r.i("team"), &r.ids("ids")),
        ["edit", id] => {
            let x = there("tasks", super::id(id))?;
            if crate::solo::is(x.i("team_id")) {
                return super::solo::edit(Some(&x));
            }
            task_dlg(x.i("team_id"), Some(x))
        }
        ["cancel", id] => {
            let x = there("tasks", super::id(id))?;
            let n = work::tree(x.id(), false).iter().filter(|(_, k)| !work::finished(k.s("status"))).count();
            confirm(
                &format!("Cancel task #{}?", x.id()),
                h!(
                    r#"<div class="tx2">{}</div><div class="muted t14">Its agent is stopped now{}. It stays in the list as cancelled; commits already on its branch stay. To stop it for now and go on later, use Pause instead.</div>"#,
                    title_of(&x),
                    if n > 0 { format!(", and the {n} unfinished task(s) made from it are cancelled too") } else { String::new() }
                ),
                btn("Cancel task", "block").cls("red").post(format!("/do/task/cancel/{}", x.id())),
                "Keep it",
            )
        }
        ["delete", id] => {
            let x = there("tasks", super::id(id))?;
            let n = work::tree(x.id(), true).len();
            confirm(
                &format!("Delete task #{}?", x.id()),
                h!(
                    r#"<div class="tx2">{}</div><div class="muted t14">It is stopped if running{}. This can't be undone. Files the agents already wrote stay on disk. To keep it in the list, use Cancel task instead.</div>"#,
                    title_of(&x),
                    if n > 0 { format!(", and the {n} task(s) made from it are deleted too") } else { String::new() }
                ),
                btn("Delete", "delete_outline").cls("red").post(format!("/do/task/delete/{}?back={}", x.id(), r.s("back"))),
                "Keep it",
            )
        }
        _ => task::dlg(p, r),
    }
}

/// Gives the team a task that the lead plans. Returns what to tell you.
pub fn plan(tid: i64, x: NewTask) -> String {
    work::start_planning(tid, NewTask { kind: "task", ..x });
    if db::get_team(tid).on("running") {
        "Task created. The lead is planning who does it."
    } else {
        "Task created. The team is paused: the lead plans it when you press Start team."
    }
    .into()
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let d = Do::new();
    let tid = r.i("team");
    match p {
        ["new"] => {
            there("teams", tid)?;
            let (title, workdir, more, text) = (r.s("title"), good_folder(r)?, good_sources(r)?, take(r, "description"));
            if title.is_empty() {
                return Err("Write a title first.".into());
            }
            let deps: Vec<i64> = r.all("waits").iter().filter_map(|x| x.parse().ok()).collect();
            let key = r.s("jira_key").to_uppercase();
            let mut x = NewTask {
                title,
                workdir: &workdir,
                description: &text,
                priority: r.s("priority"),
                due: r.s("due"),
                labels: r.s("labels"),
                jira_key: &key,
                deps: &deps,
                origin: "added by you",
                about: r.s("about"),
                sources: &more,
                ..Default::default()
            };
            if r.s("owner") == PLAN {
                // the lead plans it: assigns one teammate, or splits it into subtasks
                let goal = if r.s("done_when").is_empty() { text.clone() } else { format!("{text}\n\nDone when: {}", r.s("done_when")) };
                x.description = &goal;
                return Ok(d.close().ok(&plan(tid, x)));
            }
            (x.owner, x.done_when) = (r.s("owner"), r.s("done_when"));
            db::add_task(tid, x);
            Ok(d.close().ok(if r.s("owner").is_empty() { "Task created (a free teammate will claim it)" } else { "Task created" }))
        }
        ["project"] => {
            there("teams", tid)?;
            if r.s("title").is_empty() || r.s("description").is_empty() {
                return Err("Give the project a name and describe it.".into());
            }
            let (workdir, more, text) = (good_folder(r)?, good_sources(r)?, take(r, "description"));
            let id = work::start_planning(
                tid,
                NewTask {
                    title: r.s("title"),
                    description: &text,
                    kind: "project",
                    workdir: &workdir,
                    priority: r.s("priority"),
                    due: r.s("due"),
                    about: r.s("about"),
                    sources: &more,
                    ..Default::default()
                },
            );
            Ok(d.go(format!("/task/{id}")))
        }
        ["save", id] => {
            let x = there("tasks", super::id(id))?;
            let id = x.id();
            if r.s("title").is_empty() {
                return Err("Write a title first.".into());
            }
            let key = r.s("jira_key").to_uppercase();
            if r.has("about") {
                crate::clone::change_sources(id, &good_sources(r)?)?;
                db::set_task(id, &[("about", r.s("about"))]);
            }
            db::set_task(
                id,
                &[
                    ("workdir", &good_folder(r)?),
                    ("description", &take(r, "description")),
                    ("priority", r.s("priority")),
                    ("due", r.s("due")),
                    ("labels", r.s("labels")),
                    ("jira_key", &key),
                    ("title", r.s("title")),
                    ("owner", r.s("owner")),
                    ("done_when", r.s("done_when")),
                ],
            );
            // only what the window offered: links to finished tasks and to other teams' tasks stay
            for o in waitable(x.i("team_id"), id) {
                db::ex("DELETE FROM deps WHERE task_id=? AND depends_on=?", [id, o.id()]);
            }
            r.all("waits").iter().filter_map(|x| x.parse().ok()).filter(|x| *x != id).for_each(|x| db::depend(id, x));
            Ok(d.close().ok("Saved"))
        }
        ["assign"] => {
            let to = r.s("to");
            let ids: Vec<Row> = r.ids("ids").into_iter().filter_map(db::task).filter(together::pickable).collect();
            for x in &ids {
                db::set_task(x.id(), &[("owner", to)]);
                if x.s("reason") == work::PLAN_WAIT {
                    db::set_task(x.id(), &[("reason", "")]);
                }
            }
            Ok(d.unpick().ok(&format!("{} task(s) assigned to {}", ids.len(), db::display(tid, to))))
        }
        ["check"] => {
            let ids = r.ids("ids");
            lock(&CHECKS).insert(tid, (ids.clone(), None));
            std::thread::spawn(move || {
                let plan = guarded(|| together::analyse(tid, &ids)).unwrap_or_else(|error| together::Plan {
                    groups: vec![],
                    order: vec![],
                    owners: Default::default(),
                    error,
                });
                if let Some(c) = lock(&CHECKS).get_mut(&tid).filter(|c| c.0 == ids) {
                    c.1 = Some(plan);
                }
            });
            Ok(d)
        }
        ["uncheck"] => {
            if let Some((_, None)) = lock(&CHECKS).remove(&tid) {
                engine::stop(&format!("together-{tid}")); // don't spend tokens on an answer nobody reads
            }
            Ok(d)
        }
        ["go"] => {
            let ids = r.ids("ids");
            let mut plan = lock(&CHECKS).get(&tid).filter(|c| c.0 == ids).and_then(|c| c.1.as_ref()).map_or(Value::Null, together::Plan::to_json);
            if let Some(g) = plan["groups"].as_array_mut() {
                let on = r.all("group");
                let mut i = 0;
                g.retain(|_| {
                    i += 1;
                    on.contains(&(i - 1).to_string())
                });
            }
            let p = together::start(tid, &ids, &plan);
            let saved: usize = p.groups.iter().map(|g| g.0.len() - 1).sum();
            let runs = if saved > 0 { format!(" in {} run(s)", ids.len() - saved) } else { String::new() };
            Ok(d.close().unpick().ok(&format!("{} task(s) will run{runs}, at most {} at a time.", ids.len(), db::pref_n("max_parallel"))))
        }
        ["status", id, st] => {
            work::move_to(there("tasks", super::id(id))?.id(), st)?;
            Ok(d)
        }
        [what @ ("split" | "restart" | "pause" | "resume" | "ok" | "cancel" | "delete"), id] => {
            let x = there("tasks", super::id(id))?;
            let id = x.id();
            Ok(match *what {
                "split" => {
                    together::split(id);
                    d
                }
                "restart" => d.ok(&work::restart(id)?),
                "pause" => d.ok(&format!("Paused {} task(s). Press Resume to go on.", work::pause(id)?)),
                "resume" => d.ok(&work::resume(id)),
                "ok" => {
                    work::approve_final(id);
                    d
                }
                "cancel" => {
                    work::cancel(id);
                    d.close().ok(&format!("Task #{id} cancelled"))
                }
                _ => {
                    let d = d.close().ok(&format!("Deleted {} task(s)", work::delete(id)));
                    if r.on("back") { d.go(format!("/team/{}", x.i("team_id"))) } else { d }
                }
            })
        }
        _ => task::act(p, r),
    }
}
