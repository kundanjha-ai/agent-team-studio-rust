//! Jira Cloud link: import issues as tasks, and (only when you press the button) comment on / move the issue. The Jira
//! address and email are app settings; the API token goes to the OS credential store (Windows Credential Manager / Linux
//! Secret Service), never into a file. The variables JIRA_URL, JIRA_EMAIL, JIRA_API_TOKEN also work.
use crate::db::{self, NewTask, q};
use crate::util::*;
use base64::Engine;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

const SERVICE: &str = "AgentTeamStudio_jira";

#[derive(Clone, Default)]
pub struct Creds {
    pub url: String,
    pub email: String,
    token: String,
}

static CREDS: LazyLock<Mutex<Creds>> = LazyLock::new(|| {
    let e = |k: &str| std::env::var(k).unwrap_or_default();
    Mutex::new(Creds { url: e("JIRA_URL"), email: e("JIRA_EMAIL"), token: e("JIRA_API_TOKEN") })
});
static SIGNED_OUT: Mutex<bool> = Mutex::new(false);

/// What is known now; missing parts come from the saved settings and the credential store.
pub fn creds() -> Creds {
    let mut c = lock(&CREDS);
    if c.url.is_empty() {
        c.url = db::setting("jira_url");
    }
    if c.email.is_empty() {
        c.email = db::setting("jira_email");
    }
    if c.token.is_empty() && !c.email.is_empty() && !cfg!(test) && !*lock(&SIGNED_OUT) {
        c.token = keyring::Entry::new(SERVICE, &c.email).and_then(|e| e.get_password()).unwrap_or_default();
    }
    c.clone()
}

pub fn configured() -> bool {
    let c = creds();
    !c.url.is_empty() && !c.email.is_empty() && !c.token.is_empty()
}

/// Test the login; on success save address and email, and the token in the credential store if `remember`.
pub fn connect(url: &str, email: &str, token: &str, remember: bool) -> Res<String> {
    let old = creds();
    let token = if token.trim().is_empty() { old.token.clone() } else { token.trim().into() };
    let c = Creds { url: url.trim().trim_end_matches('/').into(), email: email.trim().into(), token };
    if !c.url.starts_with("https://") {
        return Err("The Jira address must start with https://, e.g. https://yourcompany.atlassian.net".into());
    }
    if c.url != old.url && c.token == old.token && !old.token.is_empty() {
        return Err("The address changed, so paste the API token again.".into()); // a saved token never goes to another server
    }
    *lock(&CREDS) = c.clone();
    let who = match call("GET", "/rest/api/3/myself", None) {
        Ok(v) => v["displayName"].as_str().unwrap_or("you").to_string(),
        Err(e) => {
            *lock(&CREDS) = old;
            return Err(e);
        }
    };
    *lock(&SIGNED_OUT) = false;
    db::set_setting("jira_url", &c.url);
    db::set_setting("jira_email", &c.email);
    if remember {
        // no credential store (some Linux setups): it stays in memory for this session
        let _ = keyring::Entry::new(SERVICE, &c.email).and_then(|e| e.set_password(&c.token));
    }
    Ok(who)
}

pub fn disconnect() {
    let c = creds();
    if !c.email.is_empty() {
        let _ = keyring::Entry::new(SERVICE, &c.email).and_then(|e| e.delete_credential());
    }
    lock(&CREDS).token.clear();
    *lock(&SIGNED_OUT) = true;
}

fn call(method: &str, path: &str, body: Option<Value>) -> Res<Value> {
    if !configured() {
        return Err("Jira is not connected. Use 'Connect Jira' first.".into());
    }
    let c = creds();
    let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", c.email, c.token)));
    let h = [("Authorization", auth.as_str()), ("Accept", "application/json"), ("Content-Type", "application/json")];
    let r = http(method, &format!("{}{path}", c.url), &h, body.map(|b| b.to_string())).map_err(|e| format!("Could not reach Jira: {e}"))?;
    let text = String::from_utf8_lossy(&r.body);
    if r.status >= 300 {
        return Err(format!("Jira said {}: {}", r.status, head(&text, 300)));
    }
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// Atlassian document format -> plain text (paragraphs on new lines).
fn text(adf: &Value) -> String {
    if let Some(s) = adf.as_str() {
        return s.into();
    }
    if adf["type"] == "text" {
        return adf["text"].as_str().unwrap_or("").into();
    }
    if adf["type"] == "hardBreak" {
        return "\n".into(); // Shift+Enter
    }
    // a mention, emoji or status has its text in its attributes, a link card its address
    if let Some(s) = ["text", "url", "shortName"].iter().find_map(|k| adf["attrs"][k].as_str()) {
        return if adf["type"] == "blockCard" || adf["type"] == "embedCard" { format!("{s}\n") } else { s.into() };
    }
    let inner: String = adf["content"].as_array().into_iter().flatten().map(text).collect();
    let block = ["paragraph", "heading", "listItem", "codeBlock"].contains(&adf["type"].as_str().unwrap_or(""));
    if block { inner + "\n" } else { inner }
}

pub const MY_OPEN: &str = "assignee = currentUser() AND statusCategory != Done ORDER BY updated DESC";

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub id: String,
    pub email: String,
}

/// Team members whose tickets show next to mine (saved as an app setting).
pub fn team() -> Vec<Person> {
    let v: Value = serde_json::from_str(&db::setting("jira_team")).unwrap_or(Value::Null);
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    v.as_array().into_iter().flatten().map(|p| Person { name: s(&p["name"]), id: s(&p["id"]), email: String::new() }).collect()
}

pub fn set_team(people: &[Person]) {
    let v: Vec<Value> = people.iter().map(|p| json!({"name": p.name, "id": p.id})).collect();
    db::set_setting("jira_team", &json!(v).to_string());
}

/// Active Jira users matching a name.
pub fn find_users(name: &str) -> Res<Vec<Person>> {
    let r = call("GET", &format!("/rest/api/3/user/search?query={}&maxResults=20", quote(name.trim(), "")), None)?;
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let ok = |u: &&Value| u["active"] != false && u["accountType"].as_str().unwrap_or("atlassian") == "atlassian";
    Ok(r.as_array()
        .into_iter()
        .flatten()
        .filter(ok)
        .map(|u| Person { name: s(&u["displayName"]), id: s(&u["accountId"]), email: s(&u["emailAddress"]) })
        .collect())
}

/// My open tickets, plus the team members' ones.
pub fn default_jql() -> String {
    let ids: Vec<String> = team().iter().map(|p| format!("\"{}\"", p.id.replace(['"', '\\'], ""))).collect();
    if ids.is_empty() {
        return MY_OPEN.into();
    }
    format!("(assignee = currentUser() OR assignee in ({})) AND statusCategory != Done ORDER BY updated DESC", ids.join(", "))
}

#[derive(Clone, Debug, Default)]
pub struct Issue {
    pub key: String,
    pub summary: String,
    pub description: String,
    pub priority: String,
    pub due: String,
    pub labels: String,
    pub status: String,
    pub category: String, // new | indeterminate | done
    pub kind: String,
    pub updated: String,
    pub assignee: String,
    pub parent: String,
    pub subtasks: usize,
    pub children: Vec<Issue>,
}

fn issue(i: &Value) -> Issue {
    let f = &i["fields"];
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let prio = s(&f["priority"]["name"]).to_lowercase();
    Issue {
        key: s(&i["key"]),
        summary: s(&f["summary"]),
        description: text(&f["description"]).trim().into(),
        priority: if db::PRIORITIES.contains(&prio.as_str()) { prio } else { "medium".into() },
        due: s(&f["duedate"]),
        labels: f["labels"].as_array().into_iter().flatten().map(s).collect::<Vec<_>>().join(", "),
        status: s(&f["status"]["name"]),
        category: s(&f["status"]["statusCategory"]["key"]),
        kind: s(&f["issuetype"]["name"]),
        updated: head(&s(&f["updated"]), 16).replace('T', " "),
        assignee: s(&f["assignee"]["displayName"]),
        parent: s(&f["parent"]["key"]),
        subtasks: f["subtasks"].as_array().map_or(0, Vec::len),
        children: vec![],
    }
}

pub fn search(jql: &str, limit: i64) -> Res<Vec<Issue>> {
    let jql = if jql.trim().is_empty() { default_jql() } else { jql.into() };
    let fields = ["summary", "description", "priority", "duedate", "labels", "status", "assignee", "issuetype", "updated", "parent", "subtasks"];
    let r = call("POST", "/rest/api/3/search/jql", Some(json!({"jql": jql, "maxResults": limit, "fields": fields})))?;
    Ok(r["issues"].as_array().into_iter().flatten().map(issue).collect())
}

pub fn is_key(k: &str) -> bool {
    re(r"^[A-Z][A-Z0-9_]+-\d+$").is_match(k)
}

/// A ticket's family: (its epic, story... from the top, the ticket with its children). Parents are walked one call each
/// (max 5); children are fetched one call per level.
pub fn hierarchy(key: &str) -> Res<(Vec<Issue>, Option<Issue>)> {
    if !is_key(key) {
        return Err(format!("'{key}' is not a Jira key."));
    }
    let get = |k: &str| search(&format!("key = {k}"), 1).map(|v| v.into_iter().next());
    let Some(me) = get(key)? else { return Ok((vec![], None)) };
    let (mut chain, mut seen, mut up) = (vec![], HashSet::from([key.to_string()]), me.parent.clone());
    while is_key(&up) && chain.len() < 5 && seen.insert(up.clone()) {
        let Some(p) = get(&up)? else { break };
        up = p.parent.clone();
        chain.insert(0, p);
    }
    let mut below: HashMap<String, Vec<Issue>> = HashMap::new();
    let mut level = vec![key.to_string()];
    for _ in 0..3 {
        let kids: Vec<Issue> = search(&format!("parent in ({}) ORDER BY key", level.join(", ")), 100)?
            .into_iter()
            .filter(|k| is_key(&k.key) && seen.insert(k.key.clone()))
            .collect();
        level = kids.iter().map(|k| k.key.clone()).collect();
        kids.into_iter().for_each(|k| below.entry(k.parent.clone()).or_default().push(k));
        if level.is_empty() {
            break;
        }
    }
    fn fill(mut i: Issue, below: &mut HashMap<String, Vec<Issue>>) -> Issue {
        i.children = below.remove(&i.key).unwrap_or_default().into_iter().map(|k| fill(k, below)).collect();
        i
    }
    Ok((chain, Some(fill(me, &mut below))))
}

/// Add issues as To do tasks; skips ones this team already has. Returns how many were added.
pub fn import(team_id: i64, issues: &[Issue], owner: &str, workdir: &str) -> usize {
    let mut have: HashSet<String> =
        q("SELECT jira_key FROM tasks WHERE team_id=? AND jira_key!=''", [team_id]).iter().map(|r| r.s("jira_key").into()).collect();
    let mut n = 0;
    for i in issues.iter().filter(|i| have.insert(i.key.clone())) {
        let (title, origin) = (format!("{}: {}", i.key, i.summary), format!("jira:{}", i.key));
        db::add_task(
            team_id,
            NewTask {
                title: &title,
                owner,
                origin: &origin,
                description: &i.description,
                priority: &i.priority,
                due: &i.due,
                labels: &i.labels,
                jira_key: &i.key,
                workdir,
                ..Default::default()
            },
        );
        n += 1;
    }
    n
}

pub fn browse_url(key: &str) -> String {
    let c = creds();
    if c.url.starts_with("http") { format!("{}/browse/{}", c.url, quote(key, "")) } else { String::new() }
}

pub fn comment(key: &str, body: &str) -> Res<()> {
    let p: Vec<Value> = body.lines().filter(|l| !l.trim().is_empty()).map(|l| json!({"type": "paragraph", "content": [{"type": "text", "text": l}]})).collect();
    call("POST", &format!("/rest/api/3/issue/{}/comment", quote(key, "")), Some(json!({"body": {"type": "doc", "version": 1, "content": p}}))).map(|_| ())
}

/// The moves this issue allows: (id, name).
pub fn transitions(key: &str) -> Res<Vec<(String, String)>> {
    let r = call("GET", &format!("/rest/api/3/issue/{}/transitions", quote(key, "")), None)?;
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    Ok(r["transitions"].as_array().into_iter().flatten().map(|t| (s(&t["id"]), s(&t["name"]))).collect())
}

pub fn transition(key: &str, id: &str) -> Res<()> {
    call("POST", &format!("/rest/api/3/issue/{}/transitions", quote(key, "")), Some(json!({"transition": {"id": id}}))).map(|_| ())
}

#[test]
fn documents() {
    let d = json!({"type": "doc", "content": [{"type": "heading", "content": [{"type": "text", "text": "A"}]}, {"type": "paragraph", "content": [{"type": "text", "text": "b"}, {"type": "text", "text": "c"}]}]});
    assert_eq!(text(&d), "A\nbc\n");
    let d = json!({"type": "doc", "content": [
        {"type": "paragraph", "content": [
            {"type": "text", "text": "ask "}, {"type": "mention", "attrs": {"id": "1", "text": "@Asha"}}, {"type": "hardBreak"},
            {"type": "text", "text": "see "}, {"type": "inlineCard", "attrs": {"url": "https://example.com/a"}}
        ]},
        {"type": "blockCard", "attrs": {"url": "https://example.com/b"}},
        {"type": "codeBlock", "attrs": {"language": "rust"}, "content": [{"type": "text", "text": "x"}]}
    ]});
    assert_eq!(text(&d), "ask @Asha\nsee https://example.com/a\nhttps://example.com/b\nx\n");
    let i =
        issue(&json!({"key": "FW-1", "fields": {"summary": "s", "priority": {"name": "High"}, "updated": "2026-12-01T10:20:30.000+0530", "subtasks": [1]}}));
    assert_eq!((i.priority.as_str(), i.updated.as_str(), i.subtasks), ("high", "2026-12-01 10:20", 1));
    assert!(is_key("FW-12") && !is_key("FW-1 OR 1=1"));
}
