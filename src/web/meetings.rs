//! Meetings of a team, or of the leads of a group. Logic: meetings.rs.
use super::{Do, Form, NONE, Reply, common::*, dialog, html::*, live, page as page_, there};
use crate::{db, meetings, team as T, util::*};

/// `who`: ("team id/agent", label).
pub fn form(team: i64, group: i64, who: &[(String, String)], picked: &[String], title: &str) -> Html {
    h!(
        r#"<div class="col g12" data-form><div class="b">{}</div><div class="row low g12">{}{}{}{}</div>{}<div>{}</div></div>"#,
        title,
        select("kind", "Type", &same(meetings::KINDS.map(|k| k.0)), "standup").sty("width:160px"),
        multi("who", "Attendees (max 4 recommended)", who, picked).cls("grow").sty("min-width:240px"),
        number("rounds", "Rounds", 2, 1, 4).sty("width:96px"),
        number("cap", "Token cap", 150_000, 10_000, 0).a("step", "10000").sty("width:144px").tip("The meeting stops when it has used this many tokens"),
        area("agenda", "Agenda", "").ph("What should they discuss and decide?"),
        btn("Start meeting", "groups").post(format!("/do/meetings/new?team={team}&group={group}"))
    )
}

pub fn dlg(p: &[&str]) -> Res<Reply> {
    let [tid] = p else { return Err(NONE.into()) };
    let t = there("teams", super::id(tid))?;
    let who: Vec<(String, String)> =
        std::iter::once("lead".to_string()).chain(T::names(t.s("path"))).map(|n| (format!("{}/{n}", t.id()), db::labelled(t.id(), &n))).collect();
    let picked: Vec<String> = who.iter().take(4).map(|w| w.0.clone()).collect();
    dialog(
        730,
        0,
        h!(
            r#"{}{}<div class="panel p16">{}</div>"#,
            head_row("Meetings"),
            each(db::q("SELECT * FROM meetings WHERE team_id=? ORDER BY id DESC LIMIT 10", [t.id()]), |m| h!(
                r#"<a class="t14 any" href="/meeting/{}">#{} {} ({}): {}</a>"#,
                m.id(),
                m.id(),
                m.s("kind"),
                m.s("status"),
                head(m.s("agenda"), 80)
            )),
            form(t.id(), 0, &who, &picked, "New meeting")
        ),
    )
}

pub fn page(id: i64) -> Res<Reply> {
    let m = there("meetings", id)?;
    let back = if m.i("team_id") > 0 { format!("/team/{}", m.i("team_id")) } else { format!("/group/{}", m.i("group_id")) };
    let on = ["running", "stopping"].contains(&m.s("status"));
    page_(
        &format!("Meeting #{id}"),
        "",
        2,
        h!(
            r#"<div><a href="{}">← back</a><h1 class="b t20 mt8">Meeting #{}: {}</h1><div class="pre any">Agenda: {}</div></div>{}<div class="row low" data-form>{}{}{}</div>"#,
            back,
            id,
            m.s("kind"),
            m.s("agenda"),
            live(
                "meet",
                h!(
                    r#"<div class="col g12"><div class="tx2">Status: {} · Tokens: {} of {}</div>{}{}{}</div>"#,
                    m.s("status"),
                    fmt(meetings::tokens(id)),
                    fmt(m.i("token_cap")),
                    each(m.json("transcript").as_array().into_iter().flatten(), |e| {
                        let who = e["who"].as_str().unwrap_or("");
                        h!(
                            r#"<div class="panel p12" style="{}"><div class="b t14">{}</div>{}</div>"#,
                            if who == "You" { "background:#13233A" } else { "" },
                            who,
                            markdown(e["text"].as_str().unwrap_or(""))
                        )
                    }),
                    when(on, || dots("The meeting is running…")),
                    when(!m.s("minutes").is_empty(), || h!(r#"<div class="panel p16"><div class="b t18">Minutes</div>{}</div>"#, markdown(m.s("minutes"))))
                )
            ),
            input("text", "Join in: agents see this on their next turn", "").cls("grow").a("data-enter", ""),
            btn("Say", "").a("data-main", "").post(format!("/do/meetings/say/{id}")),
            btn("End early → minutes", "").flat().post(format!("/do/meetings/stop/{id}"))
        ),
    )
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    match p {
        ["new"] => {
            let who: Vec<(i64, String)> = r.all("who").iter().filter_map(|w| w.split_once('/')).map(|(t, n)| (super::id(t), n.to_string())).collect();
            if who.is_empty() || r.s("agenda").is_empty() {
                return Err("Pick attendees and write an agenda.".into());
            }
            if !meetings::KINDS.iter().any(|(k, _)| *k == r.s("kind")) {
                return Err("Choose a type.".into());
            }
            let id = meetings::create(r.s("kind"), r.s("agenda"), &who, r.i("team"), r.i("group"), r.i("rounds").clamp(1, 4), r.i("cap").max(10_000));
            meetings::start(id);
            Ok(Do::new().go(format!("/meeting/{id}")))
        }
        ["say", id] => {
            if !r.s("text").is_empty() {
                meetings::say(there("meetings", super::id(id))?.id(), "You", r.s("text"));
            }
            Ok(Do::new().clear(&["text"]))
        }
        ["stop", id] => {
            meetings::stop(super::id(id));
            Ok(Do::new())
        }
        _ => Err(NONE.into()),
    }
}
