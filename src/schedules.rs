//! Schedules: repeat a request ("every weekday 9:00-18:00: check open Jira bugs and plan fixes") or a team test run.
//! At the start time a paused team is started and the request made; at the stop time the team is paused again (only if
//! this schedule started it) or the test run is stopped. They run only while the Studio is open. A run is a normal
//! request, so the plan gate, budgets and branches apply.
use crate::db::{self, NewTask, Row, ex, get_team, q};
use crate::{team_tests, util::*, work};
use chrono::{DateTime, Datelike, Days, Local, NaiveTime, TimeZone};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};

pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
pub const PAUSE_ALL: &str = "schedules_paused";

pub fn all_rows() -> Vec<Row> {
    q("SELECT s.*, t.name team FROM schedules s JOIN teams t ON t.id=s.team_id ORDER BY s.at, s.id", [])
}

pub fn get(id: i64) -> Option<Row> {
    db::one("SELECT * FROM schedules WHERE id=?", [id])
}

/// A schedule's own options; approve = "team" uses the team's.
#[derive(Clone, Debug, PartialEq)]
pub struct Opts {
    pub approve: String,
    pub model: String,
    pub limit: i64,
    pub wait: bool,
}

pub fn opts(s: &Row) -> Opts {
    let v = s.json("opts");
    let t = |k: &str, d: &str| v[k].as_str().unwrap_or(d).to_string();
    Opts { approve: t("approve", "team"), model: t("model", ""), limit: v["limit"].as_i64().unwrap_or(0), wait: v["wait"] == true }
}

/// The options of the schedule that made a request (its origin 'schedule #N').
pub fn opts_of(origin: &str) -> Option<Opts> {
    get(origin.strip_prefix("schedule #")?.parse().ok()?).map(|s| opts(&s))
}

#[derive(Clone, Debug, Default)]
pub struct New {
    pub id: i64, // 0 = a new one
    pub team_id: i64,
    pub title: String,
    pub goal: String,
    pub kind: String,
    pub days: BTreeSet<usize>, // 0 = Monday
    pub at: String,
    pub until: String,
    pub workdir: String,
    pub approve: String,
    pub model: String,
    pub limit: i64,
    pub wait: bool,
}

fn time(s: &str) -> Res<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M").map_err(|_| format!("'{s}' is not a time. Write it like 09:30."))
}

pub fn save(n: &New) -> Res<i64> {
    if !["task", "tests"].contains(&n.kind.as_str()) {
        return Err("Unknown kind.".into());
    }
    if n.days.is_empty() || n.days.iter().any(|d| *d > 6) {
        return Err("Choose at least one day.".into());
    }
    if time(&n.at)? == time(&n.until)? {
        return Err("The stop time must differ from the start time.".into());
    }
    if n.kind == "task" && (n.title.trim().is_empty() || n.goal.trim().is_empty()) {
        return Err("Write a title and what the team should do.".into());
    }
    let approve = if n.approve.is_empty() { "team" } else { &n.approve };
    if !["team", "auto", "ask"].contains(&approve) || !["", "haiku", "sonnet", "opus"].contains(&n.model.as_str()) {
        return Err("Unknown option.".into());
    }
    if n.limit < 0 {
        return Err("The token limit can't be negative.".into());
    }
    let days = n.days.iter().map(usize::to_string).collect::<Vec<_>>().join(",");
    let o = json!({"approve": approve, "model": n.model, "limit": n.limit, "wait": n.wait}).to_string();
    let (title, goal) = (n.title.trim(), n.goal.trim());
    if n.id != 0 {
        // new days or a new time count from now: one that already passed does not fire at once
        ex(
            "UPDATE schedules SET last_run=CASE WHEN days=?5 AND at=?6 THEN last_run ELSE ?11 END, team_id=?1, title=?2, goal=?3, kind=?4, days=?5, \
             at=?6, until=?7, workdir=?8, opts=?9 WHERE id=?10",
            rusqlite::params![n.team_id, title, goal, n.kind, days, n.at, n.until, n.workdir, o, n.id, now()],
        );
        return Ok(n.id);
    }
    // last_run = now: a time already passed today does not fire at once
    Ok(ex(
        "INSERT INTO schedules(team_id,title,goal,kind,days,at,until,workdir,paused,last_run,created,opts) VALUES(?,?,?,?,?,?,?,?,0,?,?,?)",
        rusqlite::params![n.team_id, title, goal, n.kind, days, n.at, n.until, n.workdir, now(), now(), o],
    ))
}

/// Pause a schedule, or let it go on: from its next time, without what passed meanwhile.
pub fn set_paused(id: i64, on: bool) {
    ex("UPDATE schedules SET paused=?1, last_run=CASE WHEN ?1 THEN last_run ELSE ?2 END WHERE id=?3", (on, now(), id));
}

pub fn pause_all(on: bool) {
    if !on {
        ex("UPDATE schedules SET last_run=?", [now()]);
    }
    db::set_setting(PAUSE_ALL, if on { "1" } else { "0" });
}

pub fn local(ts: f64) -> DateTime<Local> {
    Local.timestamp_opt(ts as i64, 0).single().unwrap_or_else(Local::now)
}

pub fn days_of(s: &Row) -> Vec<usize> {
    s.s("days").split(',').filter_map(|x| x.parse().ok()).collect()
}

/// The moment of a clock time on the day of `d` plus `days`. None in the hour a clock change skips.
fn at(d: DateTime<Local>, days: u64, t: NaiveTime) -> Option<DateTime<Local>> {
    d.date_naive().checked_add_days(Days::new(days))?.and_time(t).and_local_timezone(Local).earliest()
}

/// The slots of schedule s from `start`, up to n days ahead.
pub fn times(s: &Row, start: DateTime<Local>, n: u64) -> Vec<DateTime<Local>> {
    let (days, Ok(t)) = (days_of(s), time(s.s("at"))) else { return vec![] };
    (0..=n).filter_map(|i| at(start, i, t)).filter(|d| days.contains(&(d.weekday().num_days_from_monday() as usize))).collect()
}

pub fn next_run(s: &Row, from: f64) -> Option<DateTime<Local>> {
    times(s, local(from), 14).into_iter().find(|d| d.timestamp() as f64 > from)
}

/// The latest slot that passed since the last run. Missed days while the Studio was closed run once.
pub fn due(s: &Row, now: f64) -> Option<DateTime<Local>> {
    times(s, local(now - 7.0 * 86400.0), 7).into_iter().rfind(|d| s.f("last_run") < d.timestamp() as f64 && d.timestamp() as f64 <= now)
}

pub fn when(s: &Row) -> String {
    let days = days_of(s);
    let label = match days.as_slice() {
        [0, 1, 2, 3, 4, 5, 6] => "Every day".into(),
        [0, 1, 2, 3, 4] => "Weekdays".into(),
        [5, 6] => "Weekends".into(),
        d => d.iter().filter_map(|i| DAYS.get(*i).copied()).collect::<Vec<_>>().join(", "),
    };
    let (a, u) = (s.s("at"), s.s("until"));
    if u.is_empty() { format!("{label} at {a}") } else { format!("{label}, {a} to {u}{}", if u < a { " (next day)" } else { "" }) }
}

fn origin(s: &Row) -> String {
    format!("schedule #{}", s.id())
}

/// The last request this schedule made, if it is not finished yet.
pub fn open_run(s: &Row) -> Option<Row> {
    if s.s("kind") != "task" {
        return None;
    }
    db::one("SELECT * FROM tasks WHERE origin=? ORDER BY id DESC LIMIT 1", [origin(s)])
        .filter(|r| r.s("status") != "cancelled" && !["Done", "Stopped"].contains(&work::rollup(r.id()).0))
}

/// Estimated tokens a week: its runs so far (or the team's average request), times runs a week. None if unknown.
pub fn per_week(s: &Row) -> Option<i64> {
    let n = days_of(s).len() as i64;
    if s.s("kind") == "tests" {
        return Some(n * team_tests::estimate(s.i("team_id")));
    }
    let costs = |v: Vec<Row>| -> Vec<i64> { v.iter().map(|r| work::spent(r.id()).0).filter(|x| *x > 0).collect() };
    let mut v = costs(q("SELECT id FROM tasks WHERE origin=? ORDER BY id DESC LIMIT 5", [origin(s)]));
    if v.is_empty() {
        v = costs(work::requests(s.i("team_id")).into_iter().take(10).collect());
    }
    (!v.is_empty()).then(|| n * v.iter().sum::<i64>() / v.len() as i64)
}

/// The next stop time after now (0 = no stop time).
fn stop_time(s: &Row, now: f64) -> f64 {
    let Ok(t) = time(s.s("until")) else { return 0.0 };
    (0..3).filter_map(|i| at(local(now), i, t)).map(|d| d.timestamp() as f64).find(|d| *d > now).unwrap_or(0.0)
}

/// Keep the one-line last note and add a row to the run history (started / skipped / waiting / stopped / failed).
fn note(s: &Row, why: &str, result: &str, msg: &str) {
    ex("UPDATE schedules SET last_note=? WHERE id=?", (format!("{} {why}: {msg}", stamp("%d %b %H:%M")), s.id()));
    ex("INSERT INTO sched_runs(schedule_id, ts, why, result, msg) VALUES(?,?,?,?,?)", (s.id(), now(), why, result, msg));
}

pub fn history(id: i64, n: i64) -> Vec<Row> {
    q("SELECT * FROM sched_runs WHERE schedule_id=? ORDER BY id DESC LIMIT ?", [id, n])
}

/// How many runs started, were skipped or failed in the last 7 days.
pub fn tally(id: i64) -> HashMap<String, i64> {
    q("SELECT result, COUNT(*) n FROM sched_runs WHERE schedule_id=? AND ts>=? GROUP BY result", (id, now() - 7.0 * 86400.0))
        .iter()
        .map(|r| (r.s("result").into(), r.i("n")))
        .collect()
}

pub fn delete(s: &Row) {
    if s.f("stop_at") > 0.0 {
        stop(s, "Deleted");
    }
    ex("DELETE FROM sched_runs WHERE schedule_id=?", [s.id()]);
    ex("DELETE FROM schedules WHERE id=?", [s.id()]);
}

/// Start one run now. Returns a message.
pub fn run(s: &Row, why: &str) -> String {
    let (at, tid) = (now(), s.i("team_id"));
    ex("UPDATE schedules SET last_run=? WHERE id=?", (at, s.id()));
    let team = get_team(tid);
    let (result, msg) = if s.s("kind") == "tests" {
        match team_tests::start(tid) {
            Err(e) => ("skipped", format!("Tests not started: {e}")),
            Ok(()) => ("started", "Team tests started.".into()),
        }
    } else if let Some(o) = open_run(s) {
        ("skipped", format!("Skipped: its last request #{} is not finished yet.", o.id()))
    } else {
        let b = work::over_budget(&team);
        if !b.is_empty() && opts(s).wait {
            // the sweep starts it once the budget frees, until the stop time
            ex("UPDATE schedules SET wait_until=? WHERE id=?", (stop_time(s, at), s.id()));
            ("waiting", format!("Waiting: {b}. It starts when there is budget again, until the stop time."))
        } else if !b.is_empty() {
            ("skipped", format!("Skipped: {b}."))
        } else {
            ex("UPDATE schedules SET wait_until=0 WHERE id=?", [s.id()]);
            if !team.on("running") {
                // start time: start the team; the stop time pauses it again
                work::set_running(tid, true);
                ex("UPDATE schedules SET started=1 WHERE id=?", [s.id()]);
            }
            let title = format!("{} ({})", s.s("title"), stamp("%d %b"));
            let id = work::start_planning(
                tid,
                NewTask { title: &title, description: s.s("goal"), origin: &origin(s), workdir: s.s("workdir"), ..Default::default() },
            );
            ("started", format!("Request #{id} made.{}", if team.on("running") { "" } else { " Team started." }))
        }
    };
    if result != "skipped" {
        // a skipped run has nothing to stop later
        ex("UPDATE schedules SET stop_at=? WHERE id=?", (stop_time(s, at), s.id()));
    }
    note(s, why, result, &msg);
    msg
}

/// End the current run: pause the team if this schedule started it, or stop the test run.
pub fn stop(s: &Row, why: &str) {
    let Some(s) = &get(s.id()) else { return }; // as it is now: another one's stop may just have changed it
    // another schedule still needs the team: that one pauses it at its own stop time
    let other =
        db::one("SELECT id FROM schedules WHERE team_id=? AND id!=? AND kind='task' AND stop_at>0 ORDER BY stop_at DESC LIMIT 1", [s.i("team_id"), s.id()]);
    ex("UPDATE schedules SET stop_at=0, started=0, wait_until=0 WHERE id=?", [s.id()]);
    let msg = if s.s("kind") == "tests" {
        team_tests::stop(s.i("team_id"));
        "tests stopped."
    } else if let Some(o) = other.filter(|_| s.on("started")) {
        ex("UPDATE schedules SET started=1 WHERE id=?", [o.id()]);
        "another schedule still uses the team, so it keeps running until that one stops."
    } else if s.on("started") {
        work::set_running(s.i("team_id"), false);
        "team paused. Work already running finishes its current step."
    } else {
        "the team was already running before the start time, so it was left running."
    };
    note(s, why, "stopped", msg);
}

pub fn sweep_now() {
    sweep(now());
}

/// Called by the scheduler loop: stop what reached its stop time, start what is due.
pub fn sweep(at: f64) {
    for s in q("SELECT * FROM schedules WHERE stop_at>0 AND stop_at<=?", [at]) {
        stop(&s, "Stop time"); // also while paused: a run that started still stops on time
    }
    for s in q("SELECT * FROM schedules WHERE stop_at>0 AND kind='task'", []) {
        let lim = opts(&s).limit;
        let Some(r) = open_run(&s).filter(|_| lim > 0) else { continue };
        let n = work::used(&work::family(r.id(), false));
        // token limit per run: pause its request (an error means nothing is left to pause)
        if n >= lim && work::pause(r.id()).is_ok() {
            note(&s, "Token limit", "stopped", &format!("paused request #{}: it used {} tokens, the limit is {}.", r.id(), fmt(n), fmt(lim)));
        }
    }
    let all_paused = db::setting(PAUSE_ALL) == "1";
    for s in q("SELECT * FROM schedules WHERE wait_until>0", []) {
        if s.f("wait_until") <= at {
            ex("UPDATE schedules SET wait_until=0 WHERE id=?", [s.id()]);
            note(&s, "Stop time", "skipped", "the budget did not free up before the stop time.");
        } else if !all_paused && !s.on("paused") && work::over_budget(&get_team(s.i("team_id"))).is_empty() {
            run(&s, "Budget freed");
        }
    }
    if all_paused {
        return;
    }
    for s in q("SELECT * FROM schedules WHERE paused=0", []) {
        if due(&s, at).is_some()
            && let Err(e) = guarded(|| run(&s, "Scheduled"))
        {
            ex("UPDATE schedules SET last_run=? WHERE id=?", (now(), s.id()));
            note(&s, "Scheduled", "failed", &format!("Failed: {e}"));
        }
    }
}
