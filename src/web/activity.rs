//! Who is doing what right now: each agent's state, work, live tokens and context. Reads only, uses no tokens.
use super::{Reply, common::*, full, html::*, live, team};
use crate::{activity, db, util::*};

pub fn page(tid: i64) -> Res<Reply> {
    full(
        "Activity",
        &format!("team{tid}"),
        3,
        h!(r#"{}<div class="fill scroll" data-keep="act"><div style="padding:16px 20px">{}</div></div>"#, team::head(tid, "Activity"), live("act", body(tid))),
    )
}

fn run(r: &activity::Now) -> Html {
    let sec = (now() - r.since).max(0.0) as i64;
    let last = db::one("SELECT text FROM logs WHERE task_id=? ORDER BY id DESC LIMIT 1", [r.task_id]);
    h!(
        r#"<div class="col" style="background:var(--hover);border-radius:10px;padding:10px 12px"><div class="row nw">{}{}<span class="mono muted t12 ml" title="Time in this run">{}:{}</span></div>{}{}<div class="row g12"><span class="mono t12">{} tokens</span>{}</div>{}</div>"#,
        icon("bolt", 16, "var(--run)"),
        if r.task_id > 0 {
            h!(r#"<a class="b t13 trunc" href="/task/{}">{}</a>"#, r.task_id, r.what)
        } else {
            h!(r#"<span class="b t13 trunc">{}</span>"#, r.what)
        },
        sec / 60,
        format!("{:02}", sec % 60),
        each(db::task(r.task_id), |t| h!(r#"<div class="tx2 t12 trunc">{}</div>"#, t.s("title"))),
        each(last.filter(|_| r.task_id > 0), |l| h!(
            r#"<div class="muted t12 trunc" title="{}">Now: {}</div>"#,
            head(l.s("text"), 400),
            head(first_line(l.s("text")), 160)
        )),
        fmt(r.tokens),
        when(!r.model.is_empty(), || h!(r#"<span class="mono t11">{}</span>"#, tag(&r.model, "var(--hover)", "var(--ink2)"))),
        ctx_bar(r.ctx, r.window)
    )
}

fn body(tid: i64) -> Html {
    let (t, mut rows) = (db::get_team(tid), activity::agents(tid));
    let (busy, tokens) = (rows.iter().filter(|a| !a.runs.is_empty()).count(), rows.iter().flat_map(|a| &a.runs).map(|r| r.tokens).sum());
    rows.sort_by_key(|a| a.runs.is_empty());
    let stat = |label: &str, value: String, col: &str| h!(r#"<div>{}<div class="b t20" style="color:{}">{}</div></div>"#, eyebrow(label), col, value);
    h!(
        r#"<div class="col g16"><div class="panel row" style="padding:14px 20px;gap:32px">{}{}{}{}<span class="sp"></span><div class="col g4" style="align-items:flex-end">{}<div class="muted t12" style="max-width:260px;text-align:right">Updates every 3 s. Context = how full an agent's working memory is in its current run.</div></div></div>
<div class="cards">{}</div></div>"#,
        stat("Working now", format!("{busy} of {} agents", rows.len()), if busy > 0 { "var(--run)" } else { "var(--ink)" }),
        stat("Tokens in progress", fmt(tokens), "var(--ink)"),
        stat("Tokens today", fmt(rows.iter().map(|a| a.today).sum()), "var(--ink)"),
        if t.on("running") { stat("Team", "Running".into(), "var(--ink)") } else { stat("Team", "Paused".into(), "var(--mut)") },
        btn("Usage & cost", "bar_chart")
            .cls("outline")
            .dlg(format!("/dlg/team/{tid}/usage"))
            .tip("Where this team's tokens went: by phase, model, agent and request"),
        each(&rows, |a| {
            let on = !a.runs.is_empty();
            let who = db::display(tid, &a.name);
            h!(
                r#"<div class="panel col g12 p16" style="min-width:0;border-color:{}"><div class="row nw top g12">{}<div class="grow"><div class="b trunc">{}</div><div class="muted t12 clamp2" title="{}">{}</div></div>{}</div>{}{}<div class="muted t12" style="margin-top:auto">Tokens today: {}</div></div>"#,
                if on { "var(--run)" } else { "var(--line)" },
                avatar(&a.name, 36, if on { "var(--run)" } else { "var(--faint)" }, &who),
                who,
                a.description,
                a.description,
                if on { tag("Working", "var(--runbg)", "var(--run)") } else { tag("Idle", "var(--hover)", "var(--mut)") },
                each(&a.runs, run),
                when(!on, || match &a.last {
                    Some(l) => h!(
                        r#"<div><div class="tx2 t12 trunc">Last task: #{} {}</div><div class="muted t12">{} · added {}</div></div>"#,
                        l.id(),
                        l.s("title"),
                        plain(l.s("status")),
                        ago(l.f("created"))
                    ),
                    None => small("No tasks yet"),
                }),
                fmt(a.today)
            )
        })
    )
}
