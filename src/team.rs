//! Reads a team folder (any Claude Code project with .claude/agents).
use crate::util::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Agent {
    pub name: String,
    pub description: String,
    pub tools: String,
    pub model: String,
    pub file: PathBuf,
}

/// A header value without the quotes around it: "it\'s" or 'it''s' -> it's.
fn unquoted(v: &str) -> String {
    let inner = |q: char| v.strip_prefix(q).and_then(|x| x.strip_suffix(q));
    if let Some(x) = inner('"') {
        re(r#"\\(["\\/])"#).replace_all(x, "$1").into_owned()
    } else if let Some(x) = inner('\'') {
        x.replace("''", "'")
    } else {
        v.into()
    }
}

/// The header lines (key: value, lists joined with ", ") and the text below them.
pub fn frontmatter(path: &Path) -> (HashMap<String, String>, String) {
    let text = text_of(path);
    let Some((top, body)) = text.strip_prefix("---").and_then(|t| t.split_once("\n---")) else { return (HashMap::new(), text) };
    let (mut fm, mut key) = (HashMap::<String, String>::new(), String::new());
    for line in top.lines() {
        let item = line.trim_start().strip_prefix("- ").filter(|_| line.starts_with([' ', '\t']) && !key.is_empty());
        if let Some(x) = item {
            let v = fm.entry(key.clone()).or_default();
            if !v.is_empty() {
                v.push_str(", ");
            }
            v.push_str(&unquoted(x.trim()));
        } else if let Some((k, v)) = line.split_once(':').filter(|_| !line.starts_with([' ', '\t'])) {
            key = k.trim().to_string();
            let v = v.trim();
            let v = if v.starts_with('[') {
                re(r#""([^"]*)"|'([^']*)'"#).replace_all(v.trim_matches(['[', ']']), "$1$2").into_owned() // ["Read", "Edit"]
            } else if v.starts_with(['"', '\'']) {
                unquoted(v)
            } else {
                v.trim_matches(['[', ']']).into()
            };
            fm.insert(key.clone(), v);
        }
    }
    (fm, body.to_string())
}

pub fn agents(path: &str) -> Vec<Agent> {
    let mut out = vec![];
    for p in files(Path::new(path).join(".claude").join("agents")) {
        if p.extension().is_some_and(|e| e == "md") {
            let (fm, _) = frontmatter(&p);
            let get = |k: &str, d: &str| fm.get(k).cloned().unwrap_or_else(|| d.to_string());
            if !get("name", "").is_empty() {
                out.push(Agent {
                    name: get("name", ""),
                    description: get("description", ""),
                    tools: get("tools", "(all)"),
                    model: get("model", "inherit"),
                    file: p,
                });
            }
        }
    }
    out
}

pub fn names(path: &str) -> Vec<String> {
    agents(path).into_iter().map(|a| a.name).collect()
}

pub fn reviewer(path: &str) -> Option<String> {
    names(path).into_iter().find(|n| n.to_lowercase().contains("review"))
}

const SKIP: [&str; 10] = [".git", "node_modules", "build", "dist", "__pycache__", ".venv", "venv", ".claude", "target", "data"];

pub fn is_team(p: &Path) -> bool {
    ls(p.join(".claude").join("agents")).iter().any(|f| f.extension().is_some_and(|e| e == "md"))
}

/// The folder itself if it is a team, else every team folder up to `depth` levels below.
pub fn find_teams(root: &Path, depth: u32) -> Vec<PathBuf> {
    if is_team(root) {
        return vec![resolve(root)];
    }
    if depth == 0 {
        return vec![];
    }
    ls(root).into_iter().filter(|p| p.is_dir() && !SKIP.contains(&name_of(p).as_str())).flat_map(|p| find_teams(&p, depth - 1)).collect()
}

/// Changes one header line (e.g. model, tools) in an agent file; adds the line if missing.
pub fn set_field(file: &Path, key: &str, value: &str) -> Res<()> {
    let text = read(file)?;
    let value = value.replace(['\r', '\n'], " ");
    let (top, body) = text.strip_prefix("---").and_then(|t| t.split_once("\n---")).ok_or("This agent file has no header.")?;
    let (mut out, mut done, mut skip) = (vec![], false, false);
    for line in top.split('\n') {
        let indented = line.starts_with([' ', '\t']);
        if skip && indented && line.trim_start().starts_with("- ") {
            continue; // old list items of the key we replace
        }
        skip = false;
        if !indented && line.split(':').next().map(str::trim) == Some(key) {
            out.push(format!("{key}: {value}"));
            (done, skip) = (true, true);
        } else {
            out.push(line.to_string());
        }
    }
    if !done {
        out.push(format!("{key}: {value}"));
    }
    write(file, format!("---{}\n---{body}", out.join("\n")))
}

pub fn valid_name(n: &str) -> bool {
    re(r"^[a-z0-9][a-z0-9-]{1,40}$").is_match(n)
}

pub fn write_agent(path: &str, name: &str, description: &str, tools: &str, model: &str, instructions: &str) -> Res<PathBuf> {
    if !valid_name(name) {
        return Err(format!("'{name}' isn't a valid role name: use small letters, numbers and -"));
    }
    let f = Path::new(path).join(".claude").join("agents").join(format!("{name}.md"));
    if f.exists() {
        return Err(format!("{name} already exists"));
    }
    let one = |s: &str| s.replace(['\r', '\n'], " ");
    write(&f, format!("---\nname: {name}\ndescription: {}\ntools: {}\nmodel: {}\n---\n\n{}\n", one(description), one(tools), one(model), instructions.trim()))?;
    Ok(f)
}

/// A new teammate with the same role: its agent file is copied under the new name.
pub fn copy_agent(path: &str, from: &str, name: &str) -> Res<()> {
    let a = agents(path).into_iter().find(|a| a.name == from).ok_or_else(|| format!("no teammate '{from}'"))?;
    if !valid_name(name) {
        return Err(format!("'{name}' isn't a valid role name"));
    }
    let to = a.file.with_file_name(format!("{name}.md"));
    if to.exists() {
        return Err(format!("{name} already exists"));
    }
    write(to, re(r"(?m)^name:.*$").replace(&read(&a.file)?, format!("name: {name}")).as_bytes())
}

#[test]
fn quoted_headers() {
    let f = crate::db::DATA_DIR.join("t-quotes/SKILL.md");
    let head = r#"---
name: "dev"
description: "Says \"hi\": it's [short]"
note: 'it''s'
tools: ["Read", 'Bash(git a, b)', Edit]
skills:
  - "one"
  - 'two'
model: sonnet
odd: "
---
body"#;
    write(&f, head).unwrap();
    let (fm, body) = frontmatter(&f);
    let want = [
        ("name", "dev"),
        ("description", "Says \"hi\": it's [short]"),
        ("note", "it's"),
        ("tools", "Read, Bash(git a, b), Edit"),
        ("skills", "one, two"),
        ("model", "sonnet"),
        ("odd", "\""),
    ];
    assert!(want.iter().all(|(k, v)| fm[*k] == *v) && body == "\nbody", "{fm:?}");
}

#[test]
fn agent_files() {
    let d = crate::db::DATA_DIR.join("t-team");
    let p = d.to_string_lossy();
    let f = write_agent(&p, "dev", "writes: code", "Read, Edit", "sonnet", "Do it.").unwrap();
    write(d.join(".claude/agents/code-reviewer.md"), "---\nname: code-reviewer\ntools:\n  - Read\n  - Grep\n---\nbody").unwrap();
    assert_eq!(reviewer(&p).as_deref(), Some("code-reviewer"));
    assert_eq!(agents(&p)[0].tools, "Read, Grep");
    set_field(&agents(&p)[0].file, "tools", "Read").unwrap();
    set_field(&f, "color", "blue").unwrap();
    copy_agent(&p, "dev", "dev-2").unwrap();
    let a = agents(&p);
    assert_eq!((a[0].tools.as_str(), a.len(), a[1].name.as_str(), a[2].description.as_str()), ("Read", 3, "dev-2", "writes: code"));
    assert!(text_of(&f).contains("color: blue\n---\n\nDo it.") && write_agent(&p, "../x", "", "", "", "").is_err());
}
