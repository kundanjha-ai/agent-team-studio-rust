//! Jira tickets of a team: numbers, people and filters, list or board, details, and sending tickets to the team.
use super::{Do, Form, NONE, Reply, common::*, dialog, full, html::*, live, lively, team, there};
use crate::{
    db::{self, NewTask},
    jira::{self, Issue, Person},
    team as T,
    util::*,
    work,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

const CATS: [(&str, &str, &str, &str); 3] = [
    ("new", "To do", "var(--hover)", "var(--ink2)"),
    ("indeterminate", "In progress", "var(--runbg)", "var(--run)"),
    ("done", "Done", "var(--okbg)", "var(--ok)"),
];
const GROUPS: [(&str, &str); 5] = [("", "None"), ("status", "Status"), ("project", "Project"), ("assignee", "Assignee"), ("priority", "Priority")];
const GRID: &str = "display:grid;grid-template-columns:28px 128px minmax(0,1fr) 130px 104px 70px 84px;gap:10px;align-items:center";

/// The tickets last loaded for a team, so switching screens does not load them again.
#[derive(Clone, Default)]
struct Loaded {
    all: Vec<Issue>,
    at: String,
    busy: bool,
    error: String,
}
type Family = (Vec<Issue>, Option<Issue>);
static CACHE: LazyLock<Mutex<HashMap<i64, Loaded>>> = LazyLock::new(Default::default);
static TREES: LazyLock<Mutex<HashMap<String, Family>>> = LazyLock::new(Default::default); // emptied by Refresh

fn load(tid: i64, jql: &str) -> Res<usize> {
    lock(&CACHE).entry(tid).or_default().busy = true;
    let got = guarded(|| jira::search(jql, 100)).and_then(|x| x);
    let mut c = lock(&CACHE);
    let l = c.entry(tid).or_default();
    l.busy = false;
    match got {
        Ok(all) => {
            let n = all.len();
            *l = Loaded { all, at: stamp("%H:%M"), ..Default::default() };
            drop(c);
            lock(&TREES).clear();
            db::ex("UPDATE teams SET jira_jql=? WHERE id=?", (jql, tid));
            Ok(n)
        }
        Err(e) => {
            l.error = e.clone();
            Err(format!("Jira error: {e}"))
        }
    }
}

fn project(i: &Issue) -> String {
    i.key.split('-').next().unwrap_or("").into()
}
fn person(i: &Issue) -> &str {
    if i.assignee.is_empty() { "Unassigned" } else { &i.assignee }
}
fn overdue(i: &Issue) -> bool {
    !i.due.is_empty() && i.due < stamp("%Y-%m-%d") && i.category != "done"
}
fn soon(i: &Issue) -> bool {
    !i.due.is_empty() && !overdue(i) && i.category != "done" && i.due <= stamp_at(now() + 7.0 * 86400.0, "%Y-%m-%d")
}
fn cap(s: &str) -> String {
    s.chars().next().map_or(String::new(), |c| c.to_uppercase().to_string() + &s[c.len_utf8()..])
}
fn cat_colors(i: &Issue) -> (&'static str, &'static str) {
    CATS.iter().find(|c| c.0 == i.category).map_or(("var(--hover)", "var(--ink2)"), |c| (c.2, c.3))
}
fn on_board(tid: i64) -> HashSet<String> {
    db::q("SELECT jira_key FROM tasks WHERE team_id=? AND jira_key!=''", [tid]).iter().map(|r| r.s("jira_key").into()).collect()
}
fn list_of(r: &Form, k: &str) -> Vec<String> {
    r.s(k).split('|').filter(|x| !x.is_empty()).map(str::to_string).collect()
}

/// The tickets the filters let through.
fn visible<'a>(all: &'a [Issue], r: &Form) -> Vec<&'a Issue> {
    let (kpi, q, hide) = (r.s("kpi"), r.s("q").to_lowercase(), r.or("hide", "1") == "1");
    let (who, status, projects, prios, kinds) = (list_of(r, "who"), list_of(r, "status"), list_of(r, "project"), list_of(r, "priority"), list_of(r, "type"));
    let ok = |l: &[String], v: &str| l.is_empty() || l.iter().any(|x| x == v);
    all.iter()
        .filter(|i| !(hide && i.category == "done" && kpi != "done") && !(r.on("overdue") && !overdue(i)))
        .filter(|i| match kpi {
            "overdue" => overdue(i),
            "soon" => soon(i),
            "" => true,
            k => i.category == k,
        })
        .filter(|i| ok(&who, person(i)) && ok(&status, &i.status) && ok(&projects, &project(i)) && ok(&prios, &i.priority) && ok(&kinds, &i.kind))
        .filter(|i| q.is_empty() || format!("{}\n{}\n{}", i.key, i.summary, i.labels).to_lowercase().contains(&q))
        .collect()
}

/// A ticket of the list, or one seen in the family of another.
fn find(tid: i64, key: &str) -> Option<Issue> {
    fn within(i: &Issue, key: &str) -> Option<Issue> {
        if i.key == key { Some(i.clone()) } else { i.children.iter().find_map(|c| within(c, key)) }
    }
    if let Some(i) = lock(&CACHE).get(&tid).and_then(|l| l.all.iter().find(|i| i.key == key).cloned()) {
        return Some(i);
    }
    lock(&TREES).values().find_map(|(up, me)| up.iter().chain(me).find_map(|i| within(i, key)))
}

fn empty(tid: i64, ic: &str, text: &str, b: W) -> Res<Reply> {
    full(
        "Jira tickets",
        &format!("team{tid}"),
        0,
        h!(
            r#"{}<div class="fill scroll"><div class="col g12" style="align-items:center;padding:48px">{}<div class="tx2">{}</div>{}</div></div>"#,
            team::head(tid, "Jira tickets"),
            icon(ic, 40, "var(--mut)"),
            text,
            b
        ),
    )
}

pub fn page(tid: i64, r: &Form) -> Res<Reply> {
    if !db::tools(tid).contains("jira") {
        return empty(tid, "extension_off", "This team doesn't use Jira.", btn("Turn on Jira for this team", "toggle_on").post(format!("/do/jira/on/{tid}")));
    }
    if !jira::configured() {
        return empty(tid, "link_off", "Connect your Jira account to see your tickets here.", btn("Connect Jira", "link").dlg("/dlg/jira/connect"));
    }
    let t = db::get_team(tid);
    let l = {
        let mut c = lock(&CACHE);
        if let std::collections::hash_map::Entry::Vacant(e) = c.entry(tid) {
            e.insert(Loaded { busy: true, ..Default::default() });
            let jql = t.s("jira_jql").to_string();
            spawn(move || drop(load(tid, &jql)), |_| {});
        }
        c[&tid].clone()
    };
    let (have, shown) = (on_board(tid), visible(&l.all, r));
    let sel = if r.has("sel") { r.s("sel") } else { l.all.first().map_or("", |i| i.key.as_str()) }.to_string();
    let n = |f: &dyn Fn(&Issue) -> bool| l.all.iter().filter(|i| f(i)).count();
    let kpis = [
        ("", "Total", l.all.len(), "var(--ink)"),
        ("new", "Open", n(&|i| i.category == "new"), "var(--ink2)"),
        ("indeterminate", "In progress", n(&|i| i.category == "indeterminate"), "var(--run)"),
        ("done", "Done", n(&|i| i.category == "done"), "var(--ok)"),
        ("overdue", "Overdue", n(&overdue), "var(--bad)"),
        ("soon", "Due in 7 days", n(&soon), "var(--ask)"),
    ];
    let state = if l.busy {
        "Syncing…".to_string()
    } else if !l.error.is_empty() {
        format!("Sync failed: {}", l.error)
    } else {
        format!("{} tickets · synced {} · {}", l.all.len(), l.at, jira::creds().email)
    };
    let mut people: BTreeMap<&str, usize> = BTreeMap::new();
    l.all.iter().for_each(|i| *people.entry(person(i)).or_default() += 1);
    let mut people: Vec<_> = people.into_iter().collect();
    people.sort_by_key(|p| std::cmp::Reverse(p.1));
    let who = list_of(r, "who");
    let chip = |text: &str, on: bool, n: usize, set: Vec<String>, face: Html| {
        btn("", "")
            .cls("fchip")
            .sty(&format!(
                "height:30px;border-radius:7px;font-size:12px;font-weight:400;color:var(--ink);border:1px solid {};background:{}",
                if on { "var(--ink2)" } else { "var(--line)" },
                if on { "var(--hover)" } else { "transparent" }
            ))
            .face(h!(r#"{}{} <span class="muted">{}</span>"#, face, text, n))
            .a("aria-pressed", &on.to_string())
            .q(format!("who={}", quote(&set.join("|"), "")))
            .into_html()
    };
    let choice = |key: &str, label: &str, vals: BTreeSet<String>| {
        multi(key, label, &same(vals.iter().filter(|v| !v.is_empty())), &list_of(r, key)).sty("width:160px").q(key).into_html()
    };
    let vals = |f: &dyn Fn(&Issue) -> String| l.all.iter().map(f).collect::<BTreeSet<_>>();
    let mut owners = vec![
        ("_plan".to_string(), "Lead plans and assigns it".to_string()),
        (String::new(), "Anyone (a free teammate claims it)".into()),
        ("lead".into(), "lead (does it himself)".into()),
    ];
    owners.extend(T::names(t.s("path")).into_iter().map(|n| (n.clone(), db::labelled(tid, &n))));
    let last = db::one("SELECT workdir FROM tasks WHERE team_id=? AND workdir!='' ORDER BY id DESC LIMIT 1", [tid]);
    let view = r.or("view", "list");
    full(
        &format!("Jira tickets · {}", t.s("name")),
        &format!("team{tid}"),
        2,
        h!(
            r##"{}<div class="fill scroll" data-keep="jira"><div class="col g16" style="padding:20px 24px"><div class="row" data-form><div class="sp"><div class="b t18">Jira tickets</div>{}</div>{}{}{}{}</div>{}{}
<div class="row nw g16 top" data-form><div class="panel grow"><div class="row" style="padding:12px 16px;border-bottom:1px solid var(--line)">{}<span class="muted t12 ml">Group by</span>{}<span class="sp"></span>{}{}</div>{}
<div class="row nw g12" data-pickbar style="padding:8px 16px;background:var(--hover);border-top:1px solid var(--line);border-radius:0 0 12px 12px"><span class="tx2 t12 sp" data-n="# selected" data-none="Tick tickets to add several at once"></span>{}</div></div>
<div class="panel col g12 p16 no-shrink" style="width:380px">{}<hr>{}{}<div data-show="owner=_plan">{}</div>{}{}{}</div></div></div></div>"##,
            team::head(tid, "Jira tickets"),
            live("j-state", small(&state)),
            input("jql", "", t.s("jira_jql")).a("aria-label", "JQL").ph("JQL (empty = my + team's open tickets)").sty("width:352px").a("data-enter", ""),
            btn("Refresh", "refresh").a("data-main", "").post(format!("/do/jira/load/{tid}")),
            ibtn("group", "Team members: also show their tickets").dlg(format!("/dlg/jira/people/{tid}")),
            ibtn("link", "Jira account").dlg("/dlg/jira/connect"),
            live(
                "j-kpis",
                h!(
                    r#"<div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:12px">{}</div>"#,
                    each(kpis, |(k, label, n, c)| h!(
                        r#"<div class="panel link col g4" style="padding:12px 14px;border-color:{}" data-q="kpi={}"><div class="row nw">{}<span class="muted t12">{}</span></div><div class="b t24" style="color:{}">{}</div></div>"#,
                        if r.s("kpi") == k { "var(--ink2)" } else { "var(--line)" },
                        k,
                        dot(c),
                        label,
                        c,
                        n
                    ))
                )
            ),
            lively(
                "j-filter",
                "panel col g12",
                "padding:12px 14px",
                h!(
                    r#"<div class="row"><span class="eyebrow">People</span>{}{}</div><hr><div class="row low">{}{}{}{}{}{}<span class="sp"></span>{}</div>"#,
                    chip("Everyone", who.is_empty(), l.all.len(), vec![], Html::default()),
                    each(people.iter().take(12), |(p, n)| {
                        let on = who.iter().any(|w| w == p);
                        let set = if on { who.iter().filter(|w| w != p).cloned().collect() } else { who.iter().cloned().chain([p.to_string()]).collect() };
                        chip(p, on, *n, set, avatar(&p.to_lowercase().replace(' ', "-"), 22, "", p))
                    }),
                    choice("status", "Status", vals(&|i| i.status.clone())),
                    choice("project", "Project", vals(&project)),
                    choice("priority", "Priority", vals(&|i| i.priority.clone())),
                    choice("type", "Type", vals(&|i| i.kind.clone())),
                    check("overdue", "Overdue", r.on("overdue")).q("overdue"),
                    check("hide", "Hide done", r.or("hide", "1") == "1").q("hide"),
                    btn("Clear filters", "filter_alt_off").cls("flat small dim").go(format!("/team/{tid}/jira"))
                )
            ),
            live("j-view", seg("view", &[("list", "List"), ("board", "Board")], view)),
            select("group", "", &GROUPS, r.s("group")).a("aria-label", "Group by").sty("width:128px").q("group"),
            live("j-count", small(&format!("{} of {}", shown.len(), l.all.len()))),
            input("q", "", r.s("q")).a("aria-label", "Search").ph("Search key, summary, label…").sty("width:224px").q("q"),
            live(
                "j-list",
                if shown.is_empty() {
                    h!(
                        r#"<div class="muted p16">{}</div>"#,
                        if l.busy {
                            "Loading your tickets…"
                        } else if l.all.is_empty() {
                            "Press Refresh to load your tickets."
                        } else {
                            "No tickets match."
                        }
                    )
                } else if view == "board" {
                    board(&shown, &sel)
                } else {
                    table(&shown, &sel, &have, r.s("group"))
                }
            ),
            btn("Add to the team", "add_task").cls("small").a("data-picks", "").post(format!("/do/jira/send/{tid}/picked")),
            live("j-detail", detail(tid, &sel, &have)),
            eyebrow("Send to the team"),
            select("owner", "Give to", &owners, "_plan"),
            select("kind", "As", &[("task", "Task"), ("project", "Project (the lead splits it into tasks)")], "task"),
            folder_field("Source code folder", last.as_ref().map_or("", |l| l.s("workdir"))),
            area("notes", "Notes for the lead", "").ph("Anything the plan should know"),
            live(
                "j-send",
                btn(&format!("Send to {}", t.s("name")), "send")
                    .cls("w100")
                    .off(sel.is_empty() || have.contains(&sel))
                    .post(format!("/do/jira/send/{tid}/{}", if sel.is_empty() { "-" } else { &sel }))
                    .into_html()
            )
        ),
    )
}

/// Same look as a Studio task and its subtasks.
fn family_tags(i: &Issue) -> Html {
    h!(
        "{}{}",
        when(i.subtasks > 0, || tag(&format!("{} subtasks", i.subtasks), "var(--hover)", "var(--ink2)")),
        when(!i.parent.is_empty(), || h!(r#"<span class="muted t11 no-shrink">↳ parent {}</span>"#, i.parent))
    )
}

fn table(v: &[&Issue], sel: &str, have: &HashSet<String>, group: &str) -> Html {
    let key = |i: &Issue| match group {
        "status" => i.status.clone(),
        "project" => project(i),
        "assignee" => person(i).into(),
        "priority" => cap(&i.priority),
        _ => String::new(),
    };
    let mut groups: Vec<(String, Vec<&Issue>)> = vec![];
    for i in v.iter().take(400) {
        let k = key(i);
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(g) => g.1.push(i),
            None => groups.push((k, vec![i])),
        }
    }
    let row = |i: &&Issue| {
        let ((bg, fg), had) = (cat_colors(i), have.contains(&i.key));
        h!(
            r#"<div class="link hov t13" style="{};padding:8px 16px;border-bottom:1px solid var(--line);{}" data-q="sel={}"{}>{}<span class="mono t12" style="color:var(--ink2)">{}</span><div class="row nw" style="min-width:0"><span class="trunc">{}</span>{}</div><span class="tx2 t12 trunc">{}</span><div style="min-width:0">{}</div><span class="t12" style="color:{}">{}</span><span class="t12" style="color:{}">{}</span></div>"#,
            GRID,
            if sel == i.key { "background:var(--hover)" } else { "" },
            i.key,
            when(!had, || h!(r#" data-pick="{}""#, i.key)),
            if had {
                h!(r#"<span title="Already on the board">{}</span>"#, icon("check_box", 18, "var(--edge)"))
            } else {
                h!(
                    r#"<button type="button" class="pickbox" data-pickbox role="checkbox" aria-checked="false" aria-label="Select {}">check_box_outline_blank</button>"#,
                    i.key
                )
            },
            i.key,
            i.summary,
            family_tags(i),
            person(i),
            tag(&i.status, bg, fg),
            match i.priority.as_str() {
                "highest" | "high" | "urgent" => "var(--bad)",
                "medium" => "var(--ask)",
                _ => "var(--mut)",
            },
            cap(&i.priority),
            if overdue(i) { "var(--bad)" } else { "var(--ink2)" },
            if i.due.is_empty() { "—" } else { &i.due }
        )
    };
    h!(
        r#"<div class="x-scroll"><div style="min-width:760px"><div style="{};padding:8px 16px;border-bottom:1px solid var(--line)">{}</div>{}</div></div>"#,
        GRID,
        each(["", "Key", "Summary", "Assignee", "Status", "Priority", "Due"], eyebrow),
        each(&groups, |(g, items)| h!(
            "{}{}",
            when(!group.is_empty(), || h!(
                r#"<div class="row t12" style="padding:8px 16px;background:var(--side)"><span class="sb">{}</span><span class="muted">{}</span></div>"#,
                if g.is_empty() { "—" } else { g.as_str() },
                items.len()
            )),
            each(items, row)
        ))
    )
}

fn board(v: &[&Issue], sel: &str) -> Html {
    h!(
        r#"<div class="row nw g12 p12 top x-scroll">{}</div>"#,
        each(CATS, |(cat, label, _, fg)| {
            let items: Vec<_> = v.iter().filter(|i| i.category == cat).collect();
            h!(
                r#"<div class="kcol col p8"><div class="row">{}<span class="b t12" style="letter-spacing:.06em">{}</span><span class="muted t12">{}</span></div>{}</div>"#,
                dot(fg),
                label,
                items.len(),
                each(items.iter().take(80), |i| h!(
                    r#"<div class="tcard link w100" style="{}" data-q="sel={}"><div class="mono t11" style="color:var(--ink2)">{}</div><div class="t13" style="line-height:1.35">{}</div><div class="row nw">{}</div><div class="muted t11">{}</div></div>"#,
                    if sel == i.key { "border-color:var(--ink2)" } else { "" },
                    i.key,
                    i.key,
                    i.summary,
                    family_tags(i),
                    person(i)
                ))
            )
        })
    )
}

fn detail(tid: i64, key: &str, have: &HashSet<String>) -> Html {
    let Some(i) = find(tid, key) else { return h!(r#"<div class="muted">Pick a ticket to see its details and send it to the team.</div>"#) };
    let ((bg, fg), url) = (cat_colors(&i), jira::browse_url(&i.key));
    let row = |k: &str, v: &str| h!(r#"<span class="muted">{}</span><span class="trunc" title="{}">{}</span>"#, k, v, if v.is_empty() { "—" } else { v });
    h!(
        r#"<div class="col g12"><div class="row"><span class="mono t12" style="color:var(--ink2)">{}</span>{}{}</div><div class="b any" style="font-size:17px;line-height:1.35">{}</div>
<div class="t13" style="display:grid;grid-template-columns:90px minmax(0,1fr);gap:8px 12px">{}{}{}{}{}{}</div>{}<div data-load="/part/jira/tree/{}"><span class="muted t12">Loading…</span></div>{}<div class="scroll tx2 t13" style="max-height:220px" data-keep="jd">{}</div>{}</div>"#,
        i.key,
        tag(&i.status, bg, fg),
        when(!url.is_empty(), || h!(r#"<a class="t12 ml" target="_blank" rel="noopener noreferrer" href="{}">Open in Jira ↗</a>"#, url)),
        i.summary,
        row("Type", &i.kind),
        row("Assignee", &i.assignee),
        row("Priority", &cap(&i.priority)),
        row("Due", &i.due),
        row("Labels", &i.labels),
        row("Updated", &i.updated),
        eyebrow("Hierarchy"),
        i.key,
        eyebrow("Description"),
        markdown(if i.description.is_empty() { "*No description.*" } else { &i.description }),
        when(have.contains(&i.key), || h!("<div>{}</div>", tag("Already on the board.", "var(--okbg)", "var(--ok)")))
    )
}

/// The ticket's family, read from Jira only when a ticket is opened.
pub fn part(p: &[&str], _: &Form) -> Res<Reply> {
    let ["tree", key] = p else { return Err(NONE.into()) };
    let known = lock(&TREES).get(*key).cloned();
    let (up, me) = match known {
        Some(x) => x,
        None => {
            let x = jira::hierarchy(key).map_err(|_| "Couldn't load hierarchy.")?;
            lock(&TREES).insert(key.to_string(), x.clone());
            x
        }
    };
    fn line(i: &Issue, level: usize, me: bool) -> Html {
        let (bg, fg) = cat_colors(i);
        h!(
            r#"<div class="link hov t12" style="padding:5px 8px 5px {}px;border-radius:6px;border-left:2px solid {};{}" data-q="sel={}"><div class="row nw"><span class="mono t11" style="color:var(--ink2)">{}</span><span class="muted t11 sp">{}</span>{}</div><div class="row nw"><span class="trunc grow">{}</span><span class="tx2 t11 trunc" style="max-width:90px">{}</span></div></div>{}"#,
            8 + 14 * level,
            if me { "var(--ink2)" } else { "transparent" },
            if me { "background:var(--hover)" } else { "" },
            i.key,
            i.key,
            i.kind,
            tag(&i.status, bg, fg),
            i.summary,
            person(i),
            each(&i.children, |c| line(c, level + 1, false))
        )
    }
    Ok(h!("{}{}", each(up.iter().enumerate(), |(n, i)| line(i, n, false)), each(&me, |i| line(i, up.len(), true))).into())
}

fn connect() -> Res<Reply> {
    let (c, on) = (jira::creds(), jira::configured());
    dialog(
        544,
        0,
        h!(
            r#"<h2>Connect Jira</h2><div class="t14 tx2">Each person connects with <b>their own</b> Jira account. Use your Jira Cloud address, your Atlassian email and an <b>API token</b> (id.atlassian.com → Security → API tokens). The address and email are saved in this app; the token goes to your system's credential store ({}), never into a file. It is not shared with anyone you share the app with.</div>
{}{}<div class="row nw low">{}{}</div>{}<div class="row">{}<span class="sp"></span>{}{}</div>"#,
            if cfg!(windows) {
                "Windows Credential Manager"
            } else if cfg!(target_os = "macos") {
                "the Keychain"
            } else {
                "the desktop keyring"
            },
            input("url", "Jira address", &c.url).ph("https://yourcompany.atlassian.net"),
            input("email", "Email", &c.email).a("autocomplete", "off"),
            input("token", if on { "API token (leave empty to keep the saved one)" } else { "API token" }, "")
                .a("type", "password")
                .a("autocomplete", "off")
                .cls("grow"),
            ibtn("visibility", "Show or hide the token").js("eye"),
            check("remember", "Remember the token on this computer", true),
            when(on, || btn("Forget token", "").cls("flat dim").post("/do/jira/forget").into_html()),
            btn("Cancel", "").flat().js("close"),
            btn("Connect", "").post("/do/jira/connect")
        ),
    )
}

fn people(tid: i64, r: &Form) -> Res<Reply> {
    let team = jira::team();
    let q = r.s("q");
    let found = if q.is_empty() { vec![] } else { jira::find_users(q).map_err(|e| format!("Jira error: {e}"))? };
    dialog(
        544,
        0,
        h!(
            r#"<h2>Team members</h2><div class="t14 tx2">Their open tickets show next to yours when the JQL box is empty.</div>{}<div class="row nw low">{}{}</div>{}<div class="row right">{}</div>"#,
            live(
                "jp",
                h!(
                    "{}{}",
                    when(team.is_empty(), || h!(r#"<div class="muted">No team members yet.</div>"#)),
                    each(&team, |p| h!(
                        r#"<div class="row nw"><span class="grow">{}</span>{}</div>"#,
                        p.name,
                        ibtn("close", "Remove").post(format!("/do/jira/person/{tid}?drop={}", quote(&p.id, "")))
                    ))
                )
            ),
            input("name", "Add person by name", "").cls("grow").a("data-enter", ""),
            btn("Find", "search").outline().a("data-main", "").post(format!("/do/jira/find/{tid}")),
            when(!found.is_empty(), || h!(
                r#"<div class="t14 tx2">Several people match. Which one?</div>{}"#,
                each(&found, |u| btn(&if u.email.is_empty() { u.name.clone() } else { format!("{}  ·  {}", u.name, u.email) }, "")
                    .cls("outline dim left w100")
                    .post(format!("/do/jira/person/{tid}?add={}&called={}", quote(&u.id, ""), quote(&u.name, "")))
                    .into_html())
            )),
            btn("Done", "").post(format!("/do/jira/people/{tid}"))
        ),
    )
}

pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    match p {
        ["connect"] => connect(),
        _ if !jira::configured() => connect(),
        ["people", tid] => people(super::id(tid), r),
        ["move", id] => {
            let x = there("tasks", super::id(id))?;
            let to = jira::transitions(x.s("jira_key"))?;
            dialog(
                420,
                0,
                h!(
                    r#"<h2>Move {}</h2>{}<div class="row right">{}{}</div>"#,
                    x.s("jira_key"),
                    select("to", "Move Jira issue to", &to, to.first().map_or("", |t| t.0.as_str())),
                    btn("Cancel", "").flat().js("close"),
                    btn("Move", "").off(to.is_empty()).post(format!("/do/jira/move/{}", x.id()))
                ),
            )
        }
        _ => Err(NONE.into()),
    }
}

fn add(id: &str, name: &str) {
    let mut all = jira::team();
    if !all.iter().any(|p| p.id == id) {
        all.push(Person { name: name.into(), id: id.into(), email: String::new() });
        jira::set_team(&all);
    }
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let d = Do::new();
    match p {
        ["connect"] => {
            let who = jira::connect(r.s("url"), r.s("email"), r.s("token"), r.on("remember")).map_err(|e| format!("Couldn't connect: {e}"))?;
            Ok(d.ok(&format!("Connected to Jira as {who}")).close().reload())
        }
        ["forget"] => {
            jira::disconnect();
            Ok(d.say("Saved Jira token removed from this computer.").close().reload())
        }
        ["on", tid] => {
            let tid = there("teams", super::id(tid))?.id();
            db::set_tools(tid, db::tools(tid).into_iter().chain(["jira".to_string()]));
            Ok(d.reload())
        }
        ["load", tid] => {
            load(there("teams", super::id(tid))?.id(), r.s("jql"))?;
            Ok(d)
        }
        ["find", tid] => {
            if r.s("name").is_empty() {
                return Ok(d);
            }
            let found = jira::find_users(r.s("name")).map_err(|e| format!("Jira error: {e}"))?;
            match &found[..] {
                [] => Err(format!("No Jira user found for '{}'.", r.s("name"))),
                [u] => {
                    add(&u.id, &u.name);
                    Ok(d.clear(&["name"]))
                }
                _ => Ok(d.open(format!("/dlg/jira/people/{tid}?q={}", quote(r.s("name"), "")))),
            }
        }
        ["person", tid] => {
            if r.has("add") {
                add(r.s("add"), r.s("called"));
            } else {
                jira::set_team(&jira::team().into_iter().filter(|p| p.id != r.s("drop")).collect::<Vec<_>>());
            }
            Ok(d.open(format!("/dlg/jira/people/{tid}")))
        }
        ["people", tid] => {
            let t = there("teams", super::id(tid))?;
            load(t.id(), t.s("jira_jql"))?;
            Ok(d.close())
        }
        ["comment", id] => {
            let x = there("tasks", super::id(id))?;
            if !jira::configured() {
                return Ok(d.dlg("/dlg/jira/connect"));
            }
            let mut text = r.s("comment").to_string();
            if r.on("report") && !x.s("output").is_empty() {
                text += &format!("\n\nResult:\n{}", tail(x.s("output"), 3000));
            }
            if text.is_empty() {
                return Err("Write a comment first.".into());
            }
            jira::comment(x.s("jira_key"), &text)?;
            Ok(d.ok("Comment posted to Jira"))
        }
        ["move", id] => {
            let x = there("tasks", super::id(id))?;
            let to = jira::transitions(x.s("jira_key"))?.into_iter().find(|t| t.0 == r.s("to")).ok_or("Pick a status first.")?;
            jira::transition(x.s("jira_key"), &to.0)?;
            Ok(d.ok(&format!("Jira issue moved to {}", to.1)).close())
        }
        ["send", tid, key] => {
            let t = there("teams", super::id(tid))?;
            let (tid, have, folder, notes) = (t.id(), on_board(t.id()), good_folder(r)?, r.s("notes"));
            let keys: Vec<&str> = if *key == "picked" { r.s("ids").split(',').collect() } else { vec![key] };
            let mut chosen: Vec<Issue> = keys.iter().filter(|k| !have.contains(**k)).filter_map(|k| find(tid, k)).collect();
            if chosen.is_empty() {
                return Err("Select a ticket that isn't on the board yet.".into());
            }
            if !notes.is_empty() {
                chosen.iter_mut().for_each(|i| i.description += &format!("\n\nNotes from the user: {notes}"));
            }
            let kind = if r.s("kind") == "project" { "project" } else { "task" };
            if r.s("owner") == "_plan" {
                for i in &chosen {
                    work::start_planning(
                        tid,
                        NewTask {
                            title: &format!("{}: {}", i.key, i.summary),
                            description: &i.description,
                            kind,
                            jira_key: &i.key,
                            priority: &i.priority,
                            due: &i.due,
                            labels: &i.labels,
                            workdir: &folder,
                            ..Default::default()
                        },
                    );
                }
                Ok(d.ok(&format!("Sent {} ticket(s): the lead is planning them", chosen.len())).unpick())
            } else {
                let n = jira::import(tid, &chosen, r.s("owner"), &folder);
                Ok(d.ok(&format!("Added {n} task(s) to To do")).unpick())
            }
        }
        _ => Err(NONE.into()),
    }
}
