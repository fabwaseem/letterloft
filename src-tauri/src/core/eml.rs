// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Internet messages: EML files and the messages inside MBOX files.
use super::mail::{Attachment, Kind, Mail, Person};
use super::mapi::{Want, ids};
use super::{rfc822, tnef};
use mail_parser::{AddressList, MessageParser, MessagePart, MessageRef, PartKind};
use std::sync::LazyLock;

static PARSER: LazyLock<MessageParser> =
    LazyLock::new(|| MessageParser::new().max_depth(40).max_parts(20_000).max_header_size(4 << 20));

fn people(l: Option<AddressList>) -> Vec<Person> {
    l.into_iter()
        .flat_map(|l| {
            l.mailboxes().take(20_000).map(|m| Person::new(m.name().unwrap_or(""), m.address().unwrap_or(""))).collect::<Vec<_>>()
        })
        .filter(|p| !p.is_empty())
        .collect()
}

pub fn read(raw: &[u8], want: Want) -> Mail {
    // Text without any headers is still worth showing.
    let Some(parsed) = PARSER.parse(raw) else {
        return Mail {
            text: Some(super::mapi::decode8(raw, None)),
            problems: vec!["This message has no headers, so its sender and date are unknown.".into()],
            ..Default::default()
        };
    };
    let m = parsed.root();
    let h = m.headers();
    let raw_header = |name: &'static str| {
        h.get(name).map(|v| String::from_utf8_lossy(v.raw_value()).split_whitespace().collect::<Vec<_>>().join(" "))
    };
    let split = |l: &str| -> Vec<String> {
        decode_words(l).split(',').map(|x| x.trim().trim_matches('"').to_owned()).filter(|x| !x.is_empty()).collect()
    };
    let mut out = Mail {
        subject: h.subject().unwrap_or("").trim().to_owned(),
        from: people(h.from()).into_iter().next().or_else(|| people(h.sender()).into_iter().next()).unwrap_or_default(),
        to: people(h.to()),
        cc: people(h.cc()),
        bcc: people(h.bcc()),
        reply_to: people(h.reply_to()),
        message_id: h.message_id().unwrap_or("").to_owned(),
        headers: Some(String::from_utf8_lossy(m.root_part().raw_headers()).into_owned()),
        ..Default::default()
    };
    if let Some(d) = h.date().filter(mail_parser::DateTime::is_valid) {
        out.date = Some(d.to_timestamp());
        let z = i16::from(d.tz_hour.min(23)) * 60 + i16::from(d.tz_minute.min(59));
        out.zone = Some(if d.tz_before_gmt { -z } else { z });
    }
    out.received = h.received().and_then(|r| r.date()).map(|d| d.to_timestamp());
    for n in ["References", "In-Reply-To"] {
        if let Some(v) = raw_header(n) {
            // Old programs wrote whole sentences here; only things like ids count.
            out.refs.extend(ids(&v).into_iter().filter(|i| i.contains('@')));
        }
    }
    out.refs.dedup();
    if let Some(l) = raw_header("X-Gmail-Labels") {
        out.labels = split(&l);
        out.unread = out.labels.iter().any(|x| x == "Unread");
    } else if let Some(l) = raw_header("Keywords").or_else(|| raw_header("X-Keywords")) {
        out.labels = split(&l);
    }
    if let Some(s) = raw_header("X-Mozilla-Status").and_then(|s| u32::from_str_radix(s.trim(), 16).ok()) {
        out.unread = s & 1 == 0;
        if s & 8 != 0 {
            out.labels.push("Deleted in Thunderbird".into());
        }
    } else if let Some(s) = raw_header("Status") {
        out.unread = !s.contains('R');
    }
    out.important = raw_header("X-Priority").is_some_and(|p| p.starts_with(['1', '2']))
        || raw_header("Importance").is_some_and(|p| p.eq_ignore_ascii_case("high"));

    if let Some(t) = m.content_type() {
        let sub = t.subtype().unwrap_or("").to_ascii_lowercase();
        if t.ctype().eq_ignore_ascii_case("multipart") && sub == "report" {
            out.kind = Kind::Report;
        }
        out.encrypted = sub == "encrypted"
            || sub.ends_with("pkcs7-mime") && t.attribute("smime-type").is_none_or(|k| k.eq_ignore_ascii_case("enveloped-data"));
    }
    bodies(&m, &mut out);
    attachments(&m, want, &mut out);
    if out.kind == Kind::Mail
        && let Some(t) = &mut out.text
    {
        uuencoded(t, want, &mut out.attachments);
    }
    out
}

fn decode_words(s: &str) -> String {
    let fake = format!("Subject: {s}\r\n\r\n");
    MessageParser::new()
        .parse(&fake)
        .and_then(|m| m.root().headers().subject().map(str::to_owned))
        .unwrap_or_else(|| s.to_owned())
}

fn bodies(m: &MessageRef, out: &mut Mail) {
    let mut html = String::new();
    let mut real_html = false;
    for p in m.html_body() {
        match p.kind() {
            PartKind::Html => {
                real_html = true;
                html.push_str(&p.html_utf8().or_else(|| p.text()).unwrap_or_default());
            }
            PartKind::Text => html.push_str(&mail_parser::text_to_html(&p.text().unwrap_or_default())),
            _ => {
                if let Some(c) = p.content_id() {
                    html.push_str(&format!("<p><img src=\"cid:{}\"></p>", c.replace(['"', '<', '>'], "")));
                }
            }
        }
    }
    if real_html {
        out.html = Some(html);
    }
    let text: Vec<String> =
        m.text_body().filter(|p| matches!(p.kind(), PartKind::Text)).filter_map(|p| p.text().map(|t| flowed(&p, &t))).collect();
    if !text.is_empty() {
        out.text = Some(text.join("\r\n"));
    }
    if text.is_empty() && !real_html && m.parts().any(|p| p.has_problems()) {
        out.problems.push("Parts of this message are damaged. What could be read is shown.".into());
    }
}

/// `format=flowed` text has soft line ends that should be joined for reading.
fn flowed(p: &MessagePart, t: &str) -> String {
    let has =
        |name: &str, value: &str| p.content_type().and_then(|c| c.attribute(name)).is_some_and(|f| f.eq_ignore_ascii_case(value));
    if !has("format", "flowed") {
        return t.to_owned();
    }
    let delsp = has("delsp", "yes");
    let mut out = String::with_capacity(t.len());
    let mut open: Option<usize> = None;
    for line in t.lines() {
        let quote = line.bytes().take_while(|b| *b == b'>').count();
        let body = line[quote..].strip_prefix(' ').unwrap_or(&line[quote..]);
        if open != Some(quote) {
            if open.is_some() {
                out.push_str("\r\n");
            }
            if quote > 0 {
                out.push_str(&">".repeat(quote));
                out.push(' ');
            }
        }
        if body != "-- " && body.ends_with(' ') {
            out.push_str(if delsp { &body[..body.len() - 1] } else { body });
            open = Some(quote);
        } else {
            out.push_str(body);
            out.push_str("\r\n");
            open = None;
        }
    }
    out
}

fn attachments(m: &MessageRef, want: Want, out: &mut Mail) {
    for p in m.attachments() {
        let index = out.attachments.len();
        let mime = p.content_type().map_or_else(String::new, |c| {
            format!("{}/{}", c.ctype(), c.subtype().unwrap_or("octet-stream")).to_ascii_lowercase()
        });
        let name = p.attachment_name().unwrap_or("").to_owned();
        if mime == "application/ms-tnef" || name.eq_ignore_ascii_case("winmail.dat") {
            // The positions inside follow on from here.
            let inner_want = match want {
                Want::One(i) if i >= index => Want::One(i - index),
                Want::Everything => Want::Everything,
                _ => Want::Outline,
            };
            if let Some(t) = tnef::read(&p.decoded(), inner_want) {
                if out.text.as_ref().is_none_or(|t| t.trim().is_empty()) && out.html.is_none() {
                    out.text = t.text;
                    out.html = t.html;
                }
                out.attachments.extend(t.attachments);
                continue;
            }
        }
        let mut a = Attachment { name, mime, cid: p.content_id().map(super::mapi::id), ..Default::default() };
        a.inline = a.cid.as_ref().is_some_and(|c| out.html.as_ref().is_some_and(|h| h.contains(&format!("cid:{c}"))));
        if let PartKind::Message(inner) = p.kind() {
            a.message = true;
            a.mime = "message/rfc822".into();
            let raw = inner.raw();
            a.size = raw.len() as u64;
            if a.name.is_empty() {
                let s = inner.headers().subject().unwrap_or("").trim();
                a.name = format!("{}.eml", if s.is_empty() { "Message" } else { s });
            }
            if want.includes(index) {
                a.data = Some(raw.to_vec());
            }
        } else {
            a.size = p.decoded_len() as u64;
            if want.includes(index) {
                let (d, problems) = p.decoded_checked();
                if !problems.is_empty() {
                    a.problem = Some("Part of this attachment is damaged. It may not open.".into());
                }
                a.size = d.len() as u64;
                a.data = Some(d.into_owned());
            }
        }
        if a.name.is_empty() {
            a.name = format!("Attachment {}{}", index + 1, rfc822::extension(&a.mime));
        }
        out.attachments.push(a);
    }
}

/// Files written straight into the text, as mail programs did before MIME.
fn uuencoded(text: &mut String, want: Want, out: &mut Vec<Attachment>) {
    if !text.contains("begin ") {
        return;
    }
    let mut kept = String::with_capacity(text.len());
    let mut file: Option<(String, Vec<u8>, String)> = None;
    for line in text.split_inclusive('\n') {
        let l = line.trim_end_matches(['\r', '\n']);
        if let Some((name, data, raw)) = &mut file {
            raw.push_str(line);
            let b = l.as_bytes();
            if l == "end" {
                let index = out.len();
                out.push(Attachment {
                    name: std::mem::take(name),
                    mime: "application/octet-stream".into(),
                    size: data.len() as u64,
                    data: want.includes(index).then(|| std::mem::take(data)),
                    ..Default::default()
                });
                file = None;
            } else if !l.is_empty() && l != "`" {
                let n = usize::from(b[0].wrapping_sub(32) & 63);
                let need = (n * 4).div_ceil(3);
                if b.len() - 1 < need || b.iter().any(|c| !(32..=96).contains(c)) {
                    // Not really a file, only text that looked like one.
                    kept.push_str(raw);
                    file = None;
                    continue;
                }
                let start = data.len();
                for g in b[1..].chunks(4) {
                    let v = |i: usize| u32::from(g.get(i).map_or(0, |c| c.wrapping_sub(32) & 63));
                    let x = v(0) << 18 | v(1) << 12 | v(2) << 6 | v(3);
                    data.extend_from_slice(&x.to_be_bytes()[1..]);
                }
                data.truncate(start + n);
            }
            continue;
        }
        let begin = l.strip_prefix("begin ").and_then(|r| {
            let (mode, name) = r.split_once(' ')?;
            let octal = matches!(mode.len(), 3 | 4) && mode.bytes().all(|c| (b'0'..=b'7').contains(&c));
            (octal && !name.trim().is_empty()).then(|| name.trim().to_owned())
        });
        match begin {
            Some(name) => file = Some((name, vec![], line.to_owned())),
            None => kept.push_str(line),
        }
    }
    if let Some((_, _, raw)) = file {
        kept.push_str(&raw);
    }
    *text = kept;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_uuencoded_files_come_out() {
        let raw = b"From: a@b.c\r\nSubject: x\r\n\r\nLook:\r\nbegin 644 cat.txt\r\n#0V%T\r\n`\r\nend\r\nBye\r\n";
        let m = read(raw, Want::Everything);
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(m.attachments[0].name, "cat.txt");
        assert_eq!(m.attachments[0].data.as_deref(), Some(&b"Cat"[..]));
        assert_eq!(m.text.unwrap(), "Look:\r\nBye\r\n");
        let not = read(b"Subject: x\r\n\r\nbegin 644 the day\r\nwith a smile\r\n", Want::Everything);
        assert!(not.attachments.is_empty() && not.text.unwrap().contains("begin 644 the day"));
    }

    #[test]
    fn flowed_text_is_joined() {
        let raw = b"Content-Type: text/plain; format=flowed\r\n\r\nOne \r\ntwo\r\n> a \r\n> b\r\n-- \r\nMe\r\n";
        assert_eq!(read(raw, Want::Outline).text.unwrap(), "One two\r\n> a b\r\n-- \r\nMe\r\n");
    }

    #[test]
    fn labels_dates_and_ids() {
        let raw = b"Date: Fri, 12 Mar 2004 09:15:00 +0100\r\nMessage-ID: <1@x>\r\nIn-Reply-To: Your message of today <0@x>\r\nX-Gmail-Labels: =?UTF-8?Q?Caf=C3=A9,Unread?=\r\nFrom: \"Ann B\" <ann@x.org>\r\n\r\nhi";
        let m = read(raw, Want::Outline);
        assert_eq!((m.date, m.zone), (Some(1_079_079_300), Some(60)));
        assert_eq!(m.message_id, "1@x");
        assert_eq!(m.refs, ["0@x"]);
        assert_eq!(m.labels, ["Café", "Unread"]);
        assert!(m.unread);
        assert_eq!(m.from, Person::new("Ann B", "ann@x.org"));
    }
}
