//! All teams, a group's page, a team card's menu, importing teams and suggesting new ones.
use super::{Do, Form, NONE, Reply, common::*, confirm, dialog, html::*, live, meetings, page, there};
use crate::{db, db::Row, suggest, team as T, util::*, work};
use std::path::Path;

/// ⋯ on a team card: move it to a group (or a new one), take it out of its group, hide it.
pub fn menu_of(t: &Row, groups: &[Row]) -> Html {
    let (id, now) = (t.id(), t.i("group_id"));
    menu(
        &format!("t{id}"),
        ibtn("more_horiz", "More"),
        h!(
            r#"<div class="eyebrow p8">Move to group</div>{}{}{}<div class="hr"></div>{}{}"#,
            each(groups, |g| item(g.s("name"), if g.id() == now { "check" } else { "workspaces" }).post(format!("/do/teams/move/{id}/{}", g.id())).into_html()),
            item("New group…", "add").dlg(format!("/dlg/teams/group?team={id}")),
            when(now > 0, || item("Remove from group", "logout").post(format!("/do/teams/move/{id}/0")).into_html()),
            item("Hide team", "visibility_off").post(format!("/do/teams/hide/{id}")),
            item("Open team", "open_in_new").go(format!("/team/{id}"))
        ),
    )
}

pub fn all(_r: &Form) -> Res<Reply> {
    let groups = db::q("SELECT * FROM groups ORDER BY name", []);
    let mut opts = vec![("0".to_string(), "(no group)".to_string())];
    opts.extend(groups.iter().map(|g| (g.id().to_string(), g.s("name").to_string())));
    let teams = db::q("SELECT * FROM teams WHERE solo=0 ORDER BY name", []);
    let block = |gid: i64, name: &str| {
        let mine: Vec<&Row> = teams.iter().filter(|t| t.i("group_id") == gid).collect();
        when(gid > 0 || !mine.is_empty(), || {
            h!(
                r#"<div class="panel" data-part="{}"><div class="row nw" style="padding:12px 16px;border-bottom:1px solid var(--line)">{}<span class="sb t15 trunc">{}</span><span class="muted t12 sp">{} team{}</span>{}</div>{}{}</div>"#,
                name,
                icon(if gid > 0 { "workspaces" } else { "inbox" }, 18, "var(--mut)"),
                name,
                mine.len(),
                s(mine.len()),
                when(gid > 0, || h!(
                    "{}{}{}",
                    btn("Open group", "").cls("flat small").go(format!("/group/{gid}")),
                    ibtn("edit", "Rename").dlg(format!("/dlg/teams/rename/{gid}")),
                    ibtn("delete", "Delete group (teams stay)").dlg(format!("/dlg/teams/drop/{gid}"))
                )),
                when(mine.is_empty(), || h!(
                    r#"<div class="muted t13" style="padding:12px 16px">No teams yet. Pick this group for a team below or in its Settings.</div>"#
                )),
                each(&mine, |t| h!(
                    r#"<div class="row g12" data-item style="padding:8px 16px;border-bottom:1px solid var(--line);{}">{}<div class="col g0" style="flex:1 1 220px"><div class="sb trunc">{}</div><div class="mono muted t11 trunc">{}</div></div>{}{}{}{}</div>"#,
                    if t.on("hidden") { "opacity:.55" } else { "" },
                    dot(if t.on("running") { "var(--run)" } else { "var(--faint)" }),
                    t.s("name"),
                    t.s("path"),
                    tag(if t.on("running") { "Running" } else { "Paused" }, "var(--hover)", "var(--ink2)"),
                    select("group", "", &opts, &gid.to_string()).sty("width:200px").a("aria-label", "Group").change(format!("/do/teams/group/{}", t.id())),
                    switch("hidden", "Hidden", t.on("hidden"))
                        .tip("Hidden teams still work; they just leave the sidebar and Home")
                        .change(format!("/do/teams/hidden/{}", t.id())),
                    btn("Open", "").cls("flat small").go(format!("/team/{}", t.id()))
                ))
            )
        })
    };
    page(
        "All teams",
        "teams",
        5,
        h!(
            r#"<div class="row g12 low"><div class="col g4 sp"><h1>All teams</h1><div class="muted">Every team, hidden ones too. Put teams in groups such as Development or HR & management, and hide the ones you don't need in the sidebar.</div></div>{}{}</div>{}{}"#,
            find("Search teams"),
            btn("Create team group", "workspaces").cls("outline").dlg("/dlg/teams/group"),
            live("all", h!(r#"<div class="col g16">{}{}</div>"#, each(&groups, |g| block(g.id(), g.s("name"))), block(0, "Not in a group"))),
            no_match()
        ),
    )
}

pub fn group(gid: i64) -> Res<Reply> {
    let g = there("groups", gid)?;
    let teams = db::q("SELECT * FROM teams WHERE group_id=? ORDER BY name", [gid]);
    let (used, budget) = (db::group_tokens(gid), g.i("budget_tokens"));
    let pct = 100 * used / budget.max(1);
    let items = db::q("SELECT t.*, m.name team FROM tasks t JOIN teams m ON m.id=t.team_id WHERE m.group_id=? AND t.status='needs_you' ORDER BY t.id", [gid]);
    let mts = db::q("SELECT * FROM meetings WHERE group_id=? ORDER BY id DESC", [gid]);
    let title = |t: &str| h!(r#"<div class="b" style="padding:14px 18px 6px">{}</div>"#, t);
    let none = |t: &str| h!(r#"<div class="muted" style="padding:0 18px 16px">{}</div>"#, t);
    const LINE: &str = "padding:11px 18px;border-top:1px solid var(--line)";
    let body = h!(
        r#"<div class="col g16"><div class="panel col" style="padding:16px 18px"><div class="row"><span class="b sp">Tokens used by the group</span><span class="mono tx2">{}{}</span></div>{}</div>
<div class="panel">{}{}{}</div><div class="panel">{}{}{}</div><div class="panel">{}{}{}</div></div>"#,
        fmt(used),
        if budget > 0 { format!(" of {}", fmt(budget)) } else { " · no budget".into() },
        when(budget > 0, || h!(r#"<div class="row">{}</div>"#, bar(pct, 6, if pct >= 90 { "var(--bad)" } else { "var(--ink2)" }))),
        title("Teams"),
        when(teams.is_empty(), || none("No teams yet. Pick this group in a team's Settings or on All teams.")),
        each(&teams, |t| {
            let c = counts(t.id());
            let n = |k: &str| c.get(k).copied().unwrap_or(0);
            h!(
                r#"<div class="row g16 link hov" style="{}" data-go="/team/{}"><span class="sb" style="min-width:160px">{}</span>{}<span class="sp"></span>{}<span class="muted t12">{} done</span><span class="mono muted t12" style="min-width:110px;text-align:right">{} tokens</span></div>"#,
                LINE,
                t.id(),
                t.s("name"),
                running_pill(t.on("running")),
                each([("todo", "to do"), ("running", "in progress"), ("review", "in review"), ("needs_you", "need you")], |(k, l)| when(n(k) > 0, || h!(
                    r#"<span class="t12 {}">{} {}</span>"#,
                    if k == "needs_you" { "warn" } else { "tx2" },
                    n(k),
                    l
                ))),
                n("done") + n("approved"),
                fmt(db::team_tokens(t.id()))
            )
        }),
        title("Needs you"),
        when(items.is_empty(), || h!(
            r#"<div class="row" style="padding:0 18px 16px">{}<span class="tx2">All clear: nothing in this group is waiting for you.</span></div>"#,
            icon("check_circle", 20, "var(--ok)")
        )),
        each(&items, |t| h!(
            r#"<div class="row nw g12 link hov" style="{}" data-go="/task/{}">{}<div class="col g0 grow"><div class="sb trunc">#{} {}</div><div class="muted t12 trunc">{}</div></div></div>"#,
            LINE,
            t.id(),
            tag(t.s("team"), "var(--hover)", "var(--ink2)"),
            t.id(),
            t.s("title"),
            head(first_line(t.s("reason")), 160)
        )),
        title("Leads' meetings"),
        when(mts.is_empty(), || none("No meetings yet. Start one below: the teams' leads discuss an agenda and write minutes.")),
        each(&mts, |m| h!(
            r#"<div class="row nw g12 link hov" style="{}" data-go="/meeting/{}">{}<span class="trunc sp">{}</span><span class="muted t12">{}</span></div>"#,
            LINE,
            m.id(),
            tag(m.s("kind"), "var(--hover)", "var(--ink2)"),
            head(m.s("agenda"), 110),
            m.s("status")
        ))
    );
    let who: Vec<(String, String)> = teams.iter().map(|t| (format!("{}/lead", t.id()), format!("{}/lead", t.s("name")))).collect();
    let all: Vec<String> = who.iter().map(|w| w.0.clone()).collect();
    page(
        g.s("name"),
        "",
        3,
        h!(
            r#"<div class="col g4">{}<h1>{}</h1><div class="muted">{} team(s). Its leads can meet here, and its token budget covers all its teams.</div></div>{}
<div class="panel" data-form>{}</div>{}"#,
            eyebrow("Team group"),
            g.s("name"),
            teams.len(),
            live("group", body),
            fold(
                "budget",
                false,
                h!("{}Settings: group token budget", icon("tune", 20, "")),
                h!(
                    r#"<div class="row low g12">{}{}<span class="muted t12">When the group passes it, its teams pause.</span></div>"#,
                    number("budget", "Token budget (0 = none)", budget, 0, 0).sty("width:220px"),
                    btn("Save", "").post(format!("/do/teams/budget/{gid}"))
                )
            ),
            when(!teams.is_empty(), || h!(r#"<div class="panel p16">{}</div>"#, meetings::form(0, gid, &who, &all, "New leads' meeting")))
        ),
    )
}

pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    let cancel = btn("Cancel", "").flat().js("close");
    let name = |v: &str, ph: &str| input("name", "Group name", v).ph(ph).a("autofocus", "").a("data-enter", "");
    match p {
        ["group"] => {
            let t = db::team(r.i("team"));
            dialog(
                384,
                0,
                h!(
                    r#"<h2>Create team group</h2><div class="tx2 t14">{}</div>{}<div class="row right">{}{}</div>"#,
                    t.as_ref().map_or(
                        "A group holds several teams, e.g. 'Engineering'. Their leads can meet and ask each other for help.".into(),
                        |t| format!("{} goes into it.", t.s("name"))
                    ),
                    name("", "e.g. HR & management"),
                    cancel,
                    btn(if t.is_some() { "Create and move" } else { "Create group" }, "")
                        .a("data-main", "")
                        .post(format!("/do/teams/new?team={}", t.map_or(0, |t| t.id())))
                ),
            )
        }
        ["rename", g] => {
            let g = there("groups", super::id(g))?;
            dialog(
                384,
                0,
                h!(
                    r#"<h2>Rename group</h2>{}<div class="row right">{}{}</div>"#,
                    name(g.s("name"), ""),
                    cancel,
                    btn("Save", "").a("data-main", "").post(format!("/do/teams/rename/{}", g.id()))
                ),
            )
        }
        ["drop", g] => {
            let g = there("groups", super::id(g))?;
            let n = db::num("SELECT COUNT(*) FROM teams WHERE group_id=?", [g.id()]);
            confirm(
                &format!("Delete the group '{}'?", g.s("name")),
                h!(r#"<div class="t14 tx2">Its {} team(s) stay and become 'Not in a group'. Nothing on disk changes.</div>"#, n),
                btn("Delete group", "").cls("red").post(format!("/do/teams/drop/{}", g.id())),
                "Cancel",
            )
        }
        ["look"] => {
            let about = suggest::gather(&r.all("src"));
            dialog(
                830,
                0,
                h!(
                    r#"<h2>What Claude would get</h2><div class="muted t12">Passwords, keys and email addresses are taken out automatically, but check it: an unusual one can be missed. Untick a source to leave it out.</div>
<div class="mono t12 pre any sel scroll" style="max-height:60vh">{}</div>{}"#,
                    if about.is_empty() { "Nothing found in the sources you ticked." } else { &about },
                    foot(btn("Close", "").flat().js("close").into_html())
                ),
            )
        }
        _ => Err(NONE.into()),
    }
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let d = Do::new();
    let team = |id: &str| there("teams", super::id(id));
    let group = |t: i64, g: i64| db::ex("UPDATE teams SET group_id=? WHERE id=?", (Some(g).filter(|g| *g > 0), t));
    match p {
        ["move", t, g] => {
            let (t, g) = (team(t)?, super::id(g));
            group(t.id(), g);
            Ok(d.say(&if g > 0 { format!("{} moved.", t.s("name")) } else { format!("{} is no longer in a group.", t.s("name")) }))
        }
        ["group", t] => {
            group(team(t)?.id(), r.i("value"));
            Ok(d)
        }
        ["hide", t] => {
            let t = team(t)?;
            db::ex("UPDATE teams SET hidden=1 WHERE id=?", [t.id()]);
            Ok(d.say(&format!("{} is hidden. Find it under All teams.", t.s("name"))))
        }
        ["hidden", t] => {
            db::ex("UPDATE teams SET hidden=? WHERE id=?", (r.on("value"), team(t)?.id()));
            Ok(d)
        }
        ["new"] => {
            let g = db::group_id(r.s("name")).ok_or("Write a name for the group.")?;
            if r.i("team") > 0 {
                group(r.i("team"), g);
            }
            Ok(d.close())
        }
        ["rename", g] => {
            if r.s("name").is_empty() {
                return Err("Write a name for the group.".into());
            }
            db::try_ex("UPDATE groups SET name=? WHERE id=?", (r.s("name"), super::id(g))).map_err(|_| "A group with that name exists.")?;
            Ok(d.close().reload())
        }
        ["drop", g] => {
            work::remove_group(super::id(g));
            Ok(d.go("/teams"))
        }
        ["budget", g] => {
            db::ex("UPDATE groups SET budget_tokens=? WHERE id=?", (r.i("budget").max(0), super::id(g)));
            Ok(d.ok("Saved"))
        }
        ["look"] => Ok(d.dlg(format!("/dlg/teams/look?{}", r.all("src").iter().map(|x| format!("src={}", quote(x, ""))).collect::<Vec<_>>().join("&")))),
        ["suggest"] => {
            let about = suggest::gather(&r.all("src"));
            if about.is_empty() && r.s("wish").is_empty() {
                return Err("Tick a source, or write what you want help with.".into());
            }
            suggest::start(about, r.s("wish").into());
            Ok(d)
        }
        ["import"] => import(&r.path("folder")),
        _ => Err(NONE.into()),
    }
}

/// Team ideas from the user's own work (the Suggest choice of the New team page).
pub fn suggest_panel() -> Html {
    h!(
        r#"<div class="panel col p16" data-form><div class="t14 tx2">Claude looks at what you work on and suggests teams that would help. Nothing is created until you choose one.</div><div class="row g16">{}</div>{}
<div class="t12 warn">The ticked notes are sent to Claude with your own account, without passwords, keys and email addresses. Uses about 15–30K tokens.</div><div class="row">{}{}</div></div>{}"#,
        each(suggest::SOURCES, |(k, l)| check("src", l, true).value(k).into_html()),
        input("wish", "Anything to keep in mind? (optional)", "").ph("e.g. something for my weekly reports").sty("max-width:580px"),
        btn("Suggest teams", "lightbulb").post("/do/teams/suggest"),
        btn("See what is sent", "visibility").flat().post("/do/teams/look"),
        live("suggest", ideas())
    )
}

fn ideas() -> Html {
    if *lock(&suggest::BUSY) > 0.0 {
        return spinner("Claude is looking at your work. This takes about a minute; you can leave this page.");
    }
    let (note, old) = (lock(&suggest::NOTE).clone(), suggest::saved());
    let teams = old["teams"].as_array().cloned().unwrap_or_default();
    h!(
        "{}{}",
        when(!note.is_empty(), || h!(r#"<div class="t14 warn any">{}</div>"#, note)),
        when(!teams.is_empty(), || h!(
            r#"<div class="eyebrow mt8">Suggested {}</div><div class="cards mt8">{}</div>"#,
            stamp_at(old["at"].as_f64().unwrap_or(0.0), "%d %b, %H:%M"),
            each(teams.iter().enumerate(), |(i, x)| {
                let t = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_string();
                h!(
                    r#"<div class="panel col p16"><div class="b t15">{}</div><div class="tx2 t13">{}</div>{}<div class="sp"></div><div>{}</div></div>"#,
                    t(x, "name").replace('_', " "),
                    t(x, "why"),
                    each(x["agents"].as_array().into_iter().flatten(), |a| h!(
                        r#"<div><div class="t14 sb">{}</div><div class="muted t12">{}</div></div>"#,
                        t(a, "name"),
                        t(a, "role")
                    )),
                    btn("Use this team", "arrow_forward").cls("small").post(format!("/do/create/idea/{i}"))
                )
            })
        ))
    )
}

/// Add teams that already exist in a folder (the Import choice of the New team page).
pub fn import_panel() -> Html {
    h!(
        r#"<div class="panel col p16" data-form><div class="t14 tx2">Pick a team folder, or a folder holding several teams. Every team found (a folder with .claude/agents) is added. Nothing in the folder is changed, and it uses no tokens.</div>
<div class="row low">{}{}</div><div>{}</div></div>"#,
        input("folder", "Team folder", "").ph("Paste the folder's path, or press Browse").cls("grow").sty("max-width:580px").a("data-enter", ""),
        btn("Browse…", "folder_open").flat().post("/do/folder/folder"),
        btn("Import team", "download").a("data-main", "").post("/do/teams/import")
    )
}

fn import(folder: &str) -> Res<Do> {
    if folder.is_empty() {
        return Err("Choose a folder first.".into());
    }
    let found = T::find_teams(Path::new(folder), 3);
    if found.is_empty() {
        return Err("No AI team in that folder. Choose Create a new team to make one there.".into());
    }
    let known: Vec<String> = db::q("SELECT path FROM teams", []).iter().map(|r| path_key(r.s("path"))).collect();
    let new: Vec<_> = found.into_iter().filter(|p| !known.contains(&path_key(p))).collect();
    let ids: Vec<i64> = new.iter().map(|p| db::ex("INSERT INTO teams(name,path) VALUES(?,?)", (name_of(p), p.to_string_lossy()))).collect();
    match ids[..] {
        [] => Err("Those teams are already added.".into()),
        [one] => Ok(Do::new().go(format!("/team/{one}"))),
        _ => Ok(Do::new().go("/")),
    }
}
