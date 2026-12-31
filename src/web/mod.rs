//! The screens. One local server on this PC: pages are HTML made here, assets/app.js sends clicks back.
//!   /...        a page               /dlg/...   a dialog
//!   /part/...   a piece of a page    /do/...    an action (POST); its answer tells the page what to do
pub mod html;

mod activity;
mod agents;
mod chat;
mod common;
mod create;
mod home;
mod jira;
mod library;
mod meetings;
mod members;
mod mine;
mod pipeline;
mod ready;
mod schedules;
mod settings;
mod side;
mod skills;
mod solo;
mod task;
mod tasks;
mod team;
mod teams;
mod tests;
mod workspace;

use crate::{db, images, util::*};
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, Method, Response, Uri};
use html::*;
use serde_json::{Value, json};

/// What was typed into a form, or the part of an address after '?'.
#[derive(Clone, Debug, Default)]
pub struct Form(Vec<(String, String)>);

impl Form {
    pub fn has(&self, k: &str) -> bool {
        self.0.iter().any(|(x, _)| x == k)
    }
    pub fn raw(&self, k: &str) -> &str {
        self.0.iter().find(|(x, _)| x == k).map_or("", |(_, v)| v)
    }
    /// Without spaces around it.
    pub fn s(&self, k: &str) -> &str {
        self.raw(k).trim()
    }
    pub fn or<'a>(&'a self, k: &str, d: &'a str) -> &'a str {
        if self.has(k) { self.s(k) } else { d }
    }
    pub fn i(&self, k: &str) -> i64 {
        self.s(k).parse().unwrap_or(0)
    }
    pub fn on(&self, k: &str) -> bool {
        self.s(k) == "1"
    }
    pub fn all(&self, k: &str) -> Vec<String> {
        self.0.iter().filter(|(x, _)| x == k).map(|(_, v)| v.clone()).collect()
    }
    pub fn ids(&self, k: &str) -> Vec<i64> {
        self.s(k).split(',').filter_map(|x| x.trim().parse().ok()).collect()
    }
    /// A folder as pasted: without the quotes Windows puts around it.
    pub fn path(&self, k: &str) -> String {
        self.s(k).trim_matches('"').to_string()
    }
}

/// A page. `every`: seconds between looks for news.
pub struct Page {
    title: String,
    here: String,
    every: i64,
    class: &'static str,
    body: Html,
}

pub enum Reply {
    Page(Page),
    Html(Html),
    Json(Value),
    File { kind: &'static str, name: String, body: Vec<u8> },
}

impl From<Html> for Reply {
    fn from(h: Html) -> Reply {
        Reply::Html(h)
    }
}

pub fn page(title: &str, here: &str, every: i64, body: Html) -> Res<Reply> {
    Ok(Reply::Page(Page { title: title.into(), here: here.into(), every, class: "", body: h!(r#"<div class="col g16 wrap">{}</div>"#, body) }))
}

/// A page that fills the window; its parts scroll.
pub fn full(title: &str, here: &str, every: i64, body: Html) -> Res<Reply> {
    Ok(Reply::Page(Page { title: title.into(), here: here.into(), every, class: "edge", body }))
}

/// A page without the side menu: the chat in its own window.
pub fn bare(title: &str, body: Html) -> Res<Reply> {
    Ok(Reply::Page(Page { title: title.into(), here: String::new(), every: 0, class: "bare", body }))
}

/// A piece of a page or dialog that is replaced when it changed.
pub fn live(id: &str, body: Html) -> Html {
    lively(id, "", "", body)
}
pub fn lively(id: &str, class: &str, style: &str, body: Html) -> Html {
    h!(r#"<div id="{}" data-live class="{}" style="{}">{}</div>"#, id, class, style, body)
}

/// A dialog. `every` as in a page (0 = it does not change by itself).
pub fn dialog(width: i64, every: i64, body: Html) -> Res<Reply> {
    dialog_with("", "", width, every, body)
}

/// The same with a name (Do::close_with).
pub fn named_dialog(name: &str, width: i64, every: i64, body: Html) -> Res<Reply> {
    dialog_with("data-name", name, width, every, body)
}

/// The same with one attribute: data-stay (a click beside it does not close it), data-closing (an action when it closes).
pub fn dialog_with(key: &str, value: &str, width: i64, every: i64, body: Html) -> Res<Reply> {
    let more = when(!key.is_empty(), || h!(r#" {}="{}""#, key, value)) + when(every > 0, || h!(r#" data-every="{}""#, every));
    Ok(h!(r#"<div class="card" style="width:{}px"{}>{}</div>"#, width, more, body).into())
}

/// "Are you sure?": what happens, and one button that does it.
pub fn confirm(title: &str, text: Html, yes: W, no: &str) -> Res<Reply> {
    dialog(480, 0, h!(r#"<h2>{}</h2>{}<div class="row right">{}{}</div>"#, title, text, btn(no, "").flat().js("close"), yes))
}

/// What the page does after an action.
#[derive(Default)]
pub struct Do(Vec<Value>);

impl Do {
    pub fn new() -> Do {
        Do::default()
    }
    fn with(mut self, v: Value) -> Do {
        self.0.push(v);
        self
    }
    pub fn say(self, text: &str) -> Do {
        self.with(json!({"do": "toast", "text": text, "kind": "info", "ms": 5000}))
    }
    pub fn ok(self, text: &str) -> Do {
        self.with(json!({"do": "toast", "text": text, "kind": "positive", "ms": 5000}))
    }
    pub fn warn(self, text: &str) -> Do {
        self.with(json!({"do": "toast", "text": text, "kind": "warning", "ms": 9000}))
    }
    /// Stays until OK is pressed.
    pub fn stay(self, text: &str) -> Do {
        self.with(json!({"do": "toast", "text": text, "kind": "warning", "ms": 0}))
    }
    pub fn close(self) -> Do {
        self.with(json!({"do": "close"}))
    }
    /// Closes this window and the named one behind it.
    pub fn close_with(self, name: &str) -> Do {
        self.with(json!({"do": "close", "name": name}))
    }
    pub fn go(self, url: impl AsRef<str>) -> Do {
        self.with(json!({"do": "go", "url": url.as_ref()}))
    }
    pub fn reload(self) -> Do {
        self.with(json!({"do": "reload"}))
    }
    pub fn dlg(self, url: impl AsRef<str>) -> Do {
        self.with(json!({"do": "dialog", "url": url.as_ref()}))
    }
    /// Another view in the part this was pressed in.
    pub fn open(self, url: impl AsRef<str>) -> Do {
        self.with(json!({"do": "open", "url": url.as_ref()}))
    }
    /// Another view in the part with this id.
    pub fn root(self, id: &str, url: impl AsRef<str>) -> Do {
        self.with(json!({"do": "root", "id": id, "url": url.as_ref()}))
    }
    pub fn set(self, name: &str, value: &str) -> Do {
        self.with(json!({"do": "set", "name": name, "value": value}))
    }
    /// Also in the windows behind this one.
    pub fn set_all(self, name: &str, value: &str) -> Do {
        self.with(json!({"do": "set", "name": name, "value": value, "all": true}))
    }
    pub fn clear(self, names: &[&str]) -> Do {
        self.with(json!({"do": "clear", "names": names}))
    }
    pub fn unpick(self) -> Do {
        self.with(json!({"do": "unpick"}))
    }
    pub fn theme(self, t: &str) -> Do {
        self.with(json!({"do": "theme", "theme": t}))
    }
    pub fn zoom(self, z: f64) -> Do {
        self.with(json!({"do": "zoom", "z": z}))
    }
}

pub use common::open_path as open;
#[cfg(any(all(windows, feature = "window"), test))]
pub use side::page_color;
pub const NONE: &str = "That page does not exist.";

fn id(s: &str) -> i64 {
    s.parse().unwrap_or(-1)
}

/// A row that may be gone (an old link, e.g. after a reset).
pub fn there(table: &str, id: i64) -> Res<db::Row> {
    db::one(&format!("SELECT * FROM {table} WHERE id=?"), [id]).ok_or_else(|| "That item no longer exists.".to_string())
}

fn get(p: &[&str], r: &Form) -> Res<Reply> {
    match p {
        [] => home::page(r),
        ["waiting"] => home::waiting(),
        ["teams"] => teams::all(r),
        ["group", g] => teams::group(id(g)),
        ["library"] => library::page(r),
        ["schedules"] => schedules::page(r),
        ["solo"] => solo::page(),
        ["create"] => create::start(r),
        ["create", "ready", i] => ready::page(i),
        ["create", c] => create::page(id(c), r),
        ["settings"] => settings::page(),
        ["accounts"] => agents::page(),
        ["assistant"] => chat::assistant(),
        ["meeting", m] => meetings::page(id(m)),
        ["task", t] => task::page(id(t)),
        ["team", t, rest @ ..] => {
            let t = id(t);
            if there("teams", t)?.on("solo") {
                return solo::page(); // it has no other tabs
            }
            match rest {
                [] => workspace::page(t, r),
                ["tasks"] => tasks::page(t, r),
                ["pipeline"] => pipeline::page(t, r),
                ["activity"] => activity::page(t),
                ["jira"] => jira::page(t, r),
                ["tests"] => tests::page(t),
                ["members"] => members::page(t, r),
                ["chat"] => chat::window(t),
                _ => Err(NONE.into()),
            }
        }
        ["side"] => Ok(side::left(r).into()),
        ["right"] => Ok(side::right(r).into()),
        ["needs"] => Ok(Reply::Json(side::needs())),
        ["dlg", what, rest @ ..] => match *what {
            "task" => tasks::dlg(rest, r),
            "solo" => solo::dlg(rest),
            "mine" => mine::dlg(rest),
            "team" => team::dlg(rest, r),
            "teams" => teams::dlg(rest, r),
            "ai" => agents::dlg(rest, r),
            "folder" => common::folder_dlg(r),
            "git" => task::git_dlg(rest),
            "jira" => jira::dlg(rest, r),
            "meetings" => meetings::dlg(rest),
            "chat" => chat::dlg(rest),
            "skills" => skills::dlg(rest, r),
            "library" => library::dlg(rest, r),
            "members" => members::dlg(rest, r),
            "schedules" => schedules::dlg(rest, r),
            "tests" => tests::dlg(rest, r),
            "create" => create::dlg(rest, r),
            _ => Err(NONE.into()),
        },
        ["part", what, rest @ ..] => match *what {
            "ai" => Ok(agents::switch_menu(r.i("team")).into()),
            "git" => Ok(common::git_bar(r).into()),
            "chat" => chat::part(rest),
            "changes" => Ok(task::changes(id(rest.first().unwrap_or(&""))).into()),
            "schedules" => Ok(schedules::hint(r).into()),
            "create" => create::part(rest, r),
            "jira" => jira::part(rest, r),
            _ => Err(NONE.into()),
        },
        ["file", "report", rest @ ..] => tasks::report_file(rest, r),
        _ => Err(NONE.into()),
    }
}

fn post(p: &[&str], r: &Form) -> Res<Do> {
    let ["do", what, rest @ ..] = p else { return Err(NONE.into()) };
    match *what {
        "zoom" => Ok(side::zoom(rest)),
        "theme" => side::set_theme(rest),
        "unpic" => Ok(common::unpic(r)),
        "folder" | "sources" | "clone" | "git" => common::act(p[1], rest, r),
        "side" => side::act(rest),
        "home" => home::act(rest),
        "task" => tasks::act(rest, r),
        "solo" => solo::act(rest, r),
        "mine" => mine::act(rest, r),
        "changes" => task::git_act(rest, r),
        "team" => team::act(rest, r),
        "teams" => teams::act(rest, r),
        "ai" => agents::act(rest, r),
        "chat" => chat::act(rest, r),
        "assistant" => chat::assistant_act(rest, r),
        "meetings" => meetings::act(rest, r),
        "jira" => jira::act(rest, r),
        "skills" => skills::act(rest, r),
        "library" => library::act(rest, r),
        "members" => members::act(rest, r),
        "schedules" => schedules::act(rest, r),
        "settings" => settings::act(rest, r),
        "tests" => tests::act(rest, r),
        "create" => create::act(rest, r),
        "pipeline" => pipeline::act(rest, r),
        _ => Err(NONE.into()),
    }
}

/// The page around the content: side menu, content, the panel with all open tasks.
fn shell(p: Page) -> Html {
    let z = side::zoom_now();
    let bare = p.class == "bare";
    let here = Form(vec![("here".into(), p.here.clone())]);
    h!(
        r#"<!doctype html><html lang="en" data-theme="{}" style="--z:{};zoom:{}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{}</title><link rel="icon" href="/icon.svg"><link rel="stylesheet" href="/app.css"><link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Geist:wght@400;500;600&amp;family=JetBrains+Mono:wght@500&amp;display=swap"></head><body>
{}<main id="main" class="{}" data-root="" data-every="{}">{}</main>{}<script src="/app.js"></script></body></html>"#,
        side::theme(),
        z,
        z,
        if p.title.is_empty() { "Agent Team Studio".to_string() } else { format!("{} · Agent Team Studio", p.title) },
        when(!bare, || h!(r#"<nav id="side" aria-label="Studio" data-root="/side?here={}" data-every="2">{}</nav>"#, p.here, side::left(&here))),
        p.class,
        p.every,
        p.body,
        when(!bare, || h!(
            r#"<aside id="right" aria-label="All open tasks" data-root="/right" data-every="5" hidden></aside>{}"#,
            btn("", "menu").cls("round menu-fab").tip("Menu").js("menu")
        ))
    )
}

pub struct Answer {
    pub code: u16,
    pub kind: &'static str,
    pub name: String, // a download's file name
    pub body: Vec<u8>,
}

fn answer(code: u16, kind: &'static str, body: impl Into<Vec<u8>>) -> Answer {
    Answer { code, kind, name: String::new(), body: body.into() }
}
const HTML: &str = "text/html; charset=utf-8";
const TEXT: &str = "text/plain; charset=utf-8";

/// One request. `part`: only the inside of the page.
pub fn dispatch(is_post: bool, path: &str, query: &str, part: bool, body: &[u8]) -> Answer {
    let segs: Vec<String> = path.split('/').filter(|s| !s.is_empty()).map(unquote).collect();
    let p: Vec<&str> = segs.iter().map(String::as_str).collect();
    let r = Form(pairs(query));
    if is_post {
        if let ["do", "upload", sub] = p[..] {
            return match common::upload(sub, r.s("name"), body) {
                Ok(v) => answer(200, "application/json", v.to_string()),
                Err(e) => answer(400, TEXT, e),
            };
        }
        let mut f = pairs(&String::from_utf8_lossy(body));
        f.extend(r.0);
        return match guarded(|| post(&p, &Form(f))).and_then(|x| x) {
            Ok(d) => answer(200, "application/json", json!(d.0).to_string()),
            Err(e) => answer(400, TEXT, e),
        };
    }
    match p[..] {
        ["app.css"] => return answer(200, "text/css; charset=utf-8", include_str!("../../assets/app.css")),
        ["app.js"] => return answer(200, "text/javascript; charset=utf-8", include_str!("../../assets/app.js")),
        ["icon.svg"] => return answer(200, "image/svg+xml", include_str!("../../assets/icon.svg")),
        ["icons.woff2"] => return answer(200, "font/woff2", include_bytes!("../../assets/icons.woff2").as_slice()),
        ["uploads", sub, file] => return images::open(sub, file).map_or_else(|| answer(404, TEXT, NONE), |(kind, b)| answer(200, kind, b)),
        _ => {}
    }
    match guarded(|| get(&p, &r)).and_then(|x| x) {
        Ok(Reply::Page(x)) => answer(200, HTML, if part { x.body.0 } else { guarded(|| shell(x).0).unwrap_or_else(|e| e) }),
        Ok(Reply::Html(x)) => answer(200, HTML, x.0),
        Ok(Reply::Json(x)) => answer(200, "application/json", x.to_string()),
        Ok(Reply::File { kind, name, body }) => Answer { code: 200, kind, name, body },
        Err(e) if part || matches!(p.first(), Some(&("dlg" | "part" | "file" | "side" | "right" | "needs"))) => answer(400, TEXT, e),
        Err(e) => {
            let body = h!(r#"<div class="col g16"><div class="tx2 any">{}</div><div>{}</div></div>"#, e, btn("Go to Home", "home").go("/"));
            answer(404, HTML, guarded(|| shell(Page { title: String::new(), here: String::new(), every: 0, class: "", body }).0).unwrap_or(e))
        }
    }
}

/// Only pages of this Studio may talk to it. The Host check keeps out websites that point their own name at this PC; the
/// extra header can't be sent by another website without asking first, and nothing here says yes.
fn allowed(is_post: bool, h: &HeaderMap, port: u16) -> bool {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok());
    let host = get("host").unwrap_or("");
    let ours = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    ours.iter().any(|x| x == host) && (!is_post || get("x-studio").is_some() && get("origin").is_none_or(|o| o == format!("http://{host}")))
}

async fn handle(State(port): State<u16>, method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response<Body> {
    let is_post = method == Method::POST;
    let a = if !allowed(is_post, &headers, port) {
        answer(403, TEXT, "Only the Studio's own pages can do this.")
    } else if !is_post && method != Method::GET {
        answer(405, TEXT, NONE)
    } else {
        let part = headers.contains_key("x-part");
        let run = move || dispatch(is_post, uri.path(), uri.query().unwrap_or(""), part, &body);
        tokio::task::spawn_blocking(run).await.unwrap_or_else(|_| answer(500, TEXT, "Something went wrong. Try again."))
    };
    let mut r = Response::builder()
        .status(a.code)
        .header("content-type", a.kind)
        .header("cache-control", if a.kind == "font/woff2" { "max-age=86400" } else { "no-store" })
        .header("x-content-type-options", "nosniff")
        .header("referrer-policy", "no-referrer")
        .header(
            "content-security-policy",
            "default-src 'self'; style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; font-src 'self' https://fonts.gstatic.com; \
             img-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
        );
    if !a.name.is_empty() {
        r = r.header("content-disposition", format!("attachment; filename*=UTF-8''{}", quote(&a.name, "")));
    }
    r.body(Body::from(a.body)).expect("fixed header names")
}

/// Runs until the app ends.
pub async fn serve(on: std::net::TcpListener) -> std::io::Result<()> {
    let port = on.local_addr()?.port();
    on.set_nonblocking(true)?;
    let app = axum::Router::new().fallback(handle).layer(DefaultBodyLimit::max(images::MAX_BYTES + 1024)).with_state(port);
    axum::serve(tokio::net::TcpListener::from_std(on)?, app).await
}

#[test]
fn only_own_pages() {
    let h = |v: &[(&'static str, &str)]| v.iter().map(|(k, v)| (axum::http::HeaderName::from_static(k), v.parse().unwrap())).collect::<HeaderMap>();
    let host = ("host", "127.0.0.1:8090");
    assert!(allowed(false, &h(&[host]), 8090) && allowed(true, &h(&[host, ("x-studio", "1"), ("origin", "http://127.0.0.1:8090")]), 8090));
    assert!(!allowed(false, &h(&[("host", "evil.example:8090")]), 8090) && !allowed(true, &h(&[host]), 8090));
    assert!(!allowed(true, &h(&[host, ("x-studio", "1"), ("origin", "http://evil.example")]), 8090));
}
