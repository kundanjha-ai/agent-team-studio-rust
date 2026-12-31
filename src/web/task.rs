//! One task: what it needs from you, its report, activity, the code changes, and the reply box.
use super::{Do, Form, NONE, Reply, common::*, confirm, html::*, live, lively, page as page_, team, there};
use crate::{ai, auto, clone, db, db::Row, engine, images, jira, team as T, trust, util::*, work};
use serde_json::Value;

fn caption(t: &str) -> Html {
    h!(r#"<div class="eyebrow">{}</div>"#, t)
}

fn header(x: &Row) -> Html {
    let (id, tid, st) = (x.id(), x.i("team_id"), x.s("status"));
    let name = |k: &str| {
        if k == "hire" {
            "Request".to_string()
        } else if k == "ask" {
            "Question".into()
        } else {
            k[..1].to_uppercase() + &k[1..]
        }
    };
    let label = COLS.iter().find(|(k, _)| *k == st).map_or("Cancelled", |(_, l)| l);
    let paused = work::is_paused(x);
    let (pi, pc) = prio(x.s("priority"));
    let pill = |body: Html| h!(r#"<span class="pill" style="background:var(--hover);font-weight:400;font-size:13px;height:28px">{}</span>"#, body);
    let key = x.s("jira_key");
    h!(
        r#"<div class="col"><div class="row g4 muted t14"><a href="/team/{}">{}</a>{}{}<span>{} #{}</span></div><h1 class="b t24 any" style="line-height:1.35">{}</h1>
<div class="row g4">{}{}{}{}{}</div><div class="row">{}{}{}{}</div></div>"#,
        tid,
        db::get_team(tid).s("name"),
        each(db::task(x.i("parent")), |p| h!(
            r#"{}<a href="/task/{}">{} #{} {}</a>"#,
            icon("chevron_right", 18, ""),
            p.id(),
            name(p.s("kind")),
            p.id(),
            head(p.s("title"), 40)
        )),
        icon("chevron_right", 18, ""),
        name(x.s("kind")),
        id,
        title_of(x),
        h!(
            "{}{}",
            when(st == "done" && x.s("owner") == crate::solo::WHO, || btn("Approve", "check").post(format!("/do/task/ok/{id}")).into_html()),
            btn("Edit", "edit").flat().dlg(format!("/dlg/task/edit/{id}"))
        ),
        when(moves(x).next().is_some(), || menu(
            "move",
            btn("Move", "swap_horiz").flat(),
            each(moves(x), |(k, l)| item(l, "").post(format!("/do/task/status/{id}/{k}")).into_html())
        )),
        if paused {
            btn("Resume", "play_arrow").post(format!("/do/task/resume/{id}")).into_html()
        } else {
            when(["todo", "running", "review"].contains(&st), || {
                btn("Pause", "pause")
                    .cls("flat")
                    .post(format!("/do/task/pause/{id}"))
                    .tip("Stop its agent now and keep the task; Resume starts it again (commits already made stay)")
                    .into_html()
            })
        },
        btn("Cancel task", "block")
            .cls("flat red")
            .dlg(format!("/dlg/task/cancel/{id}"))
            .tip("Stop it and every unfinished task made from it; it stays in the list as cancelled"),
        btn("Delete", "delete_outline").cls("flat red").dlg(format!("/dlg/task/delete/{id}?back=1")),
        pill(h!("{}{}", dot(if paused { "var(--mut)" } else { color(st) }), if paused { "Paused by you" } else { label })),
        pill(h!("{}{} priority", icon(pi, 18, pc), x.s("priority"))),
        when(!key.is_empty(), || {
            let t = tag(key, "var(--hover)", "var(--ink2)");
            let url = jira::browse_url(key);
            if url.is_empty() { t } else { h!(r#"<a class="plain" target="_blank" rel="noopener noreferrer" href="{}">{}</a>"#, url, t) }
        }),
        each(x.s("labels").split(',').map(str::trim).filter(|l| !l.is_empty()), |l| tag(l, "var(--hover)", "var(--ink2)"))
    )
}

/// The folder name of source n (1 = the main one) of a request that has more than one.
fn source_of(x: &Row, n: i64) -> Option<String> {
    let all = clone::parts(clone::root(x).id());
    (all.len() > 1).then(|| all.get(usize::try_from(n - 1).ok()?).map(|p| clone::label(*p))).flatten().filter(|s| !s.is_empty())
}

/// The lead's plan waiting for your OK: the tasks it would make, then Approve / Request changes / Reject.
fn plan_card(x: &Row) -> Html {
    let (p, tid, id) = (x.json("lead_plan"), x.i("team_id"), x.id());
    let t = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let who = |v: &Value, d: &str| {
        let o = Some(t(v, "owner")).filter(|o| !o.is_empty()).unwrap_or(d.into());
        db::display(tid, &db::resolve_name(tid, &o).unwrap_or(o))
    };
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let (tasks, left) = (list(&p["tasks"]), work::PLAN_ROUNDS - p["_round"].as_i64().unwrap_or(0));
    let to = |c: &str| format!("/do/task/plan/{id}/{c}");
    h!(
        r#"{}{}{}<div class="row">{}{}{}<span class="muted t12">{}</span></div>"#,
        each(list(&p["hire"]), |h| h!(
            r#"<div class="t14">Also asks for a new teammate, {} (a copy of {}). You decide that separately after approving.</div>"#,
            t(&h, "name"),
            t(&h, "copy_of")
        )),
        each(tasks.iter().enumerate(), |(i, it)| {
            let after: Vec<String> = list(&it["depends_on"]).iter().filter_map(|d| Some((d.as_i64()? + 1).to_string())).collect();
            let mut line = vec![who(it, "lead")];
            line.extend(source_of(x, it["source"].as_i64().unwrap_or(0)).map(|s| format!("changes {s}")));
            line.extend((!after.is_empty()).then(|| format!("after {}", after.join(", "))));
            line.extend((!t(it, "done_when").is_empty()).then(|| format!("done when: {}", t(it, "done_when"))));
            h!(
                r#"<div style="border:1px solid var(--line);background:var(--card);border-radius:8px;padding:10px 12px"><div class="sb t14">{}. {}</div><div class="tx2 t12">{}</div>{}</div>"#,
                i + 1,
                t(it, "title"),
                line.join(" · "),
                each(list(&it["subtasks"]).iter().enumerate(), |(j, s)| h!(
                    r#"<div class="tx2 t12" style="margin-left:12px">{}.{} {} · {}</div>"#,
                    i + 1,
                    j + 1,
                    t(s, "title"),
                    [Some(who(s, "?")), source_of(x, s["source"].as_i64().unwrap_or(0)).map(|s| format!("changes {s}"))]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ")
                ))
            )
        }),
        when(left > 0, || area("note", "What should change?", "").ph("Needed for Request changes").into_html()),
        btn(&format!("Approve plan · {} task(s)", tasks.len()), "check").post(to("approve")),
        when(left > 0, || btn("Request changes", "edit_note").cls("outline").post(to("change")).into_html()),
        btn("Reject", "close").cls("flat red").post(to("reject")),
        if left > 0 { format!("{left} change request(s) left") } else { "No change requests left".into() }
    )
}

/// The folder a task asks to trust, if that is what it waits for.
fn trust_of(x: &Row) -> Option<String> {
    let pend = x.list("pending_allow");
    match pend.iter().find_map(|p| p.strip_prefix("trust:")) {
        Some(f) => Some(f.into()),
        None if pend.is_empty() && x.s("reason").contains("not been trusted") => Some(db::get_team(x.i("team_id")).s("path").into()),
        None => None,
    }
}

fn needs(x: &Row) -> Html {
    let (id, why, pend) = (x.id(), x.s("reason"), x.list("pending_allow"));
    let body = if why.starts_with(work::PLAN_ASK) && !x.s("lead_plan").is_empty() {
        plan_card(x)
    } else if x.s("kind") == "hire" {
        let h = x.json("description");
        let (name, of) = (h["name"].as_str().unwrap_or(""), h["copy_of"].as_str().unwrap_or(""));
        h!(
            r#"<div class="t14">Approve to add <b>{}</b> to the team: a copy of <b>{}</b> (same role, skills, tools and permissions). Decline and {} does that work instead.</div><div class="row">{}{}</div>"#,
            name,
            of,
            db::display(x.i("team_id"), of),
            btn(&format!("Add {name}"), "person_add").post(format!("/do/task/hire/{id}/1")),
            btn("Decline", "close").cls("outline").post(format!("/do/task/hire/{id}/0"))
        )
    } else if why.starts_with(work::HW_ASK) {
        h!(
            r#"<div class="row low">{}{}{}</div>{}"#,
            input("port", "Port", "")
                .ph(if cfg!(windows) {
                    "e.g. COM9"
                } else if cfg!(target_os = "macos") {
                    "e.g. /dev/cu.usbserial-10"
                } else {
                    "e.g. /dev/ttyUSB0"
                })
                .sty("width:150px"),
            btn("Connected", "usb").post(format!("/do/task/board/{id}/1")),
            btn("Not connected: skip the test", "usb_off").cls("outline").post(format!("/do/task/board/{id}/0")),
            small(if cfg!(windows) {
                "Use a USB data cable; the port shows in Device Manager → Ports (COM & LPT)."
            } else if cfg!(target_os = "macos") {
                "Use a USB data cable; list the ports with: ls /dev/cu.usb*"
            } else {
                "Use a USB data cable; list the ports with: ls /dev/ttyUSB* /dev/ttyACM*"
            })
        )
    } else if let Some(folder) = trust_of(x) {
        h!(
            r#"<div class="t14 any">Claude Code hasn't been told it may trust <span class="mono t12">{}</span>. Until then it ignores the team's permission rules in <span class="mono t12">.claude/settings.json</span>. Trusting it is the same as accepting Claude Code's trust dialog. Only do this for a folder whose files you trust.</div><div>{}</div>"#,
            folder,
            btn("Trust this folder and retry", "verified_user").post(format!("/do/task/trust/{id}"))
        )
    } else if why.starts_with(work::GONE_ASK) {
        h!(
            r#"<div class="row">{}{}</div>"#,
            btn("Go on without it", "play_arrow").post(format!("/do/task/without/{id}")),
            btn("Cancel this task too", "close").cls("outline").post(format!("/do/task/cancel/{id}"))
        )
    } else if !pend.is_empty() {
        h!(
            r#"<div class="t14">Allowing this lets the agent use these, for this task only:</div>{}<div>{}</div>"#,
            each(&pend, |p| h!(
                r#"<div class="mono t13 any sel" style="background:var(--hover);border-radius:4px;padding:4px 8px">{}{}</div>"#,
                p,
                when(engine::whole_tool(p), || h!(r#"<span class="warn"> · every use of this tool, not only this one</span>"#))
            )),
            btn("Allow and retry", "check").post(format!("/do/task/allow/{id}"))
        )
    } else {
        h!(r#"<div class="muted t14">Answer in the reply box on the right.</div>"#)
    };
    h!(
        r#"<div class="panel col p16" style="background:var(--askbg)" data-form><div class="row nw">{}<span class="b warn">Needs you</span></div><div class="t16 any">{}</div>{}{}</div>"#,
        icon("notifications_active", 24, "var(--ask)"),
        why,
        when(why.starts_with(ai::LIMIT_ASK), || h!("<div>{}</div>", btn("Switch AI and continue", "swap_horiz").dlg(format!("/dlg/ai/limit/{id}")))),
        body
    )
}

fn main(x: &Row) -> Html {
    let (id, tid, st) = (x.id(), x.i("team_id"), x.s("status"));
    let fam = work::tree(id, false);
    let (label, done, total) = work::rollup(id);
    // the code changes are read from Git only when something happened in the task
    let mark = db::num("SELECT COUNT(*) FROM logs WHERE task_id=?", [id]);
    h!(
        r#"<div class="col g12">{}{}{}{}{}{}{}<div class="panel p16">{}{}</div>{}</div>"#,
        when(st == "stopped", || h!(
            r#"<div class="panel col p16" style="background:var(--badbg)"><div class="b bad">Stopped, not finished</div><div class="t16 any">{}</div><div class="muted t13">Tasks that wait for this one don't start. Send a reply to continue it, or start it again as it is.</div><div>{}</div></div>"#,
            x.s("reason"),
            btn("Start again", "replay").post(format!("/do/task/status/{id}/todo"))
        )),
        when(st == "needs_you", || needs(x)),
        when(["running", "review"].contains(&st), || stuck_banner(0, id)),
        when(!clone::waiting(id).is_empty(), || h!(r#"<div data-load="/part/changes/{}?at={}-{}"></div>"#, id, mark, st)),
        when(!x.s("run_review").is_empty() || (x.i("parent") == 0 && x.s("owner") != "you" && x.s("owner") != crate::solo::WHO && label == "Done"), || {
            team::run_review(x)
        }),
        if !fam.is_empty() {
            let (tk, usd) = work::spent(id);
            let now = work::now_line(id);
            h!(
                r#"<div class="panel col p16"><div class="row"><span class="eyebrow sp">Made from this task</span>{}<span class="muted t12">{} of {} done</span></div><div class="row">{}</div>
<div class="row nw"><div class="grow">{}</div><span class="mono muted t11 no-shrink" title="Everything made from this request; the $ is an API-price estimate">{} tokens · ~${}</span></div>{}</div>"#,
                rollup_tag(label),
                done,
                total,
                bar((100 * done / total.max(1)) as i64, 6, "var(--ink2)"),
                when(!now.is_empty(), || dots(&format!("Now: {now}"))),
                fmt(tk),
                format!("{usd:.2}"),
                family_rows(tid, &fam)
            )
        } else {
            when(x.s("kind") == "project" && st == "running" && x.s("output").is_empty(), || {
                h!(r#"<div class="panel p16">{}</div>"#, dots("The lead is planning this project: acceptance criteria, risks, tasks and subtasks…"))
            })
        },
        when(!x.s("description").is_empty() && x.s("kind") != "hire", || h!(
            r#"<div class="panel p16">{}{}</div>"#,
            caption("Description"),
            markdown(&images::show(x.s("description")))
        )),
        caption("Agent's report"),
        if x.s("output").is_empty() {
            h!(r#"<div class="muted t14">No report yet. It appears here when the agent finishes.</div>"#)
        } else {
            markdown(tail(x.s("output"), 6000))
        },
        when(!x.s("review_notes").is_empty(), || h!(
            r#"<div class="panel">{}</div>"#,
            fold(
                "notes",
                false,
                h!("{}Review and reply notes", icon("rate_review", 20, "")),
                markdown(&images::show(x.s("review_notes")).replace('\n', "  \n"))
            )
        ))
    )
}

fn skill_names(x: &Row) -> String {
    let have = crate::alts::all(crate::alts::LIB, crate::alts::NEW);
    let name = |id: &String| have.iter().find(|d| d.id == *id).map_or("(removed from the library)".to_string(), |d| d.name.clone());
    x.list("skills").iter().map(name).collect::<Vec<_>>().join(", ")
}

fn details(x: &Row) -> Html {
    let deps: Vec<String> = db::q("SELECT x.id, x.status FROM deps JOIN tasks x ON x.id=deps.depends_on WHERE deps.task_id=?", [x.id()])
        .iter()
        .map(|d| format!("#{} ({})", d.id(), plain(d.s("status"))))
        .collect();
    let or = |v: &str, d: &str| if v.is_empty() { d.to_string() } else { v.to_string() };
    let row = |ic: &str, label: &str, val: Html| {
        h!(
            r#"<div class="row nw g12 top">{}<div><div class="muted t12">{}</div><div class="t14 any">{}</div></div></div>"#,
            icon(ic, 18, "var(--mut)"),
            label,
            val
        )
    };
    let text = |ic: &str, label: &str, v: String| row(ic, label, h!("{}", v));
    h!(
        r#"<div class="panel col g12 p16">{}{}{}{}{}{}{}{}{}{}</div>"#,
        caption("Details"),
        text("person", "Owner", or(&db::labelled(x.i("team_id"), x.s("owner")), "anyone")),
        text("event", "Due", or(x.s("due"), "-")),
        text("flag", "Done when", or(x.s("done_when"), "-")),
        h!(
            "{}{}{}{}",
            row("folder", "Source", h!(r#"<span class="mono t12">{}</span>"#, or(x.s("workdir"), "team folder"))),
            each(clone::others(x), |s| row(
                "folder",
                &format!("Source {}", s.n),
                h!(r#"<span class="t12 any"><span class="mono">{}</span><br>{}{}</span>"#, s.path, s.about, if s.ro { " · read only here" } else { "" })
            )),
            when(!x.list("skills").is_empty(), || text("extension", "Skills", skill_names(x))),
            when(x.i("only") > 0, || text("edit", "May change", source_of(x, x.i("only")).unwrap_or_default()))
        ),
        text("link", "Waits for", or(&deps.join(", "), "-")),
        text("call_split", "From", or(x.s("origin"), "-")),
        when(x.s("owner") != crate::solo::WHO, || text("loop", "Review rounds", x.i("rounds").to_string())),
        when(x.i("merged") > 0, || text("hub", "Done together with", format!("#{}", x.i("merged")))),
        row("data_usage", "Tokens used", token_label(&[x.id()], ["running", "review"].contains(&x.s("status"))))
    )
}

/// Suggested answers, or what a permission means and whether to give it.
fn hints(x: &Row) -> Html {
    let s = auto::suggestions(x).unwrap_or_default();
    let t = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    match auto::hint_state(x, &db::get_team(x.i("team_id"))) {
        "answers" => h!(
            "{}{}",
            caption("Suggested answers"),
            each(s["answers"].as_array().into_iter().flatten().take(3), |a| {
                let full = t(a, "answer");
                let short = head(&full, 70);
                h!(
                    r#"<div>{}{}</div>"#,
                    btn(&if short.len() < full.len() { format!("{short}…") } else { full.clone() }, "")
                        .cls("outline left w100")
                        .tip(head(&full, 500))
                        .js("fill")
                        .a("data-to", "text")
                        .a("data-text", &full),
                    when(!t(a, "why").is_empty(), || h!(r#"<div class="muted t11" style="padding:2px 4px">{}</div>"#, t(a, "why")))
                )
            })
        ),
        "permission" => h!(
            "{}{}{}{}",
            caption("Suggestion"),
            when(!t(&s, "explain").is_empty(), || h!(r#"<div class="t14">{}</div>"#, t(&s, "explain"))),
            match s["recommend"].as_str() {
                Some("approve") => h!("<div>{}</div>", tag("Recommend: approve", "var(--okbg)", "var(--ok)")),
                Some("deny") => h!("<div>{}</div>", tag("Recommend: deny", "var(--badbg)", "var(--bad)")),
                Some("check") => h!("<div>{}</div>", tag("Recommend: check first", "var(--askbg)", "var(--ask)")),
                _ => Html::default(),
            },
            when(!t(&s, "why").is_empty(), || small(&t(&s, "why")))
        ),
        "waiting" => dots("Suggestions coming…"),
        "paused" => small("Start the team to get suggestions"),
        _ => Html::default(),
    }
}

pub fn page(id: i64) -> Res<Reply> {
    let x = there("tasks", id)?;
    let (tid, key) = (x.i("team_id"), x.s("jira_key"));
    let team = db::get_team(tid);
    let alone = team.on("solo");
    let owner = if x.s("owner").is_empty() { "lead" } else { x.s("owner") };
    let mut names = vec![owner.to_string()];
    for n in std::iter::once("lead".to_string()).chain(T::names(team.s("path"))) {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let names: Vec<(String, String)> = names.into_iter().map(|n| (n.clone(), db::labelled(tid, &n))).collect();
    let near =
        if team.i("group_id") > 0 { db::q("SELECT name FROM teams WHERE group_id=? AND id!=? ORDER BY name", [team.i("group_id"), tid]) } else { vec![] };
    let rows = db::q("SELECT * FROM (SELECT id, ts, text FROM logs WHERE task_id=? ORDER BY id DESC LIMIT 200) ORDER BY id", [id]);
    page_(
        &format!("#{id} {}", head(x.s("title"), 60)),
        "",
        2,
        h!(
            r#"<div class="row nw top g16"><div class="col grow g12">{}{}<div class="panel" style="overflow:hidden"><div class="row" style="padding:8px 16px;border-bottom:1px solid var(--line)">{}<span class="b">Activity</span></div><div class="scroll" data-bottom style="height:288px">{}</div></div></div>
<div class="col no-shrink g12" style="width:330px">{}<div class="panel col p16" data-form>{}{}{}{}{}<div class="row">{}{}</div>{}</div>{}{}</div></div>"#,
            live("t-head", header(&x)),
            live("t-main", main(&x)),
            icon("terminal", 20, "var(--mut)"),
            live(
                "t-log",
                h!(
                    "{}{}",
                    when(rows.is_empty(), || h!(r#"<div class="muted t14" style="padding:8px 16px">Nothing yet.</div>"#)),
                    each(&rows, |l| h!(
                        r#"<div class="row nw top g12 mono t12" style="padding:2px 16px"><span class="muted no-shrink">{}</span><span class="tx2 any">{}</span></div>"#,
                        stamp_at(l.f("ts"), "%H:%M:%S"),
                        head(l.s("text"), 600)
                    ))
                )
            ),
            live(
                "t-details",
                h!(
                    r#"{}<div class="panel mt8">{}</div>"#,
                    details(&x),
                    fold(
                        "times",
                        false,
                        h!("When it happened"),
                        h!(
                            r#"<div class="col g4 t12"><div class="row nw"><span class="sp">Added</span><span class="muted">{}</span></div>{}</div>"#,
                            date_time(x.f("created")),
                            each(db::times(&[id]), |p| h!(
                                r#"<div class="row nw"><span class="sp">{}</span><span class="muted">{}</span></div>"#,
                                plain(p.s("status")),
                                date_time(p.f("ts"))
                            ))
                        )
                    )
                )
            ),
            lively("t-hints", "col", "", hints(&x)),
            caption("Reply to the agent"),
            area("text", "", "").a("aria-label", "Reply to the agent").ph("Your answer, decision or correction…"),
            pics(&tid.to_string()),
            when(!alone, || select("owner", "Send to", &names, owner).into_html()),
            btn("Send and retry", "send").cls("grow").post(format!("/do/task/reply/{id}")),
            when(x.s("kind") != "hire", || btn("Mark done", "check").flat().post(format!("/do/task/status/{id}/done")).into_html()),
            when(!alone, || {
                btn("Save as test", "fact_check")
                    .cls("flat small dim")
                    .dlg(format!("/dlg/tests/edit?team={tid}&task={id}"))
                    .tip("Keep this job and its right result, so the team is tested on it from now on")
                    .into_html()
            }),
            when(!key.is_empty(), || h!(
                r#"<div class="panel col p16" data-form>{}<div class="muted t12">Nothing is sent to Jira unless you press a button here.</div>{}{}<div class="row">{}{}</div></div>"#,
                caption(&format!("Jira · {key}")),
                area("comment", "Comment", &format!("Agent Team Studio: task #{id} ({}).", x.s("title"))),
                check("report", "Include the agent's report", true),
                btn("Post comment", "send").post(format!("/do/jira/comment/{id}")),
                btn("Move issue…", "").flat().dlg(format!("/dlg/jira/move/{id}"))
            )),
            when(!near.is_empty(), || h!(
                r#"<div class="panel col p16" data-form>{}{}{}<div>{}</div></div>"#,
                caption("Ask another team"),
                select("team", "Team", &same(near.iter().map(|t| t.s("name"))), near[0].s("name")),
                input("ask", "What you need from them", ""),
                btn("Send request", "").flat().post(format!("/do/task/ask/{id}"))
            ))
        ),
    )
}

/// On a request that works on its own branch: what the agents changed, and Merge / Push / Discard (each asks first).
pub fn changes(id: i64) -> Html {
    let all = clone::waiting(id);
    let many = clone::parts(id).len() > 1;
    let busy = all.iter().filter_map(|p| clone::changes(*p)).any(|c| c.busy.is_some() || c.dirty > 0 || c.base.is_empty());
    h!(
        r#"<div class="col g12">{}{}</div>"#,
        when(all.len() > 1, || h!(
            r#"<div class="panel row p16 g12"><span class="sp t14">These sources belong together. Test them together, then merge them together.</span>{}</div>"#,
            btn("Merge all", "merge").off(busy).dlg(format!("/dlg/git/merge-all/{id}"))
        )),
        each(&all, |p| part_changes(*p, many))
    )
}

/// The sources of this request that are not `p` and still wait, or were settled already: a warning not to release one alone.
fn not_alone(p: clone::Part) -> Option<String> {
    let names = |v: Vec<clone::Part>| v.into_iter().map(clone::label).collect::<Vec<_>>().join(", ");
    let open = clone::waiting(p.0);
    let work = |x: &clone::Part| clone::changes(*x).is_some_and(|c| !c.commits.is_empty() || c.dirty > 0);
    let wait: Vec<_> = open.iter().copied().filter(|x| *x != p && work(x)).collect();
    let past = clone::parts(p.0).into_iter().filter(|x| *x != p && !open.contains(x));
    let past: Vec<_> = past.filter(|x| clone::part(*x).is_some_and(|r| !r.s("branch").is_empty())).collect();
    if !wait.is_empty() {
        Some(format!("{} has its own changes that are not merged yet. Don't release one without the other.", names(wait)))
    } else if !past.is_empty() {
        Some(format!("{} is already merged or discarded, and this one is still open. Don't release one without the other.", names(past)))
    } else {
        None
    }
}

fn part_changes(p: clone::Part, many: bool) -> Html {
    let Some(c) = clone::changes(p) else { return Html::default() };
    let at = format!("{}/{}", p.0, p.1);
    let none = c.commits.is_empty();
    let alone = not_alone(p).filter(|_| clone::waiting(p.0).len() == 1);
    let warn: Vec<String> = [
        (alone.is_some(), alone.unwrap_or_default()),
        (c.dirty > 0, format!("{} file(s) are not committed: merge waits, because it would lose them. They are in {}", c.dirty, c.worktree)),
        (c.behind > 0, format!("{} has {} newer commit(s), so merging may clash", c.base, c.behind)),
        (c.busy.is_some(), format!("Task #{} is still working: merge and discard wait for it", c.busy.unwrap_or(0))),
    ]
    .into_iter()
    .filter(|w| w.0)
    .map(|w| w.1)
    .collect();
    let line = |l: &str| {
        let col = match l.as_bytes() {
            [b'+', ..] => "color:var(--ok)",
            [b'-', ..] => "color:var(--bad)",
            [b'@', ..] => "color:var(--ink2)",
            _ => "",
        };
        h!("<div style=\"{}\">{}</div>", col, if l.is_empty() { " " } else { l })
    };
    h!(
        r#"<div class="panel col p16"><div class="row">{}<span class="b">Code changes{}</span>{}{}{}</div><div class="tx2 t12 any">The team works in its own copy: {}. Your folder is not changed until you merge.</div>{}{}{}{}<div class="row">{}{}{}</div></div>"#,
        icon("call_split", 20, "var(--ink2)"),
        if many { format!(" in {}", clone::label(p)) } else { String::new() },
        tag(&c.branch, "var(--hover)", "var(--ink2)"),
        when(!c.base.is_empty(), || h!(r#"<span class="muted t14">from {}</span>"#, c.base)),
        when(!c.pushed_as.is_empty(), || tag(&format!("pushed as {}", c.pushed_as), "var(--okbg)", "var(--ok)")),
        c.worktree,
        when(none, || h!(r#"<div class="muted t14">No commits yet.</div>"#)),
        each(c.commits.iter().take(12), |[hash, what, at]| h!(r#"<div class="mono t12 any">{}  {} · {}</div>"#, hash, what, at)),
        when(!c.stat.is_empty(), || h!(
            r#"<div class="mono t12 tx2 pre">{}</div>{}"#,
            c.stat,
            fold(
                &format!("diff{}", p.1),
                false,
                h!("Show all changes"),
                h!(
                    r#"<div class="mono t12 pre any sel scroll" style="max-height:60vh;background:var(--side);border-radius:8px;padding:10px">{}{}</div>"#,
                    each(c.diff.lines(), line),
                    if c.diff.len() >= 300_000 { "… (cut here, too long to show)" } else { "" }
                )
            )
        )),
        when(!warn.is_empty(), || h!(r#"<div class="warn t12">{}</div>"#, warn.join(" · "))),
        when(!c.base.is_empty(), || btn(&format!("Merge into {}", c.base), "merge")
            .off(none || c.busy.is_some() || c.dirty > 0)
            .dlg(format!("/dlg/git/merge/{at}"))
            .into_html()),
        when(!c.url.is_empty(), || btn("Push branch", "cloud_upload").outline().off(none).dlg(format!("/dlg/git/push/{at}")).into_html()),
        btn("Discard", "delete_outline").cls("flat red").off(c.busy.is_some()).dlg(format!("/dlg/git/discard/{at}"))
    )
}

/// "merge/12/1": what to do, and with which source of which request.
fn source<'a>(p: &[&'a str]) -> Res<(&'a str, clone::Part)> {
    match p {
        [what, id, n] => Ok((*what, clone::Part(super::id(id), n.parse().map_err(|_| NONE)?))),
        _ => Err(NONE.into()),
    }
}

pub fn git_dlg(p: &[&str]) -> Res<Reply> {
    if let ["merge-all", id] = p {
        let id = super::id(id);
        let list: Vec<String> = clone::waiting(id).into_iter().filter_map(|p| Some(format!("{} into {}", clone::label(p), clone::changes(p)?.base))).collect();
        return confirm(
            "Merge all sources?",
            h!(
                r#"<div class="t14 any">This merges {} in your folders and removes the copies. All are checked first: if one can't be merged, none is. Nothing is pushed.</div>"#,
                list.join(", and ")
            ),
            btn("Merge all", "merge").post(format!("/do/changes/merge-all/{id}")),
            "Cancel",
        );
    }
    let (what, id) = source(p)?;
    let what = &what;
    let c = clone::changes(id).ok_or("These changes are no longer there.")?;
    let yes = |label: &str, ic: &str| btn(label, ic).post(format!("/do/changes/{what}/{}/{}", id.0, id.1));
    let text = |t: String| h!(r#"<div class="t14 any">{}</div>"#, t);
    match *what {
        "merge" => confirm(
            &format!("Merge into {}?", c.base),
            text(format!(
                "This merges {} into {} in your folder and removes the copy. Nothing is pushed. {}",
                c.branch,
                c.base,
                not_alone(id).unwrap_or_default()
            )),
            yes("Merge", "merge"),
            "Cancel",
        ),
        "discard" => confirm(
            "Discard these changes?",
            text(format!(
                "This deletes the copy and the branch {} on this PC, with its commits{}. It can't be undone (a pushed copy on the server stays).",
                c.branch,
                if c.dirty > 0 { format!(" and {} file(s) that are in no commit", c.dirty) } else { String::new() }
            )),
            yes("Discard", "delete_outline"),
            "Cancel",
        ),
        "push" if !c.pushed_as.is_empty() => {
            confirm("Push this branch?", text(format!("The new commits go to {} on {}.", c.pushed_as, c.url)), yes("Push", "cloud_upload"), "Cancel")
        }
        "push" => {
            let (kind, name) = clone::suggest_name(id);
            let base = if c.base.is_empty() { "your main branch" } else { &c.base };
            confirm(
                "Push this branch?",
                h!(
                    r#"{}<div class="row nw">{}{}</div>{}"#,
                    text(format!(
                        "Sends this work to {} as a new branch, for a pull request into {base}. Nothing else is pushed. If a Git sign-in window opens, sign in there.",
                        c.url
                    )),
                    select("type", "Type", &same(clone::TYPES), &kind).sty("width:130px"),
                    input("name", "Branch name on the server", name.split_once('/').map_or(&name, |(_, n)| n)).cls("grow mono"),
                    small(
                        "The full name is type/name. Made from the Jira issue if the task has one, else from its title. Link Jira before pushing: the name can't change after the first push."
                    )
                ),
                yes("Push", "cloud_upload"),
                "Cancel",
            )
        }
        _ => Err(NONE.into()),
    }
}

pub fn git_act(p: &[&str], r: &Form) -> Res<Do> {
    if let ["merge-all", id] = p {
        return Ok(Do::new().close().ok(&clone::merge_all(super::id(id))?));
    }
    let (what, id) = source(p)?;
    let msg = match what {
        "merge" => clone::merge(id)?,
        "discard" => clone::discard(id)?,
        "push" => clone::push(id, &if r.has("name") { format!("{}/{}", r.s("type"), r.s("name")) } else { String::new() })?,
        _ => return Err(NONE.into()),
    };
    Ok(Do::new().close().ok(&msg))
}

pub fn dlg(_p: &[&str], _r: &Form) -> Res<Reply> {
    Err(NONE.into())
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let [what, id, rest @ ..] = p else { return Err(NONE.into()) };
    let x = there("tasks", super::id(id))?;
    let id = x.id();
    let d = Do::new();
    match (*what, rest) {
        ("plan", [choice]) => Ok(d.ok(&work::decide_plan(id, choice, r.s("note"))?).clear(&["note"])),
        ("hire", [yes]) => {
            work::hire(id, *yes == "1")?;
            Ok(d)
        }
        ("board", ["1"]) if r.s("port").is_empty() => Err("Type the port of the board first.".into()),
        ("board", [yes]) => {
            let port = if cfg!(windows) { r.s("port").to_uppercase() } else { r.s("port").to_string() };
            work::hardware(id, if *yes == "1" { &port } else { "" });
            Ok(d.clear(&["port"]))
        }
        ("trust", []) => {
            let folder = trust_of(&x).ok_or("This task no longer asks for that.")?;
            trust::trust(&folder, &ai::claude_config(ai::for_path(&folder).as_ref()))?;
            db::set_task(id, &[("status", "todo"), ("reason", ""), ("pending_allow", "[]")]);
            db::log(&format!("You trusted this folder in Claude Code: {folder}"), id);
            Ok(d.ok("Folder trusted; the task will run again."))
        }
        ("without", []) => {
            work::go_without(id)?;
            Ok(d)
        }
        ("allow", []) => {
            work::approve(id)?;
            Ok(d)
        }
        ("reply", []) => {
            work::reply(id, &take(r, "text"), r.s("owner"), "you")?;
            let done = work::finished(db::get_task(id).s("status"));
            Ok(d.clear(&["text"]).ok(if done { "This task is now done." } else { "Sent. The agent will pick it up." }))
        }
        ("ask", []) => {
            if r.s("ask").is_empty() {
                return Err("Write what you need from them.".into());
            }
            let (team, ask) = (r.s("team").to_string(), r.s("ask").to_string());
            spawn(
                move || {
                    let _ = work::request_team(id, &team, &ask).map_err(|e| db::log(&e, id));
                },
                move |e| db::log(&format!("The request to the other team failed: {e}"), id),
            );
            Ok(d.clear(&["ask"]).ok("Their lead is planning it."))
        }
        _ => Err(NONE.into()),
    }
}
