//! AI accounts: which AI tool and which login each team uses. Each account has its own login folder, so two logins
//! never mix. home '' = the tool's normal login. The Studio never sees passwords: you sign in in the tool's own window.
use crate::{db, db::Row, trust, util::*};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const KINDS: [(&str, &str); 6] = [
    ("claude", "Claude"),
    ("codex", "Codex (ChatGPT)"),
    ("agy", "Antigravity (Google)"),
    ("gemini", "Gemini CLI"),
    ("opencode", "OpenCode (any AI)"),
    ("custom", "Custom command"),
];
/// What "Add account" offers: name, kind, model hint. The model ids are starting hints; the Model box takes any text.
pub const PRESETS: [(&str, &str, &str); 11] = [
    ("Claude", "claude", ""),
    ("ChatGPT (Codex)", "codex", ""),
    ("Google Antigravity (Gemini)", "agy", ""),
    ("Gemini CLI (paid API key or company licence)", "gemini", ""), // Google ended it for personal accounts on 2026-06-18
    ("Grok (xAI)", "opencode", "xai/grok-4"),
    ("DeepSeek", "opencode", "deepseek/deepseek-chat"),
    ("Mistral", "opencode", "mistral/mistral-large-latest"),
    ("Qwen (via OpenRouter)", "opencode", "openrouter/qwen/qwen3-coder"),
    ("Local model (Ollama, free)", "opencode", "ollama/qwen3:8b"),
    ("Any other AI (OpenCode)", "opencode", ""),
    ("Custom command", "custom", ""),
];
pub const ON_LIMIT: [(&str, &str); 4] =
    [("", "Use Studio setting"), ("ask", "Ask me with a popup"), ("auto", "Switch to the next account by itself"), ("pause", "Pause the team and wait")];
const LIMIT_REST: f64 = 3600.0; // an account that hit its limit isn't picked again for an hour
pub const LIMIT_ASK: &str = "AI limit reached: ";
static HOME_DIR: LazyLock<PathBuf> = LazyLock::new(|| db::DATA_DIR.join("accounts"));

pub fn kind_name(kind: &str) -> &'static str {
    KINDS.iter().find(|(k, _)| *k == kind).map_or("?", |(_, n)| n)
}

pub fn install_hint(kind: &str) -> &'static str {
    match kind {
        "claude" => "npm install -g @anthropic-ai/claude-code",
        "codex" => "npm install -g @openai/codex",
        "agy" if cfg!(windows) => "irm https://antigravity.google/cli/install.ps1 | iex   (in PowerShell; then restart the Studio)",
        "agy" => "curl -fsSL https://antigravity.google/cli/install.sh | bash   (then restart the Studio)",
        "gemini" => "npm install -g @google/gemini-cli",
        "opencode" => "npm install -g opencode-ai",
        _ => "set the account's command (AI accounts page)",
    }
}

fn login_cmd(kind: &str) -> &'static str {
    match kind {
        "codex" => "codex login",
        "agy" => "agy login",
        "gemini" => "gemini",
        "opencode" => "opencode auth login",
        _ => "claude",
    }
}

pub fn models(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "claude" => &[("", "Team's own choice"), ("opus", "Opus (best)"), ("sonnet", "Sonnet (faster, cheaper)"), ("haiku", "Haiku (cheapest)")],
        "codex" => &[("", "Codex default model")],
        "agy" => &[("", "Antigravity default model")], // `agy models` lists what the account has
        "gemini" => &[("", "Gemini default (auto)"), ("pro", "Pro"), ("flash", "Flash (cheaper)"), ("flash-lite", "Flash-Lite (cheapest)")],
        "opencode" => &[("", "OpenCode default model")],
        _ => &[("", "Set in the command")],
    }
}

pub fn all_accounts() -> Vec<Row> {
    db::q("SELECT * FROM accounts ORDER BY rank, id", [])
}

pub fn get(id: i64) -> Option<Row> {
    db::one("SELECT * FROM accounts WHERE id=?", [id])
}

pub fn default() -> Option<Row> {
    get(db::setting("ai_default").parse().unwrap_or(0)).or_else(|| all_accounts().into_iter().next())
}

pub fn for_team(team: &Row) -> Option<Row> {
    get(team.i("ai_account")).or_else(default)
}

pub fn team_of(cwd: &str) -> Option<Row> {
    let key = path_key(cwd);
    db::q("SELECT * FROM teams", []).into_iter().find(|t| path_key(t.s("path")) == key)
}

/// The account for a run in this folder: its team's, else the Studio default (creating teams, skills...).
pub fn for_path(cwd: &str) -> Option<Row> {
    team_of(cwd).map_or_else(default, |t| for_team(&t))
}

/// A new account. The first of a kind uses that tool's normal login; later ones get their own folder.
/// cmd (Custom command only): a command line that reads the prompt on stdin and prints the answer.
pub fn add(name: &str, kind: &str, model: &str, cmd: &str) -> Res<i64> {
    if !KINDS.iter().any(|(k, _)| *k == kind) {
        return Err(format!("Unknown AI: {kind}"));
    }
    if kind == "custom" && cmd.trim().is_empty() {
        return Err("A Custom command account needs its command line.".into());
    }
    if kind == "agy" && all_accounts().iter().any(|a| a.s("kind") == kind) {
        // its login is in the system's key store, not in a folder: a second one would silently be the same login
        return Err("Antigravity keeps one login per computer, so it can be added only once. Choose its model per team instead.".into());
    }
    let rank = db::num("SELECT COALESCE(MAX(rank),0) FROM accounts", []) + 1;
    let name = if name.trim().is_empty() { kind_name(kind) } else { name.trim() };
    let sql = format!("INSERT INTO accounts(id, name, kind, rank, created, model, cmd) VALUES({},?,?,?,?,?,?)", db::next_id("accounts"));
    let id = db::ex(&sql, (name, kind, rank, now(), model.trim(), cmd.trim()));
    if kind != "custom" && db::one("SELECT 1 x FROM accounts WHERE kind=? AND home='' AND id!=?", (kind, id)).is_some() {
        // never the folder of an account removed earlier: that one's login is still in it
        let mut home = HOME_DIR.join(format!("{kind}-{id}"));
        let mut n = 2;
        while home.exists() {
            home = HOME_DIR.join(format!("{kind}-{id}-{n}"));
            n += 1;
        }
        std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
        db::ex("UPDATE accounts SET home=? WHERE id=?", (home.to_string_lossy(), id));
    }
    Ok(id)
}

/// Teams on it go back to the Studio default. Its login folder stays on disk.
pub fn remove(id: i64) {
    db::ex("UPDATE teams SET ai_account=0 WHERE ai_account=?", [id]);
    db::ex("DELETE FROM accounts WHERE id=?", [id]);
    if db::setting("ai_default") == id.to_string() {
        db::set_setting("ai_default", "");
    }
}

/// Environment overrides that point the tool at this account's own login folder.
pub fn env(acct: Option<&Row>) -> Vec<(&'static str, String)> {
    let Some(a) = acct.filter(|a| !a.s("home").is_empty()) else { return vec![] };
    let h = a.s("home").to_string();
    let sub = |d: &str| Path::new(&h).join(d).to_string_lossy().into_owned();
    match a.s("kind") {
        "claude" => vec![("CLAUDE_CONFIG_DIR", h)],
        "codex" => vec![("CODEX_HOME", h)],
        "opencode" => vec![("XDG_DATA_HOME", sub("data")), ("XDG_CONFIG_HOME", sub("config"))],
        _ => vec![("USERPROFILE", h.clone()), ("HOME", h)], // Gemini CLI documents no folder setting
    }
}

/// Claude Code's .claude.json for this account (folder trust lives there).
pub fn claude_config(acct: Option<&Row>) -> PathBuf {
    match acct {
        Some(a) if a.s("kind") == "claude" && !a.s("home").is_empty() => Path::new(a.s("home")).join(".claude.json"),
        _ => trust::config(),
    }
}

pub fn installed(kind: &str, acct: Option<&Row>) -> bool {
    if kind != "custom" {
        return which(kind).is_some();
    }
    let Some(a) = acct else { return true };
    words(a.s("cmd"), false).first().is_some_and(|w| which(w).is_some() || Path::new(w).exists())
}

/// Some(true) / Some(false), or None when the Studio can't tell.
pub fn signed_in(a: &Row) -> Option<bool> {
    let own = (!a.s("home").is_empty()).then(|| PathBuf::from(a.s("home")));
    match a.s("kind") {
        "claude" => {
            let base = own.clone().unwrap_or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").map_or_else(|| home().join(".claude"), PathBuf::from));
            if cfg!(target_os = "macos") && own.is_some() && !base.join(".credentials.json").exists() {
                return None; // Claude Code keeps its logins in the Keychain there
            }
            // the normal login may sit in the system's key store
            Some(base.join(".credentials.json").exists() || (own.is_none() && which("claude").is_some()))
        }
        "codex" => Some(own.unwrap_or_else(|| home().join(".codex")).join("auth.json").exists()),
        "custom" => Some(true),
        _ if a.s("model").starts_with("ollama/") => Some(true),
        "agy" | "opencode" => None,
        _ => own.unwrap_or_else(home).join(".gemini").join("oauth_creds.json").exists().then_some(true),
    }
}

/// Opens the tool in its own window with this account's folder; you sign in there.
pub fn login(a: &Row) -> Res<()> {
    let kind = a.s("kind");
    if kind == "custom" {
        return Err("A Custom command has no sign-in in Studio: set up its login the way that tool says.".into());
    }
    if !installed(kind, None) {
        return Err(format!("{} isn't installed. Install it once with: {}", kind_name(kind), install_hint(kind)));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let title: String = a.s("name").chars().filter(|c| c.is_alphanumeric() || " -_·".contains(*c)).collect();
        cmd("cmd").raw_arg(format!("/c start \"Sign in: {title}\" cmd /k {}", login_cmd(kind))).envs(env(Some(a))).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
        let mut parts: Vec<String> = env(Some(a)).iter().map(|(k, v)| format!("{k}={}", quote(v))).collect();
        parts.push(login_cmd(kind).into());
        let line = parts.join(" ");
        if cfg!(target_os = "macos") {
            let mut c = cmd("osascript");
            c.args([
                "-e",
                "on run a",
                "-e",
                "tell application \"Terminal\"",
                "-e",
                "activate",
                "-e",
                "do script (item 1 of a)",
                "-e",
                "end tell",
                "-e",
                "end run",
            ]);
            c.arg(&line);
            if capture(c, 60).is_ok_and(|d| d.code == 0) {
                return Ok(());
            }
        }
        for (term, flag) in [("x-terminal-emulator", "-e"), ("gnome-terminal", "--"), ("konsole", "-e"), ("xfce4-terminal", "-x"), ("xterm", "-e")] {
            if which(term).is_some() {
                cmd(term).args([flag, "bash", "-c", &format!("{line}; exec bash")]).spawn().map_err(|e| e.to_string())?;
                return Ok(());
            }
        }
        Err(format!("Open a terminal and run this to sign in: {line}"))
    }
}

/// True when a tool's error text says the account is out of tokens. Add a phrase here when a tool words it differently.
pub fn is_limit(err: &str) -> bool {
    re(r"(?i)usage limit|rate.?limit|limit (reached|exceeded)|reached your .*limit|quota|credit balance|out of (credits|tokens)|\b429\b|too many requests|resets? (at|in) |hit your .{0,40}limit|subscription .{0,20}past due|billing (error|issue)|payment required")
        .is_match(head(err, 300))
}

pub fn mark_limited(id: i64) {
    db::set_setting(&format!("ai_limited:{id}"), &now().to_string());
}

pub fn resting(id: i64) -> bool {
    now() - db::setting(&format!("ai_limited:{id}")).parse().unwrap_or(0.0) < LIMIT_REST
}

/// The next account in backup order that looks usable (installed, not known signed out, not at its limit too).
pub fn next_after(acct: Option<&Row>) -> Option<Row> {
    let (id, rank) = acct.map_or((0, 0), |a| (a.id(), a.i("rank")));
    let (after, before): (Vec<_>, Vec<_>) = all_accounts().into_iter().filter(|a| a.id() != id).partition(|a| a.i("rank") > rank);
    after.into_iter().chain(before).find(|a| installed(a.s("kind"), Some(a)) && signed_in(a) != Some(false) && !resting(a.id()))
}

pub fn set_team(team_id: i64, id: i64) {
    db::ex("UPDATE teams SET ai_account=? WHERE id=?", [id, team_id]);
}

pub fn tokens_today(id: i64) -> i64 {
    db::num("SELECT COALESCE(SUM(tokens),0) FROM usage WHERE account=? AND ts>?", (id, now() - 86400.0))
}

pub fn label(acct: Option<&Row>) -> String {
    let Some(a) = acct else { return "Claude".into() };
    let m = a.s("model");
    if m.is_empty() {
        return a.s("name").into();
    }
    let nice = models(a.s("kind")).iter().find(|(k, _)| *k == m).map_or(m, |(_, n)| n);
    format!("{} · {nice}", a.s("name"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits() {
        for s in [
            "Claude AI usage limit reached|1734567890",
            "You've hit your usage limit. resets at 5pm",
            "You've hit your 5-hour limit · resets 3am (Asia/Kolkata)",
            "Your subscription is past due",
            "429 Too Many Requests",
            "Quota exceeded for quota metric",
        ] {
            assert!(is_limit(s), "{s}");
        }
        assert!(!is_limit("file not found") && !is_limit(""));
        let mut a = Row::default();
        a.set("kind", "codex");
        a.set("home", "X");
        assert_eq!(env(Some(&a)), [("CODEX_HOME", "X".to_string())]);
    }
}
