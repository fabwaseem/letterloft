// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Makes the HTML of a message safe to show. Mail is hostile until proven otherwise, so this
//! keeps only what is on a list of harmless things. The result holds no address on any
//! network at all: pictures come from the message itself and links become numbers that the
//! app looks up when the reader asks. The page that shows it has its own locks besides.
use ammonia::{Builder, UrlRelative};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

#[derive(Debug, Default, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Safe {
    pub html: String,
    /// Pictures and other things that would have been fetched from the internet.
    pub blocked: u32,
    /// Where each numbered link goes.
    pub links: Vec<String>,
}

const TAGS: &[&str] = &[
    "a",
    "abbr",
    "acronym",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "big",
    "blockquote",
    "br",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "dfn",
    "dir",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "font",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "main",
    "mark",
    "menu",
    "nav",
    "nobr",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];
/// Removed together with everything inside them.
const GONE: &[&str] = &[
    "script", "style", "title", "template", "noscript", "svg", "math", "object", "applet", "iframe", "frame", "frameset",
    "noframes", "noembed", "audio", "video", "canvas", "select", "textarea", "xml",
];
const EVERYWHERE: &[&str] = &[
    "align",
    "bgcolor",
    "border",
    "bordercolor",
    "class",
    "color",
    "dir",
    "height",
    "id",
    "lang",
    "nowrap",
    "style",
    "title",
    "valign",
    "width",
];
const PICTURES: &[&str] = &["png", "jpeg", "jpg", "pjpeg", "gif", "webp", "bmp", "x-ms-bmp"];

fn rules<'a>() -> Builder<'a> {
    let mut per: HashMap<&str, HashSet<&str>> = HashMap::new();
    let mut allow = |tag, list: &[&'static str]| {
        per.insert(tag, list.iter().copied().collect());
    };
    allow("a", &["href"]);
    allow("img", &["src", "alt", "hspace", "vspace"]);
    allow("font", &["face", "size"]);
    allow("table", &["cellpadding", "cellspacing", "rules", "frame", "summary"]);
    allow("td", &["colspan", "rowspan", "headers", "scope"]);
    allow("th", &["colspan", "rowspan", "headers", "scope"]);
    allow("col", &["span"]);
    allow("colgroup", &["span"]);
    allow("ol", &["start", "type", "reversed"]);
    allow("ul", &["type"]);
    allow("li", &["type", "value"]);
    allow("br", &["clear"]);
    allow("hr", &["size", "noshade"]);
    allow("blockquote", &["type"]);
    let mut b = Builder::empty();
    b.tags(TAGS.iter().copied().collect())
        .clean_content_tags(GONE.iter().copied().collect())
        .tag_attributes(per)
        .generic_attributes(EVERYWHERE.iter().copied().collect())
        .url_schemes(["http", "https", "mailto", "cid", "data"].into())
        .url_relative(UrlRelative::PassThrough)
        .link_rel(None)
        .id_prefix(Some("m-"))
        .strip_comments(true);
    b
}

/// `picture` gives the local address for a content id, if the message holds that picture.
pub fn clean(html: &str, picture: &dyn Fn(&str) -> Option<String>) -> Safe {
    let blocked = std::rc::Rc::new(std::cell::Cell::new(count_remote_css(html)));
    let links: std::rc::Rc<RefCell<Vec<String>>> = Default::default();
    let source = body_as_div(html);
    // Content ids are matched first, since the filter below may not borrow the closure.
    let mut local: HashMap<String, String> = HashMap::new();
    for id in content_ids(&source) {
        if let Some(url) = picture(&id) {
            local.insert(id, url);
        }
    }
    let state = Shared { blocked: blocked.clone(), links: links.clone(), local };
    let mut b = rules();
    let state = SendCell(state);
    b.attribute_filter(move |tag, name, value| filter(state.get(), tag, name, value).map(Into::into));
    let body = b.clean(&source).to_string();
    let css = styles(html);
    let html = if css.is_empty() { body } else { format!("<style>{css}</style>{body}") };
    drop(b);
    Safe { html, blocked: blocked.get(), links: links.take() }
}

struct Shared {
    blocked: std::rc::Rc<std::cell::Cell<u32>>,
    links: std::rc::Rc<RefCell<Vec<String>>>,
    local: HashMap<String, String>,
}
/// The filter type asks for thread safety, but a builder lives and dies inside `clean`.
struct SendCell<T>(T);
// SAFETY: the value never leaves the thread that made it; see `clean`.
unsafe impl<T> Send for SendCell<T> {}
// SAFETY: as above.
unsafe impl<T> Sync for SendCell<T> {}
impl<T> SendCell<T> {
    fn get(&self) -> &T {
        &self.0
    }
}

fn filter(s: &Shared, tag: &str, name: &str, value: &str) -> Option<String> {
    let v = value.trim();
    match (tag, name) {
        ("a", "href") => {
            if let Some(id) = v.strip_prefix('#') {
                return Some(format!("#m-{}", id.replace(['"', '<', '>'], "")));
            }
            let low = v.to_ascii_lowercase();
            let v = if low.starts_with("www.") { format!("http://{v}") } else { v.to_owned() };
            let low = v.to_ascii_lowercase();
            if !["http://", "https://", "mailto:"].iter().any(|p| low.starts_with(p)) {
                return None;
            }
            let mut l = s.links.borrow_mut();
            if l.len() >= 20_000 {
                return None;
            }
            l.push(v.chars().filter(|c| !c.is_control()).collect());
            Some(format!("#link-{}", l.len() - 1))
        }
        ("img", "src") => {
            let low = v.get(..v.len().min(64)).unwrap_or("").to_ascii_lowercase();
            if low.starts_with("cid:") {
                return s.local.get(&unescape(&v[4..])).cloned();
            }
            if let Some(kind) = low.strip_prefix("data:image/") {
                let ok = PICTURES.iter().any(|p| kind.strip_prefix(p).is_some_and(|r| r.starts_with(";base64,")));
                return ok.then(|| v.to_owned());
            }
            if low.contains("//") {
                s.blocked.set(s.blocked.get() + 1);
            }
            None
        }
        (_, "style") => Some(declarations(value)).filter(|v| !v.is_empty()),
        _ => Some(value.to_owned()),
    }
}

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn content_ids(html: &str) -> Vec<String> {
    let mut out = vec![];
    for (at, _) in html.match_indices("cid:").chain(html.match_indices("CID:")).take(5000) {
        let rest = &html[at + 4..];
        let end = rest.find(['"', '\'', '>', ' ', ')', '\r', '\n']).unwrap_or(rest.len());
        out.push(unescape(&rest[..end].replace("&amp;", "&")));
    }
    out
}

fn count_remote_css(html: &str) -> u32 {
    let low = html.to_ascii_lowercase();
    let urls = low.match_indices("url(").filter(|(at, _)| {
        let v = low[at + 4..].trim_start_matches(['"', '\'', ' ']);
        v.starts_with("http") || v.starts_with("//")
    });
    let backgrounds = low.match_indices("background=").filter(|(at, _)| {
        let v = low[at + 11..].trim_start_matches(['"', '\'']);
        v.starts_with("http") || v.starts_with("//")
    });
    (urls.count() + backgrounds.count()) as u32
}

/// Cleaning drops the body tag, and with it the colours of the whole message.
fn body_as_div(html: &str) -> String {
    let low = html.to_ascii_lowercase();
    let Some(at) = low.find("<body") else { return html.to_owned() };
    let Some(end) = low[at..].find('>').map(|e| at + e) else { return html.to_owned() };
    let mut style = String::new();
    for (name, css) in [("bgcolor=", "background-color"), ("text=", "color")] {
        if let Some(p) = low[at..end].find(name) {
            let v: String = html[at + p + name.len()..end]
                .trim_start_matches(['"', '\''])
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '#')
                .collect();
            if !v.is_empty() {
                style.push_str(&format!("{css}:{v};"));
            }
        }
    }
    let attrs = &html[at + 5..end];
    if low[at..end].contains("style=") {
        style.clear();
    }
    let extra = if style.is_empty() { String::new() } else { format!(" style=\"{style}\"") };
    format!("{}<div class=\"mail-body\"{extra} {attrs}>{}", &html[..at], &html[end + 1..])
}

/// The contents of all `<style>` elements, cleaned.
fn styles(html: &str) -> String {
    let low = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut at = 0;
    while let Some(s) = low[at..].find("<style").map(|s| at + s) {
        let Some(open) = low[s..].find('>').map(|o| s + o + 1) else { break };
        let end = low[open..].find("</style").map_or(html.len(), |e| open + e);
        out.push_str(&stylesheet(&html[open..end]));
        at = end;
        if out.len() > 1 << 20 {
            break;
        }
    }
    out
}

/// Keeps ordinary rules and screen media blocks, with every declaration checked.
pub fn stylesheet(css: &str) -> String {
    let css = without_comments(css).replace("<!--", " ").replace("-->", " ");
    let mut out = String::new();
    rules_in(&css, 0, &mut out);
    out
}

fn rules_in(css: &str, depth: usize, out: &mut String) {
    let mut rest = css;
    while let Some(open) = rest.find(['{', ';']) {
        let head = rest[..open].trim();
        if rest.as_bytes()[open] == b';' {
            // Statements such as `@import` have no block and are never wanted.
            rest = &rest[open + 1..];
            continue;
        }
        let mut level = 0usize;
        let close = rest[open..].char_indices().find_map(|(i, c)| {
            match c {
                '{' => level += 1,
                '}' => level -= 1,
                _ => {}
            }
            (level == 0).then_some(open + i)
        });
        let close = close.unwrap_or(rest.len());
        let inner = &rest[open + 1..close];
        let plain = !head.is_empty() && !head.contains(['<', '\\', '"', '\'', '{', '}']) && head.len() < 4000;
        if head.starts_with('@') {
            if plain && depth < 3 && head.to_ascii_lowercase().starts_with("@media") {
                out.push_str(head);
                out.push('{');
                rules_in(inner, depth + 1, out);
                out.push('}');
            }
        } else if plain {
            let d = declarations(inner);
            if !d.is_empty() {
                // The body tag became an ordinary element, so its rules must follow it.
                for (i, one) in head.split(',').enumerate() {
                    let one = one.trim();
                    if i > 0 {
                        out.push(',');
                    }
                    let low = one.to_ascii_lowercase();
                    out.push_str(if low == "body" || low == "html" { ".mail-body" } else { one });
                }
                out.push('{');
                out.push_str(&d);
                out.push('}');
            }
        }
        rest = rest.get(close + 1..).unwrap_or("");
    }
}

fn without_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(a) = rest.find("/*") {
        out.push_str(&rest[..a]);
        rest = rest[a + 2..].find("*/").map_or("", |b| &rest[a + 2 + b + 2..]);
    }
    out.push_str(rest);
    out
}

static BANNED: LazyLock<Vec<&str>> = LazyLock::new(|| {
    vec![
        "url(",
        "image(",
        "image-set",
        "expression",
        "\\",
        "@",
        "<",
        "javascript:",
        "element(",
        "src(",
        "{",
        "}",
        "attr(",
        "cross-fade",
    ]
});

/// A list of `name: value` pairs without anything that could load, run or cover the app.
fn declarations(css: &str) -> String {
    let css = without_comments(css);
    let mut out = String::new();
    for d in css.split(';') {
        let Some((name, value)) = d.split_once(':') else { continue };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        let low = value.to_ascii_lowercase();
        let word = !name.is_empty() && name.bytes().all(|c| c.is_ascii_lowercase() || c == b'-');
        if !word
            || name.starts_with("--")
            || matches!(name.as_str(), "behavior" | "-moz-binding" | "src" | "cursor")
            || (name == "position" && !matches!(low.as_str(), "relative" | "static"))
            || BANNED.iter().any(|b| low.contains(b))
            || low.chars().any(char::is_control) && low.contains('\0')
        {
            continue;
        }
        out.push_str(&name);
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    out
}

/// The words of an HTML message, for searching, previews and plain reading.
pub fn to_text(html: &str) -> String {
    let low = html.to_ascii_lowercase();
    let mut kept = String::with_capacity(html.len());
    let mut at = 0;
    // Style and script text is not something anyone wrote to be read.
    while at < html.len() {
        let next = ["<style", "<script", "<title", "<xml"]
            .iter()
            .filter_map(|t| low[at..].find(t).map(|p| (at + p, *t)))
            .min_by_key(|x| x.0);
        let Some((start, tag)) = next else { break };
        kept.push_str(&html[at..start]);
        let end = format!("</{}", &tag[1..]);
        at = low[start..].find(&end).map_or(html.len(), |e| {
            let e = start + e;
            low[e..].find('>').map_or(html.len(), |g| e + g + 1)
        });
    }
    kept.push_str(html.get(at..).unwrap_or(""));
    mail_parser::html_to_text(&kept)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn c(h: &str) -> Safe {
        clean(h, &|id| (id == "pic@1").then(|| "http://loft.localhost/part/1/0".into()))
    }

    /// Every way we know of that mail tries to run code, phone home or fool the reader.
    pub const HOSTILE: &[&str] = &[
        "<script>fetch('http://evil.test/a')</script>",
        "<img src=x onerror=alert(1)>",
        "<svg onload=alert(1)><image href='http://evil.test/s.svg'/></svg>",
        "<math><mtext><table><mglyph><style><img src=x onerror=alert(1)></style></mglyph></table></mtext></math>",
        "<iframe src='http://evil.test'></iframe><frameset><frame src='http://evil.test'></frameset>",
        "<object data='http://evil.test/o'></object><embed src='http://evil.test/e'>",
        "<link rel=stylesheet href='http://evil.test/c.css'><link rel=dns-prefetch href='//evil.test'>",
        "<meta http-equiv=refresh content='0;url=http://evil.test'>",
        "<base href='http://evil.test/'><a href='x'>rel</a>",
        "<form action='http://evil.test'><input name=p><button>Go</button></form>",
        "<style>@import 'http://evil.test/i.css'; body{background:url(http://evil.test/b.png)}</style>",
        "<style>@font-face{font-family:x;src:url(http://evil.test/f)} p{font-family:x}</style>",
        "<style>p{background:\\75 rl(http://evil.test/esc)}</style>",
        "<style>p{color:red}</style ><img src='http://evil.test/after'>",
        "<style>a{}/*</style><img src=x onerror=alert(1)>*/</style>",
        "<div style=\"background:url('http://evil.test/i')\">x</div>",
        "<div style='background-image:image-set(\"http://evil.test/s\" 1x)'>x</div>",
        "<div style='width:expression(alert(1));behavior:url(#x)'>x</div>",
        "<div style='position:fixed;top:0;left:0;width:9999px'>cover</div>",
        "<table background='http://evil.test/t'><tr><td background=//evil.test/td>x</table>",
        "<img src='http://evil.test/pixel.gif' width=1 height=1><img srcset='http://evil.test/2x 2x'>",
        "<img src='//evil.test/p'><img src='\\\\evil.test\\share\\p.png'><img src='file:///c:/x.png'>",
        "<a href='javascript:alert(1)'>j</a><a href='java&#10;script:alert(1)'>j</a><a href='data:text/html,<script>1</script>'>d</a>",
        "<a href='vbscript:x'>v</a><a href='file://evil.test/x'>f</a><a href='ms-msdt:/id'>m</a>",
        "<video src='http://evil.test/v' poster='http://evil.test/p'></video><audio src='http://evil.test/a'></audio>",
        "<img src='data:image/svg+xml;base64,PHN2Zz4='><input type=image src='http://evil.test/i'>",
        "<noscript><img src='http://evil.test/n'></noscript><template><img src='http://evil.test/t'></template>",
        "<!--[if gte mso 9]><xml><v:background fill='http://evil.test/v'/></xml><![endif]-->",
        "<a href='http://real.test' ping='http://evil.test/ping' target=_blank>p</a>",
        "<bgsound src='http://evil.test/b'><isindex><marquee onstart=alert(1)>m</marquee>",
        "<body onload=alert(1) background='http://evil.test/bg' style='background:url(//evil.test/z)'>b</body>",
        "<div id=x name=querySelector onclick=alert(1) contenteditable autofocus onfocus=alert(1)>x</div>",
    ];

    #[test]
    fn hostile_mail_is_harmless() {
        for h in HOSTILE {
            let s = c(h).html.to_ascii_lowercase();
            for bad in [
                "evil.test",
                "script",
                "alert",
                "onerror",
                "onload",
                "onclick",
                "onfocus",
                "url(",
                "@import",
                "@font-face",
                "<iframe",
                "<object",
                "<embed",
                "<form",
                "<input",
                "<meta",
                "<link",
                "<base",
                "<svg",
                "<math",
                "srcset",
                "fixed",
                "file:",
                "ping",
                "contenteditable",
                "name=",
                "background=",
            ] {
                assert!(!s.contains(bad), "{bad:?} survived in {s:?} from {h:?}");
            }
        }
        let all = c(&HOSTILE.concat()).html;
        assert!(!all.contains("evil.test") && !all.contains("alert"));
    }

    #[test]
    fn ordinary_mail_keeps_its_look() {
        let s = c(
            "<html><head><title>T</title><style>body{color:#333} .a,td{padding:4px;background:url(http://x/y)} @media screen{p{margin:0}}</style></head>\
            <body bgcolor=\"#ffeecc\"><p class=a style=\"font-size:12px;color:red\">Hi <img src=\"cid:pic%401\" alt=cat>\
            <a href=\"https://example.org/?a=1&amp;b=2\">site</a><a href='#top'>up</a><font color=blue face=Arial>f</font></p></body></html>",
        );
        assert!(s.html.contains(".mail-body{color:#333;}"), "{}", s.html);
        assert!(s.html.contains(".a,td{padding:4px;}"));
        assert!(s.html.contains("@media screen{p{margin:0;}}"));
        assert!(s.html.contains("background-color:#ffeecc"));
        assert!(s.html.contains("src=\"http://loft.localhost/part/1/0\""));
        assert!(s.html.contains("href=\"#link-0\"") && s.html.contains("href=\"#m-top\""));
        assert!(!s.html.contains(">T<") && !s.html.contains("example.org"));
        assert_eq!(s.links, ["https://example.org/?a=1&b=2"]);
        assert_eq!(s.blocked, 1);
    }

    #[test]
    fn words_come_out_of_html() {
        let t = to_text("<style>p{color:red}</style><p>One &amp; two</p><script>x()</script><p>three<br>four</p>");
        assert_eq!(t.split_whitespace().collect::<Vec<_>>().join(" "), "One & two three four");
    }
}
