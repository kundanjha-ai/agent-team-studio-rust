//! Small helpers every module uses: text cuts, time, paths, programs, locks.
use regex::Regex;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

/// Errors shown to the user are plain sentences.
pub type Res<T> = Result<T, String>;

/// A lock that survives a panic in another thread (a failed agent run must not freeze the app).
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Compiles each pattern once. Patterns are literals in this code, so a bad one is a bug.
pub fn re(pat: &str) -> Regex {
    static CACHE: LazyLock<Mutex<HashMap<String, Regex>>> = LazyLock::new(Default::default);
    lock(&CACHE).entry(pat.to_string()).or_insert_with(|| Regex::new(pat).expect(pat)).clone()
}

/// Group `i` of the first match, trimmed.
pub fn cap(pat: &str, text: &str, i: usize) -> Option<String> {
    re(pat).captures(text).and_then(|c| c.get(i).map(|m| m.as_str().trim().to_string()))
}

/// The first `n` characters.
pub fn head(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

/// The last `n` characters.
pub fn tail(s: &str, n: usize) -> &str {
    if n == 0 {
        return "";
    }
    s.char_indices().rev().nth(n - 1).map_or(s, |(i, _)| &s[i..])
}

pub fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

/// 1234567 -> "1,234,567"
pub fn fmt(n: i64) -> String {
    let d = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Local time as text, e.g. stamp("%Y-%m-%d").
pub fn stamp(f: &str) -> String {
    chrono::Local::now().format(f).to_string()
}

pub fn stamp_at(ts: f64, f: &str) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(ts as i64, 0).single().map_or(String::new(), |d| d.format(f).to_string())
}

/// Local midnight today, as a timestamp.
pub fn midnight() -> f64 {
    let n = chrono::Local::now();
    n.date_naive().and_hms_opt(0, 0, 0).and_then(|d| d.and_local_timezone(chrono::Local).earliest()).map_or(now(), |d| d.timestamp() as f64)
}

pub fn short_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    format!("{:06x}", (t ^ N.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B1)) & 0xFF_FFFF)
}

pub fn sha256(data: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn home() -> PathBuf {
    let k = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(k).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// The real path of something that exists, without Windows' \\?\ prefix.
fn real(p: &Path) -> Option<PathBuf> {
    let c = p.canonicalize().ok()?;
    let s = c.to_string_lossy();
    Some(match s.strip_prefix(r"\\?\") {
        Some(r) if r.starts_with("UNC\\") => PathBuf::from(format!(r"\\{}", &r[4..])),
        Some(r) => PathBuf::from(r),
        None => c,
    })
}

/// The absolute path with links and Windows' short names (RUNNER~1) followed. Of a missing path, the part that exists is.
pub fn resolve(p: impl AsRef<Path>) -> PathBuf {
    let p = p.as_ref();
    if let Some(r) = real(p) {
        return r;
    }
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    let there = out.ancestors().find_map(|a| Some(real(a)?.join(out.strip_prefix(a).ok()?)));
    there.unwrap_or(out)
}

/// Two spellings of the same folder give the same key.
pub fn path_key(p: impl AsRef<Path>) -> String {
    let s = resolve(p).to_string_lossy().replace('\\', "/").trim_end_matches('/').to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

pub fn text_of(p: impl AsRef<Path>) -> String {
    std::fs::read(p).map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').replace("\r\n", "\n")).unwrap_or_default()
}

pub fn read(p: impl AsRef<Path>) -> Res<String> {
    let p = p.as_ref();
    std::fs::read(p).map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').replace("\r\n", "\n")).map_err(|e| format!("{}: {e}", p.display()))
}

/// Writes a file, making its folder first.
pub fn write(p: impl AsRef<Path>, text: impl AsRef<[u8]>) -> Res<()> {
    let p = p.as_ref();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(p, text).map_err(|e| format!("{}: {e}", p.display()))
}

/// Everything in a folder, sorted by name.
pub fn ls(p: impl AsRef<Path>) -> Vec<PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(p).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort_by_key(|p: &PathBuf| p.to_string_lossy().to_lowercase());
    v
}

/// Every file below a folder, sorted. Links are not followed, so a loop can't trap it.
pub fn files(p: impl AsRef<Path>) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in ls(p) {
        match e.symlink_metadata() {
            Ok(m) if m.is_dir() => out.extend(files(&e)),
            Ok(m) if m.is_file() => out.push(e),
            _ => {}
        }
    }
    out
}

pub fn copy_dir(from: &Path, to: &Path) -> Res<()> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for f in files(from) {
        let d = to.join(f.strip_prefix(from).map_err(|e| e.to_string())?);
        if let Some(p) = d.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        std::fs::copy(&f, &d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    Ok(())
}

/// Deletes a folder. Git's own files are read-only, which stops a delete on Windows.
pub fn remove_dir(p: &Path) {
    if std::fs::remove_dir_all(p).is_err() {
        #[allow(clippy::permissions_set_readonly_false)]
        for f in files(p) {
            if let Ok(m) = f.metadata() {
                let mut perm = m.permissions();
                perm.set_readonly(false);
                let _ = std::fs::set_permissions(&f, perm);
            }
        }
        let _ = std::fs::remove_dir_all(p);
    }
}

pub fn name_of(p: impl AsRef<Path>) -> String {
    p.as_ref().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Where a program is on this PC (like Python's shutil.which).
pub fn which(prog: &str) -> Option<PathBuf> {
    if prog.is_empty() {
        return None;
    }
    let exts: Vec<String> = if cfg!(windows) {
        let pe = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let known = pe.split(';').any(|e| !e.is_empty() && prog.to_lowercase().ends_with(&e.to_lowercase()));
        if known { vec![String::new()] } else { pe.split(';').map(str::to_string).collect() }
    } else {
        vec![String::new()]
    };
    let ok = |p: PathBuf| -> Option<PathBuf> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if p.metadata().map(|m| m.permissions().mode() & 0o111 == 0).unwrap_or(true) {
                return None;
            }
        }
        p.is_file().then_some(p)
    };
    let dirs: Vec<PathBuf> = if Path::new(prog).components().count() > 1 {
        vec![PathBuf::new()]
    } else {
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default()
    };
    dirs.iter().find_map(|d| exts.iter().find_map(|e| ok(d.join(format!("{prog}{e}")))))
}

/// A command that opens no black window on Windows.
pub fn cmd(prog: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(prog);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// A finished program: its exit code and what it printed.
pub struct Done {
    pub code: i32,
    pub out: String,
    pub err: String,
}

/// Runs a program to its end, at most `secs` seconds. Something it leaves running in the background may hold its output
/// open: 2 seconds after the program's own end, what came until then is the result.
pub fn capture(mut c: Command, secs: u64) -> Res<Done> {
    use std::{io::ErrorKind, io::Read, process::Stdio, sync::mpsc, time::Duration, time::Instant};
    fn read(mut r: impl Read + Send + 'static, done: mpsc::Sender<()>) -> Arc<Mutex<Vec<u8>>> {
        let all = Arc::new(Mutex::new(vec![]));
        let to = all.clone();
        std::thread::spawn(move || {
            let mut b = [0; 8192];
            loop {
                match r.read(&mut b) {
                    Ok(n) if n > 0 => lock(&to).extend_from_slice(&b[..n]),
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    _ => break,
                }
            }
            let _ = done.send(());
        });
        all
    }
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let (tx, rx) = mpsc::channel();
    let out = read(child.stdout.take().expect("piped"), tx.clone());
    let err = read(child.stderr.take().expect("piped"), tx.clone());
    let (mut open, mut code, mut end) = (2, None, Instant::now() + Duration::from_secs(secs));
    loop {
        if open == 0 {
            std::thread::sleep(Duration::from_millis(1));
        } else if rx.recv_timeout(Duration::from_millis(20)).is_ok() {
            open -= 1;
        }
        if code.is_none()
            && let Some(s) = child.try_wait().map_err(|e| e.to_string())?
        {
            code = Some(s.code().unwrap_or(-1));
            end = Instant::now() + Duration::from_secs(2);
        }
        let late = Instant::now() >= end;
        match code {
            Some(code) if open == 0 || late => {
                let text = |b: &Mutex<Vec<u8>>| String::from_utf8_lossy(&lock(b)).replace("\r\n", "\n");
                return Ok(Done { code, out: text(&out), err: text(&err) });
            }
            None if late => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("it took longer than {secs} seconds"));
            }
            _ => {}
        }
    }
}

/// Percent-encodes text for a web address; characters in `safe` stay.
pub fn quote(s: &str, safe: &str) -> String {
    let keep = |b: u8| b.is_ascii_alphanumeric() || b"-_.~".contains(&b) || safe.as_bytes().contains(&b);
    s.bytes().map(|b| if keep(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn unquote(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The pairs of "a=1&b=2" (a query, or a posted form).
pub fn pairs(s: &str) -> Vec<(String, String)> {
    s.split('&')
        .filter(|x| !x.is_empty())
        .map(|x| x.split_once('=').unwrap_or((x, "")))
        .map(|(k, v)| (unquote(&k.replace('+', " ")), unquote(&v.replace('+', " "))))
        .collect()
}

/// A web answer. `reset`: when GitHub's request limit starts again.
pub struct Web {
    pub status: u16,
    pub reset: String,
    pub body: Vec<u8>,
}

/// One web request. Err only when there was no answer at all.
pub fn http(method: &str, url: &str, headers: &[(&str, &str)], body: Option<String>) -> Res<Web> {
    if cfg!(test) {
        return Err("no network in tests".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(std::time::Duration::from_secs(30))).build().into();
    let mut b = ureq::http::Request::builder().method(method).uri(url);
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    let sent = match body {
        Some(t) => agent.run(b.body(t).map_err(|e| e.to_string())?),
        None => agent.run(b.body(()).map_err(|e| e.to_string())?),
    };
    let mut r = sent.map_err(|e| e.to_string())?;
    let reset = r.headers().get("x-ratelimit-reset").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let body = r.body_mut().with_config().limit(100_000_000).read_to_vec().map_err(|e| e.to_string())?;
    Ok(Web { status: r.status().as_u16(), reset, body })
}

/// Splits a command line into words. posix: quotes removed and \ escapes, as a Linux shell; else quotes only group words.
pub fn words(s: &str, posix: bool) -> Vec<String> {
    let (mut out, mut cur, mut q, mut any) = (vec![], String::new(), None::<char>, false);
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (q, c) {
            (Some(x), c) if c == x => q = None,
            (Some('"') | None, '\\') if posix => cur.extend(it.next()),
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => (q, any) = (Some(c), true),
            (None, c) if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            (None, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Runs f in the background; what it panics with goes to `failed`, as a caught exception would.
pub fn spawn(f: impl FnOnce() + Send + 'static, failed: impl FnOnce(String) + Send + 'static) {
    std::thread::spawn(move || {
        if let Err(e) = guarded(f) {
            failed(e);
        }
    });
}

/// Runs f; a panic becomes an error text.
pub fn guarded<T>(f: impl FnOnce() -> T) -> Res<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "unexpected error".into())
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    #[test]
    fn missing_paths_resolve_like_their_folder() {
        let d = crate::db::DATA_DIR.join("Paths");
        std::fs::create_dir_all(&d).unwrap();
        #[cfg(windows)]
        let other = PathBuf::from(d.to_string_lossy().to_uppercase());
        #[cfg(not(windows))]
        let other = {
            let l = d.with_file_name("paths-link");
            let _ = std::os::unix::fs::symlink(&d, &l);
            l
        };
        assert_eq!(resolve(other.join("no/x/../file.c")), resolve(&d).join("no").join("file.c"));
    }

    /// Prints "hi" and ends, but leaves something running for `secs` seconds that holds its output open.
    pub fn leaves_one_running(secs: u32) -> Command {
        #[cfg(windows)]
        let (sh, args) = ("cmd", ["/c".to_string(), format!("echo hi& start /b ping -n {} 127.0.0.1", secs + 1)]);
        #[cfg(not(windows))]
        let (sh, args) = ("sh", ["-c".to_string(), format!("echo hi; sleep {secs} &")]);
        let mut c = cmd(sh);
        c.args(args);
        c
    }

    #[test]
    fn a_program_that_leaves_one_running() {
        let d = capture(leaves_one_running(10), 6).unwrap();
        assert!(d.code == 0 && d.out.contains("hi"), "{} {}", d.out, d.err);
        #[cfg(windows)]
        let mut c = cmd("ping");
        #[cfg(windows)]
        c.args(["-n", "10", "127.0.0.1"]);
        #[cfg(not(windows))]
        let mut c = cmd("sleep");
        #[cfg(not(windows))]
        c.arg("10");
        assert!(capture(c, 1).err().unwrap().contains("longer than 1 seconds"));
    }

    #[test]
    fn cuts_and_words() {
        assert_eq!((head("añb", 2), tail("añb", 2), tail("ab", 9), tail("ab", 0)), ("añ", "ñb", "ab", ""));
        assert_eq!((fmt(1234567), fmt(-1000), fmt(12)), ("1,234,567".into(), "-1,000".into(), "12".into()));
        assert_eq!(words(r#""C:\Program Files\x.exe" -m 'a b'"#, false), [r"C:\Program Files\x.exe", "-m", "a b"]);
        assert_eq!(words(r#"a\ b "c d" ''"#, true), ["a b", "c d", ""]);
        assert_eq!(
            (quote("a b/ä", "/"), unquote("a%20b%2"), pairs("a=1+2&b")),
            ("a%20b/%C3%A4".into(), "a b%2".into(), vec![("a".into(), "1 2".into()), ("b".into(), "".into())])
        );
        assert!(guarded(|| panic!("x {}", 1)).unwrap_err() == "x 1");
    }
}
