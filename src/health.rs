//! Health check of a team: what makes it unsafe, costly or weak, from its files alone. Uses no tokens and changes nothing.
use crate::{ai, creator, db, scan, skills, team as T, team_tests, trust, util::*, work};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Level {
    Problem,
    Improve,
}
use Level::{Improve, Problem};

#[derive(Debug)]
pub struct Finding {
    pub level: Level,
    pub what: String,
    pub fix: &'static str,
}

fn f(level: Level, what: impl Into<String>, fix: &'static str) -> Finding {
    Finding { level, what: what.into(), fix }
}

/// The words that say what an agent is for.
fn about(a: &T::Agent) -> BTreeSet<String> {
    const COMMON: [&str; 12] = ["with", "from", "this", "that", "when", "them", "they", "team", "user", "before", "after", "work"];
    a.description.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3 && !COMMON.contains(w)).map(str::to_string).collect()
}

/// ponytail: shared words, not meaning; two roles in different words are missed
fn alike(a: &T::Agent, b: &T::Agent) -> bool {
    let (x, y) = (about(a), about(b));
    let both = x.intersection(&y).count();
    both >= 4 && 2 * both >= x.union(&y).count()
}

/// Rules that allow every command.
fn any_command(rule: &str) -> bool {
    re(r"^(Bash|PowerShell)(\((\*|:\*|\* \*)?\))?$").is_match(rule.trim())
}

/// What the team's files show.
pub fn files(path: &str) -> Vec<Finding> {
    let (root, team) = (Path::new(path), T::agents(path));
    if !root.is_dir() {
        return vec![f(Problem, "The team's folder is not there any more", "Put the folder back, or remove this team and import it from its new place.")];
    }
    if team.is_empty() {
        return vec![f(Problem, "The team has no teammates", "Press Add member below.")];
    }
    let mut out: Vec<Finding> = creator::validate(root)
        .into_iter()
        .filter(|(s, _)| *s == "FAIL")
        .map(|(_, m)| f(Problem, format!("A team file has a mistake: {m}"), "Correct the file in the team's folder."))
        .collect();
    let set: Value = serde_json::from_str(&text_of(root.join(".claude").join("settings.json"))).unwrap_or(Value::Null);
    let rules = &set["permissions"];
    if rules["defaultMode"] == "bypassPermissions" {
        out.push(f(Problem, "Agents never ask for permission", "Remove defaultMode from .claude/settings.json in the team's folder."));
    }
    for r in work::texts(&rules["allow"]) {
        if any_command(&r) {
            out.push(f(
                Problem,
                format!("Agents may run any command without asking ({r})"),
                "Remove that line from .claude/settings.json; allow single commands when they ask.",
            ));
        } else if r.contains("git push") {
            out.push(f(Problem, format!("Agents may push code without asking ({r})"), "Remove that line from .claude/settings.json."));
        }
    }
    let is_reviewer = |a: &T::Agent| a.name.to_lowercase().contains("review");
    for a in &team {
        if a.tools == "(all)" || a.tools.is_empty() {
            out.push(f(Improve, format!("{} may use every tool", a.name), "Click it below and choose only the tools it needs."));
        } else if is_reviewer(a) && creator::split_tools(&a.tools).iter().any(|t| ["Edit", "Write", "NotebookEdit"].contains(&t.as_str())) {
            out.push(f(Improve, format!("{} can change the work it checks", a.name), "Take away Create files and Edit files, so its check stays independent."));
        }
        let n = skills::of_agent(&a.file).len();
        if n > 5 {
            out.push(f(Improve, format!("{} has {n} skills, and each one uses tokens on every task", a.name), "Take off the ones it doesn't need."));
        }
    }
    if !team.iter().any(is_reviewer) {
        out.push(f(Improve, "Nobody checks the work", "For important work, add a member with 'reviewer' in its name that can only read."));
    }
    if team.len() > 5 {
        out.push(f(Improve, format!("{} teammates is a lot: more handovers and more tokens", team.len()), "Remove teammates whose work another one can do."));
    }
    let copy = |a: &T::Agent| re(r"-\d+$").is_match(&a.name); // a second developer, added on purpose
    for (i, a) in team.iter().enumerate() {
        for b in team[i + 1..].iter().filter(|b| !copy(a) && !copy(b) && alike(a, b)) {
            out.push(f(Improve, format!("{} and {} seem to do the same job", a.name, b.name), "Keep one, or make their descriptions clearly different."));
        }
    }
    let opus = team.iter().filter(|a| a.model.contains("opus")).count();
    if opus > 1 {
        out.push(f(Improve, format!("{opus} teammates use Opus, the costliest model"), "Sonnet is enough for most work. Keep Opus for the hardest role."));
    }
    out
}

/// Everything about this team, the worst first.
pub fn check(tid: i64) -> Vec<Finding> {
    let path = db::get_team(tid).s("path").to_string();
    let mut out = files(&path);
    if trust::needs_trust(&path) && !trust::trusted(&path, &ai::claude_config(ai::for_path(&path).as_ref())) {
        out.push(f(
            Problem,
            "Claude Code doesn't trust the team's folder yet, so its agents can't start",
            "The first task asks you: press Trust this folder and retry.",
        ));
    }
    if scan::results(tid, None).iter().any(|r| r.state == "blocked") {
        out.push(f(Problem, "A skill failed the security check", "Open Security check below."));
    }
    if team_tests::all_for(tid).len() < team_tests::MIN_TESTS {
        out.push(f(
            Improve,
            format!("Not proven yet: it has fewer than {} test jobs", team_tests::MIN_TESTS),
            "Add real past jobs in the Tests tab, or press Save as test on a finished task.",
        ));
    }
    out.sort_by_key(|x| x.level != Problem);
    out
}

#[test]
fn finds_what_is_wrong() {
    let d = db::DATA_DIR.join("t-health");
    let p = d.to_string_lossy();
    assert_eq!(files(&p)[0].level, Problem);
    let text = "Do it well. ".repeat(30);
    let role = "Writes monthly finance reports, reconciles ledger exports";
    T::write_agent(&p, "writer", role, "Read, Write", "opus", &text).unwrap();
    T::write_agent(&p, "reporter", role, "Read", "opus", &text).unwrap();
    T::write_agent(&p, "writer-2", role, "Read", "sonnet", &text).unwrap(); // a copy on purpose
    let has = |w: &str| files(&p).iter().filter(|x| x.what.contains(w)).count();
    assert_eq!((has("Nobody checks"), has("same job"), has("use Opus"), has("any command")), (1, 1, 1, 0));
    T::write_agent(&p, "reviewer", "Checks every finished document for mistakes", "Read, Edit", "sonnet", &text).unwrap();
    write(d.join(".claude/settings.json"), r#"{"permissions":{"allow":["Bash(*)","Bash(git push *)","Bash(git diff *)"],"defaultMode":"bypassPermissions"}}"#)
        .unwrap();
    assert_eq!((has("Nobody checks"), has("work it checks"), has("any command"), has("push code"), has("never ask")), (0, 1, 1, 1, 1));
}
