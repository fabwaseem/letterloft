// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Outlook stores formatted mail as compressed RTF, often with the original HTML hidden
//! inside it. This unpacks it and gets the HTML, or failing that the plain words, back out.
use encoding_rs::Encoding;
use std::collections::HashMap;

const START: &[u8] = b"{\\rtf1\\ansi\\mac\\deff0\\deftab720{\\fonttbl;}{\\f0\\fnil \\froman \\fswiss \\fmodern \\fscript \\fdecor MS Sans SerifSymbolArialTimes New RomanCourier{\\colortbl\\red0\\green0\\blue0\r\n\\par \\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx";
const MAX: usize = 64 << 20;

/// Undoes the compression described in [MS-OXRTFCP].
pub fn unpack(b: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let (raw, magic) = (word(4)? as usize, word(8)?);
    let body = b.get(16..)?;
    if magic == 0x414C_454D {
        return Some(body[..raw.min(body.len())].to_vec());
    }
    if magic != 0x7546_5A4C || raw > MAX {
        return None;
    }
    let mut dict = [b' '; 4096];
    dict[..START.len()].copy_from_slice(START);
    let mut at = START.len();
    let mut out = Vec::new();
    let mut input = body.iter().copied();
    'all: while out.len() < raw {
        let Some(flags) = input.next() else { break };
        for bit in 0..8 {
            if flags >> bit & 1 == 0 {
                let Some(c) = input.next() else { break 'all };
                out.push(c);
                dict[at] = c;
                at = (at + 1) % 4096;
            } else {
                let (Some(h), Some(l)) = (input.next(), input.next()) else { break 'all };
                let pair = u16::from_be_bytes([h, l]);
                let from = usize::from(pair >> 4);
                if from == at {
                    break 'all;
                }
                for i in 0..usize::from(pair & 15) + 2 {
                    let c = dict[(from + i) % 4096];
                    out.push(c);
                    dict[at] = c;
                    at = (at + 1) % 4096;
                }
            }
        }
    }
    out.truncate(raw);
    (!out.is_empty()).then_some(out)
}

pub enum Converted {
    Html(String),
    Text(String),
}

#[derive(Clone)]
struct State {
    /// Inside a group whose text is not part of the document.
    hidden: bool,
    /// Inside `\htmlrtf`: text only for RTF readers.
    rtf_only: bool,
    fonts: bool,
    font: i32,
    skip: usize,
}

fn charset(n: i32) -> Option<&'static Encoding> {
    super::mapi::code_page(match n {
        0 => 1252,
        128 => 932,
        129 => 949,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        _ => return None,
    })
}

pub fn convert(rtf: &[u8]) -> Converted {
    let head = &rtf[..rtf.len().min(4096)];
    let html = memchr::memmem::find(head, b"\\fromhtml1").is_some();
    let text = read(rtf, html);
    if html { Converted::Html(text) } else { Converted::Text(text.trim().to_owned()) }
}

fn read(rtf: &[u8], html: bool) -> String {
    let mut out = String::new();
    // 8-bit characters wait here, since one letter may take two of them.
    let mut pending: Vec<u8> = vec![];
    let mut page: Option<&'static Encoding> = None;
    let mut fonts: HashMap<i32, &'static Encoding> = HashMap::new();
    let mut s = State { hidden: false, rtf_only: false, fonts: false, font: -1, skip: 1 };
    let mut stack: Vec<State> = vec![];
    let mut left_to_skip = 0usize;
    let mut i = 0;
    macro_rules! flush {
        () => {
            if !pending.is_empty() {
                let e = fonts.get(&s.font).copied().or(page).unwrap_or(encoding_rs::WINDOWS_1252);
                out.push_str(&e.decode_without_bom_handling(&pending).0);
                pending.clear();
            }
        };
    }
    while i < rtf.len() && out.len() < MAX {
        let c = rtf[i];
        let visible = !s.hidden && !s.rtf_only;
        match c {
            b'{' => {
                flush!();
                if stack.len() > 1000 {
                    break;
                }
                stack.push(s.clone());
                left_to_skip = 0;
                i += 1;
            }
            b'}' => {
                flush!();
                let Some(p) = stack.pop() else { break };
                s = p;
                i += 1;
            }
            b'\\' => {
                let Some(&n) = rtf.get(i + 1) else { break };
                if n == b'\'' {
                    let v = rtf
                        .get(i + 2..i + 4)
                        .and_then(|h| std::str::from_utf8(h).ok())
                        .and_then(|h| u8::from_str_radix(h, 16).ok());
                    i += 4;
                    if left_to_skip > 0 {
                        left_to_skip -= 1;
                    } else if let Some(v) = v.filter(|_| visible) {
                        pending.push(v);
                    }
                    continue;
                }
                if !n.is_ascii_alphabetic() {
                    i += 2;
                    if left_to_skip > 0 {
                        left_to_skip -= 1;
                        continue;
                    }
                    match n {
                        // Only the HTML parts of optional groups are wanted.
                        b'*' => s.hidden = s.hidden || !rtf[i..].starts_with(b"\\htmltag"),
                        b'~' if visible => {
                            flush!();
                            out.push_str(if html { "&nbsp;" } else { "\u{A0}" });
                        }
                        b'_' if visible => pending.push(b'-'),
                        b'\\' | b'{' | b'}' if visible => pending.push(n),
                        b'\r' | b'\n' if visible => pending.push(b'\n'),
                        _ => {}
                    }
                    continue;
                }
                let start = i + 1;
                let mut end = start;
                while rtf.get(end).is_some_and(u8::is_ascii_alphabetic) && end - start < 32 {
                    end += 1;
                }
                let mut stop = end;
                if rtf.get(stop) == Some(&b'-') {
                    stop += 1;
                }
                while rtf.get(stop).is_some_and(u8::is_ascii_digit) && stop - end < 11 {
                    stop += 1;
                }
                let num: Option<i32> = std::str::from_utf8(&rtf[end..stop]).ok().and_then(|t| t.parse().ok());
                i = stop + usize::from(rtf.get(stop) == Some(&b' '));
                match &rtf[start..end] {
                    b"bin" => i = i.saturating_add(num.unwrap_or(0).max(0) as usize),
                    b"ansicpg" => page = super::mapi::code_page(num.unwrap_or(1252).into()),
                    b"fonttbl" => {
                        s.fonts = true;
                        s.hidden = true;
                    }
                    b"colortbl" | b"stylesheet" | b"info" | b"pict" | b"listtable" | b"object" | b"header" | b"footer"
                    | b"generator" | b"themedata" | b"mhtmltag" => s.hidden = true,
                    b"htmlrtf" => {
                        flush!();
                        s.rtf_only = num != Some(0);
                    }
                    b"f" => {
                        flush!();
                        s.font = num.unwrap_or(0);
                    }
                    b"fcharset" if s.fonts => {
                        if let Some(e) = charset(num.unwrap_or(0)) {
                            fonts.insert(s.font, e);
                        }
                    }
                    b"uc" => s.skip = num.unwrap_or(1).clamp(0, 16) as usize,
                    b"u" => {
                        flush!();
                        if visible {
                            let v = num.unwrap_or(0) as u16;
                            // Halves of one character are joined at the end.
                            match char::from_u32(v.into()) {
                                Some(c) => out.push(c),
                                None => out.push_str(&format!("\u{E000}{v:04X}")),
                            }
                        }
                        left_to_skip = s.skip;
                    }
                    _ if !visible => {}
                    word => {
                        let t = match word {
                            b"par" | b"line" | b"row" | b"sect" | b"page" => "\r\n",
                            b"tab" | b"cell" => "\t",
                            b"lquote" => "‘",
                            b"rquote" => "’",
                            b"ldblquote" => "“",
                            b"rdblquote" => "”",
                            b"bullet" => "•",
                            b"endash" => "–",
                            b"emdash" => "—",
                            _ => continue,
                        };
                        flush!();
                        out.push_str(t);
                    }
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                i += 1;
                if left_to_skip > 0 {
                    left_to_skip -= 1;
                } else if visible {
                    pending.push(c);
                }
            }
        }
    }
    flush!();
    join_halves(&out)
}

/// `\u` writes large characters as two numbers, which must be put together again.
fn join_halves(s: &str) -> String {
    if !s.contains('\u{E000}') {
        return s.to_owned();
    }
    let mut units: Vec<u16> = vec![];
    let mut rest = s;
    while let Some(at) = rest.find('\u{E000}') {
        units.extend(rest[..at].encode_utf16());
        rest = &rest[at + 3..];
        match rest.get(..4).and_then(|h| u16::from_str_radix(h, 16).ok()) {
            Some(u) => {
                units.push(u);
                rest = &rest[4..];
            }
            None => units.push(0xE000),
        }
    }
    units.extend(rest.encode_utf16());
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_the_published_example() {
        // From [MS-OXRTFCP] section 4.1.
        let packed = [
            0x2d, 0, 0, 0, 0x2b, 0, 0, 0, 0x4c, 0x5a, 0x46, 0x75, 0xf1, 0xc5, 0xc7, 0xa7, 0x03, 0x00, 0x0a, 0x00, 0x72, 0x63,
            0x70, 0x67, 0x31, 0x32, 0x35, 0x42, 0x32, 0x0a, 0xf3, 0x20, 0x68, 0x65, 0x6c, 0x09, 0x00, 0x20, 0x62, 0x77, 0x05,
            0xb0, 0x6c, 0x64, 0x7d, 0x0a, 0x80, 0x0f, 0xa0u8,
        ];
        assert_eq!(unpack(&packed).unwrap(), b"{\\rtf1\\ansi\\ansicpg1252\\pard hello world}\r\n");
    }

    #[test]
    fn finds_html_inside() {
        let r = br#"{\rtf1\ansi\ansicpg1251\fromhtml1 \deff0{\fonttbl{\f0\fcharset0 Arial;}{\f1\fcharset204 Arial;}}{\*\htmltag64 <p class="a">}\htmlrtf {\f1 \htmlrtf0 \f1 \'cf\'f0\'e8\htmlrtf }\htmlrtf0 {\*\htmltag84 <b>}bold \u8364 ?{\*\htmltag92 </b>}\u-10179 ?\u-8704 ?{\*\htmltag72 </p>}}"#;
        let Converted::Html(h) = convert(r) else { panic!("not html") };
        assert_eq!(h, "<p class=\"a\">При<b>bold €</b>😀</p>");
    }

    #[test]
    fn plain_words() {
        let Converted::Text(t) = convert(br"{\rtf1\ansi{\fonttbl{\f0 Arial;}}{\*\generator X;}Hello\par {\b big} world\tab x}")
        else {
            panic!("not text")
        };
        assert_eq!(t, "Hello\r\nbig world\tx");
    }

    #[test]
    fn junk_does_not_panic() {
        for j in [&b"{\\rtf1\\"[..], b"\\'", b"}}}}", b"{\\u", b"{\\bin99999999999 ", b"{\\*"] {
            convert(j);
            unpack(j);
        }
    }
}
