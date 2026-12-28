//! "My tasks" on a team's page: what you gave the team, with the lead's tasks folded inside, and your own list. The own
//! list is a table of its own (todos), so no agent, plan or schedule ever sees it.
use super::{Do, Form, NONE, Reply, common::*, confirm, dialog, html::*, live, tasks, there};
use crate::{db, db::NewTask, db::Row, util::*, work};

/// A request, how far it is and when things happened.
struct Given {
    t: Row,
    label: &'static str,
    fam: Vec<Row>,
    past: Vec<Row>, // the saved status changes of it and its tasks, oldest first
    closed: bool,
}

fn given(t: Row) -> Given {
    let fam: Vec<Row> = work::tree(t.id(), false).into_iter().map(|(_, k)| k).collect();
    let ids: Vec<i64> = std::iter::once(t.id()).chain(fam.iter().map(Row::id)).collect();
    let (label, past) = (work::rollup(t.id()).0, db::times(&ids));
    // closed until work starts again; what finished before times were saved counts as closed
    let again = past.iter().filter(|p| !work::finished(p.s("status")) && p.s("status") != "cancelled").map(|p| p.f("ts")).fold(0.0, f64::max);
    let closed = label == "Done" && (past.is_empty() || t.f("closed") > again);
    Given { t, label, fam, past, closed }
}

impl Given {
    fn stamps(&self) -> Vec<String> {
        let mut v = vec![format!("Given {}", date_time(self.t.f("created")))];
        let mut add = |what: &str, ts: Option<f64>| v.extend(ts.map(|ts| format!("{what} {}", date_time(ts))));
        let last = |f: &dyn Fn(&Row) -> bool| self.past.iter().rfind(|p| f(p)).map(|p| p.f("ts"));
        add("Started", self.past.iter().find(|p| p.s("status") == "running").map(|p| p.f("ts")));
        match self.label {
            "Done" => add("Finished", last(&|p| p.s("status") == "done").or_else(|| last(&|p| p.s("status") == "approved"))),
            "Needs you" => {
                let asks = |id: i64| std::iter::once(&self.t).chain(&self.fam).any(|k| k.id() == id && k.s("status") == "needs_you");
                add("Waiting for you since", last(&|p| p.s("status") == "needs_you" && asks(p.i("task_id"))));
            }
            _ => add("Last change", last(&|_| true)),
        }
        add("Closed", (self.closed && self.t.f("closed") > 0.0).then(|| self.t.f("closed")));
        v
    }

    fn now(&self) -> String {
        let why = |st: &str| std::iter::once(&self.t).chain(&self.fam).find(|k| k.s("status") == st).map_or(String::new(), |k| head(k.s("reason"), 200).into());
        match self.label {
            "Done" if self.closed => "You closed it.".into(),
            "Done" => "The team finished. Look at the result, then close it.".into(),
            "Needs you" => why("needs_you"),
            "Stopped" => why("stopped"),
            "Lead is planning" => "The lead is making the plan.".into(),
            "In progress" => work::now_line(self.t.id()),
            _ if !db::get_team(self.t.i("team_id")).on("running") => "The team is paused. Press Start team to begin.".into(),
            _ => "Waiting to start.".into(),
        }
    }

    fn card(&self) -> Html {
        let (id, tid) = (self.t.id(), self.t.i("team_id"));
        let (n, d) = (self.fam.len(), self.fam.iter().filter(|k| work::finished(k.s("status"))).count());
        let at = |k: &Row| self.past.iter().rfind(|p| p.i("task_id") == k.id()).map_or(k.f("created"), |p| p.f("ts"));
        h!(
            r#"<div class="panel col g8 p16" data-item><div class="row nw"><span class="mono muted t12">#{}</span><a class="plain sb t16 grow any" href="/task/{}">{}</a>{}</div>
<div class="tx2 t13 any">{}</div><div class="row muted t12" style="gap:2px 16px">{}</div>
<div class="row g12">{}{}{}</div>{}</div>"#,
            id,
            id,
            title_of(&self.t),
            match self.label {
                "Done" if self.closed => tag("Closed", "var(--hover)", "var(--ink2)"),
                "Done" => tag("Ready for your check", "var(--okbg)", "var(--ok)"),
                l => rollup_tag(l),
            },
            self.now(),
            each(self.stamps(), |x| h!("<span>{}</span>", x)),
            when(n > 0, || h!(
                r#"<div class="row nw grow" style="min-width:160px">{}<span class="muted t12 no-shrink">{} of {} done</span></div>"#,
                bar((100 * d / n.max(1)) as i64, 6, "var(--ink2)"),
                d,
                n
            )),
            when(!self.t.s("due").is_empty(), || h!(r#"<span class="warn t12">Due {}</span>"#, self.t.s("due"))),
            match (self.label, self.closed) {
                ("Done", false) => btn("Checked, close it", "check").cls("small").post(format!("/do/mine/close/{id}")).into_html(),
                ("Done", true) if self.t.f("closed") > 0.0 => btn("Open again", "replay").cls("small").post(format!("/do/mine/open/{id}")).into_html(),
                _ => Html::default(),
            },
            when(n > 0, || fold(
                &format!("mine{id}"),
                false,
                h!(r#"<span class="t13">{} task{} the lead made for this</span>"#, n, s(n)),
                each(&self.fam, |k| h!(
                    r#"<div class="row hov link" style="padding:6px 8px;border-radius:7px;gap:2px 10px" data-go="/task/{}">{}<span class="mono muted t11">#{}</span><span class="grow t13 any" style="min-width:140px">{}</span><span class="tx2 t12">{}</span><span class="t12" style="width:74px;color:{}">{}</span><span class="muted t12">{}</span></div>"#,
                    k.id(),
                    dot(color(k.s("status"))),
                    k.id(),
                    title_of(k),
                    if k.s("owner").is_empty() { "anyone".into() } else { db::display(tid, k.s("owner")) },
                    color(k.s("status")),
                    plain(k.s("status")),
                    date_time(at(k))
                ))
            ))
        )
    }
}

fn own(x: &Row) -> Html {
    let (id, done) = (x.id(), x.f("done") > 0.0);
    h!(
        r#"<div class="it col g0" data-item><div class="row nw">{}<span class="warn t12 no-shrink">{}</span>{}</div><div class="muted t12" style="padding-left:24px">Added {}{}</div></div>"#,
        check("done", x.s("title"), done)
            .cls(if done { "grow any muted" } else { "grow any" })
            .sty(if done { "min-width:0;text-decoration:line-through" } else { "min-width:0" })
            .change(format!("/do/mine/tick/{id}")),
        when(!done && !x.s("due").is_empty(), || h!("Due {}", x.s("due"))),
        menu(
            &format!("own{id}"),
            ibtn("more_horiz", "More").cls("small"),
            h!(
                "{}{}{}",
                when(!done, || item("Give to the team", "").post(format!("/do/mine/hand/{id}")).into_html()),
                item("Edit", "").dlg(format!("/dlg/mine/edit/{id}")),
                item("Delete", "").dlg(format!("/dlg/mine/delete/{id}"))
            )
        ),
        date_time(x.f("created")),
        when(done, || h!(". Done {}", date_time(x.f("done"))))
    )
}

fn lists(tid: i64) -> Html {
    let (closed, open): (Vec<Given>, Vec<Given>) = work::requests(tid).into_iter().map(given).partition(|g| g.closed);
    let mine = db::q("SELECT * FROM todos WHERE team_id=? ORDER BY done>0, done DESC, id DESC", [tid]);
    let left = mine.iter().filter(|x| x.f("done") == 0.0).count();
    h!(
        r#"<div class="row top g16"><section class="col g12" style="flex:3 1 420px;min-width:0"><div class="row"><h2>I gave to the team</h2><span class="muted t12">Stays here until you close it</span></div>{}{}{}</section>
<section class="col g12" style="flex:2 1 280px;min-width:0"><div class="row"><h2>Only for me</h2><span class="muted t12">Agents never touch these</span></div>{}</section></div>"#,
        when(open.is_empty(), || h!(r#"<div class="panel p16 muted">Nothing open. Write a task above and press Give to the team.</div>"#)),
        each(&open, Given::card),
        when(!closed.is_empty(), || fold(
            "closed",
            false,
            h!("<span>Closed ({})</span>", closed.len()),
            h!(r#"<div class="col g12">{}</div>"#, each(&closed, Given::card))
        )),
        if mine.is_empty() {
            h!(r#"<div class="panel p16 muted">Nothing yet. Write a task above and press Keep for me.</div>"#)
        } else {
            h!(r#"<div class="panel list">{}<div class="it muted t12">{} open, {} done</div></div>"#, each(&mine, own), left, mine.len() - left)
        }
    )
}

pub fn view(tid: i64) -> Html {
    h!(
        r#"<div class="fill scroll" data-keep="mine"><div class="col g16"><div class="panel p16 row" data-form>{}{}{}</div>{}{}</div></div>"#,
        input("todo", "", "")
            .a("aria-label", "New task")
            .a("maxlength", "300")
            .ph("What needs to be done?")
            .cls("grow")
            .sty("min-width:220px")
            .a("data-enter", ""),
        btn("Keep for me", "").cls("outline").a("data-main", "").post(format!("/do/mine/keep/{tid}")).tip("Goes to your own list. No agent works on it"),
        btn("Give to the team", "").post(format!("/do/mine/give/{tid}")).tip("The lead plans it and gives it to the team"),
        live("mine", lists(tid)),
        no_match()
    )
}

pub fn dlg(p: &[&str]) -> Res<Reply> {
    let [what, id] = p else { return Err(NONE.into()) };
    let x = there("todos", super::id(id))?;
    match *what {
        "edit" => dialog(
            480,
            0,
            h!(
                r#"<h2>Edit my task</h2>{}{}<div class="row right">{}{}</div>"#,
                input("todo", "Task", x.s("title")).a("maxlength", "300").a("autofocus", ""),
                input("due", "Due date (optional)", x.s("due")).a("type", "date"),
                btn("Cancel", "").flat().js("close"),
                btn("Save", "").post(format!("/do/mine/save/{}", x.id()))
            ),
        ),
        "delete" => confirm(
            "Delete this task?",
            h!(r#"<div class="tx2 any">{}</div><div class="muted t14">It is removed from your list. This can't be undone.</div>"#, x.s("title")),
            btn("Delete", "delete_outline").cls("red").post(format!("/do/mine/delete/{}", x.id())),
            "Keep it",
        ),
        _ => Err(NONE.into()),
    }
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let [what, id] = p else { return Err(NONE.into()) };
    let (id, title, d) = (super::id(id), r.s("todo"), Do::new());
    if ["keep", "give", "save"].contains(what) && title.is_empty() {
        return Err("Write what needs to be done first.".into());
    }
    match *what {
        "keep" | "give" => {
            if there("teams", id)?.on("solo") {
                return Err(NONE.into());
            }
            if *what == "give" {
                return Ok(d.clear(&["todo"]).ok(&tasks::plan(id, NewTask { title, ..Default::default() })));
            }
            db::ex("INSERT INTO todos(team_id,title,created) VALUES(?,?,?)", rusqlite::params![id, title, now()]);
            Ok(d.clear(&["todo"]).ok("Added to your list"))
        }
        "close" | "open" => {
            let g = given(there("tasks", id)?);
            if *what == "open" {
                db::set_task(id, &[("closed", "0")]);
                return Ok(d);
            }
            if g.label != "Done" {
                return Err("The team has not finished this yet.".into());
            }
            if g.t.s("status") == "done" && !["", "agents"].contains(&db::get_team(g.t.i("team_id")).s("review_flow")) {
                work::approve_final(id); // your check is the final approval this team waits for
            }
            db::set_task(id, &[("closed", &now().to_string())]);
            Ok(d.ok("Closed"))
        }
        _ => {
            let x = there("todos", id)?;
            match *what {
                "tick" => {
                    let at = if x.f("done") > 0.0 { 0.0 } else { now() };
                    db::ex("UPDATE todos SET done=? WHERE id=?", (at, id));
                    Ok(d)
                }
                "save" => {
                    db::ex("UPDATE todos SET title=?, due=? WHERE id=?", (title, r.s("due"), id));
                    Ok(d.close().ok("Saved"))
                }
                "hand" => {
                    let text = tasks::plan(x.i("team_id"), NewTask { title: x.s("title"), due: x.s("due"), ..Default::default() });
                    db::ex("DELETE FROM todos WHERE id=?", [id]);
                    Ok(d.ok(&text))
                }
                "delete" => {
                    db::ex("DELETE FROM todos WHERE id=?", [id]);
                    Ok(d.close().ok("Deleted"))
                }
                _ => Err(NONE.into()),
            }
        }
    }
}
