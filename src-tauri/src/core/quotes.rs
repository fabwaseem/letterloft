// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Letters inside letters. A reply usually carries the words it answers, in one of a few
//! dozen forms that mail programs have used over the years. This finds those words, who
//! wrote them and when, so that a letter nobody kept can still be read.
use super::dates;
use super::html;
use super::mail::{Mail, one_line};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Quote {
    /// 1 for the letter being answered, 2 for the one that answered, and so on.
    pub level: u8,
    pub name: String,
    pub address: String,
    pub subject: String,
    pub to: String,
    /// The time as written, as if it were UTC, and the other reading of a date such as 3/4.
    pub at: Option<i64>,
    pub or_at: Option<i64>,
    /// Minutes from UTC, when the quote says.
    pub zone: Option<i16>,
    pub text: String,
}
impl Quote {
    pub fn is_signed(&self) -> bool {
        !self.name.is_empty() || !self.address.is_empty()
    }
}

/// The writer's own words, and the letters quoted below them, newest first.
#[derive(Debug, Default)]
pub struct Parts {
    pub own: String,
    pub quotes: Vec<Quote>,
}

const MAX_LINES: usize = 60_000;
const MAX_QUOTES: usize = 60;

/// A message's text with quoted parts of its HTML marked the way plain text marks them.
pub fn source(m: &Mail) -> String {
    match (&m.text, &m.html) {
        (Some(t), _) if !t.trim().is_empty() => t.clone(),
        (_, Some(h)) => from_html(h),
        _ => String::new(),
    }
}

const OPEN: char = '\u{E0F1}';
const SHUT: char = '\u{E0F2}';
fn from_html(h: &str) -> String {
    let low = h.to_ascii_lowercase();
    if !low.contains("<blockquote") {
        return html::to_text(h);
    }
    let mut out = String::with_capacity(h.len() + 64);
    let mut at = 0;
    while let Some(p) = low[at..].find("blockquote").map(|p| p + at) {
        let shut = low[..p].ends_with("</");
        if !shut && !low[..p].ends_with('<') {
            out.push_str(&h[at..p + 10]);
            at = p + 10;
            continue;
        }
        out.push_str(&h[at..p - if shut { 2 } else { 1 }]);
        out.push_str("<br>");
        out.push(if shut { SHUT } else { OPEN });
        out.push_str("<br>");
        at = low[p..].find('>').map_or(h.len(), |e| p + e + 1);
    }
    out.push_str(&h[at..]);
    let mut depth = 0usize;
    let mut text = String::with_capacity(out.len());
    for line in html::to_text(&out).lines() {
        let mut rest = line;
        while let Some(p) = rest.find([OPEN, SHUT]) {
            if !rest[..p].trim().is_empty() {
                put(&mut text, depth, rest[..p].trim());
            }
            let c = rest[p..].chars().next().unwrap_or(OPEN);
            depth = if c == OPEN { (depth + 1).min(40) } else { depth.saturating_sub(1) };
            rest = &rest[p + c.len_utf8()..];
        }
        if line.is_empty() || !rest.trim().is_empty() {
            put(&mut text, depth, rest);
        }
    }
    text
}
fn put(out: &mut String, depth: usize, line: &str) {
    for _ in 0..depth {
        out.push('>');
    }
    if depth > 0 && !line.is_empty() {
        out.push(' ');
    }
    out.push_str(line);
    out.push('\n');
}

/// How deep a line is quoted, and the line without its marks.
fn unmark(line: &str) -> (usize, &str) {
    let (mut depth, mut at) = (0, 0);
    let b = line.as_bytes();
    loop {
        let mut i = at;
        // `> >` and `>>` mean the same.
        if i < b.len() && b[i] == b' ' && (depth > 0 || b.len() > 1) {
            i += 1;
        }
        if i < b.len() && b[i] == b'>' {
            depth += 1;
            at = i + 1;
        } else {
            break;
        }
    }
    // Mbox files write `>From` for a plain line that begins with From.
    if depth == 1 && line.starts_with(">From ") {
        return (0, &line[1..]);
    }
    let rest = &line[at..];
    (depth, if depth > 0 { rest.strip_prefix(' ').unwrap_or(rest) } else { rest })
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    From,
    Date,
    To,
    Cc,
    Subject,
}
/// The words that mail programs in common languages put before the facts of a quoted letter.
fn field(line: &str) -> Option<(Field, &str)> {
    const NAMES: &[(Field, &[&str])] = &[
        (Field::From, &["from", "von", "de", "da", "van", "från", "fra", "od", "expéditeur", "发件人", "寄件者", "差出人"]),
        (
            Field::Date,
            &[
                "sent",
                "date",
                "gesendet",
                "datum",
                "envoyé",
                "enviado",
                "enviado el",
                "fecha",
                "data",
                "inviato",
                "verzonden",
                "skickat",
                "sendt",
                "wysłano",
                "发送时间",
                "日期",
                "寄件日期",
                "送信日時",
            ],
        ),
        (Field::To, &["to", "an", "à", "para", "a", "aan", "till", "til", "do", "收件人", "宛先"]),
        (Field::Cc, &["cc", "kopie", "copie", "kopia", "kopi", "dw", "抄送"]),
        (
            Field::Subject,
            &[
                "subject",
                "betreff",
                "objet",
                "asunto",
                "assunto",
                "oggetto",
                "onderwerp",
                "ämne",
                "emne",
                "temat",
                "主题",
                "主旨",
                "件名",
            ],
        ),
    ];
    let line = line.trim().trim_start_matches('*');
    let colon = line.char_indices().take(20).find(|(_, c)| matches!(c, ':' | '：'))?;
    let name = line[..colon.0].trim().trim_end_matches('*').trim().to_lowercase();
    let value = line[colon.0 + colon.1.len_utf8()..].trim().trim_start_matches('*').trim();
    NAMES.iter().find(|(_, n)| n.contains(&name.as_str())).map(|(f, _)| (*f, value))
}

/// `----- Original Message -----` and its relatives.
fn is_bar(line: &str) -> bool {
    let t = line.trim();
    if t.len() < 6 || !(t.starts_with("--") || t.starts_with("__") || t.starts_with("Begin forwarded")) {
        return false;
    }
    let low = t.trim_matches(['-', '_', ' ', ':']).to_lowercase();
    const BARS: &[&str] = &[
        "original message",
        "original appointment",
        "forwarded message",
        "begin forwarded message",
        "forwarded by",
        "reply message",
        "ursprüngliche nachricht",
        "originalnachricht",
        "original-nachricht",
        "weitergeleitete nachricht",
        "message d'origine",
        "message original",
        "message transféré",
        "mensaje original",
        "mensaje reenviado",
        "mensagem original",
        "messaggio originale",
        "messaggio inoltrato",
        "oorspronkelijk bericht",
        "doorgestuurd bericht",
        "ursprungligt meddelande",
        "wiadomość oryginalna",
    ];
    BARS.iter().any(|b| low.starts_with(b))
}

struct Open {
    parent: usize,
    marks: usize,
    quote: Quote,
    lines: Vec<String>,
}

pub fn split(text: &str) -> Parts {
    let lines: Vec<(usize, &str)> = text.lines().take(MAX_LINES).map(|l| unmark(l.trim_end())).collect();
    let mut all = vec![Open { parent: 0, marks: 0, quote: Quote::default(), lines: vec![] }];
    let mut top = 0;
    let mut i = 0;
    while i < lines.len() {
        let (marks, line) = lines[i];
        while all[top].marks > marks && top != 0 {
            top = all[top].parent;
        }
        if marks > all[top].marks {
            let found = attribution(&mut all[top].lines);
            // The same letter goes on after words written in between.
            let before = (0..all.len()).rev().find(|n| *n > 0 && all[*n].parent == top && all[*n].marks == marks);
            top = match (found, before) {
                (None, Some(b)) => b,
                (found, _) if all.len() <= MAX_QUOTES => {
                    let level = all[top].quote.level + 1;
                    all.push(Open { parent: top, marks, quote: Quote { level, ..found.unwrap_or_default() }, lines: vec![] });
                    all.len() - 1
                }
                _ => top,
            };
        }
        if let Some((quote, used)) = header(&lines[i..], marks)
            && all.len() <= MAX_QUOTES
        {
            let level = all[top].quote.level + 1;
            all.push(Open { parent: top, marks, quote: Quote { level, ..quote }, lines: vec![] });
            top = all.len() - 1;
            i += used;
            continue;
        }
        // Without marks, only the sentence itself shows where the older letter begins.
        if marks == all[top].marks
            && line.trim_end().ends_with([':', '：'])
            && all.len() <= MAX_QUOTES
            && lines.get(i + 1..).is_some_and(|r| r.iter().find(|l| !l.1.trim().is_empty()).is_some_and(|l| l.0 == marks))
        {
            all[top].lines.push(line.to_owned());
            let mut trial = all[top].lines.clone();
            if let Some(q) = attribution(&mut trial).filter(|q| q.at.is_some() && q.is_signed()) {
                all[top].lines = trial;
                let level = all[top].quote.level + 1;
                all.push(Open { parent: top, marks, quote: Quote { level, ..q }, lines: vec![] });
                top = all.len() - 1;
            }
            i += 1;
            continue;
        }
        all[top].lines.push(line.to_owned());
        i += 1;
    }
    let mut all = all.into_iter();
    let own = all.next().map(|o| join(&o.lines)).unwrap_or_default();
    let quotes = all
        .map(|o| Quote { text: join(&o.lines), ..o.quote })
        .filter(|q| q.text.chars().any(char::is_alphanumeric) || q.is_signed())
        .collect();
    Parts { own, quotes }
}

fn join(lines: &[String]) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for l in lines {
        if l.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(l);
    }
    out
}

/// Reads a block such as From, Sent, To, Subject. Gives how many lines it takes.
fn header(lines: &[(usize, &str)], marks: usize) -> Option<(Quote, usize)> {
    let same = |i: usize| lines.get(i).filter(|l| l.0 == marks).map(|l| l.1);
    let mut at = 0;
    let bar = is_bar(same(0)?);
    if bar {
        at = 1;
        while same(at).is_some_and(|l| l.trim().is_empty()) && at < 4 {
            at += 1;
        }
    } else if !matches!(field(same(0)?), Some((Field::From | Field::Date | Field::Subject, _))) {
        return None;
    }
    let (mut q, mut seen, mut last) = (Quote::default(), vec![], None);
    let begin = at;
    while let Some(l) = same(at) {
        match field(l) {
            // A header names each thing once.
            Some((f, v)) if !seen.contains(&f) => {
                seen.push(f);
                last = Some(f);
                match f {
                    Field::From => (q.name, q.address) = person(v),
                    Field::Date => (q.at, q.or_at, q.zone) = date(v),
                    Field::To => q.to = one_line(v, 200),
                    Field::Subject => q.subject = one_line(v, 300),
                    Field::Cc => {}
                }
            }
            // Long lists of people run on over several lines.
            _ if !l.trim().is_empty()
                && matches!(last, Some(Field::To | Field::Cc))
                && (l.contains('@') || l.contains(';') || l.contains("(E-mail)"))
                && at - begin < 40 => {}
            // Some programs quoted the whole technical header.
            _ if !seen.is_empty() && at - begin < 60 && technical(l) => {}
            _ => break,
        }
        at += 1;
    }
    let enough = seen.contains(&Field::From)
        && (seen.contains(&Field::Date) || seen.contains(&Field::Subject))
        && seen.len() >= if bar { 2 } else { 3 };
    if enough {
        return Some((q, at));
    }
    bar.then_some((Quote::default(), begin))
}

fn technical(line: &str) -> bool {
    line.split_once(':').is_some_and(|(n, _)| {
        let n = n.trim().to_ascii_lowercase();
        n.starts_with("x-")
            || n.starts_with("content-")
            || matches!(
                n.as_str(),
                "mime-version" | "reply-to" | "message-id" | "return-path" | "received" | "importance" | "attachments"
            )
    })
}

/// Takes `On 3 May 2009 at 10:15, Ann <ann@x> wrote:` off the end of the lines above a quote.
fn attribution(lines: &mut Vec<String>) -> Option<Quote> {
    let last = lines.iter().rposition(|l| !l.trim().is_empty())?;
    if lines.len() - last > 3 {
        return None;
    }
    let end = lines[last].trim_end();
    if !end.ends_with([':', '：', '>']) && !WROTE.iter().any(|w| end.to_lowercase().ends_with(w)) {
        return None;
    }
    // The sentence may have been wrapped, so the shortest whole one is taken.
    let mut best = None;
    for n in 1..=4.min(last + 1) {
        let from = last + 1 - n;
        if lines[from].trim().is_empty() {
            break;
        }
        let s = lines[from..=last].iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
        if s.len() > 500 {
            break;
        }
        if let Some(q) = sentence(&s) {
            let full = q.at.is_some() && q.is_signed();
            best = Some((from, q));
            if full {
                break;
            }
        }
    }
    let (from, q) = best?;
    lines.truncate(from);
    Some(q)
}

const WROTE: &[&str] = &[
    "wrote",
    "writes",
    "said",
    "schrieb",
    "a écrit",
    "écrit",
    "escribió",
    "escreveu",
    "ha scritto",
    "scrisse",
    "schreef",
    "skrev",
    "napisał",
    "napisał(a)",
    "写道",
    "のメール",
];
fn sentence(s: &str) -> Option<Quote> {
    let low = s.to_lowercase();
    let wrote = WROTE.iter().filter_map(|w| low.find(w).map(|p| (p, w.len()))).min();
    let body = s.trim_end_matches([':', '：', ' ']);
    let mut q = Quote::default();
    (q.at, q.or_at, q.zone) = date(body);
    if wrote.is_none() && !(q.at.is_some() && body.contains('@')) {
        return None;
    }
    // What is left when the date and the verb are taken out is the name.
    if let Some(open) = body.rfind('<')
        && let Some(len) = body[open..].find('>')
        && body[open..open + len].contains('@')
    {
        q.address = clean_address(&body[open + 1..open + len]);
        q.name = name_before(&body[..open]);
    } else if let Some((p, n)) =
        wrote.filter(|w| s.is_char_boundary(w.0) && s.is_char_boundary((w.0 + w.1).min(s.len())) && low.len() == s.len())
    {
        // German and others put the name after the verb.
        let after = s[(p + n).min(s.len())..].trim_matches([':', '：', ' ', ',']);
        let before = name_before(&s[..p]);
        q.name = if before.is_empty() { name_before(after) } else { before };
        if q.name.contains('@') {
            q.address = clean_address(q.name.trim_matches(['<', '>', '"', '(', ')', '[', ']']));
            q.name.clear();
        }
    }
    (q.is_signed() || q.at.is_some()).then_some(q)
}

fn clean_address(s: &str) -> String {
    let s = s.trim().trim_start_matches("mailto:").trim_matches(['<', '>', '"', '\'', '[', ']', ' ']);
    if s.contains('@') && !s.contains(' ') && s.len() < 250 { s.to_lowercase() } else { String::new() }
}

/// The name at the end of a piece of a sentence that began with a date.
fn name_before(s: &str) -> String {
    let s = s.trim().trim_end_matches([',', ' ', '(', '[']);
    let mut words: Vec<&str> = vec![];
    for w in s.split_whitespace().rev() {
        let bare = w.trim_matches([',', '"', '(', ')', '\'', '.']);
        let low = bare.to_lowercase();
        let stops = bare.chars().any(|c| c.is_ascii_digit())
            || matches!(
                low.as_str(),
                "am" | "pm"
                    | "uhr"
                    | "um"
                    | "at"
                    | "on"
                    | "à"
                    | "le"
                    | "a"
                    | "las"
                    | "alle"
                    | "ore"
                    | "the"
                    | "gmt"
                    | "utc"
                    | "est"
                    | "pst"
            )
            || (month(&low).is_some() && !words.is_empty() && words.len() < 2 && w.ends_with(','));
        if stops
            || (w.ends_with(',')
                && !words.is_empty()
                && (words.len() > 1 || s.chars().any(|c| c.is_ascii_digit()))
                && !w.starts_with('"'))
        {
            break;
        }
        words.push(w);
        if words.len() > 7 {
            return String::new();
        }
    }
    words.reverse();
    one_line(words.join(" ").trim_matches([' ', '"', '\'', ',', ':', '*']), 120)
}

/// A name and address from `Ann Lee [mailto:ann@x]`, `Ann Lee <ann@x>` or either alone.
fn person(s: &str) -> (String, String) {
    let s = s.trim();
    // Exchange wraps addresses of other systems: `IMCEANOTES-Ann+20Lee_Sales@x`.
    if let Some(p) = s.to_ascii_lowercase().find("imceanotes-") {
        let inner = s[p + 11..].split(['_', '@', '+']).next().unwrap_or("");
        let whole: String =
            s[p + 11..].split(['_', '@']).next().unwrap_or("").replace("+20", " ").replace("+2E", ".").replace("+2C", ",");
        let name = if whole.contains('+') { inner } else { &whole };
        return (one_line(name, 120), String::new());
    }
    let open = s.find(['<', '[', '(']);
    if let Some(o) = open {
        let inner: String = s[o..].chars().skip(1).take_while(|c| !matches!(c, '>' | ']' | ')')).collect();
        let a = clean_address(&inner);
        if !a.is_empty() {
            let n = s[..o].trim().trim_matches(['"', '\'', '*']).trim();
            return (if n.contains('@') { String::new() } else { one_line(n, 120) }, a);
        }
    }
    let a = clean_address(s);
    if a.is_empty() { (one_line(s.trim_matches(['"', '\'', '*']), 120), a) } else { (String::new(), a) }
}

fn month(w: &str) -> Option<u32> {
    const MONTHS: &[&[&str]] = &[
        &["jan", "janv", "ene", "gen", "sty"],
        &["feb", "fév", "fev", "févr", "lut"],
        &["mar", "mär", "mrz", "mars", "maa", "mrt"],
        &["apr", "avr", "abr", "kwi"],
        &["may", "mai", "mag", "mei", "maj"],
        &["jun", "juin", "giu", "cze"],
        &["jul", "juil", "lug", "lip"],
        &["aug", "aoû", "aou", "ago", "sie"],
        &["sep", "set", "wrz"],
        &["oct", "okt", "out", "ott", "paź"],
        &["nov", "lis"],
        &["dec", "dez", "déc", "dic", "gru"],
    ];
    if w.chars().count() < 3 || w.chars().any(|c| !c.is_alphabetic()) {
        return None;
    }
    MONTHS.iter().position(|m| m.iter().any(|p| w.starts_with(p))).map(|i| i as u32 + 1)
}

/// Finds a date and time in words. Gives a second reading when day and month could be swapped.
fn date(s: &str) -> (Option<i64>, Option<i64>, Option<i16>) {
    let none = (None, None, None);
    let low = s.to_lowercase();
    let mut tokens: Vec<&str> = vec![];
    for w in low.split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '<' | '>' | '年' | '月' | '日')) {
        let w = w.trim_matches(['"', '\'', '.', '[', ']']);
        if !w.is_empty() {
            tokens.push(w);
        }
    }
    let (mut time, mut zone, mut day, mut mon, mut year, mut slashed) = (None, None, None, None, None, None);
    let mut before = "";
    for (i, w) in tokens.iter().enumerate().take(60) {
        if w.contains('@') {
            continue;
        }
        let parts: Vec<&str> = w.split([':', '.']).collect();
        let nums: Option<Vec<u32>> = parts.iter().map(|p| p.parse().ok()).collect();
        let half = |w: &str| w.starts_with("am") || w.starts_with("pm");
        if let Some(n) = clock(w) {
            if time.is_none() {
                let (mut h, m, sec, mut mark) = n;
                if mark.is_empty() {
                    mark = tokens.get(i + 1).copied().filter(|x| half(x) && x.len() < 4).unwrap_or("");
                }
                if mark.starts_with("pm") && h < 12 {
                    h += 12;
                }
                if mark.starts_with("am") && h == 12 {
                    h = 0;
                }
                time = Some(h * 3600 + m * 60 + sec);
            }
        } else if let Some(z) = offset(w) {
            zone = zone.or(Some(z));
        } else if matches!(*w, "gmt" | "utc") {
            zone = zone.or(Some(0));
        } else if let Some(m) = month(w) {
            mon = mon.or(Some(m));
        } else if slashed.is_none() && w.len() >= 6 && w.chars().all(|c| c.is_ascii_digit() || matches!(c, '/' | '-' | '.')) {
            let n: Vec<u32> = w.split(['/', '-', '.']).filter_map(|x| x.parse().ok()).collect();
            if n.len() == 3 {
                slashed = Some((n[0], n[1], n[2], w.contains('/')));
            }
        } else {
            // `3rd`, `2009` and `12` before or after the month.
            let digits: String = w.chars().take_while(char::is_ascii_digit).collect();
            let rest = &w[digits.len()..];
            if let Ok(n) = digits.parse::<u32>()
                && (rest.is_empty() || matches!(rest, "st" | "nd" | "rd" | "th" | "." | "º" | "er"))
            {
                if (1970..2100).contains(&n) {
                    year = year.or(Some(n));
                } else if (1..=31).contains(&n) && !matches!(before, "#" | "no") {
                    day = day.or(Some(n));
                }
            }
        }
        let _ = nums;
        before = w;
    }
    let make = |y: u32, m: u32, d: u32| {
        let y = if y < 70 {
            y + 2000
        } else if y < 100 {
            y + 1900
        } else {
            y
        };
        ((1970..2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d))
            .then(|| dates::midnight(y as i32, m, d) + i64::from(time.unwrap_or(0)))
    };
    if let Some((a, b, c, slash)) = slashed {
        if a > 31 {
            return (make(a, b, c), None, zone);
        }
        let (dm, md) = (make(c, b, a), make(c, a, b));
        // 25.12.2009 is always day first; with slashes it depends on the country.
        return match (dm, md) {
            (Some(x), Some(y)) if slash && x != y => (Some(x), Some(y), zone),
            (Some(x), _) => (Some(x), None, zone),
            (None, y) => (y, None, zone),
        };
    }
    match (day, mon, year) {
        (Some(d), Some(m), Some(y)) => (make(y, m, d), None, zone),
        _ => none,
    }
}

fn clock(w: &str) -> Option<(u32, u32, u32, &str)> {
    let end = w.find(|c: char| c.is_alphabetic()).unwrap_or(w.len());
    let (nums, mark) = w.split_at(end);
    let mut p = nums.trim_end_matches('.').split(':');
    let (h, m) = (p.next()?.parse::<u32>().ok()?, p.next()?);
    let s = p.next().map_or(Some(0), |s| s.parse().ok())?;
    (m.len() == 2 && h < 24 && s < 60).then_some(())?;
    let m = m.parse::<u32>().ok().filter(|m| *m < 60)?;
    Some((h, m, s, mark))
}
fn offset(w: &str) -> Option<i16> {
    let w = w.trim_start_matches("gmt").trim_start_matches("utc");
    let (sign, d) = match w.chars().next()? {
        '+' => (1, &w[1..]),
        '-' => (-1, &w[1..]),
        _ => return None,
    };
    let d: String = d.chars().filter(|c| *c != ':').collect();
    if !d.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: i16 = d.parse().ok()?;
    match d.len() {
        4 if n <= 1400 => Some(sign * (n / 100 * 60 + n % 100)),
        1 | 2 if n <= 14 => Some(sign * n * 60),
        _ => None,
    }
}

/* Comparing words --------------------------------------------------------- */

/// Words without case, spacing and punctuation, so that wrapping and quoting do not count.
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// The same for a letter and a quote of it that begins at its beginning. Zero when there are
/// too few words to tell letters apart.
pub fn opening(text: &str) -> u64 {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let (mut n, mut long) = (0, 0);
    for w in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).take(14) {
        h.update(w.to_lowercase());
        h.update([0]);
        n += 1;
        long += w.len();
    }
    if n < 6 || long < 24 {
        return 0;
    }
    let d = h.finalize();
    u64::from_le_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]) >> 1
}

/// Words that differ between a letter and a quote of it, with some of what stands around them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Change {
    pub before: String,
    pub was: String,
    pub quoted: String,
    pub after: String,
}

struct Piece<'a> {
    key: String,
    raw: &'a str,
}
fn pieces(t: &str) -> Vec<Piece<'_>> {
    t.split_whitespace()
        .map(|raw| Piece { key: raw.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect(), raw })
        .filter(|p| !p.key.is_empty())
        .take(3000)
        .collect()
}

/// Leaving parts of a letter out of a quote is usual and not reported. Words that were put
/// in, exchanged or taken out of the middle of a sentence are.
pub fn changes(original: &str, quote: &str) -> Vec<Change> {
    const ANCHOR: usize = 3;
    let (a, b) = (pieces(original), pieces(quote));
    if a.is_empty() || b.is_empty() {
        return vec![];
    }
    // The longest common run of words, by the plain method; texts are cut to 3000 words.
    let w = b.len() + 1;
    let mut len = vec![0u16; (a.len() + 1) * w];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            len[i * w + j] =
                if a[i].key == b[j].key { len[(i + 1) * w + j + 1] + 1 } else { len[(i + 1) * w + j].max(len[i * w + j + 1]) };
        }
    }
    let (mut i, mut j, mut pairs) = (0, 0, vec![]);
    while i < a.len() && j < b.len() {
        if a[i].key == b[j].key {
            pairs.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if len[(i + 1) * w + j] >= len[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    // Runs of words that are the same in both. Short ones between two changes are part of
    // one larger change: "is mine to repair, I will" against "is yours to repair, please".
    let mut runs: Vec<(usize, usize, usize)> = vec![];
    for (i, j) in pairs {
        match runs.last_mut() {
            Some(r) if r.0 + r.2 == i && r.1 + r.2 == j => r.2 += 1,
            _ => runs.push((i, j, 1)),
        }
    }
    runs.retain(|r| r.2 >= ANCHOR);
    let show = |p: &[Piece]| p.iter().map(|x| x.raw).collect::<Vec<_>>().join(" ");
    let mut out = vec![];
    for w in runs.windows(2) {
        let (i0, j0) = (w[0].0 + w[0].2 - 1, w[0].1 + w[0].2 - 1);
        let (i1, j1) = (w[1].0, w[1].1);
        let (was, now) = (&a[i0 + 1..i1], &b[j0 + 1..j1]);
        if (was.is_empty() && now.is_empty()) || was.len() > 14 || now.len() > 14 || (now.is_empty() && was.len() > 4) {
            continue;
        }
        // The same letters in the same order are only spaced or broken in another way.
        let glue = |p: &[Piece]| p.iter().map(|x| x.key.as_str()).collect::<String>();
        let odd = |p: &[Piece]| {
            p.iter().any(|x| ["http", "mailto", "www.", "@", "cid:", "[image"].iter().any(|s| x.raw.to_lowercase().contains(s)))
        };
        if glue(was) == glue(now) || odd(was) || odd(now) {
            continue;
        }
        out.push(Change {
            before: show(&a[i0.saturating_sub(7)..=i0]),
            was: show(was),
            quoted: show(now),
            after: show(&a[i1..(i1 + 8).min(a.len())]),
        });
        if out.len() == 20 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32, h: i64, min: i64) -> Option<i64> {
        Some(dates::midnight(y, m, d) + h * 3600 + min * 60)
    }

    #[test]
    fn plain_replies_are_taken_apart() {
        let p = split(
            "Fine, do that.\n\nOn 3 May 2009 at 10:15, Ann Lee <Ann@x.test> wrote:\n> Shall we order the rye?\n> It is cheap now.\n>\n> On Fri, May 1, 2009 at 4:05 PM, Bo\n> <bo@x.test> wrote:\n>> No rye left.\n\nBo\n",
        );
        assert_eq!(p.own, "Fine, do that.\n\nBo");
        assert_eq!(p.quotes.len(), 2, "{:?}", p.quotes);
        let (a, b) = (&p.quotes[0], &p.quotes[1]);
        assert_eq!((a.level, a.name.as_str(), a.address.as_str(), a.at), (1, "Ann Lee", "ann@x.test", day(2009, 5, 3, 10, 15)));
        assert_eq!(a.text, "Shall we order the rye?\nIt is cheap now.");
        assert_eq!(
            (b.level, b.name.as_str(), b.address.as_str(), b.at, b.text.as_str()),
            (2, "Bo", "bo@x.test", day(2009, 5, 1, 16, 5), "No rye left.")
        );
    }

    #[test]
    fn answers_between_the_lines_do_not_split_a_letter() {
        let p = split("Ann schrieb am 03.05.2009 um 10:15 Uhr:\n> Erste Frage?\nJa.\n> Zweite Frage?\nNein.\n");
        assert_eq!(p.own, "Ja.\nNein.");
        assert_eq!(p.quotes.len(), 1);
        assert_eq!((p.quotes[0].name.as_str(), p.quotes[0].at), ("Ann", day(2009, 5, 3, 10, 15)));
        assert_eq!(p.quotes[0].text, "Erste Frage?\nZweite Frage?");
    }

    #[test]
    fn outlook_blocks_nest_without_marks() {
        let p = split(
            "Agreed.\n\n-----Original Message-----\nFrom: Ann Lee [mailto:ann@x.test]\nSent: Sunday, May 03, 2009 10:15 AM\nTo: Bo; Cy\nSubject: Rye\n\nTwelve sacks.\n\nVon: Bo\nGesendet: Freitag, 1. Mai 2009 16:05\nAn: Ann Lee\nBetreff: Rye\n\nWie viele?\n",
        );
        assert_eq!(p.own, "Agreed.");
        assert_eq!(p.quotes.len(), 2, "{:?}", p.quotes);
        assert_eq!(
            (p.quotes[0].name.as_str(), p.quotes[0].address.as_str(), p.quotes[0].subject.as_str()),
            ("Ann Lee", "ann@x.test", "Rye")
        );
        assert_eq!((p.quotes[0].at, p.quotes[0].text.as_str()), (day(2009, 5, 3, 10, 15), "Twelve sacks."));
        assert_eq!(
            (p.quotes[1].level, p.quotes[1].name.as_str(), p.quotes[1].at, p.quotes[1].text.as_str()),
            (2, "Bo", day(2009, 5, 1, 16, 5), "Wie viele?")
        );
    }

    #[test]
    fn technical_headers_are_not_words() {
        let p = split(
            "ok\n\n-----Original Message-----\nFrom: IMCEANOTES-Ann+20Lee_Sales@x.test\nSent: Sunday, May 03, 2009 10:15 AM\nTo: Bo Ray (E-mail); Cy\nRay (E-mail)\nSubject: Rye\nMIME-Version: 1.0\nX-Mailer: Old (5.5)\nContent-Type: text/plain\n\nTwelve sacks.",
        );
        assert_eq!(
            (p.quotes[0].name.as_str(), p.quotes[0].subject.as_str(), p.quotes[0].text.as_str()),
            ("Ann Lee", "Rye", "Twelve sacks.")
        );
    }

    #[test]
    fn html_quotes_are_found() {
        let m = Mail {
            html: Some("<div>Yes.</div><div>On 3/5/2009, Ann Lee wrote:</div><blockquote type=cite><p>Shall we?</p><blockquote>Old words</blockquote></blockquote><p>Bo</p>".into()),
            ..Mail::default()
        };
        let p = split(&source(&m));
        assert_eq!(p.own.split_whitespace().collect::<Vec<_>>(), ["Yes.", "Bo"], "{p:?}");
        assert_eq!(
            (p.quotes[0].name.as_str(), p.quotes[0].at, p.quotes[0].or_at),
            ("Ann Lee", day(2009, 5, 3, 0, 0), day(2009, 3, 5, 0, 0))
        );
        assert_eq!((p.quotes[0].text.as_str(), p.quotes[1].text.as_str(), p.quotes[1].level), ("Shall we?", "Old words", 2));
    }

    #[test]
    fn ordinary_letters_stay_whole() {
        for t in [
            "Dear Ann,\n\nPlease bring:\nflour\nsalt\n\nFrom: the shop\nThank you",
            "He wrote:\nnothing at all.",
            "To: do\nDate: tomorrow\nfine",
            ">From the hills we came",
            "The plan for 3 May 2009 is this:\nwe bake.",
        ] {
            let p = split(t);
            assert!(p.quotes.is_empty(), "{t:?} {p:?}");
            assert_eq!(p.own.lines().count(), t.lines().filter(|l| !l.is_empty()).count() + t.matches("\n\n").count(), "{t:?}");
        }
    }

    #[test]
    fn dates_of_many_programs() {
        for (s, at, zone) in [
            ("Mon, 4 May 2009 09:08:07 +0200", Some(dates::midnight(2009, 5, 4) + 9 * 3600 + 8 * 60 + 7), Some(120)),
            ("Le 4 mai 2009 à 09:08", day(2009, 5, 4, 9, 8), None),
            ("El 4 de mayo de 2009, 09:08", day(2009, 5, 4, 9, 8), None),
            ("2009-05-04 09:08", day(2009, 5, 4, 9, 8), None),
            ("Monday, May 4, 2009 12:08 AM", day(2009, 5, 4, 0, 8), None),
            ("4. Mai 2009 21:08 GMT-05:00", day(2009, 5, 4, 21, 8), Some(-300)),
            ("5/14/09 9:08pm", day(2009, 5, 14, 21, 8), None),
            ("sometime in May", None, None),
        ] {
            let d = date(s);
            assert_eq!((d.0, d.2), (at, zone), "{s}");
        }
    }

    #[test]
    fn changed_words_are_noticed_and_cuts_are_not() {
        let a = "Dear Bo, we agreed on twelve thousand euros for the oven, to be paid in March. The rest can wait until summer. Best, Ann";
        assert!(changes(a, "we agreed on twelve thousand euros for the oven, to be\npaid in March.").is_empty());
        assert!(
            changes(a, "Dear Bo, we agreed on twelve thousand euros for the oven, to be paid in March. Best, Ann").is_empty()
        );
        let c = changes(a, "Dear Bo, we agreed on two thousand euros for the oven, to be paid in March. The rest can wait");
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].was.as_str(), c[0].quoted.as_str()), ("twelve", "two"));
        let c = changes(
            "from July. The wall at the back is mine to repair, I will see to it before the winter. Samir",
            "from July. The wall at the back is yours to repair, please see to it before the winter. Samir",
        );
        assert_eq!((c.len(), c[0].was.as_str(), c[0].quoted.as_str()), (1, "mine to repair, I will", "yours to repair, please"));
        let c = changes("I did not sign the lease that you sent me last week", "I did sign the lease that you sent me last week");
        assert!(c.is_empty(), "too close to the beginning to be sure");
        let c = changes("Last week I did not sign the lease that you sent me", "Last week I did sign the lease that you sent me");
        assert_eq!((c[0].was.as_str(), c[0].quoted.as_str()), ("not", ""));
    }

    #[test]
    fn a_quote_begins_like_its_letter() {
        let a = "Dear Bo,\n\nplease send twelve sacks of rye before Monday morning, the big order is due.";
        let q = split(
            "ok\nOn 3 May 2009, Ann wrote:\n> Dear Bo,\n>\n> please send twelve sacks of rye\n> before Monday morning, the big order is due.",
        );
        assert_eq!(opening(a), opening(&q.quotes[0].text));
        assert_ne!(opening(a), 0);
        assert_eq!(opening("Thanks, Ann"), 0);
    }
}
