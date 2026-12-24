//! Pictures you paste or upload. The file is kept in data/uploads/<team id or 'studio'>/ and the text carries a line
//! "[Image: <full path>]", so it travels through tasks and chats as plain text.
use crate::{db, util::*};
use std::path::PathBuf;
use std::sync::LazyLock;

pub static UPLOADS: LazyLock<PathBuf> = LazyLock::new(|| {
    let d = db::DATA_DIR.join("uploads");
    let _ = std::fs::create_dir_all(&d);
    resolve(d)
});
const TYPES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"]; // what Claude can look at
pub const MAX_BYTES: usize = 20 * 1024 * 1024;
const REF: &str = r"\[Image: ([^\]\n]+)\]";

fn is_picture(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| TYPES.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Where to save an upload (our own file name), or None if it isn't a picture Claude can read.
pub fn new_path(sub: &str, filename: &str) -> Option<PathBuf> {
    let p = PathBuf::from(filename);
    let ok = !sub.is_empty() && sub.chars().all(|c| c.is_ascii_alphanumeric());
    (ok && is_picture(&p)).then(|| {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        UPLOADS.join(sub).join(format!("{}-{}.{ext}", stamp("%Y%m%d-%H%M%S"), short_id()))
    })
}

/// Pictures named in the text. Only real files inside uploads/: agents write text too, and a made-up path must not
/// open another folder to them.
pub fn found(text: &str) -> Vec<PathBuf> {
    let mut out = vec![];
    for c in re(REF).captures_iter(text) {
        let p = resolve(&c[1]);
        if p.starts_with(&*UPLOADS) && is_picture(&p) && p.is_file() && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// The first n characters, without losing the pictures at the text's end.
pub fn clip(text: &str, n: usize) -> String {
    let mut out = head(text, n).to_string();
    for p in found(text) {
        let r = format!("[Image: {}]", p.display());
        if !out.contains(&r) {
            out += &format!("\n{r}");
        }
    }
    out
}

/// Markdown for the screen: the picture instead of its path.
pub fn show(text: &str) -> String {
    let ok = found(text);
    re(REF)
        .replace_all(text, |c: &regex::Captures| {
            let p = resolve(&c[1]);
            match p.strip_prefix(&*UPLOADS) {
                Ok(r) if ok.contains(&p) => format!("![image](/uploads/{})", r.to_string_lossy().replace('\\', "/")),
                _ => c[0].to_string(),
            }
        })
        .into_owned()
}

/// The text with these uploads named under it.
pub fn attach(text: &str, pics: &[String]) -> String {
    let refs: String = pics.iter().map(|p| format!("[Image: {p}]")).collect::<Vec<_>>().join("\n");
    let ok: Vec<String> = found(&refs).iter().map(|p| format!("[Image: {}]", p.display())).collect();
    let text = text.trim();
    match (ok.is_empty(), text.is_empty()) {
        (true, _) => text.to_string(),
        (_, empty) => format!("{}\n\n{}", if empty { "See the attached image." } else { text }, ok.join("\n")),
    }
}

/// The text with a word instead of each picture's path.
pub fn hide(text: &str, with: &str) -> String {
    re(REF).replace_all(text, with).into_owned()
}

/// A picture for the browser: its type and content.
pub fn open(sub: &str, file: &str) -> Option<(&'static str, Vec<u8>)> {
    let p = resolve(UPLOADS.join(sub).join(file));
    if !p.starts_with(&*UPLOADS) || !is_picture(&p) {
        return None;
    }
    let kind = match p.extension()?.to_string_lossy().to_lowercase().as_str() {
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Some((kind, std::fs::read(&p).ok()?))
}

pub fn remove(sub: &str) {
    if !sub.is_empty() {
        let _ = std::fs::remove_dir_all(UPLOADS.join(sub));
    }
}

#[test]
fn only_real_uploads() {
    let p = new_path("7", "a.PNG").unwrap();
    write(&p, "x").unwrap();
    let t = format!("hi\n[Image: {}]\n[Image: {}]", p.display(), db::DB_PATH.display());
    assert_eq!(found(&t), std::slice::from_ref(&p));
    assert!(show(&t).contains("![image](/uploads/7/") && show(&t).contains("studio.db]"));
    assert!(clip(&t, 2).contains("[Image: ") && new_path("7", "a.exe").is_none() && new_path("../x", "a.png").is_none());
}
