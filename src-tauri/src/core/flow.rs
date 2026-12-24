// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Turns a letter into plain building blocks for paper: paragraphs, pictures, lines and
//! tables. Only HTML that `html::clean` made is read here, so tags are well formed and
//! there is nothing dangerous left in it.

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub under: bool,
    pub strike: bool,
    /// Compared with ordinary text.
    pub scale: f32,
    pub color: Option<[u8; 3]>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Text {
    pub text: String,
    /// Where each style begins; the first is always at 0.
    pub styles: Vec<(usize, Style)>,
}

impl Text {
    pub fn plain(s: impl Into<String>) -> Self {
        Self { text: s.into(), styles: vec![(0, Style { scale: 1.0, ..Style::default() })] }
    }
    pub fn push(&mut self, s: &str, style: &Style) {
        if self.styles.last().is_none_or(|l| l.1 != *style) {
            self.styles.push((self.text.len(), style.clone()));
        }
        self.text.push_str(s);
    }
    fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
    fn trim_end(&mut self) {
        let n = self.text.trim_end().len();
        self.text.truncate(n);
        self.styles.retain(|s| s.0 < n.max(1));
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// `quote` is how many answers deep this is; `indent` counts list levels.
    Text {
        text: Text,
        align: Align,
        quote: u8,
        indent: u8,
        mark: Option<String>,
        tight: bool,
    },
    /// A picture of the message, by the address `html::clean` gave it, with its wished width.
    Picture {
        src: String,
        width: Option<f32>,
        quote: u8,
    },
    Rule,
    Table {
        rows: Vec<Vec<Text>>,
    },
}

fn entity(s: &str) -> (Option<char>, usize) {
    let Some(end) = s.get(..s.len().min(12)).and_then(|h| h.find(';')).or_else(|| s.find(';').filter(|e| *e < 12)) else {
        return (None, 0);
    };
    let name = &s[1..end];
    let c = match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "nbsp" => Some('\u{a0}'),
        _ => name.strip_prefix('#').and_then(|n| {
            let v = match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok(),
                None => n.parse().ok(),
            };
            v.and_then(char::from_u32)
        }),
    };
    (c, end + 1)
}

fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match entity(rest) {
            (Some(c), n) => {
                out.push(c);
                rest = &rest[n..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut at = 0;
    while let Some(p) = tag.get(at..)?.find(name) {
        let p = at + p;
        let before = tag[..p].ends_with(char::is_whitespace);
        if before && let Some(v) = tag[p + name.len()..].strip_prefix("=\"") {
            return Some(decode(&v[..v.find('"').unwrap_or(v.len())]));
        }
        at = p + name.len();
    }
    None
}

fn color(v: &str) -> Option<[u8; 3]> {
    let v = v.trim().to_lowercase();
    if let Some(h) = v.strip_prefix('#') {
        let d = |i: usize, n: usize| u8::from_str_radix(h.get(i..i + n)?, 16).ok();
        return match h.len() {
            3 => Some([d(0, 1)? * 17, d(1, 1)? * 17, d(2, 1)? * 17]),
            6 | 8 => Some([d(0, 2)?, d(2, 2)?, d(4, 2)?]),
            _ => None,
        };
    }
    if let Some(r) = v.strip_prefix("rgb") {
        let n: Vec<u8> = r
            .trim_start_matches(['a', '('])
            .split([',', ' ', ')'])
            .filter_map(|x| x.trim().parse::<f32>().ok())
            .map(|x| x.clamp(0.0, 255.0) as u8)
            .collect();
        return (n.len() >= 3).then(|| [n[0], n[1], n[2]]);
    }
    Some(match v.as_str() {
        "black" => [0, 0, 0],
        "red" => [200, 0, 0],
        "blue" => [0, 0, 200],
        "navy" | "darkblue" => [0, 0, 128],
        "green" => [0, 128, 0],
        "gray" | "grey" => [110, 110, 110],
        "purple" => [128, 0, 128],
        "maroon" | "darkred" => [128, 0, 0],
        "teal" => [0, 128, 128],
        _ => return None,
    })
}

/// Pale text was meant for a coloured background, which paper does not have.
fn readable(c: [u8; 3]) -> Option<[u8; 3]> {
    let light = 0.3 * f32::from(c[0]) + 0.59 * f32::from(c[1]) + 0.11 * f32::from(c[2]);
    (light < 150.0).then_some(c)
}

fn css<'a>(style: &'a str, name: &str) -> Option<&'a str> {
    style
        .split(';')
        .filter_map(|d| d.split_once(':'))
        .filter(|(n, _)| n.trim().eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim())
        .next_back()
}

struct Open {
    tag: String,
    style: Style,
    align: Align,
    hidden: bool,
}

#[derive(Default)]
struct Grid {
    rows: Vec<Vec<Text>>,
    /// Blocks the table would be without its grid.
    from: usize,
    simple: bool,
    cell: bool,
}

struct Maker<'a> {
    links: &'a [String],
    out: Vec<Block>,
    text: Text,
    open: Vec<Open>,
    quote: u8,
    lists: Vec<Option<u32>>,
    mark: Option<String>,
    pre: u32,
    grids: Vec<Grid>,
}

const FLOW: &[&str] = &[
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "ul",
    "ol",
    "li",
    "table",
    "tr",
    "td",
    "th",
    "pre",
    "center",
    "address",
    "article",
    "section",
    "header",
    "footer",
    "main",
    "aside",
    "nav",
    "figure",
    "figcaption",
    "dl",
    "dt",
    "dd",
    "caption",
    "tbody",
    "thead",
    "tfoot",
    "menu",
    "dir",
];

impl Maker<'_> {
    fn style(&self) -> Style {
        self.open.last().map_or(Style { scale: 1.0, ..Style::default() }, |o| o.style.clone())
    }
    fn align(&self) -> Align {
        self.open.last().map_or(Align::Start, |o| o.align)
    }
    fn flush(&mut self, tight: bool) {
        let mut text = std::mem::take(&mut self.text);
        if text.is_blank() {
            return;
        }
        text.trim_end();
        let indent = self.lists.len().min(6) as u8;
        self.out.push(Block::Text { text, align: self.align(), quote: self.quote, indent, mark: self.mark.take(), tight });
    }
    fn words(&mut self, s: &str) {
        if self.open.iter().any(|o| o.hidden) {
            return;
        }
        let s = decode(s);
        let style = self.style();
        if self.pre > 0 {
            self.text.push(&s, &style);
            return;
        }
        let mut one = String::with_capacity(s.len());
        let mut space = self.text.text.is_empty() || self.text.text.ends_with([' ', '\n']);
        for c in s.chars() {
            if matches!(c, ' ' | '\n' | '\r' | '\t') {
                if !space {
                    one.push(' ');
                }
                space = true;
            } else {
                one.push(c);
                space = false;
            }
        }
        if !one.is_empty() {
            self.text.push(&one, &style);
        }
    }

    fn start(&mut self, tag: &str, whole: &str) {
        let mut o = Open { tag: tag.to_owned(), style: self.style(), align: self.align(), hidden: false };
        let inline = attribute(whole, "style").unwrap_or_default();
        if FLOW.contains(&tag) {
            self.flush(matches!(tag, "div" | "li" | "td" | "tr" | "dt" | "dd"));
        }
        let s = &mut o.style;
        match tag {
            "b" | "strong" => s.bold = true,
            "i" | "em" | "cite" | "var" | "dfn" | "address" => s.italic = true,
            "u" | "ins" => s.under = true,
            "s" | "strike" | "del" => s.strike = true,
            "tt" | "code" | "kbd" | "samp" => s.mono = true,
            "small" | "sub" | "sup" => s.scale *= 0.85,
            "big" => s.scale *= 1.15,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                s.bold = true;
                s.scale = [1.6, 1.4, 1.2, 1.05, 1.0, 0.95][(tag.as_bytes()[1] - b'1') as usize];
            }
            "center" => o.align = Align::Center,
            "pre" => {
                s.mono = true;
                self.pre += 1;
            }
            "blockquote" => self.quote = (self.quote + 1).min(6),
            "ul" | "menu" | "dir" => self.lists.push(None),
            "ol" => self.lists.push(Some(attribute(whole, "start").and_then(|v| v.parse().ok()).unwrap_or(1))),
            "li" => {
                self.mark = Some(match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n = n.saturating_add(1);
                        format!("{}.", *n - 1)
                    }
                    _ => "•".into(),
                });
            }
            "a" => {
                let at = attribute(whole, "href").and_then(|h| h.strip_prefix("#link-").and_then(|n| n.parse::<usize>().ok()));
                s.link = at.and_then(|n| self.links.get(n)).cloned();
                if s.link.is_some() {
                    s.under = true;
                    s.color = Some([20, 70, 150]);
                }
            }
            "font" => {
                if let Some(c) = attribute(whole, "color").and_then(|c| color(&c)) {
                    s.color = readable(c);
                }
                if let Some(n) = attribute(whole, "size") {
                    let base = n.trim_start_matches(['+', '-']).parse::<i32>().unwrap_or(3);
                    let n = if n.starts_with('+') {
                        3 + base
                    } else if n.starts_with('-') {
                        3 - base
                    } else {
                        base
                    };
                    s.scale = [0.75, 0.75, 0.9, 1.0, 1.15, 1.4, 1.7, 2.0][n.clamp(0, 7) as usize];
                }
            }
            "table" => {
                let from = self.out.len();
                if let Some(g) = self.grids.last_mut() {
                    // A table inside a table is there for looks, so the outer one is too.
                    g.simple = false;
                }
                self.grids.push(Grid { rows: vec![], from, simple: true, cell: false });
            }
            "tr" => {
                if let Some(g) = self.grids.last_mut() {
                    g.rows.push(vec![]);
                }
            }
            "td" | "th" => {
                s.bold |= tag == "th";
                if let Some(g) = self.grids.last_mut() {
                    g.cell = true;
                    if attribute(whole, "colspan").is_some_and(|c| c != "1")
                        || attribute(whole, "rowspan").is_some_and(|c| c != "1")
                    {
                        g.simple = false;
                    }
                }
            }
            _ => {}
        }
        if let Some(v) = css(&inline, "font-weight") {
            o.style.bold = v == "bold" || v == "bolder" || v.parse::<u32>().is_ok_and(|n| n >= 600);
        }
        if let Some(v) = css(&inline, "font-style") {
            o.style.italic = v.contains("italic");
        }
        if let Some(v) = css(&inline, "text-decoration") {
            o.style.under |= v.contains("underline");
            o.style.strike |= v.contains("line-through");
        }
        if o.style.link.is_none()
            && let Some(c) = css(&inline, "color").and_then(color)
        {
            o.style.color = readable(c);
        }
        if let Some(px) = css(&inline, "font-size").and_then(points) {
            o.style.scale = (px / 11.0).clamp(0.7, 2.0);
        }
        if css(&inline, "display").is_some_and(|v| v.starts_with("none")) {
            o.hidden = true;
        }
        let side = attribute(whole, "align").or_else(|| css(&inline, "text-align").map(str::to_owned));
        if let Some(a) = side.filter(|_| tag != "table" && tag != "img") {
            o.align = match a.to_lowercase().as_str() {
                "center" => Align::Center,
                "right" | "end" => Align::End,
                _ => Align::Start,
            };
        }
        self.open.push(o);
    }

    fn end(&mut self, tag: &str) {
        let Some(at) = self.open.iter().rposition(|o| o.tag == tag) else { return };
        if FLOW.contains(&tag) {
            let from = self.out.len();
            self.flush(matches!(tag, "div" | "li" | "td" | "tr" | "dt" | "dd"));
            let made = self.out.len() > from;
            let last = self.out.len();
            match tag {
                "td" | "th" => {
                    if let Some(g) = self.grids.last_mut() {
                        g.cell = false;
                        // Everything since the last cell belongs to this one.
                        let kept: usize = g.rows.iter().flatten().filter(|t| !t.is_blank()).count();
                        let fresh = last - g.from.min(last);
                        let cell = if made && fresh == kept + 1 {
                            match self.out.last() {
                                Some(Block::Text { text, mark: None, .. }) => text.clone(),
                                _ => {
                                    g.simple = false;
                                    Text::default()
                                }
                            }
                        } else {
                            if fresh != kept {
                                g.simple = false;
                            }
                            Text::default()
                        };
                        if let Some(r) = g.rows.last_mut() {
                            r.push(cell);
                        }
                    }
                }
                "table" => {
                    if let Some(g) = self.grids.pop() {
                        let wide = g.rows.iter().map(Vec::len).max().unwrap_or(0);
                        let filled = g.rows.iter().filter(|r| r.iter().filter(|c| !c.is_blank()).count() > 1).count();
                        let long = g.rows.iter().flatten().any(|c| c.text.len() > 600);
                        if g.simple && (2..=9).contains(&wide) && filled >= 2 && !long && self.grids.is_empty() {
                            self.out.truncate(g.from);
                            let mut rows: Vec<_> = g.rows.into_iter().filter(|r| r.iter().any(|c| !c.is_blank())).collect();
                            for r in &mut rows {
                                r.resize(wide, Text::default());
                            }
                            self.out.push(Block::Table { rows });
                        }
                    }
                }
                "blockquote" => self.quote = self.quote.saturating_sub(1),
                "ul" | "ol" | "menu" | "dir" => {
                    self.lists.pop();
                }
                "pre" => self.pre = self.pre.saturating_sub(1),
                _ => {}
            }
        }
        self.open.truncate(at);
    }
}

fn points(v: &str) -> Option<f32> {
    let n: f32 = v.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%').trim().parse().ok()?;
    Some(if v.ends_with("pt") {
        n
    } else if v.ends_with("px") {
        n * 0.75
    } else if v.ends_with("em") {
        n * 11.0
    } else if v.ends_with('%') {
        n * 0.11
    } else {
        return None;
    })
}

/// `links` are the ones that `html::clean` numbered.
pub fn from_html(clean: &str, links: &[String]) -> Vec<Block> {
    // The style sheet stands in front and says nothing that paper needs.
    let body = clean.strip_prefix("<style>").and_then(|s| s.split_once("</style>")).map_or(clean, |s| s.1);
    let mut m = Maker {
        links,
        out: vec![],
        text: Text::default(),
        open: vec![],
        quote: 0,
        lists: vec![],
        mark: None,
        pre: 0,
        grids: vec![],
    };
    let mut rest = body;
    while let Some(at) = rest.find('<') {
        m.words(&rest[..at]);
        rest = &rest[at..];
        // A `>` inside an attribute value does not end the tag.
        let mut quoted = false;
        let Some(end) = rest.char_indices().find(|(_, c)| {
            quoted ^= *c == '"';
            *c == '>' && !quoted
        }) else {
            break;
        };
        let whole = &rest[1..end.0];
        rest = &rest[end.0 + 1..];
        if let Some(t) = whole.strip_prefix('/') {
            m.end(t.trim());
            continue;
        }
        let tag = whole.split([' ', '/', '\n', '\t']).next().unwrap_or("");
        match tag {
            "br" => {
                let s = m.style();
                m.text.push("\n", &s);
            }
            "hr" => {
                m.flush(false);
                m.out.push(Block::Rule);
            }
            "img" => {
                if let Some(src) = attribute(whole, "src") {
                    m.flush(false);
                    let width = attribute(whole, "width").and_then(|w| w.trim_end_matches("px").parse().ok());
                    m.out.push(Block::Picture { src, width, quote: m.quote });
                    if let Some(g) = m.grids.last_mut() {
                        g.simple = false;
                    }
                }
            }
            "wbr" | "col" => {}
            _ => {
                // Thousands of nested tags are an attack, not a letter.
                if m.open.len() < 512 {
                    m.start(tag, whole);
                }
            }
        }
    }
    m.words(rest);
    m.flush(false);
    m.out
}

/// Plain text, with its `>` marks turned into quote lines.
pub fn from_text(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    let mut now = String::new();
    let mut deep = 0u8;
    let mut put = |now: &mut String, deep: u8| {
        let t = std::mem::take(now);
        let t = t.trim_matches('\n').trim_end();
        if !t.trim().is_empty() {
            out.push(Block::Text { text: Text::plain(t), align: Align::Start, quote: deep, indent: 0, mark: None, tight: false });
        }
    };
    for line in text.lines() {
        let mut l = line;
        let mut d = 0u8;
        while let Some(r) = l.strip_prefix('>') {
            d = (d + 1).min(6);
            l = r.strip_prefix(' ').unwrap_or(r);
        }
        if d != deep || l.trim().is_empty() {
            put(&mut now, deep);
            deep = d;
        }
        if !l.trim().is_empty() {
            now.push_str(l);
            now.push('\n');
        }
    }
    put(&mut now, deep);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(h: &str) -> Vec<Block> {
        let s = super::super::html::clean(h, &|_| Some("http://loft.localhost/part/1/1/0".into()));
        from_html(&s.html, &s.links)
    }
    fn texts(b: &[Block]) -> Vec<&str> {
        b.iter()
            .filter_map(|b| match b {
                Block::Text { text, .. } => Some(text.text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn paragraphs_lists_quotes_and_links() {
        let b = make(
            "<p>Hello   <b>there</b>,<br>you &amp; me</p><ol start=3><li>one<li>two</ol>\
             <blockquote>said <a href='https://x.test/a?b=1&amp;c=2'>this</a></blockquote><hr><img src=cid:x width=40>",
        );
        assert_eq!(texts(&b), ["Hello there,\nyou & me", "one", "two", "said this"]);
        assert!(matches!(&b[1], Block::Text { mark: Some(m), indent: 1, .. } if m == "3."));
        let Block::Text { text, quote: 1, .. } = &b[3] else { panic!("{b:?}") };
        assert_eq!(text.styles[1].1.link.as_deref(), Some("https://x.test/a?b=1&c=2"));
        assert_eq!(b[4], Block::Rule);
        assert!(matches!(&b[5], Block::Picture { width: Some(w), .. } if *w == 40.0));
    }

    #[test]
    fn tables_with_facts_keep_their_grid_and_layout_tables_do_not() {
        let b = make("<table><tr><th>Item<th>Price</tr><tr><td>Flour<td>4.20</tr><tr><td><td>1</tr></table>after");
        let Block::Table { rows } = &b[0] else { panic!("{b:?}") };
        assert_eq!(rows.len(), 3);
        assert_eq!((rows[1][0].text.as_str(), rows[2][1].text.as_str()), ("Flour", "1"));
        assert_eq!(texts(&b), ["after"]);
        let b = make("<table><tr><td><table><tr><td>a<td>b</tr><tr><td>c<td>d</tr></table></td></tr></table>");
        assert_eq!(texts(&b), ["a", "b", "c", "d"]);
    }

    #[test]
    fn nothing_hostile_makes_it_fail() {
        for h in super::super::html::tests::HOSTILE {
            let _ = make(h);
        }
        let _ = make(&"<div><b>".repeat(20_000));
        let _ = make("<table><td>a</table></table></td><td>&#xFFFFFFFF; &;<p style=':;:'>");
        assert_eq!(texts(&from_text("a\nb\n\n> c\n>> d\ne")), ["a\nb", "c", "d", "e"]);
    }
}
