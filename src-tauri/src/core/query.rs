// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! The search box. People type words, and those who like can add filters such as
//! `from:ann before:2004 "exact words" -newsletter`.
use super::danger::Sort;
use super::dates;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Query {
    /// The words for the full-text index, in its own language. Empty when there are none.
    pub words: String,
    /// The same for the index of attachments, or none when a filter cannot apply there.
    pub file_words: Option<String>,
    /// Words that must be in one part of a letter, such as its sender.
    pub parts: String,
    /// Words to exclude, as an index query of its own.
    pub without: String,
    /// Seconds since 1970: from this moment, and before that one.
    pub after: Option<i64>,
    pub before: Option<i64>,
    pub folder: Vec<String>,
    pub archive: Vec<String>,
    pub attached: Option<bool>,
    pub sort: Option<Sort>,
    pub file_name: Vec<String>,
    pub larger: Option<u64>,
    pub smaller: Option<u64>,
    pub starred: bool,
    pub unread: bool,
    pub risky: bool,
    /// Words to mark in the text.
    pub marks: Vec<String>,
    /// What could not be understood, as a sentence.
    pub problem: Option<String>,
}

impl Query {
    pub fn is_empty(&self) -> bool {
        *self
            == Self {
                marks: self.marks.clone(),
                problem: self.problem.clone(),
                file_words: self.file_words.clone(),
                ..Self::default()
            }
    }
}

#[derive(Debug)]
struct Token {
    text: String,
    quoted: bool,
    minus: bool,
    field: Option<String>,
}

fn tokens(s: &str) -> Vec<Token> {
    let mut out = vec![];
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_whitespace() || c[i] == '(' || c[i] == ')' {
            i += 1;
            continue;
        }
        let mut t = Token { text: String::new(), quoted: false, minus: false, field: None };
        if c[i] == '-' && c.get(i + 1).is_some_and(|n| !n.is_whitespace()) {
            t.minus = true;
            i += 1;
        }
        let mut quotes = false;
        while i < c.len() && (quotes || !(c[i].is_whitespace() || c[i] == '(' || c[i] == ')')) {
            match c[i] {
                '"' | '“' | '”' => {
                    quotes = !quotes;
                    t.quoted = true;
                }
                ':' if !quotes && t.field.is_none() && !t.quoted && is_field(&t.text) => {
                    t.field = Some(std::mem::take(&mut t.text).to_lowercase());
                }
                x => t.text.push(x),
            }
            i += 1;
        }
        out.push(t);
    }
    out
}

fn is_field(s: &str) -> bool {
    matches!(
        s.to_lowercase().as_str(),
        "from"
            | "to"
            | "cc"
            | "subject"
            | "before"
            | "after"
            | "on"
            | "in"
            | "folder"
            | "archive"
            | "has"
            | "is"
            | "type"
            | "filename"
            | "file"
            | "larger"
            | "smaller"
            | "label"
            | "year"
    )
}

/// The words of a piece of text, split exactly as the index splits them.
pub fn split_words(s: &str) -> Vec<String> {
    spread(s).split(|c: char| !c.is_alphanumeric() && !is_mark(c)).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{900}'..='\u{DFF}' | '\u{610}'..='\u{61A}' | '\u{64B}'..='\u{65F}')
}

fn cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
        | '\u{AC00}'..='\u{D7AF}' | '\u{20000}'..='\u{2FFFF}' | '\u{0E00}'..='\u{0E7F}')
}

/// Prepares text for the index: scripts written without spaces are split into single signs,
/// and long runs such as encoded data are left out.
pub fn spread(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = 0;
    let mut start = 0;
    for c in s.chars() {
        if cjk(c) {
            out.push(' ');
            out.push(c);
            out.push(' ');
            run = 0;
            start = out.len();
            continue;
        }
        if c.is_alphanumeric() {
            run += 1;
            if run == 65 {
                out.truncate(start);
            }
            if run >= 65 {
                continue;
            }
        } else {
            run = 0;
        }
        out.push(if c == '\0' { ' ' } else { c });
        if run == 0 {
            start = out.len();
        }
    }
    out
}

/// A phrase in the index's language, or none if there is nothing in it to look for.
fn phrase(text: &str, prefix: bool) -> Option<String> {
    let star = prefix || text.ends_with('*');
    let w = split_words(text);
    (!w.is_empty()).then(|| format!("\"{}\"{}", w.join(" "), if star { "*" } else { "" }))
}

/// A day, month or year, as its first second and the first second after it.
pub fn period(s: &str) -> Option<(i64, i64)> {
    let parts: Vec<&str> = s.split(['-', '/', '.']).collect();
    let n: Vec<i32> = parts.iter().map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let day = |y: i32, m: i32, d: i32| {
        let ok = (1900..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d);
        ok.then(|| dates::midnight(y, m as u32, d as u32))
    };
    match n[..] {
        [y] => Some((day(y, 1, 1)?, day(y + 1, 1, 1)?)),
        [y, m] if y > 31 => Some((day(y, m, 1)?, if m == 12 { day(y + 1, 1, 1)? } else { day(y, m + 1, 1)? })),
        [y, m, d] if y > 31 => day(y, m, d).map(|a| (a, a + 86_400)),
        _ => None,
    }
}

fn size(s: &str) -> Option<u64> {
    let s = s.to_lowercase();
    let at = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    let n: f64 = s[..at].parse().ok()?;
    let by = match s[at..].trim() {
        "" | "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1_048_576.0,
        "g" | "gb" => 1_073_741_824.0,
        _ => return None,
    };
    Some((n * by) as u64)
}

/// `typing` is true while the last word may be unfinished, so that its start is enough.
pub fn parse(s: &str, typing: bool) -> Query {
    let mut q = Query::default();
    let all = tokens(s);
    let last = all.len();
    let typing = typing && !s.ends_with(char::is_whitespace);
    let (mut want, mut files, mut without): (Vec<String>, Vec<String>, Vec<String>) = Default::default();
    let mut parts: Vec<String> = vec![];
    let mut last_part = false;
    let mut or_next = false;
    let mut wrong = vec![];
    for (i, t) in all.into_iter().enumerate() {
        if t.field.is_none() && !t.quoted && t.text == "OR" {
            or_next = !want.is_empty() || !parts.is_empty();
            continue;
        }
        if t.field.is_none() && !t.quoted && t.text == "AND" {
            continue;
        }
        let prefix = typing && i + 1 == last && !t.quoted;
        let field = t.field.as_deref().unwrap_or("");
        if t.text.trim().is_empty() {
            continue;
        }
        let mut span = |what: fn(&mut Query, i64, i64)| match period(t.text.trim()) {
            Some((a, b)) => what(&mut q, a, b),
            None => wrong.push(format!("“{}” is not a date. Write 2004, 2004-03 or 2004-03-12.", t.text)),
        };
        let column = match field {
            "" => None,
            "from" => Some("sender"),
            "to" | "cc" => Some("recipients"),
            "subject" => Some("subject"),
            "label" => Some("labels"),
            "before" => {
                span(|q, a, _| q.before = Some(a));
                continue;
            }
            "after" => {
                span(|q, a, _| q.after = Some(a));
                continue;
            }
            "on" | "year" => {
                span(|q, a, b| (q.after, q.before) = (Some(a), Some(b)));
                continue;
            }
            "in" | "folder" => {
                q.folder.push(t.text.to_lowercase());
                continue;
            }
            "archive" => {
                q.archive.push(t.text.to_lowercase());
                continue;
            }
            "filename" | "file" => {
                q.file_name.push(t.text.to_lowercase());
                continue;
            }
            "larger" | "smaller" => {
                match size(&t.text) {
                    Some(n) if field == "larger" => q.larger = Some(n),
                    Some(n) => q.smaller = Some(n),
                    None => wrong.push(format!("“{}” is not a size. Write 500kb or 2mb.", t.text)),
                }
                continue;
            }
            "has" | "is" | "type" => {
                match t.text.to_lowercase().trim_end_matches('s') {
                    "attachment" | "file" => q.attached = Some(!t.minus),
                    "picture" | "image" | "photo" => q.sort = Some(Sort::Picture),
                    "pdf" => q.sort = Some(Sort::Pdf),
                    "document" | "doc" | "word" => q.sort = Some(Sort::Document),
                    "sheet" | "spreadsheet" | "excel" => q.sort = Some(Sort::Sheet),
                    "slide" | "presentation" | "powerpoint" => q.sort = Some(Sort::Slides),
                    "video" | "audio" | "media" | "mu" => q.sort = Some(Sort::Media),
                    "zip" => q.sort = Some(Sort::Zip),
                    "starred" | "star" | "marked" => q.starred = true,
                    "unread" => q.unread = true,
                    "risky" | "dangerou" => q.risky = true,
                    _ => wrong.push(format!("“{field}:{}” is not a filter Letterloft knows.", t.text)),
                }
                continue;
            }
            _ => None,
        };
        let Some(p) = phrase(&t.text, prefix) else { continue };
        let clause = column.map_or_else(|| p.clone(), |c| format!("{c} : {p}"));
        if t.minus {
            without.push(clause);
            continue;
        }
        q.marks.extend(if t.quoted { vec![t.text.trim().to_owned()] } else { split_words(&t.text) });
        let part = column.is_some();
        if or_next && part != last_part {
            // One of two kinds of thing: only the letters themselves can answer that.
            let before = if part { want.pop() } else { parts.pop() };
            files.truncate(want.len());
            parts.extend(before.map(|b| format!("({b} OR {clause})")));
            last_part = true;
            or_next = false;
            continue;
        }
        let to = if part { &mut parts } else { &mut want };
        if or_next && let Some(prev) = to.last_mut() {
            *prev = format!("({prev} OR {clause})");
            if !part && let Some(f) = files.last_mut() {
                *f = format!("({f} OR {p})");
            }
        } else {
            to.push(clause);
            if !part {
                files.push(p);
            }
        }
        last_part = part;
        or_next = false;
    }
    q.words = want.join(" AND ");
    q.parts = parts.join(" AND ");
    q.file_words = (!files.is_empty()).then(|| files.join(" AND "));
    q.without = without.join(" OR ");
    q.problem = wrong.into_iter().next();
    q
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_filters() {
        let q = parse("invoice \"rye flour\" from:ann@x.org -news before:2004-03 has:pdf", false);
        assert_eq!(q.words, "\"invoice\" AND \"rye flour\"");
        assert_eq!(q.parts, "sender : \"ann x org\"");
        assert_eq!(q.file_words, Some(q.words.clone()));
        assert_eq!(q.without, "\"news\"");
        assert_eq!(q.before, Some(dates::midnight(2004, 3, 1)));
        assert_eq!(q.sort, Some(Sort::Pdf));
        assert_eq!(q.marks, ["invoice", "rye flour", "ann", "x", "org"]);
        assert!(parse("", true).is_empty() && !parse("is:starred", true).is_empty());
    }

    #[test]
    fn or_and_unfinished_words() {
        assert_eq!(parse("cat OR dog bir", true).words, "(\"cat\" OR \"dog\") AND \"bir\"*");
        assert_eq!(parse("cat ", true).words, "\"cat\"");
        assert_eq!(parse("don't", false).words, "\"don t\"");
        assert_eq!(parse("OR OR -", false).words, "");
    }

    #[test]
    fn hostile_input_stays_quoted() {
        for s in ["\"", "a\" OR b", "NEAR(a b)", "{x} : y", "a^2 *", "'; DROP TABLE fts;--", "subject:", "((("] {
            let w = parse(s, true).words;
            assert_eq!(w.matches('"').count() % 2, 0, "{w}");
            assert!(!w.contains(';'));
        }
        assert!(parse("before:soon", false).problem.unwrap().contains("not a date"));
    }

    #[test]
    fn other_scripts_are_split() {
        assert_eq!(parse("東京駅", false).words, "\"東 京 駅\"");
        assert_eq!(spread(&"x".repeat(100)).trim(), "");
        assert_eq!(spread(&format!("ab {} cd", "x".repeat(100))).split_whitespace().count(), 2);
    }

    #[test]
    fn periods() {
        assert_eq!(period("2004-12"), Some((dates::midnight(2004, 12, 1), dates::midnight(2005, 1, 1))));
        assert_eq!(period("2004-02-30x"), None);
        assert_eq!(period("12"), None);
        assert_eq!(size("1.5mb"), Some(1_572_864));
    }
}
