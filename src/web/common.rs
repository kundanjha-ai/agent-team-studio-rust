//! Small pieces every screen uses: colours, avatars, badges, pictures, the folder box and the Git bar.
use super::{Do, Form, Reply, dialog_with, html::*, live};
use crate::{auto, clone, db, db::Row, engine, images, util::*, work};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

pub const COLS: [(&str, &str); 7] = [
    ("todo", "To do"),
    ("running", "In progress"),
    ("review", "Review"),
    ("needs_you", "Needs you"),
    ("done", "Done"),
    ("stopped", "Stopped"),
    ("approved", "Approved"),
];

/// The columns you can move a task to yourself.
pub fn moves(x: &Row) -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    COLS.iter().filter(|(k, _)| *k != x.s("status") && crate::work::can_move(x, k).is_ok())
}

/// A status' colour.
pub fn color(status: &str) -> &'static str {
    match status {
        "running" => "var(--run)",
        "review" => "var(--pnk)",
        "needs_you" => "var(--ask)",
        "done" => "var(--ok)",
        "approved" => "var(--ok)",
        "stopped" => "var(--bad)",
        "cancelled" => "var(--faint)",
        _ => "var(--mut)",
    }
}

/// The same colour as a class, for a .tint tile.
pub fn tint(status: &str) -> &'static str {
    color(status).trim_start_matches("var(--").trim_end_matches(')')
}

const HUES: [&str; 5] = ["vio", "cyn", "pnk", "ok", "run"]; // not amber or red: those always ask for attention

/// A team keeps its own colour everywhere.
pub fn team_hue(id: i64) -> &'static str {
    HUES[id.rem_euclid(5) as usize]
}

/// A team's first letter in its colour.
pub fn team_mark(id: i64, name: &str, size: i64) -> Html {
    face(team_hue(id), size, "", &name.chars().take(1).collect::<String>().to_uppercase())
}

pub fn plain(status: &str) -> String {
    status.replace('_', " ")
}

pub fn prio(p: &str) -> (&'static str, &'static str) {
    match p {
        "highest" => ("keyboard_double_arrow_up", "var(--bad)"),
        "high" => ("keyboard_arrow_up", "var(--ink)"),
        "low" => ("keyboard_arrow_down", "var(--ink2)"),
        "lowest" => ("keyboard_double_arrow_down", "var(--ink2)"),
        _ => ("drag_handle", "var(--mut)"),
    }
}

/// How far a request is: background and text colour of its label.
pub fn rollup_tag(label: &str) -> Html {
    let (bg, fg) = match label {
        "Stopped" => ("var(--badbg)", "var(--bad)"),
        "Needs you" => ("var(--askbg)", "var(--ask)"),
        "Done" => ("var(--okbg)", "var(--ok)"),
        "In progress" => ("var(--runbg)", "var(--run)"),
        "Lead is planning" => ("var(--cynbg)", "var(--cyn)"),
        _ => ("var(--hover)", "var(--ink2)"),
    };
    tag(label, bg, fg)
}

pub fn initials(name: &str) -> String {
    if name == "lead" {
        return "LD".into();
    }
    let w: Vec<char> = name.split(['-', '_', ' ']).rfind(|p| !p.is_empty()).unwrap_or(name).chars().collect();
    let next = w.iter().skip(1).find(|c| !"aeiou".contains(c.to_ascii_lowercase())).or(w.get(1));
    w.first().into_iter().chain(next).collect::<String>().to_uppercase()
}

/// Letters in a coloured square, with a small dot if someone works.
pub fn face(hue: &str, size: i64, dot: &str, letters: &str) -> Html {
    h!(
        r#"<div class="av tint {}" aria-hidden="true" style="width:{}px;height:{}px;font-size:{}px">{}{}</div>"#,
        hue,
        size,
        size,
        (size / 3).max(10),
        letters,
        when(!dot.is_empty(), || h!(
            r#"<span style="position:absolute;right:-2px;bottom:-2px;width:10px;height:10px;border-radius:50%;border:2px solid var(--card);background:{}"></span>"#,
            dot
        ))
    )
}

/// An agent keeps its own colour too, picked from its name.
pub fn avatar(name: &str, size: i64, dot: &str, shown: &str) -> Html {
    let hue = if name == "anyone" { "mut" } else { HUES[name.bytes().map(usize::from).sum::<usize>() % 5] };
    face(hue, size, dot, &initials(if shown.is_empty() { name } else { shown }))
}

/// A team's dot: full = running, a ring = paused.
pub fn run_dot(on: bool) -> Html {
    if on { dot("var(--ok)") } else { Html(r#"<span class="dot off"></span>"#.into()) }
}

/// A square with an icon in it.
pub fn badge_icon(name: &str, size: i64, bg: &str, fg: &str) -> Html {
    h!(
        r#"<div class="av" style="width:{}px;height:{}px;border-radius:{}px;background:{};color:{}">{}</div>"#,
        size,
        size,
        size / 4,
        bg,
        fg,
        icon(name, size * 11 / 20, "")
    )
}

/// Waiting items that are really yours: not ones auto-approval is about to decide.
pub fn yours_now() -> Vec<Row> {
    let sql = "SELECT t.id, t.title, t.reason, t.pending_allow, t.auto_n, m.name team, m.auto_approve lvl FROM tasks t JOIN teams m ON m.id=t.team_id \
               WHERE t.status='needs_you' ORDER BY t.id";
    db::q(sql, []).into_iter().filter(|x| !auto::lead_takes(x, x.i("lvl"))).collect()
}

/// A 'needs you' item has saved suggested answers or a recommendation (for the list tag).
pub fn has_hints(x: &Row) -> bool {
    x.s("status") == "needs_you"
        && auto::suggestions(x).is_some_and(|s| {
            ["answers", "explain", "recommend"].iter().any(|k| s[k].as_array().is_some_and(|a| !a.is_empty()) || s[k].as_str().is_some_and(|t| !t.is_empty()))
        })
}

/// Pick a group, or type a new name to make one. db::group_id turns the value into an id.
pub fn group_picker(value: i64) -> W {
    let g: Vec<(String, String)> = db::q("SELECT * FROM groups ORDER BY name", []).iter().map(|r| (r.s("name").into(), r.s("name").into())).collect();
    let now = db::one("SELECT name FROM groups WHERE id=?", [value]).map_or(String::new(), |r| r.s("name").into());
    combo("group", "Group", &g, &now).ph("(no group)").hint("Pick one, or type a new group name. Empty = no group")
}

/// 28 Dec, 11:52 (with the year when it is not this year).
pub fn date_time(ts: f64) -> String {
    stamp_at(ts, if stamp_at(ts, "%Y") == stamp("%Y") { "%-d %b, %H:%M" } else { "%-d %b %Y, %H:%M" })
}

pub fn ago(ts: f64) -> String {
    let d = (now() - ts) as i64;
    match d {
        _ if ts == 0.0 => String::new(),
        ..60 => "now".into(),
        60..3600 => format!("{}m", d / 60),
        3600..86400 => format!("{}h", d / 3600),
        _ => format!("{}d", d / 86400),
    }
}

/// Context fill of one run: how full the agent's working memory is. Past ~80% Claude compacts or loses detail.
pub fn ctx_bar(ctx: i64, window: i64) -> Html {
    let pct = if ctx > 0 { (100 * ctx / window.max(1)).min(100) } else { 0 };
    let c = if pct < 60 {
        "var(--ink2)"
    } else if pct < 85 {
        "var(--ask)"
    } else {
        "var(--bad)"
    };
    let text = if ctx > 0 { format!("{} of {} · {pct}%", fmt(ctx), fmt(window)) } else { "starting…".into() };
    h!(
        r#"<div class="col g4"><div class="row nw"><span class="eyebrow sp">Context</span><span class="mono muted t11">{}</span></div><div class="row">{}</div></div>"#,
        text,
        bar(pct, 6, c)
    )
}

/// The one status badge every task chip uses: working 3m / in review / needs you / paused.
pub fn status_badge(x: &Row) -> Html {
    let paused = work::is_paused(x);
    let (text, bg, fg, pulse) = match x.s("status") {
        "running" => {
            let t = engine::info(&x.id().to_string()).map_or("working".into(), |i| format!("working {}m", (now() - i.since) as i64 / 60));
            (t, "var(--runbg)", "var(--run)", true)
        }
        "review" => ("in review".into(), "var(--pnkbg)", "var(--pnk)", true),
        "needs_you" => ("needs you".into(), "var(--askbg)", "var(--ask)", false),
        _ if paused => ("paused".to_string(), "var(--hover)", "var(--ink2)", false),
        "stopped" => ("not finished".into(), "var(--badbg)", "var(--bad)", false),
        "approved" => ("approved".into(), "var(--okbg)", "var(--ok)", false),
        _ => return Html::default(),
    };
    h!(r#"<span class="lbadge no-shrink {}" style="background:{};color:{}">{}</span>"#, if pulse { "pulse" } else { "" }, bg, fg, text)
}

/// Indented rows: the tasks made from a request, with who has each and its status.
pub fn family_rows(tid: i64, fam: &[(usize, Row)]) -> Html {
    each(fam, |(depth, k)| {
        let who = if k.s("owner").is_empty() { "anyone".to_string() } else { db::display(tid, k.s("owner")) };
        h!(
            r#"<div class="row nw hov link" style="padding:7px 8px 7px {}px;border-radius:8px" data-go="/task/{}">{}{}<span class="mono muted t11">#{}</span><span class="grow trunc t13">{}</span>{}{}<span class="tx2 t12 trunc" style="width:90px">{}</span><span class="muted t11" style="width:70px">{}</span></div>"#,
            8 + 22 * depth,
            k.id(),
            when(*depth > 0, || h!(r#"<span class="muted">↳</span>"#)),
            dot(color(k.s("status"))),
            k.id(),
            title_of(k),
            when(k.s("origin").starts_with("teammate:"), || tag("teammate question", "var(--hover)", "var(--ink2)")),
            avatar(if k.s("owner").is_empty() { "anyone" } else { k.s("owner") }, 22, "", if k.s("owner").is_empty() { "?" } else { &who }),
            who,
            plain(k.s("status"))
        )
    })
}

pub fn title_of(x: &Row) -> &str {
    if x.s("title").is_empty() { "(no title)" } else { x.s("title") }
}

pub fn origin_label(x: &Row) -> String {
    let o = x.s("origin");
    match () {
        _ if !x.s("jira_key").is_empty() => x.s("jira_key").into(),
        _ if o.starts_with("chat:") => "from chat".into(),
        _ if o.starts_with("action item from meeting") => "from a meeting".into(),
        _ if x.s("kind") == "project" => "project".into(),
        _ => "your task".into(),
    }
}

pub const PERIODS: [&str; 4] = ["Today", "This week", "Last 30 days", "All"];

pub fn since(period: &str) -> f64 {
    use chrono::Datelike;
    match period {
        "Today" => midnight(),
        "This week" => midnight() - chrono::Local::now().weekday().num_days_from_monday() as f64 * 86400.0,
        "Last 30 days" => now() - 30.0 * 86400.0,
        _ => 0.0,
    }
}

/// Tokens of these tasks; they count up while the tasks run.
pub fn token_label(ids: &[i64], running: bool) -> Html {
    let live = work::live(ids);
    let n = work::used(ids) + live;
    when(n > 0 || running, || {
        h!(
            r#"<span class="mono no-shrink t11" style="color:{}" title="Claude tokens used by this task: work, planning and reviews">{} tokens</span>"#,
            if live > 0 { "var(--run)" } else { "var(--mut)" },
            fmt(n)
        )
    })
}

/// A row of buttons of which one is on. Each option: value, label.
pub fn seg(key: &str, opts: &[(&str, &str)], on: &str) -> Html {
    h!(
        r#"<div class="seg" role="group">{}</div>"#,
        each(opts, |(v, l)| btn(l, "")
            .cls(if *v == on { "on" } else { "" })
            .a("aria-pressed", &(*v == on).to_string())
            .q(format!("{key}={}", quote(v, "")))
            .into_html())
    )
}

/// The same inside a form.
pub fn seg_field(name: &str, opts: &[(&str, &str)], on: &str) -> Html {
    h!(
        r#"<div class="seg">{}</div>"#,
        each(opts, |(v, l)| h!(
            r#"<label><input type="radio" name="{}" value="{}"{}>{}</label>"#,
            name,
            v,
            Html(if *v == on { " checked" } else { "" }.into()),
            l
        ))
    )
}

pub fn radios<A: AsRef<str>, B: AsRef<str>>(name: &str, opts: &[(A, B)], on: &str) -> Html {
    each(opts, |(v, l)| {
        h!(
            r#"<label class="check"><input type="radio" name="{}" value="{}"{}><span>{}</span></label>"#,
            name,
            v.as_ref(),
            Html(if v.as_ref() == on { " checked" } else { "" }.into()),
            l.as_ref()
        )
    })
}

/// A line in a menu.
pub fn item(label: &str, ic: &str) -> W {
    btn(label, ic).cls("item small")
}

pub fn head_row(title: &str) -> Html {
    h!(r#"<div class="row nw"><h2 class="sp">{}</h2>{}</div>"#, title, ibtn("close", "Close").js("close"))
}

pub fn foot(x: Html) -> Html {
    h!(r#"<div class="row right foot">{}</div>"#, x)
}

pub fn small(text: &str) -> Html {
    h!(r#"<div class="muted t12">{}</div>"#, text)
}

pub fn eyebrow(text: &str) -> Html {
    h!(r#"<div class="eyebrow">{}</div>"#, text)
}

pub fn running_pill(on: bool) -> Html {
    let (bg, fg, d, t) = if on { ("var(--hover)", "var(--ink)", "var(--run)", "Running") } else { ("var(--hover)", "var(--ink2)", "var(--mut)", "Paused") };
    h!(
        r#"<span class="pill no-shrink" style="background:{};color:{}"><span class="dot" style="width:6px;height:6px;background:{}"></span>{}</span>"#,
        bg,
        fg,
        d,
        t
    )
}

// ----- pictures for a text box: paste into it (Ctrl+V) or pick files -----

/// `sub`: the uploads folder: a team's id or "studio".
pub fn pics_button(sub: &str, compact: bool) -> Html {
    let b = if compact {
        ibtn("add_photo_alternate", "Add image (or paste it with Ctrl+V)")
    } else {
        btn("Add image", "add_photo_alternate").cls("flat dim small")
    };
    b.a("data-pics", sub).js("pics").into_html()
}

pub fn pics(sub: &str) -> Html {
    h!(
        r#"<div class="row g12">{}<span class="muted t11">or paste it in the text box with Ctrl+V</span></div><div class="shots"></div>"#,
        pics_button(sub, false)
    )
}

/// The text of a box with the pictures added to it.
pub fn take(r: &Form, name: &str) -> String {
    images::attach(r.s(name), &r.all("pic"))
}

pub fn upload(sub: &str, name: &str, body: &[u8]) -> Res<Value> {
    let p = images::new_path(sub, name)
        .filter(|_| !body.is_empty() && body.len() <= images::MAX_BYTES)
        .ok_or("Only PNG, JPG, GIF or WebP pictures up to 20 MB.")?;
    write(&p, body)?;
    Ok(json!({"path": p.to_string_lossy(), "url": format!("/uploads/{sub}/{}", name_of(&p))}))
}

pub fn unpic(r: &Form) -> Do {
    for p in images::found(&format!("[Image: {}]", r.s("pic"))) {
        let _ = std::fs::remove_file(p);
    }
    Do::new()
}

/// Opens a file, folder or web address with the system's own program.
pub fn open_path(what: &str) {
    if cfg!(test) {
        return;
    }
    let mut c = if cfg!(windows) {
        let mut c = cmd("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        cmd(if cfg!(target_os = "macos") { "open" } else { "xdg-open" })
    };
    let _ = c.arg(what).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}

// ----- the source code folder box: Browse, Clone from Git, and its Git bar -----

pub fn pick_folder(title: &str, start: &Path) -> Option<PathBuf> {
    let _ = std::fs::create_dir_all(start);
    if cfg!(test) {
        return None;
    }
    if cfg!(target_os = "macos") {
        // rfd's box works there only from the main thread of a windowed program
        let mut c = cmd("osascript");
        let ask = "return POSIX path of (choose folder with prompt (item 1 of a) default location (POSIX file (item 2 of a)))";
        c.args(["-e", "on run a", "-e", "activate", "-e", ask, "-e", "end run", title]).arg(start);
        let got = capture(c, 600).ok().filter(|d| d.code == 0)?.out;
        return Some(PathBuf::from(got.trim_end_matches('\n'))).filter(|p| p.is_dir());
    }
    rfd::FileDialog::new().set_title(title).set_directory(start).pick_folder()
}

pub fn folder_buttons(name: &str) -> Html {
    h!(
        "{}{}",
        btn("Browse…", "folder_open").flat().post(format!("/do/folder/{name}")),
        btn("Clone from Git link", "cloud_download").flat().dlg(format!("/dlg/folder?to={name}"))
    )
}

/// The box, its buttons and the Git bar, named "workdir".
pub fn folder_field(label: &str, value: &str) -> Html {
    folder_box(label, value, "the team folder")
}

/// `home`: where the work happens when the box is empty.
pub fn folder_box(label: &str, value: &str, home: &str) -> Html {
    let example = if cfg!(windows) {
        r"E:\projects\my_firmware"
    } else if cfg!(target_os = "macos") {
        "/Users/me/projects/my_firmware"
    } else {
        "/home/me/projects/my_firmware"
    };
    h!(
        r#"<div class="row low">{}{}</div>{}"#,
        input("workdir", label, value).cls("grow").sty("min-width:220px").ph(&format!("Empty = {home}. e.g. {example}")),
        folder_buttons("workdir"),
        git_slot()
    )
}

/// Under the folder box: more source folders, each with a comment. `x`: the task being edited (empty = a new one);
/// `team`: whose last request "Same as last time" copies; `ro`: a new source starts as read only.
pub fn more_sources(x: &Row, team: i64, ro: bool) -> Html {
    let have = x.json("sources").as_array().cloned().unwrap_or_default();
    let hidden = |on: bool| Html(if on { " hidden" } else { "" }.into());
    h!(
        r#"<div class="col g8"><div data-more="about"{}>{}</div>{}<div class="row">{}{}<span class="muted t12 sp">For work that needs a second code, e.g. the other board</span></div></div>"#,
        hidden(have.is_empty()),
        input("about", "What is the folder above?", x.s("about")).ph("e.g. main board: Wi-Fi and updates, talks to the sensor board"),
        each(1..=clone::MORE, |n| {
            let s = have.get(n - 1);
            let text = |k: &str| s.and_then(|s| s[k].as_str()).unwrap_or("").to_string();
            h!(
                r#"<div class="col g8" data-more="{}" style="border:1px solid var(--line);border-radius:8px;padding:10px 12px"{}><div class="row low">{}{}</div>{}<div class="row">{}<span class="sp"></span>{}</div></div>"#,
                n,
                hidden(s.is_none()),
                input(&format!("src{n}"), &format!("Source {}: folder", n + 1), &text("folder")).cls("grow").sty("min-width:220px"),
                folder_buttons(&format!("src{n}")),
                input(&format!("src_about{n}"), "What is it?", &text("about")).ph("e.g. sensor board: reads the sensors"),
                check(&format!("src_ro{n}"), "Read only: use it to understand, don't change it", s.map_or(ro, |s| s["ro"] == true)),
                btn("Remove", "close").cls("flat small").js("less")
            )
        }),
        btn("Add source", "add").cls("outline small").js("more").off(have.len() == clone::MORE),
        when(x.id() == 0 && last_sources(team).is_some(), || btn("Same as last time", "history")
            .cls("flat small")
            .post(format!("/do/sources/last?team={team}"))
            .into_html())
    )
}

fn last_sources(team: i64) -> Option<Row> {
    db::one("SELECT * FROM tasks WHERE team_id=? AND (sources!='' OR skills!='') ORDER BY id DESC LIMIT 1", [team])
}

/// The sources typed in a form, as JSON for tasks.sources ('' = none).
pub fn good_sources(r: &Form) -> Res<String> {
    let mut seen: Vec<PathBuf> = Some(r.path("workdir")).filter(|f| !f.is_empty()).map(resolve).into_iter().collect();
    let mut all = vec![];
    for n in 1..=clone::MORE {
        let (f, about) = (r.path(&format!("src{n}")), r.s(&format!("src_about{n}")));
        if f.is_empty() && about.is_empty() {
            continue;
        }
        if f.is_empty() || !Path::new(&f).is_dir() {
            return Err(if f.is_empty() { format!("Choose the folder of source {}, or remove it.", n + 1) } else { format!("Folder not found: {f}") });
        }
        if about.is_empty() {
            return Err(format!("Write what source {} is, so the agent knows which code is which.", n + 1));
        }
        if seen.contains(&resolve(&f)) {
            return Err(format!("This folder is in the list twice: {f}"));
        }
        seen.push(resolve(&f));
        all.push(json!({"folder": f, "about": about, "ro": r.on(&format!("src_ro{n}"))}));
    }
    Ok(if all.is_empty() { String::new() } else { Value::from(all).to_string() })
}

/// Under a folder box: if the folder is a Git project, its branches, last commit and Get latest.
pub fn git_slot() -> Html {
    Html(r#"<div data-echo="/part/git" data-on="workdir"></div>"#.into())
}

/// Checks a folder typed in a form. "" is fine: the team folder.
pub fn good_folder(r: &Form) -> Res<String> {
    let f = r.path("workdir");
    if f.is_empty() || Path::new(&f).is_dir() { Ok(f) } else { Err(format!("Folder not found: {f}")) }
}

pub fn git_bar(r: &Form) -> Html {
    if r.has("link") {
        // the clone window: say what the link is
        let Ok((url, _)) = clone::read_link(r.s("link")) else { return Html::default() };
        let (name, help) = clone::host_of(&url);
        let text = if name.is_empty() { help.to_string() } else { format!("{} on {help}", clone::project_name(&url)) };
        return h!(r#"<div class="row nw top">{}<div class="t12 tx2 any">{}</div></div>"#, icon("cloud_done", 18, "var(--ink2)"), text);
    }
    let f = r.path("workdir");
    if f.is_empty() {
        return Html::default();
    }
    let Some(s) = clone::state(&f) else { return Html::default() };
    let mut opts = same(&s.branches);
    if !s.branches.contains(&s.current) {
        opts.insert(0, (s.current.clone(), if s.current.is_empty() { "(no branch)".into() } else { s.current.clone() }));
    }
    let n = |k: i64, text: &str| if k > 0 { Some(format!("{k} {text}")) } else { None };
    let warn: Vec<String> = [n(s.changed as i64, "changed file(s) not committed"), n(s.ahead, "commit(s) not pushed"), n(s.behind, "new commit(s) to get")]
        .into_iter()
        .flatten()
        .collect();
    h!(
        r#"<div class="col g4"><div class="row nw low">{}{}</div>{}{}</div>"#,
        select("branch", &format!("Branch ({})", s.branches.len()), &opts, &s.current).cls("grow").change("/do/git/switch"),
        btn("Get latest", "sync")
            .flat()
            .post("/do/git/latest")
            .tip("Downloads new commits and branches. Never merges or pushes. If a Git sign-in window opens, sign in there."),
        each(&s.last, |[who, when, what]| h!(r#"<div class="t12 muted any">Last commit: {} · {}, {}</div>"#, head(what, 90), who, when)),
        when(!warn.is_empty(), || h!(r#"<div class="t12 warn">{}</div>"#, warn.join(" · ")))
    )
}

#[derive(Clone, Default)]
struct Copying {
    job: Arc<clone::Job>,
    done: Option<Res<(PathBuf, Vec<String>)>>,
}
// ponytail: one clone at a time in the whole Studio
static COPY: LazyLock<Mutex<Option<Copying>>> = LazyLock::new(Default::default);

/// Copy a Git project to this PC, then put its folder in the box named `to`.
pub fn folder_dlg(r: &Form) -> Res<Reply> {
    let to = r.or("to", "workdir");
    let now = lock(&COPY).clone();
    let last = db::one("SELECT workdir FROM tasks WHERE workdir!='' ORDER BY id DESC LIMIT 1", []);
    let into = Some(r.path("into"))
        .filter(|s| !s.is_empty())
        .or(Some(db::setting("clone_into")))
        .filter(|s| !s.is_empty())
        .or_else(|| Some(Path::new(last?.s("workdir")).parent()?.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let body = match now {
        Some(Copying { done: Some(Ok((folder, notes))), .. }) => h!(
            r#"<div class="row nw">{}<h2>{} is on this PC</h2></div><div class="mono t12 tx2 any">{}</div><div class="t14">Choose the branch your team should work on:</div>
<input type="hidden" name="workdir" value="{}">{}{}<div class="row right">{}</div>"#,
            icon("check_circle", 26, "var(--ok)"),
            name_of(&folder),
            folder.to_string_lossy().into_owned(),
            folder.to_string_lossy().into_owned(),
            git_slot(),
            each(&notes, |n| h!(r#"<div class="t14 warn">{}</div>"#, n)),
            btn("Done", "check").post(format!("/do/clone/done?to={to}"))
        ),
        c => {
            let busy = c.as_ref().is_some_and(|c| c.done.is_none());
            h!(
                r#"<h2>Clone from Git link</h2><div class="t14 tx2">Copies the project to this PC and fills in the source code folder. Nothing is sent back to Git, and it uses no tokens.</div>
{}<div data-echo="/part/git" data-on="link"></div><div class="row nw low">{}{}</div>
<div class="t14 tx2">You choose the branch after the download.</div><div class="t12 muted">Git uses the sign-in already saved on this PC, and asks only if there is none. Never put a password or token in the link.</div>
{}{}<div class="row right">{}{}</div>"#,
                input("link", "Git link: GitHub, AWS CodeCommit or another server", r.s("link"))
                    .ph("Paste the clone link or the project's page")
                    .a("autofocus", "")
                    .a("data-enter", "")
                    .off(busy),
                input("into", "Put it in this folder", &into).cls("grow").off(busy),
                btn("Browse…", "folder_open").flat().post("/do/folder/into").off(busy),
                when(busy, || spinner(&c.as_ref().map(|c| lock(&c.job.text).clone()).unwrap_or_default())),
                each(c.as_ref().and_then(|c| c.done.clone()).and_then(Result::err), |e| h!(r#"<div class="t14 warn any">{}</div>"#, e)),
                btn("Cancel", "").flat().post("/do/clone/cancel"),
                btn("Clone", "cloud_download").post(format!("/do/clone/start?to={to}")).a("data-main", "").off(busy)
            )
        }
    };
    dialog_with("data-stay", "1", 610, 1, live("clone", body))
}

pub fn act(what: &str, rest: &[&str], r: &Form) -> Res<Do> {
    match (what, rest) {
        ("folder", [name]) => {
            let title = if *name == "into" { "Choose where to put the project" } else { "Choose a folder" };
            Ok(match pick_folder(title, &db::TEAMS_DIR) {
                Some(p) => Do::new().set(name, &p.to_string_lossy()),
                None => Do::new(),
            })
        }
        ("sources", ["last"]) => {
            let x = last_sources(r.i("team")).ok_or("There is no earlier request to copy from.")?;
            let mut d = Do::new().set("workdir", x.s("workdir")).set("about", x.s("about")).set("skills", &x.list("skills").join(","));
            let have = x.json("sources").as_array().cloned().unwrap_or_default();
            for n in 1..=clone::MORE {
                let text = |k: &str| have.get(n - 1).and_then(|s| s[k].as_str()).unwrap_or("").to_string();
                let ro = have.get(n - 1).is_some_and(|s| s["ro"] == true);
                d = d.set(&format!("src{n}"), &text("folder")).set(&format!("src_about{n}"), &text("about"));
                d = d.set(&format!("src_ro{n}"), if ro { "1" } else { "" });
            }
            Ok(d)
        }
        ("clone", ["start"]) => {
            let (link, into) = (r.s("link").to_string(), r.path("into"));
            clone::target(&clone::read_link(&link)?.0, &into)?; // tell a wrong link or folder at once
            let c = Copying::default();
            {
                let mut now = lock(&COPY);
                if now.as_ref().is_some_and(|c| c.done.is_none()) {
                    return Err("Another project is being cloned. Wait for it.".into());
                }
                *lock(&c.job.text) = "Starting…".into();
                *now = Some(c.clone());
            }
            let again = format!("/dlg/folder?to={}&link={}&into={}", r.or("to", "workdir"), quote(&link, ""), quote(&into, ""));
            std::thread::spawn(move || {
                let got = guarded(|| clone::clone(&link, &into, "", &c.job)).and_then(|x| x);
                if let Ok((folder, _)) = &got {
                    db::set_setting("clone_into", &folder.parent().unwrap_or(folder).to_string_lossy());
                }
                *lock(&COPY) = Some(Copying { done: Some(got), ..c });
            });
            Ok(Do::new().open(again))
        }
        ("clone", ["cancel"]) => {
            let mut now = lock(&COPY);
            if let Some(c) = now.as_ref().filter(|c| c.done.is_none()) {
                c.job.stop();
                return Ok(Do::new());
            }
            *now = None;
            Ok(Do::new().close())
        }
        ("clone", ["done"]) => {
            *lock(&COPY) = None;
            Ok(Do::new().set_all(r.or("to", "workdir"), r.s("workdir")).close())
        }
        ("git", ["switch"]) => Ok(Do::new().ok(&clone::switch(&r.path("workdir"), r.s("branch"))?)),
        ("git", ["latest"]) => Ok(Do::new().ok(&clone::latest(&r.path("workdir"))?)),
        _ => Err(super::NONE.into()),
    }
}

/// 'Looks stuck' warning for working tasks with no activity for a while, with Open and Restart. 0 = all teams / tasks.
pub fn stuck_banner(tid: i64, id: i64) -> Html {
    let rows: Vec<_> = work::stuck(now()).into_iter().filter(|(t, ..)| (tid == 0 || t.i("team_id") == tid) && (id == 0 || t.id() == id)).collect();
    when(!rows.is_empty(), || {
        h!(
            r#"<div class="panel col" style="padding:12px 16px;background:var(--askbg)"><div class="row nw">{}<span class="sb">{}</span></div>{}<div class="muted t12">A long build or flash shows nothing until it ends: if that was the last step, it may still be working.</div></div>"#,
            icon("hourglass_disabled", 20, "var(--ask)"),
            if id > 0 { "This task looks stuck".to_string() } else { format!("{} task(s) look stuck", rows.len()) },
            each(rows.iter().take(6), |(t, mins, last)| h!(
                r#"<div class="row nw"><div class="col g0 grow">{}<div class="tx2 t12 any">No activity for {} min{}</div></div>{}{}</div>"#,
                when(id == 0, || h!(r#"<div class="t14 sb trunc" title="{}">#{} {}</div>"#, t.s("title"), t.id(), t.s("title"))),
                *mins,
                if last.is_empty() { String::new() } else { format!(" · last: {last}") },
                when(id == 0, || btn("Open", "").flat().go(format!("/task/{}", t.id())).into_html()),
                btn("Restart", "restart_alt").post(format!("/do/task/restart/{}", t.id())).tip("Stops the agent and starts the task again from the beginning")
            ))
        )
    })
}

/// How many tasks a team has in each status.
pub fn counts(tid: i64) -> std::collections::HashMap<String, i64> {
    db::q("SELECT status, COUNT(*) n FROM tasks WHERE team_id=? GROUP BY status", [tid]).iter().map(|r| (r.s("status").to_string(), r.i("n"))).collect()
}
