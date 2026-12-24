//! Home: all teams, the pipeline of all work, and what needs you.
use super::{Do, Form, NONE, Reply, agents, common::*, html::*, live, page as page_, skills, teams};
use crate::{db, db::Row, team as T, util::*, work};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;

static OPEN: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new()); // ponytail: the expanded groups, in memory; all collapse on restart

const STEPS: [(&str, &str); 6] = [
    (
        "1. Create a team",
        "New team → pick a folder → write your job (\"I am a firmware developer\" is enough) → Rewrite with AI → Design my team → review → Build.",
    ),
    ("2. Choose its tools", "Jira, Git or Chrome only if you tick them. Change later in the team's Settings."),
    ("3. Start the team", "Paused teams do nothing and spend no tokens. Press Start team on its page."),
    ("4. Give it work", "New task (one job) or New project (bigger, planned into tasks). Or type in the team chat and press Delegate."),
    ("5. Answer Needs you", "Questions and approvals land here and on the team page. Turn on Auto-approval in team Settings to let the lead answer for you."),
    ("6. Report", "The team's Tasks tab shows every task you gave, its progress and result. Export report copies a message for Teams or saves .md / .csv."),
];

fn stats() -> Html {
    let (stages, busy) = work::pipeline();
    let max = db::pref_n("max_parallel").max(1);
    let run = db::num("SELECT COUNT(*) FROM teams WHERE running=1", []);
    let n = |v: i64, l: &str, c: &str| {
        h!(r#"<span class="row nw g4 base"><span class="b t18" style="color:{}">{}</span><span class="tx2 t13">{}</span></span>"#, c, v, l)
    };
    h!(
        r#"<div class="panel" style="padding:14px 18px"><div class="row" style="gap:8px 20px"><span class="eyebrow">All teams</span>{}{}<span class="sp"></span>
<div class="row nw" title="At most this many agents work at once across all teams (Studio settings)"><span class="tx2 t13">{} of {} agents busy</span><div class="row" style="width:80px">{}</div></div></div>
<div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(110px,1fr));gap:8px;margin-top:12px">{}</div></div>"#,
        n(db::num("SELECT COUNT(*) FROM teams", []), "teams", "#A9B1FF"),
        n(run, "running", if run > 0 { "#3DD68C" } else { "#8B94A3" }),
        busy,
        max,
        bar(100 * busy / max, 6, "#3DD68C"),
        each(&stages, |(name, n, hint)| {
            let (some, warn) = (*n > 0, *n > 0 && ["Plan review", "Needs you"].contains(name));
            h!(
                r#"<div class="center" style="padding:10px 6px;border-radius:10px;background:{}"><div class="b" style="font-size:22px;line-height:1.1;color:{}">{}</div><div class="t12 sb">{}</div><div class="muted t11">{}</div></div>"#,
                if warn {
                    "#2A1E0E"
                } else if some {
                    "#161C25"
                } else {
                    "#11151B"
                },
                if warn {
                    "#FFB547"
                } else if some {
                    "#E6E9EF"
                } else {
                    "#5B6472"
                },
                *n,
                name,
                hint
            )
        })
    )
}

fn flip(t: &Row) -> W {
    let on = t.on("running");
    btn(if on { "Pause" } else { "Start" }, if on { "pause" } else { "play_arrow" }).cls("outline grey").post(format!(
        "/do/team/{}/run/{}",
        t.id(),
        if on { 0 } else { 1 }
    ))
}

fn card(t: &Row, groups: &[Row]) -> Html {
    let c = counts(t.id());
    let n = |k: &str| c.get(k).copied().unwrap_or(0);
    let (total, done) = (c.values().sum::<i64>() - n("cancelled"), n("done") + n("approved"));
    let agents = if Path::new(t.s("path")).is_dir() { T::agents(t.s("path")).len() } else { 0 };
    h!(
        r#"<div class="panel col g16" style="padding:18px"><div class="row nw g12">{}<div class="col g0 grow"><div class="row nw g4"><span class="sb t15 trunc">{}</span>{}</div><div class="muted t12">Lead + {} agents{}</div></div>{}{}</div>
<div class="col g4"><div class="row muted t12"><span class="sp">Progress</span><span>{} of {} done</span></div><div class="row">{}</div></div>
<div class="row g16 tx2 t13">{}{}<span class="mono muted t12">{} tokens</span></div>
<div class="row hr" style="padding-top:12px">{}{}</div></div>"#,
        letter(t.s("name"), 44),
        t.s("name"),
        skills::button(t.id(), "", ""),
        agents,
        if t.s("gname").is_empty() { String::new() } else { format!(" · {}", t.s("gname")) },
        running_pill(t.on("running")),
        teams::menu_of(t, groups),
        done,
        total,
        bar(if total > 0 { 100 * done / total } else { 0 }, 6, "#6E7BFF"),
        each(COLS, |(k, l)| when(n(k) > 0, || h!(r#"<span class="row nw g4">{}{} {}</span>"#, dot(color(k)), n(k), l.to_lowercase()))),
        when(total == 0, || h!(r#"<span class="muted">No tasks yet</span>"#)),
        fmt(db::team_tokens(t.id())),
        btn("Open team", "").cls("main").go(format!("/team/{}", t.id())),
        flip(t)
    )
}

fn grid() -> Html {
    let all = db::q("SELECT t.*, g.name gname FROM teams t LEFT JOIN groups g ON g.id=t.group_id WHERE t.hidden=0 ORDER BY t.name", []);
    let head = h!(r#"<div class="row"><span class="sb t16 sp">Teams</span><span class="muted t12">{} team{}</span></div>"#, all.len(), s(all.len()));
    if all.is_empty() {
        return h!(
            r#"<div class="col g12">{}<div class="panel col center" style="padding:32px;align-items:center">{}<div class="b t16">No teams yet</div><div class="muted">Create your first AI team in a few minutes, or import one you already have.</div>{}</div></div>"#,
            head,
            icon("rocket_launch", 44, "#6E7BFF"),
            btn("New team", "add").go("/create")
        );
    }
    let groups = db::q("SELECT id, name FROM groups ORDER BY name", []);
    let open = lock(&OPEN).clone();
    let row = |t: &Row| {
        h!(
            r#"<div class="row nw g12" style="padding:8px 10px;border-radius:10px;background:#12171E;border:1px solid #1E242E">{}<a class="plain sb t14 trunc grow" href="/team/{}">{}</a>{}<span class="row nw g4 muted t12">{}{}</span>{}</div>"#,
            letter(t.s("name"), 28),
            t.id(),
            t.s("name"),
            skills::button(t.id(), "", ""),
            dot(if t.on("running") { "#3DD68C" } else { "#8B94A3" }),
            if t.on("running") { "Running" } else { "Paused" },
            teams::menu_of(t, &groups)
        )
    };
    let loose: Vec<&Row> = all.iter().filter(|t| t.i("group_id") == 0).collect();
    h!(
        r#"<div class="col g12">{}{}{}{}</div>"#,
        head,
        // one card per group (empty ones too), its teams inside; loose teams after
        each(&groups, |g| {
            let (mine, on) = (all.iter().filter(|t| t.i("group_id") == g.id()).collect::<Vec<_>>(), open.contains(&g.id()));
            h!(
                r#"<div class="col g12" style="padding:14px;border-radius:14px;background:#0E1218;border:1px solid #262D3A"><div class="row nw g4"><div class="row nw link grow" aria-expanded="{}" data-post="/do/home/group/{}">{}<div class="col g0 grow"><div class="sb t15 trunc">{}</div><div class="muted t12">{} team{} · click to {}</div></div>{}</div>{}{}</div>{}{}</div>"#,
                on.to_string(),
                g.id(),
                badge_icon("workspaces", 34, "#1F2A3A", "#8FB8FF"),
                g.s("name"),
                mine.len(),
                s(mine.len()),
                if on { "collapse" } else { "expand" },
                icon(if on { "expand_less" } else { "expand_more" }, 22, "#8B94A3"),
                skills::group_button(g.id()),
                ibtn("open_in_new", "Open the group page").cls("small").go(format!("/group/{}", g.id())),
                when(mine.is_empty(), || small("No teams yet. Use ⋯ on a team card to move it here.")),
                each(&mine, |t| if on { card(t, &groups) } else { row(t) })
            )
        }),
        when(!loose.is_empty() && !groups.is_empty(), || h!(
            r#"<div class="row nw">{}<span class="eyebrow">Not in a group</span></div>"#,
            icon("inbox", 16, "#8B94A3")
        )),
        each(&loose, |t| card(t, &groups))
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

fn attention() -> Html {
    let rows = db::q("SELECT t.*, m.name team FROM tasks t JOIN teams m ON m.id=t.team_id WHERE t.status='needs_you' ORDER BY t.id", []);
    let label =
        |text: &str, bg: &str, fg: &str| h!(r#"<span class="tag" style="background:{};color:{};height:22px;border-radius:6px">{}</span>"#, bg, fg, text);
    h!(
        r#"<div class="col g12"><div class="row"><span class="sb t16">Needs you</span>{}</div>{}{}</div>"#,
        when(!rows.is_empty(), || h!(
            r#"<span class="pill" style="height:20px;padding:0 7px;background:#2A1E0E;color:#FFB547;font-size:11px">{}</span>"#,
            rows.len()
        )),
        when(rows.is_empty(), || h!(
            r#"<div class="panel row nw g12 p16">{}<span class="tx2">All clear. Permission requests, questions and decisions appear here.</span></div>"#,
            icon("check_circle", 26, "#3DD68C")
        )),
        each(rows.iter().take(15), |x| h!(
            r#"<div class="panel col" style="padding:14px 16px"><div class="row nw t12">{}<span class="mono muted">#{}</span>{}{}<span class="muted ml">from {}</span></div><div class="sb t14">{}</div><div class="row nw"><span class="muted t12 grow">{}</span>{}</div></div>"#,
            label(x.s("team"), "#1E242E", "#B8C0CC"),
            x.id(),
            label(kind(x), "#2A1E0E", "#FFB547"),
            when(has_hints(x), || label("💡 suggestions", "#1A2033", "#AAB4FF")),
            if x.s("owner").is_empty() { "lead" } else { x.s("owner") },
            x.s("title"),
            crate::util::head(x.s("reason"), 150),
            btn("Open", "").go(format!("/task/{}", x.id()))
        ))
    )
}

pub fn page(_r: &Form) -> Res<Reply> {
    let none = db::one("SELECT 1 a FROM teams LIMIT 1", []).is_none();
    page_(
        "",
        "home",
        3,
        h!(
            r#"<div class="row g12 low"><div class="col g4 sp"><h1 class="b t28">Your AI teams</h1><div class="muted t14">Create a team, give it work, and approve what matters.</div></div>{}{}{}</div>
{}<div class="panel">{}</div>{}
<div class="row g24 top"><div style="flex:1 1 360px;min-width:0">{}</div><div id="attention" style="flex:1.3 1 420px;min-width:0">{}</div></div>"#,
            agents::switch(0),
            btn("Create team group", "workspaces")
                .cls("outline grey")
                .dlg("/dlg/teams/group")
                .tip("A named group of teams, e.g. Development or HR & management"),
            btn("Studio assistant", "smart_toy").cls("main").go("/assistant").tip("Ask or tell the Studio assistant anything"),
            live("stuck", stuck_banner(0, 0)),
            fold(
                "how",
                none,
                h!("{}How it works", icon("help_outline", 20, "")),
                h!(
                    r#"<div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:10px">{}</div>"#,
                    each(STEPS, |(a, b)| h!(r#"<div class="col g4"><div class="sb t13">{}</div><div class="tx2 t12">{}</div></div>"#, a, b))
                )
            ),
            live("stats", stats()),
            live("teams", grid()),
            live("needs", attention())
        ),
    )
}

pub fn act(p: &[&str]) -> Res<Do> {
    let ["group", g] = p else { return Err(NONE.into()) };
    let (g, mut open) = (super::id(g), lock(&OPEN));
    if !open.remove(&g) {
        open.insert(g);
    }
    Ok(Do::new())
}
