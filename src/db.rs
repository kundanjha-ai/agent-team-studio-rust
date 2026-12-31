//! SQLite storage: the same tables as the Python Studio, so a copied studio.db opens here.
use crate::util::*;
use rusqlite::{Connection, Params, types::ValueRef};
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

/// The app folder: beside the program, or the project folder while developing (target/debug, target/release).
pub static APP_DIR: LazyLock<PathBuf> = LazyLock::new(|| {
    let exe = std::env::current_exe().map(resolve).unwrap_or_default();
    let dir = exe.parent().map(PathBuf::from).unwrap_or_default();
    dir.ancestors().find(|a| name_of(a) == "target").and_then(|t| t.parent()).filter(|p| p.join("Cargo.toml").exists()).map(PathBuf::from).unwrap_or(dir)
});
/// Everything of yours is in data/ (never in Git). STUDIO_DB points it elsewhere.
pub static DB_PATH: LazyLock<PathBuf> = LazyLock::new(|| {
    #[cfg(test)]
    let p = std::env::temp_dir().join(format!("ats-test-{}-{}", std::process::id(), now())).join("studio.db"); // Windows uses process numbers again
    #[cfg(not(test))]
    let p = std::env::var_os("STUDIO_DB").map(PathBuf::from).unwrap_or_else(|| APP_DIR.join("data").join("studio.db"));
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    p
});
pub static DATA_DIR: LazyLock<PathBuf> = LazyLock::new(|| DB_PATH.parent().map(PathBuf::from).unwrap_or_default());
pub static TEAMS_DIR: LazyLock<PathBuf> = LazyLock::new(|| DATA_DIR.join("teams"));
/// The bundled Universal Agent Creator skill.
pub static PLUGIN_DIR: LazyLock<PathBuf> = LazyLock::new(|| APP_DIR.join("plugin").join("agent-creator"));

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS groups(id INTEGER PRIMARY KEY, name TEXT UNIQUE, budget_tokens INTEGER DEFAULT 0);
CREATE TABLE IF NOT EXISTS teams(id INTEGER PRIMARY KEY, name TEXT, path TEXT UNIQUE, group_id INTEGER,
  budget_tokens INTEGER DEFAULT 0, running INTEGER DEFAULT 0, lead_model TEXT DEFAULT '', review_flow TEXT DEFAULT 'agents');
CREATE TABLE IF NOT EXISTS tasks(id INTEGER PRIMARY KEY, team_id INTEGER, title TEXT, owner TEXT, done_when TEXT,
  status TEXT DEFAULT 'todo', reason TEXT DEFAULT '', output TEXT DEFAULT '', review_notes TEXT DEFAULT '',
  rounds INTEGER DEFAULT 0, allowed TEXT DEFAULT '[]', pending_allow TEXT DEFAULT '[]', origin TEXT DEFAULT '', created REAL);
CREATE TABLE IF NOT EXISTS tests(id INTEGER PRIMARY KEY, team_id INTEGER, title TEXT, task TEXT, expected TEXT,
  owner TEXT DEFAULT 'lead', workdir TEXT DEFAULT '', created REAL);
CREATE TABLE IF NOT EXISTS test_runs(id INTEGER PRIMARY KEY, team_id INTEGER, started REAL, version TEXT,
  status TEXT, note TEXT DEFAULT '', results TEXT DEFAULT '[]');
CREATE TABLE IF NOT EXISTS settings(k TEXT PRIMARY KEY, v TEXT);
CREATE TABLE IF NOT EXISTS schedules(id INTEGER PRIMARY KEY, team_id INTEGER, title TEXT, goal TEXT, kind TEXT DEFAULT 'task',
  days TEXT, at TEXT, workdir TEXT DEFAULT '', paused INTEGER DEFAULT 0, last_run REAL DEFAULT 0, last_note TEXT DEFAULT '', created REAL);
CREATE TABLE IF NOT EXISTS sched_runs(id INTEGER PRIMARY KEY, schedule_id INTEGER, ts REAL, why TEXT, result TEXT, msg TEXT);
CREATE TABLE IF NOT EXISTS lessons(id INTEGER PRIMARY KEY, team_id INTEGER, task_id INTEGER, agent TEXT, rule TEXT,
  why TEXT DEFAULT '', status TEXT DEFAULT 'new', backup TEXT DEFAULT '', after TEXT DEFAULT '', created REAL);
CREATE TABLE IF NOT EXISTS nicknames(team_id INTEGER, agent TEXT, nick TEXT, PRIMARY KEY(team_id, agent));
CREATE TABLE IF NOT EXISTS deps(task_id INTEGER, depends_on INTEGER, PRIMARY KEY(task_id, depends_on));
CREATE TABLE IF NOT EXISTS logs(id INTEGER PRIMARY KEY, task_id INTEGER, meeting_id INTEGER, ts REAL, text TEXT);
CREATE TABLE IF NOT EXISTS usage(id INTEGER PRIMARY KEY, team_id INTEGER, task_id INTEGER, meeting_id INTEGER,
  agent TEXT, tokens INTEGER, cost REAL, ts REAL);
CREATE TABLE IF NOT EXISTS chats(id INTEGER PRIMARY KEY, team_id INTEGER, name TEXT, members TEXT, kind TEXT);
CREATE TABLE IF NOT EXISTS messages(id INTEGER PRIMARY KEY, chat_id INTEGER, who TEXT, text TEXT, mode TEXT, ts REAL);
CREATE TABLE IF NOT EXISTS creations(id INTEGER PRIMARY KEY, folder TEXT, mode TEXT, session TEXT,
  status TEXT DEFAULT 'interview', chat TEXT DEFAULT '[]', proposal TEXT DEFAULT '', team_id INTEGER, created REAL);
CREATE TABLE IF NOT EXISTS meetings(id INTEGER PRIMARY KEY, team_id INTEGER, group_id INTEGER, kind TEXT, agenda TEXT,
  participants TEXT, rounds INTEGER, token_cap INTEGER, status TEXT DEFAULT 'planned', transcript TEXT DEFAULT '[]',
  minutes TEXT DEFAULT '', created REAL);
CREATE TABLE IF NOT EXISTS accounts(id INTEGER PRIMARY KEY, name TEXT, kind TEXT, home TEXT DEFAULT '',
  model TEXT DEFAULT '', rank INTEGER DEFAULT 0, created REAL, cmd TEXT DEFAULT '');
CREATE INDEX IF NOT EXISTS logs_task ON logs(task_id);
CREATE INDEX IF NOT EXISTS usage_task ON usage(task_id);
CREATE TABLE IF NOT EXISTS todos(id INTEGER PRIMARY KEY, team_id INTEGER, title TEXT, due TEXT DEFAULT '', created REAL, done REAL DEFAULT 0);
CREATE TABLE IF NOT EXISTS times(id INTEGER PRIMARY KEY, task_id INTEGER, status TEXT, ts REAL);
CREATE INDEX IF NOT EXISTS times_task ON times(task_id);
CREATE TRIGGER IF NOT EXISTS task_time AFTER UPDATE OF status ON tasks WHEN OLD.status IS NOT NEW.status BEGIN
  INSERT INTO times(task_id,status,ts) VALUES(NEW.id, NEW.status, (julianday('now')-2440587.5)*86400.0); END;
CREATE TRIGGER IF NOT EXISTS task_gone AFTER DELETE ON tasks BEGIN DELETE FROM times WHERE task_id=OLD.id; END;
CREATE TABLE IF NOT EXISTS ids(t TEXT PRIMARY KEY, last INTEGER);
CREATE TRIGGER IF NOT EXISTS task_id_used AFTER DELETE ON tasks BEGIN
  INSERT INTO ids VALUES('tasks', OLD.id) ON CONFLICT(t) DO UPDATE SET last=max(last, excluded.last); END;
CREATE TRIGGER IF NOT EXISTS account_id_used AFTER DELETE ON accounts BEGIN
  INSERT INTO ids VALUES('accounts', OLD.id) ON CONFLICT(t) DO UPDATE SET last=max(last, excluded.last); END;
";
/// Columns added after the first version: (table, column, type). Older databases get them at start.
const COLUMNS: &[(&str, &str, &str)] = &[
    ("teams", "lead_model", "TEXT DEFAULT ''"),
    ("teams", "review_flow", "TEXT DEFAULT 'agents'"),
    ("teams", "jira_jql", "TEXT DEFAULT ''"),
    ("teams", "auto_approve", "INTEGER DEFAULT 0"),    // 1 = the lead approves in your place
    ("teams", "run_review", "REAL DEFAULT 0"),         // when automatic run reviews were turned on (0 = off)
    ("teams", "parallel_review", "INTEGER DEFAULT 0"), // 1 = reviewer + tester + security check at the same time
    ("teams", "hidden", "INTEGER DEFAULT 0"),          // 1 = left out of the sidebar and Home
    ("teams", "ai_account", "INTEGER DEFAULT 0"),      // 0 = the Studio default account
    ("teams", "ai_model", "TEXT DEFAULT ''"),
    ("teams", "on_limit", "TEXT DEFAULT ''"),
    ("teams", "solo", "INTEGER DEFAULT 0"), // 1 = not a team: the home of your solo tasks (solo.rs)
    ("schedules", "until", "TEXT DEFAULT ''"),
    ("schedules", "stop_at", "REAL DEFAULT 0"),
    ("schedules", "started", "INTEGER DEFAULT 0"), // 1 = this schedule started the team
    ("schedules", "opts", "TEXT DEFAULT '{}'"),
    ("schedules", "wait_until", "REAL DEFAULT 0"), // waiting for a budget until this time
    ("usage", "phase", "TEXT DEFAULT ''"),
    ("usage", "model", "TEXT DEFAULT ''"),
    ("usage", "cached", "INTEGER DEFAULT 0"),
    ("usage", "account", "INTEGER DEFAULT 0"),
    ("accounts", "cmd", "TEXT DEFAULT ''"),
    ("tasks", "description", "TEXT DEFAULT ''"),
    ("tasks", "priority", "TEXT DEFAULT 'medium'"),
    ("tasks", "due", "TEXT DEFAULT ''"),
    ("tasks", "labels", "TEXT DEFAULT ''"),
    ("tasks", "jira_key", "TEXT DEFAULT ''"),
    ("tasks", "workdir", "TEXT DEFAULT ''"),
    ("tasks", "kind", "TEXT DEFAULT 'task'"), // task | project | hire (the lead asks you to add a teammate) | ask (the lead asks before it can plan)
    ("tasks", "parent", "TEXT DEFAULT ''"),   // the project/task this one belongs to ('' = top level)
    ("tasks", "merged", "TEXT DEFAULT ''"),   // the task whose run does this one's work too (together.rs)
    ("tasks", "go", "TEXT DEFAULT ''"),       // '1' = you ran this task itself, although its team is paused
    ("tasks", "auto_n", "TEXT DEFAULT '0'"),  // how many times the lead decided this in your place
    ("tasks", "suggestions", "TEXT DEFAULT ''"), // JSON hints for a "needs you" item
    ("tasks", "lead_plan", "TEXT DEFAULT ''"), // JSON: the lead's plan while it waits for your OK
    ("tasks", "branch", "TEXT DEFAULT ''"),
    ("tasks", "base", "TEXT DEFAULT ''"),
    ("tasks", "pushed_as", "TEXT DEFAULT ''"),
    ("tasks", "worktree", "TEXT DEFAULT ''"), // the request's own copy of the project ('' = none / merged / discarded)
    ("tasks", "run_review", "TEXT DEFAULT ''"),
    ("tasks", "about", "TEXT DEFAULT ''"),   // what the folder in workdir is, when the request has more sources
    ("tasks", "sources", "TEXT DEFAULT ''"), // JSON, on the request: its other source folders [{folder, about, ro, branch, base, worktree, pushed_as}]
    ("tasks", "skills", "TEXT DEFAULT ''"),  // JSON: ids of the library skills you chose for a solo task
    ("tasks", "closed", "REAL DEFAULT 0"),   // when you checked and closed the request (web/mine.rs)
    ("tasks", "only", "TEXT DEFAULT ''"),    // the one source this task may change: 1 = workdir, 2.. = sources ('' = any)
];
pub const PRIORITIES: [&str; 5] = ["highest", "high", "medium", "low", "lowest"];

/// One database row. Missing and NULL read as "" or 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row(pub Map<String, Value>);

impl Row {
    pub fn s(&self, k: &str) -> &str {
        self.0.get(k).and_then(Value::as_str).unwrap_or("")
    }
    pub fn i(&self, k: &str) -> i64 {
        match self.0.get(k) {
            Some(Value::Number(n)) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
            Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
            _ => 0,
        }
    }
    pub fn f(&self, k: &str) -> f64 {
        self.0.get(k).and_then(Value::as_f64).unwrap_or(0.0)
    }
    pub fn on(&self, k: &str) -> bool {
        self.i(k) != 0
    }
    /// A column that holds a JSON list of words.
    pub fn list(&self, k: &str) -> Vec<String> {
        serde_json::from_str(self.s(k)).unwrap_or_default()
    }
    pub fn json(&self, k: &str) -> Value {
        serde_json::from_str(self.s(k)).unwrap_or(Value::Null)
    }
    pub fn id(&self) -> i64 {
        self.i("id")
    }
    pub fn set(&mut self, k: &str, v: impl Into<Value>) {
        self.0.insert(k.into(), v.into());
    }
}

static CONN: LazyLock<Mutex<Connection>> = LazyLock::new(|| {
    let c = Connection::open(&*DB_PATH).unwrap_or_else(|e| panic!("Could not open {}: {e}", DB_PATH.display()));
    let _ = c.busy_timeout(std::time::Duration::from_secs(10));
    prepare(&c).unwrap_or_else(|e| panic!("Could not prepare {}: {e}", DB_PATH.display()));
    Mutex::new(c)
});

/// The rows of a query. A SQL error is a bug here, so it panics; background work and pages catch that and show it.
pub fn q(sql: &str, args: impl Params) -> Vec<Row> {
    let c = lock(&CONN);
    let run = || -> rusqlite::Result<Vec<Row>> {
        let mut st = c.prepare_cached(sql)?;
        let cols: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
        let mut rows = st.query(args)?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let mut m = Map::new();
            for (i, k) in cols.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(f) => json!(f),
                    ValueRef::Text(t) | ValueRef::Blob(t) => json!(String::from_utf8_lossy(t)),
                };
                m.insert(k.clone(), v);
            }
            out.push(Row(m));
        }
        Ok(out)
    };
    run().unwrap_or_else(|e| panic!("{e}"))
}

pub fn one(sql: &str, args: impl Params) -> Option<Row> {
    q(sql, args).into_iter().next()
}

/// The first number of a query (COUNT, SUM...).
pub fn num(sql: &str, args: impl Params) -> i64 {
    one(sql, args).and_then(|r| r.0.values().next().and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))).unwrap_or(0)
}

/// Changes something. Returns the new row's id, or the database's message.
pub fn try_ex(sql: &str, args: impl Params) -> Res<i64> {
    let c = lock(&CONN);
    c.execute(sql, args).map_err(|e| e.to_string())?;
    Ok(c.last_insert_rowid())
}

pub fn ex(sql: &str, args: impl Params) -> i64 {
    try_ex(sql, args).unwrap_or_else(|e| panic!("{e}"))
}

pub fn marks(n: usize) -> String {
    vec!["?"; n].join(",")
}

pub fn ids(v: &[i64]) -> impl Params + use<> {
    rusqlite::params_from_iter(v.to_vec())
}

/// Several text values, for a query made of parts.
pub fn texts(v: &[String]) -> impl Params + use<> {
    rusqlite::params_from_iter(v.to_vec())
}

/// Opens the database (and makes or updates its tables) now, so a problem shows at start.
pub fn init() {
    drop(lock(&CONN));
}

fn prepare(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(SCHEMA)?;
    let has = |t: &str, col: &str| c.prepare("SELECT 1 FROM pragma_table_info(?) WHERE name=?")?.exists([t, col]);
    let new = !has("creations", "hidden")?;
    for (t, col, typ) in COLUMNS {
        if !has(t, col)? {
            c.execute(&format!("ALTER TABLE {t} ADD COLUMN {col} {typ}"), [])?;
        }
    }
    if new {
        c.execute_batch(
            "ALTER TABLE creations ADD COLUMN since REAL DEFAULT 0; ALTER TABLE creations ADD COLUMN hidden INTEGER DEFAULT 0; UPDATE creations SET hidden=1",
        )?;
    }
    if !c.prepare("SELECT 1 FROM accounts")?.exists([])? {
        // the normal Claude Code login
        c.execute("INSERT INTO accounts(name, kind, home, rank, created) VALUES('Claude · your login','claude','',1,?)", [now()])?;
    }
    Ok(())
}

pub fn log(text: &str, task_id: i64) {
    let id = (task_id != 0).then_some(task_id);
    ex("INSERT INTO logs(task_id, ts, text) VALUES(?,?,?)", rusqlite::params![id, now(), text]);
}

/// SQL for the next id of `tasks` or `accounts`. The number of a deleted row is never given out again: its branch copy
/// or login folder can still be on disk.
pub fn next_id(table: &str) -> String {
    format!("(SELECT max(COALESCE((SELECT MAX(id) FROM {table}),0), COALESCE((SELECT last FROM ids WHERE t='{table}'),0))+1)")
}

/// A new task. Fields beyond the basics default to empty.
#[derive(Default, Clone)]
pub struct NewTask<'a> {
    pub title: &'a str,
    pub owner: &'a str,
    pub done_when: &'a str,
    pub origin: &'a str,
    pub deps: &'a [i64],
    pub description: &'a str,
    pub priority: &'a str,
    pub due: &'a str,
    pub labels: &'a str,
    pub jira_key: &'a str,
    pub workdir: &'a str,
    pub kind: &'a str,
    pub parent: i64,
    pub about: &'a str,
    pub sources: &'a str,
    pub skills: &'a str,
    pub only: i64,
}

pub fn add_task(team_id: i64, t: NewTask) -> i64 {
    fn or<'a>(v: &'a str, d: &'a str) -> &'a str {
        if v.is_empty() { d } else { v }
    }
    let src = if t.parent != 0 { t.parent } else { t.origin.strip_prefix("teammate:").and_then(|x| x.parse().ok()).unwrap_or(0) };
    // made from a task you ran: it belongs to that run
    let go = one("SELECT go FROM tasks WHERE id=?", [src]).map(|r| r.s("go").to_string()).unwrap_or_default();
    let parent = if t.parent != 0 { t.parent.to_string() } else { String::new() };
    let id = ex(
        &format!(
            "INSERT INTO tasks(id,team_id,title,owner,done_when,origin,created,description,priority,due,labels,jira_key,workdir,kind,parent,go,about,sources,skills,only) \
             VALUES({},?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            next_id("tasks")
        ),
        rusqlite::params![
            team_id,
            t.title,
            t.owner,
            t.done_when,
            t.origin,
            now(),
            t.description,
            or(t.priority, "medium"),
            t.due,
            t.labels,
            t.jira_key,
            t.workdir,
            or(t.kind, "task"),
            parent,
            go,
            t.about,
            t.sources,
            t.skills,
            if t.only > 0 { t.only.to_string() } else { String::new() }
        ],
    );
    for d in t.deps {
        depend(id, *d);
    }
    id
}

/// Task `id` waits for task `on`.
pub fn depend(id: i64, on: i64) {
    ex("INSERT OR IGNORE INTO deps VALUES(?,?)", [id, on]);
}

pub fn task(id: i64) -> Option<Row> {
    one("SELECT * FROM tasks WHERE id=?", [id])
}

/// A task that must exist (background work on a task deleted meanwhile stops here).
pub fn get_task(id: i64) -> Row {
    task(id).unwrap_or_else(|| panic!("task #{id} no longer exists"))
}

/// Changes a task's fields: `set_task(5, &[("status", "done"), ("reason", "")])`.
pub fn set_task(id: i64, kw: &[(&str, &str)]) {
    let before = one("SELECT status FROM tasks WHERE id=?", [id]).map(|r| r.s("status").to_string());
    let cols: Vec<String> = kw.iter().map(|(k, _)| format!("{k}=?")).collect();
    let mut args: Vec<String> = kw.iter().map(|(_, v)| v.to_string()).collect();
    args.push(id.to_string());
    ex(&format!("UPDATE tasks SET {} WHERE id=CAST(? AS INTEGER)", cols.join(", ")), rusqlite::params_from_iter(args));
    let Some((_, new)) = kw.iter().find(|(k, _)| *k == "status") else { return };
    let finished = |s: &str| s == "done" || s == "approved";
    if finished(new) || *new == "cancelled" {
        ex("UPDATE tasks SET go='' WHERE id=?", [id]);
        crate::together::mirror(id, new);
    }
    if let Some(b) = before
        && b != *new
        && (*new == "needs_you" || (finished(new) && !finished(&b)))
        && let Some(t) = task(id)
    {
        crate::chats::report(&t, new); // results of tasks started from a chat go back to that chat
    }
}

/// When these tasks changed status, oldest first. The database writes it by itself (trigger task_time).
pub fn times(of: &[i64]) -> Vec<Row> {
    q(&format!("SELECT task_id, status, ts FROM times WHERE task_id IN ({}) ORDER BY id", marks(of.len())), ids(of))
}

pub fn team(id: i64) -> Option<Row> {
    one("SELECT * FROM teams WHERE id=?", [id])
}

pub fn get_team(id: i64) -> Row {
    team(id).unwrap_or_else(|| panic!("team {id} no longer exists"))
}

pub fn team_tokens(id: i64) -> i64 {
    num("SELECT COALESCE(SUM(tokens),0) FROM usage WHERE team_id=?", [id])
}

pub fn group_tokens(id: i64) -> i64 {
    num("SELECT COALESCE(SUM(u.tokens),0) FROM usage u JOIN teams t ON t.id=u.team_id WHERE t.group_id=?", [id])
}

/// After copying the app to another PC or drive: point teams whose folder moved to the same-named folder in the
/// app's teams/ folder or next to the app. Returns what was fixed and what is still missing.
pub fn relink() -> (Vec<String>, Vec<String>) {
    let (mut fixed, mut missing) = (vec![], vec![]);
    for t in q("SELECT id, name, path FROM teams", []) {
        if PathBuf::from(t.s("path")).is_dir() {
            continue;
        }
        let name = t.s("path").replace('\\', "/").trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
        let near = [Some(TEAMS_DIR.join(&name)), APP_DIR.parent().map(|p| p.join(&name)), Some(APP_DIR.join(&name))];
        match near.into_iter().flatten().find(|c| c.join(".claude").is_dir()) {
            Some(hit) if try_ex("UPDATE teams SET path=? WHERE id=?", (hit.to_string_lossy(), t.id())).is_ok() => fixed.push(t.s("name").into()),
            _ => missing.push(t.s("name").into()),
        }
    }
    (fixed, missing)
}

pub fn setting(k: &str) -> String {
    one("SELECT v FROM settings WHERE k=?", [k]).map(|r| r.s("v").to_string()).unwrap_or_default()
}

pub fn set_setting(k: &str, v: &str) {
    ex("INSERT INTO settings(k,v) VALUES(?,?) ON CONFLICT(k) DO UPDATE SET v=excluded.v", [k, v]);
}

// ---------- team facts: things the user told the team once, shown in every prompt ----------
pub fn facts(team_id: i64) -> String {
    setting(&format!("facts:{team_id}")).trim().to_string()
}

pub fn set_facts(team_id: i64, text: &str) {
    set_setting(&format!("facts:{team_id}"), text.trim());
}

pub fn add_fact(team_id: i64, line: &str) {
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let have = facts(team_id);
    if !line.is_empty() && !have.to_lowercase().contains(&line.to_lowercase()) {
        let sep = if have.is_empty() { "" } else { "\n" };
        set_facts(team_id, &format!("{have}{sep}- {line} ({})", stamp("%Y-%m-%d")));
    }
}

pub const TOOLS: [(&str, &str); 3] = [("jira", "Jira tickets"), ("git", "Git"), ("chrome", "Chrome browser")];

/// Studio settings: (key, default). Read where they are used, so a change counts at once.
const PREFS: [(&str, &str); 4] = [("max_parallel", "2"), ("run_minutes", "30"), ("daily_tokens", "0"), ("min_stars", "20000")];

pub fn pref(key: &str) -> String {
    let d = PREFS.iter().find(|(k, _)| *k == key).map_or("", |(_, d)| d);
    one("SELECT v FROM settings WHERE k=?", [format!("pref:{key}")]).map_or(d.to_string(), |r| r.s("v").to_string())
}

pub fn pref_n(key: &str) -> i64 {
    let d = PREFS.iter().find(|(k, _)| *k == key).and_then(|(_, d)| d.parse().ok()).unwrap_or(0);
    pref(key).trim().parse().unwrap_or(d)
}

/// Optional tools this team uses. Not set yet: Jira if it already has Jira tasks; Git on.
pub fn tools(team_id: i64) -> BTreeSet<String> {
    if let Some(r) = one("SELECT v FROM settings WHERE k=?", [format!("tools:{team_id}")]) {
        return r.s("v").split(',').filter(|x| !x.is_empty()).map(str::to_string).collect();
    }
    let mut out = BTreeSet::from(["git".to_string()]);
    if one("SELECT 1 x FROM tasks WHERE team_id=? AND jira_key!='' LIMIT 1", [team_id]).is_some() {
        out.insert("jira".into());
    }
    out
}

pub fn set_tools<S: AsRef<str>>(team_id: i64, names: impl IntoIterator<Item = S>) {
    let v: BTreeSet<String> = names.into_iter().map(|n| n.as_ref().to_string()).filter(|n| TOOLS.iter().any(|(k, _)| k == n)).collect();
    set_setting(&format!("tools:{team_id}"), &v.into_iter().collect::<Vec<_>>().join(","));
}

pub fn facts_block(team_id: i64) -> String {
    let (f, on) = (facts(team_id), tools(team_id));
    let mut lines = vec![
        if on.contains("git") {
            "Git: allowed in the project folder (status, diff, a feature branch, commits); never push, merge or force without asking the \
             user. A project can be on GitHub or on AWS CodeCommit: check `git remote get-url origin` before you name it, and use the gh \
             tool only for GitHub."
        } else {
            "Git: this team does not use git. Do not run git commands or create repositories."
        }
        .to_string(),
    ];
    if on.contains("chrome") {
        lines.push(
            "Chrome: you can use the user's own Chrome (already signed in) with the mcp__claude-in-chrome__* tools. Open your own tab for \
             your work. Never type passwords or payment details: if a site asks you to sign in, stop and ask the user with NEEDS_YOU."
                .into(),
        );
    }
    if !on.contains("jira") {
        lines.push("Jira: this team does not use Jira. Do not look for or mention Jira tickets.".into());
    }
    let c = crate::team_tests::criteria(team_id);
    for (title, items) in [("What good work means for this team", &c.good), ("Critical mistakes: never make these", &c.critical)] {
        if !items.is_empty() {
            lines.push(format!("{title}:\n{}", bullets(items)));
        }
    }
    let head =
        if f.is_empty() { String::new() } else { format!("Team facts from the user (true until the user changes them; never ask about these again):\n{f}\n") };
    head + &lines.join("\n")
}

pub fn bullets<S: AsRef<str>>(items: &[S]) -> String {
    items.iter().map(|x| format!("- {}", x.as_ref())).collect::<Vec<_>>().join("\n")
}

// ---------- agent names: a name you choose (e.g. "Asha"); the agent's role/file name stays the same ----------
pub fn nicks(team_id: i64) -> HashMap<String, String> {
    q("SELECT agent, nick FROM nicknames WHERE team_id=?", [team_id]).iter().map(|r| (r.s("agent").into(), r.s("nick").into())).collect()
}

pub fn set_nick(team_id: i64, agent: &str, nick: &str) {
    let nick = nick.split_whitespace().collect::<Vec<_>>().join(" ");
    let nick = head(&nick, 40);
    if nick.is_empty() || nick == agent {
        ex("DELETE FROM nicknames WHERE team_id=? AND agent=?", (team_id, agent));
    } else {
        ex("INSERT INTO nicknames(team_id,agent,nick) VALUES(?,?,?) ON CONFLICT(team_id,agent) DO UPDATE SET nick=excluded.nick", (team_id, agent, nick));
    }
}

/// 'Asha' if you named fw-developer Asha, else the agent's own name.
pub fn display(team_id: i64, agent: &str) -> String {
    one("SELECT nick FROM nicknames WHERE team_id=? AND agent=?", (team_id, agent)).map_or(agent.to_string(), |r| r.s("nick").to_string())
}

/// 'Asha (fw-developer)': name plus designation, for pickers and prompts.
pub fn labelled(team_id: i64, agent: &str) -> String {
    let n = display(team_id, agent);
    if n != agent { format!("{n} ({agent})") } else { n }
}

/// A name or role as typed ('asha', '@Asha', 'fw-developer', 'Asha (fw-developer)') -> the agent's role name.
pub fn resolve_name(team_id: i64, name: &str) -> Option<String> {
    let name = name.trim().trim_start_matches('@').to_lowercase();
    nicks(team_id).into_iter().find(|(a, n)| [n.clone(), a.clone(), format!("{n} ({a})")].iter().any(|x| name == x.to_lowercase())).map(|(a, _)| a)
}

/// resolve_name, or the name as it was written.
pub fn role(team_id: i64, name: &str) -> String {
    resolve_name(team_id, name).unwrap_or_else(|| name.trim().to_string())
}

/// A group picker's value -> groups.id. An id stays an id; a typed name makes the group; empty -> no group.
pub fn group_id(value: &str) -> Option<i64> {
    let v = value.trim();
    if v.is_empty() || v == "0" {
        return None;
    }
    if let Ok(n) = v.parse() {
        return Some(n);
    }
    ex("INSERT OR IGNORE INTO groups(name) VALUES(?)", [v]);
    one("SELECT id FROM groups WHERE name=?", [v]).map(|r| r.id())
}
