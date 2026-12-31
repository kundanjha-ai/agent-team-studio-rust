//! Git projects on this PC: clone one, see and switch its branches, get newer commits, and give every request its own
//! branch copy. Uses the sign-in Git already has. Never merges or pushes by itself, never takes a password.
use crate::db::{self, Row, q, set_task};
use crate::{jira, util::*};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, mpsc};

const MINUTES: u64 = 60;
const OWN: [&str; 3] = [".claude", ".mcp.json", "CLAUDE.md"]; // files Claude Code may follow

fn aws(region: &str, name: &str) -> Res<String> {
    if !re(r"^[a-z]{2}(-[a-z]+)+-\d$").is_match(region) {
        return Err("That AWS link has no region in it. In AWS CodeCommit open the project and press Clone URL, Clone HTTPS.".into());
    }
    if !re(r"^[\w.-]{1,100}$").is_match(name) {
        return Err("That AWS page is not one project. Open the project in AWS CodeCommit and copy the link again.".into());
    }
    Ok(format!("https://git-codecommit.{region}.amazonaws.com/v1/repos/{name}"))
}

/// ("aws" | "github" | "", what the user should know about signing in).
pub fn host_of(url: &str) -> (&'static str, &'static str) {
    if url.contains("://git-codecommit.") {
        return (
            "aws",
            "AWS CodeCommit. If Git asks you to sign in, use your CodeCommit Git credentials, not your AWS console password. Get them in \
             AWS: IAM, Users, your user, Security credentials, HTTPS Git credentials for AWS CodeCommit.",
        );
    }
    if re(r"[/@]github\.com[/:]").is_match(url) {
        return ("github", "GitHub. If Git asks you to sign in, use your GitHub account in the window that opens.");
    }
    ("", "If Git asks you to sign in, use your account for this server.")
}

fn param(query: &str, key: &str) -> Option<String> {
    pairs(query).into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// (clean address, branch in the link or ""), or what to fix.
pub fn read_link(link: &str) -> Res<(String, String)> {
    let link = re(r"^git\s+clone\s+").replace(link.trim(), "").into_owned();
    let link = link.trim_matches(['"', '\'', ' ']);
    if let Some(c) = re(r"^[\w.-]+@[\w.-]+:([\w./~-]+)$").captures(link)
        && !c[1].starts_with('-')
    {
        return Ok((link.into(), String::new())); // git@github.com:owner/project.git
    }
    if let Some(c) = re(r"^codecommit(?:::([\w-]+))?://(?:[^@/]+@)?([^/]+)$").captures(link) {
        return Ok((aws(c.get(1).map_or("", |m| m.as_str()), &c[2])?, String::new())); // git-remote-codecommit's own kind of link
    }
    let bad = "Paste a link that starts with https:// or git@, e.g. https://github.com/owner/project.git";
    let c = re(r"^([A-Za-z][\w+.-]*)://([^/?#]*)([^?#]*)(?:\?([^#]*))?(?:#.*)?$").captures(link).ok_or(bad)?;
    let (scheme, auth, path, query) = (c[1].to_lowercase(), &c[2], &c[3], c.get(4).map_or("", |m| m.as_str()));
    let (login, host) = auth.rsplit_once('@').unwrap_or(("", auth));
    if login.contains(':') {
        return Err("That link has a password or token in it. Remove it: Git uses the sign-in saved on this PC.".into());
    }
    let (host, port) = host.rsplit_once(':').map_or((host, String::new()), |(h, p)| (h, format!(":{p}")));
    let host = host.to_lowercase();
    if !port.is_empty() && port[1..].parse::<u16>().is_err() {
        return Err("That isn't a Git link.".into());
    }
    if !["https", "ssh"].contains(&scheme.as_str()) || !re(r"^[a-z0-9][a-z0-9._-]*$").is_match(&host) || re(r"[\s\x00-\x1f]").is_match(link) {
        return Err(bad.into());
    }
    if host == "signin.aws.amazon.com" || host.ends_with(".signin.aws.amazon.com") {
        // signed out: the project's page is inside
        let to = param(query, "redirect_uri").unwrap_or_default();
        if !re(r"^https://([\w-]+\.)?console\.aws\.amazon\.com/").is_match(&to) {
            return Err("That is the AWS sign-in page. Sign in, open the project in CodeCommit, then copy its link.".into());
        }
        return read_link(&to);
    }
    if host == "console.aws.amazon.com" || host.ends_with(".console.aws.amazon.com") {
        let name = cap(r"^/codesuite/codecommit/repositories/([^/]+)", path, 1).map(|n| unquote(&n)).unwrap_or_default();
        let branch = cap(r"/browse/refs/heads/(.+?)(?:/--/|/?$)", path, 1).map(|b| unquote(&b)).unwrap_or_default();
        let region = param(query, "region").unwrap_or_else(|| host.split('.').next().unwrap_or("").into());
        return Ok((aws(&region, &name)?, branch));
    }
    let (mut path, mut branch) = (path.trim_end_matches('/').to_string(), String::new());
    if let Some(c) = re(r"^(/.+?)/(?:-/)?(?:tree|blob|src/branch)/(.+)$").captures(&path.clone()) {
        (path, branch) = (c[1].into(), c[2].into()); // a page of the project, not the project itself
    } else if host == "github.com" {
        path = path.split('/').take(3).collect::<Vec<_>>().join("/");
    }
    if (path.matches('/').count() < 2 && host == "github.com") || path.len() < 2 {
        return Err("That link has no project in it. It should look like https://github.com/owner/project".into());
    }
    let user = if scheme == "ssh" && !login.is_empty() { format!("{login}@") } else { String::new() }; // a name in an https link can be a token: left out
    Ok((format!("{scheme}://{user}{host}{port}{path}"), branch))
}

pub fn project_name(url: &str) -> String {
    let u = url.trim_end_matches('/');
    let n = u.rsplit(['/', ':']).next().unwrap_or("");
    n.strip_suffix(".git").unwrap_or(n).into()
}

pub fn target(url: &str, into: &str) -> Res<PathBuf> {
    let into = PathBuf::from(into.trim().trim_matches('"'));
    if !into.is_absolute() {
        return Err("Choose the folder to put the project in, with its full path, e.g. E:\\projects".into());
    }
    let name = project_name(url);
    if name.trim_matches('.').is_empty() || re(r#"[\\/:*?"<>|]"#).is_match(&name) {
        return Err("That link has no project name in it.".into()); // it becomes a folder name: never a way out of `into`
    }
    let to = into.join(name);
    if to.exists() {
        return Err(format!("{} already exists. Use Browse to pick it, or choose another folder here.", to.display()));
    }
    Ok(to)
}

fn why(text: &str, url: &str) -> String {
    let low = text.to_lowercase();
    let has = |v: &[&str]| v.iter().any(|x| low.contains(x));
    if has(&[
        "authentication failed",
        "could not read username",
        "repository not found",
        "permission denied (publickey",
        "terminal prompts disabled",
        "access denied",
        "403",
    ]) {
        let base = "Git could not open this project. Check the link, and that your account may read it.";
        let (h, tip) = host_of(url);
        return if h.is_empty() { base.into() } else { format!("{base} This is {tip}") };
    }
    if has(&["host key verification failed"]) {
        return "This PC has not connected to that server before. Use the https:// link, or connect once in a terminal.".into();
    }
    if has(&["remote branch"]) && has(&["not found"]) {
        return "That branch does not exist. Paste the project's main link and leave the branch empty to get the main one.".into();
    }
    if has(&["could not resolve host", "unable to access"]) {
        return "Could not reach the server. Check your internet connection or VPN.".into();
    }
    head(text.lines().rfind(|l| l.starts_with("fatal:") || l.starts_with("error:")).unwrap_or("Git could not clone this project."), 300).into()
}

/// A Git command in progress: what it is doing now, and a way to stop it.
#[derive(Default)]
pub struct Job {
    pub text: Mutex<String>,
    pub stopped: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl Job {
    fn say(&self, s: impl Into<String>) {
        *lock(&self.text) = s.into();
    }
    pub fn stop(&self) {
        self.stopped.store(true, SeqCst);
        if let Some(c) = lock(&self.child).as_mut() {
            if cfg!(windows) {
                let _ = cmd("taskkill").args(["/F", "/T", "/PID", &c.id().to_string()]).output(); // git's own helpers too
            }
            let _ = c.kill();
        }
    }
}

/// Runs git and keeps the job's text up to date. Returns (ok, its messages).
fn git_job(args: &[&str], job: &Job, label: &str) -> (bool, String) {
    let mut c = cmd("git");
    // no hidden question in a window nobody sees
    c.args(["-c", "core.longpaths=true", "-c", "protocol.ext.allow=never"]).args(args).env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    let mut child = match c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return (false, format!("fatal: {e}")),
    };
    let mut err = child.stderr.take().expect("piped");
    *lock(&job.child) = Some(child);
    if job.stopped.load(SeqCst) {
        job.stop();
    }
    std::thread::scope(|s| {
        let (done, wait) = mpsc::channel::<()>();
        s.spawn(move || {
            if wait.recv_timeout(std::time::Duration::from_secs(MINUTES * 60)) == Err(mpsc::RecvTimeoutError::Timeout) {
                job.stop();
            }
        });
        let (mut out, mut line, mut buf) = (vec![], vec![], [0u8; 4096]);
        while let Ok(n) = err.read(&mut buf)
            && n > 0
        {
            for b in &buf[..n] {
                if !b"\r\n".contains(b) {
                    line.push(*b);
                    continue;
                }
                let l = String::from_utf8_lossy(&line).trim().to_string();
                line.clear();
                if let Some(c) = re(r"^(?:remote: )?([A-Z][\w ]+):\s+(\d+)%").captures(&l) {
                    job.say(format!("{label}: {} {}%", c[1].to_lowercase(), &c[2]));
                } else if !l.is_empty() {
                    out.push(l);
                }
            }
        }
        out.push(String::from_utf8_lossy(&line).trim().to_string());
        drop(done);
        let child = lock(&job.child).take();
        let ok = child.and_then(|mut c| c.wait().ok()).is_some_and(|s| s.success());
        let from = out.len().saturating_sub(50);
        (ok, out[from..].join("\n").trim().to_string())
    })
}

fn git(args: &[&str]) -> (bool, String) {
    git_job(args, &Job::default(), "")
}

fn txt(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Returns (folder, notes for the user). A failed or stopped copy leaves nothing behind.
pub fn clone(link: &str, into: &str, branch: &str, job: &Job) -> Res<(PathBuf, Vec<String>)> {
    let (url, in_link) = read_link(link)?;
    let branch = if branch.trim().is_empty() { in_link } else { branch.trim().to_string() };
    if branch.starts_with('-') || re(r"\s").is_match(&branch) {
        return Err("That is not a branch name.".into());
    }
    let to = target(&url, into)?;
    if which("git").is_none() {
        return Err("Git is not installed on this PC. Install it (git-scm.com, on a Mac: xcode-select --install, on Linux: your package manager), then start the Studio again.".into());
    }
    std::fs::create_dir_all(to.parent().unwrap_or(&to)).map_err(|e| e.to_string())?;
    job.say("Connecting… If a Git sign-in window opened, sign in there. It also opens when the link is wrong.");
    let (dst, stopped) = (txt(&to), || job.stopped.load(SeqCst));
    let mut args = vec!["clone", "--progress"];
    if !branch.is_empty() {
        args.extend(["--branch", &branch]);
    }
    args.extend(["--", &url, &dst]);
    let (ok, out) = git_job(&args, job, "Downloading");
    if ok && !stopped() {
        let mut notes = vec![];
        if to.join(".gitmodules").is_file() {
            job.say("Downloading the project's submodules…");
            let sub = git_job(&["-C", &dst, "submodule", "update", "--init", "--recursive", "--progress"], job, "Submodules").0;
            if !sub && !stopped() {
                notes.push("Some submodules could not be downloaded, so the project may not build yet.".into());
            }
        }
        if !stopped() {
            let own: Vec<&str> = OWN.into_iter().filter(|n| to.join(n).exists()).collect();
            if !own.is_empty() {
                notes.push(format!(
                    "This project has its own Claude files ({}). They are not scanned: look at them before your team works here.",
                    own.join(", ")
                ));
            }
            return Ok((to, notes));
        }
    }
    remove_dir(&to);
    Err(if stopped() { "Stopped. Nothing was kept.".into() } else { why(&out, &url) })
}

// ---------- a project that is already on this PC ----------

/// What a git command prints, or None if it fails. Read only.
fn ask(folder: &str, args: &[&str], secs: u64) -> Option<String> {
    let mut c = cmd("git");
    c.args(["-C", folder, "-c", "core.fsmonitor=false"]).args(args);
    c.env("GIT_OPTIONAL_LOCKS", "0").env("LC_ALL", "C").env("GIT_TERMINAL_PROMPT", "0");
    capture(c, secs).ok().filter(|d| d.code == 0).map(|d| d.out.trim_matches('\n').to_string())
}

fn see(folder: &str, args: &[&str]) -> Option<String> {
    ask(folder, args, 30)
}

fn say(folder: &str, args: &[&str]) -> String {
    see(folder, args).unwrap_or_default()
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub top: String,
    pub current: String,
    pub branches: Vec<String>,     // newest first
    pub last: Option<[String; 3]>, // who, when, what
    pub changed: usize,
    pub url: String,
    pub behind: i64,
    pub ahead: i64,
}

/// The server's address without a sign-in in it.
fn origin(folder: &str) -> String {
    re(r"//[^/@]*@").replace(&say(folder, &["remote", "get-url", "origin"]), "//").into_owned()
}

/// None if it isn't a Git project.
pub fn state(folder: &str) -> Option<State> {
    let f = folder.trim().trim_matches('"');
    if f.is_empty() || !Path::new(f).is_dir() || which("git").is_none() {
        return None;
    }
    let top = see(f, &["rev-parse", "--show-toplevel"]).filter(|t| !t.is_empty())?;
    // independent questions, asked at the same time
    let (refs, last, current, changed, url, behind, ahead) = std::thread::scope(|s| {
        let a = |args: &'static [&'static str]| s.spawn(move || say(f, args));
        let v = [
            a(&["for-each-ref", "--sort=-committerdate", "--format=%(refname)", "refs/heads", "refs/remotes/origin"]),
            a(&["log", "-1", "--format=%an%x1f%ar%x1f%s"]),
            a(&["branch", "--show-current"]),
            a(&["status", "--porcelain", "--untracked-files=no"]),
            a(&["rev-list", "--count", "HEAD..@{u}"]),
            a(&["rev-list", "--count", "@{u}..HEAD"]),
        ];
        let url = origin(f);
        let [r, l, c, st, b, h] = v.map(|t| t.join().unwrap_or_default());
        (r, l, c, st, url, b, h)
    });
    let mut branches: Vec<String> = vec![];
    for r in refs.lines().filter(|r| *r != "refs/remotes/origin/HEAD") {
        let n = re(r"^refs/(heads|remotes/origin)/").replace(r, "").into_owned();
        if !branches.contains(&n) {
            branches.push(n);
        }
    }
    let last: Vec<String> = last.split('\x1f').map(str::to_string).collect();
    Some(State {
        top: txt(&PathBuf::from_iter(Path::new(&top).components())),
        current,
        branches,
        last: last.try_into().ok(),
        changed: changed.lines().count(),
        url,
        behind: behind.parse().unwrap_or(0),
        ahead: ahead.parse().unwrap_or(0),
    })
}

/// The project's state, if it may be changed now.
fn ready(folder: &str) -> Res<State> {
    let s = state(folder).ok_or("That folder is not a Git project.")?;
    let top = path_key(&s.top);
    for t in q("SELECT id, title, workdir FROM tasks WHERE status='running' AND workdir!=''", []) {
        let w = path_key(t.s("workdir"));
        if w == top || w.starts_with(&format!("{top}/")) || top.starts_with(&format!("{w}/")) {
            return Err(format!("Task #{} ({}) is working in this folder. Wait until it is done.", t.id(), head(t.s("title"), 60)));
        }
    }
    Ok(s)
}

fn submodules(top: &str) -> &'static str {
    if Path::new(top).join(".gitmodules").is_file() && !git(&["-C", top, "submodule", "update", "--init", "--recursive"]).0 {
        return " Some submodules could not be updated, so the project may not build yet.";
    }
    ""
}

fn has_branch(folder: &str, b: &str) -> bool {
    see(folder, &["show-ref", "--verify", &format!("refs/heads/{b}")]).is_some()
}

/// Check out another branch. Refused while there is work it could mix up.
pub fn switch(folder: &str, branch: &str) -> Res<String> {
    let s = ready(folder)?;
    if !s.branches.iter().any(|b| b == branch) {
        return Err("That branch does not exist here. Press Get latest to see new branches.".into());
    }
    if s.changed > 0 {
        return Err(format!("{} changed file(s) are not committed yet. Commit them first, so they don't end up in the wrong branch.", s.changed));
    }
    let (ok, out) = if has_branch(folder, branch) {
        git(&["-C", &s.top, "switch", branch])
    } else {
        git(&["-C", &s.top, "switch", "-c", branch, "--track", &format!("origin/{branch}")])
    };
    if !ok {
        let over = out.contains("would be overwritten");
        return Err(if over { "Some files in the folder would be overwritten by that branch. Move or commit them first.".into() } else { why(&out, "") });
    }
    Ok(format!("Now on {branch}.{}", submodules(&s.top)))
}

/// Download everyone's new commits and branches, and move this branch forward if that needs no merge. Never pushes.
pub fn latest(folder: &str) -> Res<String> {
    let s = ready(folder)?;
    if s.url.is_empty() {
        return Err("This project has no Git server to get newer code from.".into());
    }
    let (ok, out) = git(&["-C", &s.top, "fetch", "--prune", "origin"]);
    if !ok {
        return Err(why(&out, &s.url));
    }
    let n = state(folder).ok_or("That folder is not a Git project.")?;
    if n.behind == 0 {
        return Ok("You have the latest code.".into());
    }
    if n.ahead > 0 {
        return Err(format!(
            "This branch has {} commit(s) of yours and {} new one(s) from others. Merge them yourself; the Studio never merges.",
            n.ahead, n.behind
        ));
    }
    let (ok, out) = git(&["-C", &s.top, "merge", "--ff-only", "@{u}"]);
    if !ok {
        let over = out.contains("would be overwritten");
        return Err(if over { "New commits change files you have not committed yet. Commit yours first.".into() } else { why(&out, "") });
    }
    Ok(format!("Got {} new commit(s).{}", n.behind, submodules(&s.top)))
}

// ---------- each request works on its own branch, in its own copy of the folder ----------
static WT: Mutex<()> = Mutex::new(());
static LIST: Mutex<()> = Mutex::new(());

pub const MORE: usize = 4; // source folders a request may have besides its main one

/// One source folder of a request: 0 = the main one (its Git state is in the task's own columns), 1.. = tasks.sources.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part(pub i64, pub usize);

impl From<i64> for Part {
    fn from(rid: i64) -> Part {
        Part(rid, 0)
    }
}

const STATE: [&str; 4] = ["branch", "base", "worktree", "pushed_as"];

fn listed(r: &Row) -> Vec<serde_json::Value> {
    serde_json::from_str(r.s("sources")).unwrap_or_default()
}

/// Every source folder of a request.
pub fn parts(rid: i64) -> Vec<Part> {
    db::task(rid).map_or(vec![], |r| (0..=listed(&r).len()).map(|n| Part(rid, n)).collect())
}

/// The request as if this source were its only one: folder, comment and Git state come from the source.
pub fn part(p: Part) -> Option<Row> {
    let mut r = db::task(p.0)?;
    if p.1 > 0 {
        let x = listed(&r).get(p.1 - 1)?.clone();
        let text = |k: &str| x[k].as_str().unwrap_or("").to_string();
        STATE.iter().chain(&["about"]).for_each(|k| r.set(k, text(k)));
        r.set("workdir", text("folder"));
        r.set("ro", i64::from(x["ro"] == true));
    }
    Some(r)
}

fn keep(p: Part, kw: &[(&str, &str)]) {
    if p.1 == 0 {
        return set_task(p.0, kw);
    }
    let _one = lock(&LIST);
    let mut all = listed(&db::get_task(p.0));
    if let Some(x) = all.get_mut(p.1 - 1) {
        kw.iter().for_each(|(k, v)| x[*k] = (*v).into());
        set_task(p.0, &[("sources", &serde_json::Value::from(all).to_string())]);
    }
}

/// You changed a request's list of sources. A folder that stays keeps its branch and copy.
pub fn change_sources(rid: i64, new: &str) -> Res<()> {
    let _one = lock(&LIST);
    let old = listed(&db::get_task(rid));
    let mut all: Vec<serde_json::Value> = serde_json::from_str(new).unwrap_or_default();
    for o in &old {
        match all.iter_mut().find(|x| x["folder"] == o["folder"]) {
            Some(x) => STATE.iter().filter(|k| o[**k].is_string()).for_each(|k| x[*k] = o[*k].clone()),
            None if o["worktree"].as_str().is_some_and(|w| !w.is_empty()) => {
                return Err(format!("{} still has a copy with work in it. Merge or discard it before you remove this source.", text_or(&o["folder"])));
            }
            None => {}
        }
    }
    set_task(rid, &[("sources", &if all.is_empty() { String::new() } else { serde_json::Value::from(all).to_string() })]);
    Ok(())
}

fn text_or(v: &serde_json::Value) -> &str {
    v.as_str().unwrap_or("?")
}

fn top_of(folder: &str) -> Option<PathBuf> {
    see(folder, &["rev-parse", "--show-toplevel"]).map(resolve)
}

/// Another source folder of a task's request, and where agents find it now.
#[derive(Clone, Debug)]
pub struct Source {
    pub n: usize, // its number for the lead: 2..
    pub path: String,
    pub about: String,
    pub branch: String,
    pub ro: bool, // not this task's to change
}

fn is_there(r: &Row) -> bool {
    !r.s("worktree").is_empty() && Path::new(r.s("worktree")).is_dir()
}

/// An earlier source of the request in the same Git project that has its copy already: both use that one.
fn shared(p: Part, r: &Row) -> Option<Row> {
    let top = top_of(r.s("workdir"))?;
    (0..p.1).filter_map(|n| part(Part(p.0, n))).find(|x| is_there(x) && top_of(x.s("workdir")).as_ref() == Some(&top))
}

/// Makes the copies task t's request still needs, before an agent starts. An error means there is no copy: then nothing
/// may run, because it would change your folder itself.
pub fn prepare(t: &Row) -> Res<()> {
    let _one = lock(&WT);
    for p in parts(root(t).id()) {
        let Some(mut r) = part(p) else { continue };
        if p.1 == 0 {
            r.set("workdir", t.s("workdir"));
        }
        if r.s("workdir").is_empty() || r.on("ro") || is_there(&r) || shared(p, &r).is_some() {
            continue;
        }
        make_copy(p, &r)?;
    }
    Ok(())
}

/// The request's other sources. One you may change has its own copy like the main folder (see prepare); a read-only one
/// is read where it is. Two folders of the same Git project share one copy.
pub fn others(t: &Row) -> Vec<Source> {
    let (rid, only) = (root(t).id(), t.i("only"));
    let mut out = vec![];
    for p in parts(rid).into_iter().skip(1) {
        let Some(mut r) = part(p) else { continue };
        let wd = r.s("workdir").to_string();
        if let Some(x) = shared(p, &r) {
            r = x;
        }
        let ro = part(p).is_some_and(|x| x.on("ro")) || (only > 0 && only != p.1 as i64 + 1);
        let about = part(p).map_or(String::new(), |x| x.s("about").into());
        let (path, branch) = if is_there(&r) { (inside(&wd, r.s("worktree")), r.s("branch").to_string()) } else { (wd, String::new()) };
        out.push(Source { n: p.1 + 1, path, about, branch, ro });
    }
    out
}

/// The same folder in the copy: a sub-folder of the project maps to that one there.
fn inside(wd: &str, wt: &str) -> String {
    let full = resolve(wd);
    match top_of(wd).and_then(|t| full.strip_prefix(&t).ok().map(Path::to_path_buf)) {
        Some(rel) if !rel.as_os_str().is_empty() => txt(&Path::new(wt).join(rel)),
        _ => wt.to_string(),
    }
}

/// New files Git doesn't ignore, without CMake/ESP-IDF output: (files, output folders). A `build` folder counts as output
/// only when CMake made it; one with your own sources in it is work like any other.
fn new_files(wt: &str) -> Res<(Vec<String>, Vec<String>)> {
    let all = see(wt, &["ls-files", "--others", "--exclude-standard", "-z"]).ok_or("Could not read the changes in the copy.")?;
    let all: Vec<String> = all.split('\0').filter(|f| !f.is_empty()).map(str::to_string).collect();
    let made = |f: &String| f.strip_suffix("CMakeCache.txt").filter(|d| *d == "build/" || d.ends_with("/build/")).map(str::to_string);
    let out: Vec<String> = all.iter().filter_map(made).collect();
    Ok((all.into_iter().filter(|f| !out.iter().any(|o| f.starts_with(o.as_str()))).collect(), out))
}

/// Files in the copy that are in no commit: removing the copy would lose them.
fn unsaved(wt: &str) -> Res<Vec<String>> {
    let changed = see(wt, &["-c", "core.quotepath=off", "diff", "--name-only", "HEAD"]).ok_or("Could not read the changes in the copy.")?;
    let mut v: Vec<String> = changed.lines().map(str::to_string).collect();
    v.extend(new_files(wt)?.0);
    Ok(v)
}

/// The request a task belongs to: follow its parent (and teammate questions) up to the top.
pub fn root(t: &Row) -> Row {
    let (mut t, mut seen) = (t.clone(), HashSet::new());
    while seen.insert(t.id()) {
        let up = if t.i("parent") != 0 { t.i("parent") } else { t.s("origin").strip_prefix("teammate:").and_then(|x| x.parse().ok()).unwrap_or(0) };
        match db::task(up) {
            Some(n) => t = n,
            None => break,
        }
    }
    t
}

/// Commits keep the person's Git name; only a PC with none set gets a Studio name.
fn who(folder: &str) -> &'static [&'static str] {
    if see(folder, &["config", "user.email"]).is_some_and(|e| !e.is_empty()) {
        &[]
    } else {
        &["-c", "user.name=Agent Team Studio", "-c", "user.email=studio@localhost"]
    }
}

/// (folder agents use for task t, its branch). In a Git project that is the request's own copy on studio/task-<request
/// id> (see prepare); otherwise the task's folder and ''.
pub fn folder(t: &Row) -> (String, String) {
    let (wd, r) = (t.s("workdir").to_string(), root(t));
    if wd.is_empty() || !is_there(&r) || top_of(&wd).is_none() {
        return (wd, String::new());
    }
    (inside(&wd, r.s("worktree")), r.s("branch").into())
}

fn make_copy(p: Part, r: &Row) -> Res<()> {
    let Some(s) = state(r.s("workdir")) else { return Ok(()) }; // not a Git project
    if see(&s.top, &["rev-parse", "--verify", "-q", "HEAD"]).is_none() {
        db::log("This Git project has no commit yet, so there is nothing to copy: the agent works in your folder itself.", r.id());
        return Ok(());
    }
    let (top, old) = (Path::new(&s.top), r.s("branch"));
    if !r.s("worktree").is_empty() {
        git(&["-C", &s.top, "worktree", "remove", "--force", r.s("worktree")]); // its folder is gone: Git may forget it
    }
    // this request's own branch goes on; one left by another task, and its folder, are never taken over
    let names = || (1..).map(|n| if n == 1 { r.id().to_string() } else { format!("{}-{n}", r.id()) });
    let br = if !old.is_empty() && has_branch(&s.top, old) {
        old.to_string()
    } else {
        names().map(|n| format!("studio/task-{n}")).find(|b| !has_branch(&s.top, b)).unwrap_or_default()
    };
    let dir = top.with_file_name(format!("{}.studio", name_of(top)));
    let free = |d: &PathBuf| !d.exists() || std::fs::read_dir(d).is_ok_and(|mut f| f.next().is_none());
    let wt = txt(&names().map(|n| dir.join(n)).find(free).unwrap_or_default());
    let (ok, out) = if has_branch(&s.top, &br) {
        git(&["-C", &s.top, "worktree", "add", &wt, &br])
    } else {
        git(&["-C", &s.top, "worktree", "add", "-b", &br, &wt, "HEAD"])
    };
    if !ok {
        return Err(why(&out, ""));
    }
    submodules(&wt);
    keep(p, &[("branch", &br), ("base", &s.current), ("worktree", &wt)]);
    let more = if s.changed > 0 { " (uncommitted changes there are not in the copy)." } else { "." };
    db::log(&format!("The team works on branch {br}, in its own copy: {wt}. Your folder stays as it is{more}"), r.id());
    Ok(())
}

/// Commit what an agent changed on its request's branch, in each source it may change. Returns a line for the log.
pub fn save(t: &Row, message: &str) -> Option<String> {
    let mut all = parts(root(t).id());
    // another task may be half-way in the other sources: leave those to it
    if let Some(p) = usize::try_from(t.i("only") - 1).ok().and_then(|n| all.get(n)).copied().filter(|p| part(*p).is_some_and(|r| !r.s("worktree").is_empty())) {
        all = vec![p];
    }
    let many = all.len() > 1;
    let said: Vec<String> = all.into_iter().filter_map(|p| save_part(p, message).map(|s| if many { format!("{}: {s}", label(p)) } else { s })).collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// A source's short name: its folder.
pub fn label(p: Part) -> String {
    part(p).map_or(String::new(), |r| name_of(r.s("workdir")))
}

fn save_part(p: Part, message: &str) -> Option<String> {
    let r = part(p)?;
    let (wt, br) = (r.s("worktree"), r.s("branch"));
    if wt.is_empty() || !Path::new(wt).is_dir() || say(wt, &["status", "--porcelain"]).is_empty() {
        return None;
    }
    let skip: Vec<String> = new_files(wt).ok()?.1.iter().map(|d| format!(":(exclude,literal){}", d.trim_end_matches('/'))).collect();
    let skip: Vec<&str> = skip.iter().map(String::as_str).collect();
    git(&[&["-C", wt, "add", "-A", "--", "."][..], &skip].concat());
    git(&["-C", wt, "add", "-u"]); // files already in Git count wherever they are
    let n = say(wt, &["diff", "--cached", "--name-only"]).lines().count();
    if n == 0 {
        return None;
    }
    let (ok, out) = git(&[&["-C", wt], who(wt), &["commit", "-q", "-m", message]].concat());
    Some(if ok { format!("Saved {n} changed file(s) as a commit on {br}.") } else { format!("Could not commit on {br}: {}", tail(&out, 300)) })
}

/// The task of this request that is working now.
fn working(rid: i64) -> Option<i64> {
    q("SELECT * FROM tasks WHERE status IN ('running','review')", []).iter().find(|t| root(t).id() == rid).map(Row::id)
}

/// The request, if its branch may be changed now.
fn free(p: Part) -> Res<Row> {
    let r = part(p).filter(|r| !r.s("worktree").is_empty()).ok_or("This request has no branch copy any more.")?;
    match working(p.0) {
        Some(t) => Err(format!("Task #{t} of this request is still working. Wait until it is done.")),
        None => Ok(r),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Changes {
    pub branch: String,
    pub base: String,
    pub worktree: String,
    pub commits: Vec<[String; 3]>, // hash, message, when
    pub busy: Option<i64>,
    pub stat: String,
    pub diff: String,
    pub dirty: usize,
    pub behind: i64,
    pub url: String,
    pub pushed_as: String,
}

/// What the request's branch holds compared with where it started. None if it has no branch copy.
pub fn changes(p: impl Into<Part>) -> Option<Changes> {
    let p = p.into();
    let r = part(p)?;
    let (wt, br, base) = (r.s("worktree"), r.s("branch"), r.s("base"));
    if wt.is_empty() || !Path::new(wt).is_dir() {
        return None;
    }
    let span = if base.is_empty() { vec!["-20".to_string(), br.into()] } else { vec![format!("{base}..{br}")] };
    let span: Vec<&str> = span.iter().map(String::as_str).collect();
    let commits: Vec<[String; 3]> = say(wt, &[&["log", "--format=%h%x1f%s%x1f%ar"][..], &span].concat())
        .lines()
        .filter_map(|x| x.split('\x1f').map(str::to_string).collect::<Vec<_>>().try_into().ok())
        .collect();
    let range = if !base.is_empty() {
        vec![format!("{base}...{br}")]
    } else if commits.is_empty() {
        vec![]
    } else {
        vec![format!("{br}~{}", commits.len()), br.into()]
    };
    let range: Vec<&str> = range.iter().map(String::as_str).collect();
    let diff = |more: &[&str]| if range.is_empty() { String::new() } else { say(wt, &[&["diff"], more, &range[..]].concat()) };
    Some(Changes {
        busy: working(p.0),
        stat: diff(&["--stat"]),
        diff: head(&diff(&[]), 300_000).into(),
        dirty: unsaved(wt).map_or(0, |f| f.len()),
        behind: if base.is_empty() { 0 } else { say(wt, &["rev-list", "--count", &format!("{br}..{base}")]).parse().unwrap_or(0) },
        url: origin(wt),
        pushed_as: r.s("pushed_as").into(),
        branch: br.into(),
        base: base.into(),
        worktree: wt.into(),
        commits,
    })
}

pub const TYPES: [&str; 3] = ["feature", "bugfix", "hotfix"];

/// (type, branch name) to push the request as: from its Jira issue if it has one now, else from its title. A branch
/// pushed once keeps its name.
pub fn suggest_name(p: impl Into<Part>) -> (String, String) {
    let p = p.into();
    let (rid, r) = (p.0, part(p).unwrap_or_default());
    let done = r.s("pushed_as");
    if !done.is_empty() {
        return (done.split('/').next().unwrap_or("").into(), done.into());
    }
    let key = cap(r"\b([A-Z][A-Z0-9]+-\d+)\b", r.s("jira_key"), 1).or_else(|| cap(r"^([A-Z][A-Z0-9]+-\d+)\b", r.s("title"), 1));
    let (mut kind, mut text) = ("feature", r.s("title").to_string());
    if let Some(k) = &key {
        // offline or signed out: the title still gives a name
        if jira::configured()
            && let Some(i) = jira::search(&format!("key = \"{k}\""), 1).ok().and_then(|v| v.into_iter().next())
        {
            kind = if ["bug", "defect"].contains(&i.kind.to_lowercase().as_str()) { "bugfix" } else { "feature" };
            text = i.summary;
        }
        text = re(&format!(r"^\s*{k}\s*[:\-]?\s*")).replace(&text, "").into_owned();
    }
    let slug = re("[^a-z0-9]+").replace_all(&text.to_lowercase(), "-").trim_matches('-').to_string();
    let slug = head(&slug, 40).trim_end_matches('-');
    let slug = if slug.is_empty() { format!("task-{rid}") } else { slug.into() };
    (kind.into(), format!("{kind}/{}{slug}", key.map_or(String::new(), |k| k + "-")))
}

fn drop_copy(p: Part, r: &Row, top: &str, force: bool) -> Res<()> {
    let wt = r.s("worktree");
    let (ok, out) = git(&["-C", top, "worktree", "remove", "--force", wt]);
    if !ok {
        return Err(format!("Could not remove the copy {wt} (is a file there open?): {}", tail(&out, 200)));
    }
    git(&["-C", top, "branch", if force { "-D" } else { "-d" }, r.s("branch")]);
    keep(p, &[("worktree", "")]);
    Ok(())
}

/// Merge the request's branch into the branch it started from, in your folder. Never pushes.
pub fn merge(p: impl Into<Part>) -> Res<String> {
    let p = p.into();
    let (r, s) = can_merge(p)?;
    let (br, base) = (r.s("branch"), r.s("base"));
    let msg = format!("Merge {br}: {}", head(r.s("title"), 80));
    if !git(&[&["-C", s.top.as_str()], who(&s.top), &["merge", "--no-ff", "--no-edit", "-m", &msg, br]].concat()).0 {
        git(&["-C", &s.top, "merge", "--abort"]);
        return Err(format!("The branch clashes with newer changes on {base}, so nothing was merged. Merge it yourself in Git, or push it."));
    }
    drop_copy(p, &r, &s.top, false)?;
    db::log(&format!("You merged {br} into {base} in {}.", s.top), p.0);
    Ok(format!("Merged into {base}. Push {base} yourself when you want to share it."))
}

/// The sources of a request whose changes still wait for you.
pub fn waiting(rid: i64) -> Vec<Part> {
    parts(rid).into_iter().filter(|p| part(*p).is_some_and(|r| !r.s("worktree").is_empty() && Path::new(r.s("worktree")).is_dir())).collect()
}

/// Merge every source of the request. All are checked first, so one that can't be merged stops them all.
pub fn merge_all(rid: i64) -> Res<String> {
    let all = waiting(rid);
    for p in &all {
        let e = |e: String| format!("Nothing was merged. {}: {e}", label(*p));
        let (r, s) = can_merge(*p).map_err(e)?;
        // a Git older than 2.38 can't look ahead (not even main into main); the merge itself still refuses a clash
        let fits = |from: &str| see(&s.top, &["merge-tree", "--write-tree", r.s("base"), from]).is_some();
        if !fits(r.s("branch")) && fits(r.s("base")) {
            return Err(e(format!("the branch clashes with newer changes on {}. Merge it yourself in Git, or push it.", r.s("base"))));
        }
    }
    let mut done = vec![];
    for p in all {
        let name = label(p);
        if let Err(e) = merge(p) {
            let before = if done.is_empty() { String::new() } else { format!("{} is merged, but ", done.join(", ")) };
            return Err(format!("{before}{name} is not: {e} Don't release one without the other."));
        }
        done.push(name);
    }
    Ok(format!("Merged {}. Push them yourself when you want to share them.", done.join(" and ")))
}

/// The request's source and your folder, if a merge can start now.
fn can_merge(p: Part) -> Res<(Row, State)> {
    let r = free(p)?;
    let base = r.s("base");
    let s = state(r.s("workdir"))
        .filter(|_| !base.is_empty())
        .ok_or("This branch did not start from a branch, so there is nothing to merge it into. Push it instead.")?;
    if s.current != base {
        let on = if s.current.is_empty() { "no branch" } else { &s.current };
        return Err(format!("Your folder is on {on}. Switch it to {base} first, with the Branch list under the folder box."));
    }
    if s.changed > 0 {
        return Err(format!("{} changed file(s) in your folder are not committed. Commit them first.", s.changed));
    }
    let left = unsaved(r.s("worktree"))?;
    if !left.is_empty() {
        let more = if left.len() > 5 { ", …" } else { "" };
        return Err(format!(
            "Nothing was merged: {} file(s) in the copy are not committed and would be lost ({}{more}). Commit them in {} (the task's log says why \
             the Studio couldn't), then merge again.",
            left.len(),
            left[..left.len().min(5)].join(", "),
            r.s("worktree")
        ));
    }
    Ok((r, s))
}

/// Send the request's branch to the Git server under `name`, for a pull request there. The first push picks the name (it
/// must be new on the server); later pushes go to the same branch.
pub fn push(p: impl Into<Part>, name: &str) -> Res<String> {
    let p = p.into();
    let c = changes(p).filter(|c| !c.url.is_empty()).ok_or("This project has no Git server to push to.")?;
    let first = c.pushed_as.is_empty();
    let name = if first { name.trim().to_string() } else { c.pushed_as.clone() };
    if first {
        if name.is_empty() || name.starts_with('-') || see(&c.worktree, &["check-ref-format", "--branch", &name]).is_none() {
            return Err("That isn't a valid branch name. Use letters, numbers, - and /, without spaces.".into());
        }
        if ["main", "master", "head"].contains(&name.to_lowercase().rsplit('/').next().unwrap_or("")) || name == c.base {
            return Err(format!("Don't push to {name}: give the work its own branch and open a pull request into it."));
        }
        let there = ask(&c.worktree, &["ls-remote", "--heads", "origin", &format!("refs/heads/{name}")], 120)
            .ok_or("Could not reach the Git server to check the name. If a Git sign-in window opened, sign in and try again.")?;
        if !there.trim().is_empty() {
            return Err(format!("{name} already exists on the server. Pick another name so nobody's work is overwritten."));
        }
    }
    let (ok, out) = git(&["-C", &c.worktree, "push", "-u", "origin", &format!("{}:refs/heads/{name}", c.branch)]);
    if !ok {
        return Err(why(&out, &c.url));
    }
    keep(p, &[("pushed_as", &name)]);
    db::log(&format!("You pushed {} to {} as {name}.", c.branch, c.url), p.0);
    let at = match host_of(&c.url).0 {
        "aws" => "AWS CodeCommit",
        "github" => "GitHub",
        _ => "the Git server",
    };
    Ok(format!("Pushed as {name}. Open a pull request for it on {at}."))
}

/// Throw away the request's copy and its branch on this PC (a pushed copy on the server stays).
pub fn discard(p: impl Into<Part>) -> Res<String> {
    let p = p.into();
    let r = free(p)?;
    let top = state(r.s("workdir")).map_or(r.s("worktree").to_string(), |s| s.top);
    drop_copy(p, &r, &top, true)?;
    db::log(&format!("You discarded {} and its copy in {top}.", r.s("branch")), p.0);
    Ok(format!("Discarded {}.", r.s("branch")))
}

#[test]
fn links() {
    let ok = |l: &str| read_link(l).unwrap();
    let is = |u: &str, b: &str| (u.to_string(), b.to_string());
    assert_eq!(ok("git clone https://github.com/a/b.git"), is("https://github.com/a/b.git", ""));
    assert_eq!(ok("https://me@github.com/a/b/tree/feat/x?tab=1"), is("https://github.com/a/b", "feat/x"));
    assert_eq!(ok("https://github.com/a/b/issues/3"), is("https://github.com/a/b", ""));
    assert_eq!(ok("git@github.com:a/b.git").0, "git@github.com:a/b.git");
    let aws = "https://git-codecommit.ap-south-1.amazonaws.com/v1/repos/fw";
    assert_eq!(ok("codecommit::ap-south-1://fw"), is(aws, ""));
    let page = "https://ap-south-1.console.aws.amazon.com/codesuite/codecommit/repositories/fw/browse/refs/heads/dev?region=ap-south-1";
    assert_eq!(ok(page), is(aws, "dev"));
    assert_eq!(ok(&format!("https://signin.aws.amazon.com/oauth?redirect_uri={}", quote(page, ""))), is(aws, "dev"));
    for bad in ["https://u:p@github.com/a/b", "http://github.com/a/b", "https://github.com/a", "ext::sh -c x", "https://-x/a/b", "file:///c/x", "git@h:-x"] {
        assert!(read_link(bad).is_err(), "{bad}");
    }
    assert!(target("https://x.com/a/..", "C:/p").is_err() && target("https://x.com/a/b", "rel").is_err());
}
