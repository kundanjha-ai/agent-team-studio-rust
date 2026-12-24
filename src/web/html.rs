//! HTML pieces. Every value put into a page is escaped, unless it is already Html.
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Html(pub String);

pub trait Show {
    fn show(&self, out: &mut String);
}

impl Show for Html {
    fn show(&self, out: &mut String) {
        out.push_str(&self.0);
    }
}
impl Show for str {
    fn show(&self, out: &mut String) {
        for c in self.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#39;"),
                c => out.push(c),
            }
        }
    }
}
impl Show for String {
    fn show(&self, out: &mut String) {
        self.as_str().show(out)
    }
}
impl<T: Show + ?Sized> Show for &T {
    fn show(&self, out: &mut String) {
        (**self).show(out)
    }
}
impl<T: Show> Show for Option<T> {
    fn show(&self, out: &mut String) {
        if let Some(x) = self {
            x.show(out)
        }
    }
}
macro_rules! show_num { ($($t:ty)*) => { $(impl Show for $t { fn show(&self, out: &mut String) { out.push_str(&self.to_string()) } })* } }
show_num!(i64 i32 u64 usize f64 char);

impl FromIterator<Html> for Html {
    fn from_iter<I: IntoIterator<Item = Html>>(it: I) -> Html {
        Html(it.into_iter().map(|h| h.0).collect())
    }
}
impl std::ops::Add for Html {
    type Output = Html;
    fn add(mut self, o: Html) -> Html {
        self.0.push_str(&o.0);
        self
    }
}
impl std::ops::AddAssign for Html {
    fn add_assign(&mut self, o: Html) {
        self.0.push_str(&o.0);
    }
}

/// The text with each {} replaced by the next value. Other braces (CSS) stay.
pub fn fill(text: &str, vals: &[&dyn Show]) -> Html {
    let mut parts = text.split("{}");
    let mut out = String::with_capacity(text.len() + 64);
    out.push_str(parts.next().unwrap_or(""));
    let mut n = 0;
    for p in parts {
        vals.get(n).unwrap_or_else(|| panic!("a value is missing in: {text}")).show(&mut out);
        out.push_str(p);
        n += 1;
    }
    assert!(n == vals.len(), "too many values for: {text}");
    Html(out)
}

/// How many {} a text has: h! checks them while it is built.
pub const fn slots(s: &str) -> usize {
    let (b, mut i, mut n) = (s.as_bytes(), 1, 0);
    while i < b.len() {
        if b[i - 1] == b'{' && b[i] == b'}' {
            n += 1;
        }
        i += 1;
    }
    n
}

macro_rules! h {
    ($f:expr $(, $a:expr)* $(,)?) => {{
        const { assert!($crate::web::html::slots($f) == { let n: &[&str] = &[$(stringify!($a)),*]; n.len() }, "the number of values is not the number of places") };
        $crate::web::html::fill($f, &[$(&$a as &dyn $crate::web::html::Show),*])
    }};
}
pub(crate) use h;

pub fn when(on: bool, x: impl FnOnce() -> Html) -> Html {
    if on { x() } else { Html::default() }
}

pub fn each<T>(it: impl IntoIterator<Item = T>, f: impl FnMut(T) -> Html) -> Html {
    it.into_iter().map(f).collect()
}

/// 's' for more than one.
pub fn s(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// A Material icon. `size` in px; `color` may be "".
pub fn icon(name: &str, size: i64, color: &str) -> Html {
    let color = if color.is_empty() { String::new() } else { format!(";color:{color}") };
    h!(r#"<i class="mi" aria-hidden="true" style="font-size:{}px{}">{}</i>"#, size, color, name)
}

pub fn spinner(text: &str) -> Html {
    h!(r#"<div class="row nw g8"><span class="spin"></span><span class="t13">{}</span></div>"#, text)
}

pub fn dots(text: &str) -> Html {
    h!(r#"<div class="row nw g8"><span class="dots"><b></b><b></b><b></b></span><span class="muted t12">{}</span></div>"#, text)
}

pub fn tag(text: &str, bg: &str, fg: &str) -> Html {
    h!(r#"<span class="tag" style="background:{};color:{}">{}</span>"#, bg, fg, text)
}

pub fn dot(color: &str) -> Html {
    h!(r#"<span class="dot" style="background:{}"></span>"#, color)
}

pub fn bar(pct: i64, height: i64, color: &str) -> Html {
    let (pct, r) = (pct.clamp(0, 100), height / 2);
    h!(
        r#"<div class="grow" style="height:{}px;border-radius:{}px;background:var(--hover);overflow:hidden"><div style="width:{}%;height:100%;background:{}"></div></div>"#,
        height,
        r,
        pct,
        color
    )
}

/// A folded part that remembers whether you opened it (by its key).
pub fn fold(key: &str, open: bool, head: Html, body: Html) -> Html {
    h!(
        r#"<details class="fold" data-k="{}"{}><summary>{}</summary><div class="foldin">{}</div></details>"#,
        key,
        Html(if open { " open" } else { "" }.into()),
        head,
        body
    )
}

/// A button that opens a small menu. `face` is what the button looks like.
pub fn menu(key: &str, face: W, body: Html) -> Html {
    h!(
        r#"<details class="menu" data-k="{}"><summary class="{}" style="{}"{}>{}{}</summary><div class="pop" popover="manual">{}</div></details>"#,
        key,
        face.classes(),
        face.style,
        Html(face.attrs.clone()),
        when(!face.icon.is_empty(), || icon(&face.icon, face.icon_size(), "")),
        face.label,
        body
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Button,
    Input,
    Area,
    Select,
    Combo,
    Check,
    Switch,
    Multi,
}

/// A button or a form field.
#[derive(Clone)]
pub struct W {
    kind: Kind,
    label: Html,
    icon: String,
    name: String,
    value: String,
    opts: Vec<(String, String)>,
    picked: Vec<String>,
    on: bool,
    class: String,
    pub style: String,
    attrs: String,
    hint: String,
}

fn w(kind: Kind, name: &str, label: &str, value: &str) -> W {
    W {
        kind,
        label: h!("{}", label),
        icon: String::new(),
        name: name.into(),
        value: value.into(),
        opts: vec![],
        picked: vec![],
        on: false,
        class: String::new(),
        style: String::new(),
        attrs: String::new(),
        hint: String::new(),
    }
}

pub fn btn(label: &str, icon: &str) -> W {
    W { icon: icon.into(), ..w(Kind::Button, "", label, "") }
}
/// A small round button with only an icon.
pub fn ibtn(icon: &str, tip: &str) -> W {
    btn("", icon).cls("flat round").tip(tip)
}
pub fn input(name: &str, label: &str, value: &str) -> W {
    w(Kind::Input, name, label, value)
}
/// A search box for the list on this page: it hides each `data-item` without your words (see filter in app.js).
/// Keep it outside a live part, and put `no_match()` below the list.
pub fn find(what: &str) -> W {
    input("find", "", "").a("type", "search").a("data-filter", "[data-item]").a("aria-label", what).ph(&format!("{what}…")).sty("width:256px;max-width:100%")
}
pub fn no_match() -> Html {
    Html(r#"<div class="muted" role="status" data-nomatch hidden>Nothing found. Try another word.</div>"#.into())
}
pub fn area(name: &str, label: &str, value: &str) -> W {
    w(Kind::Area, name, label, value)
}
pub fn number(name: &str, label: &str, value: i64, min: i64, max: i64) -> W {
    let x = input(name, label, &value.to_string()).a("type", "number").a("min", &min.to_string());
    if max > 0 { x.a("max", &max.to_string()) } else { x }
}
fn pairs<A: AsRef<str>, B: AsRef<str>>(o: &[(A, B)]) -> Vec<(String, String)> {
    o.iter().map(|(a, b)| (a.as_ref().into(), b.as_ref().into())).collect()
}
pub fn select<A: AsRef<str>, B: AsRef<str>>(name: &str, label: &str, opts: &[(A, B)], value: &str) -> W {
    W { opts: pairs(opts), ..w(Kind::Select, name, label, value) }
}
/// A text box with suggestions.
pub fn combo<A: AsRef<str>, B: AsRef<str>>(name: &str, label: &str, opts: &[(A, B)], value: &str) -> W {
    W { opts: pairs(opts), ..w(Kind::Combo, name, label, value) }
}
/// Several choices, as ticks in a menu.
pub fn multi<A: AsRef<str>, B: AsRef<str>>(name: &str, label: &str, opts: &[(A, B)], picked: &[String]) -> W {
    W { opts: pairs(opts), picked: picked.to_vec(), ..w(Kind::Multi, name, label, "") }
}
pub fn check(name: &str, label: &str, on: bool) -> W {
    W { on, ..w(Kind::Check, name, label, "1") }
}
pub fn switch(name: &str, label: &str, on: bool) -> W {
    W { on, ..w(Kind::Switch, name, label, "1") }
}
/// Every word is also its own label.
pub fn same<S: AsRef<str>>(v: impl IntoIterator<Item = S>) -> Vec<(String, String)> {
    v.into_iter().map(|x| (x.as_ref().to_string(), x.as_ref().to_string())).collect()
}

impl W {
    pub fn cls(mut self, c: &str) -> W {
        self.class += " ";
        self.class += c;
        self
    }
    pub fn sty(mut self, s: &str) -> W {
        self.style += s;
        self.style += ";";
        self
    }
    pub fn a(mut self, k: &str, v: &str) -> W {
        self.attrs += &h!(r#" {}="{}""#, k, v).0;
        self
    }
    pub fn face(mut self, x: Html) -> W {
        self.label = x;
        self
    }
    pub fn tip(self, t: &str) -> W {
        if t.is_empty() {
            return self;
        }
        let x = self.a("title", t);
        if x.label.0.is_empty() { x.a("aria-label", t) } else { x }
    }
    pub fn hint(mut self, t: &str) -> W {
        self.hint = t.into();
        self
    }
    pub fn ph(self, t: &str) -> W {
        self.a("placeholder", t)
    }
    pub fn value(mut self, v: &str) -> W {
        self.value = v.into();
        self
    }
    pub fn off(self, off: bool) -> W {
        if off { self.a("disabled", "") } else { self }
    }
    pub fn flat(self) -> W {
        self.cls("flat")
    }
    pub fn outline(self) -> W {
        self.cls("outline")
    }
    /// Sends the form around it to /do/... and runs the answer.
    pub fn post(self, url: impl AsRef<str>) -> W {
        self.a("data-post", url.as_ref())
    }
    /// Opens a dialog.
    pub fn dlg(self, url: impl AsRef<str>) -> W {
        self.a("data-dialog", url.as_ref())
    }
    pub fn go(self, url: impl AsRef<str>) -> W {
        self.a("data-go", url.as_ref())
    }
    /// Changes the page's view: "filter=Open&sel=3".
    pub fn q(self, set: impl AsRef<str>) -> W {
        self.a("data-q", set.as_ref())
    }
    /// Saves by itself when changed.
    pub fn change(self, url: impl AsRef<str>) -> W {
        self.a("data-change", url.as_ref())
    }
    pub fn js(self, name: &str) -> W {
        self.a("data-js", name)
    }
    pub fn copy(self, text: &str, what: &str) -> W {
        self.a("data-copy", text).a("data-what", what)
    }

    pub fn into_html(self) -> Html {
        h!("{}", self)
    }

    fn icon_size(&self) -> i64 {
        if self.class.contains("small") { 16 } else { 20 }
    }
    fn classes(&self) -> String {
        format!("btn{}", self.class)
    }
}

impl Show for W {
    fn show(&self, out: &mut String) {
        let (attrs, yes) = (Html(self.attrs.clone()), |on: bool, word: &str| Html(if on { format!(" {word}") } else { String::new() }));
        let field = |x: Html| {
            h!(
                r#"<label class="field{}" style="{}">{}{}{}</label>"#,
                self.class,
                self.style,
                when(!self.label.0.is_empty(), || h!("<span>{}</span>", self.label)),
                x,
                when(!self.hint.is_empty(), || h!("<small>{}</small>", self.hint))
            )
        };
        let x = match self.kind {
            Kind::Button => h!(
                r#"<button type="button" class="{}" style="{}"{}>{}{}</button>"#,
                self.classes(),
                self.style,
                attrs,
                when(!self.icon.is_empty(), || icon(&self.icon, self.icon_size(), "")),
                self.label
            ),
            Kind::Input => field(h!(r#"<input name="{}" value="{}"{}>"#, self.name, self.value, attrs)),
            // a line break first: the browser drops one there
            Kind::Area => field(h!("<textarea rows=\"2\" name=\"{}\"{}>\n{}</textarea>", self.name, attrs, self.value)),
            Kind::Select => {
                let known = self.opts.iter().any(|(v, _)| *v == self.value);
                field(h!(
                    r#"<select name="{}"{}>{}{}</select>"#,
                    self.name,
                    attrs,
                    when(!known && !self.value.is_empty(), || h!(r#"<option value="{}" selected>{}</option>"#, self.value, self.value)),
                    each(&self.opts, |(v, l)| h!(r#"<option value="{}"{}>{}</option>"#, v, yes(*v == self.value, "selected"), l))
                ))
            }
            Kind::Combo => {
                // the same list always has the same id, so a page that did not change stays as it is
                let id = format!("l-{}-{}", self.name, &crate::util::sha256(format!("{:?}", self.opts).as_bytes())[..8]);
                field(h!(
                    r#"<input name="{}" value="{}" list="{}" autocomplete="off"{}><datalist id="{}">{}</datalist>"#,
                    self.name,
                    self.value,
                    id,
                    attrs,
                    id,
                    each(&self.opts, |(v, l)| h!(r#"<option value="{}">{}</option>"#, v, if l == v { "" } else { l.as_str() }))
                ))
            }
            Kind::Check | Kind::Switch => h!(
                r#"<label class="{}{}" style="{}"><input type="checkbox" name="{}" value="{}"{}{}><span>{}</span></label>"#,
                if self.kind == Kind::Check { "check" } else { "switch" },
                self.class,
                self.style,
                self.name,
                self.value,
                yes(self.on, "checked"),
                attrs,
                self.label
            ),
            Kind::Multi => h!(
                r#"<div class="field{}" style="{}"><span>{}</span><details class="menu multi" data-k="m-{}"><summary>{}</summary><div class="pop" popover="manual"{}>{}</div></details></div>"#,
                self.class,
                self.style,
                self.label,
                self.name,
                self.opts.iter().filter(|(v, _)| self.picked.contains(v)).map(|(_, l)| l.as_str()).collect::<Vec<_>>().join(", "),
                attrs,
                each(&self.opts, |(v, l)| h!(
                    r#"<label class="check"><input type="checkbox" name="{}" value="{}"{}><span>{}</span></label>"#,
                    self.name,
                    v,
                    yes(self.picked.contains(v), "checked"),
                    l
                ))
            ),
        };
        out.push_str(&x.0);
    }
}

/// Markdown written by people and agents. No raw HTML, only normal links, and only this PC's own pictures: a page must
/// not run code or load a picture from another address because an agent wrote it.
/// _ is never italics: send_report_rows stays as written.
pub fn markdown(text: &str) -> Html {
    let good = |u: &str| u.starts_with("http://") || u.starts_with("https://") || u.starts_with("mailto:") || (u.starts_with('/') && !u.starts_with("//"));
    let mut keep: Vec<bool> = vec![]; // for each open link or picture: does it stay one?
    let events = Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS).into_offset_iter().map(|(e, r)| {
        let under = text[r].starts_with('_');
        match e {
            Event::Html(x) | Event::InlineHtml(x) => Event::Text(x),
            Event::Start(Tag::Emphasis) | Event::End(TagEnd::Emphasis) if under => Event::Text("_".into()),
            Event::Start(Tag::Strong) | Event::End(TagEnd::Strong) if under => Event::Text("__".into()),
            Event::Start(Tag::Link { ref dest_url, .. }) => {
                keep.push(good(dest_url));
                if good(dest_url) { e } else { Event::Text("".into()) }
            }
            Event::Start(Tag::Image { ref dest_url, .. }) => {
                let ok = dest_url.starts_with("/uploads/");
                keep.push(ok);
                if ok { e.clone() } else { Event::Text(format!("(picture: {dest_url}) ").into()) }
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if keep.pop().unwrap_or(false) {
                    e
                } else {
                    Event::Text("".into())
                }
            }
            e => e,
        }
    });
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, events);
    Html(format!(r#"<div class="md">{}</div>"#, out.replace("<a href=\"http", "<a target=\"_blank\" rel=\"noopener noreferrer\" href=\"http")))
}

#[test]
fn escapes_and_markdown() {
    assert_eq!(h!("<b title=\"{}\">{}</b>{a:b}", "\"x\"", Html("<i>".into())).0, "<b title=\"&quot;x&quot;\"><i></b>{a:b}");
    let m = markdown("send_report_rows _a_ **b** <script>x</script> [l](javascript:alert) ![p](http://e/x.png) [ok](https://a.b)\n\n|a|b|\n|-|-|\n|1|2|").0;
    assert!(m.contains("send_report_rows _a_ <strong>b</strong> &lt;script&gt;") && m.contains("<table>"), "{m}");
    assert!(!m.contains("<script") && !m.contains("javascript:") && !m.contains("<img") && m.contains("href=\"https://a.b\""), "{m}");
}
