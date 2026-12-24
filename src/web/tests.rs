//! The Tests tab: what good means for a team, its tests (real past jobs), and the score of each run.
use super::{Do, Form, NONE, Reply, common::*, confirm, dialog, full, html::*, live, team, there};
use crate::{db, images, team as T, team_tests as tests, util::*, work};

pub fn page(tid: i64) -> Res<Reply> {
    let (t, c) = (db::get_team(tid), tests::criteria(tid));
    full(
        &format!("Tests · {}", t.s("name")),
        &format!("team{tid}"),
        2,
        h!(
            r#"{}<div class="fill scroll" data-keep="tests"><div class="col g12" style="padding:16px 24px">{}<div class="panel col p16" data-form><div class="sb t16">What good means for this team</div><div class="muted t12">The agents see this in every task, the reviewer checks it, and tests are marked against it.</div>{}{}{}<div>{}</div></div></div></div>"#,
            team::head(tid, "Tests"),
            live("tests", body(tid)),
            area("good", "Good work (one check per line)", &c.good.join("\n")),
            area("critical", "Critical mistakes (one per line): a single one fails the whole run", &c.critical.join("\n")),
            number("pass_mark", "Pass mark, in %", c.pass_mark, 1, 100).sty("width:160px"),
            btn("Save", "").post(format!("/do/tests/criteria/{tid}"))
        ),
    )
}

fn body(tid: i64) -> Html {
    let (state, why) = tests::status(tid);
    let (bg, fg, word) = match state {
        "passed" => ("var(--okbg)", "var(--ok)", "Passed"),
        "failed" => ("var(--badbg)", "var(--bad)", "Not good enough yet"),
        "running" => ("var(--runbg)", "var(--run)", "Running"),
        _ => ("var(--askbg)", "var(--ask)", "Not proven yet"),
    };
    let (runs, all, mark) = (tests::runs(tid, 10), tests::all_for(tid), tests::criteria(tid).pass_mark);
    let last = runs.first().and_then(|r| r.json("results").as_array().cloned()).unwrap_or_default();
    let running = state == "running";
    let one = |t: &db::Row| {
        let r = last.iter().find(|r| r["test_id"].as_i64() == Some(t.id()));
        let (ic, col, tip) = match r.and_then(|r| r["verdict"].as_str()) {
            Some("pass") => ("check_circle", "var(--ok)", "Passed"),
            Some("fail") => ("cancel", "var(--bad)", "Failed"),
            Some(_) => ("error", "var(--ask)", "No result"),
            None => ("radio_button_unchecked", "var(--faint)", "Not run"),
        };
        h!(
            r#"<div class="panel p12"><div class="row nw g12"><span title="{}">{}</span><div class="grow"><div class="sb t14 trunc">{}</div><div class="muted t12">{}</div></div>{}{}{}</div>{}</div>"#,
            tip,
            icon(ic, 20, col),
            t.s("title"),
            db::display(tid, t.s("owner")),
            when(r.is_some_and(|r| r["critical"] == true), || tag("Critical mistake", "var(--badbg)", "var(--bad)")),
            ibtn("edit", "Edit").cls("small").dlg(format!("/dlg/tests/edit?team={tid}&id={}", t.id())),
            ibtn("delete_outline", "Delete this test").cls("small").post(format!("/do/tests/delete/{}", t.id())),
            each(r, |r| {
                let answer = work::text(&r["answer"]);
                h!(
                    r#"<div class="tx2 t13 any" style="margin:6px 0 0 32px">{}</div>{}"#,
                    work::text(&r["why"]),
                    when(!answer.is_empty(), || fold(
                        &format!("a{}", t.id()),
                        false,
                        h!(r#"<span class="muted t14">The agent's answer</span>"#),
                        markdown(&images::show(&answer))
                    ))
                )
            })
        )
    };
    let past = |r: &db::Row| {
        let s = tests::score(r, mark);
        let (word, good) = match r.s("status") {
            "done" => (if s.ok { "Passed" } else { "Below the bar" }, s.ok),
            "running" => ("Running", false),
            _ => ("Not finished", false),
        };
        let tokens: i64 = r.json("results").as_array().into_iter().flatten().filter_map(|x| x["tokens"].as_i64()).sum();
        h!(
            r#"<div class="row g16 t13" style="padding:8px 16px;border-bottom:1px solid var(--line)"><span class="muted">{}</span><span class="sb">{} of {} ({}%){}</span><span style="color:{}">{}</span><span class="sp"></span><span class="mono muted">{} tokens</span></div>"#,
            stamp_at(r.f("started"), "%d %b %Y, %H:%M"),
            s.good,
            s.total,
            s.pct,
            if s.critical > 0 { format!(", {} critical", s.critical) } else { String::new() },
            if good { "var(--ok)" } else { "var(--ink2)" },
            word,
            fmt(tokens)
        )
    };
    h!(
        r#"<div class="col g12"><div style="background:{};border-radius:7px;padding:14px 18px"><div class="b t16" style="color:{}">{}</div><div class="t14">{}{}</div></div><div class="row"><span class="sb t16 sp">Tests ({})</span>{}{}</div>{}{}{}</div>"#,
        bg,
        fg,
        word,
        why,
        if running { format!(" {} of {} done.", last.len(), all.len()) } else { String::new() },
        all.len(),
        btn("Add test", "add").cls("outline").dlg(format!("/dlg/tests/edit?team={tid}")),
        if running {
            btn("Stop", "stop").cls("outline red").post(format!("/do/tests/stop/{tid}"))
        } else {
            btn("Run tests", "play_arrow").dlg(format!("/dlg/tests/run?team={tid}"))
        },
        when(all.is_empty(), || h!(
            r#"<div class="panel" style="padding:24px"><div class="sb">Add 5 to 10 real jobs from the past where you know the right result.</div><div class="muted t14">Include easy, normal and tricky ones. You can also open a finished task and press “Save as test”.</div></div>"#
        )),
        each(&all, one),
        when(!runs.is_empty(), || h!(r#"<div class="sb t16 mt8">Past runs</div><div class="panel">{}</div>"#, each(&runs, past)))
    )
}

/// Add or change a test, or make one from a task (then you only correct the expected result).
fn edit(tid: i64, r: &Form) -> Res<Reply> {
    let team = there("teams", tid)?;
    let (mut x, from) = (db::Row::default(), r.has("task"));
    let mut job = [String::new(), String::new()];
    if from {
        x = there("tasks", r.i("task"))?;
        job = [format!("{}\n\n{}", x.s("title"), x.s("description")).trim().to_string(), tail(x.s("output"), 3000).to_string()];
        if x.s("review_notes").contains("[you]") {
            job[1] += &format!("\n\nYour corrections:\n{}", x.s("review_notes").trim());
        }
    } else if r.has("id") {
        x = there("tests", r.i("id"))?;
        job = [x.s("task").into(), x.s("expected").into()];
    }
    let mut names = vec!["lead".to_string()];
    names.extend(T::names(team.s("path")));
    let who = if names.iter().any(|n| n == x.s("owner")) { x.s("owner") } else { "lead" }.to_string();
    let names: Vec<(String, String)> = names.into_iter().map(|n| (n.clone(), db::labelled(tid, &n))).collect();
    dialog(
        704,
        0,
        h!(
            r#"<h2>{}</h2><div class="muted t12">Best is a real job from the past where you know the right result. During a test the agent can only read files.</div>{}{}{}{}{}<div class="row nw">{}{}</div><div class="row right">{}{}</div>"#,
            if r.has("id") { "Edit test" } else { "New test" },
            input("title", "Short name", x.s("title")),
            area("job", "The job, as you would give it to the team", &job[0]),
            pics(&tid.to_string()),
            area("expected", "The right result (the agent never sees this)", &job[1])
                .ph("e.g. The cause is the missing null check in ota_begin(). The fix must also free the buffer."),
            when(from, || h!(r#"<div class="warn t12">This is the agent's own report. Change it to what the right result is.</div>"#)),
            select("owner", "Who does it", &names, &who).sty("width:33%"),
            input("workdir", "Source code folder (optional)", x.s("workdir"))
                .cls("grow")
                .tip("For a bug that is already fixed, point to a copy of the code from before the fix"),
            btn("Cancel", "").flat().js("close"),
            btn("Save test", "").post(format!("/do/tests/save/{tid}/{}", r.i("id")))
        ),
    )
}

pub fn dlg(p: &[&str], r: &Form) -> Res<Reply> {
    let tid = r.i("team");
    match p {
        ["edit"] => edit(tid, r),
        ["run"] => {
            let n = tests::all_for(there("teams", tid)?.id()).len();
            if n == 0 {
                return Err("Add a test first.".into());
            }
            confirm(
                &format!("Run {n} test{}?", s(n)),
                h!(
                    r#"<div class="tx2 t14">Uses about {} tokens (a rough estimate) of your Claude allowance. The agents can only read files during tests. You can stop at any time.</div>"#,
                    fmt(tests::estimate(tid))
                ),
                btn("Run tests", "play_arrow").post(format!("/do/tests/start/{tid}")),
                "Cancel",
            )
        }
        _ => Err(NONE.into()),
    }
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let d = Do::new();
    match p {
        ["save", tid, id] => {
            let tid = there("teams", super::id(tid))?.id();
            if r.s("job").is_empty() || r.s("expected").is_empty() {
                return Err("Write the job and the right result.".into());
            }
            tests::save(tid, super::id(id), r.s("title"), &take(r, "job"), r.s("expected"), r.s("owner"), &good_folder(r)?);
            Ok(d.close().ok("Test saved. Run it in the Tests tab."))
        }
        ["delete", id] => {
            db::ex("DELETE FROM tests WHERE id=?", [super::id(id)]);
            Ok(d)
        }
        ["criteria", tid] => {
            let lines = |k: &str| r.s(k).lines().map(str::to_string).collect::<Vec<_>>();
            tests::set_criteria(there("teams", super::id(tid))?.id(), lines("good"), lines("critical"), r.s("pass_mark"));
            Ok(d.ok("Saved"))
        }
        ["start", tid] => {
            tests::start(there("teams", super::id(tid))?.id())?;
            Ok(d.close())
        }
        ["stop", tid] => {
            tests::stop(super::id(tid));
            Ok(d.say("Stopping…"))
        }
        _ => Err(NONE.into()),
    }
}
