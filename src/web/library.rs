//! The Skill library: downloaded and checked skills, ready for any team; and projects with skills on GitHub.
use super::{Do, Form, NONE, Reply, common::*, confirm, dialog, html::*, live, page as page_, skills as sk, there};
use crate::{
    alts::{self, Draft, LIB, NEW},
    db, scan, skills, team as T,
    util::*,
};
use std::sync::Mutex;

const AT: &str = "team=0&slot=_new";
const CARDS: &str = "display:grid;grid-template-columns:repeat(auto-fill,minmax(300px,1fr));gap:14px";
const THREE: &str = "line-height:1.45;display:-webkit-box;-webkit-line-clamp:3;-webkit-box-orient:vertical;overflow:hidden;min-height:38px";

/// Asking GitHub for the trending list: now, and what went wrong last time.
static ASKING: Mutex<(bool, String)> = Mutex::new((false, String::new()));

fn state(x: &Draft) -> &'static str {
    if !x.blocked.is_empty() {
        "blocked"
    } else if scan::digest_seen(&x.folder) == x.digest {
        "ok"
    } else {
        "changed"
    }
}

pub fn about(x: &Draft) -> String {
    if !x.why.is_empty() {
        return x.why.clone();
    }
    T::frontmatter(&x.folder.join("SKILL.md")).0.get("description").map_or(String::new(), |d| d.trim_matches(['"', '\'']).into())
}

/// The top of a skill's card: shield, name, score.
fn top(x: &Draft, st: &str, more: Html) -> Html {
    let (color, _, word) = sk::security(st);
    h!(
        r#"<div class="row nw"><span title="{}. 0 is safest, 100 is riskiest">{}</span><span class="b trunc grow" title="{}">{}</span>{}{}</div><div class="tx2 t13" style="{}">{}</div>{}"#,
        word,
        icon("shield", 22, color),
        x.name,
        x.name,
        sk::score_badge(&x.result, color),
        more,
        THREE,
        about(x),
        sk::source_tag(&x.source)
    )
}

fn waiting(rows: &[(Draft, &'static str)]) -> Html {
    let ok = rows.iter().filter(|x| x.1 == "ok").count();
    h!(
        r#"<div class="panel col g12" style="padding:16px 18px"><div class="row">{}<span class="b sp">Waiting for your OK · {}</span>{}{}</div>
<div class="muted t12">Downloaded from GitHub and security-checked, but not in your library yet. Read each one, then add it or discard it. Teams can't use it until you add it.</div><div style="{}">{}</div></div>"#,
        icon("pending_actions", 24, "var(--ask)"),
        rows.len(),
        when(ok > 0, || btn(&format!("Add {ok} that passed"), "done_all").cls("small").post("/do/library/approve").into_html()),
        btn("Discard all", "").cls("flat small dim").post("/do/library/discardall"),
        CARDS,
        each(rows, |(x, st)| h!(
            r#"<div class="col p12" style="border-radius:7px;background:var(--hover);border:1px solid var(--line)">{}{}<div class="row" style="margin-top:auto">{}{}<span class="sp"></span>{}</div></div>"#,
            top(x, st, Html::default()),
            when(*st != "ok", || h!(
                r#"<div class="warn t12 any">{}</div>"#,
                if x.blocked.is_empty() { "Changed after the check".to_string() } else { format!("Failed: {}", x.blocked) }
            )),
            when(*st == "ok", || btn("Add to library", "add").cls("small").post(format!("/do/library/approve?id={}", quote(&x.id, ""))).into_html()),
            btn("Discard", "").cls("flat small dim").post(format!("/do/library/discard?id={}", quote(&x.id, ""))),
            btn("Read", "").cls("flat small").dlg(format!("/dlg/library/read?id={}", quote(&x.id, "")))
        ))
    )
}

fn card(x: &Draft, st: &str, inside: &[&str]) -> Html {
    let id = quote(&x.id, "");
    let more = menu(
        &format!("m-{}", x.id),
        ibtn("more_horiz", "More").cls("small"),
        h!(
            "{}{}",
            item("Check again", "refresh").post(format!("/do/library/rescan?id={id}")),
            item("Delete from library", "delete_outline").dlg(format!("/dlg/library/remove?id={id}"))
        ),
    );
    h!(
        r#"<div class="panel col p16">{}<div class="muted t12 trunc">{}</div><div class="row" style="margin-top:auto">{}<span class="sp"></span>{}</div></div>"#,
        top(x, st, more),
        if inside.is_empty() { "Not in a team yet".to_string() } else { format!("In {}", inside.join(", ")) },
        if st == "ok" {
            btn("Add to team", "add").cls("small").dlg(format!("/dlg/library/give?id={id}")).into_html()
        } else {
            h!(r#"<span class="warn t14">{}</span>"#, if st == "blocked" { "Can't be added" } else { "Check it again first" })
        },
        btn("Read", "").cls("flat small").dlg(format!("/dlg/library/read?id={id}"))
    )
}

fn round(label: &str, on: bool, set: String) -> W {
    btn(label, "").cls(if on { "small" } else { "outline dim small" }).sty("border-radius:7px").q(set)
}

pub fn page(r: &Form) -> Res<Reply> {
    let all: Vec<(Draft, &str)> = alts::all(LIB, NEW)
        .into_iter()
        .map(|x| {
            let s = state(&x);
            (x, s)
        })
        .collect();
    let (wait, mut rows): (Vec<_>, Vec<_>) = all.into_iter().partition(|x| x.0.pending);
    rows.sort_by(|a, b| (a.1 == "blocked", &a.0.name).cmp(&(b.1 == "blocked", &b.0.name)));
    let (hot, q) = (r.s("view") == "hot", r.s("q").to_lowercase());
    let (job, note, missing) = (alts::job(LIB, NEW), alts::note(LIB, NEW), alts::starters_missing().len());
    let ask = |how: &str, text: &str, ic: &str| btn(text, ic).outline().dlg(format!("/dlg/skills/ask/{how}?{AT}"));
    let ways = match &job {
        Some(j) => spinner(j),
        None => h!(
            "{}{}{}{}{}{}",
            ask("link", "Use a link", "link"),
            ask("find", "Search GitHub", "travel_explore"),
            ask("create", "Create with Claude", "auto_awesome"),
            btn("From this PC", "computer").outline().post(format!("/do/skills/pc?{AT}")),
            btn("From a team", "group").outline().dlg("/dlg/library/team"),
            when(missing > 0, || {
                btn(&format!("Get {missing} starter skills"), "download").post("/do/library/starters")
                .tip("Well-known skills from anthropics/skills and obra/superpowers. Takes a few minutes and uses no Claude tokens. They wait for your OK before they are in the library").into_html()
            })
        ),
    };
    let tab = |on: bool, text: String, set: &str| {
        h!(
            r#"<button type="button" class="sb link" aria-pressed="{}" style="background:none;border:0;padding:0 0 8px;border-bottom:2px solid {};color:{}" data-q="{}">{}</button>"#,
            on.to_string(),
            if on { "var(--ink)" } else { "transparent" },
            if on { "var(--ink)" } else { "var(--mut)" },
            set,
            text
        )
    };
    page_(
        "Skill library",
        "library",
        2,
        h!(
            r#"<div><h1>Skill library</h1><div class="muted">Skills that are downloaded and security-checked on this PC, ready to add to any team.</div></div>{}{}<div class="row">{}{}</div>{}"#,
            live(
                "lib-top",
                h!(
                    r#"<div class="col g16"><div class="row">{}</div>{}{}</div>"#,
                    ways,
                    each(note.lines().filter(|l| !l.is_empty()), |l| h!(r#"<div class="warn t12 any sel">{}</div>"#, l)),
                    when(!wait.is_empty(), || waiting(&wait))
                )
            ),
            live(
                "lib-tabs",
                h!(
                    r#"<div class="row g24" style="border-bottom:1px solid var(--line)">{}{}</div>"#,
                    tab(!hot, format!("My library ({})", rows.len()), "view="),
                    tab(hot, "Trending on GitHub".into(), "view=hot")
                )
            ),
            live(
                "lib-filter",
                if hot {
                    sorts(r)
                } else {
                    let n = |s: &str| rows.iter().filter(|x| x.1 == s).count();
                    h!(
                        r#"<div class="row">{}</div>"#,
                        each([("All", rows.len()), ("Passed", n("ok")), ("Failed", n("blocked"))], |(l, n)| round(
                            &format!("{l}  {n}"),
                            r.or("show", "All") == l,
                            format!("show={l}")
                        )
                        .into_html())
                    )
                }
            ),
            input("q", "", r.s("q")).a("aria-label", "Search").ph("Search skills…").cls("ml").sty("width:256px").q("q"),
            live(
                "lib-list",
                if hot {
                    trending(r, &rows, &q, job.is_some())
                } else {
                    let teams: Vec<(String, Vec<String>)> = db::q("SELECT name, path FROM teams WHERE solo=0 ORDER BY name", [])
                        .iter()
                        .map(|t| (t.s("name").into(), skills::installed(t.s("path"))))
                        .collect();
                    let show: Vec<_> = rows.iter().filter(|(x, st)| match r.s("show") {
                "Passed" => *st == "ok",
                "Failed" => *st == "blocked",
                _ => true,
            } && format!("{} {} {}", x.name, about(x), x.source).to_lowercase().contains(&q)).collect();
                    h!(
                        r#"{}<div style="{}">{}</div>"#,
                        when(show.is_empty(), || h!(
                            r#"<div class="muted">{}</div>"#,
                            if rows.is_empty() { "The library is empty. Get the starter skills, or add your own." } else { "Nothing found." }
                        )),
                        CARDS,
                        each(show, |(x, st)| card(x, st, &teams.iter().filter(|t| t.1.contains(&x.name)).map(|t| t.0.as_str()).collect::<Vec<_>>()))
                    )
                }
            )
        ),
    )
}

// ----- trending -----

/// Gets the list in the background (kept for a day).
fn ask_github(again: bool) {
    {
        let mut a = lock(&ASKING);
        if a.0 {
            return;
        }
        *a = (true, String::new());
    }
    std::thread::spawn(move || {
        let got = guarded(|| skills::trending(again)).and_then(|x| x);
        *lock(&ASKING) = (false, got.err().unwrap_or_default());
    });
}

fn sorts(r: &Form) -> Html {
    let (data, by) = (skills::trending_saved(), r.or("sort", "per_day"));
    let old = now() - data["at"].as_f64().unwrap_or(0.0) > 86400.0;
    if old && lock(&ASKING).1.is_empty() {
        ask_github(false);
    }
    let (busy, error) = lock(&ASKING).clone();
    h!(
        r#"<div class="row">{}{}{}{}{}</div>"#,
        when(!error.is_empty(), || h!(r#"<div class="warn t14 any w100">Could not get the list. {}</div>"#, error)),
        round("Rising fastest", by == "per_day", "sort=".into()).tip("Most stars per day on average since the project began"),
        round("Most stars", by == "stars", "sort=stars".into()),
        when(data.is_object(), || small(&format!("Updated {}", stamp_at(data["at"].as_f64().unwrap_or(0.0), "%d %b, %H:%M")))),
        if busy { spinner("Asking GitHub…") } else { ibtn("refresh", "Update the list").cls("small").post("/do/library/trending").into_html() }
    )
}

fn trending(r: &Form, mine: &[(Draft, &str)], q: &str, busy: bool) -> Html {
    let (data, by) = (skills::trending_saved(), r.or("sort", "per_day"));
    let t = |x: &serde_json::Value, k: &str| x[k].as_str().unwrap_or("").to_string();
    let mut found: Vec<_> = data["repos"].as_array().cloned().unwrap_or_default();
    found.retain(|x| format!("{} {}", t(x, "repo"), t(x, "about")).to_lowercase().contains(q));
    found.sort_by_key(|x| std::cmp::Reverse(x[by].as_i64().unwrap_or(0)));
    let n = r.i("n").max(24) as usize;
    h!(
        r#"<div class="col g12"><div class="muted t12">Projects with skills and {}+ stars. Many stars don't make a skill safe: each one you choose is scanned first, and a failed one can't be added to a team. Uses no Claude tokens.</div>{}<div style="{}">{}</div>{}</div>"#,
        fmt(skills::min_stars()),
        when(found.is_empty() && data.is_object(), || h!(r#"<div class="muted">Nothing found.</div>"#)),
        CARDS,
        each(found.iter().take(n), |x| {
            let (repo, text) = (t(x, "repo"), t(x, "about"));
            let url = format!("https://github.com/{repo}");
            let have = mine.iter().filter(|m| m.0.source.starts_with(&format!("{url}/tree/"))).count();
            h!(
                r#"<div class="panel col p16"><div class="row nw"><span class="b trunc grow" title="{}">{}</span><span class="mono t12 no-shrink" style="color:var(--ink2)">★ {}</span></div><div class="tx2 t13" style="{}" title="{}">{}</div>
<div class="row nw g4 t12">{}<a class="trunc" style="color:var(--ink2)" target="_blank" rel="noopener noreferrer" href="{}">Open on GitHub</a></div><div class="muted t12">About {} new stars a day{}</div><div style="margin-top:auto">{}</div></div>"#,
                repo,
                repo,
                fmt(x["stars"].as_i64().unwrap_or(0)),
                THREE,
                text,
                if text.is_empty() { "No description" } else { &text },
                icon("open_in_new", 13, "var(--ink2)"),
                url,
                fmt(x["per_day"].as_i64().unwrap_or(0)),
                if have > 0 { format!(" · {have} in your library") } else { String::new() },
                btn("Choose skills", "checklist").cls("small").off(busy).post(format!("/do/skills/get/link?{AT}&link={}", quote(&url, ""))).tip(if busy {
                    "Wait until the current download is finished."
                } else {
                    ""
                })
            )
        }),
        when(found.len() > n, || h!("<div>{}</div>", btn(&format!("Show more ({})", found.len() - n), "").flat().q(format!("n={}", n + 24))))
    )
}

// ----- windows -----

fn one(r: &Form) -> Res<Draft> {
    alts::all(LIB, NEW).into_iter().find(|x| x.id == r.s("id")).ok_or("That skill is no longer in the library.".into())
}

pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    let cancel = btn("Cancel", "").flat().js("close");
    match p {
        ["read"] => {
            let x = one(r)?;
            dialog(
                870,
                0,
                h!(
                    r#"<h2>{}</h2><div class="muted t12 any sel">{}</div><div class="t14">Checked {}{}</div>{}{}{}{}"#,
                    x.name,
                    x.source,
                    stamp_at(x.at, "%d %b %Y, %H:%M"),
                    if x.blocked.is_empty() { String::new() } else { format!(". Failed: {}.", x.blocked) },
                    eyebrow("Findings"),
                    sk::findings(&x.result),
                    sk::skill_text(&x.folder),
                    foot(btn("Close", "").flat().js("close").into_html())
                ),
            )
        }
        ["remove"] => {
            let x = one(r)?;
            confirm(
                &format!("Delete {} from the library?", x.name),
                h!(r#"<div class="tx2 t14">Teams that already have it keep it. This copy can't be restored, but you can add it again.</div>"#),
                btn("Delete", "").cls("red").post(format!("/do/library/discard?id={}", quote(&x.id, ""))),
                "Cancel",
            )
        }
        ["team"] => {
            let have: Vec<(String, String)> = db::q("SELECT id, name, path FROM teams WHERE solo=0 ORDER BY name", [])
                .iter()
                .flat_map(|t| {
                    skills::installed(t.s("path")).into_iter().map(|n| (format!("{}/{n}", t.id()), format!("{n} ({})", t.s("name")))).collect::<Vec<_>>()
                })
                .collect();
            dialog(
                544,
                0,
                h!(
                    r#"<h2>Copy a skill from a team</h2><div class="muted t12">A copy is scanned and put in the library. The team keeps its own.</div>{}<div class="row">{}{}</div>"#,
                    select("skill", "Skill", &have, ""),
                    btn("Copy and scan", "").off(have.is_empty()).post("/do/library/copy"),
                    cancel
                ),
            )
        }
        ["give"] => {
            let x = one(r)?;
            let teams: Vec<(String, String)> =
                db::q("SELECT id, name FROM teams WHERE solo=0 ORDER BY name", []).iter().map(|t| (t.id().to_string(), t.s("name").to_string())).collect();
            let first = teams.first().ok_or("Create a team first.")?.0.clone();
            let tid = there("teams", super::id(r.or("team", &first)))?.id();
            dialog(
                544,
                0,
                h!(
                    r#"<h2>Add {} to a team</h2>{}<div class="t14">For which teammates?</div>{}<div class="muted t12">They can use it from their next task.</div><div class="row">{}{}</div>"#,
                    x.name,
                    select("to", "Team", &teams, &tid.to_string()).q("team"),
                    live(
                        "give",
                        h!(
                            r#"<input type="hidden" name="team" value="{}">{}"#,
                            tid,
                            each(T::agents(db::get_team(tid).s("path")), |a| {
                                let has = skills::of_agent(&a.file).contains(&x.name);
                                check("agents", &format!("{}{}", db::labelled(tid, &a.name), if has { " (has it)" } else { "" }), has)
                                    .value(&a.name)
                                    .off(has)
                                    .into_html()
                            })
                        )
                    ),
                    btn("Add", "").post(format!("/do/library/give?id={}", quote(&x.id, ""))),
                    cancel
                ),
            )
        }
        _ => Err(NONE.into()),
    }
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let d = Do::new();
    let scanner = || scan::exe().map(|_| ()).ok_or(scan::MISSING.to_string());
    match p {
        ["approve"] => {
            let ids = if r.has("id") {
                vec![r.s("id").to_string()]
            } else {
                alts::all(LIB, NEW).iter().filter(|x| x.pending && state(x) == "ok").map(|x| x.id.clone()).collect()
            };
            let (done, bad): (Vec<_>, Vec<_>) = ids.iter().map(|i| alts::approve(i)).partition(Result::is_ok);
            let d = if done.is_empty() { d } else { d.ok(&format!("{} skill(s) added to your library.", done.len())) };
            Ok(bad.into_iter().filter_map(Result::err).fold(d, |d, e| d.warn(&e)))
        }
        ["discard"] => {
            alts::discard(LIB, NEW, &one(r)?.id);
            Ok(d.close())
        }
        ["discardall"] => {
            let ids: Vec<String> = alts::all(LIB, NEW).into_iter().filter(|x| x.pending).map(|x| x.id).collect();
            ids.iter().for_each(|i| alts::discard(LIB, NEW, i));
            Ok(d.say(&format!("{} discarded.", ids.len())))
        }
        ["rescan"] => {
            scanner()?;
            alts::rescan_bg(&one(r)?.id);
            Ok(d)
        }
        ["starters"] => {
            scanner()?;
            alts::starters_bg();
            Ok(d)
        }
        ["copy"] => {
            let (tid, name) = r.s("skill").split_once('/').ok_or("Choose a skill.")?;
            scanner()?;
            alts::from_team_bg(there("teams", super::id(tid))?.id(), name);
            Ok(d.close())
        }
        ["give"] => {
            let t = there("teams", r.i("team"))?;
            let done = alts::give(r.s("id"), t.id(), &r.all("agents"))?;
            Ok(d.close().ok(&format!("{}: {done}", t.s("name"))))
        }
        ["trending"] => {
            ask_github(true);
            Ok(d)
        }
        _ => Err(NONE.into()),
    }
}
