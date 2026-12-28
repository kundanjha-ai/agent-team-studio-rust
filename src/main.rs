//! Agent Team Studio: build and run your own AI agent teams, in a desktop window.
//!   agent-team-studio             the desktop window (on Linux and Mac: your browser, unless you add --window)
//!   agent-team-studio --browser   in your browser at http://127.0.0.1:8090 (STUDIO_PORT changes the port; --no-open: don't open it)
//! This file only starts the app: the screens are in web/, the logic is in the other files.
#![cfg_attr(not(test), windows_subsystem = "windows")]
#![allow(clippy::too_many_arguments, clippy::type_complexity)]
mod activity;
mod ai;
mod alts;
mod assistant;
mod auto;
mod bar;
mod chats;
mod clone;
mod creator;
mod db;
mod engine;
mod health;
mod images;
mod jira;
mod lessons;
mod meetings;
mod ready;
mod ready_teams;
mod scan;
mod schedules;
#[cfg(test)]
mod selftest;
mod selfupdate;
mod skills;
mod solo;
mod suggest;
mod team;
mod team_tests;
mod together;
mod trust;
mod util;
mod web;
mod work;

use std::fs::{File, TryLockError};
use std::io::Write;
use std::net::TcpListener;
use util::*;

/// To the terminal, and to data/studio.log: the desktop app has no terminal.
fn say(text: &str) {
    println!("{text}");
    if let Ok(mut f) = File::options().create(true).append(true).open(db::DATA_DIR.join("studio.log")) {
        let _ = writeln!(f, "{} {text}", stamp("%Y-%m-%d %H:%M:%S"));
    }
}

/// STUDIO_PORT, or 8090 and the ones after it when another program (such as the Python Studio) has it.
fn listen() -> Res<TcpListener> {
    let first = std::env::var("STUDIO_PORT").ok().and_then(|p| p.parse::<u16>().ok()).unwrap_or(8090);
    (first..=first.saturating_add(10))
        .find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok())
        .ok_or_else(|| format!("Ports {first} to {} are all in use. Set STUDIO_PORT to a free one.", first.saturating_add(10)))
}

fn run() -> Res<()> {
    let has = |f: &str| std::env::args().any(|a| a == f);
    let browser = !cfg!(feature = "window") || has("--browser") || (cfg!(not(windows)) && !has("--window"));
    std::fs::create_dir_all(&*db::TEAMS_DIR).map_err(|e| format!("Can't write in {}: {e}", db::DATA_DIR.display()))?;
    let _ = std::fs::write(db::DATA_DIR.join("studio.log"), ""); // of this start only
    // two Studios on one database would both start every task
    let lock = File::options().create(true).write(true).truncate(false).open(db::DATA_DIR.join("studio.lock")).map_err(|e| e.to_string())?;
    if let Err(TryLockError::WouldBlock) = lock.try_lock() {
        say("The Studio already runs; opening it.");
        web::open(&format!("http://127.0.0.1:{}/", text_of(db::DATA_DIR.join("port")).trim()));
        return Ok(());
    }
    db::init();
    work::recover();
    creator::recover();
    let (fixed, missing) = db::relink();
    if !fixed.is_empty() || !missing.is_empty() {
        let list = |v: Vec<String>| if v.is_empty() { "-".to_string() } else { v.join(", ") };
        say(&format!("Team folders re-linked: {}; not found (import again under New team): {}", list(fixed), list(missing)));
    }
    let on = listen()?;
    let port = on.local_addr().map_err(|e| e.to_string())?.port();
    write(db::DATA_DIR.join("port"), port.to_string())?;
    std::thread::spawn(work::run_loop);
    let url = format!("http://127.0.0.1:{port}/");
    let server = std::thread::spawn(move || {
        tokio::runtime::Runtime::new().and_then(|rt| {
            rt.block_on(async {
                #[cfg(unix)]
                stop_on_signals()?;
                web::serve(on).await
            })
        })
    });
    say(&format!("Agent Team Studio is at {url}"));
    if !browser {
        match window(&url) {
            Ok(()) => return Ok(()),
            Err(e) => say(&format!("The window can't open ({e}). Using your browser instead.")),
        }
    }
    if !has("--no-open") {
        web::open(&url);
    }
    server.join().map_err(|_| "The server stopped.".to_string())?.map_err(|e| e.to_string())
}

/// Agents run in process groups of their own, so Ctrl+C and closing the terminal no longer reach them by themselves.
#[cfg(unix)]
fn stop_on_signals() -> std::io::Result<()> {
    use std::io::IsTerminal;
    use tokio::signal::unix::{SignalKind, signal};
    let mut kinds = vec![SignalKind::interrupt(), SignalKind::terminate()];
    if std::io::stdout().is_terminal() {
        kinds.push(SignalKind::hangup()); // not under nohup: that is meant to go on
    }
    for k in kinds {
        let mut s = signal(k)?;
        tokio::spawn(async move {
            s.recv().await;
            work::shut_down();
            std::process::exit(0);
        });
    }
    Ok(())
}

/// Closing while agents work: asks first. True = close.
#[cfg(feature = "window")]
fn may_close() -> bool {
    let n = engine::live_all().len();
    // only a clear No keeps it open: without a dialog program (Linux) the window must still close
    n == 0
        || rfd::MessageDialog::new()
            .set_title("Close Agent Team Studio?")
            .set_description(format!(
                "{n} AI run(s) are still working. Closing stops them now. Their tasks start again when you open the Studio and the team is running."
            ))
            .set_level(rfd::MessageLevel::Warning)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            != rfd::MessageDialogResult::No
}

#[cfg(not(feature = "window"))]
fn window(_url: &str) -> Res<()> {
    Err("this build has none".into())
}

/// Runs until the window is closed; the program ends with it.
#[cfg(feature = "window")]
fn window(url: &str) -> Res<()> {
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    let events = EventLoop::new();
    let win = tao::window::WindowBuilder::new()
        .with_title("Agent Team Studio")
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(900.0, 600.0))
        .with_window_icon(bar::icon(32))
        .with_maximized(true) // a fixed size ran off 1080p screens with Windows scaling
        .build(&events)
        .map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowExtWindows;
        win.set_taskbar_icon(bar::icon(64));
        bar::set_up(win.hwnd());
    }
    let mut cx = wry::WebContext::new(Some(db::DATA_DIR.join("webview")));
    let own = url.to_string();
    let b = wry::WebViewBuilder::new_with_web_context(&mut cx)
        .with_url(url)
        .with_navigation_handler(move |u| {
            let ours = u.starts_with(&own) || u.starts_with("about:");
            if !ours {
                web::open(&u); // a website never takes the Studio's place
            }
            ours
        })
        .with_new_window_req_handler(|u, _| {
            web::open(&u);
            wry::NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, to| {
            let name = name_of(&*to);
            *to = home().join("Downloads").join(if name.is_empty() { "download".into() } else { name });
            true
        });
    #[cfg(any(windows, target_os = "macos"))]
    let view = b.build(&win);
    #[cfg(not(any(windows, target_os = "macos")))]
    let view = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        b.build_gtk(win.default_vbox().ok_or("no window")?)
    };
    let view = view.map_err(|e| e.to_string())?;
    events.run(move |event, _, flow| {
        let _keep = (&view, &win);
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::ThemeChanged(_), .. } = event {
            bar::paint(); // Windows went light or dark and coloured the bar itself
        }
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event
            && may_close()
        {
            work::shut_down();
            *flow = ControlFlow::Exit;
        }
    })
}

fn main() {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        say(&format!("Error: {p}"));
        old(p);
    }));
    if let Err(e) = run() {
        say(&e);
        rfd::MessageDialog::new().set_title("Agent Team Studio").set_description(&e).set_level(rfd::MessageLevel::Error).show();
        std::process::exit(1);
    }
}
