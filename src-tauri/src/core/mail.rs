// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! One message, whatever kind of file it came from.
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Person {
    pub name: String,
    pub address: String,
}

impl Person {
    pub fn new(name: impl Into<String>, address: impl Into<String>) -> Self {
        let (mut name, address): (String, String) = (name.into(), address.into());
        let clean = name.trim().trim_matches(['"', '\'']).trim();
        if clean.len() != name.len() {
            name = clean.to_owned();
        }
        if name.eq_ignore_ascii_case(address.trim()) {
            name.clear();
        }
        Self { name, address: address.trim().to_owned() }
    }
    pub fn is_empty(&self) -> bool {
        self.name.is_empty() && self.address.is_empty()
    }
    /// The name if there is one, or else the address.
    pub fn label(&self) -> &str {
        if self.name.is_empty() { &self.address } else { &self.name }
    }
    pub fn full(&self) -> String {
        match (self.name.is_empty(), self.address.is_empty()) {
            (false, false) => format!("{} <{}>", self.name, self.address),
            (true, _) => self.address.clone(),
            _ => self.name.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum Kind {
    #[default]
    Mail = 0,
    Appointment = 1,
    Contact = 2,
    Task = 3,
    Note = 4,
    Report = 5,
    Other = 6,
}

impl Kind {
    pub fn from_class(class: &str) -> Self {
        let c = class.to_ascii_lowercase();
        if c.starts_with("report.") {
            Self::Report
        } else if c.starts_with("ipm.appointment") || c.starts_with("ipm.schedule") {
            Self::Appointment
        } else if c.starts_with("ipm.contact") || c.starts_with("ipm.distlist") || c.starts_with("ipm.abchperson") {
            Self::Contact
        } else if c.starts_with("ipm.task") {
            Self::Task
        } else if c.starts_with("ipm.stickynote") || c.starts_with("ipm.activity") {
            Self::Note
        } else if c.is_empty() || c.starts_with("ipm.note") || c.starts_with("ipm.post") || c == "ipm" {
            Self::Mail
        } else {
            Self::Other
        }
    }
    pub fn from_u8(n: u8) -> Self {
        [Self::Mail, Self::Appointment, Self::Contact, Self::Task, Self::Note, Self::Report]
            .get(usize::from(n))
            .copied()
            .unwrap_or(Self::Other)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub cid: Option<String>,
    /// Shown inside the message rather than listed below it.
    pub inline: bool,
    /// Another message, stored as an attachment. Its data is a complete EML file.
    pub message: bool,
    /// Only a link to a file was stored, not the file.
    pub link: Option<String>,
    /// Present when it was asked for and could be read.
    pub data: Option<Vec<u8>>,
    /// Why the data is missing or incomplete.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Mail {
    pub kind: Kind,
    pub subject: String,
    pub from: Person,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    pub reply_to: Vec<Person>,
    /// Seconds since 1970, UTC.
    pub date: Option<i64>,
    /// The sender's own clock, in minutes from UTC, when the message says.
    pub zone: Option<i16>,
    pub received: Option<i64>,
    pub message_id: String,
    /// Ids of earlier messages in the conversation.
    pub refs: Vec<String>,
    /// A conversation id made by Outlook, when there is one.
    pub conversation: Option<Vec<u8>>,
    pub text: Option<String>,
    pub html: Option<String>,
    /// The original header block, as stored.
    pub headers: Option<String>,
    pub attachments: Vec<Attachment>,
    pub labels: Vec<String>,
    pub unread: bool,
    pub important: bool,
    /// Extra facts for calendar entries, contacts and tasks.
    pub facts: Vec<(String, String)>,
    /// Encrypted content that cannot be read without its key.
    pub encrypted: bool,
    /// Things that could not be read, as plain sentences.
    pub problems: Vec<String>,
}

impl Mail {
    /// The date to sort and show: when it was sent, or else received.
    pub fn when(&self) -> Option<i64> {
        self.date.or(self.received).filter(|d| (-2_208_988_800..=4_102_444_800).contains(d))
    }

    pub fn everyone(&self) -> impl Iterator<Item = &Person> {
        std::iter::once(&self.from).chain(&self.to).chain(&self.cc).chain(&self.bcc)
    }

    /// The words of the message, taken from the HTML when there is no plain text.
    pub fn body_text(&self) -> String {
        match (&self.text, &self.html) {
            (Some(t), _) if !t.trim().is_empty() => t.clone(),
            (_, Some(h)) => super::html::to_text(h),
            (Some(t), None) => t.clone(),
            _ => String::new(),
        }
    }

    /// A fingerprint that is the same for copies of one message in different file formats.
    /// Line breaks, spacing and header order do not count; people, time, subject, words and
    /// attachment names and count do.
    pub fn fingerprint(&self, body: &str) -> [u8; 16] {
        let mut h = Sha256::new();
        h.update(self.from.address.to_lowercase());
        h.update([0]);
        h.update(self.date.unwrap_or(0).to_le_bytes());
        h.update(self.subject.trim());
        h.update([0]);
        for word in body.split_whitespace() {
            h.update(word);
        }
        let mut names: Vec<&str> = self.attachments.iter().filter(|a| !a.inline).map(|a| a.name.as_str()).collect();
        names.sort_unstable();
        for n in names {
            h.update([0]);
            h.update(n);
        }
        let full = h.finalize();
        let mut out = [0; 16];
        out.copy_from_slice(&full[..16]);
        out
    }
}

/// The subject without any number of `Re:`, `Fwd:` and their translations.
pub fn plain_subject(s: &str) -> &str {
    const MARKS: &[&str] = &[
        "re", "fw", "fwd", "aw", "wg", "sv", "vs", "vb", "tr", "rv", "ref", "rif", "i", "r", "antw", "odp", "pd", "ynt", "ilt",
        "enc", "res", "回复", "转发", "答复", "回覆", "轉寄",
    ];
    let mut s = s.trim();
    loop {
        let Some(colon) = s.find([':', '：']).filter(|c| *c <= 16) else { return s };
        let mut mark = &s[..colon];
        if let Some(open) = mark.find(['[', '(']) {
            mark = &mark[..open];
        }
        let mark = mark.trim().to_lowercase();
        if !MARKS.contains(&mark.as_str()) {
            return s;
        }
        s = s[colon..].trim_start_matches([':', '：']).trim_start();
    }
}

/// One line without control characters, cut to a length that is safe to show and store.
pub fn one_line(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    let mut count = 0;
    for c in s.chars() {
        if c.is_whitespace() || c.is_control() {
            space = !out.is_empty();
            continue;
        }
        // Direction overrides can disguise text, such as "gpj.exe" shown as "exe.jpg".
        if matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200B}' | '\u{FEFF}') {
            continue;
        }
        if space {
            out.push(' ');
            count += 1;
            space = false;
        }
        out.push(c);
        count += 1;
        if count >= max {
            out.push('…');
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subjects_lose_reply_marks() {
        for (a, b) in [
            ("Re: Re: Lunch", "Lunch"),
            ("AW: WG: Rechnung", "Rechnung"),
            ("Re[2]: Hi", "Hi"),
            ("Note: remember", "Note: remember"),
            ("FW:", ""),
            ("Re : odd", "odd"),
            ("回复：你好", "你好"),
        ] {
            assert_eq!(plain_subject(a), b, "{a}");
        }
    }

    #[test]
    fn lines_are_made_safe() {
        assert_eq!(one_line(" a\r\n\tb\0 ", 50), "a b");
        assert_eq!(one_line("photo\u{202E}gpj.exe", 50), "photogpj.exe");
        assert_eq!(one_line("abcdef", 3), "abc…");
    }
}
