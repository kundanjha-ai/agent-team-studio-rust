//! The Team tab: members, their skills and tools, the security check, lessons and the skill bin.
use super::{Do, Form, NONE, Reply, common::*, confirm, dialog, full, html::*, live, skills as sk, team, there};
use crate::{alts, db, health, lessons, scan, skills, team as T, util::*};
use serde_json::Value;

pub const MODELS: [(&str, &str); 4] = [("inherit", "Same as session"), ("haiku", "Haiku (cheapest)"), ("sonnet", "Sonnet (balanced)"), ("opus", "Opus (best)")];
pub const TOOLS: [(&str, &str); 10] = [
    ("Read", "Read files"),
    ("Write", "Create files"),
    ("Edit", "Edit files"),
    ("Glob", "Find files"),
    ("Grep", "Search in files"),
    ("Bash", "Run commands (Bash)"),
    ("PowerShell", "Run commands (PowerShell)"),
    ("WebFetch", "Open web pages"),
    ("WebSearch", "Search the web"),
    ("mcp__claude-in-chrome__*", "Use your Chrome"),
];

/// 'Read, Agent(a, b)' -> ['Read', 'Agent(a, b)']; [] when the agent has no limit.
pub fn split_tools(s: &str) -> Vec<String> {
    let (mut out, mut word, mut deep) = (vec![], String::new(), 0);
    for c in s.chars() {
        match c {
            ',' if deep == 0 => out.push(std::mem::take(&mut word)),
            _ => {
                deep += i32::from(c == '(') - i32::from(c == ')');
                word.push(c);
            }
        }
    }
    out.push(word);
    out.into_iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty() && x != "(all)").collect()
}

pub fn tool_label(t: &str) -> String {
    if let Some((_, l)) = TOOLS.iter().find(|(k, _)| *k == t) {
        return l.to_string();
    }
    match re(r"^mcp__(.+?)__(.+)$").captures(t) {
        Some(c) => format!("{}: {}", c[1].trim_start_matches("claude_ai_").replace('_', " "), if &c[2] == "*" { "all" } else { &c[2] }),
        None => t.into(),
    }
}

fn model_name(m: &str) -> &str {
    MODELS.iter().find(|(k, _)| *k == m).map_or(m, |(_, l)| l.split(" (").next().unwrap_or(l))
}

fn detail(tid: i64, a: &T::Agent) -> Html {
    let me = format!("team={tid}&agent={}", quote(&a.name, ""));
    let have = skills::of_agent(&a.file);
    let scores = scan::results(tid, Some(&have));
    let tools = split_tools(&a.tools);
    let mut known: Vec<(String, String)> = TOOLS.iter().map(|(k, l)| (k.to_string(), l.to_string())).collect();
    known.extend(tools.iter().filter(|t| !TOOLS.iter().any(|(k, _)| k == t)).map(|t| (t.clone(), tool_label(t))));
    let shown = db::display(tid, &a.name);
    let skill = |name: &String| {
        let r = scores.iter().find(|r| r.name == *name);
        let (color, _, word) = r.map_or(("var(--bad)", "", "Its files are missing from the team folder"), |r| sk::security(r.state));
        let need = alts::need_of(tid, name);
        let at = format!("{me}&slot={}", quote(name, ""));
        h!(
            r#"<div class="box row nw g12">{}<div class="col g0 grow"><div class="b">{}</div><div class="muted t12 trunc" title="{}">{}</div>{}</div>{}{}</div>"#,
            sk::score_badge(r.map_or(&Value::Null, |r| &r.result), color),
            name,
            word,
            if need.is_empty() { word } else { &need },
            when(r.is_some(), || sk::source_tag(&alts::source(tid, name))),
            btn("Change", "swap_horiz").cls("flat small").dlg(format!("/dlg/skills/change?{at}")),
            ibtn("close", "Take off (goes to the Skill bin)").dlg(format!("/dlg/skills/off?{at}"))
        )
    };
    h!(
        r#"<div class="panel col g16" style="padding:20px" data-form><div class="row nw g16">{}<div class="col g0 grow"><div class="t18 b trunc">{}</div><div class="muted t12">{}</div></div>{}</div>
<div class="tx2 t14 any">{}</div><div class="row g16 low">{}{}</div>
<div class="col">{}{}{}<div>{}</div></div><div class="col">{}{}{}</div></div>"#,
        avatar(&a.name, 48, "", &shown),
        shown,
        a.name,
        ibtn("person_remove", "Remove from the team").cls("red").dlg(format!("/dlg/team/{tid}/unmember?agent={}", quote(&a.name, ""))),
        a.description,
        input("nick", "Give it a name (optional)", db::nicks(tid).get(&a.name).map_or("", String::as_str))
            .ph("e.g. Asha")
            .sty("width:260px")
            .change(format!("/do/members/nick?{me}")),
        select("model", "Model", &MODELS, &a.model).sty("width:260px").change(format!("/do/members/model?{me}")),
        eyebrow("Skills"),
        each(&have, skill),
        when(have.is_empty(), || small("No skills yet.")),
        btn("Add skill", "add").cls("outline small").dlg(format!("/dlg/skills/change?{me}&slot={}", alts::NEW)),
        eyebrow("Tools it may use"),
        multi("tools", "", &known, &tools).change(format!("/do/members/tools?{me}")).hint(""),
        h!(
            r#"{}<div class="row low">{}</div>"#,
            when(tools.is_empty(), || small("Nothing chosen: it may use every tool. Choose some to limit it.")),
            input("more", "Another tool, by its exact name", "").ph("e.g. mcp__github__*").sty("width:260px").change(format!("/do/members/tools?{me}"))
        )
    )
}

fn summary(tid: i64) -> Html {
    let rows = scan::results(tid, None);
    let busy = lock(&scan::BUSY).get(&tid).cloned();
    let n = |s: &str, w: &str| Some(rows.iter().filter(|r| r.state == s).count()).filter(|n| *n > 0).map(|n| format!("{n} {w}"));
    let parts: Vec<String> =
        [n("blocked", "failed"), n("changed", "changed, check again"), n("new", "not checked"), n("kept", "failed, you keep"), n("ok", "passed")]
            .into_iter()
            .flatten()
            .collect();
    h!(
        r#"<div class="row nw g12">{}<span class="b no-shrink">Security check</span>{}<span class="tx2 t14 trunc">{}</span></div>"#,
        icon("shield", 22, sk::security(scan::worst(&rows).0).0),
        when(busy.is_some(), || Html(r#"<span class="spin"></span>"#.into())),
        match busy {
            Some(b) => format!("Checking {b}…"),
            None if parts.is_empty() => "No skills".into(),
            None => parts.join(" · "),
        }
    )
}

/// The health check: its line at the top, and what to do about each point.
fn health_parts(tid: i64) -> (Html, Html) {
    let found = health::check(tid);
    let bad = found.iter().filter(|x| x.level == health::Level::Problem).count();
    let (color, text) = match (bad, found.len() - bad) {
        (0, 0) => ("var(--ok)", "Looks good".to_string()),
        (0, n) => ("var(--ask)", format!("{n} thing{} to improve", s(n))),
        (b, 0) => ("var(--bad)", format!("{b} problem{}", s(b))),
        (b, n) => ("var(--bad)", format!("{b} problem{} · {n} to improve", s(b))),
    };
    (
        h!(
            r#"<div class="row nw g12">{}<span class="b no-shrink">Health check</span><span class="tx2 t14 trunc">{}</span></div>"#,
            icon("verified", 22, color),
            text
        ),
        h!(
            r#"<div class="col g12">{}{}</div>"#,
            small("Looks at the team's files for unsafe, costly or weak points. Free: it uses no tokens and changes nothing."),
            each(&found, |x| {
                let problem = x.level == health::Level::Problem;
                h!(
                    r#"<div class="row nw top g12">{}<div class="col g0 grow"><div class="sb any">{}</div><div class="tx2 t13">{}</div></div></div>"#,
                    if problem { tag("Problem", "var(--badbg)", "var(--bad)") } else { tag("Improve", "var(--askbg)", "var(--ask)") },
                    x.what,
                    x.fix
                )
            })
        ),
    )
}

fn bin(tid: i64) -> Html {
    let rows = alts::binned(tid);
    h!(
        r#"<div class="col g12">{}{}</div>"#,
        small(if rows.is_empty() {
            "Empty. Skills you change or take off come here, so you can restore them."
        } else {
            "Skills you changed or took off. Restore gives the old one back to the same teammates."
        }),
        each(&rows, |e| {
            let r = &e.scan["result"];
            let color = if !r.is_object() {
                "var(--mut)"
            } else if scan::why_blocked(r).is_empty() {
                "var(--ok)"
            } else {
                "var(--bad)"
            };
            h!(
                r#"<div class="row nw g12">{}<div class="col g0 grow"><div class="b">{}</div><div class="muted t12">{} · {}</div></div>{}</div>"#,
                sk::score_badge(r, color),
                if e.new.is_empty() { format!("{} (taken off)", e.old) } else { format!("{} → {}", e.old, e.new) },
                e.agents.join(", "),
                stamp_at(e.at, "%d %b %Y, %H:%M"),
                btn("Restore", "undo").cls("outline small").dlg(format!("/dlg/members/restore?team={tid}&id={}", quote(&e.id, "")))
            )
        })
    )
}

pub fn page(tid: i64, r: &Form) -> Res<Reply> {
    let t = db::get_team(tid);
    let agents = T::agents(t.s("path"));
    let cur = agents.iter().find(|a| a.name == r.s("a")).or(agents.first());
    let (health_sum, health_list) = health_parts(tid);
    let list = each(&agents, |a| {
        let (on, n) = (cur.is_some_and(|c| c.name == a.name), skills::of_agent(&a.file).len());
        let shown = db::display(tid, &a.name);
        h!(
            r#"<div class="agent" style="{}" data-q="a={}" aria-label="{}">{}<div class="col g0 grow"><div class="b trunc">{}</div><div class="muted t12 trunc">{} · {} skill{}</div></div>{}</div>"#,
            if on { "border-color:var(--ink2);background:var(--hover)" } else { "" },
            quote(&a.name, ""),
            a.name,
            avatar(&a.name, 36, "", &shown),
            shown,
            model_name(&a.model),
            n,
            s(n),
            sk::button(tid, &a.name, "")
        )
    });
    full(
        &format!("Team · {}", t.s("name")),
        &format!("team{tid}"),
        3,
        h!(
            r#"{}<div class="fill scroll" data-keep="members"><div class="col g16" style="padding:20px 24px">
<div class="row"><span class="muted t13 sp">Members, skills, security and meetings of this team</span>{}</div>
<div class="panel">{}</div><div class="panel">{}</div>
<div style="display:grid;gap:16px;grid-template-columns:270px minmax(0,1fr);align-items:start"><div class="col">{}{}</div>{}</div>
<div class="panel">{}</div><div class="panel">{}</div><div class="panel">{}</div></div></div>"#,
            team::head(tid, "Team"),
            btn("Meetings", "groups").cls("outline").tip("Hold a team meeting, or read past minutes").dlg(format!("/dlg/meetings/{tid}")),
            fold("health", false, live("health-sum", health_sum), live("health-list", health_list)),
            fold("security", false, live("sec-sum", summary(tid)), live("sec-panel", sk::panel(tid, ""))),
            live("mates", h!(r#"<div class="col">{}</div>"#, list)),
            btn("Add member", "person_add").cls("outline w100").dlg(format!("/dlg/members/add?team={tid}")),
            live("mate", each(cur, |a| detail(tid, a))),
            fold(
                "add-skill",
                false,
                h!("{}Add one skill to several teammates", icon("library_add", 20, "")),
                h!(
                    r#"<div class="col">{}{}</div>"#,
                    small(&format!(
                        "Get a skill, read it, then choose who gets it. GitHub skills need {}+ stars, and every skill must pass the security check.",
                        fmt(skills::min_stars())
                    )),
                    live("add-opts", sk::options(tid, alts::NEW, ""))
                )
            ),
            fold(
                "lessons",
                false,
                h!("{}Lessons", icon("school", 20, "")),
                h!(
                    "{}{}",
                    small("Rules suggested by run reviews. Apply writes one into the agent's file (or the team's CLAUDE.md); Undo puts the old file back."),
                    live("lessons", team::lessons_list(&lessons::of_team(tid), true))
                )
            ),
            fold("bin", false, h!("{}Skill bin", icon("restore_from_trash", 20, "")), live("bin", bin(tid)))
        ),
    )
}

pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    let tid = r.i("team");
    there("teams", tid)?;
    match p {
        ["add"] => dialog(
            580,
            0,
            h!(
                r#"<h2>Add a member</h2>{}{}{}{}{}<div class="row">{}{}</div>"#,
                input("name", "Job name", "").ph("e.g. test-writer").a("autofocus", ""),
                input("desc", "What it does and when to use it", ""),
                select("model", "Model", &MODELS, "sonnet"),
                multi("tools", "Tools it may use", &TOOLS, &["Read".into(), "Grep".into(), "Glob".into()]),
                area("instr", "Its instructions", ""),
                btn("Add member", "").post(format!("/do/members/add?team={tid}")),
                btn("Cancel", "").flat().js("close")
            ),
        ),
        ["restore"] => {
            let e = alts::binned(tid).into_iter().find(|e| e.id == r.s("id")).ok_or("That is no longer in the bin.")?;
            let why = if e.scan["result"].is_object() { scan::why_blocked(&e.scan["result"]) } else { String::new() };
            confirm(
                &format!("Restore {} for {}?", e.old, e.agents.join(", ")),
                h!(
                    "{}{}",
                    when(!e.new.is_empty(), || h!(
                        r#"<div class="t14">It takes the place of {} again, and {} goes to the bin for those agents.</div>"#,
                        e.new,
                        e.new
                    )),
                    when(!why.is_empty(), || h!(r#"<div class="t14 warn">Careful: {} failed the security check ({}).</div>"#, e.old, why))
                ),
                btn("Restore", "").post(format!("/do/members/restore?team={tid}&id={}", quote(&e.id, ""))),
                "Cancel",
            )
        }
        _ => Err(NONE.into()),
    }
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let tid = r.i("team");
    let t = there("teams", tid)?;
    let d = Do::new();
    if p == ["restore"] {
        return Ok(d.ok(&alts::restore(tid, r.s("id"))?).close());
    }
    if p == ["add"] {
        let name = r.s("name").to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
        if !T::valid_name(&name) {
            return Err("Use letters, numbers and dashes for the name, e.g. test-writer.".into());
        }
        let tools = r.all("tools");
        if r.s("desc").is_empty() || tools.is_empty() {
            return Err("Say what it does, and choose at least one tool.".into());
        }
        T::write_agent(t.s("path"), &name, r.s("desc"), &tools.join(", "), r.s("model"), r.s("instr"))?;
        return Ok(d.ok("Member added").go(format!("/team/{tid}/members?a={name}")));
    }
    let a = T::agents(t.s("path")).into_iter().find(|a| a.name == r.s("agent")).ok_or("That teammate is no longer here.")?;
    match p {
        ["nick"] => {
            db::set_nick(tid, &a.name, r.s("value"));
            Ok(d.ok(&format!("{} is now called {}", a.name, db::display(tid, &a.name))))
        }
        ["model"] => {
            T::set_field(&a.file, "model", r.s("value"))?;
            Ok(d.ok("Model saved"))
        }
        ["tools"] => {
            let mut new = r.all("tools");
            new.extend(split_tools(r.s("more")).into_iter().filter(|x| !r.all("tools").contains(x)));
            if new.is_empty() {
                // an empty list means "every tool" to Claude Code, the opposite of what it looks like
                return Err("Keep at least one tool. With none, the agent could use all of them.".into());
            }
            T::set_field(&a.file, "tools", &new.join(", "))?;
            Ok(d.ok("Tools saved"))
        }
        _ => Err(NONE.into()),
    }
}

#[test]
fn tools_split() {
    assert_eq!(split_tools("Read, Agent(a, b) ,Bash"), ["Read", "Agent(a, b)", "Bash"]);
    assert!(split_tools("(all)").is_empty());
    assert_eq!(tool_label("mcp__claude_ai_Google_Drive__*"), "Google Drive: all");
}
