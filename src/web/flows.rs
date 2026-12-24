//! Create flow: an animated flow diagram of a team or of the whole Studio, saved as one HTML file to present.
use super::{Do, Form, NONE, Reply, common::*, dialog, html::*};
use crate::{db, flows, util::*};
use std::path::PathBuf;

const FROM_DATA: &str = "data";

pub fn dlg(r: &Form) -> Res<Reply> {
    if r.has("made") {
        return made(&the_file(r)?);
    }
    let mut teams = vec![("0".to_string(), "The whole Studio".to_string())];
    teams.extend(db::q("SELECT id, name FROM teams WHERE hidden=0 ORDER BY name", []).iter().map(|t| (t.id().to_string(), t.s("name").to_string())));
    let card = |k: &str, ic: &str, name: &str, text: &str| {
        h!(
            r#"<label class="kindcard{}"><input type="radio" name="how" value="{}" data-kind{}><div class="row nw">{}<span class="b t14">{}</span></div><div class="muted t12">{}</div></label>"#,
            if k == FROM_DATA { " on" } else { "" },
            k,
            Html(if k == FROM_DATA { " checked" } else { "" }.into()),
            icon(ic, 20, "#9d9dff"),
            name,
            text
        )
    };
    dialog(
        610,
        0,
        h!(
            r#"<div class="row nw g12">{}<div><h2>Create flow</h2><div class="muted t14">An animated, step-by-step flow to present. Saved as one HTML file.</div></div></div>{}<div class="row g12" style="align-items:stretch">{}{}</div>
<div class="col g4" data-show="how=own">{}<div data-echo="/part/flow" data-on="team"></div><div data-show="maker!=flowstory" class="col g4">{}{}</div><div data-show="maker=flowstory">{}</div></div><div class="row right">{}{}</div>"#,
            badge_icon("schema", 40, "rgba(108,108,240,.18)", "#9d9dff"),
            select("team", "Flow of", &teams, r.or("team", "0")),
            card(FROM_DATA, "bolt", "From Studio data", "Free and instant: the real setup, agents and review flow"),
            card("own", "edit_note", "Describe your own", "The lead designs it from your words. Uses tokens"),
            area("text", "What should the flow show?", "")
                .ph("e.g. OTA update: app → cloud → device → verify → reboot, with an error flow when the signature check fails"),
            input("style", "Style reference (optional): an HTML flow file to match", &db::setting("flow_style")).ph(if cfg!(windows) {
                r"e.g. C:\Users\you\Downloads\My_Flow.html"
            } else {
                "e.g. /home/you/Downloads/My_Flow.html"
            }),
            small("Claude writes a full page: one run, usually 40,000 to 120,000 tokens."),
            small("The lead designs it: one run, usually 10,000 to 40,000 tokens."),
            btn("Close", "").flat().js("close"),
            btn("Create flow", "schema").post("/do/flow/make")
        ),
    )
}

/// Who can design it: depends on the team's skills.
pub fn makers(r: &Form) -> Html {
    let mut opts = vec![
        ("page".to_string(), "Claude writes the whole page (works offline)".to_string()),
        ("flowstory".into(), "FlowStory player (needs internet when opened)".into()),
    ];
    opts.extend(flows::page_skills(r.i("team")).into_iter().map(|k| (format!("skill:{k}"), format!("Claude with skill: {k}"))));
    select("maker", "Designed by", &opts, "page").into_html()
}

fn the_file(r: &Form) -> Res<PathBuf> {
    let name = if r.has("made") { r.s("made") } else { r.s("name") };
    let p = flows::folder().join(name);
    // only a file of the flows folder itself
    if name_of(&p) == name && name.ends_with(".html") && p.is_file() { Ok(p) } else { Err("That flow file is gone.".into()) }
}

fn made(p: &std::path::Path) -> Res<Reply> {
    let name = name_of(p);
    let q = quote(&name, "");
    dialog(
        560,
        0,
        h!(
            r#"<div class="row nw">{}<h2>Flow created</h2></div><div class="mono muted t11 any sel">{}</div><div class="row">{}<a class="btn outline" download href="/file/flow?name={}">{}Download</a>{}</div>{}<div class="row right">{}</div>"#,
            icon("check_circle", 22, "#3DD68C"),
            p.to_string_lossy().into_owned(),
            btn("Open in browser", "open_in_new").post(format!("/do/flow/open?name={q}")),
            q,
            icon("download", 20, ""),
            btn("Open folder", "folder_open").flat().post("/do/flow/folder"),
            small(if name.contains("_page_") {
                "Opens in any browser."
            } else {
                "Opens in any browser. It needs the internet, because the player loads from noyitz.github.io."
            }),
            btn("Close", "").flat().js("close")
        ),
    )
}

pub fn file(r: &Form) -> Res<Reply> {
    let p = the_file(r)?;
    Ok(Reply::File { kind: "text/html; charset=utf-8", name: name_of(&p), body: std::fs::read(&p).map_err(|e| e.to_string())? })
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    match p {
        ["make"] => {
            let (tid, text, maker) = (r.i("team"), r.s("text"), r.or("maker", "page"));
            let own = r.s("how") == "own";
            if own && text.is_empty() {
                return Err("Write what the flow should show.".into());
            }
            let path = if own && maker != "flowstory" {
                let style = r.path("style");
                db::set_setting("flow_style", &style);
                flows::custom_page(tid, text, &style, maker.strip_prefix("skill:").unwrap_or(""))?
            } else {
                let d = if own {
                    flows::custom_diagram(tid, text)?
                } else if tid > 0 {
                    flows::team_diagram(super::there("teams", tid)?.id())
                } else {
                    flows::studio_diagram()
                };
                flows::save(&d, &db::team(tid).map_or("The whole Studio".to_string(), |t| t.s("name").into()))?
            };
            Ok(Do::new().dlg(format!("/dlg/flow?made={}", quote(&name_of(&path), ""))))
        }
        ["open"] => {
            super::open(&the_file(r)?.to_string_lossy());
            Ok(Do::new())
        }
        ["folder"] => {
            super::open(&flows::folder().to_string_lossy());
            Ok(Do::new())
        }
        _ => Err(NONE.into()),
    }
}
