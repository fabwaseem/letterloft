// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Writes a message as a standard EML file. Used for messages from PST and MSG files, which
//! have no original internet form to copy.
use super::dates;
use super::mail::{Attachment, Mail, Person};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// Headers that describe how the body was packed, which is not how it is packed here.
const REPLACED: &[&str] = &[
    "content-type",
    "content-transfer-encoding",
    "content-disposition",
    "content-id",
    "content-description",
    "content-class",
    "content-language",
    "mime-version",
    "x-ms-has-attach",
    "x-ms-tnef-correlator",
];

pub fn write(m: &Mail) -> Vec<u8> {
    let mut out = String::new();
    let mut have: Vec<String> = vec![];
    // The original headers are kept word for word wherever they exist.
    let mut keep = false;
    for line in m.headers.iter().flat_map(|h| h.lines()) {
        if line.is_empty() {
            break;
        }
        if line.starts_with([' ', '\t']) {
            if keep {
                out.push_str(line);
                out.push_str("\r\n");
            }
            continue;
        }
        let name = line.split_once(':').map(|(n, _)| n.trim().to_ascii_lowercase());
        keep = name
            .as_ref()
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| (33..127).contains(&b)) && !REPLACED.contains(&n.as_str()));
        if keep {
            have.extend(name);
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    let mut add = |name: &str, value: String| {
        if !value.is_empty() && !have.iter().any(|h| h.eq_ignore_ascii_case(name)) {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
    };
    add("From", list(std::slice::from_ref(&m.from)));
    add("To", list(&m.to));
    add("Cc", list(&m.cc));
    add("Bcc", list(&m.bcc));
    add("Subject", words(&m.subject));
    if let Some(d) = m.when() {
        add("Date", dates::rfc822(d, m.zone));
    }
    if !m.message_id.is_empty() {
        add("Message-ID", format!("<{}>", clean(&m.message_id)));
    }
    let refs: Vec<_> = m.refs.iter().map(|r| format!("<{}>", clean(r))).collect();
    add("References", refs.join("\r\n "));
    out.push_str("MIME-Version: 1.0\r\n");
    let mut out = out.into_bytes();

    let (inline, listed): (Vec<_>, Vec<_>) = m.attachments.iter().partition(|a| a.inline && a.data.is_some() && m.html.is_some());
    let mut ids = Boundaries { seed: hex(&m.fingerprint("")), used: 0 };
    if listed.is_empty() {
        content(&mut out, m, &inline, &mut ids);
    } else {
        let b = ids.start(&mut out, "mixed");
        between(&mut out, &b);
        content(&mut out, m, &inline, &mut ids);
        for a in listed {
            between(&mut out, &b);
            attachment(&mut out, a);
        }
        end(&mut out, &b);
    }
    out
}

struct Boundaries {
    seed: String,
    used: u32,
}
impl Boundaries {
    fn start(&mut self, out: &mut Vec<u8>, kind: &str) -> String {
        self.used += 1;
        let b = format!("=_loft_{}_{}", self.seed, self.used);
        out.extend_from_slice(format!("Content-Type: multipart/{kind};\r\n boundary=\"{b}\"\r\n").as_bytes());
        b
    }
}
fn between(out: &mut Vec<u8>, b: &str) {
    out.extend_from_slice(format!("\r\n--{b}\r\n").as_bytes());
}
fn end(out: &mut Vec<u8>, b: &str) {
    out.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn content(out: &mut Vec<u8>, m: &Mail, inline: &[&Attachment], ids: &mut Boundaries) {
    let both = m.text.is_some() && m.html.is_some();
    let outer = both.then(|| ids.start(out, "alternative"));
    if let Some(b) = &outer {
        between(out, b);
    }
    if both || m.html.is_none() {
        text(out, "plain", m.text.as_deref().unwrap_or(""));
    }
    if let Some(b) = &outer {
        between(out, b);
    }
    if let Some(h) = &m.html {
        if inline.is_empty() {
            text(out, "html", h);
        } else {
            let b = ids.start(out, "related");
            between(out, &b);
            text(out, "html", h);
            for a in inline {
                between(out, &b);
                attachment(out, a);
            }
            end(out, &b);
        }
    }
    if let Some(b) = &outer {
        end(out, b);
    }
}

fn text(out: &mut Vec<u8>, kind: &str, s: &str) {
    out.extend_from_slice(format!("Content-Type: text/{kind}; charset=utf-8\r\n").as_bytes());
    if s.is_ascii() && s.lines().all(|l| l.len() < 900) && !s.contains('\0') {
        out.extend_from_slice(b"Content-Transfer-Encoding: 7bit\r\n\r\n");
        for l in s.lines() {
            out.extend_from_slice(l.as_bytes());
            out.extend_from_slice(b"\r\n");
        }
    } else {
        out.extend_from_slice(b"Content-Transfer-Encoding: base64\r\n\r\n");
        base64_lines(out, s.as_bytes());
    }
}

fn base64_lines(out: &mut Vec<u8>, b: &[u8]) {
    for l in b.chunks(57) {
        out.extend_from_slice(STANDARD.encode(l).as_bytes());
        out.extend_from_slice(b"\r\n");
    }
}

fn attachment(out: &mut Vec<u8>, a: &Attachment) {
    let data = a.data.as_deref().unwrap_or_default();
    // Standard mail may not wrap an attached message in base64, so one that cannot be
    // written plainly becomes an ordinary file.
    let plain = a.message && !data.contains(&0) && data.split(|b| *b == b'\n').all(|l| l.len() < 998);
    let valid = a.mime.contains('/') && a.mime.bytes().all(|b| b.is_ascii_graphic() && !b"\";\\".contains(&b));
    let mime = if valid && (plain || !a.message) { a.mime.as_str() } else { "application/octet-stream" };
    let how = if a.inline { "inline" } else { "attachment" };
    let mut head = format!("Content-Type: {mime}\r\nContent-Disposition: {how};\r\n {}\r\n", file_name(&a.name));
    if let Some(c) = &a.cid {
        head.push_str(&format!("Content-ID: <{}>\r\n", clean(c)));
    }
    let coding = match (plain, data.is_ascii()) {
        (true, true) => "7bit",
        (true, false) => "8bit",
        _ => "base64",
    };
    head.push_str(&format!("Content-Transfer-Encoding: {coding}\r\n\r\n"));
    out.extend_from_slice(head.as_bytes());
    if plain { out.extend_from_slice(data) } else { base64_lines(out, data) }
}

/// RFC 2231 for names outside ASCII, a quoted string otherwise.
fn file_name(n: &str) -> String {
    let n: String = n.chars().filter(|c| !c.is_control()).collect();
    if n.is_ascii() {
        return format!("filename=\"{}\"", n.replace('\\', "\\\\").replace('"', "\\\""));
    }
    let mut v = String::new();
    for b in n.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            v.push(b.into());
        } else {
            v.push_str(&format!("%{b:02X}"));
        }
    }
    format!("filename*=UTF-8''{v}")
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_graphic() && !"<>".contains(*c)).collect()
}

/// Header text, encoded when it is not plain ASCII, folded so lines stay short.
pub fn words(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if s.is_ascii() && s.len() < 900 {
        return s.trim().to_owned();
    }
    let mut parts = vec![];
    let mut now = String::new();
    for c in s.trim().chars() {
        if now.len() + c.len_utf8() > 42 {
            parts.push(std::mem::take(&mut now));
        }
        now.push(c);
    }
    parts.push(now);
    parts.iter().map(|p| format!("=?UTF-8?B?{}?=", STANDARD.encode(p))).collect::<Vec<_>>().join("\r\n ")
}

fn list(people: &[Person]) -> String {
    let one = |p: &Person| {
        let address: String =
            p.address.chars().filter(|c| !c.is_whitespace() && !c.is_control() && !"<>,;\"".contains(*c)).collect();
        // A name without an address still has to be a valid mailbox for other programs.
        let address = if address.is_empty() { "unknown@invalid".to_owned() } else { address };
        if p.name.is_empty() {
            format!("<{address}>")
        } else if p.name.is_ascii() {
            format!("\"{}\" <{address}>", words(&p.name).replace('\\', "\\\\").replace('"', "\\\""))
        } else {
            format!("{} <{address}>", words(&p.name))
        }
    };
    people.iter().filter(|p| !p.is_empty()).map(one).collect::<Vec<_>>().join(",\r\n ")
}

/// A file ending for a type, with its dot, or nothing.
pub fn extension(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" | "image/jpg" | "image/pjpeg" => ".jpg",
        "image/png" => ".png",
        "image/gif" => ".gif",
        "image/bmp" => ".bmp",
        "image/tiff" => ".tif",
        "image/webp" => ".webp",
        "application/pdf" => ".pdf",
        "text/plain" | "message/delivery-status" | "text/rfc822-headers" => ".txt",
        "text/html" => ".html",
        "text/calendar" => ".ics",
        "text/csv" => ".csv",
        "text/vcard" | "text/x-vcard" => ".vcf",
        "application/zip" => ".zip",
        "application/msword" => ".doc",
        "message/rfc822" => ".eml",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::eml;
    use crate::core::mapi::Want;

    #[test]
    fn what_is_written_reads_back_the_same() {
        let file = |name: &str, mime: &str, data: Vec<u8>| Attachment {
            name: name.into(),
            mime: mime.into(),
            data: Some(data),
            ..Default::default()
        };
        let inner = b"From: x@y.z\r\nSubject: inner\r\n\r\nnested\r\n".to_vec();
        let m = Mail {
            subject: "Grüße aus Köln — a rather long subject line that needs folding 😀".into(),
            from: Person::new("Jörg \"J\" Müller", "jorg@example.org"),
            to: vec![Person::new("Ann, Lee", "ann@example.org"), Person::new("", "b@example.org")],
            date: Some(1_079_079_300),
            zone: Some(60),
            message_id: "abc@example.org".into(),
            refs: vec!["1@x".into(), "2@x".into()],
            text: Some("Hello\r\nwörld\r\n".into()),
            html: Some("<p>Hello <img src=\"cid:pic\"></p>\r\n".into()),
            attachments: vec![
                Attachment { cid: Some("pic".into()), inline: true, ..file("pic.png", "image/png", vec![1, 2, 3]) },
                file("Résumé.pdf", "application/pdf", (0..=255).collect()),
                Attachment { message: true, ..file("inner.eml", "message/rfc822", inner) },
            ],
            ..Default::default()
        };
        let back = eml::read(&write(&m), Want::Everything);
        assert_eq!(back.subject, m.subject);
        assert_eq!(back.from.address, m.from.address);
        assert_eq!(back.to, m.to);
        assert_eq!((back.date, back.zone), (m.date, m.zone));
        assert_eq!((back.message_id, back.refs), (m.message_id, m.refs));
        assert_eq!((back.text, back.html), (m.text, m.html));
        let find = |n: &str| back.attachments.iter().find(|a| a.name == n).unwrap();
        assert!(find("pic.png").inline && !find("Résumé.pdf").inline && find("inner.eml").message);
        assert_eq!(find("Résumé.pdf").data, m.attachments[1].data);
        assert_eq!(eml::read(find("inner.eml").data.as_ref().unwrap(), Want::Outline).subject, "inner");
    }
}
