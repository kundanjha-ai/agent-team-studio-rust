//! The top of every team page, and its windows: settings, members, usage.
use super::{Do, Form, NONE, Reply, agents, common::*, confirm, dialog, html::*, live, skills as sk, there};
use crate::{auto, chats, clone, db, db::Row, lessons, skills, team as T, team_tests, util::*, work};
use serde_json::Value;

/// Team title, status, path, actions and the tab row: the same on every team page.
pub fn head(tid: i64, here: &str) -> Html {
    let t = db::get_team(tid);
    let on = t.on("running");
    let level = t.i("auto_approve");
    let n = db::num("SELECT COUNT(*) FROM tasks WHERE team_id=? AND status='needs_you'", [tid]);
    let pill = |level: i64| {
        let hard = level >= auto::HARD;
        h!(
            r#"<span class="pill no-shrink" style="background:var(--hover);color:var(--ink2)" title="{}">{}{}</span>"#,
            if hard { "The lead decides everything; nothing comes to you (Settings)" } else { "The lead approves in your place (Settings)" },
            icon("verified", 14, ""),
            if hard { "Hard auto-approve" } else { "Auto-approval" }
        )
    };
    let base = format!("/team/{tid}");
    let mut tabs = vec![
        ("Workspace", base.clone()),
        ("Tasks", format!("{base}/tasks")),
        ("Pipeline", format!("{base}/pipeline")),
        ("Activity", format!("{base}/activity")),
    ];
    if db::tools(tid).contains("jira") {
        tabs.push(("Jira tickets", format!("{base}/jira")));
    }
    tabs.extend([("Tests", format!("{base}/tests")), ("Team", format!("{base}/members"))]);
    let top = h!(
        r#"<div class="row nw g16">{}<div class="col g4 sp" style="min-width:0"><div class="row nw g12"><h1 class="t20 b trunc">{}</h1>{}{}</div><div class="mono muted t12 trunc" title="{}">{}</div></div>{}{}{}</div>"#,
        team_mark(tid, t.s("name"), 40), t.s("name"), running_pill(on), when(level > 0, || pill(level)), t.s("path"), t.s("path"),
        when(n > 0, || btn(&format!("Needs you · {n}"), "notifications").cls("outline amber").go(format!("{base}?show=team&status=needs_you&view=list")).into_html()),
        btn(if on { "Pause team" } else { "Start team" }, if on { "pause" } else { "play_arrow" }).cls("outline").post(format!("/do/team/{tid}/run/{}", if on { 0 } else { 1 })).tip(&format!(
            "When running, agents pick up assigned tasks (max {} at once across all teams). Pausing lets work already running finish its current step; use Stop all now to stop it at once.", db::pref_n("max_parallel")
        )),
        btn("Stop all now", "front_hand").cls("outline").dlg(format!("/dlg/team/{tid}/stop")).tip("Stop every working agent of this team at once and pause the team")
    );
    h!(
        r#"<header class="no-shrink" style="padding:16px 24px 0;border-bottom:1px solid var(--line)"><div class="row nw g8"><div class="grow">{}</div>{}</div><div class="row nw g4 x-scroll mt8">{}{}</div></header>"#,
        live("team-head", top),
        agents::switch(tid),
        each(&tabs, |(label, url)| h!(
            r#"<a class="btn flat tab{}" href="{}">{}</a>"#,
            Html(if *label == here { r#" on" aria-current="page"#.into() } else { String::new() }),
            url,
            label
        )),
        btn("Settings", "").cls("flat tab").dlg(format!("/dlg/team/{tid}/settings"))
    )
}

/// Suggested lessons with Apply / Mark done / Dismiss (Undo once applied).
pub fn lessons_list(rows: &[Row], show_req: bool) -> Html {
    if rows.is_empty() {
        return small("No lessons yet. They come from run reviews of finished requests.");
    }
    each(rows, |l| {
        let (st, who) = (l.s("status"), l.s("agent"));
        let b = |label: &str, what: &str| btn(label, "").cls("small").post(format!("/do/team/0/lesson/{}/{what}", l.id()));
        let (word, bg, fg) = match st {
            "applied" => ("Applied", "var(--okbg)", "var(--ok)"),
            "done" => ("Done", "var(--hover)", "var(--ink2)"),
            "dismissed" => ("Dismissed", "var(--hover)", "var(--ink2)"),
            _ => ("Suggested", "var(--hover)", "var(--ink2)"),
        };
        h!(
            r#"<div class="col g4" style="padding:8px 0;border-top:1px solid var(--line);{}"><div class="row"><span class="tag mono" style="background:var(--hover)">{}</span>{}{}</div><div class="t13">{}</div>{}<div class="row g4">{}</div></div>"#,
            if ["done", "dismissed"].contains(&st) { "opacity:.55" } else { "" },
            who,
            tag(word, bg, fg),
            when(show_req, || h!(r#"<a class="t12" href="/task/{}">from #{}</a>"#, l.i("task_id"), l.i("task_id"))),
            l.s("rule"),
            when(!l.s("why").is_empty(), || small(&format!("Why: {}", l.s("why")))),
            match st {
                "new" => h!(
                    "{}{}{}",
                    b("Apply", "apply").tip(&format!(
                        "Add this rule to {}; the old file is kept",
                        if who == "team" { "the team's CLAUDE.md".into() } else { format!("{who}'s agent file") }
                    )),
                    b("Mark done", "done").flat().tip("You handled it yourself"),
                    b("Dismiss", "dismissed").cls("flat dim")
                ),
                "applied" => b("Undo", "undo").flat().into_html(),
                _ => b("Bring back", "new").cls("flat dim").into_html(),
            }
        )
    })
}

/// How a finished request went, from one small AI call.
pub fn run_review(x: &Row) -> Html {
    let rv = x.s("run_review");
    let title = |b: Html| h!(r#"<div class="row">{}<span class="b sp">Run review</span>{}</div>"#, icon("rate_review", 20, "var(--ink2)"), b);
    let inner = if rv.is_empty() || rv == lessons::FAILED {
        h!(
            "{}{}{}",
            title(
                btn("Review this run", "auto_awesome")
                    .cls("outline small")
                    .post(format!("/do/team/0/review/{}", x.id()))
                    .tip("One small call with the cheapest model")
                    .into_html()
            ),
            when(rv == lessons::FAILED, || h!(
                r#"<div class="warn t13">The last review failed. The activity log says why. It is not tried again by itself.</div>"#
            )),
            small(
                "How did this run go? A short review finds what went wrong or was slow and suggests rules for the team. Nothing changes until you press Apply on a lesson."
            )
        )
    } else if rv == lessons::PENDING {
        h!("{}{}", title(Html::default()), dots("Writing the review…"))
    } else {
        let v: Value = serde_json::from_str(rv).unwrap_or(Value::Null);
        h!(
            "{}{}{}{}",
            title(Html::default()),
            each([("Went well", "well", "var(--ok)"), ("Problems", "problems", "var(--ask)")], |(t, k, c)| {
                let lines = work::texts(&v[k]);
                when(!lines.is_empty(), || {
                    h!(r#"<div class="eyebrow" style="color:{}">{}</div>{}"#, c, t, each(&lines, |l| h!(r#"<div class="tx2 t13">• {}</div>"#, l)))
                })
            }),
            eyebrow("Suggested lessons"),
            lessons_list(&lessons::of_task(x.id()), false)
        )
    };
    h!(r#"<div class="panel col p16">{}</div>"#, inner)
}

fn usage(tid: i64, r: &Form) -> Res<Reply> {
    let days: i64 = r.or("days", "30").parse().unwrap_or(30);
    let since = if days > 0 { now() - days as f64 * 86400.0 } else { 0.0 };
    let w = "FROM usage WHERE team_id=? AND ts>=?";
    let tot = db::one(&format!("SELECT COALESCE(SUM(tokens),0) t, COALESCE(SUM(cached),0) c, COALESCE(SUM(cost),0) d {w}"), (tid, since)).unwrap_or_default();
    let stat = |label: &str, val: String, tip: &str| {
        h!(r#"<div class="stat grow" style="gap:4px" title="{}"><div class="muted t12">{}</div><div class="b t20">{}</div></div>"#, tip, label, val)
    };
    let table = |title: &str, first: &str, rows: Vec<(String, i64, Option<i64>, f64)>| {
        h!(
            r#"<div class="eyebrow mt8">{}</div><table><thead><tr><th>{}</th><th class="n">Counted</th>{}<th class="n">API $</th></tr></thead><tbody>{}</tbody></table>"#,
            title,
            first,
            when(rows.iter().any(|r| r.2.is_some()), || h!(r#"<th class="n">Cached</th>"#)),
            each(&rows, |(k, t, c, d)| h!(
                r#"<tr><td class="any">{}</td><td class="n">{}</td>{}<td class="n">{}</td></tr>"#,
                k,
                fmt(*t),
                each(c, |c| h!(r#"<td class="n">{}</td>"#, fmt(*c))),
                format!("{d:.2}")
            ))
        )
    };
    let by = |title: &str, key: &str| {
        let rows = db::q(&format!("SELECT {key} k, SUM(tokens) tokens, SUM(cached) cached, SUM(cost) cost {w} GROUP BY k ORDER BY tokens DESC"), (tid, since));
        let name = |k: &str| work::PHASES.iter().find(|(p, _)| title == "By phase" && *p == k).map_or(k.to_string(), |(_, n)| n.to_string());
        table(title, &title[3..], rows.iter().map(|r| (name(r.s("k")), r.i("tokens"), Some(r.i("cached")), r.f("cost"))).collect())
    };
    let tasks = db::q("SELECT * FROM tasks WHERE id IN (SELECT task_id FROM usage WHERE team_id=? AND ts>=?)", (tid, since));
    let roots: std::collections::BTreeMap<i64, String> = tasks.iter().map(clone::root).map(|t| (t.id(), t.s("title").to_string())).collect();
    // ponytail: one query per request; fine for hundreds
    let mut costly: Vec<_> =
        roots.iter().map(|(i, t)| (work::spent(*i), format!("#{i} {}", crate::util::head(t, 60)))).map(|((tk, usd), k)| (k, tk, None, usd)).collect();
    costly.sort_by_key(|r| -r.1);
    costly.truncate(8);
    let budget = db::get_team(tid).i("budget_tokens");
    dialog(
        580,
        0,
        h!(
            r#"{}<div>{}</div>{}<div class="t14 foot row" title="Cached reads are never counted toward the budget">Team total: {}{}</div>"#,
            head_row("Token use"),
            seg("days", &[("7", "7 days"), ("30", "30 days"), ("0", "All time")], &days.to_string()),
            live(
                "usage",
                h!(
                    r#"<div class="row nw g12 stretch">{}{}{}</div>{}{}{}{}"#,
                    stat("Counted tokens", fmt(tot.i("t")), "New input + output: what budgets count"),
                    stat("Cached reads", fmt(tot.i("c")), "Re-read from Claude's cache: cheap, not counted in budgets"),
                    stat("API-price estimate", format!("${:.2}", tot.f("d")), "What the same use would cost on the API"),
                    by("By phase", "COALESCE(NULLIF(phase,''),'other')"),
                    by("By model", "COALESCE(NULLIF(model,''),'(not recorded)')"),
                    by("By agent", "COALESCE(agent,'lead')"),
                    when(!costly.is_empty(), || table("Costliest requests (all time)", "Request", costly))
                )
            ),
            fmt(db::team_tokens(tid)),
            if budget > 0 { format!(" of {}", fmt(budget)) } else { String::new() }
        ),
    )
}

fn settings(tid: i64) -> Res<Reply> {
    let t = db::get_team(tid);
    let tools = db::tools(tid);
    let levels: Vec<(String, &str)> = auto::LEVELS.iter().map(|(k, l)| (k.to_string(), *l)).collect();
    let flow = if t.s("review_flow").is_empty() { "agents" } else { t.s("review_flow") };
    dialog(
        560,
        0,
        h!(
            r#"<h2>Team settings</h2>{}{}{}{}{}{}{}
{}<div class="tx2 t14">Who gives the final OK after the reviewer:</div>{}
{}{}{}
{}{}{}
{}{}{}
{}{}{}
{}{}{}
{}<div class="row foot">{}{}<span class="sp"></span>{}{}</div>"#,
            eyebrow("General"),
            group_picker(t.i("group_id")),
            switch("hidden", "Hide this team from the sidebar and Home", t.on("hidden")),
            small("A hidden team still works. Find it under All teams."),
            select(
                "lead_model",
                "Lead's model",
                &[("", "Your default model"), ("opus", "Opus (best, costliest)"), ("sonnet", "Sonnet (balanced)"), ("haiku", "Haiku (cheapest)")],
                t.s("lead_model")
            ),
            number("budget", "Token budget for this team (0 = no limit)", t.i("budget_tokens"), 0, 0),
            small("When the team has used this many tokens in total, it pauses."),
            eyebrow("Approvals"),
            radios("flow", &work::REVIEW_FLOWS, flow),
            eyebrow("What the team should always know"),
            area("facts", "Team facts", &db::facts(tid)).ph("- Board is not connected right now\n- No external LED on GPIO2"),
            small(
                "Your replies about the board, ports or wiring are added here automatically. Edit or delete a line when it changes, e.g. when you connect the board."
            ),
            eyebrow("Tools this team uses"),
            each(db::TOOLS, |(k, l)| h!("<div>{}</div>", switch("tools", l, tools.contains(k)).value(k))),
            small(
                "Jira: the Jira tickets tab and Jira keys on tasks. Git: agents may use git in the project folder (never push without asking). Chrome: agents use your own signed-in Chrome through the Claude in Chrome extension (they never type passwords). Off: hidden, and agents are told not to use it."
            ),
            eyebrow("Approval level"),
            select("auto", "", &levels, &t.i("auto_approve").min(auto::HARD).to_string()).a("aria-label", "Approval level"),
            small(
                "Auto-approve: the lead answers questions, allows permissions the task needs, decides on extra teammates and gives the final OK. Each task gets at most 3 lead decisions, then it comes to you. Hard auto-approve: the lead decides everything, with no limit of 3; it approves plans, skips hardware tests (no board known) and never sends anything to Needs you (a task still going after 8 decisions is closed). Never allowed at any level: deleting files, git push/force, anything with passwords or tokens, sudo/system changes; at Hard these are refused and the agent finds another way. Trusting a folder always stays with you. Uses some extra tokens per decision."
            ),
            eyebrow("Parallel review"),
            switch("parallel", "Reviewer, tester and security check review at the same time", t.on("parallel_review")),
            small(
                "Each finished task gets three reviews at once instead of one: the reviewer, a tester and a security check (a teammate named for it, else the reviewer agent with that brief). Catches more, but uses about 2-3x the review tokens. Off by default."
            ),
            eyebrow("Run review"),
            switch("review", "Review every finished request", t.f("run_review") > 0.0),
            small(
                "When a request is done, a cheap model reviews how it went and suggests lessons for the agents. You apply each one yourself. About one small call per request; off means you can still press Review this run."
            ),
            when(team_tests::status(tid).0 != "passed", || check("sure", SURE, false).into_html()),
            btn("Save", "").post(format!("/do/team/{tid}/save")),
            btn("Cancel", "").flat().js("close"),
            btn("Token use", "data_usage").cls("flat").dlg(format!("/dlg/team/{tid}/usage")),
            btn("Remove team from Studio", "delete_outline").cls("flat red").dlg(format!("/dlg/team/{tid}/remove"))
        ),
    )
}

fn member(tid: i64, name: &str) -> Res<Reply> {
    let t = db::get_team(tid);
    let a = if name == "lead" {
        let model = if t.s("lead_model").is_empty() { "default" } else { t.s("lead_model") };
        T::Agent { name: "lead".into(), description: "Team Lead: plans work, chairs meetings, signs off".into(), model: model.into(), ..Default::default() }
    } else {
        T::agents(t.s("path")).into_iter().find(|a| a.name == name).ok_or("That teammate is no longer here.")?
    };
    let lead = name == "lead";
    let st =
        db::one("SELECT COUNT(*) n, COALESCE(SUM(status IN ('done','approved')),0) d FROM tasks WHERE team_id=? AND owner=?", (tid, name)).unwrap_or_default();
    let tok = db::num("SELECT COALESCE(SUM(tokens),0) FROM usage WHERE team_id=? AND agent=?", (tid, name));
    let have = if lead { vec![] } else { skills::of_agent(&a.file) };
    let who = quote(name, "");
    dialog(
        660,
        0,
        h!(
            r#"<div class="row nw g12">{}<div class="col g0"><h2>{}</h2><div class="tx2 t14">Designation: {}</div><div class="muted t12">{}</div></div></div>
<div class="row low">{}{}</div><div class="row g24">{}</div>{}{}<div class="row">{}{}{}<span class="sp"></span>{}</div>"#,
            icon(if lead { "star" } else { "smart_toy" }, 32, "var(--ink2)"),
            db::display(tid, name),
            name,
            crate::util::head(&a.description, 200),
            input("nick", "Name", db::nicks(tid).get(name).map_or("", String::as_str)).ph("Give a name, e.g. Asha").sty("width:260px"),
            btn("Save name", "").flat().post(format!("/do/team/{tid}/nick?agent={who}")),
            each([("Tasks", fmt(st.i("n"))), ("Completed", fmt(st.i("d"))), ("Tokens", fmt(tok)), ("Model", a.model.clone())], |(k, v)| h!(
                r#"<div class="center"><div class="t18 b">{}</div><div class="muted t12">{}</div></div>"#,
                v,
                k
            )),
            when(!lead, || h!(
                r#"<div><div class="b">Skills</div><div class="t14">{}</div></div>"#,
                if have.is_empty() { "None yet".into() } else { have.join(", ") }
            )),
            when(!lead, || h!(
                r#"<div class="row low">{}{}</div>"#,
                input("task", "Assign a task", "").sty("width:320px"),
                btn("Assign", "").flat().post(format!("/do/team/{tid}/assign?agent={who}"))
            )),
            btn("Send message", "chat").post(format!("/do/team/{tid}/message?agent={who}")),
            when(!lead, || h!(
                "{}{}",
                sk::button(tid, name, "Check security"),
                btn("Skills & settings", "extension").flat().go(format!("/team/{tid}/members?a={who}"))
            )),
            btn("Close", "").flat().js("close"),
            when(!lead, || btn("Remove teammate", "person_remove").cls("flat red").dlg(format!("/dlg/team/{tid}/unmember?agent={who}")).into_html())
        ),
    )
}

pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    let [tid, what] = p else { return Err(NONE.into()) };
    let t = there("teams", super::id(tid))?;
    let tid = t.id();
    match *what {
        "usage" => usage(tid, r),
        "settings" => settings(tid),
        "member" => member(tid, r.s("agent")),
        "stop" => {
            let n = db::num("SELECT COUNT(*) FROM tasks WHERE team_id=? AND status IN ('running','review')", [tid]);
            confirm(
                "Stop all work now?",
                small(&format!(
                    "The team is paused and {n} working task(s) are stopped at once, with the tasks made from them, and any test run. They stay in To do as paused: press Resume on a task to go on (its agent starts that task again; commits already made stay)."
                )),
                btn("Stop all now", "front_hand").cls("red").post(format!("/do/team/{tid}/stop")),
                "Keep working",
            )
        }
        "remove" => confirm(
            &format!("Remove {} from the Studio?", t.s("name")),
            h!(
                r#"<div class="tx2 t14 any">Its tasks, chats, meetings and history in the Studio are deleted, and anything running is stopped. The team folder stays on disk ({}), so Open existing team brings the team back, without the old tasks.</div>{}"#,
                t.s("path"),
                input("name", &format!("Type {} to confirm", t.s("name")), "").a("autocomplete", "off")
            ),
            btn("Remove team", "delete_outline").cls("red").post(format!("/do/team/{tid}/remove")),
            "Cancel",
        ),
        "unmember" => {
            let a = r.s("agent");
            let n = db::num("SELECT COUNT(*) FROM tasks WHERE team_id=? AND owner=? AND status NOT IN ('done','approved','cancelled')", (tid, a));
            confirm(
                &format!("Remove {} from the team?", db::display(tid, a)),
                h!(
                    r#"<div class="tx2 t14">Its agent file moves to {}/agents in the team folder (nothing is deleted: move it back to .claude/agents to restore). Its {} open task(s) go back to 'anyone' for the lead to reassign, and its direct chat is closed.</div>"#,
                    work::REMOVED,
                    n
                ),
                btn("Remove teammate", "person_remove").cls("red").post(format!("/do/team/{tid}/unmember?agent={}", quote(a, ""))),
                "Cancel",
            )
        }
        _ => Err(NONE.into()),
    }
}

fn save(t: &Row, r: &Form) -> Res<Do> {
    let tid = t.id();
    let level = r.i("auto").clamp(0, auto::HARD);
    let (state, why) = team_tests::status(tid);
    if level > t.i("auto_approve") && state != "passed" && !r.on("sure") {
        // asked in the same window: the button now says what it does
        return Err(format!("Nothing shows yet that the team gets its work right: {why} Run its tests first (Tests tab), or tick “{SURE}” above the buttons."));
    }
    if !work::REVIEW_FLOWS.iter().any(|(k, _)| *k == r.s("flow")) {
        return Err("Choose who gives the final OK.".into());
    }
    let since = if !r.on("review") {
        0.0
    } else if t.f("run_review") > 0.0 {
        t.f("run_review")
    } else {
        now()
    }; // only requests finished after it was turned on
    db::ex(
        "UPDATE teams SET group_id=?, lead_model=?, review_flow=?, budget_tokens=?, auto_approve=?, hidden=?, parallel_review=?, run_review=? WHERE id=?",
        (db::group_id(r.s("group")), r.s("lead_model"), r.s("flow"), r.i("budget").max(0), level, r.on("hidden"), r.on("parallel"), since, tid),
    );
    db::set_facts(tid, r.s("facts"));
    db::set_tools(tid, r.all("tools"));
    Ok(Do::new().ok("Saved").reload())
}
const SURE: &str = "Raise the approval level without passed tests";

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let d = Do::new();
    match p {
        [_, "lesson", id, what] => {
            let id = super::id(id);
            return Ok(match *what {
                "apply" => d.ok(&lessons::apply(id)?),
                "undo" => d.ok(&lessons::undo(id)?),
                other => {
                    lessons::mark(id, other);
                    d
                }
            });
        }
        [_, "review", id] => {
            lessons::start(there("tasks", super::id(id))?.id());
            return Ok(d);
        }
        _ => {}
    }
    let [tid, rest @ ..] = p else { return Err(NONE.into()) };
    let t = there("teams", super::id(tid))?;
    let (tid, agent) = (t.id(), r.s("agent"));
    Ok(match rest {
        ["run", on] => {
            work::set_running(tid, *on == "1");
            d
        }
        ["stop"] => d.ok(&format!("Stopped. Team paused, {} task(s) paused.", work::stop_all(tid))).close(),
        ["save"] => save(&t, r)?,
        ["remove"] => {
            if r.s("name") != t.s("name") {
                return Err("The name doesn't match.".into());
            }
            work::remove_team(tid);
            d.ok(&format!("{} removed from the Studio", t.s("name"))).go("/")
        }
        ["unmember"] => {
            work::remove_teammate(tid, agent).map_err(|e| format!("Couldn't remove: {e}"))?;
            d.ok(&format!("{agent} removed")).reload()
        }
        ["nick"] => {
            db::set_nick(tid, agent, r.s("nick"));
            d.ok(&format!("{agent} is now called {}", db::display(tid, agent))).close()
        }
        ["assign"] => {
            if r.s("task").is_empty() {
                return Err("Write what to do first.".into());
            }
            db::add_task(tid, db::NewTask { title: r.s("task"), owner: agent, origin: "assigned by you", ..Default::default() });
            d.ok(&format!("Task added for {}", db::display(tid, agent))).clear(&["task"])
        }
        ["message"] => {
            let chat = db::one("SELECT id FROM chats WHERE team_id=? AND kind='direct' AND name=?", (tid, agent))
                .map_or_else(|| chats::create(tid, agent, &[agent.to_string()], "direct"), |c| c.id());
            d.close().root("chatpanel", format!("/part/chat/{tid}/{chat}"))
        }
        _ => return Err(NONE.into()),
    })
}
