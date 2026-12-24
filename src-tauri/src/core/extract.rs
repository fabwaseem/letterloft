// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Gets the words out of common attachments so they can be searched. This runs in a separate
//! process with limits on time and memory (see `worker`), because documents from strangers
//! are the likeliest thing to break a parser.
use super::danger::ending;
use super::mapi::{Want, decode8};
use super::{eml, html, msg, rtf};
use std::io::{Cursor, Read};

/// Enough for a long book. More would only slow searching down.
pub const MAX_TEXT: usize = 4 << 20;
const MAX_XML: u64 = 256 << 20;

/// Whether an attachment is worth reading at all.
pub fn wanted(name: &str, mime: &str) -> bool {
    matches!(
        ending(name).as_str(),
        "txt"
            | "csv"
            | "tsv"
            | "log"
            | "md"
            | "ics"
            | "vcf"
            | "json"
            | "xml"
            | "htm"
            | "html"
            | "rtf"
            | "pdf"
            | "doc"
            | "docx"
            | "docm"
            | "dot"
            | "dotx"
            | "xls"
            | "xlsx"
            | "xlsm"
            | "xlsb"
            | "ods"
            | "ppt"
            | "pps"
            | "pptx"
            | "pptm"
            | "ppsx"
            | "odt"
            | "odp"
            | "eml"
            | "msg"
            | "zip"
    ) || mime.starts_with("text/")
        || mime == "application/pdf"
        || mime == "message/rfc822"
}

pub fn text(name: &str, mime: &str, b: &[u8]) -> Result<String, String> {
    let mut out = read(name, mime, b)?;
    if out.len() > MAX_TEXT {
        let mut at = MAX_TEXT;
        while !out.is_char_boundary(at) {
            at -= 1;
        }
        out.truncate(at);
    }
    Ok(out)
}

fn read(name: &str, mime: &str, b: &[u8]) -> Result<String, String> {
    let end = ending(name);
    // Content decides first, since names are often wrong.
    if b.starts_with(b"%PDF") || (end == "pdf" && !b.is_empty()) {
        return pdf_extract::extract_text_from_mem(b).map_err(|e| e.to_string());
    }
    if b.starts_with(b"{\\rtf") {
        return Ok(match rtf::convert(b) {
            rtf::Converted::Html(h) => html::to_text(&h),
            rtf::Converted::Text(t) => t,
        });
    }
    if b.starts_with(b"PK\x03\x04") {
        return zipped(b, &end);
    }
    if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return compound(b, &end);
    }
    if mime == "message/rfc822" || end == "eml" {
        let m = eml::read(b, Want::Outline);
        return Ok(letter(&m));
    }
    if matches!(end.as_str(), "htm" | "html" | "xml") || mime == "text/html" {
        return Ok(html::to_text(&plain(b)));
    }
    if b.iter().take(4000).filter(|c| **c == 0).count() > 20 && !b.starts_with(&[0xFF, 0xFE]) {
        return Err("this is not a text file".into());
    }
    Ok(plain(b))
}

fn letter(m: &super::mail::Mail) -> String {
    let names: Vec<_> = m.attachments.iter().map(|a| a.name.as_str()).collect();
    format!("{}\n{}\n{}\n{}", m.subject, m.from.full(), m.body_text(), names.join("\n"))
}

fn plain(b: &[u8]) -> String {
    match encoding_rs::Encoding::for_bom(b) {
        Some((e, _)) => e.decode(b).0.into_owned(),
        None => decode8(b, None),
    }
}

fn zipped(b: &[u8], end: &str) -> Result<String, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).map_err(|e| e.to_string())?;
    let names: Vec<String> = z.file_names().take(20_000).flatten().map(|n| n.into_owned()).collect();
    let has = |n: &str| names.iter().any(|x| x == n);
    let mut parts: Vec<&String> = if has("word/document.xml") {
        names
            .iter()
            .filter(|n| {
                n.starts_with("word/")
                    && n.ends_with(".xml")
                    && ["document", "header", "footer", "footnotes", "endnotes", "comments"].iter().any(|p| n[5..].starts_with(p))
            })
            .collect()
    } else if has("ppt/presentation.xml") {
        names
            .iter()
            .filter(|n| (n.starts_with("ppt/slides/slide") || n.starts_with("ppt/notesSlides/")) && n.ends_with(".xml"))
            .collect()
    } else if has("xl/workbook.xml") || has("xl/workbook.bin") || end == "ods" {
        return sheets(b);
    } else if has("content.xml") {
        names.iter().filter(|n| *n == "content.xml").collect()
    } else {
        // An ordinary zip file is found by the names inside it.
        return Ok(names.join("\n"));
    };
    parts.sort();
    let mut out = String::new();
    for n in parts {
        let Ok(f) = z.by_name(n) else { continue };
        let mut x = vec![];
        if f.take(MAX_XML).read_to_end(&mut x).is_err() {
            continue;
        }
        xml_text(&x, &mut out);
        if out.len() > MAX_TEXT {
            break;
        }
    }
    Ok(out)
}

/// The text of an Office XML part, with breaks where paragraphs and cells end.
fn xml_text(x: &[u8], out: &mut String) {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_reader(x);
    r.config_mut().check_end_names = false;
    let mut buf = vec![];
    while out.len() < MAX_TEXT {
        match r.read_event_into(&mut buf) {
            Ok(Event::Text(t)) => out.push_str(&t),
            Ok(Event::GeneralRef(g)) => out.push(match &*g {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => ' ',
            }),
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "p" | "h" | "tr" | "table-row" => out.push('\n'),
                "tc" | "table-cell" => out.push(' '),
                _ => {}
            },
            Ok(Event::Empty(e)) if matches!(e.local_name().as_ref(), "tab" | "br" | "s" | "line-break") => out.push(' '),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
}

fn sheets(b: &[u8]) -> Result<String, String> {
    use calamine::{Data, Reader};
    let mut w = calamine::open_workbook_auto_from_rs(Cursor::new(b)).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for name in w.sheet_names() {
        out.push_str(&name);
        out.push('\n');
        let Ok(range) = w.worksheet_range(&name) else { continue };
        for row in range.rows() {
            for c in row {
                if !matches!(c, Data::Empty) {
                    out.push_str(&c.to_string());
                    out.push('\t');
                }
            }
            out.push('\n');
            if out.len() > MAX_TEXT {
                return Ok(out);
            }
        }
    }
    Ok(out)
}

/// Office files from before 2007, and saved Outlook messages.
fn compound(b: &[u8], end: &str) -> Result<String, String> {
    let mut f = cfb::CompoundFile::open(Cursor::new(b)).map_err(|e| e.to_string())?;
    if f.is_stream("/__properties_version1.0") {
        return msg::read(b, Want::Outline).map(|m| letter(&m)).ok_or_else(|| "damaged message".into());
    }
    let mut stream = |n: &str| -> Option<Vec<u8>> {
        let mut v = vec![];
        f.open_stream(n).ok()?.take(MAX_XML).read_to_end(&mut v).ok()?;
        Some(v)
    };
    if let Some(doc) = stream("/WordDocument") {
        let flags = u16_at(&doc, 10).unwrap_or(0);
        if flags & 0x0100 != 0 {
            return Err("this document needs a password".into());
        }
        let table = stream(if flags & 0x0200 != 0 { "/1Table" } else { "/0Table" });
        return word(&doc, table.as_deref()).ok_or_else(|| "damaged Word document".into());
    }
    if let Some(p) = stream("/PowerPoint Document") {
        let mut out = String::new();
        slides(&p, 0, &mut out);
        return Ok(out);
    }
    if f.is_stream("/Workbook") || f.is_stream("/Book") {
        return sheets(b);
    }
    Err(format!("{} files of this kind cannot be read", if end.is_empty() { "unknown" } else { end }))
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    super::pst::u16_at(b, at)
}
fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    super::pst::u32_at(b, at).map(|x| x as usize)
}

/// Word 97 to 2003 keeps its text in pieces, listed in a separate table.
fn word(doc: &[u8], table: Option<&[u8]>) -> Option<String> {
    if u16_at(doc, 0)? != 0xA5EC {
        return None;
    }
    let mut out = String::new();
    let mut add = |bytes: &[u8], wide: bool| {
        let t = if wide { super::pst::ltp::utf16(bytes) } else { decode8(bytes, Some(encoding_rs::WINDOWS_1252)) };
        out.extend(t.chars().map(|c| match c {
            '\r' | '\u{7}' | '\u{B}' | '\u{C}' => '\n',
            c if c.is_control() && c != '\t' => ' ',
            c => c,
        }));
    };
    let pieces = table.and_then(|t| {
        let (at, len) = (u32_at(doc, 0x1A2)?, u32_at(doc, 0x1A6)?);
        let mut clx = t.get(at..at.checked_add(len)?)?;
        while clx.first() == Some(&1) {
            clx = clx.get(3 + usize::from(u16_at(clx, 1)?)..)?;
        }
        if clx.first() != Some(&2) {
            return None;
        }
        let size = u32_at(clx, 1)?;
        clx.get(5..5usize.checked_add(size)?)
    });
    match pieces {
        Some(p) => {
            let n = p.len().checked_sub(4)? / 12;
            for i in 0..n {
                let chars = u32_at(p, (i + 1) * 4)?.checked_sub(u32_at(p, i * 4)?)?;
                let fc = u32_at(p, (n + 1) * 4 + i * 8 + 2)?;
                let wide = fc & 0x4000_0000 == 0;
                let from = if wide { fc } else { (fc & 0x3FFF_FFFF) / 2 };
                let len = if wide { chars.checked_mul(2)? } else { chars };
                if let Some(b) = doc.get(from..from.checked_add(len)?) {
                    add(b, wide);
                }
            }
        }
        None => add(doc.get(u32_at(doc, 0x18)?..u32_at(doc, 0x1C)?)?, false),
    }
    Some(out)
}

/// PowerPoint 97 to 2003: records inside records, two kinds of which hold text.
fn slides(b: &[u8], depth: usize, out: &mut String) {
    let mut at = 0;
    while let (Some(info), Some(kind), Some(len)) = (u16_at(b, at), u16_at(b, at + 2), u32_at(b, at + 4)) {
        let start = at + 8;
        let Some(body) = start.checked_add(len).and_then(|e| b.get(start..e)) else { return };
        match kind {
            0x0FA0 => out.push_str(&super::pst::ltp::utf16(body)),
            0x0FA8 => out.push_str(&decode8(body, Some(encoding_rs::WINDOWS_1252))),
            _ if info & 0xF == 0xF && depth < 32 => slides(body, depth + 1, out),
            _ => {}
        }
        if matches!(kind, 0x0FA0 | 0x0FA8) {
            out.push('\n');
        }
        if out.len() > MAX_TEXT {
            return;
        }
        at = start + len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        for (n, c) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(c.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn reads_office_xml() {
        let d = zip_of(&[(
            "word/document.xml",
            "<w:document><w:p><w:r><w:t>Flour &amp; salt</w:t></w:r></w:p><w:p><w:t>Second</w:t></w:p></w:document>",
        )]);
        assert_eq!(text("a.docx", "", &d).unwrap(), "Flour & salt\nSecond\n");
        assert_eq!(text("a.zip", "", &zip_of(&[("recipes/rye.txt", "x")])).unwrap(), "recipes/rye.txt");
        assert_eq!(text("a.rtf", "", br"{\rtf1 Hello}").unwrap(), "Hello");
        assert_eq!(text("a.txt", "", b"caf\xe9").unwrap(), "café");
    }

    #[test]
    fn junk_fails_politely() {
        for n in ["a.pdf", "a.doc", "a.xls", "a.docx", "a.ppt"] {
            for b in [&b"%PDF-1.4 junk"[..], b"PK\x03\x04junk", &[0xD0, 0xCF, 0x11, 0xE0, 1, 2], b""] {
                let _ = std::panic::catch_unwind(|| text(n, "", b));
            }
        }
    }
}
