//! Runs one AI turn without a window (`claude -p`, codex, gemini, opencode or your own command) and reads its output.
//! Uses your own login and the team folder's .claude/ settings (its allow/ask/deny rules stay in force).
use crate::{ai, db, db::Row, images, scan, trust, util::*};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::time::Duration;

/// A started program with everything it starts itself (shells, builds, the real program behind codex.cmd): a job object on
/// Windows, a process group on Linux. Killing only the program itself would leave those running.
struct Tree {
    child: Mutex<Child>,
    #[cfg(windows)]
    job: isize, // 0: Windows gave none
}

impl Tree {
    fn start(c: &mut Command) -> std::io::Result<Self> {
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(c, 0);
        let child = c.spawn()?;
        #[cfg(windows)]
        // SAFETY: plain calls without pointers of ours; the job handle is checked, and closed once, in drop()
        let job = unsafe {
            use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
            let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if !j.is_null() {
                AssignProcessToJobObject(j, std::os::windows::io::AsRawHandle::as_raw_handle(&child));
            }
            j as isize
        };
        Ok(Self {
            child: Mutex::new(child),
            #[cfg(windows)]
            job,
        })
    }

    fn kill(&self) -> bool {
        #[cfg(windows)]
        if self.job != 0 {
            // SAFETY: the handle stays open as long as self
            unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.job as _, 1) };
        }
        #[cfg(unix)]
        let _ = cmd("kill").args(["-KILL", "--", &format!("-{}", lock(&self.child).id())]).output();
        lock(&self.child).kill().is_ok()
    }
}

#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        if self.job != 0 {
            // SAFETY: opened in start(), closed only here
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.job as _) };
        }
    }
}

type Proc = Arc<Tree>;
/// The app is closing: nothing new starts.
pub static CLOSING: AtomicBool = AtomicBool::new(false);
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub since: f64,
    pub model: String,
    pub ctx: i64, // the main agent's context size in its latest message
    pub tokens: i64,
}
static PROCS: LazyLock<Mutex<HashMap<String, Proc>>> = LazyLock::new(Default::default);
/// Runs in progress: key -> what is known about it. Keys: "12" (task), "plan-<team>-<task>", "review-12", "chat-3"...
static INFO: LazyLock<Mutex<HashMap<String, Info>>> = LazyLock::new(Default::default);

pub type OnText = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone, Default)]
pub struct Run {
    pub cwd: String,
    pub prompt: String,
    pub agent: String, // "" or "lead" = the team's main session
    pub allowed: Vec<String>,
    pub deny: Vec<String>,  // never, whatever the team's rules allow
    pub plan: bool,         // read-only
    pub mode: &'static str, // another permission mode, e.g. acceptEdits
    pub on_text: Option<OnText>,
    pub key: String,
    pub append: String,
    pub model: String,
    pub resume: String,
    pub plugins: Vec<PathBuf>,
    pub dirs: Vec<String>,                     // extra folders the agent may read/edit, on top of the team folder
    pub chrome: bool,                          // your own Chrome, through the Claude in Chrome extension
    pub only: Option<&'static [&'static str]>, // just these built-in tools and no connected apps, whatever the team's rules allow
}

#[derive(Clone, Debug, Default)]
pub struct Out {
    pub text: String,
    pub tokens: i64,
    pub cost: f64,
    pub denials: Vec<Value>,
    pub error: String,
    pub session: String,
    pub untrusted: String,
    pub cached: i64,
    pub model: String,
    pub account: i64,
}

#[cfg(test)]
pub type Fake = Arc<dyn Fn(&Run) -> Out + Send + Sync>;
#[cfg(test)]
pub static FAKE: Mutex<Option<Fake>> = Mutex::new(None);

pub fn live_all() -> Vec<(String, Info)> {
    lock(&INFO).iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

pub fn info(key: &str) -> Option<Info> {
    lock(&INFO).get(key).cloned()
}

pub fn busy(key: &str) -> bool {
    lock(&INFO).contains_key(key)
}

pub fn stop(key: &str) -> bool {
    let p = lock(&PROCS).get(key).cloned();
    p.is_some_and(|p| p.kill())
}

/// Stops every run (the app closes).
pub fn stop_all() {
    let all: Vec<Proc> = lock(&PROCS).values().cloned().collect();
    all.iter().for_each(|p| {
        p.kill();
    });
}

/// True for a rule without a command, path or website in it: it allows every use of that tool. A web search only reads.
pub fn whole_tool(rule: &str) -> bool {
    !rule.contains('(') && !rule.starts_with("trust:") && rule != "WebSearch"
}

/// Turns a permission denial into an --allowedTools rule. Commands get the exact command, not all of Bash or PowerShell; a
/// web page gets its website. File writes become Edit(<path in the project>): Claude Code's Edit rules cover Write too.
/// Other tools (connected apps) have no narrower rule: see whole_tool.
pub fn allow_rule(denial: &Value, cwd: &str) -> String {
    let name = denial["tool_name"].as_str().unwrap_or("?");
    let inp = &denial["tool_input"];
    if ["Bash", "PowerShell"].contains(&name)
        && let Some(c) = inp["command"].as_str().filter(|c| !c.is_empty())
    {
        return format!("{name}({c})");
    }
    if name == "WebFetch"
        && let Some(site) = inp["url"].as_str().and_then(|u| cap(r"^https?://([\w.-]+)(?::\d+)?(?:[/?#]|$)", u, 1))
    {
        return format!("WebFetch(domain:{site})");
    }
    if ["Edit", "Write", "MultiEdit", "NotebookEdit"].contains(&name)
        && let Some(f) = inp["file_path"].as_str().or(inp["notebook_path"].as_str())
    {
        let slash = |p: &Path| p.to_string_lossy().replace('\\', "/");
        let full = resolve(if Path::new(f).is_absolute() { PathBuf::from(f) } else { Path::new(cwd).join(f) });
        return match full.strip_prefix(resolve(cwd)) {
            Ok(r) => format!("Edit({})", slash(r)),
            Err(_) => format!("Edit(//{})", slash(&full).replacen(':', "", 1).trim_start_matches('/')),
        };
    }
    name.to_string()
}

/// The rules for changing anything in a folder. On Windows the drive letter is written both ways, so a rule can't miss.
pub fn edit_rules(folder: &str) -> Vec<String> {
    let full = resolve(folder).to_string_lossy().replace('\\', "/");
    let rule = |p: &str| format!("Edit(//{}/**)", p.trim_matches('/'));
    match full.split_once(':') {
        Some((d, rest)) if d.len() == 1 => vec![rule(&format!("{d}{rest}")), rule(&format!("{}{rest}", d.to_lowercase()))],
        _ => vec![rule(&full)],
    }
}

/// Cache reads are cheap and would swamp budgets, so they are not counted.
fn used(u: &Value) -> i64 {
    ["input_tokens", "output_tokens", "cache_creation_input_tokens"].iter().map(|k| u[k].as_i64().unwrap_or(0)).sum()
}

/// Reads Claude Code's stream, line by line.
#[derive(Default)]
struct Stream {
    out: Out,
    ended: bool,
    seen: HashMap<String, [i64; 3]>, // main agent or subagent: finished messages, current message, characters
    tokens: i64,
    ctx: i64,
}

impl Stream {
    fn count(&mut self, ev: &Value) {
        let e = &ev["event"];
        let m = self.seen.entry(ev["parent_tool_use_id"].as_str().unwrap_or("").into()).or_default();
        match e["type"].as_str() {
            Some("message_start") => *m = [m[0] + m[1], used(&e["message"]["usage"]), 0],
            // the exact count comes when the message ends; until then about 4 characters a token
            Some("content_block_delta") => {
                let d = &e["delta"];
                m[2] += ["text", "partial_json"].iter().map(|k| d[k].as_str().map_or(0, |s| s.chars().count() as i64)).sum::<i64>();
                m[2] += 4 * d["estimated_tokens"].as_i64().unwrap_or(0);
            }
            Some("message_delta") => *m = [m[0], m[1].max(used(&e["usage"])), 0],
            _ => {}
        }
        self.tokens = self.seen.values().map(|v| v[0] + v[1] + v[2] / 4).sum();
        if e["type"] == "message_start" && !ev["parent_tool_use_id"].is_string() {
            let u = &e["message"]["usage"];
            self.ctx = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().map(|k| u[k].as_i64().unwrap_or(0)).sum();
        }
    }

    fn line(&mut self, line: &str, say: &dyn Fn(&str)) {
        let Ok(ev) = serde_json::from_str::<Value>(line) else { return };
        match ev["type"].as_str() {
            Some("stream_event") => self.count(&ev),
            Some("system") if ev["subtype"] == "init" => self.out.model = ev["model"].as_str().unwrap_or("").into(),
            Some("assistant") => {
                for b in ev["message"]["content"].as_array().into_iter().flatten() {
                    if b["type"] == "text" {
                        let t = b["text"].as_str().unwrap_or("").trim();
                        if !t.is_empty() {
                            say(t);
                        }
                    } else if b["type"] == "tool_use" {
                        let detail = ["command", "file_path", "pattern", "url"].iter().find_map(|k| b["input"][k].as_str().filter(|s| !s.is_empty()));
                        say(&format!("→ {} {}", b["name"].as_str().unwrap_or("?"), head(detail.unwrap_or(""), 150)));
                    }
                }
            }
            Some("result") => {
                self.ended = true;
                let o = &mut self.out;
                o.tokens = used(&ev["usage"]);
                o.cached = ev["usage"]["cache_read_input_tokens"].as_i64().unwrap_or(0); // shown, never counted
                if let Some(m) = ev["modelUsage"].as_object().filter(|m| !m.is_empty()) {
                    o.model = m.keys().cloned().collect::<Vec<_>>().join(", ");
                }
                o.cost = ev["total_cost_usd"].as_f64().unwrap_or(0.0);
                o.denials = ev["permission_denials"].as_array().cloned().unwrap_or_default();
                o.text = ev["result"].as_str().unwrap_or("").into();
                o.session = ev["session_id"].as_str().unwrap_or("").into();
                if ev["is_error"] == true {
                    o.error = if o.text.is_empty() { ev["subtype"].as_str().unwrap_or("error").into() } else { o.text.clone() };
                }
            }
            _ => {}
        }
    }
}

const UNTRUSTED: &str = "Claude Code doesn't trust this team folder yet, so it would ignore the team's permission rules. \
    Press 'Trust this folder' to allow it (the same as accepting Claude Code's trust dialog).";

/// Starts a program, feeds it the prompt, hands over its output line by line, and waits. Stops it at the time limit.
/// Returns (exit code, error output), or why it could not start.
fn drive(mut c: Command, key: &str, prompt: String, mut line: impl FnMut(&str)) -> Res<(i32, String)> {
    let closing = || {
        while CLOSING.load(SeqCst) {
            std::thread::sleep(Duration::from_secs(1)); // the app ends now: don't start, and don't report a failure either
        }
    };
    closing();
    let proc: Proc = Arc::new(Tree::start(c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())).map_err(|e| e.to_string())?);
    let (stdin, stdout, stderr) = {
        let mut c = lock(&proc.child);
        (c.stdin.take(), c.stdout.take(), c.stderr.take())
    };
    lock(&PROCS).insert(key.into(), proc.clone());
    if CLOSING.load(SeqCst) {
        proc.kill(); // it closed while this one started
        closing();
    }
    std::thread::spawn(move || {
        if let Some(mut s) = stdin {
            let _ = s.write_all(prompt.as_bytes()); // if the program already quit, its own message says why
        }
    });
    let err = std::thread::spawn(move || {
        let mut b = vec![];
        if let Some(mut s) = stderr {
            let _ = s.read_to_end(&mut b);
        }
        String::from_utf8_lossy(&b).into_owned()
    });
    let (done, wait) = mpsc::channel::<()>();
    let (p2, limit) = (proc.clone(), Duration::from_secs(60 * db::pref_n("run_minutes").max(1) as u64));
    std::thread::spawn(move || {
        let (start, mut ended) = (std::time::Instant::now(), 0);
        while wait.recv_timeout(Duration::from_secs(1)) == Err(mpsc::RecvTimeoutError::Timeout) {
            // it ended by itself, but something it left running holds its output open: that would keep us waiting
            ended += i32::from(matches!(lock(&p2.child).try_wait(), Ok(Some(_))));
            if ended > 3 || start.elapsed() >= limit {
                p2.kill();
                break;
            }
        }
    });
    let mut r = BufReader::new(stdout.expect("piped"));
    let mut buf = vec![];
    while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
        line(&String::from_utf8_lossy(&buf));
        buf.clear();
    }
    let code = loop {
        // the lock is let go between looks, so Stop still works
        match lock(&proc.child).try_wait() {
            Ok(Some(s)) => break s.code().unwrap_or(-1),
            Err(_) => break -1,
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    drop(done);
    lock(&PROCS).remove(key);
    // a grandchild that still holds the pipe must not block us
    let t = std::time::Instant::now();
    while !err.is_finished() && t.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok((code, if err.is_finished() { err.join().unwrap_or_default() } else { String::new() }))
}

/// Removes the run from the "running now" list, also when something panics.
struct Listed(String);
impl Drop for Listed {
    fn drop(&mut self) {
        lock(&INFO).remove(&self.0);
        lock(&PROCS).remove(&self.0);
    }
}

fn listed(key: &str, model: &str) -> Listed {
    let key = if key.is_empty() { format!("run-{}", short_id()) } else { key.to_string() };
    lock(&INFO).insert(key.clone(), Info { since: now(), model: model.into(), ..Default::default() });
    Listed(key)
}

fn update(key: &str, f: impl FnOnce(&mut Info)) {
    if let Some(i) = lock(&INFO).get_mut(key) {
        f(i);
    }
}

pub fn run(r: Run) -> Out {
    #[cfg(test)]
    {
        let f = lock(&FAKE).clone();
        let _l = listed(&r.key, "");
        f.map_or_else(|| Out { error: "no fake AI set".into(), ..Default::default() }, |f| f(&r))
    }
    #[cfg(not(test))]
    run_real(r)
}

#[cfg_attr(test, allow(dead_code))]
fn run_real(mut r: Run) -> Out {
    let team = ai::team_of(&r.cwd);
    let acct = team.as_ref().map_or_else(ai::default, ai::for_team);
    if let Some(a) = acct.as_ref().filter(|a| a.s("kind") != "claude") {
        return run_other(a, team.as_ref(), r);
    }
    let pick = [r.model.as_str(), team.as_ref().map_or("", |t| t.s("ai_model")), acct.as_ref().map_or("", |a| a.s("model"))];
    let model = pick.into_iter().find(|m| !m.is_empty()).unwrap_or("").to_string();
    let mode = if r.plan {
        "plan"
    } else if r.mode.is_empty() {
        "default"
    } else {
        r.mode
    };
    let mut c = cmd(which("claude").unwrap_or_else(|| "claude".into()));
    c.args(["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--permission-mode", mode]);
    if !r.agent.is_empty() && r.agent != "lead" {
        c.args(["--agent", &r.agent]); // the lead is the main session (CLAUDE.md), not an agent file
    }
    if !model.is_empty() {
        c.args(["--model", &model]);
    }
    if !r.resume.is_empty() {
        c.args(["--resume", &r.resume]);
    }
    for p in &r.plugins {
        c.arg("--plugin-dir").arg(p);
    }
    let pics = images::found(&r.prompt); // pictures you attached: every run that mentions one may open it
    if !pics.is_empty() {
        r.prompt += "\n\nLines like [Image: path] are pictures the user attached. Open the ones that matter here with the Read tool before you answer.";
        r.dirs.extend(pics.iter().filter_map(|p| p.parent()).map(|p| p.to_string_lossy().into_owned()));
    }
    let mut had = HashSet::new();
    for d in r.dirs.iter().filter(|d| !d.is_empty() && had.insert(d.to_string())) {
        c.args(["--add-dir", d]);
    }
    if !r.append.is_empty() {
        c.args(["--append-system-prompt", &r.append]);
    }
    if let Some(t) = r.only {
        c.args(["--tools", &t.join(","), "--strict-mcp-config"]);
    }
    if r.chrome {
        c.arg("--chrome");
        r.allowed.push("mcp__claude-in-chrome".into()); // the team turned Chrome on in Settings: no prompt per click
    }
    for rule in &r.allowed {
        c.args(["--allowedTools", rule]); // one flag per rule: in a list, a long one is taken for a prompt
    }
    for rule in &r.deny {
        c.args(["--disallowedTools", rule]);
    }
    let mut out = Out { account: acct.as_ref().map_or(0, |a| a.id()), ..Default::default() };
    if trust::needs_trust(&r.cwd) && !trust::trusted(&r.cwd, &ai::claude_config(acct.as_ref())) {
        out.untrusted = r.cwd.clone(); // don't spend tokens on a run that can't work
        out.error = UNTRUSTED.into();
        return out;
    }
    // so agents can run "skillspector scan" (the rule in the team's CLAUDE.md)
    let mut path: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    path.push(scan::bin_dir());
    if let Ok(p) = std::env::join_paths(path) {
        c.env("PATH", p);
    }
    c.envs(ai::env(acct.as_ref())).current_dir(&r.cwd);
    let me = listed(&r.key, &model);
    let mut s = Stream { out, ..Default::default() };
    let say = |t: &str| {
        if let Some(f) = &r.on_text {
            f(t)
        }
    };
    let res = drive(c, &me.0, r.prompt, |l| {
        s.line(l, &say);
        update(&me.0, |i| {
            (i.tokens, i.ctx) = (s.tokens, s.ctx);
            if !s.out.model.is_empty() {
                i.model = s.out.model.clone();
            }
        });
    });
    let mut out = s.out;
    match res {
        Err(e) => out.error = format!("Could not start Claude Code: {e}"),
        Ok((code, err)) => {
            if out.error.contains("has not been trusted") {
                out.untrusted = r.cwd.clone(); // in case Claude Code's own rule differs from ours
                out.error = UNTRUSTED.into();
            }
            if code != 0 && out.text.is_empty() && out.error.is_empty() {
                out.error = if err.trim().is_empty() { format!("exit code {code}") } else { tail(err.trim(), 800).into() };
            }
        }
    }
    if !s.ended {
        out.tokens = s.tokens; // stopped halfway: what it used still counts
    }
    out
}

/// Other AI tools don't read CLAUDE.md or .claude/agents: the team's and the agent's instructions go in the prompt.
fn brief(cwd: &str, agent: &str) -> String {
    let mut parts = vec![];
    let md = text_of(Path::new(cwd).join("CLAUDE.md"));
    if !md.is_empty() {
        parts.push(format!("Team instructions:\n{}", head(&md, 8000)));
    }
    if !agent.is_empty() && agent != "lead" {
        let f = Path::new(cwd).join(".claude").join("agents").join(format!("{agent}.md"));
        if f.exists() {
            let (_, body) = crate::team::frontmatter(&f);
            parts.push(format!("You are the teammate '{agent}'. Your role and rules:\n{}", head(body.trim(), 8000)));
        }
    }
    if parts.is_empty() { String::new() } else { parts.join("\n\n") + "\n\n---\n\n" }
}

/// One turn with Codex, Antigravity, Gemini CLI, OpenCode (Grok, DeepSeek, Mistral, Qwen, local models...) or your own command.
/// No permission prompts (each tool has its own sandbox: read-only for plan mode). Token counts are the tool's own or
/// estimated.
fn run_other(a: &Row, team: Option<&Row>, r: Run) -> Out {
    let kind = a.s("kind").to_string();
    let claude_name = ai::models("claude").iter().any(|(k, _)| *k == r.model);
    let pick = [if claude_name { "" } else { r.model.as_str() }, team.map_or("", |t| t.s("ai_model")), a.s("model")];
    let model = pick.into_iter().find(|m| !m.is_empty()).unwrap_or("").to_string();
    let dirs: Vec<String> = r.dirs.iter().filter(|d| !d.is_empty()).cloned().collect();
    let work = dirs.first().cloned().unwrap_or_else(|| r.cwd.clone());
    let mut out = Out { model: format!("{kind}:{}", if model.is_empty() { "default" } else { &model }), account: a.id(), ..Default::default() };
    if !ai::installed(&kind, Some(a)) {
        out.error = if kind == "custom" {
            format!("The command of '{}' wasn't found on this PC: {}", a.s("name"), head(a.s("cmd"), 200))
        } else {
            format!("{} isn't installed. Install it once with: {}", ai::kind_name(&kind), ai::install_hint(&kind))
        };
        return out;
    }
    let mut text = brief(&r.cwd, &r.agent) + &r.prompt;
    let plain = kind == "opencode" || kind == "custom";
    if r.plan && (plain || kind == "agy") {
        // no read-only switch known for these (Antigravity's plan mode is an instruction, not a lock): say it plainly
        text = format!("PLAN ONLY: read and think, but do not create, change or delete any file.\n\n{text}");
    }
    let mut pfile = None;
    let mut c = match kind.as_str() {
        "codex" => {
            let mut c = cmd(which("codex").unwrap_or_default());
            c.args(["exec", "--json", "--skip-git-repo-check", "-C", &work, "-s", if r.plan { "read-only" } else { "workspace-write" }]);
            for d in dirs.iter().skip(1) {
                c.args(["--add-dir", d]);
            }
            if !model.is_empty() {
                c.args(["-m", &model]);
            }
            c.arg("-");
            c
        }
        "agy" => {
            let mut c = cmd(which("agy").unwrap_or_default());
            // its own server, so Stop really stops it; commands only in its sandbox, whatever the user's own settings say
            c.args(["--no-server", "--input-format", "stream-json", "--output-format", "stream-json"]);
            c.args(["--mode", if r.plan { "plan" } else { "accept-edits" }, "--settings"]);
            c.arg(json!({"toolPermission": if r.plan { "request-review" } else { "proceed-in-sandbox" }}).to_string());
            for d in dirs.iter().skip(1) {
                c.args(["--add-dir", d]);
            }
            if !model.is_empty() {
                c.args(["--model", &model]);
            }
            text = json!({"event": "user", "message": {"content": text}}).to_string() + "\n";
            c
        }
        "gemini" => {
            let mut c = cmd(which("gemini").unwrap_or_default());
            c.args(["-p", "Follow the instructions below.", "--output-format", "json", "--approval-mode", if r.plan { "plan" } else { "auto_edit" }]);
            if dirs.len() > 1 {
                c.args(["--include-directories", &dirs[1..].join(",")]);
            }
            if !model.is_empty() {
                c.args(["-m", &model]);
            }
            c
        }
        "opencode" => {
            let mut c = cmd(which("opencode").unwrap_or_default());
            c.arg("run");
            if !model.is_empty() {
                c.args(["--model", &model]);
            }
            // the prompt is an argument here, and Windows command lines are short
            if text.len() > 6000 {
                let f = Path::new(&work).join(format!(".studio-prompt-{}.md", short_id()));
                if let Err(e) = write(&f, &text) {
                    out.error = e;
                    return out;
                }
                c.arg(format!("Read the file {} in this folder: it holds your full instructions. Follow them, then reply.", name_of(&f)));
                pfile = Some(f);
            } else {
                c.arg(&text);
            }
            text = String::new();
            c
        }
        _ => {
            // your own command: prompt on stdin, answer on stdout; {model} is filled in if it has one
            let w = words(&a.s("cmd").replace("{model}", &model), !cfg!(windows));
            let mut c = cmd(which(&w[0]).unwrap_or_else(|| w[0].clone().into()));
            c.args(&w[1..]);
            c
        }
    };
    c.current_dir(&work).envs(ai::env(Some(a)));
    let me = listed(&r.key, &out.model);
    let say = |t: &str| {
        if let Some(f) = &r.on_text {
            f(t)
        }
    };
    let mut raw = String::new();
    let res = drive(c, &me.0, text, |l| {
        raw.push_str(l);
        update(&me.0, |i| i.tokens = raw.len() as i64 / 4);
        if plain && !l.trim().is_empty() {
            say(head(l.trim(), 300));
        }
        if kind == "codex" {
            codex_line(l, &mut out, &say);
        }
        if kind == "agy" {
            agy_line(l, &mut out, &say);
        }
    });
    if let Some(f) = pfile {
        let _ = std::fs::remove_file(f);
    }
    let (code, err) = match res {
        Ok(x) => x,
        Err(e) => {
            out.error = format!("Could not start {}: {e}", ai::kind_name(&kind));
            return out;
        }
    };
    if kind == "agy" && code == 0 && !err.trim().is_empty() {
        say(&format!("Antigravity: {}", tail(err.trim(), 500))); // it names here what it wasn't allowed to do
    }
    if kind == "gemini" {
        let d: Value =
            raw.find('{').zip(raw.rfind('}')).filter(|(i, j)| i < j).and_then(|(i, j)| serde_json::from_str(&raw[i..=j]).ok()).unwrap_or(Value::Null);
        out.text = d["response"].as_str().unwrap_or("").into();
        if !d["error"].is_null() {
            out.error = d["error"]["message"].as_str().or(d["error"].as_str()).unwrap_or("Gemini error").into();
        }
        for m in d["stats"]["models"].as_object().into_iter().flat_map(|m| m.values()) {
            let t = &m["tokens"];
            out.tokens += t["total"].as_i64().unwrap_or(t["prompt"].as_i64().unwrap_or(0) + t["candidates"].as_i64().unwrap_or(0));
        }
        if !out.text.is_empty() {
            say(head(out.text.trim(), 2000));
        }
    }
    if plain {
        out.text = raw.trim().into();
    }
    if code != 0 && out.error.is_empty() {
        let e = [err.trim(), raw.trim()].into_iter().find(|s| !s.is_empty()).map_or(format!("exit code {code}"), |s| tail(s, 800).into());
        out.error = e;
    }
    if kind == "agy" && out.text.is_empty() && out.error.is_empty() {
        out.error = "Antigravity ended without an answer.".into();
    }
    if out.tokens == 0 {
        out.tokens = (r.prompt.len() + raw.len()) as i64 / 4; // no count from the tool: about 4 characters a token
    }
    out
}

fn agy_line(l: &str, out: &mut Out, say: &dyn Fn(&str)) {
    let Ok(ev) = serde_json::from_str::<Value>(l) else { return };
    let n = |u: &Value, k: &str| u[k].as_i64().unwrap_or(0);
    let (step, end) = (&ev["step_update"], &ev["result"]);
    if step["state"] == "DONE" {
        out.tokens += n(&step["usage"], "total_tokens"); // counts even if it is stopped halfway
        out.cached += n(&step["usage"], "cache_read_tokens");
    }
    if step["step_type"] == "agent_response" {
        out.text += step["text_delta"].as_str().unwrap_or("");
        if step["state"] == "DONE" {
            let t = std::mem::take(&mut out.text);
            if !t.trim().is_empty() {
                say(t.trim());
            }
        }
    } else if step["step_type"] == "tool" && step["state"] == "DONE" {
        let p = &step["tool_info"]["parameters"];
        let what = p["CommandLine"].as_str().map_or_else(|| if p.is_null() { String::new() } else { p.to_string() }, str::to_string);
        say(&format!("→ {} {}", step["tool_name"].as_str().unwrap_or("tool"), head(&what, 150)));
    }
    if end.is_object() {
        out.text = end["response"].as_str().unwrap_or("").trim().into();
        (out.tokens, out.cached) = (n(&end["usage"], "total_tokens"), n(&end["usage"], "cache_read_tokens"));
        if end["status"] != "SUCCESS" {
            let why = end["error"].as_str().filter(|e| !e.is_empty()).or(end["status"].as_str()).unwrap_or("no reason given");
            out.error = format!("Antigravity: {why}");
        }
    }
}

fn codex_line(l: &str, out: &mut Out, say: &dyn Fn(&str)) {
    let Ok(ev) = serde_json::from_str::<Value>(l) else { return };
    let item = &ev["item"];
    match ev["type"].as_str().unwrap_or("") {
        "item.completed" if item["type"] == "agent_message" => {
            if let Some(t) = item["text"].as_str().filter(|t| !t.is_empty()) {
                out.text = t.into();
                say(t.trim());
            }
        }
        "item.started" if item["command"].is_string() => say(&format!("→ {}", head(item["command"].as_str().unwrap_or(""), 150))),
        "turn.completed" => {
            let n = |k: &str| ev["usage"][k].as_i64().unwrap_or(0);
            out.tokens += n("input_tokens") - n("cached_input_tokens") + n("output_tokens");
            out.cached += n("cached_input_tokens");
        }
        "turn.failed" | "error" => {
            let e = &ev["error"];
            out.error = e["message"].as_str().or(e.as_str()).or(ev["message"].as_str()).unwrap_or(head(l, 300)).into();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream() {
        let said = Mutex::new(vec![]);
        let say = |t: &str| lock(&said).push(t.to_string());
        let mut s = Stream::default();
        for l in [
            r#"{"type":"system","subtype":"init","model":"m1"}"#,
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":90}}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"text":"12345678"}}}"#,
            "not json",
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":" hi "},{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}"#,
        ] {
            s.line(l, &say);
        }
        assert_eq!((s.tokens, s.ctx, s.ended, s.out.model.as_str()), (12, 100, false, "m1"));
        s.line(r#"{"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":30}}}"#, &say);
        assert_eq!(s.tokens, 30);
        s.line(r#"{"type":"result","result":"ok","usage":{"input_tokens":5,"output_tokens":6},"session_id":"s","total_cost_usd":0.5,"modelUsage":{"a":{},"b":{}}}"#, &say);
        assert_eq!((s.out.tokens, s.out.text.as_str(), s.out.model.as_str(), s.ended), (11, "ok", "a, b", true));
        assert_eq!(*lock(&said), ["hi", "→ Bash ls"]);
    }

    #[test]
    fn antigravity() {
        let said = Mutex::new(vec![]);
        let say = |t: &str| lock(&said).push(t.to_string());
        let mut out = Out::default();
        for l in [
            r#"{"event":"init","init":{"permission_mode":"request-review"}}"#,
            r#"{"event":"step_update","step_update":{"state":"ACTIVE","step_type":"agent_response","text_delta":"I will "}}"#,
            r#"{"event":"step_update","step_update":{"state":"DONE","step_type":"agent_response","text_delta":"look.\n","usage":{"cache_read_tokens":5,"total_tokens":100}}}"#,
            r#"{"event":"step_update","step_update":{"state":"DONE","step_type":"tool","tool_name":"run_command","tool_info":{"parameters":{"CommandLine":"echo hi"}}}}"#,
            "not json",
        ] {
            agy_line(l, &mut out, &say);
        }
        assert_eq!((out.tokens, out.cached, out.text.as_str()), (100, 5, ""));
        assert_eq!(*lock(&said), ["I will look.", "→ run_command echo hi"]);
        agy_line(r#"{"event":"result","result":{"status":"SUCCESS","response":"done\n","usage":{"cache_read_tokens":9,"total_tokens":120}}}"#, &mut out, &say);
        assert_eq!((out.tokens, out.cached, out.text.as_str(), out.error.as_str()), (120, 9, "done", ""));
        agy_line(r#"{"event":"result","result":{"status":"ERROR","response":"","error":"quota exceeded"}}"#, &mut out, &say);
        assert!(out.error == "Antigravity: quota exceeded" && ai::is_limit(&out.error));
    }

    #[test]
    fn rules() {
        let cwd = db::DATA_DIR.to_string_lossy().into_owned();
        assert_eq!(allow_rule(&json!({"tool_name":"Bash","tool_input":{"command":"idf.py build"}}), &cwd), "Bash(idf.py build)");
        assert_eq!(allow_rule(&json!({"tool_name":"Write","tool_input":{"file_path":"src/a.c"}}), &cwd), "Edit(src/a.c)");
        assert!(allow_rule(&json!({"tool_name":"Edit","tool_input":{"file_path":"../../b.c"}}), &cwd).starts_with("Edit(//"));
        assert_eq!(allow_rule(&json!({"tool_name":"PowerShell","tool_input":{"command":"Get-Date"}}), &cwd), "PowerShell(Get-Date)");
        let web = |u: &str| allow_rule(&json!({"tool_name":"WebFetch","tool_input":{"url":u}}), &cwd);
        assert_eq!((web("https://a.dev:8/x").as_str(), web("https://a.dev@evil.com/x").as_str()), ("WebFetch(domain:a.dev)", "WebFetch"));
        assert!(whole_tool("WebFetch") && whole_tool("mcp__jira__edit") && !whole_tool("Bash(ls)") && !whole_tool("WebSearch") && !whole_tool("trust:C:/x"));
    }

    /// The program itself waits for one it started, like codex.cmd does: Stop must end both, at once.
    #[test]
    fn stop_ends_everything_it_started() {
        let mut c = if cfg!(windows) { cmd("cmd") } else { cmd("sh") };
        c.args(if cfg!(windows) { ["/c", "ping -n 30 127.0.0.1 & echo end"] } else { ["-c", "sleep 30; echo end"] });
        let t = std::time::Instant::now();
        let run = std::thread::spawn(move || drive(c, "t-tree", String::new(), |_| {}));
        while !lock(&PROCS).contains_key("t-tree") {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_secs(1));
        assert!(stop("t-tree"));
        // the output pipe closes only when the last program that holds it has ended
        assert!(run.join().unwrap().is_ok() && t.elapsed() < Duration::from_secs(15), "{:?}", t.elapsed());
    }

    #[test]
    fn drives_a_program() {
        let mut c = if cfg!(windows) { cmd("cmd") } else { cmd("sh") };
        c.args(if cfg!(windows) { ["/c", "echo hello& echo bad 1>&2& exit 3"] } else { ["-c", "echo hello; echo bad >&2; exit 3"] });
        let mut got = String::new();
        let (code, err) = drive(c, "t-drive", "x".into(), |l| got += l).unwrap();
        assert_eq!((code, got.trim(), err.trim()), (3, "hello", "bad"));
        let (t, mut got) = (std::time::Instant::now(), String::new());
        let (code, _) = drive(crate::util::tests::leaves_one_running(25), "t-left", String::new(), |l| got += l).unwrap();
        assert!(code == 0 && got.contains("hi") && t.elapsed().as_secs() < 15, "{code} {got}");
        assert!(drive(cmd("no-such-program-x"), "t", String::new(), |_| {}).is_err() && !stop("t-drive"));
    }
}
