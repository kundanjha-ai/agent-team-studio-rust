//! Solo tasks: their page and the window that makes or changes one. Logic: solo.rs.
use super::{Do, Form, Reply, common::*, dialog, html::*, library, live, page as page_, tasks, there};
use crate::{
    alts, clone, db,
    db::{NewTask, Row},
    solo,
    util::*,
    work,
};

pub fn new_button() -> W {
    btn("Solo task", "person").dlg("/dlg/solo/new").tip("One agent does a small job alone. No team needed")
}

fn list() -> Html {
    let Some(t) = solo::home() else {
        return h!(r#"<div class="panel p16 tx2">No solo tasks yet. Give one agent a small job, for example an email, a summary or a small fix.</div>"#);
    };
    let rows = db::q(
        "SELECT * FROM tasks WHERE team_id=? AND status!='cancelled' ORDER BY CASE status WHEN 'needs_you' THEN 0 WHEN 'stopped' THEN 1 \
         WHEN 'done' THEN 2 WHEN 'approved' THEN 4 ELSE 3 END, id DESC LIMIT 200",
        [t.id()],
    );
    h!(
        r#"{}{}<div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(280px,1fr));gap:12px">{}</div>"#,
        when(!t.on("running"), || {
            let why = work::over_budget(&t);
            h!(
                r#"<div class="panel p16 row g12" style="background:var(--askbg)"><span class="sp">Solo tasks are paused{}</span>{}</div>"#,
                if why.is_empty() { ".".to_string() } else { format!(": {why}.") },
                btn("Start", "play_arrow").post(format!("/do/team/{}/run/1", t.id()))
            )
        }),
        when(rows.is_empty(), || h!(r#"<div class="muted">No solo tasks now.</div>"#)),
        each(&rows, |x| h!(r#"<div data-item>{}</div>"#, tasks::card(t.id(), x, t.s("review_flow"))))
    )
}

pub fn page() -> Res<Reply> {
    page_(
        "Solo tasks",
        "solo",
        3,
        h!(
            r#"<div class="row g12 low"><div class="sp" style="min-width:280px"><h1>Solo tasks</h1><p class="tx2 mt8">One agent works alone, and you check the result. For bigger work, or work that needs a second check, use a team.</p></div>{}{}</div>{}{}"#,
            find("Search solo tasks"),
            new_button(),
            live("solo", h!(r#"<div class="col g12">{}</div>"#, list())),
            no_match()
        ),
    )
}

/// The library skills that passed the check, to choose from.
fn skill_box(x: &Row) -> Html {
    let have: Vec<(String, String)> = alts::drafts(alts::LIB, alts::NEW)
        .into_iter()
        .filter(|d| alts::usable(&d.id).is_ok())
        .map(|d| (d.id.clone(), format!("{} · {}", d.name, head(&library::about(&d), 70))))
        .collect();
    h!(
        r#"<div class="col g4">{}<div class="muted t12">{} <a href="/library">Open the Skill library</a></div></div>"#,
        when(!have.is_empty(), || multi("skills", &format!("Skills (optional, up to {})", solo::MAX_SKILLS), &have, &x.list("skills")).into_html()),
        if have.is_empty() {
            "Skills (optional): your library has no checked skill yet. Add one there first, then it shows here."
        } else {
            "Used for this task only. Each one uses more tokens, so choose only what the job needs."
        }
    )
}

/// The chosen skills as JSON for tasks.skills; each must have passed the check.
fn good_skills(r: &Form) -> Res<String> {
    let ids = r.all("skills");
    if ids.len() > solo::MAX_SKILLS {
        return Err(format!("Choose up to {} skills.", solo::MAX_SKILLS));
    }
    ids.iter().try_for_each(|id| alts::usable(id).map(drop))?;
    Ok(if ids.is_empty() { String::new() } else { serde_json::json!(ids).to_string() })
}

/// None = a new task.
pub fn edit(x: Option<&Row>) -> Res<Reply> {
    let none = Row::default();
    let (new, x) = (x.is_none(), x.unwrap_or(&none));
    dialog(
        640,
        0,
        h!(
            r#"<h2>{}</h2><div class="muted t13">One agent does it alone. Nobody else checks it, so look at the result yourself. It still asks you before risky steps.</div>{}{}{}{}{}{}<div class="row right">{}{}</div>"#,
            if new { "New solo task".to_string() } else { format!("Edit solo task #{}", x.id()) },
            input("title", "What should be done", x.s("title")).ph("e.g. Write a polite reply to a late delivery").a("autofocus", ""),
            area("description", "Details (optional)", x.s("description")).ph("Facts, examples, tone or format"),
            pics("solo"),
            h!(
                "{}{}{}",
                skill_box(x),
                folder_box("Folder to work in (optional)", x.s("workdir"), "the Studio's solo folder"),
                more_sources(x, solo::home().map_or(0, |t| t.id()), true)
            ),
            small(
                "It may change files in this folder, and in a source that is not read only. A Git project gets a separate copy, and your folder changes only when you merge."
            ),
            when(new && !solo::trusted(), || check(
                "trust",
                "Trust the Studio's solo folder in Claude Code, so its permission rules work and it can start",
                true
            )
            .into_html()),
            btn("Cancel", "").flat().js("close"),
            btn(if new { "Start" } else { "Save" }, "").post(format!("/do/solo/save/{}", x.id()))
        ),
    )
}

pub fn dlg(p: &[&str]) -> Res<Reply> {
    if p == ["new"] { edit(None) } else { Err(super::NONE.into()) }
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let ["save", id] = p else { return Err(super::NONE.into()) };
    let (title, folder, more, text) = (r.s("title"), good_folder(r)?, good_sources(r)?, take(r, "description"));
    if title.is_empty() {
        return Err("Write what should be done first.".into());
    }
    let skills = good_skills(r)?;
    if *id == "0" {
        let id = solo::add(
            NewTask { title, description: &text, workdir: &folder, about: r.s("about"), sources: &more, skills: &skills, ..Default::default() },
            r.on("trust"),
        )?;
        return Ok(Do::new().close().go(format!("/task/{id}")));
    }
    let x = there("tasks", super::id(id))?;
    if !solo::is(x.i("team_id")) {
        return Err(super::NONE.into());
    }
    clone::change_sources(x.id(), &more)?;
    db::set_task(x.id(), &[("title", title), ("description", &text), ("workdir", &folder), ("about", r.s("about")), ("skills", &skills)]);
    if x.s("status") == "needs_you" && x.s("reason").starts_with(solo::SKILL_ASK) {
        db::set_task(x.id(), &[("status", "todo"), ("reason", "")]);
    }
    Ok(Do::new().close().ok("Saved"))
}
