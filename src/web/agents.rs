//! Which AI does the work: the accounts page, the switch at the top right, and the "tokens finished" window.
use super::{Do, Form, Reply, common::*, dialog, html::*, live, page as a_page, there};
use crate::{ai, db, db::Row, util::*, work};

pub fn look(kind: &str) -> (&'static str, &'static str, &'static str) {
    match kind {
        "claude" => ("#3A2418", "#F0B48C", "C"),
        "codex" => ("#13302A", "#7FD1B9", "X"),
        "gemini" => ("#1A2340", "#9DB4FF", "G"),
        "opencode" => ("#2A2140", "#C9A8FF", "O"),
        "custom" => ("#1E242E", "#B8C0CC", "$"),
        _ => ("#1E242E", "#B8C0CC", "?"),
    }
}

fn ai_badge(kind: &str, size: i64) -> Html {
    let (bg, fg, letter) = look(kind);
    h!(
        r#"<div class="av" aria-hidden="true" style="width:{}px;height:{}px;background:{};color:{};font-size:{}px">{}</div>"#,
        size,
        size,
        bg,
        fg,
        size / 2,
        letter
    )
}

/// An account's row: installed, signed in, tokens today. Text and colour.
fn state(a: &Row) -> (String, &'static str) {
    let kind = a.s("kind");
    if !ai::installed(kind, Some(a)) {
        let t = if kind == "custom" { "Command not found on this PC".into() } else { format!("Not installed: {}", ai::install_hint(kind)) };
        return (t, "#FFB547");
    }
    let today = format!("{} tokens today", fmt(ai::tokens_today(a.id())));
    match ai::signed_in(a) {
        Some(false) => ("Not signed in: press Sign in".into(), "#FFB547"),
        Some(true) => (format!("Signed in · {today}"), "#3DD68C"),
        None => (format!("Sign-in not checked · {today}"), "#B8C0CC"),
    }
}

fn kind_of(a: Option<&Row>) -> &str {
    a.map_or("claude", |a| a.s("kind"))
}

/// The account with a team's own model, for its label.
fn named(acct: Option<&Row>, model: &str) -> String {
    let mut a = acct.cloned();
    if let Some(a) = a.as_mut().filter(|_| !model.is_empty()) {
        a.set("model", model);
    }
    ai::label(a.as_ref())
}

/// Top-right switch. Home (0): the Studio's default AI. A team page: this team's own AI, model and what happens when
/// its tokens run out.
pub fn switch(tid: i64) -> Html {
    let t = db::team(tid);
    let acct = t.as_ref().map_or_else(ai::default, ai::for_team);
    let face = h!(
        r#"{}<span class="col g0" style="text-align:left;line-height:1.2"><span class="muted t11">{}</span><span class="t13 sb" style="color:#E6EAF0">{}</span></span>{}"#,
        ai_badge(kind_of(acct.as_ref()), 22),
        if t.is_some() { "This team's AI" } else { "Studio AI (default)" },
        named(acct.as_ref(), t.as_ref().map_or("", |t| t.s("ai_model"))),
        icon("expand_more", 18, "#8B94A3")
    );
    menu(
        "ai",
        btn("", "").cls("outline dim").sty("height:40px;padding:0 10px").face(face),
        h!(r#"<div style="width:390px;max-width:90vw" data-load="/part/ai?team={}"></div>"#, tid),
    )
}

pub fn switch_menu(tid: i64) -> Html {
    let t = db::team(tid);
    let acct = t.as_ref().map_or_else(ai::default, ai::for_team);
    let model = t.as_ref().map(|t| t.s("ai_model")).filter(|m| !m.is_empty()).or(acct.as_ref().map(|a| a.s("model"))).unwrap_or("").to_string();
    let chosen = t.as_ref().map_or(acct.as_ref().map_or(0, Row::id), |t| t.i("ai_account"));
    let line = |id: i64, kind: &str, name: &str, note: &str, color: &str, usable: bool, sign: bool| {
        let click = if usable { h!(r#"data-post="/do/ai/pick/{}?team={}""#, id, tid) } else { h!(r#"data-post="/do/ai/missing/{}""#, id) };
        h!(
            r#"<div class="row nw g12 link hov" style="padding:6px 8px;min-height:48px;border-radius:8px;border:1px solid {}" {}>{}<div class="col g0 grow"><div class="t13 sb trunc">{}</div><div class="t12 any" style="color:{}">{}</div></div>{}{}</div>"#,
            if id == chosen { "#6E7BFF" } else { "transparent" },
            click,
            ai_badge(kind, 28),
            name,
            color,
            note,
            when(sign, || btn("Sign in", "").cls("flat amber small").post(format!("/do/ai/login/{id}")).into_html()),
            when(id == chosen, || icon("check", 18, "#6E7BFF"))
        )
    };
    let kind = kind_of(acct.as_ref());
    let end = if let Some(t) = &t {
        h!(
            r#"{}<div class="muted t12">Tasks already running finish on the old AI. New tasks start on the one you pick.</div>"#,
            select("limit", "If this account runs out of tokens", &ai::ON_LIMIT, t.s("on_limit")).change(format!("/do/ai/limit?team={tid}"))
        )
    } else {
        check("auto", "When tokens run out, switch automatically to the next account", db::setting("ai_auto") == "1")
            .cls("t13")
            .change("/do/ai/auto")
            .into_html()
    };
    let n = db::num("SELECT COUNT(*) FROM teams WHERE COALESCE(ai_account,0)=0", []);
    h!(
        r#"<div class="col g6 p8"><div class="eyebrow">{}</div>{}{}<div class="hr"></div>{}{}<div class="row"><a href="/accounts" class="t13 sp">Manage accounts…</a>{}</div></div>"#,
        t.as_ref().map_or("Default AI for teams set to “Use Studio default”".into(), |t| format!("AI for {} only", t.s("name"))),
        when(t.is_some(), || line(
            0,
            kind_of(ai::default().as_ref()),
            "Use Studio default",
            &format!("Now: {}", ai::label(ai::default().as_ref())),
            "#8B94A3",
            true,
            false
        )),
        each(ai::all_accounts(), |a| {
            let (note, color) = state(&a);
            let usable = ai::installed(a.s("kind"), Some(&a));
            line(a.id(), a.s("kind"), a.s("name"), &note, color, usable, usable && a.s("kind") != "custom" && ai::signed_in(&a) != Some(true))
        }),
        combo("model", if t.is_some() { "Model for this team" } else { "Model" }, ai::models(kind), &model)
            .ph(ai::models(kind)[0].1)
            .tip("Type another model name if yours isn't listed")
            .change(format!("/do/ai/model?team={tid}")),
        end,
        when(t.is_none(), || h!(r#"<span class="muted t12">{} team{} follow the default</span>"#, n, s(n as usize)))
    )
}

/// The 'tokens finished' window: pick another account and the stopped task starts again there.
pub fn dlg(p: &[&str], _: &Form) -> Res<Reply> {
    let ["limit", id] = p else { return Err(super::NONE.into()) };
    let x = there("tasks", super::id(id))?;
    let team = db::get_team(x.i("team_id"));
    if x.s("status") != "needs_you" || !x.s("reason").starts_with(ai::LIMIT_ASK) {
        return Err("This is already answered.".into());
    }
    let cur = ai::for_team(&team);
    let others: Vec<Row> = ai::all_accounts().into_iter().filter(|a| Some(a.id()) != cur.as_ref().map(Row::id)).collect();
    let (ok, no): (Vec<Row>, Vec<Row>) = others.into_iter().partition(|a| ai::installed(a.s("kind"), Some(a)) && ai::signed_in(a) != Some(false));
    let choice: Vec<(String, String)> = ok.iter().map(|a| (a.id().to_string(), a.s("name").to_string())).collect();
    dialog(
        520,
        0,
        h!(
            r#"<div class="row nw g12">{}<div class="col g0"><h2>{} reached its limit</h2><div class="muted t13">{} · task #{} stopped</div></div></div>
<div class="tx2 t14">Switch this team to another account? The stopped task starts again there with its notes so far. Other teams keep running.</div>{}{}{}
<div class="row right">{}{}{}</div>"#,
            icon("warning", 26, "#FFB547"),
            ai::label(cur.as_ref()),
            team.s("name"),
            x.id(),
            radios("account", &choice, choice.first().map_or("", |c| &c.0)),
            when(ok.is_empty(), || h!(r#"<div class="warn">No other account is ready. Add or sign in to one under Manage accounts.</div>"#)),
            each(&no, |a| h!(r#"<div class="muted t12">{}: {}</div>"#, a.s("name"), state(a).0)),
            btn("Manage accounts", "").cls("flat dim").go("/accounts"),
            btn("Wait for reset", "").cls("outline grey").js("close"),
            when(!ok.is_empty(), || btn("Switch and continue", "").post(format!("/do/ai/switch/{}", x.id())).into_html())
        ),
    )
}

pub fn page() -> Res<Reply> {
    let accts = ai::all_accounts();
    let dflt = ai::default().map_or(0, |a| a.id());
    let teams = db::q("SELECT name, ai_account FROM teams", []);
    let rows = each(accts.iter().enumerate(), |(i, a)| {
        let id = a.id();
        let using: Vec<&str> =
            teams.iter().filter(|t| if t.i("ai_account") == 0 { dflt == id } else { t.i("ai_account") == id }).map(|t| t.s("name")).collect();
        let (text, color) = state(a);
        let more = format!(
            "{}{}{}",
            ai::kind_name(a.s("kind")),
            if a.s("model").is_empty() { String::new() } else { format!(" · {}", a.s("model")) },
            if !a.s("home").is_empty() {
                " · own login folder"
            } else if a.s("kind") != "custom" {
                " · normal login"
            } else {
                ""
            }
        );
        h!(
            r#"<tr><td><div class="row nw">{}<div class="col g0"><div class="sb">{}{}</div><div class="muted t12 any">{}</div></div></div></td><td class="any" style="color:{}">{}</td><td class="tx2 any">{}</td><td><div class="row nw g2">{}{}{}</div></td><td><div class="row nw right">{}{}</div></td></tr>"#,
            ai_badge(a.s("kind"), 30),
            a.s("name"),
            if id == dflt { "  · default" } else { "" },
            more,
            color,
            text,
            if using.is_empty() { "–".into() } else { using.join(", ") },
            i + 1,
            ibtn("arrow_upward", "Earlier in the backup order").cls("small").post(format!("/do/ai/up/{id}")),
            ibtn("arrow_downward", "Later in the backup order").cls("small").post(format!("/do/ai/down/{id}")),
            when(a.s("kind") != "custom", || btn("Sign in", "").cls("outline grey small").post(format!("/do/ai/login/{id}")).into_html()),
            ibtn("delete_outline", "Remove from Studio (its teams go back to the default; the login folder stays on disk)").post(format!("/do/ai/remove/{id}"))
        )
    });
    let of = |kind: &str| ai::PRESETS.iter().filter(|p| p.1 == kind).map(|p| p.0).collect::<Vec<_>>().join("|");
    a_page(
        "AI accounts",
        "settings",
        5,
        h!(
            r#"<div class="col g16" style="max-width:1000px"><a href="/settings" class="muted t13">Studio settings</a><h1 class="t24">AI accounts</h1>
<div class="muted t14">Each account signs in once, in its own window or your browser, and keeps its own login folder, so two Claude IDs never mix. Studio never sees your password. Use only accounts you're allowed to use (your own or your company's).</div>
<div class="panel x-scroll">{}</div>
<div class="muted t12">Backup order: when an account runs out of tokens, Studio offers (or switches to) the next ready one in this order.</div>
<div class="panel col g12" style="padding:18px 20px" data-form><div class="b t16">Add account</div>
<div class="row low g12">{}{}<div data-show="preset!={}">{}</div></div>
<div data-show="preset={}">{}</div><div>{}</div>
<div class="muted t12">Claude, ChatGPT (Codex) and Gemini use their own free command-line tools. Grok, DeepSeek, Mistral, Qwen, local Ollama models and many more run through OpenCode (one free tool; you add each provider's key there with Sign in). Anything else: Custom command. Non-Claude teams work with simpler permissions and their token counts may be estimates.</div></div></div>"#,
            live(
                "accts",
                h!(
                    r#"<table style="min-width:860px"><thead><tr><th>Account</th><th>Status</th><th>Teams using it</th><th>Backup order</th><th></th></tr></thead><tbody>{}</tbody></table>"#,
                    rows
                )
            ),
            select("preset", "AI", &same(ai::PRESETS.iter().map(|p| p.0)), "Claude").sty("min-width:220px"),
            input("name", "Name shown in Studio", "").cls("grow").ph("e.g. Claude · second ID"),
            of("claude"),
            input("model", "Model (any id your provider lists)", "").sty("min-width:260px").ph("blank = the preset's model, e.g. deepseek/deepseek-chat"),
            of("custom"),
            input("cmd", "Command (reads the prompt on stdin, prints the answer; {model} is replaced by the model)", "")
                .ph("e.g. ollama run llama3   or   python C:/tools/my_ai.py --model {model}"),
            btn("Add account", "add").post("/do/ai/add")
        ),
    )
}

fn login(a: &Row, d: Do) -> Res<Do> {
    ai::login(a)?;
    Ok(d.say(&format!("A window opened for {}: sign in there (your browser may open). Studio never sees your password.", a.s("name"))))
}

pub fn act(p: &[&str], r: &Form) -> Res<Do> {
    let tid = r.i("team");
    let acct = |id: &str| there("accounts", super::id(id));
    let d = Do::new();
    Ok(match p {
        ["pick", id] => {
            let id = super::id(id);
            if id != 0 {
                there("accounts", id)?;
            }
            if tid > 0 {
                ai::set_team(tid, id);
                db::ex("UPDATE teams SET ai_model='' WHERE id=?", [tid]);
            } else {
                db::set_setting("ai_default", &id.to_string());
            }
            d.reload()
        }
        ["missing", id] => d.warn(&format!("Install it first: {}", ai::install_hint(acct(id)?.s("kind")))),
        ["login", id] => login(&acct(id)?, d)?,
        ["model"] => {
            match (tid, ai::default()) {
                (1.., _) => db::ex("UPDATE teams SET ai_model=? WHERE id=?", (r.s("value"), tid)),
                (_, Some(a)) => db::ex("UPDATE accounts SET model=? WHERE id=?", (r.s("value"), a.id())),
                _ => 0,
            };
            d.say("Model saved")
        }
        ["limit"] if ai::ON_LIMIT.iter().any(|(k, _)| *k == r.s("value")) => {
            db::ex("UPDATE teams SET on_limit=? WHERE id=?", (r.s("value"), tid));
            d.say("Saved")
        }
        ["auto"] => {
            db::set_setting("ai_auto", if r.on("value") { "1" } else { "" });
            d.say("Saved")
        }
        ["switch", id] => {
            let a = acct(r.s("account"))?;
            work::switch_ai(super::id(id), a.id())?;
            d.close().say(&format!("Switched to {}; the task starts again.", a.s("name")))
        }
        [step @ ("up" | "down"), id] => {
            let mut ids: Vec<i64> = ai::all_accounts().iter().map(Row::id).collect();
            if let Some(j) = ids.iter().position(|x| *x == super::id(id)) {
                let k = if *step == "up" { j.saturating_sub(1) } else { (j + 1).min(ids.len() - 1) };
                ids.swap(j, k);
            }
            for (n, x) in ids.iter().enumerate() {
                db::ex("UPDATE accounts SET rank=? WHERE id=?", (n as i64 + 1, x));
            }
            d
        }
        ["remove", id] => {
            if ai::all_accounts().len() == 1 {
                return Err("Keep at least one account.".into());
            }
            ai::remove(super::id(id));
            d
        }
        ["add"] => {
            let (name, kind, hint) = ai::PRESETS.iter().find(|p| p.0 == r.s("preset")).ok_or("Choose an AI.")?;
            let name = if r.s("name").is_empty() { name } else { r.s("name") };
            let model = match (*kind, r.s("model")) {
                ("claude", _) => "", // Claude models are picked per team
                (_, "") => hint,
                (_, m) => m,
            };
            let a = there("accounts", ai::add(name, kind, model, r.s("cmd"))?)?;
            let d = d.clear(&["name", "model", "cmd"]);
            if *kind == "custom" || ai::signed_in(&a) == Some(true) {
                d.ok(&format!("Added {}.", a.s("name")))
            } else if ai::installed(kind, None) {
                login(&a, d)?
            } else {
                d.warn(&format!("Added. Install {} once with: {}, then press Sign in.", ai::kind_name(kind), ai::install_hint(kind)))
            }
        }
        _ => return Err(super::NONE.into()),
    })
}
