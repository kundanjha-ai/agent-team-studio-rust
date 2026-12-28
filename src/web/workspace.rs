//! A team's page: its members, the chat and the task board.
use super::{Form, Reply, chat, common::*, full, html::*, live, lively, mine, skills, tasks, team};
use crate::{db, db::Row, team as T, util::*};

/// The members with what they do now. The lead is first.
fn strip(tid: i64, path: &str) -> Html {
    let who = |sql: &str| -> Vec<(String, i64)> { db::q(sql, [tid]).iter().map(|r| (r.s("owner").to_string(), r.i("n"))).collect() };
    let busy = who("SELECT owner, COUNT(*) n FROM tasks WHERE team_id=? AND status='running' GROUP BY owner");
    let open = who("SELECT owner, COUNT(*) n FROM tasks WHERE team_id=? AND status IN ('todo','running','review','needs_you') GROUP BY owner");
    let names = std::iter::once("lead".to_string()).chain(T::names(path));
    h!(
        r#"<div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(190px,1fr));gap:12px;padding:12px 24px;border-bottom:1px solid var(--line)">{}</div>"#,
        each(names, |n| {
            let (shown, on) = (db::display(tid, &n), busy.iter().any(|b| b.0 == n));
            h!(
                r#"<div class="agent" data-dialog="/dlg/team/{}/member?agent={}">{}<div class="col g0 grow"><div class="sb t13 trunc">{}</div>{}<div class="muted t12 trunc">{} · {} open</div></div>{}</div>"#,
                tid,
                quote(&n, ""),
                avatar(&n, 34, if on { "var(--run)" } else { "var(--faint)" }, &shown),
                shown,
                when(shown != n, || h!(r#"<div class="tx2 t11 trunc">{}</div>"#, n)),
                if on { "Working" } else { "Idle" },
                open.iter().find(|o| o.0 == n).map_or(0, |o| o.1),
                when(n != "lead", || skills::button(tid, &n, ""))
            )
        })
    )
}

fn found(tid: i64, r: &Form, status: &str) -> Vec<Row> {
    let mut sql = "SELECT * FROM tasks WHERE team_id=? AND status!='cancelled'".to_string();
    let mut args = vec![tid.to_string()];
    let mut add = |s: &str, v: &str| {
        sql += s;
        args.extend(std::iter::repeat_n(v.to_string(), s.matches('?').count()));
    };
    if !status.is_empty() {
        add(" AND status=?", status);
    }
    let q = r.s("q");
    match q.strip_prefix('#').filter(|n| n.parse::<i64>().is_ok()) {
        Some(n) => add(" AND id=?", n),
        None if !q.is_empty() => add(" AND (title LIKE ? OR description LIKE ? OR labels LIKE ? OR jira_key LIKE ?)", &format!("%{q}%")),
        None => {}
    }
    if !r.s("owner").is_empty() {
        add(" AND owner=?", if r.s("owner") == "-" { "" } else { r.s("owner") });
    }
    if !r.s("prio").is_empty() {
        add(" AND priority=?", r.s("prio"));
    }
    sql += match r.s("sort") {
        "oldest" => " ORDER BY id",
        "priority" => " ORDER BY CASE priority WHEN 'highest' THEN 0 WHEN 'high' THEN 1 WHEN 'low' THEN 3 WHEN 'lowest' THEN 4 ELSE 2 END, id DESC",
        "due" => " ORDER BY CASE WHEN due='' THEN 1 ELSE 0 END, due, id DESC",
        _ => " ORDER BY id DESC",
    };
    db::q(&(sql + " LIMIT 300"), db::texts(&args))
}

fn board(t: &Row, r: &Form) -> Html {
    let (tid, only) = (t.id(), r.s("status"));
    let back =
        when(!only.is_empty(), || h!("<div>{}</div>", btn(&format!("Showing: {} only. Show all", plain(only)), "close").cls("flat small").q("status=&view=")));
    if r.s("view") == "list" {
        let heads = ["#", "Task", "Owner", "Status", "Priority", "Due", "Labels", "Jira"];
        return h!(
            r#"{}<div class="panel fill scroll" data-keep="list"><table><thead><tr>{}</tr></thead><tbody>{}</tbody></table></div>"#,
            back,
            each(heads, |x| h!(r#"<th data-js="sort">{}</th>"#, x)),
            each(found(tid, r, only), |x| {
                let who = db::display(tid, x.s("owner"));
                h!(
                    r#"<tr data-go="/task/{}"><td>{}</td><td class="any">{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                    x.id(),
                    x.id(),
                    x.s("title"),
                    if who.is_empty() { "anyone" } else { &who },
                    plain(x.s("status")),
                    x.s("priority"),
                    x.s("due"),
                    x.s("labels"),
                    x.s("jira_key")
                )
            })
        );
    }
    h!(
        r#"{}<div class="cols fill" data-keep="board">{}</div>"#,
        back,
        each(COLS, |(st, label)| {
            let rows = if only.is_empty() || only == st { found(tid, r, st) } else { vec![] };
            h!(
                r#"<div class="kcol"><div class="row nw" style="padding:8px 12px">{}<span class="t13 sb">{}</span><span class="pill" style="height:20px;padding:0 7px;background:var(--hover);color:var(--ink2);font-size:11px">{}</span>{}</div>
<div class="fill scroll" data-keep="col-{}"><div class="col" style="gap:10px;padding:2px 12px 12px">{}{}</div></div></div>"#,
                dot(color(st)),
                label,
                rows.len(),
                when(st == "todo", || ibtn("add", "Add task").cls("small ml").dlg(format!("/dlg/task/new?team={tid}")).into_html()),
                st,
                when(rows.is_empty(), || h!(r#"<div class="muted t12 center" style="padding:24px 12px;">No tasks yet</div>"#)),
                each(rows.iter().take(60), |x| tasks::card(tid, x, t.s("review_flow")))
            )
        })
    )
}

pub fn page(tid: i64, r: &Form) -> Res<Reply> {
    let t = db::get_team(tid);
    let mut owners = vec![(String::new(), "Anyone".to_string()), ("-".into(), "Unassigned".into()), ("lead".into(), "lead".into())];
    owners.extend(T::names(t.s("path")).into_iter().map(|n| (n.clone(), db::labelled(tid, &n))));
    let mut prios = vec![(String::new(), "Any".to_string())];
    prios.extend(same(db::PRIORITIES));
    // its own form: the filter boxes are not part of the search
    let filter = h!(
        r#"<div class="col p8" style="width:250px" data-form>{}{}{}</div>"#,
        select("owner", "Owner", &owners, r.s("owner")).q("owner"),
        select("prio", "Priority", &prios, r.s("prio")).q("prio"),
        select(
            "sort",
            "Sort",
            &[("newest", "Newest first"), ("oldest", "Oldest first"), ("priority", "Priority"), ("due", "Due date")],
            r.or("sort", "newest")
        )
        .q("sort")
    );
    let whole = r.s("show") == "team";
    let new = h!(
        "{}{}",
        btn("New project", "account_tree")
            .cls("outline")
            .dlg(format!("/dlg/task/project?team={tid}"))
            .tip("Give the lead a project: it plans tasks and subtasks and assigns the team"),
        btn("New task", "add").dlg(format!("/dlg/task/new?team={tid}"))
    );
    // the two views have other parts, so this opens the page again instead of changing pieces of it
    let show = h!(
        r#"<div class="seg" role="group" aria-label="Which tasks">{}</div>"#,
        each([("My tasks", false, ""), ("All team tasks", true, "?show=team")], |(label, x, q)| btn(label, "")
            .cls(if x == whole { "on" } else { "" })
            .a("aria-pressed", &(x == whole).to_string())
            .go(format!("/team/{tid}{q}"))
            .into_html())
    );
    let chat_btn = btn("Chat", "forum").cls("outline narrow-only").go(format!("/team/{tid}/chat")).tip("The team chat (shown on the left in wider windows)");
    let body = if whole {
        h!(
            r#"<div class="row">{}{}{}{}{}{}{}</div>{}"#,
            show,
            chat_btn,
            live("view", seg("view", &[("board", "Board"), ("list", "List")], if r.s("view") == "list" { "list" } else { "board" })),
            input("q", "", r.s("q")).ph("Search by #id or text").a("aria-label", "Search tasks").cls("grow").sty("min-width:160px").q("q"),
            menu("filter", btn("Filter", "filter_list").cls("outline"), filter),
            when(db::tools(tid).contains("jira"), || btn("Jira", "sync")
                .cls("outline")
                .go(format!("/team/{tid}/jira"))
                .tip("Browse your Jira tickets and add them as tasks")
                .into_html()),
            new,
            lively("board", "col fill", "", board(&t, r))
        )
    } else {
        h!(r#"<div class="row">{}{}{}<span class="sp"></span>{}</div>{}"#, show, chat_btn, find("Search my tasks"), new, mine::view(tid))
    };
    full(
        t.s("name"),
        &format!("team{tid}"),
        3,
        h!(
            r#"{}{}{}<div class="row nw stretch fill g16" style="padding:16px 24px">{}<div class="chat-resize no-shrink" title="Drag to resize the chat"></div>
<div class="col grow g12" style="min-height:0">{}</div></div>{}"#,
            team::head(tid, "Workspace"),
            live("strip", strip(tid, t.s("path"))),
            lively("stuck", "", "padding:0 24px", stuck_banner(tid, 0)),
            chat::panel(tid),
            body,
            when(whole, || tasks::pick_bar(tid))
        ),
    )
}
