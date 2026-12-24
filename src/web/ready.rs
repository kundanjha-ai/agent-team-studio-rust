//! Ready-made teams: the list, and one team's page, where you see all of it and change it before you create it.
use super::{Do, Form, NONE, Reply, html::*, members, page as page_};
use crate::{
    creator,
    ready::{self, Choice, Ready, Role, TEAMS},
    util::*,
};

const HUES: [&str; 5] = ["vio", "cyn", "pnk", "ok", "run"];

fn get(i: &str) -> Res<(usize, &'static Ready)> {
    let i = usize::try_from(super::id(i)).map_err(|_| NONE)?;
    Ok((i, TEAMS.get(i).ok_or(NONE)?))
}

fn mark(i: usize, t: &Ready) -> Html {
    h!(r#"<div class="av tint {} no-shrink" aria-hidden="true" style="width:40px;height:40px">{}</div>"#, HUES[i % 5], icon(t.icon, 22, ""))
}

pub fn list() -> Html {
    let groups = each(["Software", "Business"], |g| {
        h!(
            r#"<div class="col g12" data-part="{}"><h2 class="t16 mt8">{}</h2><div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(270px,1fr));gap:12px">{}</div></div>"#,
            g,
            g,
            each(TEAMS.iter().enumerate().filter(|(_, t)| t.group == g), |(i, t)| {
                let n = t.usual().len() + 1;
                h!(
                    r#"<div class="panel col g12 p16" data-item data-words="{}"><div class="row nw g12">{}<div class="col g0"><h3 class="t15 b">{}</h3><div class="muted t12">{} teammates and a lead · {}</div></div></div><div class="tx2 grow">{}</div><div>{}</div></div>"#,
                    t.crew.iter().map(|r| format!("{} {}", r.name, r.knows)).collect::<Vec<_>>().join(" "),
                    mark(i, t),
                    t.name,
                    n,
                    effort(t).0,
                    t.about,
                    btn("Look at this team", "").outline().go(format!("/create/ready/{i}")).a("aria-label", &format!("Look at the team {}", t.name))
                )
            })
        )
    });
    h!(r#"<div>{}</div>{}{}"#, find("Search ready-made teams"), groups, no_match())
}

/// How much work the team is for one normal job. Counted from how the Studio runs a job: the lead plans (1), each task
/// is one run for the work and one for its review.
fn effort(t: &Ready) -> (&'static str, String) {
    let n = t.usual().len();
    let word = ["Light", "Medium", "Heavy"][n.clamp(1, 3) - 1];
    let runs = if n == 1 { "3".to_string() } else { format!("3 to {}", 1 + 2 * n) };
    (word, format!("{word}: about {runs} AI runs for a normal job (1 to plan, then 2 for each task: the work and its review). Fixes add more."))
}

fn ul(v: &[&str]) -> Html {
    h!(r#"<ul style="margin:4px 0 0;padding-left:20px" class="t14">{}</ul>"#, each(v, |x| h!("<li>{}</li>", x)))
}

fn section(title: &str, body: Html) -> Html {
    h!(r#"<section class="col g12"><h2 class="t16">{}</h2>{}</section>"#, title, body)
}

fn fact(title: &str, body: Html) -> Html {
    h!(r#"<div class="panel p12 col g4"><div class="sb">{}</div>{}</div>"#, title, body)
}

fn words(text: &str) -> Html {
    h!(r#"<div class="tx2 t14">{}</div>"#, text)
}

const GRID: &str = "display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:12px";

/// Lead -> workers -> reviewer -> you.
fn map(t: &Ready) -> Html {
    let node = |ic: &str, hue: &str, name: &str, what: &str| {
        h!(
            r#"<div class="box row nw g8"><div class="av tint {} no-shrink" style="width:30px;height:30px">{}</div><div class="col g0"><div class="sb t13">{}</div><div class="muted t12">{}</div></div></div>"#,
            hue,
            icon(ic, 18, ""),
            name,
            what
        )
    };
    let arrow = || icon("arrow_forward", 20, "var(--mut)");
    h!(
        r#"<div class="panel p16 row g12">{}{}{}{}<div class="col">{}</div>{}{}{}{}</div>"#,
        node("person", "ask", "You", "give a job, OK the plan"),
        arrow(),
        node("star", "vio", "Team Lead", "plans and hands out"),
        arrow(),
        each(t.usual(), |r| node("build", "cyn", r.name, "does its part")),
        arrow(),
        node("check_circle", "ok", t.reviewer.0, "checks, or sends back"),
        arrow(),
        node("person", "ask", "You", "get the result")
    )
}

/// One agent, with what you can change about it. role: None = the reviewer.
fn agent(name: &str, does: &str, role: Option<&Role>) -> Html {
    let (skills, later) = ready::skills_of(name, does);
    let tools = role.map_or_else(|| ready::LOOK.to_string(), ready::tools_of);
    let tools: Vec<String> = creator::split_tools(&tools).iter().map(|t| members::tool_label(t)).collect();
    let line = |k: &str, v: String| h!(r#"<div class="t13"><span class="muted">{}: </span>{}</div>"#, k, v);
    h!(
        r#"<div class="panel p16 col g8">{}<div class="tx2 t14">{}</div>{}{}{}{}
<details><summary class="link t13">{}</summary><div class="col g12 mt8">{}{}{}</div></details></div>"#,
        match role {
            Some(r) => check("crew", name, r.on).value(name).cls("sb").into_html(),
            None => h!(r#"<div class="row nw"><span class="sb t14">{}</span>{}</div>"#, name, tag("always in the team", "var(--hover)", "var(--ink2)")),
        },
        does,
        when(role.is_some(), || line("Knows", role.map_or("", |r| r.knows).into())),
        line("Tools", tools.join(", ")),
        when(!skills.is_empty(), || line("Skills it gets", skills.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(", "))),
        when(!later.is_empty(), || line("Skills you can add later in the Team tab", later.join(", "))),
        "How it works, model and extra instructions",
        when(role.is_some(), || h!(
            r#"<ol style="margin:0;padding-left:20px" class="t14">{}</ol>"#,
            each(role.map_or(&[][..], |r| r.steps), |x| h!("<li>{}</li>", x))
        )),
        select(&format!("model-{name}"), "AI model", &members::MODELS, "sonnet").sty("max-width:260px"),
        area(&format!("extra-{name}"), "Extra instructions (optional)", "")
            .a("rows", "2")
            .ph("e.g. Write comments in English. Use our naming rules in docs/style.md.")
    )
}

pub fn page(i: &str) -> Res<Reply> {
    let (i, t) = get(i)?;
    let (on, off): (Vec<&Role>, Vec<&Role>) = t.crew.iter().partition(|r| r.on);
    let cards = |v: &[&Role]| each(v, |r| agent(r.name, r.does, Some(r)));
    let commands = t.commands();
    let mut may = vec![format!("Read files, and save its work in its own folder: {}", t.folders.join(", "))];
    if t.edits_code() {
        may.push("Change code in the project folder you give it, and commit it. A Git project gets a separate copy for each request.".into());
    }
    if !commands.is_empty() {
        may.push(format!("Run the project's own checks and builds, which run the project's code: {}", commands.join(", ")));
    }
    if t.uses_web() {
        may.push("Search the web".into());
    }
    let may: Vec<&str> = may.iter().map(String::as_str).collect();
    page_(
        t.name,
        "",
        2,
        h!(
            r#"<div>{}</div><div class="row nw g12 top">{}<div class="col g4"><h1>{}</h1><div class="tx2">{}</div></div></div><div class="muted">Nothing is created or started until you press Create team. Creating it uses no tokens.</div>
<div style="{}">{}{}{}{}{}</div>{}
<div class="col g24" data-form>{}{}{}
<div class="panel p16 col g12"><h2 class="t16">Create it</h2>{}{}{}{}<div class="row">{}{}</div></div></div>"#,
            btn("All ready-made teams", "arrow_back").cls("flat small").go("/create?kind=ready"),
            mark(i, t),
            t.name,
            t.about,
            GRID,
            fact("What it solves", words(t.problem)),
            fact("What you give it", words(t.input)),
            fact("What you get", words(t.output)),
            fact("What it needs", words(t.needs)),
            fact("How much work it is", words(&effort(t).1)),
            section(
                "How they work together",
                h!(
                    r#"{}<ol class="t14 tx2" style="margin:0;padding-left:20px">{}</ol>"#,
                    map(t),
                    each(
                        [
                            "You describe a job. The lead asks you if something important is unclear.",
                            "The lead plans it: who does what, in which order, and when it is done. You OK the plan first.",
                            "Teammates work. Tasks that don't depend on each other can run at the same time. Each result goes to the next one who needs it, and they can ask each other questions.",
                            "All of them see the same team facts, rules and task list. You follow progress in the Tasks tab.",
                            "The reviewer opens the real files and approves, or sends the work back. After two rounds it asks you.",
                            "If something fails or a permission is missing, the task stops, keeps its last report and waits in Needs you.",
                            "You get the result. You can ask for changes, and approve it yourself if you choose that below.",
                        ],
                        |x| h!("<li>{}</li>", x)
                    )
                )
            ),
            section(
                "The team",
                h!(
                    r#"<div class="muted t14">Tick who should be in it. Fewer teammates use fewer tokens.</div><div style="{}">{}{}{}</div>"#,
                    GRID,
                    h!(
                        r#"<div class="panel p16 col g8"><div class="row nw"><span class="sb t14">Team Lead</span>{}</div><div class="tx2 t14">Plans the job, hands it out and checks that the parts fit together. It doesn't do the work itself.</div><details><summary class="link t13">How it works and model</summary><div class="col g12 mt8"><ol style="margin:0;padding-left:20px" class="t14">{}</ol>{}</div></details></div>"#,
                        tag("always in the team", "var(--hover)", "var(--ink2)"),
                        each(ready::LEAD, |x| h!("<li>{}</li>", x)),
                        select("model-lead", "AI model", &members::MODELS, "inherit").sty("max-width:260px")
                    ),
                    cards(&on),
                    agent(t.reviewer.0, t.reviewer.1, None)
                )
            ),
            when(!off.is_empty(), || section(
                "Extra teammates",
                h!(
                    r#"<div class="muted t14">Not in the team unless you tick them. Add one only when you need that work often.</div><div style="{}">{}</div>"#,
                    GRID,
                    cards(&off)
                )
            )),
            section(
                "Rules and quality",
                h!(
                    r#"<div style="{}">{}{}{}{}{}{}</div>"#,
                    GRID,
                    fact("Works without asking", ul(&may)),
                    fact("Asks you first", ul(t.ask)),
                    fact("Never", ul(t.never)),
                    fact("The reviewer checks", ul(t.good)),
                    fact("One of these fails the work", ul(t.critical)),
                    fact(
                        "Try it on a sample job",
                        h!(
                            r#"{}<div class="t13"><span class="muted">A good answer: </span>{}</div><div class="muted t12">This is saved in the team's Tests tab. Run tests does it and marks it; that uses tokens. The team's files are checked by the Studio, but only a test shows how well it works for you.</div>"#,
                            words(t.sample.0),
                            t.sample.1
                        )
                    )
                )
            ),
            input("name", "Team name", &ready::free_name(t)).sty("max-width:420px"),
            area("about", "What should the whole team know about your work? (optional)", "")
                .a("rows", "3")
                .ph("e.g. product names, limits, who reads the results, your language"),
            check("approve", "I approve every finished task myself (otherwise the reviewer's OK is enough)", false),
            check("trust", "Trust this team's folder in Claude Code, so its permission rules work and it can start", true),
            btn("Create team", "").post(format!("/do/create/ready/{i}")),
            btn("Cancel", "").flat().go("/create?kind=ready")
        ),
    )
}

pub fn act(i: &str, r: &Form) -> Res<Do> {
    let (_, t) = get(i)?;
    let of = |what: &str| {
        t.crew
            .iter()
            .map(|x| x.name)
            .chain([t.reviewer.0, "lead"])
            .map(|n| (n.to_string(), r.s(&format!("{what}-{n}")).to_string()))
            .filter(|(_, v)| !v.is_empty())
            .collect()
    };
    let tid = ready::make(
        t,
        Choice {
            name: r.s("name").into(),
            about: r.s("about").into(),
            crew: r.all("crew"),
            models: of("model"),
            extra: of("extra"),
            approve: r.on("approve"),
            trusted: r.on("trust"),
        },
    )?;
    Ok(Do::new().go(format!("/team/{tid}")))
}
