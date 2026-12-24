//! Skills for agents: a vetted library (well-known repos), default skills by role, and a GitHub finder. Every skill comes
//! from a GitHub repo with at least min_stars() stars, checked live before install, and must pass the check in scan.rs.
use crate::engine::{self, Run};
use crate::{db, scan, team as T, util::*, work};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

/// Fewest GitHub stars a repo needs (Studio settings). The security check does not depend on it.
pub fn min_stars() -> i64 {
    db::pref_n("min_stars").max(0)
}

pub struct Known {
    pub id: &'static str,
    pub repo: &'static str,
    pub path: &'static str,
    pub about: &'static str,
}
const fn k(id: &'static str, repo: &'static str, path: &'static str, about: &'static str) -> Known {
    Known { id, repo, path, about }
}
// Checked 2026-12-11: anthropics/skills 206,553 stars; obra/superpowers 335,738 stars (MIT).
const A: &str = "anthropics/skills";
const S: &str = "obra/superpowers";
pub const LIBRARY: [Known; 15] = [
    k("docx", A, "skills/docx", "Create and edit Word documents"),
    k("pdf", A, "skills/pdf", "Read, fill and create PDFs"),
    k("xlsx", A, "skills/xlsx", "Read and build Excel spreadsheets"),
    k("pptx", A, "skills/pptx", "Create PowerPoint decks"),
    k("doc-coauthoring", A, "skills/doc-coauthoring", "Write documents together with you"),
    k("internal-comms", A, "skills/internal-comms", "Status reports, updates, newsletters"),
    k("webapp-testing", A, "skills/webapp-testing", "Test web apps in a browser"),
    k("mcp-builder", A, "skills/mcp-builder", "Build MCP connectors"),
    k("systematic-debugging", S, "skills/systematic-debugging", "Find root causes before fixing"),
    k("test-driven-development", S, "skills/test-driven-development", "Write the failing test first"),
    k("verification-before-completion", S, "skills/verification-before-completion", "Prove it works before saying done"),
    k("requesting-code-review", S, "skills/requesting-code-review", "Structured code review"),
    k("receiving-code-review", S, "skills/receiving-code-review", "Act on review comments properly"),
    k("writing-plans", S, "skills/writing-plans", "Turn a goal into a step plan"),
    k("brainstorming", S, "skills/brainstorming", "Explore options before building"),
];
/// role words (in an agent's name or description) -> default skills
const DEFAULTS: [(&str, &[&str]); 8] = [
    ("develop|coder|engineer|implement|programm|firmware", &["systematic-debugging", "test-driven-development", "verification-before-completion"]),
    (r"test|qa\b|quality", &["test-driven-development", "verification-before-completion"]),
    ("review|audit|check", &["requesting-code-review", "verification-before-completion"]),
    ("debug|crash|analys|root cause", &["systematic-debugging"]),
    (r"writ|doc|report|draft|letter|\bjd|appraisal|notes|hr\b|recruit", &["docx", "pdf"]),
    ("excel|sheet|tracker|data|finance|account|utility|sales|crm|log", &["xlsx"]),
    ("present|slide|deck|marketing", &["pptx"]),
    ("plan|architect|research", &["writing-plans"]),
];

pub fn known(id: &str) -> Option<&'static Known> {
    LIBRARY.iter().find(|x| x.id == id)
}

fn gh_token() -> String {
    static T: LazyLock<String> = LazyLock::new(|| {
        let env = ["GITHUB_TOKEN", "GH_TOKEN"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
        env.unwrap_or_else(|| {
            let Some(gh) = which("gh") else { return String::new() };
            let mut c = cmd(gh);
            c.args(["auth", "token"]);
            capture(c, 5).ok().filter(|d| d.code == 0).map(|d| d.out.trim().to_string()).unwrap_or_default()
        })
    });
    T.clone()
}

/// token: only for api.github.com; file downloads don't need it.
fn get(url: &str, token: bool) -> Res<Vec<u8>> {
    let t = if token { gh_token() } else { String::new() };
    let auth = format!("Bearer {t}");
    let mut h = vec![("User-Agent", "agent-team-studio")];
    if !t.is_empty() {
        h.push(("Authorization", &auth));
    }
    // a skill is many small files: one dropped connection must not lose it
    let mut last = String::new();
    for wait in [1, 3, 0] {
        match http("GET", url, &h, None) {
            Ok(w) if w.status < 300 => return Ok(w.body),
            Ok(w) => {
                // GitHub answered: asking again won't help
                let limit = w.status == 429 || (w.status == 403 && String::from_utf8_lossy(&w.body).to_lowercase().contains("rate limit"));
                return Err(if limit {
                    let at = w.reset.parse::<f64>().map_or("in an hour.".into(), |s| stamp_at(s + 60.0, "after %H:%M."));
                    format!("GitHub's limit for free requests is used up. Try again {at}")
                } else {
                    format!("GitHub said {} for {url}", w.status)
                });
            }
            Err(e) => last = e,
        }
        std::thread::sleep(std::time::Duration::from_secs(wait));
    }
    Err(format!("Could not reach GitHub: {last}"))
}

fn get_json(url: &str) -> Res<Value> {
    serde_json::from_slice(&get(url, true)?).map_err(|e| format!("GitHub's answer could not be read: {e}"))
}

#[derive(Clone, Debug)]
pub struct Info {
    pub stars: i64,
    pub license: String,
    pub branch: String,
}

/// Live star count and licence from GitHub.
pub fn repo_info(repo: &str) -> Res<Info> {
    static SEEN: LazyLock<Mutex<HashMap<String, Info>>> = LazyLock::new(Default::default);
    if let Some(i) = lock(&SEEN).get(repo) {
        return Ok(i.clone());
    }
    let d = get_json(&format!("https://api.github.com/repos/{repo}"))?;
    let s = |v: &Value, d: &str| v.as_str().unwrap_or(d).to_string();
    let i = Info {
        stars: d["stargazers_count"].as_i64().ok_or("GitHub did not say how many stars this repo has.")?,
        license: s(&d["license"]["spdx_id"], "none"),
        branch: s(&d["default_branch"], "main"),
    };
    lock(&SEEN).insert(repo.into(), i.clone());
    Ok(i)
}

type Tree = Arc<Vec<(String, bool)>>;

/// The files of a repo: (path, is it a file). One request for a repo, however many of its skills are fetched.
fn tree(repo: &str, branch: &str) -> Res<Tree> {
    static SEEN: LazyLock<Mutex<HashMap<String, (f64, Tree)>>> = LazyLock::new(Default::default);
    if let Some((_, t)) = lock(&SEEN).get(repo).filter(|(at, _)| now() - at < 3600.0) {
        return Ok(t.clone());
    }
    let d = get_json(&format!("https://api.github.com/repos/{repo}/git/trees/{}?recursive=1", quote(branch, "/")))?;
    let list = d["tree"].as_array().ok_or("GitHub did not list this repo's files.")?;
    let t = Arc::new(list.iter().map(|x| (x["path"].as_str().unwrap_or("").to_string(), x["type"] == "blob")).collect::<Vec<_>>());
    lock(&SEEN).insert(repo.into(), (now(), t.clone()));
    Ok(t)
}

// ---------- trending ----------

/// {at, repos: [{repo, about, stars, per_day}]}: repos with skills and min_stars()+ stars. Kept for a day; uses no tokens.
/// ponytail: GitHub has no API for its Trending page, so "rising" is the average number of stars per day since the start
pub fn trending(refresh: bool) -> Res<Value> {
    let old = trending_saved();
    if old.is_object() && !refresh && now() - old["at"].as_f64().unwrap_or(0.0) < 86400.0 {
        return Ok(old);
    }
    let (min, mut rows) = (min_stars(), BTreeMap::new());
    for t in ["topic:claude-skills", "topic:agent-skills", "agent skills in:name,description"] {
        let find = quote(&format!("{t} stars:>={min} archived:false"), "");
        let d = get_json(&format!("https://api.github.com/search/repositories?per_page=60&sort=stars&q={find}"))?;
        for r in d["items"].as_array().into_iter().flatten() {
            let (name, stars) = (r["full_name"].as_str().unwrap_or(""), r["stargazers_count"].as_i64().unwrap_or(0));
            if stars < min || !is_repo(name) {
                continue;
            }
            let born = chrono::DateTime::parse_from_rfc3339(r["created_at"].as_str().unwrap_or("")).map_or(0, |d| d.timestamp());
            let days = ((now() - born as f64) / 86400.0).max(1.0);
            let about = head(r["description"].as_str().unwrap_or(""), 300);
            rows.insert(name.to_string(), json!({"repo": name, "about": about, "stars": stars, "per_day": (stars as f64 / days).round() as i64}));
        }
    }
    let new = json!({"at": now(), "repos": rows.into_values().collect::<Vec<_>>()});
    db::set_setting("trending", &new.to_string());
    Ok(new)
}

pub fn trending_saved() -> Value {
    serde_json::from_str(&db::setting("trending")).unwrap_or(Value::Null)
}

fn is_repo(s: &str) -> bool {
    re(r"^[\w.-]+/[\w.-]+$").is_match(s)
}

// ---------- what an agent has ----------

pub fn installed(team_path: &str) -> Vec<String> {
    ls(Path::new(team_path).join(".claude").join("skills")).into_iter().filter(|p| p.join("SKILL.md").exists()).map(name_of).collect()
}

pub fn of_agent(file: &Path) -> Vec<String> {
    let (fm, _) = T::frontmatter(file);
    fm.get("skills").map(|s| s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default()
}

pub fn set_agent(file: &Path, names: &[String]) -> Res<()> {
    T::set_field(file, "skills", &format!("[{}]", names.join(", ")))
}

pub fn attach(file: &Path, name: &str) -> Res<()> {
    let mut have = of_agent(file);
    if have.iter().any(|n| n == name) {
        return Ok(());
    }
    have.push(name.into());
    set_agent(file, &have)
}

pub fn detach(file: &Path, name: &str) -> Res<()> {
    let have = of_agent(file);
    let left: Vec<String> = have.iter().filter(|n| *n != name).cloned().collect();
    if left == have { Ok(()) } else { set_agent(file, &left) }
}

// ---------- install ----------

const LINK_HELP: &str = "Paste a GitHub link to a repo or a skill's folder, e.g. https://github.com/anthropics/skills/tree/main/skills/pdf. To \
    use another web page as reference, choose Create and put the link there.";

/// The folder of a SKILL.md path.
fn folder_of(path: &str) -> String {
    re(r"(^|/)SKILL\.md$").replace(path.trim_matches('/'), "").into_owned()
}

fn enough(repo: &str, i: &Info) -> Res<()> {
    if i.stars >= min_stars() {
        return Ok(());
    }
    Err(format!("{repo} has {} stars. Only repos with {}+ stars are allowed (Studio settings).", fmt(i.stars), fmt(min_stars())))
}

/// (repo, branch, path) in a GitHub link.
fn split_link(url: &str) -> Option<(String, String, String)> {
    let page = r"^https?://(?:www\.)?github\.com/([\w.-]+/[\w.-]+?)(?:\.git)?(?:/(?:tree|blob)/([^/?#]+)(?:/([^?#]*))?)?/?(?:[?#].*)?$";
    let raw = r"^https?://raw\.githubusercontent\.com/([\w.-]+/[\w.-]+)/(?:refs/heads/)?([^/?#]+)/([^?#]*)$";
    let c = re(page).captures(url).or_else(|| re(raw).captures(url))?;
    let g = |i| c.get(i).map_or(String::new(), |m| unquote(m.as_str()));
    Some((g(1), g(2), folder_of(&g(3))))
}

/// (repo, paths) of the skills a GitHub link points to: one skill, or all in that repo or folder.
pub fn from_link(url: &str) -> Res<(String, Vec<String>)> {
    let (repo, branch, path) = split_link(url.trim()).ok_or(LINK_HELP)?;
    let info = repo_info(&repo)?;
    enough(&repo, &info)?;
    if !branch.is_empty() && branch != info.branch {
        // a commit link can show files from somebody's fork
        return Err(format!("That link points to '{branch}'. Use a link to the main branch ({}).", info.branch));
    }
    let all = tree(&repo, &info.branch)?;
    let mut have: Vec<String> = all.iter().filter_map(|(p, _)| p.strip_suffix("/SKILL.md").map(str::to_string)).collect();
    if have.contains(&path) {
        return Ok((repo, vec![path]));
    }
    have.retain(|p| path.is_empty() || p.starts_with(&format!("{path}/")));
    have.sort();
    if have.is_empty() {
        return Err("There is no skill (a folder with a SKILL.md) at that link.".into());
    }
    Ok((repo, have))
}

/// Copy one skill folder from a GitHub repo (its stars are checked now) into the folder tmp.
pub fn download(repo: &str, path: &str, tmp: &Path) -> Res<()> {
    let info = repo_info(repo)?;
    enough(repo, &info)?;
    let (path, all) = (path.trim_matches('/'), tree(repo, &info.branch)?);
    let start = format!("{path}/");
    let list: Vec<&String> = all.iter().filter(|(p, file)| *file && p.starts_with(&start)).map(|(p, _)| p).collect();
    if !list.iter().any(|f| **f == format!("{path}/SKILL.md")) {
        return Err(format!("No SKILL.md at {repo}/{path}"));
    }
    let raw = format!("https://raw.githubusercontent.com/{repo}/{}/", quote(&info.branch, "/"));
    for f in list {
        let rel = &f[start.len()..];
        // never a way out of tmp: plain names only
        if rel.contains(['\\', ':']) || rel.split('/').any(|x| ["", ".", ".."].contains(&x)) {
            return Err(format!("unsafe file name {f:?}"));
        }
        write(tmp.join(rel), get(&format!("{raw}{}", quote(f, "/")), false)?)?;
    }
    let is_license = |n: &str| re(r"(?i)^LICEN[CS]E(\.\w+)?$").is_match(n);
    if let Some((l, _)) = all.iter().find(|(p, _)| is_license(p))
        && !ls(tmp).iter().any(|p| name_of(p).starts_with("LICEN"))
    {
        write(tmp.join("LICENSE-from-repo.txt"), get(&format!("{raw}{l}"), false)?)?;
    }
    write(
        tmp.join("SOURCE.md"),
        format!("From https://github.com/{repo}/tree/{}/{path}\nStars when installed: {} · Licence: {}\n", info.branch, fmt(info.stars), info.license),
    )
}

/// Download a known skill, check it, and only then put it in the team's .claude/skills/ and give it to the agent.
pub fn install_for(team_path: &str, agent_file: &Path, id: &str) -> Res<()> {
    let s = known(id).ok_or_else(|| format!("no skill called '{id}'"))?;
    if scan::exe().is_none() {
        return Err(scan::MISSING.into());
    }
    let root = Path::new(team_path).join(".claude").join("skills");
    let dest = root.join(id);
    if !dest.join("SKILL.md").exists() {
        let tmp = root.join(format!("{id}.partial"));
        remove_dir(&tmp);
        let done = download(s.repo, s.path, &tmp).and_then(|_| scan::require(&tmp, id)).and_then(|_| std::fs::rename(&tmp, &dest).map_err(|e| e.to_string()));
        remove_dir(&tmp);
        done?;
    }
    attach(agent_file, id)
}

pub fn defaults_for(name: &str, description: &str) -> Vec<&'static str> {
    let text = format!("{name} {description}").to_lowercase();
    let mut out = vec![];
    for (pat, names) in DEFAULTS {
        if re(pat).is_match(&text) {
            names.iter().for_each(|n| {
                if !out.contains(n) {
                    out.push(*n)
                }
            });
        }
    }
    out
}

// ---------- finder ----------

pub struct Found {
    pub repo: String,
    pub path: String,
    pub why: String,
}

/// Ask Claude to search GitHub for skills, then keep only candidates verified live: enough stars and a SKILL.md.
/// Returns (found, notes, error).
pub fn find(team_path: &str, need: &str, team_id: i64) -> (Vec<Found>, Vec<String>, String) {
    // ponytail: Sonnet is plenty for a search and roughly a fifth of Opus pricing
    let r = engine::run(Run {
        cwd: team_path.into(),
        prompt: format!(
            "Find reusable agent skills (folders containing a SKILL.md) on GitHub for this need:\n\"{need}\"\nOnly consider repositories with at \
             least {} GitHub stars (e.g. anthropics/skills, obra/superpowers,\nanthropics/knowledge-work-plugins, and others you find). Check \
             the folder really contains SKILL.md.\nDo not change any files. Reply with only a ```json block, best first, at most 6:\n{}",
            fmt(min_stars()),
            r#"[{"repo": "owner/name", "path": "folder/that/has/SKILL.md", "why": "one line"}]"#
        ),
        plan: true,
        allowed: vec!["WebSearch".into(), "WebFetch".into()],
        model: "sonnet".into(),
        key: format!("skillfind-{team_path}"),
        ..Default::default()
    });
    work::record(team_id, "skill-finder", &r, 0, "");
    let (mut found, mut notes) = (vec![], vec![]);
    for c in work::parse_json(&r.text).as_ref().and_then(Value::as_array).into_iter().flatten() {
        let repo = c["repo"].as_str().unwrap_or("").to_string();
        if !is_repo(&repo) {
            continue;
        }
        let path = folder_of(c["path"].as_str().unwrap_or("")); // Claude often names the file, not its folder
        let ok = repo_info(&repo).and_then(|i| {
            enough(&repo, &i)?;
            get(&format!("https://raw.githubusercontent.com/{repo}/{}/{}/SKILL.md", quote(&i.branch, "/"), quote(&path, "/")), false)
        });
        match ok {
            Ok(_) => found.push(Found { repo, path, why: work::text(&c["why"]) }),
            Err(e) => notes.push(format!("{repo}/{path}: could not verify ({e})")),
        }
    }
    (found, notes, r.error)
}

#[test]
fn links_and_defaults() {
    let l = |u: &str| split_link(u).unwrap();
    let is = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
    assert_eq!(l("https://github.com/a/b.git"), is("a/b", "", ""));
    assert_eq!(l("https://github.com/a/b/blob/main/skills/pdf/SKILL.md?x=1"), is("a/b", "main", "skills/pdf"));
    assert_eq!(l("https://raw.githubusercontent.com/a/b/refs/heads/main/s/SKILL.md"), is("a/b", "main", "s"));
    assert!(split_link("https://gitlab.com/a/b").is_none() && split_link("https://github.com.evil.com/a/b").is_none());
    assert_eq!(defaults_for("fw-reviewer", ""), ["requesting-code-review", "verification-before-completion"]);
    assert!(LIBRARY.iter().all(|x| x.path.ends_with(x.id)) && DEFAULTS.iter().all(|(_, v)| v.iter().all(|n| known(n).is_some())));
}
