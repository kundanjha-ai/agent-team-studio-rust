//! Home: what needs you, who works now, all work by stage, and all teams.
use super::{Do, Form, NONE, Reply, agents, common::*, html::*, live, page as page_, skills, solo, teams};
use crate::{activity, db, db::Row, team as T, util::*, work};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;

static SHUT: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new()); // ponytail: the folded groups, in memory; all open on restart

const STEPS: [(&str, &str); 6] = [
    (
        "1. Create a team",
        "New team → pick a folder → write your job (\"I am a firmware developer\" is enough) → Rewrite with AI → Design my team → review → Build.",
    ),
    ("2. Choose its tools", "Jira, Git or Chrome only if you tick them. Change later in the team's Settings."),
    ("3. Start the team", "Paused teams do nothing and spend no tokens. Press Start team on its page."),
    (
        "4. Give it work",
        "New task (one job) or New project (bigger, planned into tasks). Or type in the team chat and press Delegate. For a small job without a team, use Solo task.",
    ),
    ("5. Answer Needs you", "Questions and approvals land here and on the team page. Turn on Auto-approval in team Settings to let the lead answer for you."),
    ("6. Report", "The team's Tasks tab shows every task you gave, its progress and result. Export report copies a message for Teams or saves .md / .csv."),
];

/// The most important thing first: what waits for you, then how busy everything is.
fn headline() -> Html {
    let n = |sql: &str| db::num(sql, []);
    let (all, wait) = (n("SELECT COUNT(*) FROM teams WHERE solo=0"), n("SELECT COUNT(*) FROM tasks WHERE status='needs_you'"));
    if all == 0 && wait == 0 {
        return h!(
            r#"<h1>Create your first team</h1><p class="tx2 t15 mt8">Describe your work, and the Studio designs a team of AI agents for it. For one small job, use a solo task.</p>"#
        );
    }
    h!(
        r#"<h1>{}</h1><p class="tx2 t15 mt8" title="At most this many agents work at once across all teams (Studio settings)">{} of {} agents are busy. {} of {} teams are running.</p>"#,
        match wait {
            0 => h!("Nothing needs you"),
            1 => h!(r#"<span class="warn">1 task</span> needs you"#),
            n => h!(r#"<span class="warn">{} tasks</span> need you"#, n),
        },
        work::pipeline().1,
        db::pref_n("max_parallel").max(1),
        n("SELECT COUNT(*) FROM teams WHERE running=1 AND solo=0"),
        all
    )
}

fn stages() -> Html {
    h!(
        r#"<h2 class="t15">All work</h2><div class="mt8" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(125px,1fr));gap:10px">{}</div>"#,
        each(work::pipeline().0, |(name, n, hint)| {
            let hue = match name {
                "Planning" => "cyn",
                "Plan review" => "vio",
                "Working" => "run",
                "Review" => "pnk",
                "Needs you" => "ask",
                "Done" => "ok",
                _ => "mut",
            };
            h!(
                r#"<div class="tint {}" style="padding:14px 16px;border-radius:10px"><div class="n sb num" style="font-size:28px;line-height:1.15">{}</div><div>{}</div><div class="tx2 t12">{}</div></div>"#,
                hue,
                n,
                name,
                hint
            )
        })
    )
}

/// Every run in progress, the longest first.
fn working() -> Html {
    let mut runs = activity::runs(0);
    runs.sort_by(|a, b| a.since.total_cmp(&b.since));
    h!(
        r#"<div class="panel list"><div class="hd row"><h2 class="t15 sp">Working now</h2>{}</div>{}{}{}</div>"#,
        when(!runs.is_empty(), || h!(
            r#"<span class="muted t13 num">{} tokens in {} run{}</span>"#,
            fmt(runs.iter().map(|r| r.tokens).sum()),
            runs.len(),
            s(runs.len())
        )),
        when(runs.is_empty(), || h!(r#"<div class="it tx2">No agent is working. Start a team and give it a task to see its steps here.</div>"#)),
        each(runs.iter().take(8), |r| {
            let last = db::one("SELECT text FROM logs WHERE task_id=? ORDER BY id DESC LIMIT 1", [r.task_id]).filter(|_| r.task_id > 0);
            let who = db::display(r.team, &r.agent);
            let step = last.map_or(String::new(), |l| head(first_line(l.s("text")), 160).to_string());
            h!(
                r#"<a class="it row nw top g12 plain hov" href="{}">{}<span class="grow"><span class="sb">{}</span> <span class="muted">{}</span><span class="trunc" style="display:block">{}</span><span class="tx2 t13 trunc" style="display:block">{}</span></span><span class="muted t13 num no-shrink" style="text-align:right">{} min<br>{}</span></a>"#,
                if r.task_id > 0 { format!("/task/{}", r.task_id) } else { format!("/team/{}/activity", r.team) },
                face(team_hue(r.team), 34, "var(--run)", &initials(if r.agent == "lead" { "lead" } else { &who })),
                who,
                db::get_team(r.team).s("name"),
                r.what,
                step,
                ((now() - r.since).max(0.0) / 60.0) as i64,
                fmt(r.tokens)
            )
        }),
        when(runs.len() > 8, || h!(r#"<div class="it muted">{} more</div>"#, runs.len() - 8))
    )
}

fn row(t: &Row, groups: &[Row]) -> Html {
    let c = counts(t.id());
    let n = |k: &str| c.get(k).copied().unwrap_or(0);
    let (total, done, on) = (c.values().sum::<i64>() - n("cancelled"), n("done") + n("approved"), t.on("running"));
    let agents = if Path::new(t.s("path")).is_dir() { T::agents(t.s("path")).len() } else { 0 };
    let open: Vec<String> = [("running", "working"), ("review", "in review"), ("todo", "to do"), ("stopped", "stopped")]
        .iter()
        .filter(|(k, _)| n(k) > 0)
        .map(|(k, l)| format!("{} {l}", n(k)))
        .collect();
    h!(
        r#"<tr data-item><td><div class="row nw g4"><a class="plain grow row nw g12" href="/team/{}">{}<span style="min-width:0"><span class="sb trunc" style="display:block">{}</span><span class="muted t13">Lead and {} agent{}</span></span></a>{}</div></td>
<td><span class="row nw {}">{}{}</span></td><td>{}</td><td>{}{}{}</td><td class="muted num">{}</td><td><div class="row nw right g4">{}{}</div></td></tr>"#,
        t.id(),
        team_mark(t.id(), t.s("name"), 34),
        t.s("name"),
        agents,
        s(agents),
        skills::button(t.id(), "", ""),
        if on { "good" } else { "muted" },
        run_dot(on),
        if on { "Running" } else { "Paused" },
        if total > 0 {
            h!(
                r#"<div class="row nw g12">{}<span class="num no-shrink">{} of {}</span></div>"#,
                bar(100 * done / total, 6, &format!("var(--{})", team_hue(t.id()))),
                done,
                total
            )
        } else {
            h!(r#"<span class="muted">No tasks yet</span>"#)
        },
        when(n("needs_you") > 0, || h!(
            r#"<a class="plain warn sb" href="/team/{}?show=team&status=needs_you&view=list">{} needs you</a>"#,
            t.id(),
            n("needs_you")
        )),
        if n("needs_you") > 0 && !open.is_empty() { ", " } else { "" },
        open.join(", "),
        fmt(db::team_tokens(t.id())),
        btn(if on { "Pause" } else { "Start" }, "").cls("small").sty("width:66px").post(format!("/do/team/{}/run/{}", t.id(), i64::from(!on))),
        teams::menu_of(t, groups)
    )
}

fn grid() -> Html {
    let all = db::q("SELECT * FROM teams WHERE hidden=0 ORDER BY name", []);
    if all.is_empty() {
        return h!(
            r#"<div class="panel col g12" style="padding:28px 24px;align-items:flex-start"><div><div class="sb t15">No teams yet</div><div class="tx2">Create one in a few minutes, or import a team folder you already have.</div></div>{}</div>"#,
            btn("New team", "add").go("/create")
        );
    }
    let groups = db::q("SELECT id, name FROM groups ORDER BY name", []);
    let shut = lock(&SHUT).clone();
    let table = |mine: &[&Row]| {
        h!(
            r#"<div class="x-scroll hr" data-keep="teams"><table class="teams"><thead><tr><th style="width:25%">Team</th><th style="width:11%">Status</th><th style="width:19%">Tasks done</th><th style="width:24%">Open work</th><th style="width:8%">Tokens</th><th style="width:13%"></th></tr></thead><tbody>{}</tbody></table></div>"#,
            each(mine, |t| row(t, &groups))
        )
    };
    // one panel per group (empty ones too), then the teams in none
    let known: BTreeSet<i64> = groups.iter().map(Row::id).collect();
    let block = |gid: i64, name: &str| {
        let mine: Vec<&Row> = all.iter().filter(|t| if gid > 0 { t.i("group_id") == gid } else { !known.contains(&t.i("group_id")) }).collect();
        let on = !shut.contains(&gid);
        when(gid > 0 || !mine.is_empty(), || {
            h!(
                r#"<div class="panel list" data-part="{}"><div class="row nw g4" style="padding:6px 14px 6px 6px"><button type="button" class="btn flat left grow" style="color:var(--ink)" aria-expanded="{}" data-post="/do/home/group/{}">{}<span class="trunc">{}</span><span class="muted">{} team{}</span></button>{}</div>{}{}</div>"#,
                // a folded group shows no teams, but the search finds it by their names
                if on { name.to_string() } else { format!("{name} {}", mine.iter().map(|t| t.s("name")).collect::<Vec<_>>().join(" ")) },
                on.to_string(),
                gid,
                icon(if on { "expand_more" } else { "chevron_right" }, 20, "var(--mut)"),
                name,
                mine.len(),
                s(mine.len()),
                when(gid > 0, || h!("{}{}", skills::group_button(gid), ibtn("open_in_new", "Open the group page").cls("small").go(format!("/group/{gid}")))),
                when(on && mine.is_empty(), || h!(r#"<div class="it muted">No teams yet. Use the ⋯ menu of a team to move it here.</div>"#)),
                when(on && !mine.is_empty(), || table(&mine))
            )
        })
    };
    h!(
        r#"<div class="col g12">{}{}</div>"#,
        each(&groups, |g| block(g.id(), g.s("name"))),
        block(0, if groups.is_empty() { "All teams" } else { "Not in a group" })
    )
}

/// What a waiting task wants from you.
fn kind(x: &Row) -> &'static str {
    let allow = x.s("pending_allow");
    match () {
        _ if x.s("reason").starts_with(work::PLAN_ASK) => "Plan",
        _ if allow.contains("trust:") => "Trust",
        _ if !["", "[]"].contains(&allow) => "Approval",
        _ if x.s("owner") == "you" => "Decision",
        _ => "Question",
    }
}

/// Everything that waits for you: all of it on its own page, the first few on Home.
fn attention(most: usize) -> Html {
    let rows = db::q("SELECT t.*, m.name team FROM tasks t JOIN teams m ON m.id=t.team_id WHERE t.status='needs_you' ORDER BY t.id", []);
    h!(
        r#"<div class="panel list">{}{}{}{}</div>"#,
        when(most < usize::MAX, || h!("<h2>Waiting for you</h2>")),
        when(rows.is_empty(), || h!(
            r#"<div class="it tx2">Nothing needs you right now. Plans, permission requests and questions from your teams appear here.</div>"#
        )),
        each(rows.iter().take(most).enumerate(), |(i, x)| {
            let kind = kind(x);
            let (act, hue, ic) = match kind {
                "Plan" => ("Review plan", "vio", "view_list"),
                "Trust" | "Approval" => ("Review request", "ask", "verified"),
                "Decision" => ("Decide", "cyn", "front_hand"),
                _ => ("Answer", "pnk", "chat_bubble_outline"),
            };
            h!(
                r#"<div class="it row g16" data-item><div class="av tint {}" style="width:40px;height:40px">{}</div><div style="flex:1 1 240px;min-width:0"><div class="row muted t13"><span class="hue sb {}">{}</span><span>{}</span><span>#{}</span><span>from {}</span>{}</div><div class="t15 sb any" style="margin-top:6px">{}</div><div class="tx2 any">{}</div></div>{}</div>"#,
                hue,
                icon(ic, 20, ""),
                hue,
                kind,
                x.s("team"),
                x.id(),
                if ["", "lead"].contains(&x.s("owner")) { "the lead".to_string() } else { db::display(x.i("team_id"), x.s("owner")) },
                when(has_hints(x), || h!("<span>has suggestions</span>")),
                x.s("title"),
                head(x.s("reason"), 150),
                btn(act, "").cls(if i == 0 { "" } else { "outline" }).go(format!("/task/{}", x.id()))
            )
        }),
        when(rows.len() > most, || h!(r#"<a class="it" style="display:block" href="/waiting">See all {}</a>"#, rows.len()))
    )
}

/// The "Needs you" page.
pub fn waiting() -> Res<Reply> {
    let n = db::num("SELECT COUNT(*) FROM tasks WHERE status='needs_you'", []);
    page_(
        "Needs you",
        "waiting",
        3,
        h!(
            r#"<div class="col g16"><div class="row"><div class="sp"><h1>Needs you</h1><p class="tx2 t15 mt8">Your teams wait here for your answer. A task goes on as soon as you decide.</p></div>{}</div>{}{}</div>"#,
            when(n > 5, || find("Search what needs you").into_html()),
            live("waiting", attention(usize::MAX)),
            no_match()
        ),
    )
}

pub fn page(_r: &Form) -> Res<Reply> {
    let none = db::one("SELECT 1 a FROM teams WHERE solo=0 LIMIT 1", []).is_none();
    page_(
        "",
        "home",
        3,
        h!(
            r#"<div class="col" style="gap:26px"><header class="row g16 low"><div style="flex:1 1 320px">{}</div>{}{}{}{}</header>{}
<div id="how" class="panel p16"{}><div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:14px 28px">{}</div></div>
<div class="row g16 top"><div style="flex:1.4 1 420px;min-width:0">{}</div><div style="flex:1 1 330px;min-width:0">{}</div></div>{}<div class="col g12"><div class="row"><h2 class="t15 sp">Teams</h2>{}{}</div>{}{}</div></div>"#,
            live("head", headline()),
            solo::new_button().outline(),
            btn("How it works", "").outline().js("show").a("data-to", "how").a("aria-expanded", &none.to_string()),
            agents::switch(0),
            btn("Ask the assistant", "chat_bubble_outline").outline().go("/assistant").tip("Ask or tell the Studio assistant anything"),
            live("stuck", stuck_banner(0, 0)),
            Html(if none { "" } else { " hidden" }.into()),
            each(STEPS, |(a, b)| h!(r#"<div><div class="sb">{}</div><div class="tx2 t13">{}</div></div>"#, a, b)),
            live("needs", attention(5)),
            live("working", working()),
            live("stages", stages()),
            when(db::num("SELECT COUNT(*) FROM teams WHERE hidden=0", []) > 1, || find("Search teams").into_html()),
            btn("New group", "").outline().dlg("/dlg/teams/group").tip("A named group of teams, e.g. Development or HR & management"),
            live("teams", grid()),
            no_match()
        ),
    )
}

pub fn act(p: &[&str]) -> Res<Do> {
    let ["group", g] = p else { return Err(NONE.into()) };
    let (g, mut shut) = (super::id(g), lock(&SHUT));
    if !shut.remove(&g) {
        shut.insert(g);
    }
    Ok(Do::new())
}
