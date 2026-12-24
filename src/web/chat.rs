//! The chat panel of a team (docked, floating, or in its own window) and the Studio assistant.
use super::{Do, Form, NONE, Reply, bare, common::*, dialog, full, html::*, live, there};
use crate::{assistant as helper, chats, db, db::Row, images, selfupdate, util::*};

const HEAD: &str = "padding:8px 12px;border-bottom:1px solid var(--line);min-height:52px";

/// `pop`: alone in its own window.
fn url(tid: i64, chat: i64, pop: bool) -> String {
    format!("/part/chat/{tid}/{}{}", if chat > 0 { chat.to_string() } else { "list".into() }, if pop { "/pop" } else { "" })
}

fn first(tid: i64) -> i64 {
    chats::list_for(tid).first().map_or(0, Row::id)
}

pub fn panel(tid: i64) -> Html {
    let c = first(tid);
    // narrower on small windows, so the board has room
    h!(
        r#"<div id="chatpanel" class="panel chat no-shrink" style="width:clamp(260px,22vw,320px);height:100%;overflow:hidden" data-root="{}" data-every="2">{}</div>"#,
        url(tid, c, false),
        inside(tid, c, false)
    )
}

pub fn window(tid: i64) -> Res<Reply> {
    let c = first(tid);
    bare(
        &format!("Chat · {}", db::get_team(tid).s("name")),
        h!(
            r#"<div id="chatwin" class="panel chat" style="height:calc(100vh / var(--z) - 16px);overflow:hidden" data-root="{}" data-every="2">{}</div>"#,
            url(tid, c, true),
            inside(tid, c, true)
        ),
    )
}

pub fn part(p: &[&str]) -> Res<Reply> {
    let [tid, chat, rest @ ..] = p else { return Err(NONE.into()) };
    let tid = there("teams", super::id(tid))?.id();
    let c = if *chat == "list" { 0 } else { of(tid, chat)?.id() };
    Ok(inside(tid, c, *rest == ["pop"]).into())
}

/// A chat of this team.
fn of(tid: i64, chat: &str) -> Res<Row> {
    there("chats", super::id(chat)).and_then(|c| if c.i("team_id") == tid { Ok(c) } else { Err(NONE.into()) })
}

fn title(tid: i64, c: &Row) -> String {
    if c.s("kind") == "direct" { db::display(tid, c.s("name")) } else { c.s("name").into() }
}

fn buttons(tid: i64, pop: bool) -> Html {
    when(!pop, || {
        h!(
            "{}{}",
            ibtn("picture_in_picture_alt", "Float / dock the chat (drag its top bar to move, its corner to resize)").cls("small").js("float"),
            ibtn("open_in_new", "Open the chat in its own window").cls("small").go(format!("/team/{tid}/chat")).a("data-new", "1")
        )
    })
}

/// The list of chats (chat = 0), or one chat.
fn inside(tid: i64, chat: i64, pop: bool) -> Html {
    let Some(c) = db::one("SELECT * FROM chats WHERE id=? AND team_id=?", [chat, tid]) else { return list(tid, pop) };
    let mem: Vec<String> = c.list("members").iter().map(|m| db::display(tid, m)).collect();
    h!(
        r#"<div class="col g0" style="height:100%"><div class="chat-drag row nw g4 no-shrink" style="{}">{}<div class="col g0 grow"><div class="sb t14 trunc">{}</div><div class="muted t12 trunc" title="{}">{} members: {}</div></div>{}</div>
<div class="fill scroll" data-bottom>{}</div><div class="col no-shrink p12" style="border-top:1px solid var(--line)" data-form><div class="shots"></div>{}<div class="row nw">{}<span class="sp"></span>{}{}</div><div class="muted t11">Ask: just answers · Do: works on it now · Delegate: the lead plans tasks</div></div></div>"#,
        HEAD,
        btn("", "arrow_back").cls("flat round small").tip("All chats").a("data-open", &url(tid, 0, pop)),
        title(tid, &c),
        mem.join(", "),
        mem.len(),
        mem.join(", "),
        buttons(tid, pop),
        live(if pop { "chat-pop" } else { "chat-msgs" }, messages(tid, chat)),
        area("text", "", "").a("rows", "1").a("aria-label", "Message").ph("Message the team… start with a name to pick who answers").a("data-enter", ""),
        seg_field("mode", &[("ask", "Ask"), ("do", "Do"), ("delegate", "Delegate")], "ask"),
        pics_button(&tid.to_string(), true),
        btn("", "arrow_forward").cls("small").tip("Send").a("data-main", "").post(format!("/do/chat/send/{chat}"))
    )
}

fn list(tid: i64, pop: bool) -> Html {
    h!(
        r#"<div class="col g0" style="height:100%"><div class="chat-drag row nw g4 no-shrink" style="{}"><span class="sb t14 sp">Messages</span>{}{}</div><div class="fill scroll">{}</div></div>"#,
        HEAD,
        buttons(tid, pop),
        ibtn("group_add", "Create group chat").cls("small").dlg(format!("/dlg/chat/{tid}/{}", if pop { "pop" } else { "docked" })),
        live(
            if pop { "list-pop" } else { "chat-list" },
            each(chats::list_for(tid), |c| {
                let last = db::one("SELECT who, text FROM messages WHERE chat_id=? ORDER BY id DESC LIMIT 1", [c.id()]);
                let ic = match c.s("kind") {
                    "team" => "forum",
                    "direct" => "person",
                    _ => "group",
                };
                h!(
                    r#"<div class="row nw g12 link hov p8" style="border-radius:8px" role="button" tabindex="0" data-open="{}">{}<div class="col g0 grow"><div class="sb t13 trunc">{}</div><div class="muted t12 trunc">{}</div></div></div>"#,
                    url(tid, c.id(), pop),
                    badge_icon(ic, 28, "var(--hover)", "var(--ink2)"),
                    title(tid, &c),
                    last.map_or("No messages yet".into(), |l| format!("{}: {}", l.s("who"), head(&images::hide(l.s("text"), "(image)"), 60)))
                )
            })
        )
    )
}

fn copy(m: &Row) -> W {
    ibtn("content_copy", "Copy").cls("small").copy(m.s("text"), "Message")
}

fn yours(m: &Row, meta: &str) -> Html {
    h!(
        r#"<div class="col g4" style="align-items:flex-end"><div class="row nw g4"><span class="muted t11">You · {}</span>{}</div><div class="bub mine sel">{}</div></div>"#,
        meta,
        copy(m),
        markdown(&images::show(m.s("text")))
    )
}

fn theirs(m: &Row, face: Html, who: &str, meta: &str) -> Html {
    h!(
        r#"<div class="row nw top">{}<div class="col g4 grow" style="align-items:flex-start"><div class="row nw g4 muted t11"><span><b style="color:var(--ink);font-weight:600">{}</b> · {}</span>{}</div><div class="bub theirs sel">{}</div></div></div>"#,
        face,
        who,
        meta,
        copy(m),
        markdown(&images::show(m.s("text")))
    )
}

fn messages(tid: i64, chat: i64) -> Html {
    let typing = lock(&chats::TYPING).get(&chat).cloned();
    h!(
        r#"<div class="col g16 p12">{}{}</div>"#,
        each(chats::messages(chat, 200), |m| {
            let mode = m.s("mode");
            let meta = format!(
                "{}{}",
                if mode.is_empty() { String::new() } else { format!("{}{} · ", mode[..1].to_uppercase(), &mode[1..]) },
                stamp_at(m.f("ts"), "%H:%M")
            );
            let who = db::display(tid, m.s("who"));
            if m.s("who") == "You" { yours(&m, &meta) } else { theirs(&m, avatar(m.s("who"), 26, "", &who), &who, &meta) }
        }),
        each(typing, |t| dots(&format!("{} is replying…", db::display(tid, &t))))
    )
}

/// A new group chat.
pub fn dlg(p: &[&str]) -> Res<Reply> {
    let [tid, how] = p else { return Err(NONE.into()) };
    let t = there("teams", super::id(tid))?;
    dialog(
        384,
        0,
        h!(
            r#"<h2>Create group chat</h2>{}{}<div class="row right">{}{}</div>"#,
            input("name", "Chat name", "").a("autofocus", ""),
            each(chats::members_of(&t), |m| check("who", &db::labelled(t.id(), &m), true).value(&m).into_html()),
            btn("Cancel", "").flat().js("close"),
            btn("Create", "").post(format!("/do/chat/new/{}/{how}", t.id()))
        ),
    )
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    match p {
        ["send", chat] => {
            let c = there("chats", super::id(chat))?;
            let text = take(r, "text");
            if !text.is_empty() {
                let mode = Some(r.s("mode")).filter(|m| ["do", "delegate"].contains(m)).unwrap_or("ask");
                chats::post(c.id(), &text, mode);
            }
            Ok(Do::new().clear(&["text"]))
        }
        ["new", tid, how] => {
            let t = there("teams", super::id(tid))?;
            let who: Vec<String> = r.all("who").into_iter().filter(|w| chats::members_of(&t).contains(w)).collect();
            if r.s("name").is_empty() || who.len() < 2 {
                return Err("Give it a name and pick at least two members.".into());
            }
            let c = chats::create(t.id(), r.s("name"), &who, "group");
            let pop = *how == "pop";
            Ok(Do::new().close().root(if pop { "chatwin" } else { "chatpanel" }, url(t.id(), c, pop)))
        }
        _ => Err(NONE.into()),
    }
}

// ----- the assistant: one chat for the whole Studio -----

fn talk() -> Html {
    let rows = helper::messages(200);
    let busy = selfupdate::busy();
    h!(
        r#"<div class="col g16 p12">{}{}{}{}</div>"#,
        when(rows.is_empty(), || h!(
            r#"<div class="muted t13 p8">Try: “How are my teams doing?”, “Add a second developer to My_Team”, “Call fw-developer Asha”, “Create an HR team for recruitment”, “Start My_Team”.</div>"#
        )),
        each(&rows, |m| {
            let at = stamp_at(m.f("ts"), "%H:%M");
            let own = m.s("who") == "Assistant";
            if m.s("who") == "You" {
                yours(m, &at)
            } else {
                theirs(
                    m,
                    badge_icon(if own { "smart_toy" } else { "bolt" }, 26, "var(--hover)", "var(--ink2)"),
                    if own { "Assistant" } else { "Done by the app" },
                    &at,
                )
            }
        }),
        each(helper::asks(), |a| h!(
            r#"<div class="panel col p16" style="border-color:var(--ask);background:var(--askbg)"><div class="t14 pre any">{}</div><div class="row">{}{}</div></div>"#,
            a.text,
            btn("Do it", "check").post(format!("/do/assistant/yes/{}", a.id)),
            btn("No", "close").cls("outline").post(format!("/do/assistant/no/{}", a.id))
        )),
        if helper::typing() || busy.is_some() {
            dots(&format!("Assistant is {}…", busy.unwrap_or("thinking")))
        } else {
            when(selfupdate::pending().is_some(), || {
                h!(
                    r#"<div class="row">{}{}</div>"#,
                    btn("Apply change", "build").post("/do/assistant/apply"),
                    btn("Discard", "").cls("flat dim").post("/do/assistant/discard")
                )
            })
        }
    )
}

pub fn assistant() -> Res<Reply> {
    full(
        "Studio assistant",
        "assistant",
        2,
        h!(
            r#"<div class="col g12 fill w100" style="max-width:900px;margin:0 auto;padding:20px 24px 16px"><div class="row nw g12 no-shrink">{}<div class="col g0"><h1>Studio assistant</h1><div class="muted t13">Ask about your teams, or tell it what to do: create a team, add or rename teammates, give work, start or pause a team, switch auto-approval.</div></div></div>
<div class="panel chat fill scroll" data-bottom>{}</div><div class="col no-shrink" data-form><div class="shots"></div><div class="row nw low">{}{}{}</div></div>
<div class="row no-shrink nw"><span class="muted t11 grow">Each message uses the assistant once (about 5–15K tokens). It can't delete anything or trust folders, and asks you before it approves, answers or creates a team. To change the Studio itself, ask e.g. “add a button that…”.</span>{}</div></div>"#,
            badge_icon("smart_toy", 40, "var(--hover)", "var(--ink2)"),
            live("talk", talk()),
            area("text", "", "").a("rows", "1").a("aria-label", "Message").ph("Ask or tell the assistant…").a("data-enter", "").cls("grow").a("autofocus", ""),
            pics_button("studio", true),
            btn("", "arrow_forward").tip("Send").a("data-main", "").post("/do/assistant/send"),
            btn("Undo last Studio change", "undo").cls("flat small dim").tip("Restore the code from the latest backup").post("/do/assistant/undo")
        ),
    )
}

pub fn assistant_act(p: &[&str], r: &Form) -> Res<Do> {
    let d = Do::new();
    match p {
        ["send"] if helper::typing() => Err("Wait for its answer first.".into()),
        ["send"] => {
            let text = take(r, "text");
            if !text.is_empty() {
                helper::post(&text);
            }
            Ok(d.clear(&["text"]))
        }
        [yes @ ("yes" | "no"), id] => {
            helper::decide(id, *yes == "yes")?;
            Ok(d)
        }
        ["apply"] => {
            selfupdate::run_bg(selfupdate::apply);
            Ok(d)
        }
        ["undo"] => {
            selfupdate::run_bg(selfupdate::undo);
            Ok(d)
        }
        ["discard"] => {
            selfupdate::discard();
            helper::say("app", "Discarded the proposed change.");
            Ok(d)
        }
        _ => Err(NONE.into()),
    }
}
