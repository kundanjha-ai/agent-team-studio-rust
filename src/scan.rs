//! Security check for skills, with NVIDIA SkillSpector (github.com/NVIDIA/SkillSpector) in its own .scanner environment.
//! Runs on this PC and uses no AI tokens. A skill that can't be checked counts as blocked.
use crate::{db, util::*};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

pub const MAX_SCORE: i64 = 50;
const TIMEOUT: u64 = 600; // seconds for one skill; the largest one so far (pptx) takes about 70
pub const MISSING: &str = "The skill scanner (SkillSpector) isn't installed. Run setup.bat (Linux and Mac: setup.sh) once, then try again.";
const RULE: &str = "- Before installing any skill, plugin or MCP server, run `skillspector scan <source> --no-llm`. If the score is over 50 or \
    there is any CRITICAL finding, do not install and tell the user.";
pub const BLOCKED: &str = "_blocked_skills";
/// team id -> "2 of 10"
pub static BUSY: LazyLock<Mutex<HashMap<i64, String>>> = LazyLock::new(Default::default);

pub fn bin_dir() -> PathBuf {
    db::APP_DIR.join(".scanner").join(if cfg!(windows) { "Scripts" } else { "bin" })
}

pub fn exe() -> Option<PathBuf> {
    let p = bin_dir().join(if cfg!(windows) { "skillspector.exe" } else { "skillspector" });
    if p.exists() { Some(p) } else { which("skillspector") }
}

/// A result is JSON, because it is stored: {score, critical, issues, coverage, error}.
fn failed(why: &str) -> Value {
    json!({"score": null, "critical": 0, "issues": [], "coverage": null, "error": why})
}

/// Checks one skill folder.
pub fn scan(folder: &Path) -> Value {
    #[cfg(test)]
    {
        // by the skill's own name; never the real scanner in tests
        let name = crate::team::frontmatter(&folder.join("SKILL.md")).0.get("name").cloned().unwrap_or_default();
        return lock(&FAKE).get(&name).cloned().unwrap_or_else(|| failed("no fake result"));
    }
    #[cfg(not(test))]
    scan_real(folder)
}

#[cfg_attr(test, allow(dead_code))]
fn scan_real(folder: &Path) -> Value {
    let Some(exe) = exe() else { return failed(MISSING) };
    let mut c = cmd(exe);
    c.arg("scan").arg(folder).args(["--no-llm", "-f", "json"]).env("PYTHONUTF8", "1");
    match capture(c, TIMEOUT) {
        Ok(d) if !d.out.trim().is_empty() => parse(&d.out),
        Ok(d) => failed(if d.err.trim().is_empty() { "no report" } else { tail(d.err.trim(), 300) }),
        Err(e) => failed(head(&e, 200)),
    }
}

#[cfg(test)]
pub static FAKE: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(Default::default);

pub fn parse(text: &str) -> Value {
    let d: Value = match serde_json::from_str(text) {
        Ok(d) => d,
        Err(e) => return failed(&format!("unreadable report ({e})")),
    };
    let score = &d["risk_assessment"]["score"];
    let score = score.as_i64().or_else(|| score.as_f64().map(|f| f.ceil() as i64));
    // both must be there: a report of another shape is not a pass
    let (Some(score), Some(list)) = (score, d["issues"].as_array()) else { return failed("unreadable report (no score or no list of issues)") };
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let issues: Vec<Value> = list
        .iter()
        .map(|i| {
            let what = [&i["pattern"], &i["category"]].into_iter().map(s).find(|x| !x.is_empty()).unwrap_or_default();
            let text = s(&i["finding"]).split_whitespace().collect::<Vec<_>>().join(" ");
            json!({"severity": s(&i["severity"]).to_uppercase(), "what": what, "file": s(&i["location"]["file"]),
                   "line": i["location"]["start_line"], "text": head(&text, 160)})
        })
        .collect();
    let critical = issues.iter().filter(|i| i["severity"] == "CRITICAL").count();
    json!({"score": score, "critical": critical, "issues": issues, "coverage": d["analysis_completeness"]["coverage_percent"],
           "error": if d["execution_successful"] == false { "the scan did not finish" } else { "" }})
}

/// Why this skill must not be installed, or "" if it passed.
pub fn why_blocked(r: &Value) -> String {
    let err = r["error"].as_str().unwrap_or("no result");
    let Some(score) = r["score"].as_i64().filter(|_| err.is_empty()) else {
        return format!("it could not be checked: {}", if err.is_empty() { "no score" } else { err });
    };
    let mut why = vec![];
    if score > MAX_SCORE {
        why.push(format!("risk score {score} of 100 (the limit is {MAX_SCORE})"));
    }
    let crit = r["critical"].as_i64().unwrap_or(0);
    if crit > 0 {
        why.push(format!("{crit} CRITICAL finding(s)"));
    }
    why.join(" and ")
}

/// digest -> the result of a scan made before its team was in the Studio; adopt() saves it with the team
static DONE: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(Default::default);

fn scan_new(folder: &Path) -> Value {
    let (d, r) = (digest(folder), scan(folder));
    lock(&DONE).insert(d.clone(), json!({"digest": d, "result": r, "at": now()}));
    r
}

/// Save the scans made while the team was built, so its skills don't show as unchecked.
pub fn adopt(tid: i64) {
    let have = saved(tid);
    for (name, p) in folders(tid) {
        let hit = lock(&DONE).get(&digest(&p)).cloned();
        if let Some(e) = hit.filter(|_| have.get(&name).is_none()) {
            remember(tid, &name, e);
        }
    }
}

pub fn require(folder: &Path, name: &str) -> Res<()> {
    let why = why_blocked(&scan_new(folder));
    if why.is_empty() { Ok(()) } else { Err(format!("{name} was not installed: {why}.")) }
}

// ---------- a new team: check its skills before they go into .claude ----------

/// Scan every skill in skills_dir and move the ones that fail to `park`. Returns {name: why}.
pub fn screen(skills_dir: &Path, park: &Path, log: &dyn Fn(&str)) -> BTreeMap<String, String> {
    let mut bad = BTreeMap::new();
    for p in ls(skills_dir).into_iter().filter(|p| p.is_dir()) {
        let (name, r) = (name_of(&p), scan_new(&p));
        let why = why_blocked(&r);
        log(&format!("Security check: {name}: {}", if why.is_empty() { format!("OK, risk score {}", r["score"]) } else { format!("BLOCKED, {why}") }));
        if !why.is_empty() {
            let dst = park.join(&name);
            remove_dir(&dst);
            if let Err(e) = std::fs::create_dir_all(park).and_then(|_| std::fs::rename(&p, &dst)) {
                log(&format!("Could not set {name} aside ({e}): it was deleted instead."));
                remove_dir(&p);
                if p.exists() {
                    panic!("the blocked skill {name} could not be taken out of the build");
                }
            }
            bad.insert(name, why);
        }
    }
    bad
}

/// Put RULE under "Hard rules" in the team's CLAUDE.md (the heading is added if needed). True if it was added.
pub fn add_rule(folder: &Path) -> Res<bool> {
    let p = folder.join("CLAUDE.md");
    let text = text_of(&p);
    if text.contains("skillspector scan") {
        return Ok(false);
    }
    let new = match re(r"(?im)^#+ *Hard rules\b.*$").find(&text) {
        Some(m) => {
            let next = re("(?m)^#").find(&text[m.end()..]).map(|n| m.end() + n.start());
            let end = next.unwrap_or(text.len());
            let rest = if next.is_some() { format!("\n{}", &text[end..]) } else { String::new() };
            format!("{}\n{RULE}\n{rest}", text[..end].trim_end())
        }
        None => format!("{}## Hard rules\n\n{RULE}\n", if text.trim().is_empty() { String::new() } else { format!("{}\n\n", text.trim_end()) }),
    };
    write(p, new)?;
    Ok(true)
}

// ---------- an existing team: the Check skills button ----------

/// One hash over all files of a folder. Remembered by their sizes and dates, so a page can ask often.
pub fn digest(folder: &Path) -> String {
    type Seen = HashMap<PathBuf, (String, String)>;
    static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Default::default);
    let all = files(folder);
    let mark = all.iter().map(|f| format!("{f:?}{:?}\n", f.metadata().map(|m| (m.len(), m.modified().ok())).ok())).collect::<String>();
    if let Some((_, d)) = lock(&SEEN).get(folder).filter(|(m, _)| *m == mark) {
        return d.clone();
    }
    let mut data = vec![];
    for f in &all {
        let b = std::fs::read(f).unwrap_or_default();
        let rel = f.strip_prefix(folder).unwrap_or(f).to_string_lossy().replace('\\', "/");
        data.extend(format!("{rel}\0{}\0", b.len()).bytes());
        data.extend(b);
    }
    let d = sha256(&data);
    lock(&SEEN).insert(folder.into(), (mark, d.clone()));
    d
}

/// {skill: {digest, result, at, kept}}
pub fn saved(tid: i64) -> Value {
    serde_json::from_str(&db::setting(&format!("skillscan:{tid}"))).unwrap_or_else(|_| json!({}))
}

pub fn remember(tid: i64, name: &str, entry: Value) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    let mut all = saved(tid);
    all[name] = entry;
    db::set_setting(&format!("skillscan:{tid}"), &all.to_string());
}

/// The user looked at a failed skill and keeps it. Counts only for these exact files.
pub fn keep(tid: i64, name: &str, on: bool) {
    let mut e = saved(tid)[name].clone();
    if e.is_object() {
        e["kept"] = json!(on);
        remember(tid, name, e);
    }
}

fn folders(tid: i64) -> Vec<(String, PathBuf)> {
    let root = Path::new(db::get_team(tid).s("path")).join(".claude").join("skills");
    ls(root).into_iter().filter(|p| p.join("SKILL.md").exists()).map(|p| (name_of(&p), p)).collect()
}

#[derive(Clone, Debug)]
pub struct Check {
    pub name: String,
    pub state: &'static str, // ok | blocked | kept (failed, the user keeps it) | changed | new
    pub why: String,
    pub at: f64,
    pub result: Value,
}

/// digest() for the screens, which ask every few seconds: read again only when a file's size or time changed.
/// Before a skill is installed or used, digest() itself decides.
pub fn digest_seen(folder: &Path) -> String {
    static SEEN: LazyLock<Mutex<HashMap<PathBuf, (String, String)>>> = LazyLock::new(Default::default);
    let mark = |p: &PathBuf| std::fs::metadata(p).map(|m| format!("{p:?} {} {:?}\n", m.len(), m.modified().ok())).unwrap_or_default();
    let now: String = files(folder).iter().map(mark).collect();
    if let Some((_, d)) = lock(&SEEN).get(folder).filter(|(m, _)| *m == now) {
        return d.clone();
    }
    let d = digest(folder);
    lock(&SEEN).insert(folder.to_path_buf(), (now, d.clone()));
    d
}

/// The checks of the skills the team has now (or just those in `only`).
pub fn results(tid: i64, only: Option<&[String]>) -> Vec<Check> {
    let known = saved(tid);
    folders(tid)
        .into_iter()
        .filter(|(n, _)| only.is_none_or(|o| o.contains(n)))
        .map(|(name, p)| {
            let s = &known[&name];
            if !s.is_object() {
                return Check { name, state: "new", why: String::new(), at: 0.0, result: Value::Null };
            }
            let why = why_blocked(&s["result"]);
            let state = if s["digest"].as_str() != Some(&digest_seen(&p)) {
                "changed"
            } else if why.is_empty() {
                "ok"
            } else if s["kept"] == true {
                "kept"
            } else {
                "blocked"
            };
            Check { name, state, why, at: s["at"].as_f64().unwrap_or(0.0), result: s["result"].clone() }
        })
        .collect()
}

/// One state and score for an agent: its worst skill.
pub fn worst(rows: &[Check]) -> (&'static str, Option<i64>) {
    let state = ["blocked", "changed", "new", "kept", "ok"].into_iter().find(|s| rows.iter().any(|r| r.state == *s)).unwrap_or("none");
    (state, rows.iter().filter(|r| r.result.is_object()).map(|r| r.result["score"].as_i64().unwrap_or(0)).max())
}

/// What the user has to do about these results, one line each; empty when nothing is.
pub fn required(rows: &[Check]) -> Vec<String> {
    let names = |s: &str| rows.iter().filter(|r| r.state == s).map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ");
    let mut out: Vec<String> = rows
        .iter()
        .filter(|r| r.state == "blocked")
        .map(|r| format!("{} failed: {}. Find or create an alternative, or review it and keep it.", r.name, r.why))
        .collect();
    for (s, t) in [("changed", "Check again, these changed since the last check"), ("new", "Check these, they were never checked")] {
        if !names(s).is_empty() {
            out.push(format!("{t}: {}.", names(s)));
        }
    }
    out
}

pub fn check_team(tid: i64, only: Option<&[String]>) {
    let todo: Vec<_> = folders(tid).into_iter().filter(|(n, _)| only.is_none_or(|o| o.contains(n))).collect();
    let (n, done) = (todo.len(), Mutex::new(0));
    lock(&BUSY).insert(tid, format!("0 of {n}"));
    let queue = Mutex::new(VecDeque::from(todo));
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let Some((name, p)) = lock(&queue).pop_front() else { return };
                    let (before, old) = (digest(&p), saved(tid)[&name].clone());
                    let kept = old["kept"] == true && old["digest"].as_str() == Some(&before);
                    remember(tid, &name, json!({"digest": before, "result": scan(&p), "at": now(), "kept": kept}));
                    let mut d = lock(&done);
                    *d += 1;
                    lock(&BUSY).insert(tid, format!("{d} of {n}"));
                }
            });
        }
    });
}

fn checked(tid: i64, only: Option<&[String]>) {
    let _ = guarded(|| check_team(tid, only)); // e.g. the team was removed meanwhile: go on with the others
    lock(&BUSY).remove(&tid);
}

/// Check several teams, one after the other.
pub fn start_all(tids: Vec<i64>) {
    let todo: Vec<i64> = {
        let mut b = lock(&BUSY);
        tids.into_iter().filter(|t| b.insert(*t, "waiting".into()).is_none()).collect()
    };
    std::thread::spawn(move || todo.into_iter().for_each(|t| checked(t, None)));
}

pub fn start(tid: i64, only: Option<Vec<String>>) {
    if lock(&BUSY).insert(tid, "starting".into()).is_none() {
        std::thread::spawn(move || checked(tid, only.as_deref()));
    }
}

#[test]
fn limits() {
    let rep = |score: i64, sev: &str| parse(&json!({"risk_assessment": {"score": score}, "issues": [{"severity": sev, "finding": "a\n b"}]}).to_string());
    assert_eq!(why_blocked(&rep(50, "high")), "");
    assert!(why_blocked(&rep(51, "low")).contains("51 of 100") && why_blocked(&rep(3, "critical")).contains("1 CRITICAL"));
    for bad in ["", "[]", "{}", r#"{"risk_assessment":{"score":1}}"#, r#"{"risk_assessment":{"score":1},"issues":[],"execution_successful":false}"#] {
        assert!(!why_blocked(&parse(bad)).is_empty(), "{bad}");
    }
    let d = db::DATA_DIR.join("rule");
    write(d.join("CLAUDE.md"), "# T\n\n## Hard rules\n- a\n\n## Next\nx\n").unwrap();
    assert!(add_rule(&d).unwrap() && !add_rule(&d).unwrap());
    assert!(text_of(d.join("CLAUDE.md")).contains(&format!("- a\n{RULE}\n\n## Next\nx\n")));
}
