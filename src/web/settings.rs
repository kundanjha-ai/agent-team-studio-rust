//! Settings for the whole Studio: only what you may really need to change (each team has its own Settings on its page).
use super::{Do, Form, Reply, common::open_path, html::*, live, page as a_page, side};
use crate::{db, jira, util::*};
use std::path::Path;

/// (setting, label, hint, lowest, highest)
const NUMBERS: [(&str, &str, &str, i64, i64); 3] = [
    ("max_parallel", "Agents working at the same time", "More is faster, but uses up your AI plan sooner. From 1 to 6.", 1, 6),
    (
        "run_minutes",
        "Longest time for one agent run, in minutes",
        "An agent that takes longer is stopped, and the task comes back to you. From 5 to 240.",
        5,
        240,
    ),
    ("daily_tokens", "Daily token limit", "At this many tokens in 24 hours, no new task starts until usage drops. 0 means no limit.", 0, i64::MAX),
];

const STARS: [(&str, &str); 6] = [
    ("20000", "20,000 or more (recommended)"),
    ("10000", "10,000 or more"),
    ("5000", "5,000 or more"),
    ("1000", "1,000 or more"),
    ("100", "100 or more"),
    ("0", "Any project"),
];

fn row(label: &str, hint: &str, x: Html) -> Html {
    h!(
        r#"<div class="row nw g16" data-item><div class="col g0 grow"><div class="sb">{}</div><div class="muted t13 any">{}</div></div>{}</div>"#,
        label,
        hint,
        x
    )
}

fn section(title: &str, x: Html) -> Html {
    h!(r#"<section class="panel col g16" style="padding:18px 20px" data-part="{}"><h2>{}</h2>{}</section>"#, title, title, x)
}

pub fn page() -> Res<Reply> {
    let work = h!(
        "{}{}<div>{}</div>",
        each(NUMBERS, |(k, l, hint, lo, hi)| row(
            l,
            hint,
            number(k, "", db::pref_n(k), lo, if hi == i64::MAX { 0 } else { hi }).sty("width:240px").a("aria-label", l).into_html()
        )),
        row(
            "GitHub stars a skill's project needs",
            "Stars show how many people like a project. Fewer stars gives more choice, but less known authors. Every skill must still pass the security check.",
            select("min_stars", "", &STARS, &db::pref("min_stars")).sty("width:240px").a("aria-label", "GitHub stars a skill's project needs").into_html()
        ),
        btn("Save", "").post("/do/settings/save")
    );
    let c = jira::creds();
    let on = jira::configured();
    let accounts = h!(
        "{}{}",
        row(
            "AI accounts",
            "Sign in to Claude, Codex (ChatGPT) or Google Antigravity, and choose which one is used.",
            btn("Manage", "").outline().go("/accounts").into_html()
        ),
        row(
            "Jira",
            &if on { format!("Connected as {} on {}", c.email, c.url) } else { "Only needed if a team works with Jira tickets.".into() },
            if on { btn("Disconnect", "").outline().post("/do/jira/forget") } else { btn("Connect", "").outline().dlg("/dlg/jira/connect") }.into_html()
        )
    );
    let data = row(
        "Backup",
        "Saves your tasks and chats, and each team's agents, skills and rules, in the data folder. Not the documents your teams made.",
        h!(
            r#"<div class="row nw">{}{}</div>"#,
            btn("Open data folder", "").flat().post("/do/settings/open"),
            btn("Back up now", "").outline().post("/do/settings/backup")
        ),
    );
    a_page(
        "Studio settings",
        "settings",
        0,
        h!(
            r#"<div class="col g16" style="max-width:820px"><div class="row g12 low"><div class="sp"><h1>Studio settings</h1><p class="tx2 mt8">For all teams. Each team also has its own Settings on its page.</p></div>{}</div>{}<div data-form>{}</div>{}{}{}</div>"#,
            find("Search settings"),
            section(
                "Theme",
                h!(
                    r#"<div data-item data-words="colour color look dark light {}">{}</div>"#,
                    side::THEMES.map(|t| t.1).join(" "),
                    live("themes", side::themes())
                )
            ),
            section("Work and skills", work),
            section("Accounts", accounts),
            section("Your data", data),
            no_match()
        ),
    )
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    match p {
        ["save"] => {
            let mut new = vec![];
            for (k, label, _, lo, hi) in NUMBERS {
                let n: i64 = r.s(k).parse().map_err(|_| format!("{label}: write a whole number."))?;
                new.push((k, n.clamp(lo, hi).to_string()));
            }
            let stars = r.s("min_stars");
            if !STARS.iter().any(|(k, _)| *k == stars) {
                return Err("Choose how many stars a project needs.".into());
            }
            if stars != db::pref("min_stars") {
                db::set_setting("trending", ""); // that list was made with the old number
            }
            new.push(("min_stars", stars.into()));
            for (k, v) in new {
                db::set_setting(&format!("pref:{k}"), &v);
            }
            Ok(Do::new().ok("Saved: in effect now"))
        }
        ["open"] => {
            open_path(&db::DATA_DIR.to_string_lossy());
            Ok(Do::new())
        }
        ["backup"] => {
            let to = db::DATA_DIR.join("backups").join(format!("studio-{}", stamp("%Y%m%d-%H%M%S")));
            if to.exists() {
                return Err("A backup was made just now.".into());
            }
            let gone = backup(&to).inspect_err(|_| remove_dir(&to))?; // half a backup is worse than none
            let d = Do::new().ok(&format!("Saved in data/backups/{}", name_of(&to)));
            Ok(if gone.is_empty() { d } else { d.say(&format!("Their folders are missing, so only their tasks and chats were saved: {}", gone.join(", "))) })
        }
        _ => Err(super::NONE.into()),
    }
}

/// The database, and what makes each team: its agents, skills and rules. Returns the teams whose folder is gone.
fn backup(to: &Path) -> Res<Vec<String>> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    db::try_ex("VACUUM INTO ?", [to.join("studio.db").to_string_lossy()])?;
    let mut gone = vec![];
    for t in db::q("SELECT id, name, path FROM teams ORDER BY id", []) {
        let from = Path::new(t.s("path"));
        if !from.is_dir() {
            gone.push(t.s("name").to_string());
            continue;
        }
        let dest = to.join("teams").join(format!("{}-{}", t.id(), name_of(from)));
        for x in ls(from.join(".claude")).into_iter().filter(|x| name_of(x) != "worktrees") {
            keep(&x, &dest.join(".claude").join(name_of(&x)))?;
        }
        for x in ["CLAUDE.md", ".mcp.json", "reference-docs"] {
            keep(&from.join(x), &dest.join(x))?;
        }
    }
    Ok(gone)
}

fn keep(from: &Path, to: &Path) -> Res<()> {
    if from.is_dir() {
        copy_dir(from, to)
    } else if from.is_file() {
        std::fs::create_dir_all(to.parent().unwrap_or(to)).and_then(|_| std::fs::copy(from, to)).map(|_| ()).map_err(|e| format!("{}: {e}", from.display()))
    } else {
        Ok(())
    }
}
