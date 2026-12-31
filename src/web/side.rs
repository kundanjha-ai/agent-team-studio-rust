//! The side menu, the panel with all open tasks, and the notes about what needs you.
use super::{Do, Form, common::*, html::*, live};
use crate::{ai, db, db::Row, engine, util::*};
use serde_json::{Value, json};

pub fn zoom_now() -> f64 {
    db::setting("zoom").parse().unwrap_or(1.1)
}

pub fn zoom(p: &[&str]) -> Do {
    let z = (zoom_now() * 10.0).round() / 10.0 + if p == ["up"] { 0.1 } else { -0.1 };
    let z = (z.clamp(0.8, 1.6) * 10.0).round() / 10.0;
    db::set_setting("zoom", &z.to_string());
    Do::new().zoom(z)
}

/// The themes: key, name and the two colours of its button. Their colours are in app.css. The first is the default.
pub const THEMES: [(&str, &str, &str, &str); 4] = [
    ("aurora", "Aurora", "#0c0f1d", "#6357f0"),
    ("ocean", "Ocean", "#073b44", "#66e3d2"),
    ("honey", "Honey", "#ffd300", "#3a10e5"),
    ("canvas", "Canvas", "#c7b9ff", "#ff9d8d"),
];

pub fn theme() -> &'static str {
    let now = db::setting("theme");
    THEMES.iter().find(|t| t.0 == now).unwrap_or(&THEMES[0]).0
}

/// The page's colour (--bg in app.css) in the theme in use, for the window's title bar.
#[cfg(any(all(windows, feature = "window"), test))]
pub fn page_color() -> u32 {
    match theme() {
        "ocean" => 0xeff5f7,
        "honey" => 0xfff0e5,
        "canvas" => 0xf5f5f5,
        _ => 0x0c0f1d,
    }
}

pub fn set_theme(p: &[&str]) -> Res<Do> {
    let t = THEMES.iter().find(|t| p == [t.0]).ok_or(super::NONE)?.0;
    db::set_setting("theme", t);
    crate::bar::paint();
    Ok(Do::new().theme(t))
}

pub fn themes() -> Html {
    h!(
        r#"<div role="group" aria-label="Theme" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(140px,1fr));gap:8px">{}</div>"#,
        each(THEMES, |(key, name, a, b)| h!(
            r#"<button type="button" class="sw" aria-pressed="{}" data-post="/do/theme/{}"><i aria-hidden="true" style="background:linear-gradient(135deg,{} 50%,{} 50%)"></i>{}</button>"#,
            (key == theme()).to_string(),
            key,
            a,
            b,
            name
        ))
    )
}

/// Teams being made, under the New team button, until you open the finished team or close the card.
fn new_teams() -> Html {
    let rows = db::q("SELECT id, folder, status, proposal, team_id, since FROM creations WHERE hidden=0 ORDER BY id DESC LIMIT 3", []);
    each(rows, |c| {
        let (color, text) = match c.s("status") {
            "thinking" => ("var(--run)", "Designing…"),
            "interview" => ("var(--ask)", "Answer its questions"),
            "proposal" => ("var(--ask)", "Review the design"),
            "building" => ("var(--run)", "Building…"),
            "done" => ("var(--ok)", "Ready, click to open"),
            "error" => ("var(--bad)", "Stopped, click to see why"),
            x => ("var(--faint)", x),
        };
        let busy = ["thinking", "building"].contains(&c.s("status"));
        let min = (now() - c.f("since")) as i64 / 60;
        let name = match c.json("proposal")["team_name"].as_str() {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => name_of(c.s("folder")),
        };
        h!(
            r#"<div class="row nw link" style="background:var(--card);border:1px solid var(--line);border-radius:8px;padding:8px 10px;margin-top:8px" data-go="{}">{}<div class="col g0 grow"><div class="sb t13 trunc" title="{}">{}</div><div class="t12" style="color:{}">{}{}</div></div>{}</div>"#,
            if c.s("status") == "done" { format!("/team/{}", c.i("team_id")) } else { format!("/create/{}", c.id()) },
            if busy { Html(r#"<span class="spin"></span>"#.into()) } else { dot(color) },
            name,
            name,
            color,
            text,
            if busy && min > 0 { format!(" {min} min") } else { String::new() },
            when(!busy, || ibtn("close", "Hide this. You find it again under New team, Recent designs")
                .cls("small")
                .post(format!("/do/side/hide/{}", c.id()))
                .into_html())
        )
    })
}

pub fn act(p: &[&str]) -> Res<Do> {
    if let ["hide", id] = p {
        db::ex("UPDATE creations SET hidden=1 WHERE id=?", [super::id(id)]);
    }
    Ok(Do::new())
}

fn teams(here: &str) -> Html {
    let shown = db::q("SELECT id, name, running, group_id, ai_account FROM teams WHERE hidden=0 ORDER BY name", []);
    let waits = db::q("SELECT team_id, COUNT(*) n FROM tasks WHERE status='needs_you' GROUP BY team_id", []);
    let many = ai::all_accounts().len() > 1;
    let team = |t: &&Row| {
        let acct = if many { ai::for_team(t) } else { None };
        h!(
            r#"<a class="navlink plain{}" href="/team/{}">{}<span class="trunc grow">{}</span><span class="row nw g6 no-shrink">{}{}</span></a>"#,
            if here == format!("team{}", t.id()) { " on" } else { "" },
            t.id(),
            run_dot(t.on("running")),
            t.s("name"),
            each(acct, |a| h!(r#"<span class="muted t12" title="{}">{}</span>"#, a.s("name"), a.s("name").split(" · ").next().unwrap_or(""))),
            match waits.iter().find(|w| w.i("team_id") == t.id()) {
                Some(w) => h!(r#"<span class="warn t13" title="Tasks that need you">{} waiting</span>"#, w.i("n")),
                None => when(!t.on("running"), || h!(r#"<span class="muted t13">Paused</span>"#)),
            }
        )
    };
    let loose: Vec<&Row> = shown.iter().filter(|t| t.i("group_id") == 0).collect();
    let hidden = db::num("SELECT COUNT(*) FROM teams WHERE hidden=1 AND solo=0", []);
    h!(
        r#"{}{}{}"#,
        when(!loose.is_empty(), || h!(r#"<div class="eyebrow" style="padding:0 10px 4px">Teams</div>{}"#, each(&loose, team))),
        each(db::q("SELECT id, name FROM groups ORDER BY name", []), |g| {
            let mine: Vec<&Row> = shown.iter().filter(|t| t.i("group_id") == g.id()).collect();
            h!(
                r#"<a class="row nw plain" style="padding:12px 10px 4px" href="/group/{}" title="Open the group"><span class="eyebrow trunc">{}</span>{}</a>{}{}"#,
                g.id(),
                g.s("name"),
                icon("chevron_right", 14, "var(--mut)"),
                each(&mine, team),
                when(mine.is_empty(), || h!(r#"<div class="muted t12" style="padding:0 12px">No teams yet</div>"#))
            )
        }),
        when(hidden > 0, || h!(r#"<a class="muted t12 plain" style="display:block;padding:8px 12px" href="/teams">{} hidden · All teams</a>"#, hidden))
    )
}

pub fn left(r: &Form) -> Html {
    let here = r.s("here");
    if let Some(t) = here.strip_prefix("team").and_then(|t| t.parse::<i64>().ok()) {
        db::ex("UPDATE creations SET hidden=1 WHERE hidden=0 AND team_id=? AND status='done'", [t]); // you opened the new team: its card is done
    }
    let n = db::num("SELECT COUNT(*) FROM tasks WHERE status='needs_you'", []);
    let link = |ic: &str, label: &str, href: &str, key: &str| {
        let badge = when(label == "Needs you" && n > 0, || h!(r#"<span class="warn ml sb">{}</span>"#, n));
        let on = Html(if !key.is_empty() && key == here { r#" on" aria-current="page"#.into() } else { String::new() });
        h!(r#"<a class="navlink plain{}" href="{}">{}<span>{}</span>{}</a>"#, on, href, icon(ic, 18, ""), label, badge)
    };
    let now: Vec<i64> = engine::live_all().iter().map(|(_, i)| i.tokens).collect();
    let live_n: i64 = now.iter().sum();
    let today = live_n + db::num("SELECT COALESCE(SUM(tokens),0) FROM usage WHERE ts>?", [crate::util::now() - 86400.0]);
    h!(
        r#"<a class="row nw plain" style="padding:0 8px" href="/">{}<span class="b t15">Agent Team Studio</span></a>
<div>{}{}</div>{}{}<div class="sp"></div><div class="col hr" style="padding-top:12px">{}<div class="row nw" style="justify-content:space-between">{}{}{}</div></div>"#,
        icon("hub", 24, "var(--run)"),
        btn("New team", "add").cls("w100").go("/create"),
        live("side-new", new_teams()),
        live(
            "side-nav",
            h!(
                r#"<div class="col g2">{}{}{}{}{}{}{}</div>"#,
                link("home", "Home", "/", "home"),
                link("notifications", "Needs you", "/waiting", "waiting"),
                link("person", "Solo tasks", "/solo", "solo"),
                link("view_list", "All teams", "/teams", "teams"),
                link("event_repeat", "Schedules", "/schedules", "schedules"),
                link("local_library", "Skill library", "/library", "library"),
                link("settings", "Studio settings", "/settings", "settings")
            )
        ),
        live("side-teams", teams(here)),
        live(
            "side-tokens",
            h!(
                r#"<div class="col g0" style="padding:0 10px"><div class="row"><span class="muted sp">Tokens today</span><span class="num sb">{}</span></div>{}</div>"#,
                fmt(today),
                when(!now.is_empty(), || h!(r#"<div class="muted t13 num">{} in {} running now</div>"#, fmt(live_n), now.len()))
            )
        ),
        btn("A−", "").cls("flat round").tip("Smaller text").post("/do/zoom/down"),
        btn("A+", "").cls("flat round").tip("Larger text").post("/do/zoom/up"),
        ibtn("view_sidebar", "All open tasks").js("right")
    )
}

pub fn right(r: &Form) -> Html {
    let like = format!("%{}%", r.s("q"));
    let rows = db::q(
        "SELECT t.id, t.title, t.status, t.owner, m.name team FROM tasks t JOIN teams m ON m.id=t.team_id WHERE t.status IN ('needs_you','running','review','todo') \
         AND (t.title LIKE ? OR m.name LIKE ?) ORDER BY CASE t.status WHEN 'needs_you' THEN 0 WHEN 'running' THEN 1 WHEN 'review' THEN 2 ELSE 3 END, t.id DESC LIMIT 40",
        [&like, &like],
    );
    h!(
        r#"<div class="b">All open tasks</div><div style="margin:8px 0">{}</div>{}"#,
        input("q", "", r.s("q")).ph("Search all teams…").a("aria-label", "Search all teams").q("q"),
        live(
            "open-tasks",
            h!(
                r#"<div class="col">{}{}</div>"#,
                when(rows.is_empty(), || h!(r#"<div class="muted t14">No open tasks</div>"#)),
                each(&rows, |x| h!(
                    r#"<a class="tcard plain" href="/task/{}"><span class="row nw">{}<span class="muted t11">{}</span></span><span class="title">{}</span></a>"#,
                    x.id(),
                    dot(color(x.s("status"))),
                    x.s("team"),
                    x.s("title")
                ))
            )
        )
    )
}

/// What needs you now; the page shows a note for each new one.
pub fn needs() -> Value {
    yours_now()
        .iter()
        .map(|x| json!({"id": x.id(), "team": x.s("team"), "title": head(x.s("title"), 90), "reason": head(x.s("reason"), 140), "limit": x.s("reason").starts_with(ai::LIMIT_ASK)}))
        .collect()
}
