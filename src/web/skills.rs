//! Choosing, checking and replacing skills: the shields, the security windows, and the ways to get a skill.
use super::{Do, Form, NONE, Reply, common::*, confirm, dialog, html::*, live, named_dialog, there};
use crate::{alts, alts::Draft, db, scan, scan::Check, skills, team as T, util::*};
use serde_json::Value;
use std::path::Path;
use std::sync::Mutex;

/// A check's state: colour, its name, what it means.
pub fn security(state: &str) -> (&'static str, &'static str, &'static str) {
    match state {
        "ok" => ("var(--ok)", "Green", "Passed"),
        "blocked" => ("var(--bad)", "Red", "Failed"),
        "kept" => ("var(--ask)", "Orange", "Failed, you keep it"),
        "changed" => ("var(--ask)", "Orange", "Changed, check again"),
        "new" => ("var(--mut)", "Grey", "Not checked yet"),
        _ => ("var(--mut)", "Grey", "No skills"),
    }
}

pub fn score_badge(r: &Value, color: &str) -> Html {
    let n = r["score"].as_i64().map_or("–".to_string(), |n| n.to_string());
    h!(
        r#"<span class="tag" style="min-width:40px;justify-content:center;background:{};color:var(--bg);font-size:13px" title="Risk score: 0 is safest, 100 is riskiest">{}</span>"#,
        color,
        n
    )
}

fn pass_color(blocked: bool) -> &'static str {
    if blocked { "var(--bad)" } else { "var(--ok)" }
}

/// Where a skill came from; a GitHub one opens its page.
pub fn source_tag(text: &str) -> Html {
    if let Some(c) = re(r"^(?:From )?(https://github\.com/([\w.-]+/[\w.-]+)/tree/\S+)").captures(text) {
        return h!(
            r##"<span class="row nw g4 t12">{}<a class="trunc" style="color:var(--ink2)" target="_blank" rel="noopener noreferrer" href="{}" title="{}">GitHub · {}</a></span>"##,
            icon("open_in_new", 13, "var(--ink2)"),
            &c[1],
            text,
            &c[2]
        );
    }
    let ic = if text.starts_with("From this PC") {
        "computer"
    } else if text.is_empty() {
        "help_outline"
    } else {
        "edit_note"
    };
    let (say, tip) = if text.is_empty() { ("Source not recorded", "Added before the Studio saved this") } else { (text, text) };
    h!(r#"<span class="row nw g4 t12">{}<span class="muted trunc" title="{}">{}</span></span>"#, icon(ic, 13, "var(--mut)"), tip, say)
}

pub fn findings(r: &Value) -> Html {
    let issues = r["issues"].as_array().map_or(&[][..], Vec::as_slice);
    let t = |v: &Value| v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_string);
    let cover = r["coverage"].as_f64().unwrap_or(100.0);
    h!(
        "{}{}{}",
        when(cover < 100.0, || small(&format!("Only {cover:.0}% of its files could be checked completely."))),
        each(issues, |i| h!(
            r#"<div class="mono t12 any sel">{} · {} · {}:{} · {}</div>"#,
            t(&i["severity"]),
            t(&i["what"]),
            t(&i["file"]),
            t(&i["line"]),
            t(&i["text"])
        )),
        when(r.is_object() && issues.is_empty() && t(&r["error"]).is_empty(), || h!(r#"<div class="t14">Nothing found.</div>"#))
    )
}

/// The files and the SKILL.md as plain text on purpose: a downloaded file must not be able to show links or pictures.
pub fn skill_text(folder: &Path) -> Html {
    let names: Vec<String> = files(folder).iter().filter_map(|p| Some(p.strip_prefix(folder).ok()?.to_string_lossy().replace('\\', "/"))).collect();
    h!(r#"{}<div class="mono t12 pre any sel">{}</div>"#, small(head(&format!("Files: {}", names.join(", ")), 1500)), text_of(folder.join("SKILL.md")))
}

fn agent_of(tid: i64, name: &str) -> Option<T::Agent> {
    T::agents(db::get_team(tid).s("path")).into_iter().find(|a| a.name == name)
}

fn args(tid: i64, slot: &str, agent: &str) -> String {
    format!("team={tid}&slot={}&agent={}", quote(slot, ""), quote(agent, ""))
}

// ----- the shields -----

fn shield(state: &str, score: Option<i64>, url: String, text: &str) -> Html {
    let (color, name, word) = security(state);
    let tip = format!("{name}: {word}{}. Click for details", score.map_or(String::new(), |n| format!(", highest risk score {n} of 100")));
    let b = if text.is_empty() {
        ibtn("shield", &tip).cls("small")
    } else {
        btn(&format!("{text}{}", score.map_or(String::new(), |n| format!(" · {n}"))), "shield").outline().tip(&tip)
    };
    b.sty(&format!("--c:{color}")).dlg(url).into_html()
}

/// Beside an agent (or a team, if `agent` is ""): its worst skill's state, and the details on click.
pub fn button(tid: i64, agent: &str, text: &str) -> Html {
    let only = if agent.is_empty() { None } else { agent_of(tid, agent).map(|a| skills::of_agent(&a.file)) };
    let (state, score) = scan::worst(&scan::results(tid, only.as_deref()));
    shield(state, score, format!("/dlg/skills/security?{}", args(tid, "", agent)), text)
}

fn group_teams(gid: i64) -> Vec<db::Row> {
    db::q("SELECT id, name FROM teams WHERE group_id=? ORDER BY name", [gid]) // hidden ones too: they still work
}

pub fn group_button(gid: i64) -> Html {
    let rows: Vec<Check> = group_teams(gid).iter().flat_map(|t| scan::results(t.id(), None)).collect();
    let (state, score) = scan::worst(&rows);
    shield(state, score, format!("/dlg/skills/group/{gid}"), "")
}

/// What the user has to do, in plain words.
fn required(rows: &[Check]) -> Html {
    let todo = scan::required(rows);
    let line = |t: &str, ic: &str, c: &str| h!(r#"<div class="row nw top">{}<div class="t14">{}</div></div>"#, icon(ic, 18, c), t);
    h!(
        r#"<div class="t14 b">What is required</div>{}{}"#,
        each(&todo, |t| line(t, "error_outline", "var(--ask)")),
        when(todo.is_empty(), || line(
            if rows.is_empty() { "Nothing: there are no skills to check." } else { "Nothing. Every skill passed, or you decided to keep it." },
            "check_circle",
            "var(--ok)"
        ))
    )
}

// ----- the security check of a team or an agent -----

/// Scores of the team's skills, or of one agent's; for a failed one: find, create or keep. The user decides.
pub fn panel(tid: i64, agent: &str) -> Html {
    let a = agent_of(tid, agent);
    let only = a.as_ref().map(|a| skills::of_agent(&a.file));
    let busy = lock(&scan::BUSY).get(&tid).cloned();
    let rows = if let Some(b) = busy {
        spinner(&format!("Checking skills: {b}. Large ones take about a minute."))
    } else {
        let found = scan::results(tid, only.as_deref());
        if found.is_empty() {
            small("No skills to check.")
        } else {
            h!(
                "{}{}",
                required(&found),
                each(&found, |s| {
                    let (color, _, word) = security(s.state);
                    let who: Vec<String> = alts::users(tid, &s.name).into_iter().map(|a| a.name).collect();
                    let head = h!(
                        r#"{}<span class="b">{}</span><span class="t14">{}</span><span class="muted t12 trunc">Used by: {}</span>"#,
                        score_badge(&s.result, color),
                        s.name,
                        word,
                        if who.is_empty() { "no agent lists it".into() } else { who.join(", ") }
                    );
                    let kept = s.state == "kept";
                    fold(
                        &format!("sk-{}", s.name),
                        false,
                        head,
                        h!(
                            r#"<div class="col">{}{}{}{}</div>"#,
                            when(s.at > 0.0, || small(&format!("Checked {}", stamp_at(s.at, "%d %b %Y, %H:%M")))),
                            when(kept || s.state == "blocked", || h!(
                                r#"<div class="t14">Why it failed: {}. Read the findings: some are normal for what a skill does. Changing it is your choice.</div><div>{}</div>"#,
                                s.why,
                                btn(if kept { "Undo keep" } else { "Keep it" }, "check").cls("outline small").post(format!(
                                    "/do/skills/keep/{}?{}",
                                    if kept { 0 } else { 1 },
                                    args(tid, &s.name, "")
                                ))
                            )),
                            findings(&s.result),
                            if who.is_empty() {
                                small("No agent lists this skill, so there is nothing to change here.")
                            } else {
                                h!(r#"<div class="t14 b mt8">Change this skill</div>{}"#, options(tid, &s.name, agent))
                            }
                        ),
                    )
                })
            )
        }
    };
    h!(
        r#"<div class="col"><div class="row">{}<span class="b sp">Security check</span>{}</div>
<div class="muted t12">NVIDIA SkillSpector scans the skills. 0 is safest, 100 is riskiest. Over {}, or any CRITICAL finding, fails. It runs on this PC, uses no Claude tokens and changes nothing.</div>{}</div>"#,
        icon("security", 20, ""),
        btn(if agent.is_empty() { "Check skills" } else { "Check now" }, "shield").post(format!("/do/skills/check?{}", args(tid, "", agent))),
        scan::MAX_SCORE,
        rows
    )
}

/// Ways to get a skill (library, GitHub, create, link), and the scanned results to choose from. slot: the skill to change,
/// or alts::NEW to add one. Nothing changes until the user presses Use.
pub fn options(tid: i64, slot: &str, agent: &str) -> Html {
    let at = args(tid, slot, agent);
    let adding = slot == alts::NEW;
    let top = match alts::job(tid, slot) {
        Some(j) => spinner(&j),
        None => {
            let ask = |how: &str, text: &str, ic: &str| btn(text, ic).cls("outline small").dlg(format!("/dlg/skills/ask/{how}?{at}"));
            h!(
                r#"<div class="row">{}{}{}{}{}{}</div>"#,
                ask("link", "Use a link", "link"),
                ask("find", "Search GitHub", "travel_explore"),
                ask("create", "Create with Claude", "auto_awesome"),
                btn("From this PC", "computer").cls("outline small").post(format!("/do/skills/pc?{at}")),
                ask("library", "Library", "menu_book"),
                btn("Team's skills", "group").cls("outline small").dlg(format!("/dlg/skills/team?{at}"))
            )
        }
    };
    h!(
        r#"<div class="col">{}{}{}</div>"#,
        top,
        notes(tid, slot),
        each(alts::drafts(tid, slot), |x| {
            let bad = !x.blocked.is_empty();
            h!(
                r#"<div class="box col g4"><div class="row">{}<span class="b">{}</span><span class="t14 sp">{}</span>{}{}</div><div class="muted t12 any">{}{}</div>{}</div>"#,
                score_badge(&x.result, pass_color(bad)),
                x.name,
                if bad { "Failed, can't be used" } else { "Passed" },
                when(!bad, || btn(if adding { "Add…" } else { "Replace…" }, "")
                    .cls("small")
                    .dlg(format!("/dlg/skills/use?{at}&id={}", quote(&x.id, "")))
                    .into_html()),
                btn("Discard", "").cls("flat small").post(format!("/do/skills/discard?{at}&id={}", quote(&x.id, ""))),
                x.source,
                if x.why.is_empty() { String::new() } else { format!(" · {}", x.why) },
                fold(
                    &format!("read-{}", x.id),
                    false,
                    h!("Read it before you decide"),
                    h!(r#"<div class="col">{}{}</div>"#, findings(&x.result), skill_text(&x.folder))
                )
            )
        })
    )
}

/// What the last search or download has to tell.
pub fn notes(tid: i64, slot: &str) -> Html {
    let n = alts::note(tid, slot);
    each(n.lines().filter(|l| !l.is_empty()), |l| h!(r#"<div class="t12 warn any sel">{}</div>"#, l))
}

/// Ticks for the agents who get the skill.
fn who(tid: i64, slot: &str, agent: &str) -> Html {
    let users = if slot == alts::NEW { vec![] } else { alts::users(tid, slot) };
    let all = if slot == alts::NEW { T::agents(db::get_team(tid).s("path")) } else { users.clone() };
    h!(
        r#"<div class="t14">For which agents?</div>{}"#,
        each(all, |a| {
            let on = if agent.is_empty() { users.contains(&a) } else { a.name == agent };
            W::into_html(check("agents", &db::labelled(tid, &a.name), on).value(&a.name))
        })
    )
}

static LINK: Mutex<(String, String, Vec<String>)> = Mutex::new((String::new(), String::new(), vec![])); // the last link looked at: its repo and skills

pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    if let ["group", g] = p {
        let g = there("groups", super::id(g))?;
        let teams = group_teams(g.id());
        return dialog(
            700,
            2,
            h!(
                r#"<div class="row"><h2 class="sp">Security of {}</h2>{}</div><div class="muted t12">0 is safest, 100 is riskiest. Over {}, or any CRITICAL finding, fails. A team's score is its riskiest skill. Uses no Claude tokens.</div>{}{}"#,
                g.s("name"),
                btn("Check all teams", "shield").post(format!("/do/skills/checkgroup/{}", g.id())),
                scan::MAX_SCORE,
                live(
                    "group-sec",
                    h!(
                        r#"<div class="col g12">{}{}</div>"#,
                        when(teams.is_empty(), || small("No teams in this group yet.")),
                        each(&teams, |t| {
                            let rows = scan::results(t.id(), None);
                            let (st, score) = scan::worst(&rows);
                            let (color, _, word) = security(st);
                            let busy = lock(&scan::BUSY).get(&t.id()).cloned();
                            h!(
                                r#"<div class="box col"><div class="row nw">{}<span class="b trunc">{}</span><span class="t14 sp">{}</span>{}</div>{}</div>"#,
                                score_badge(&serde_json::json!({"score": score}), color),
                                t.s("name"),
                                word,
                                btn("Details", "").cls("outline small").dlg(format!("/dlg/skills/security?{}", args(t.id(), "", ""))),
                                busy.map_or_else(|| required(&rows), |b| spinner(&format!("Checking skills: {b}")))
                            )
                        })
                    )
                ),
                foot(btn("Close", "").flat().js("close").into_html())
            ),
        );
    }
    let (tid, slot, agent) = (r.i("team"), r.s("slot"), r.s("agent"));
    if tid != alts::LIB {
        there("teams", tid)?;
    }
    let at = args(tid, slot, agent);
    let (adding, old) = (slot == alts::NEW, if slot == alts::NEW { "" } else { slot });
    let instead = if old.is_empty() { String::new() } else { format!(": instead of {old}") };
    let cancel = btn("Cancel", "").flat().js("close");
    match p {
        ["security"] => dialog(
            830,
            1,
            h!(
                r#"<h2>Security of {}</h2>{}{}"#,
                if agent.is_empty() { db::get_team(tid).s("name").to_string() } else { db::display(tid, agent) },
                live("sec", panel(tid, agent)),
                foot(btn("Close", "").flat().js("close").into_html())
            ),
        ),
        ["change"] => named_dialog(
            "change",
            770,
            1,
            h!(
                r#"<h2>{}</h2><div class="muted t12">{} Every one is scanned first.</div>{}{}"#,
                if adding { format!("Add a skill for {}", db::display(tid, agent)) } else { format!("Change {old}") },
                if adding {
                    "Get a skill, look at its score and text, then add it."
                } else {
                    "Get another skill, look at its score and text, then replace it."
                },
                live("opts", options(tid, slot, agent)),
                foot(btn("Close", "").flat().js("close").into_html())
            ),
        ),
        ["ask", how] => {
            let title = match *how {
                "library" => "Choose from the library",
                "find" => "Search GitHub",
                "create" => "Create with Claude",
                "link" => "Use a link",
                _ => return Err(NONE.into()),
            };
            let mut lib: Vec<Draft> = alts::drafts(alts::LIB, alts::NEW);
            lib.retain(|x| x.blocked.is_empty());
            lib.sort_by(|a, b| a.name.cmp(&b.name));
            let list: Vec<(String, String)> = lib
                .iter()
                .map(|x| {
                    (
                        x.id.clone(),
                        format!("{} · score {}{}", x.name, x.result["score"], if x.why.is_empty() { String::new() } else { format!(" · {}", x.why) }),
                    )
                })
                .collect();
            let need = if old.is_empty() { String::new() } else { alts::need_of(tid, old) };
            let stars = fmt(skills::min_stars());
            let cost = match *how {
                "library" => "Already downloaded and checked. Uses no Claude tokens.".to_string(),
                "find" => format!("Searches GitHub repos with {stars}+ stars and scans the best 3. Uses about 30–50K tokens."),
                "create" => "Claude reads your link, if you give one, and writes a new skill without scripts. Then it is scanned. Uses about 10–20K tokens, more with a long page. Read it before you use it.".into(),
                _ => format!("The repo needs {stars}+ stars. If it has several skills, you choose which. They are scanned first. Uses no Claude tokens. To use any other page as reference, choose Create instead."),
            };
            let then = match (tid == alts::LIB, *how) {
                (true, "find" | "link") => {
                    "What it finds is listed under Waiting for your OK, with its security score. Nothing is in the library until you add it."
                }
                (true, _) => "What passes or fails is shown in the library. Failed skills can't be added to a team.",
                _ => "Nothing changes in the team until you choose a result.",
            };
            dialog(
                580,
                0,
                h!(
                    r#"<h2>{}{}</h2>{}{}{}<div class="t12 warn">{}</div><div class="muted t12">{}</div><div class="row">{}{}</div>"#,
                    title,
                    instead,
                    when(*how == "library", || h!(
                        r#"{}<a class="t14" href="/library">Open the Skill library to see or add more</a>"#,
                        select("id", "Skill", &list, "")
                    )),
                    when(["find", "create"].contains(how), || area("need", "What must the skill do?", &need)
                        .ph("e.g. write performance appraisals from a score sheet")
                        .into_html()),
                    when(*how != "library", || input(
                        "link",
                        if *how == "link" { "GitHub link to a repo, or to one skill" } else { "Link for reference (optional)" },
                        ""
                    )
                    .ph(if *how == "link" { "https://github.com/obra/superpowers" } else { "https://…" })
                    .a("data-enter", "")
                    .into_html()),
                    cost,
                    then,
                    btn(
                        match *how {
                            "find" => "Search",
                            "create" => "Create",
                            "library" => "Choose",
                            _ => "Next",
                        },
                        ""
                    )
                    .a("data-main", "")
                    .post(format!("/do/skills/get/{how}?{at}")),
                    cancel
                ),
            )
        }
        ["ticks"] => {
            let (_, repo, paths) = lock(&LINK).clone();
            let base = format!("https://github.com/{repo}/tree/");
            let have: Vec<String> = alts::drafts(tid, slot).iter().filter_map(|x| Some(x.source.strip_prefix(&base)?.split_once('/')?.1.to_string())).collect();
            dialog(
                580,
                0,
                h!(
                    r#"<h2>Skills in {}</h2><div class="muted t12">Tick the ones you want. Each is scanned before you can use it, up to a minute or two per skill. Uses no Claude tokens.</div>
<div class="row nw">{}{}</div><div class="scroll" style="max-height:45vh">{}</div><div class="row">{}{}</div>"#,
                    repo,
                    input("find", "", "")
                        .cls("grow")
                        .a("data-filter", ".tick")
                        .a("aria-label", "Search")
                        .ph(&format!("Search {} skills…", fmt(paths.len() as i64))),
                    btn("All / none", "").cls("flat small").js("all"),
                    each(&paths, |p| h!(
                        r#"<div class="row nw tick" style="padding:3px 0">{}{}<span class="muted t12 trunc ml" title="{}">{}</span></div>"#,
                        check("path", p.rsplit('/').next().unwrap_or(p), have.contains(p)).value(p).off(have.contains(p)),
                        when(have.contains(p), || h!(r#"<span class="muted t12">already here</span>"#)),
                        p,
                        p
                    )),
                    btn("Download and scan", "").post(format!("/do/skills/fetch?{at}&repo={}", quote(&repo, ""))),
                    cancel
                ),
            )
        }
        ["use"] => {
            let x = alts::drafts(tid, slot).into_iter().find(|x| x.id == r.s("id")).ok_or("That skill is no longer here.")?;
            confirm(
                &if adding { format!("Add {}?", x.name) } else { format!("Replace {old} with {}?", x.name) },
                h!(
                    r#"{}<div class="muted t12">It applies from each agent's next task.{}</div>"#,
                    who(tid, slot, agent),
                    if adding { String::new() } else { format!(" {old} goes to the Skill bin, so you can restore it.") }
                ),
                btn(if adding { "Add" } else { "Replace" }, "").post(format!("/do/skills/use?{at}&id={}", quote(&x.id, ""))),
                "Cancel",
            )
        }
        ["team"] => {
            // exchange with a skill the team already has (it was scanned, or is shown as not checked)
            let rows: Vec<(String, String)> = scan::results(tid, None)
                .iter()
                .filter(|r| r.state != "blocked" && r.name != old)
                .map(|r| (r.name.clone(), format!("{} ({})", r.name, security(r.state).2)))
                .collect();
            confirm(
                &format!("Use a skill the team has{instead}"),
                h!("{}{}", select("skill", "Skill", &rows, ""), who(tid, slot, agent)),
                btn(if adding { "Add" } else { "Replace" }, "").post(format!("/do/skills/swap?{at}")),
                "Cancel",
            )
        }
        ["off"] => confirm(
            &format!("Take {old} off {}?", db::display(tid, agent)),
            h!(r#"<div class="tx2 t14">It goes to the Skill bin on this page, so you can restore it.</div>"#),
            btn("Take off", "").post(format!("/do/skills/off?{at}")),
            "Cancel",
        ),
        _ => Err(NONE.into()),
    }
}

fn scanner() -> Res<()> {
    scan::exe().map(|_| ()).ok_or_else(|| scan::MISSING.to_string())
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let (tid, slot, agent, id) = (r.i("team"), r.s("slot"), r.s("agent"), r.s("id"));
    if tid != alts::LIB {
        there("teams", tid)?;
    }
    let old = if slot == alts::NEW { "" } else { slot };
    let d = Do::new();
    Ok(match p {
        ["check"] => {
            scanner()?;
            scan::start(tid, agent_of(tid, agent).map(|a| skills::of_agent(&a.file)));
            d
        }
        ["checkgroup", g] => {
            scanner()?;
            scan::start_all(group_teams(super::id(g)).iter().map(db::Row::id).collect());
            d
        }
        ["keep", on] => {
            scan::keep(tid, slot, *on == "1");
            d
        }
        ["discard"] => {
            alts::discard(tid, slot, id);
            d
        }
        ["pc"] => match pick_folder("Choose the skill's folder (it has a SKILL.md)", &home()) {
            Some(f) => {
                scanner()?;
                alts::from_pc_bg(tid, slot, &f.to_string_lossy());
                d
            }
            None => d,
        },
        ["use"] => d.stay(&alts::use_(tid, slot, id, &r.all("agents"))?).close_with("change"),
        ["swap"] if r.s("skill").is_empty() => return Err("Choose a skill.".into()),
        ["swap"] => d.stay(&alts::swap(tid, old, r.s("skill"), &r.all("agents"))?).close_with("change"),
        ["off"] => d.ok(&alts::swap(tid, old, "", &[agent.to_string()])?).close(),
        ["get", how] => {
            let (need, link) = (r.s("need"), r.s("link"));
            if need.is_empty() && !(*how == "library" && !id.is_empty()) && !(*how == "link" && !link.is_empty()) {
                return Err("Fill in the first field.".into());
            }
            if *how != "link" && !link.is_empty() && !alts::good_link(link) {
                return Err("The link must start with https:// or http://".into());
            }
            scanner()?;
            match *how {
                "find" => alts::find_bg(tid, slot, need, link),
                "create" => alts::create_bg(tid, slot, need, link),
                "library" => {
                    alts::take(tid, slot, id)?;
                }
                "link" => {
                    let (repo, paths) = skills::from_link(link)?;
                    if paths.len() > 1 {
                        *lock(&LINK) = (link.into(), repo, paths);
                        return Ok(d.close().dlg(format!("/dlg/skills/ticks?{}", args(tid, slot, agent))));
                    }
                    let path = paths.into_iter().next().ok_or("No skill was found at that link.")?;
                    alts::fetch_bg(tid, slot, vec![(repo, path, String::new())]);
                }
                _ => return Err(NONE.into()),
            }
            d.close()
        }
        ["fetch"] => {
            let (_, repo, known) = lock(&LINK).clone();
            let items: Vec<alts::Item> = r.all("path").into_iter().filter(|p| known.contains(p)).map(|p| (repo.clone(), p, String::new())).collect();
            if repo != r.s("repo") || items.is_empty() {
                return Err("Tick at least one skill.".into());
            }
            alts::fetch_bg(tid, slot, items);
            d.close()
        }
        _ => return Err(NONE.into()),
    })
}
