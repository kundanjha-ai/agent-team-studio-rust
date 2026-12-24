//! New team: make one (folder, description, design, build), get ideas for one, or import one.
use super::{Do, Form, NONE, Reply, common::*, dialog, html::*, live, members::MODELS, page as page_, ready, skills as sk, teams, there};
use crate::{
    alts::{self, LIB, NEW},
    creator, db, images, suggest, team as T, team_tests,
    util::*,
    work,
};
use serde_json::{Value, json};

pub fn start(r: &Form) -> Res<Reply> {
    // an idea chosen on this page fills in the folder and the text
    let idea = if r.has("idea") { suggest::saved()["teams"].get(r.i("idea").max(0) as usize).cloned() } else { None };
    let (mut folder, mut text) = (String::new(), String::new());
    if let Some(x) = &idea {
        let (name, mut n) = (work::text(&x["name"]), 2);
        (folder, text) = (name.clone(), work::text(&x["description"]));
        while creator::resolve_folder(&folder).exists() {
            folder = format!("{name}_{n}");
            n += 1;
        }
    }
    let chosen = if r.s("kind") == "ready" { "ready" } else { "create" };
    let kind = |k: &str, ic: &str, title: &str, text: &str| {
        h!(
            r#"<label class="kindcard row nw g12{}" style="flex:1 1 260px;max-width:30rem"><input type="radio" name="choice" value="{}" data-kind{}>{}<div><div class="sb">{}</div><div class="muted t12">{}</div></div></label>"#,
            if k == chosen { " on" } else { "" },
            k,
            Html(if k == chosen { " checked" } else { "" }.into()),
            icon(ic, 26, "var(--ink2)"),
            title,
            text
        )
    };
    let step = |n: i64, ic: &str, title: &str, body: Html| {
        h!(
            r#"<div class="row nw g12 top"><span class="av no-shrink" style="width:28px;height:28px;background:var(--hover);color:var(--ink2)">{}</span><div class="col g12 grow" style="padding-bottom:12px"><div class="sb" style="line-height:28px">{}</div><div class="col g12" data-show="step={}">{}</div></div></div>"#,
            icon(ic, 16, "var(--ink2)"),
            title,
            n,
            body
        )
    };
    page_("New team", "", 2, h!(
        r#"<h1>New team</h1><div class="row g12" style="align-items:stretch">{}{}{}{}</div><div class="col g12" data-show="choice=ready">{}</div><div class="col g12" data-show="choice=import">{}</div><div class="col g12" data-show="choice=suggest">{}</div>
<div class="col g16" data-show="choice=create"><div class="muted">Three steps: pick a folder, say what the team should do (a job title is enough: press Rewrite with AI and it fills in the rest, teammates included), then review the design. Nothing is written until you press Build; building uses about 100–200K tokens.</div>
<div class="col" data-form><input type="hidden" name="step" value="{}"><input type="hidden" name="old" value="">{}{}{}</div>{}</div>"#,
        kind("ready", "bolt", "Use a ready-made team", "Look at the whole team first. Uses no tokens to create"),
        kind("create", "auto_awesome", "Create a new team", "Describe the work and the Studio designs a team for it"), kind("suggest", "lightbulb", "Suggest a team", "Get ideas from your own work, messages and memory"),
        kind("import", "folder_open", "Import an existing team", "Add a team folder that is already on this PC"), ready::list(), teams::import_panel(), teams::suggest_panel(), if idea.is_some() { 2 } else { 1 },
        step(1, "folder", "Where should the team live?", h!(
            r#"<div class="muted t12">Pick or type a folder. A new folder is created for you if it doesn't exist.</div><div class="row low">{}{}</div><div>{}</div>"#,
            input("folder", "Team folder name, or a full path", &folder).ph("e.g. HR_Team  (saved in the app's teams folder)").sty("width:576px;max-width:100%"), btn("Browse…", "folder_open").flat().post("/do/folder/folder"),
            btn("Next", "").post("/do/create/next")
        )),
        step(2, "auto_awesome", "How do you want to create it?", h!(
            r#"<div class="row g16"><span class="tx2 t14">Team size:</span>{}<span class="muted t12">Small is right for most work. More teammates use more tokens on every task.</span></div>
<div class="row g16"><span class="tx2 t14">Does this team need:</span>{}<span class="muted t12">Only what you tick is added. You can change it later in Settings.</span></div><div>{}</div><div>{}</div>
<div class="col" data-show="tab=desc|guided"><div class="col g4"><div class="t14 tx2" data-show="tab=desc">Describe the team in your own words</div><div class="t14 tx2" data-show="tab=guided">Tell the Agent Creator about your job and what you want help with</div>{}</div>{}</div>
<div class="col" data-show="tab=desc"><div class="muted t12">It designs straight away using sensible defaults, and lists them for you to check.</div><div class="row">{}<span data-show="old!=">{}</span>{}</div></div>
<div class="col" data-show="tab=guided"><div class="muted t12">It asks you questions in a chat, like an interview, then shows the design.</div><div>{}</div></div>
<div class="col" data-show="tab=tpl"><div class="muted t12">Pick a starting point. You can edit the text before designing.</div><div class="row g12" style="align-items:stretch">{}</div></div><div>{}</div>"#,
            seg_field("size", &creator::SIZES, "small"),
            each(db::TOOLS, |(k, l)| check("need", l, false).value(k).into_html()), group_picker(0).sty("max-width:300px"),
            seg_field("tab", &[("desc", "Describe it"), ("tpl", "Templates"), ("guided", "Guided (questions)")], "desc"),
            area("text", "", &text).a("aria-label", "What the team should do").a("rows", "5").ph("What work it should do, for whom, what it must never do without you. e.g. I'm the HR manager at a 300-person plant. I want help with hiring."), pics("studio"),
            btn("Rewrite with AI", "auto_fix_high").outline().post("/do/create/rewrite").tip("Turns your words into a clear brief: goal, steps, tools, output, what needs your OK, open questions"),
            btn("Undo rewrite", "undo").cls("flat dim").post("/do/create/unwrite"), btn("Design my team", "auto_awesome").post("/do/create/go/describe"), btn("Start", "forum").post("/do/create/go/guided"),
            each(creator::TEMPLATES.iter().enumerate(), |(i, (name, ic, text))| h!(
                r#"<div class="panel link hov col g4 p12" style="width:256px" data-post="/do/create/template/{}"><div class="row nw">{}<span class="b">{}</span></div><div class="muted t12">{}…</div></div>"#, i, icon(ic, 22, "var(--ink2)"), name, head(text, 110)
            )),
            btn("Back", "").flat().post("/do/create/step/1")
        )),
        step(3, "construction", "Review the design and build", h!(r#"<div class="tx2 t14">Next you'll see the proposed team, change anything you like, then press Build.</div>"#)), live("recent", recent())
    ))
}

fn recent() -> Html {
    let rows = db::q("SELECT * FROM creations ORDER BY id DESC LIMIT 8", []);
    when(!rows.is_empty(), || {
        h!(
            r#"<div class="col">{}<div class="panel">{}</div></div>"#,
            eyebrow("Recent designs"),
            each(&rows, |c| h!(
                r#"<div class="row nw g12" style="padding:8px 16px;border-bottom:1px solid var(--line)"><span class="mono muted t12">#{}</span><span class="sb t13 trunc" title="{}">{}</span>{}<span class="sp"></span>{}{}</div>"#,
                c.id(),
                c.s("folder"),
                name_of(c.s("folder")),
                tag(if c.i("team_id") > 0 { "built" } else { c.s("status") }, "var(--hover)", "var(--ink2)"),
                btn("Open", "").cls("flat small").go(format!("/create/{}", c.id())),
                ibtn("close", "Remove from this list (the folder and any built team stay)").cls("small").post(format!("/do/create/forget/{}", c.id()))
            ))
        )
    })
}

// ----- one design: the chat with the Agent Creator, then the review -----

fn talk(c: &db::Row) -> Html {
    h!(
        r#"<div class="col g12">{}{}</div>"#,
        each(c.json("chat").as_array().into_iter().flatten(), |e| {
            let (who, text) = (work::text(&e["who"]), work::text(&e["text"]));
            if who == "build" {
                return h!(r#"<div class="mono muted t12 any">{}</div>"#, head(&text, 300));
            }
            h!(
                r#"<div class="panel p12" style="{}"><div class="b t14">{}</div>{}</div>"#,
                if who == "You" { "background:var(--hover)" } else { "" },
                who,
                markdown(&images::show(&text))
            )
        }),
        match c.s("status") {
            "thinking" => spinner("The Agent Creator is thinking…"),
            "building" => spinner("Building the team: writing its files, adding the skills and checking everything. This takes a few minutes."),
            _ => Html::default(),
        }
    )
}

pub fn page(id: i64, _: &Form) -> Res<Reply> {
    let c = there("creations", id)?;
    page_(
        "Create a new team",
        "",
        2,
        h!(
            r#"<div><h1>Create a new team</h1><div class="muted t12 any">{}</div></div>{}<div data-form><div class="shots"></div><div class="row nw low">{}{}{}{}</div></div><div id="review" data-root="/part/create/review/{}" data-every="2">{}</div>"#,
            c.s("folder"),
            live("talk", talk(&c)),
            area("text", "Your answer, or a change you want", "").cls("grow"),
            pics_button("studio", true),
            btn("Send", "send").post(format!("/do/create/reply/{id}")),
            btn("Stop", "stop").cls("flat red").post(format!("/do/create/stop/{id}")),
            id,
            live("rev", review(&c))
        ),
    )
}

pub fn part(p: &[&str], _: &Form) -> Res<Reply> {
    let ["review", id] = p else { return Err(NONE.into()) };
    Ok(live("rev", review(&there("creations", super::id(id))?)).into())
}

/// The design to review, each teammate with its skills; None when there is nothing to review now.
fn design(c: &db::Row) -> Option<Value> {
    // after an error you can press Build again
    if !["proposal", "error"].contains(&c.s("status")) {
        return None;
    }
    let mut d = c.json("proposal");
    for a in d["agents"].as_array_mut()? {
        if !a["skills"].as_array().is_some_and(|s| s.iter().all(|s| s["name"].is_string())) {
            a["skills"] =
                creator::suggested(&work::text(&a["name"]), &work::text(&a["role"])).into_iter().map(|(name, id)| json!({"name": name, "id": id})).collect();
        }
    }
    Some(d)
}

const LISTS: [(&str, &str); 5] = [
    ("ask_first", "Must ask you first"),
    ("never", "Never allowed"),
    ("good", "What good work means, as checks"),
    ("critical", "Critical mistakes it must never make"),
    ("output_folders", "Folders in the team folder where it may save work without asking"),
];

fn review(c: &db::Row) -> Html {
    if c.s("status") == "done" {
        return h!(
            r#"<div class="panel col p16" style="background:var(--okbg);border-color:var(--line)"><div class="b">Your team is ready.</div><div>{}</div></div>"#,
            btn("Open the team", "groups").go(format!("/team/{}", c.i("team_id")))
        );
    }
    let Some(d) = design(c) else { return Html::default() };
    let (id, t) = (c.id(), |k: &str| work::text(&d[k]));
    let tools = |a: &Value| if a["tools"].is_array() { work::texts(&a["tools"]).join(", ") } else { work::text(&a["tools"]) };
    let member = |(i, a): (usize, &Value)| {
        let model = work::text(&a["model"]);
        let model = MODELS.iter().find(|m| m.0 == model).map_or("inherit", |m| m.0);
        h!(
            r#"<div class="row nw low">{}{}{}{}{}</div><div class="row g4" style="margin-bottom:8px"><span class="muted t12">Skills</span>{}{}</div>"#,
            input("name", "Name", &work::text(&a["name"])).sty("width:190px"),
            input("role", "Role", &work::text(&a["role"])).cls("grow"),
            select("model", "Model", &MODELS, model).sty("width:176px"),
            input("tools", "Tools (comma separated)", &tools(a)).sty("width:288px"),
            ibtn("delete", "Remove this member").cls("red").post(format!("/do/create/drop/{id}/{i}")),
            each(a["skills"].as_array().into_iter().flatten().enumerate(), |(j, s)| {
                let have = !work::text(&s["id"]).is_empty();
                h!(
                    r#"<span class="tag" style="background:var(--hover);color:var(--ink);gap:4px" title="{}">{}{}{}</span>"#,
                    if have { "In your library, passed the security check" } else { "Downloaded and scanned during the build. Left out if it fails" },
                    if have { icon("shield", 14, "var(--ok)") } else { icon("download", 14, "var(--mut)") },
                    work::text(&s["name"]),
                    ibtn("close", "Leave this skill out").cls("small").post(format!("/do/create/unskill/{id}/{i}/{j}"))
                )
            }),
            btn("Add skill", "add").cls("flat small").post(format!("/do/create/skills/{id}/{i}"))
        )
    };
    h!(
        r#"<div class="panel col g12 p16"><h2>Review the design</h2>{}<div class="tx2">{}</div>{}<div class="b mt8">Members</div>{}<div class="row">{}{}</div>{}{}{}
<div class="muted t12">Want something different? Type it in the box above instead, and it redesigns.</div><div class="warn t12">Building uses roughly 100–200K tokens: it writes the files and validates them. Adding skills uses no tokens.</div>{}<div>{}</div></div>"#,
        input("team_name", "Team name", &t("team_name")).sty("width:384px;max-width:100%"),
        t("summary"),
        when(d["fit"]["team_needed"] == false, || h!(
            r#"<div style="background:var(--askbg);border-radius:8px;padding:10px 14px"><div class="b warn">You may not need a team for this</div><div class="t14">{} {}</div><div class="muted t12">You can still build it if you prefer.</div></div>"#,
            work::text(&d["fit"]["why"]),
            work::text(&d["fit"]["instead"])
        )),
        each(d["agents"].as_array().into_iter().flatten().enumerate(), member),
        btn("Add member", "person_add").flat().post(format!("/do/create/member/{id}")),
        when(d["agents"].as_array().is_some_and(|a| a.len() > 1), || btn("Make it smaller", "compress")
            .flat()
            .post(format!("/do/create/smaller/{id}"))
            .tip("Redesigns it with fewer teammates by merging roles that overlap. Uses one Claude reply; nothing is built yet.")
            .into_html()),
        each(LISTS, |(k, l)| area(k, &format!("{l} (one per line)"), &work::texts(&d[k]).join("\n")).into_html()),
        number("pass_mark", "Pass mark for its tests, in %", team_tests::mark_of(&t("pass_mark")), 1, 100)
            .sty("width:256px")
            .tip("Share of the team's test jobs it must get right. Add the tests after building, in the Tests tab."),
        each([("connections", "Connections needed"), ("assumptions", "Assumptions it made")], |(k, l)| {
            let v = work::texts(&d[k]);
            when(!v.is_empty(), || h!(r#"<div class="b mt8">{}</div>{}"#, l, each(&v, |x| h!(r#"<div class="t14 any">• {}</div>"#, x))))
        }),
        check(
            "trust",
            "Trust this folder in Claude Code (needed so the team's permission rules work; same as accepting Claude Code's trust dialog)",
            d["trust"] != false
        ),
        btn("Build this team", "construction").post(format!("/do/create/build/{id}"))
    )
}

/// The design with what is typed in the review now.
fn edited(c: &db::Row, r: &Form) -> Res<Value> {
    let mut d = design(c).ok_or("This design can't be changed now.")?;
    let (names, roles, models, tools) = (r.all("name"), r.all("role"), r.all("model"), r.all("tools"));
    let agents = d["agents"].as_array_mut().ok_or(NONE)?;
    if [&names, &roles, &models, &tools].iter().any(|v| v.len() != agents.len()) {
        return Err("The design changed in the meantime. Reload this page.".into());
    }
    for (i, a) in agents.iter_mut().enumerate() {
        a["name"] = json!(names[i].trim());
        a["role"] = json!(roles[i].trim());
        a["model"] = json!(models[i]);
        a["tools"] = json!(super::members::split_tools(&tools[i]));
    }
    d["team_name"] = json!(r.s("team_name"));
    for (k, _) in LISTS {
        d[k] = json!(r.s(k).lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>());
    }
    d["pass_mark"] = json!(r.i("pass_mark").clamp(1, 100));
    d["trust"] = json!(r.on("trust"));
    Ok(d)
}

fn save(id: i64, d: &Value) {
    db::ex("UPDATE creations SET proposal=? WHERE id=? AND status IN ('proposal','error')", (d.to_string(), id));
}

/// Library skills to tick for a teammate that is still a design. Ticks count at once.
pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    let ["skills", id, i] = p else { return Err(NONE.into()) };
    let c = there("creations", super::id(id))?;
    let d = design(&c).ok_or("This design can't be changed now.")?;
    let a = &d["agents"][super::id(i).max(0) as usize];
    let on: Vec<String> = a["skills"].as_array().into_iter().flatten().map(|s| work::text(&s["id"])).collect();
    let q = r.s("q").to_lowercase();
    let mut rows = alts::drafts(LIB, NEW);
    rows.retain(|x| format!("{} {} {}", x.name, x.why, x.source).to_lowercase().contains(&q));
    rows.sort_by(|a, b| (!a.blocked.is_empty(), &a.name).cmp(&(!b.blocked.is_empty(), &b.name)));
    let at = "team=0&slot=_new";
    dialog(
        700,
        2,
        h!(
            r#"<h2>Skills for {}</h2><div class="muted t12">Tick the ones to add when the team is built. New ones are scanned now and also stay in your library; one from GitHub waits there for your OK first (<a href="/library" target="_blank">open the library</a>). Uses no Claude tokens.</div>{}{}{}{}"#,
            work::text(&a["name"]),
            live(
                "cs-top",
                h!(
                    r#"<div class="row">{}</div>{}"#,
                    alts::job(LIB, NEW).map_or_else(
                        || h!(
                            "{}{}",
                            btn("GitHub link", "link").cls("outline small").dlg(format!("/dlg/skills/ask/link?{at}")),
                            btn("From this PC", "computer").cls("outline small").post(format!("/do/skills/pc?{at}"))
                        ),
                        |j| spinner(&j)
                    ),
                    each(alts::note(LIB, NEW).lines().filter(|l| !l.is_empty()), |l| h!(r#"<div class="warn t12 any">{}</div>"#, l))
                )
            ),
            input("q", "", r.s("q")).a("aria-label", "Search").ph("Search the library…").q("q"),
            live(
                "cs-list",
                h!(
                    "{}{}",
                    when(rows.is_empty(), || h!(
                        r#"<div class="muted t14">{}</div>"#,
                        if q.is_empty() { "The library is empty. Use a GitHub link or a folder on this PC." } else { "Nothing found." }
                    )),
                    each(&rows, |x| h!(
                        r#"<div class="row nw" style="padding:4px 0">{}{}<div class="grow"><div class="sb t14 trunc">{}</div><div class="muted t12 trunc" title="{}">{}</div></div></div>"#,
                        check("tick", "", on.contains(&x.id)).a("aria-label", &x.name).off(!x.blocked.is_empty()).change(format!(
                            "/do/create/tick/{}/{i}?id={}",
                            c.id(),
                            quote(&x.id, "")
                        )),
                        sk::score_badge(&x.result, if x.blocked.is_empty() { "var(--ok)" } else { "var(--bad)" }),
                        x.name,
                        x.why,
                        if x.why.is_empty() { &x.source } else { &x.why }
                    ))
                )
            ),
            foot(btn("Done", "").js("close").into_html())
        ),
    )
}

/// A folder for a new team: chosen, and without a team in it.
fn new_folder(r: &Form) -> Res<String> {
    let f = r.path("folder");
    if f.is_empty() {
        return Err("Choose a folder first.".into());
    }
    if !T::find_teams(&creator::resolve_folder(&f), 0).is_empty() {
        return Err("That folder already has a team. Choose Import an existing team above to add it.".into());
    }
    Ok(f)
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let d = Do::new();
    let again = |id: i64| Do::new().root("review", format!("/part/create/review/{id}"));
    match p {
        ["idea", i] => Ok(d.go(format!("/create?idea={}", super::id(i)))),
        ["ready", i] => ready::act(i, r),
        ["next"] => {
            new_folder(r)?;
            Ok(d.set("step", "2"))
        }
        ["step", n] => Ok(d.set("step", n)),
        ["template", i] => {
            let (name, _, text) = creator::TEMPLATES.get(super::id(i).max(0) as usize).ok_or(NONE)?;
            Ok(d.set("text", text).set("tab", "desc").say(&format!("'{name}' loaded: edit it if you like, then press Design my team.")))
        }
        ["rewrite"] => {
            if r.s("text").chars().count() < 15 {
                return Err("Write a few lines first: what the team should do.".into());
            }
            let better = creator::rewrite(r.s("text"), r.s("size")).map_err(|e| format!("Could not rewrite: {e}"))?;
            Ok(d.set("old", r.raw("text")).set("text", &better).ok("Rewritten: check it, answer the open questions, then press Design my team."))
        }
        ["unwrite"] => Ok(d.set("text", r.raw("old")).set("old", "")),
        ["go", mode] => {
            if r.s("text").is_empty() || !r.has("folder") {
                return Err("Choose a folder and write what you need.".into());
            }
            let folder = new_folder(r)?;
            let need: Vec<String> = r.all("need").into_iter().filter(|k| db::TOOLS.iter().any(|t| t.0 == k)).collect();
            let tools: Vec<String> = db::TOOLS
                .iter()
                .map(|(k, l)| format!("{l}: {}", if need.iter().any(|n| n == k) { "yes, the team uses it" } else { "no, do not add it" }))
                .collect();
            let text = format!("{}\n\nTools: {}", take(r, "text"), tools.join("; "));
            let id = creator::start(&folder, if *mode == "guided" { "guided" } else { "describe" }, r.s("size"), &text)?;
            db::set_setting(&format!("create_tools:{id}"), &need.join(","));
            let g = db::group_id(r.s("group")).filter(|g| *g > 0);
            db::set_setting(&format!("create_group:{id}"), &g.map_or(String::new(), |g| g.to_string()));
            Ok(d.go(format!("/create/{id}")))
        }
        ["forget", id] => {
            // only the draft record: the folder and any team built from it stay
            creator::stop(super::id(id));
            db::ex("DELETE FROM creations WHERE id=?", [super::id(id)]);
            Ok(d)
        }
        ["stop", id] => {
            creator::stop(super::id(id));
            Ok(d)
        }
        ["reply", id] => {
            let c = there("creations", super::id(id))?;
            if ["thinking", "building"].contains(&c.s("status")) {
                return Err("Please wait for the reply.".into());
            }
            let text = take(r, "text");
            if text.is_empty() {
                return Ok(d);
            }
            creator::reply(c.id(), &text);
            Ok(again(c.id()).clear(&["text"])) // the old review goes: a new design comes
        }
        [what, id, rest @ ..] => {
            let c = there("creations", super::id(id))?;
            let id = c.id();
            let n = |k: usize| rest.get(k).map_or(usize::MAX, |x| x.parse().unwrap_or(usize::MAX));
            if *what == "tick" {
                // from the skills window: the review itself was saved when it opened
                let mut x = design(&c).ok_or("This design can't be changed now.")?;
                let s =
                    alts::drafts(LIB, NEW).into_iter().find(|s| s.id == r.s("id") && s.blocked.is_empty()).ok_or("That skill is no longer in the library.")?;
                let list = x["agents"].get_mut(n(0)).and_then(|a| a["skills"].as_array_mut()).ok_or(NONE)?;
                list.retain(|k| k["name"] != s.name.as_str());
                if r.on("value") {
                    list.push(json!({"name": s.name, "id": s.id}));
                }
                save(id, &x);
                return Ok(d);
            }
            let mut x = edited(&c, r)?;
            let agents = x["agents"].as_array_mut().ok_or(NONE)?;
            match *what {
                "member" => agents.push(json!({"name": "new-agent", "role": "", "model": "sonnet", "tools": ["Read"]})),
                "drop" if n(0) < agents.len() => drop(agents.remove(n(0))),
                "unskill" => {
                    let list = agents.get_mut(n(0)).and_then(|a| a["skills"].as_array_mut()).filter(|l| n(1) < l.len()).ok_or(NONE)?;
                    list.remove(n(1));
                }
                "skills" if n(0) < agents.len() => {}
                "smaller" if agents.len() > 1 => {
                    creator::smaller(id, &x);
                    return Ok(again(id));
                }
                "build" => {
                    if agents.is_empty() || agents.iter().any(|a| work::text(&a["name"]).is_empty()) {
                        return Err("Every member needs a name, and a team needs at least one member.".into());
                    }
                    creator::build(id, x);
                    return Ok(again(id));
                }
                _ => return Err(NONE.into()),
            }
            save(id, &x);
            let d = again(id);
            Ok(if *what == "skills" { d.dlg(format!("/dlg/create/skills/{id}/{}", n(0))) } else { d })
        }
        _ => Err(NONE.into()),
    }
}
