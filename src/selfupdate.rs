//! Change the Studio itself with AI, from the Studio assistant ("add a button that…", "make the board columns wider").
//! Safety: 1) the AI first proposes a plan, you press Apply; 2) the app backs up its code; 3) after the change it runs
//! the offline tests and builds the program; if that fails, the backup is restored automatically; 4) Undo restores the
//! last backup at any time. Your data (data/, teams, chats) is never touched. Needs the source folder and Rust.
use crate::assistant::say;
use crate::engine::{self, Run};
use crate::{db, util::*, work};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const CODE: [&str; 6] = ["src", "assets", "Cargo.toml", "Cargo.lock", "README.md", "build.rs"]; // what a change may touch / undo restores
static BUSY: Mutex<Option<&'static str>> = Mutex::new(None);
const RULES: &str = r#"You are changing the source code of "Agent Team Studio" itself, a Rust desktop app (axum server, HTML pages made on the
server, a native window through wry).
Layout: src/main.rs = start and window, src/web/*.rs = the screens and their actions, assets/ = CSS, the small page script and
templates, src/*.rs = logic (db.rs SQLite, work.rs tasks/scheduler, engine.rs runs Claude Code, chats.rs, assistant.rs, ...),
#[cfg(test)] blocks and src/selftest.rs = offline tests with a fake Claude (must keep passing).
Rules:
- Make the smallest change that does what the user asked; keep every existing feature working.
- Match the existing style (dark theme classes in assets/app.css, short functions, plain-language UI text).
- Text from users, agents or files must be escaped with the page helpers (never put raw text into HTML).
- Only edit src/, assets/, README.md, Cargo.toml. Never touch data/, teams, plugin/, target/ or anything outside this folder.
  No secrets in code.
- Avoid new dependencies; if one is truly needed, say so in your plan.
- If you add logic, add a small test for it."#;

pub fn busy() -> Option<&'static str> {
    *lock(&BUSY)
}

struct Free;
impl Drop for Free {
    fn drop(&mut self) {
        *lock(&BUSY) = None;
    }
}

/// Only one change at a time.
fn begin(what: &'static str) -> Option<Free> {
    let mut b = lock(&BUSY);
    if b.is_some() {
        return None;
    }
    *b = Some(what);
    Some(Free)
}

/// {request, plan, session} of the change that waits for your OK.
pub fn pending() -> Option<Value> {
    serde_json::from_str(&db::setting("selfupdate_pending")).ok()
}

pub fn discard() {
    db::set_setting("selfupdate_pending", "");
}

fn no_source() -> Option<&'static str> {
    if !db::APP_DIR.join("Cargo.toml").exists() || !db::APP_DIR.join("src").is_dir() {
        return Some("This copy of the Studio has no source code beside it, so it can't change itself. Use the source folder instead.");
    }
    which("cargo").is_none().then_some("Changing the Studio needs Rust on this PC (rustup.rs). Install it, then try again.")
}

/// Plan only (read-only). The plan is shown in the assistant chat with Apply / Discard.
pub fn propose(request: &str) {
    if let Some(why) = no_source() {
        return say("app", why);
    }
    let Some(_free) = begin("planning") else { return };
    let r = engine::run(Run {
        cwd: db::APP_DIR.to_string_lossy().into(),
        prompt: format!(
            "{RULES}\n\nThe user wants this change to the Studio:\n{request}\n\nPlan only, change nothing yet: read the relevant code, then reply \
             with a short plan in plain language:\nwhat you will change (files, what the user will see), anything risky, and questions if the \
             request is unclear."
        ),
        plan: true,
        key: "selfupdate".into(),
        ..Default::default()
    });
    work::record(0, "studio-update", &r, 0, "");
    if r.text.is_empty() {
        return say("app", &format!("Couldn't plan the change: {}", head(&r.error, 400)));
    }
    db::set_setting("selfupdate_pending", &json!({"request": request, "plan": r.text, "session": r.session}).to_string());
    say(
        "Assistant",
        &format!(
            "**Proposed change to the Studio**\n\n{}\n\nPress **Apply change** to do it (the app backs up its code first and undoes it \
             automatically if the self-test fails), or **Discard**.",
            r.text
        ),
    );
}

fn backups() -> PathBuf {
    db::DATA_DIR.join("backups")
}

fn copy(from: &Path, to: &Path) -> Res<()> {
    if from.is_dir() {
        return copy_dir(from, to);
    }
    std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("{}: {e}", from.display()))
}

fn backup(app: &Path, into: &Path) -> Res<PathBuf> {
    let dst = into.join(stamp("%Y%m%d-%H%M%S"));
    std::fs::create_dir_all(&dst).map_err(|e| e.to_string())?;
    for n in CODE.iter().filter(|n| app.join(n).exists()) {
        copy(&app.join(n), &dst.join(n))?;
    }
    Ok(dst)
}

fn restore(app: &Path, src: &Path) -> Res<()> {
    for n in CODE {
        let (b, live) = (src.join(n), app.join(n));
        for f in files(&live).into_iter().filter(|_| b.is_dir()) {
            if !b.join(f.strip_prefix(&live).unwrap_or(&f)).exists() {
                let _ = std::fs::remove_file(&f); // a file the change added
            }
        }
        if b.exists() {
            copy(&b, &live)?;
        }
    }
    Ok(())
}

fn changed_files(app: &Path, since: &Path) -> Vec<String> {
    let mut out = vec![];
    for n in CODE {
        let live = app.join(n);
        for f in if live.is_dir() { files(&live) } else { vec![live] } {
            let rel = f.strip_prefix(app).unwrap_or(&f);
            if f.is_file() && std::fs::read(&f).ok() != std::fs::read(since.join(rel)).ok() {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out
}

fn cargo(args: &[&str]) -> Res<()> {
    let mut c = cmd("cargo");
    c.args(args).current_dir(&*db::APP_DIR);
    let d = capture(c, 1800)?;
    if d.code == 0 { Ok(()) } else { Err(tail(&format!("{}{}", d.out, d.err), 1500).into()) }
}

/// Renames the program out of the way of a new build. The name from an earlier change can still be taken: the Studio that
/// runs now has it until you restart, so it takes the first free one.
fn move_aside(exe: &Path) -> Res<PathBuf> {
    let names = (1..100).map(|n| exe.with_extension(if n == 1 { "old".to_string() } else { format!("old{n}") }));
    let old = names.into_iter().find(|p| !p.exists() || std::fs::remove_file(p).is_ok()).ok_or("Too many old programs in target/release.")?;
    std::fs::rename(exe, &old).map_err(|e| e.to_string())?;
    Ok(old)
}

/// Runs the offline tests, then builds the program you start next time. The program that runs now can't be overwritten
/// on Windows, but it can be renamed.
fn check() -> Res<()> {
    cargo(&["test", "--locked"])?;
    // where the build puts it; the program that runs now may have been renamed by an earlier change
    let exe = db::APP_DIR.join("target").join("release").join(format!("{}{}", env!("CARGO_PKG_NAME"), std::env::consts::EXE_SUFFIX));
    let old = if exe.exists() { Some(move_aside(&exe)?) } else { None };
    let r = cargo(&["build", "--release", "--locked"]);
    if let Some(old) = old.filter(|_| !exe.exists()) {
        std::fs::rename(&old, &exe).map_err(|e| e.to_string())?;
    }
    r
}

pub fn apply() {
    let Some(p) = pending() else { return };
    let Some(_free) = begin("changing the Studio") else { return };
    discard();
    let app = db::APP_DIR.clone();
    let bk = match backup(&app, &backups()) {
        Ok(b) => b,
        Err(e) => return say("app", &format!("The backup failed, so nothing was changed: {e}")),
    };
    say("app", &format!("Backed up the Studio's code to data/backups/{}. Making the change…", name_of(&bk)));
    let s = |k: &str| p[k].as_str().unwrap_or("").to_string();
    let r = engine::run(Run {
        cwd: app.to_string_lossy().into(),
        prompt: format!(
            "{RULES}\n\nThe user approved your plan. Make the change now:\n{}\n\nYour plan was:\n{}\n\nWhen done, run: cargo test --locked  (all \
             tests must pass). Finish with a short summary of what changed.",
            s("request"),
            tail(&s("plan"), 3000)
        ),
        mode: "acceptEdits",
        resume: s("session"),
        key: "selfupdate".into(),
        allowed: ["Read", "Edit", "Write", "Glob", "Grep", "Bash(cargo test --locked)", "Bash(cargo check)"].map(str::to_string).into(),
        ..Default::default()
    });
    work::record(0, "studio-update", &r, 0, "");
    let list = changed_files(&app, &bk);
    if list.is_empty() {
        let why = if r.error.is_empty() { &r.text } else { &r.error };
        return say("app", &format!("Nothing was changed. {}", tail(why, 600)));
    }
    if let Err(e) = guarded(check).and_then(|r| r) {
        let back = restore(&app, &bk).map_or_else(
            |x| format!("but putting it back failed ({x}); the backup is data/backups/{}", name_of(&bk)),
            |_| "so the Studio was **put back as it was**".into(),
        );
        return say("app", &format!("The change did not pass the tests or the build, {back}. Details:\n```\n{e}\n```"));
    }
    say("Assistant", if r.text.is_empty() { "Done." } else { tail(&r.text, 2500) });
    say("app", &format!("Changed: {}. Tests passed. **Restart the Studio** to see it. Not happy? Press **Undo last Studio change**.", list.join(", ")));
}

pub fn undo() {
    let last = ls(backups()).into_iter().rfind(|p| re(r"^\d{8}-\d{6}$").is_match(&name_of(p))); // only its own, not other folders kept there
    let Some(bk) = last.filter(|_| no_source().is_none()) else { return say("app", "There is no backup to restore.") };
    let Some(_free) = begin("restoring the backup") else { return };
    let name = name_of(&bk);
    match restore(&db::APP_DIR, &bk).and_then(|_| check()) {
        Ok(()) => {
            remove_dir(&bk);
            say("app", &format!("Restored the Studio from backup {name}. Restart the Studio to load it."));
        }
        Err(e) => say("app", &format!("Restoring backup {name} did not finish: {e}")),
    }
}

pub fn run_bg(f: impl FnOnce() + Send + 'static) {
    spawn(f, |e| {
        let _ = guarded(|| say("app", &format!("Error: {e}")));
    });
}

#[test]
fn a_second_change_without_a_restart() {
    let d = std::env::temp_dir().join(format!("ats-aside-{}", std::process::id()));
    let exe = d.join("studio.exe");
    write(&exe, "first").unwrap();
    assert!(move_aside(&exe).unwrap().ends_with("studio.old"));
    write(&exe, "second").unwrap();
    std::fs::remove_file(d.join("studio.old")).unwrap();
    write(d.join("studio.old/in use"), "").unwrap(); // can't be removed, like a running program on Windows
    assert!(move_aside(&exe).unwrap().ends_with("studio.old2") && !exe.exists() && text_of(d.join("studio.old2")) == "second");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn backup_and_restore() {
    let app = db::DATA_DIR.join("t-self");
    write(app.join("src/a.rs"), "1").unwrap();
    write(app.join("Cargo.toml"), "x").unwrap();
    let bk = backup(&app, &app.join("backups")).unwrap();
    write(app.join("src/web/new.rs"), "n").unwrap();
    write(app.join("src/a.rs"), "2").unwrap();
    assert_eq!(changed_files(&app, &bk), ["src/a.rs", "src/web/new.rs"]);
    restore(&app, &bk).unwrap();
    assert!(text_of(app.join("src/a.rs")) == "1" && !app.join("src/web/new.rs").exists() && changed_files(&app, &bk).is_empty());
}
