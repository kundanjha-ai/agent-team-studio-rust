//! Claude Code's folder trust. Until a folder is trusted, `claude -p` ignores its .claude/settings.json permission rules.
//! The app only checks this; it marks a folder trusted only when you press the button for it.
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The normal login's .claude.json.
pub fn config() -> PathBuf {
    #[cfg(test)]
    return crate::db::DATA_DIR.join("claude-home").join(".claude.json"); // never your real one
    #[cfg(not(test))]
    std::env::var_os("CLAUDE_CONFIG_DIR").map_or_else(home, PathBuf::from).join(".claude.json")
}

/// Only folders with their own settings need trust (a fresh, empty team folder doesn't).
pub fn needs_trust(path: &str) -> bool {
    let c = Path::new(path).join(".claude");
    c.join("settings.json").exists() || c.join("settings.local.json").exists()
}

pub fn trusted(path: &str, config: &Path) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(&text_of(config)) else { return false };
    let Some(projects) = v["projects"].as_object() else { return false };
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    let ok: Vec<String> = projects.iter().filter(|(_, p)| p["hasTrustDialogAccepted"] == true).map(|(k, _)| norm(k)).collect();
    resolve(path).ancestors().any(|a| ok.contains(&norm(&a.to_string_lossy())))
}

/// Marks a folder trusted, exactly what accepting Claude Code's trust dialog does. Re-reads right before writing
/// (Claude Code writes this file too) and replaces it in one step.
pub fn trust(path: &str, cfg: &Path) -> Res<()> {
    let key = resolve(path).to_string_lossy().replace('\\', "/");
    for _ in 0..5 {
        let mut data = if cfg.exists() {
            match serde_json::from_str::<Value>(&text_of(cfg)) {
                Ok(v) if v.is_object() => v,
                _ => {
                    std::thread::sleep(std::time::Duration::from_millis(300)); // caught Claude Code mid-write
                    continue;
                }
            }
        } else {
            json!({})
        };
        if !data["projects"].is_object() {
            data["projects"] = json!({});
        }
        if !data["projects"][&key].is_object() {
            data["projects"][&key] = json!({});
        }
        data["projects"][&key]["hasTrustDialogAccepted"] = json!(true);
        let tmp = cfg.with_extension("json.studio-tmp");
        if cfg.exists() {
            std::fs::copy(cfg, &tmp).map_err(|e| e.to_string())?; // on Linux and Mac this also keeps it private to you
        }
        write(&tmp, serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?)?;
        return std::fs::rename(&tmp, cfg).map_err(|e| e.to_string());
    }
    Err(format!("Couldn't update {}; try again in a moment.", cfg.display()))
}

#[test]
fn trust_works() {
    let d = crate::db::DATA_DIR.join("trust");
    let cfg = d.join("c.json");
    write(&cfg, r#"{"projects":{"x":{"hasTrustDialogAccepted":false}},"other":1}"#).unwrap();
    let team = d.join("Team");
    write(team.join(".claude/settings.json"), "{}").unwrap();
    let t = team.to_string_lossy();
    assert!(needs_trust(&t) && !trusted(&t, &cfg));
    #[cfg(unix)]
    std::fs::set_permissions(&cfg, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    trust(&t, &cfg).unwrap();
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&cfg.metadata().unwrap().permissions()) & 0o777, 0o600, "still private");
    assert!(trusted(&t, &cfg) && trusted(&team.join("sub").to_string_lossy(), &cfg));
    assert_eq!(serde_json::from_str::<Value>(&text_of(&cfg)).unwrap()["other"], 1);
}
