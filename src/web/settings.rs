//! Settings for the whole Studio (each team still has its own Settings on its page).
use super::{Do, Form, Reply, common::open_path, html::*, page as a_page};
use crate::{db, jira, skills, util::*};
use std::sync::LazyLock;

/// (setting, label, hint, lowest, highest)
const NUMBERS: [(&str, &str, &str, i64, i64); 4] = [
    ("max_parallel", "Tasks running at once", "Across all teams. More = faster, but uses your Claude limits sooner.", 1, 6),
    ("run_minutes", "Time limit for one agent run (minutes)", "A run that takes longer is stopped and comes back to you.", 5, 240),
    (
        "daily_tokens",
        "Daily token limit (0 = none)",
        "When the Studio used this many tokens in the last 24 hours, no new task starts until usage drops.",
        0,
        i64::MAX,
    ),
    ("max_decisions", "Lead decisions per task (auto-approval)", "After this many decisions in one task it comes to you.", 1, 10),
];

fn row(label: &str, hint: &str, x: Html) -> Html {
    h!(r#"<div class="row nw g16"><div class="col g0 grow"><div class="t13">{}</div><div class="muted t12 any">{}</div></div>{}</div>"#, label, hint, x)
}

fn section(title: &str, sub: &str, x: Html) -> Html {
    h!(r#"<div class="panel col g12" style="padding:18px 20px"><div><div class="b t15">{}</div><div class="muted t12">{}</div></div>{}</div>"#, title, sub, x)
}

fn claude() -> String {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let mut c = cmd(which("claude").unwrap_or_default());
        c.arg("--version");
        capture(c, 20).map(|d| d.out.trim().to_string()).unwrap_or_default()
    });
    match which("claude") {
        None => "not found: install Claude Code".into(),
        Some(_) if VERSION.is_empty() => "installed".into(),
        Some(_) => VERSION.clone(),
    }
}

fn folders() -> [(&'static str, &'static str, String); 3] {
    [
        ("app", "App folder", db::APP_DIR.to_string_lossy().into()),
        ("teams", "Default folder for new teams", db::TEAMS_DIR.to_string_lossy().into()),
        ("db", "Database (tasks, chats, history)", db::DB_PATH.to_string_lossy().into()),
    ]
}

pub fn page() -> Res<Reply> {
    let ticked: Vec<String> = db::pref("new_tools").split(',').map(str::to_string).collect();
    let c = jira::creds();
    let chrome: Vec<String> =
        db::q("SELECT id, name FROM teams", []).iter().filter(|t| db::tools(t.id()).contains("chrome")).map(|t| t.s("name").to_string()).collect();
    let limits = h!(
        "{}{}",
        each(NUMBERS, |(k, l, hint, lo, hi)| row(
            l,
            hint,
            number(k, "", db::pref_n(k), lo, if hi == i64::MAX { 0 } else { hi }).sty("width:130px").a("aria-label", l).into_html()
        )),
        row(
            "Model for suggestions on Needs you items",
            "Cheap is fine: they are short hints.",
            select("hint_model", "", &[("haiku", "Haiku (cheapest)"), ("sonnet", "Sonnet"), ("opus", "Opus")], &db::pref("hint_model"))
                .sty("width:200px")
                .into_html()
        )
    );
    let new = h!(
        "{}{}",
        row(
            "Tools ticked by default",
            "Nothing ticked = you choose each time.",
            h!(r#"<div class="row g12">{}</div>"#, each(db::TOOLS, |(k, l)| W::into_html(check("new_tools", l, ticked.iter().any(|t| t == k)).value(k))))
        ),
        row(
            "Lead's model for new teams",
            "",
            select(
                "new_lead_model",
                "",
                &[("", "Your default model"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")],
                &db::pref("new_lead_model")
            )
            .sty("width:200px")
            .into_html()
        )
    );
    let on = jira::configured();
    let links = h!(
        "{}{}{}",
        row("Claude Code", "The engine every agent runs on (claude -p), with your own Claude login.", h!(r#"<span class="mono tx2 t12">{}</span>"#, claude())),
        row(
            "Jira",
            &if on { format!("Connected as {} on {}", c.email, c.url) } else { "Not connected. Only needed for teams that use Jira.".into() },
            if on {
                btn("Disconnect", "link_off").cls("outline grey").post("/do/jira/forget").into_html()
            } else {
                btn("Connect", "link").cls("outline grey").dlg("/dlg/jira/connect").into_html()
            }
        ),
        row(
            "Chrome",
            "Agents use your own signed-in Chrome through the Claude in Chrome extension. Turn it on per team: team Settings → Tools this team uses.",
            h!(r#"<span class="tx2 t12">{}</span>"#, if chrome.is_empty() { "no team".into() } else { chrome.join(", ") })
        )
    );
    let data = h!(
        "{}{}{}",
        each(folders(), |(k, l, p)| row(l, &p, btn("Open", "folder_open").cls("flat grey").post(format!("/do/settings/open/{k}")).into_html())),
        row(
            "Back up the database now",
            "A copy goes to the app's backups folder.",
            btn("Back up", "backup").cls("outline grey").post("/do/settings/backup").into_html()
        ),
        row(
            "Changes made to the Studio with AI",
            "Review or undo them in the Studio assistant.",
            btn("Open assistant", "smart_toy").cls("flat grey").go("/assistant").into_html()
        )
    );
    let rules = [
        format!("Skills are only added from GitHub repos with {}+ stars.", fmt(skills::MIN_STARS)),
        "Never automatic, even with auto-approval: deleting files, git push or force, passwords and tokens, system changes, trusting a folder.".into(),
        "The Jira token is kept in your system's credential store (Windows Credential Manager, or the keyring on Linux), never in a file.".into(),
    ];
    a_page(
        "Studio settings",
        "settings",
        0,
        h!(
            r#"<div class="col g16" style="max-width:920px" data-form><div class="row"><div class="col g0 sp"><h1 class="t20">Studio settings</h1><div class="muted t13">For the whole Studio. Each team also has its own Settings on its page.</div></div>{}{}</div>{}{}{}{}{}</div>"#,
            btn("AI accounts", "swap_horiz").cls("outline grey").tip("Claude, Codex (ChatGPT) and Gemini logins, and the backup order").go("/accounts"),
            btn("Save", "save").post("/do/settings/save"),
            section("Work and cost limits", "How much runs at once, and how much it may cost", limits),
            section("New teams", "Starting choices on Create a new team; you can still change them per team", new),
            section("Connections", "", links),
            section("Data and folders", "Everything stays on this computer", data),
            section(
                "Fixed safety rules",
                "Not changeable here, on purpose",
                each(&rules, |x| h!(r#"<div class="row nw top">{}<span class="tx2 t13">{}</span></div>"#, icon("lock", 16, "#5B6473"), x))
            )
        ),
    )
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    match p {
        ["save"] => {
            for (k, label, _, lo, hi) in NUMBERS {
                let n: i64 = r.s(k).parse().map_err(|_| format!("{label}: write a whole number."))?;
                db::set_setting(&format!("pref:{k}"), &n.clamp(lo, hi).to_string());
            }
            let tools: Vec<String> = r.all("new_tools").into_iter().filter(|t| db::TOOLS.iter().any(|(k, _)| k == t)).collect();
            db::set_setting("pref:new_tools", &tools.join(","));
            for k in ["hint_model", "new_lead_model"] {
                if ["", "haiku", "sonnet", "opus"].contains(&r.s(k)) {
                    db::set_setting(&format!("pref:{k}"), r.s(k));
                }
            }
            Ok(Do::new().ok("Saved: in effect now"))
        }
        ["open", what] => {
            let (_, _, path) = folders().into_iter().find(|f| f.0 == *what).ok_or(super::NONE)?;
            let p = std::path::Path::new(&path);
            open_path(&if p.is_dir() { p } else { p.parent().unwrap_or(p) }.to_string_lossy());
            Ok(Do::new())
        }
        ["backup"] => {
            let to = db::DATA_DIR.join("backups").join(format!("studio-{}.db", stamp("%Y%m%d-%H%M%S")));
            std::fs::create_dir_all(to.parent().unwrap_or(&to)).map_err(|e| e.to_string())?;
            db::try_ex("VACUUM INTO ?", [to.to_string_lossy()])?;
            Ok(Do::new().ok(&format!("Saved {} in backups", name_of(&to))))
        }
        _ => Err(super::NONE.into()),
    }
}
