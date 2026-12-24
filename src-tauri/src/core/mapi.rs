// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Turns Outlook property bags into a message. PST files, MSG files and `winmail.dat`
//! attachments all store the same numbered properties.
use super::mail::{Attachment, Kind, Mail, Person};
pub use super::pst::ltp::Value;
use super::{eml, rfc822, rtf};
use encoding_rs::Encoding;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// Names and sizes of attachments only.
    Outline,
    /// One attachment's data, by position.
    One(usize),
    Everything,
}
impl Want {
    pub fn includes(self, index: usize) -> bool {
        self == Self::Everything || self == Self::One(index)
    }
}

pub trait Bag {
    fn get(&self, id: u16) -> Option<Value>;
    fn size(&self, id: u16) -> Option<u64> {
        self.bytes(id).map(|b| b.0.len() as u64)
    }
    /// Raw bytes, and how many pieces of them could not be read.
    fn bytes(&self, id: u16) -> Option<(Vec<u8>, u32)> {
        match self.get(id)? {
            Value::Binary(b) | Value::Bytes8(b) => Some((b, 0)),
            Value::Text(t) => Some((t.into_bytes(), 0)),
            _ => None,
        }
    }
}

pub trait AttachmentBag: Bag {
    fn readable(&self) -> bool {
        true
    }
    fn embedded(&self, want: Want) -> Option<Mail>;
}

/// A bag held in memory, for MSG files and TNEF.
#[derive(Default)]
pub struct MemBag(pub HashMap<u16, Value>);
impl Bag for MemBag {
    fn get(&self, id: u16) -> Option<Value> {
        self.0.get(&id).cloned()
    }
}

/// Which property id each named property has in one file.
#[derive(Debug, Default)]
pub struct Named {
    numbers: HashMap<([u8; 16], u32), u16>,
    texts: HashMap<String, u16>,
}
/// Property sets, in the byte order files use.
const ADDRESS: [u8; 16] = set(0x0006_2004);
const APPOINTMENT: [u8; 16] = set(0x0006_2002);
const TASK: [u8; 16] = set(0x0006_2003);
const fn set(first: u32) -> [u8; 16] {
    let f = first.to_le_bytes();
    [f[0], f[1], f[2], f[3], 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46]
}

impl Named {
    /// From the three streams that PST and MSG files both keep: ids of sets, entries, names.
    pub fn from_streams(guids: &[u8], entries: &[u8], strings: &[u8]) -> Self {
        let mut out = Self::default();
        for e in entries.as_chunks::<8>().0 {
            let id = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            let info = u16::from_le_bytes([e[4], e[5]]);
            let Some(prop) = u16::from_le_bytes([e[6], e[7]]).checked_add(0x8000) else { continue };
            if info & 1 == 1 {
                let at = id as usize;
                let len = strings.get(at..at.saturating_add(4)).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
                if let Some(s) = len.and_then(|l| strings.get(at + 4..(at + 4).checked_add(l as usize)?)) {
                    out.texts.insert(super::pst::ltp::utf16(s).to_lowercase(), prop);
                }
            } else {
                // 0 is unset, 1 and 2 are two well-known sets, and 3 onwards index the stream.
                let g = usize::from(info >> 1);
                if let Some(g) = g.checked_sub(3).and_then(|g| guids.get(g * 16..g * 16 + 16)) {
                    let mut set = [0; 16];
                    set.copy_from_slice(g);
                    out.numbers.insert((set, id), prop);
                }
            }
        }
        out
    }
}

/// Text encodings by Windows code page number.
pub fn code_page(cp: i64) -> Option<&'static Encoding> {
    let label = match cp {
        20127 | 1252 | 28591 => "windows-1252",
        65001 => "utf-8",
        1250..=1258 => return Encoding::for_label(format!("windows-{cp}").as_bytes()),
        874 => "windows-874",
        932 | 50220..=50222 => "shift_jis",
        936 => "gbk",
        54936 => "gb18030",
        949 | 50225 => "euc-kr",
        950 => "big5",
        51932 => "euc-jp",
        20866 => "koi8-r",
        21866 => "koi8-u",
        28592..=28606 => return Encoding::for_label(format!("iso-8859-{}", cp - 28590).as_bytes()),
        866 => "ibm866",
        10000 => "macintosh",
        _ => return None,
    };
    Encoding::for_label(label.as_bytes())
}

/// Decodes 8-bit text. Without a known code page, valid UTF-8 wins, then Western European.
pub fn decode8(b: &[u8], enc: Option<&'static Encoding>) -> String {
    let b = b.strip_suffix(&[0]).unwrap_or(b);
    if let Ok(s) = std::str::from_utf8(b)
        && (enc.is_none() || b.is_ascii())
    {
        return s.to_owned();
    }
    enc.unwrap_or(encoding_rs::WINDOWS_1252).decode_without_bom_handling(b).0.into_owned()
}

struct Reader<'a> {
    bag: &'a dyn Bag,
    enc: Option<&'static Encoding>,
}
impl Reader<'_> {
    fn text(&self, id: u16) -> Option<String> {
        match self.bag.get(id)? {
            Value::Text(t) => Some(t),
            Value::Bytes8(b) => Some(decode8(&b, self.enc)),
            Value::Texts(t) => Some(t.join(", ")),
            _ => None,
        }
        .filter(|t| !t.is_empty())
    }
    fn first(&self, ids: &[u16]) -> Option<String> {
        ids.iter().find_map(|i| self.text(*i).filter(|t| !t.trim().is_empty()))
    }
    fn int(&self, id: u16) -> Option<i64> {
        match self.bag.get(id)? {
            Value::Int(n) => Some(n),
            Value::Bool(b) => Some(b.into()),
            _ => None,
        }
    }
    fn time(&self, id: u16) -> Option<i64> {
        match self.bag.get(id)? {
            Value::Time(t) => file_time(t),
            _ => None,
        }
    }
    /// An address that may be internal to an old Exchange server.
    fn address(&self, smtp: &[u16], other: u16) -> String {
        if let Some(a) = self.first(smtp).filter(|a| a.contains('@')) {
            return a;
        }
        let raw = self.text(other).unwrap_or_default();
        if raw.starts_with("/O=") || raw.starts_with("/o=") {
            // Exchange names end with the mailbox name, which is all that is useful here.
            let name = raw.rsplit(['=', '/']).next().unwrap_or("").to_lowercase();
            // Newer servers put 32 random digits before the name.
            return match name.split_at_checked(33) {
                Some((id, n)) if id.ends_with('-') && id[..32].bytes().all(|b| b.is_ascii_hexdigit()) => n.to_owned(),
                _ => name,
            };
        }
        raw
    }
}

/// Seconds since 1970 from 100 ns steps since 1601.
pub fn file_time(t: u64) -> Option<i64> {
    let s = i64::try_from(t / 10_000_000).ok()? - 11_644_473_600;
    // Outlook writes the year 4501 for "none".
    (t != 0 && s < 7_000_000_000).then_some(s)
}

fn valid_charset(e: Option<&'static Encoding>) -> bool {
    e.is_some_and(|e| e != encoding_rs::UTF_8)
}

pub fn build(bag: &dyn Bag, names: &Named, recipients: &[&dyn Bag], attachments: &[&dyn AttachmentBag], want: Want) -> Mail {
    let mut r = Reader { bag, enc: None };
    let internet = r.int(0x3FDE).and_then(code_page);
    // The message's own page, then the one used on the internet, if it is not UTF-8.
    r.enc = r.int(0x3FFD).and_then(code_page).or(internet.filter(|e| valid_charset(Some(e))));
    let class = r.text(0x001A).unwrap_or_default();
    let flags = r.int(0x0E07).unwrap_or(1);
    let mut m = Mail {
        kind: Kind::from_class(&class),
        unread: flags & 1 == 0,
        important: r.int(0x0017) == Some(2),
        subject: r.text(0x0037).map(|s| subject(&s)).unwrap_or_default(),
        date: r.time(0x0039),
        received: r.time(0x0E06).or_else(|| r.time(0x3007)),
        message_id: id(&r.text(0x1035).unwrap_or_default()),
        headers: r.text(0x007D),
        ..Default::default()
    };
    m.refs = r.text(0x1039).map(|s| ids(&s)).unwrap_or_default();
    m.refs.extend(r.text(0x1042).map(|s| ids(&s)).unwrap_or_default());
    if let Some(Value::Binary(b)) = bag.get(0x0071)
        && let Some(guid) = b.get(6..22)
    {
        m.conversation = Some(guid.to_vec());
    }
    m.from = Person::new(r.first(&[0x0042, 0x0C1A]).unwrap_or_default(), r.address(&[0x5D02, 0x5D01], 0x0065));
    if m.from.address.is_empty() {
        m.from.address = r.address(&[0x5D01], 0x0C1F);
    }
    if m.kind != Kind::Mail && m.from.address.is_empty() && m.from.name == "Unknown" {
        // Outlook's own filler for things nobody sent.
        m.from.name.clear();
    }

    for b in recipients {
        let rr = Reader { bag: *b, enc: r.enc };
        let p = Person::new(rr.first(&[0x3001, 0x5FF6, 0x3A20]).unwrap_or_default(), rr.address(&[0x39FE], 0x3003));
        if p.is_empty() {
            continue;
        }
        match rr.int(0x0C15).unwrap_or(1) & 0xF {
            2 => m.cc.push(p),
            3 => m.bcc.push(p),
            _ => m.to.push(p),
        }
    }
    let named = |list: Option<String>| -> Vec<Person> {
        list.into_iter()
            .flat_map(|l| l.split(';').map(|n| Person::new(n.trim(), "")).collect::<Vec<_>>())
            .filter(|p| !p.is_empty())
            .collect()
    };
    if m.to.is_empty() && m.cc.is_empty() && m.bcc.is_empty() {
        m.to = named(r.text(0x0E04));
        m.cc = named(r.text(0x0E03));
    }

    body(&r, internet, &mut m);
    if let Some(h) = &m.headers {
        let h = h.clone();
        fill_from_headers(&mut m, &h);
    }
    if let Some(&p) = names.texts.get("keywords")
        && let Some(Value::Texts(t)) = bag.get(p)
    {
        m.labels = t;
    }
    m.facts = facts(&r, names, m.kind);

    for (i, b) in attachments.iter().enumerate() {
        m.attachments.push(attachment(*b, i, r.enc, want));
    }
    // Pictures the text refers to belong in the text, whatever the flags say.
    if let Some(h) = &m.html {
        for a in &mut m.attachments {
            if a.cid.as_ref().is_some_and(|c| h.contains(&format!("cid:{c}"))) {
                a.inline = true;
            } else if a.link.is_none() && !m.problems.iter().any(|p| p.contains("winmail")) {
                a.inline = false;
            }
        }
    } else {
        m.attachments.iter_mut().for_each(|a| a.inline = false);
    }
    let class = class.to_ascii_lowercase();
    if class.starts_with("ipm.note.smime") {
        signed(&mut m, attachments, want);
    }
    m
}

/// Signed messages keep their real content inside a single attachment.
fn signed(m: &mut Mail, attachments: &[&dyn AttachmentBag], want: Want) {
    let Some((data, _)) = attachments.first().and_then(|a| a.bytes(0x3701)) else { return };
    let head = data.get(..data.len().min(400)).unwrap_or_default().to_ascii_lowercase();
    if memchr::memmem::find(&head, b"multipart/signed").is_some() {
        let inner = eml::read(&data, want);
        m.text = inner.text.or(m.text.take());
        m.html = inner.html.or(m.html.take());
        m.attachments = inner.attachments;
    } else {
        m.encrypted = true;
    }
}

/// Outlook puts a marker before subjects that have a prefix such as "RE: ".
fn subject(s: &str) -> String {
    let mut c = s.chars();
    if c.next() == Some('\u{1}') {
        c.next();
        return c.as_str().to_owned();
    }
    s.to_owned()
}

pub fn id(s: &str) -> String {
    s.trim().trim_matches(['<', '>']).trim().to_owned()
}
pub fn ids(s: &str) -> Vec<String> {
    s.split_whitespace().flat_map(|w| w.split("><")).map(id).filter(|s| !s.is_empty()).take(200).collect()
}

fn body(r: &Reader, internet: Option<&'static Encoding>, m: &mut Mail) {
    m.text = r.text(0x1000);
    m.html = match r.bag.get(0x1013) {
        Some(Value::Text(t)) => Some(t),
        Some(Value::Binary(b) | Value::Bytes8(b)) => Some(html_bytes(&b, internet.or(r.enc))),
        _ => None,
    }
    .filter(|h| !h.trim().is_empty());
    if m.html.is_some() && m.text.is_some() {
        return;
    }
    let Some((packed, _)) = r.bag.bytes(0x1009) else { return };
    let Some(raw) = rtf::unpack(&packed) else {
        if m.text.is_none() && m.html.is_none() {
            m.problems.push("The formatted text of this message is damaged.".into());
        }
        return;
    };
    match rtf::convert(&raw) {
        rtf::Converted::Html(h) if m.html.is_none() => m.html = Some(h),
        rtf::Converted::Text(t) if m.text.is_none() => m.text = Some(t),
        _ => {}
    }
}

/// HTML bytes: a mark at the start wins, then what the page says, then what the store says.
fn html_bytes(b: &[u8], fallback: Option<&'static Encoding>) -> String {
    if let Some((e, _)) = Encoding::for_bom(b) {
        return e.decode(b).0.into_owned();
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(2048)]).to_ascii_lowercase();
    let declared = head.find("charset=").and_then(|at| {
        let v = head[at + 8..].trim_start_matches(['"', '\'', ' ']);
        let end = v.find(|c: char| !(c.is_ascii_alphanumeric() || "-_:".contains(c))).unwrap_or(v.len());
        Encoding::for_label(&v.as_bytes()[..end])
    });
    let e = fallback.or(declared).unwrap_or(encoding_rs::UTF_8);
    if e == encoding_rs::UTF_8 {
        return decode8(b, None);
    }
    e.decode_without_bom_handling(b).0.into_owned()
}

/// Internet headers know better than Outlook what was sent, where the store has gaps.
fn fill_from_headers(m: &mut Mail, headers: &str) {
    let h = eml::read(format!("{}\r\n\r\n", headers.trim_end()).as_bytes(), Want::Outline);
    if m.message_id.is_empty() {
        m.message_id = h.message_id;
    }
    if m.refs.is_empty() {
        m.refs = h.refs;
    }
    if !m.from.address.contains('@') && h.from.address.contains('@') {
        m.from.address = h.from.address;
    }
    if m.date.is_none() {
        m.date = h.date;
    }
    if h.date.is_some() && h.date == m.date {
        m.zone = h.zone;
    }
    if m.subject.is_empty() {
        m.subject = h.subject;
    }
    for (mine, theirs) in [(&mut m.to, h.to), (&mut m.cc, h.cc)] {
        for p in mine.iter_mut().filter(|p| !p.address.contains('@')) {
            if let Some(t) = theirs.iter().find(|t| !p.name.is_empty() && t.name == p.name) {
                p.address.clone_from(&t.address);
            }
        }
    }
    m.reply_to = h.reply_to;
}

fn attachment(b: &dyn AttachmentBag, index: usize, enc: Option<&'static Encoding>, want: Want) -> Attachment {
    let r = Reader { bag: b, enc };
    if !b.readable() {
        return Attachment {
            name: format!("Attachment {}", index + 1),
            problem: Some("This attachment's record is damaged, so its name and content are lost.".into()),
            ..Default::default()
        };
    }
    let method = r.int(0x3705).unwrap_or(1);
    let mut a = Attachment {
        name: r.first(&[0x3707, 0x3704, 0x3001]).unwrap_or_default(),
        mime: r.text(0x370E).unwrap_or_default().to_ascii_lowercase(),
        cid: r.text(0x3712).map(|c| id(&c)),
        ..Default::default()
    };
    a.inline = r.int(0x3714).unwrap_or(0) & 4 != 0 || r.int(0x7FFE) == Some(1);
    match method {
        5 => {
            a.message = true;
            a.mime = "message/rfc822".into();
            // The size is unknown until it is rebuilt, so use what Outlook noted.
            a.size = r.int(0x0E20).unwrap_or(0).max(0) as u64;
            let title = if a.name.is_empty() { "Message".to_owned() } else { a.name.clone() };
            a.name = if title.to_ascii_lowercase().ends_with(".eml") { title } else { format!("{title}.eml") };
            if want.includes(index) {
                match b.embedded(Want::Everything) {
                    Some(m) => {
                        let e = rfc822::write(&m);
                        a.size = e.len() as u64;
                        a.data = Some(e);
                    }
                    None => a.problem = Some("The attached message is damaged and could not be read.".into()),
                }
            }
        }
        2 | 3 | 4 | 7 => {
            let to = r.first(&[0x370D, 0x3708, 0x3701]).unwrap_or_default();
            a.problem = Some("Only a link to this file was stored, not the file itself.".into());
            a.link = Some(to);
        }
        _ => {
            a.size = b.size(0x3701).or_else(|| r.int(0x0E20).map(|n| n.max(0) as u64)).unwrap_or(0);
            if want.includes(index) {
                match b.bytes(0x3701) {
                    Some((d, lost)) => {
                        if lost > 0 {
                            a.problem = Some("Part of this attachment is damaged and is missing.".into());
                        }
                        a.data = Some(d);
                    }
                    None if a.size == 0 => a.data = Some(vec![]),
                    None if method == 6 => {
                        a.problem = Some("This is an embedded Office object that cannot be saved as a file.".into());
                    }
                    None => a.problem = Some("This attachment is damaged and could not be read.".into()),
                }
            }
        }
    }
    if a.name.is_empty() {
        a.name = format!("Attachment {}", index + 1);
    }
    a
}

fn stamp(t: i64) -> String {
    super::dates::long(t, Some(0))
}

fn facts(r: &Reader, names: &Named, kind: Kind) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let mut add = |label: &str, v: Option<String>| {
        if let Some(v) = v.filter(|v| !v.trim().is_empty()) {
            out.push((label.into(), v));
        }
    };
    let n = |set: [u8; 16], lid: u32| names.numbers.get(&(set, lid)).copied();
    match kind {
        Kind::Appointment => {
            let t = |lid| n(APPOINTMENT, lid).and_then(|p| r.time(p));
            add("Starts", t(0x820D).or_else(|| r.time(0x0060)).map(stamp));
            add("Ends", t(0x820E).or_else(|| r.time(0x0061)).map(stamp));
            add("Place", n(APPOINTMENT, 0x8208).and_then(|p| r.text(p)));
        }
        Kind::Contact => {
            add("Name", r.text(0x3001));
            add("Company", r.text(0x3A16));
            add("Job title", r.text(0x3A17));
            for lid in [0x8083, 0x8093, 0x80A3] {
                add("Email", n(ADDRESS, lid).and_then(|p| r.text(p)));
            }
            add("Work phone", r.text(0x3A08));
            add("Mobile", r.text(0x3A1C));
            add("Home phone", r.text(0x3A09));
            add("Work address", n(ADDRESS, 0x801B).and_then(|p| r.text(p)));
            add("Home address", n(ADDRESS, 0x801A).and_then(|p| r.text(p)));
        }
        Kind::Task => {
            add("Due", n(TASK, 0x8105).and_then(|p| r.time(p)).map(stamp));
            let done = n(TASK, 0x811C).and_then(|p| r.int(p)).map(|v| if v != 0 { "Yes" } else { "No" });
            add("Finished", done.map(str::to_owned));
        }
        _ => {}
    }
    out
}
