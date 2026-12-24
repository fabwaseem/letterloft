// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Finds messages in MBOX files: one big text file with a `From ` line before each message.
//! Many programs wrote these, none quite the same way, so a separator has to look right from
//! both sides before it counts.
use super::pst::ReadAt;

const CHUNK: usize = 8 << 20;
/// Enough to see the whole separator line and the header line that follows it.
const LOOK: usize = 4096;
/// Text before a separator that is needed to tell whether a blank line comes first.
const BACK: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Where the message itself starts, after its `From ` line.
    pub start: u64,
    pub len: u64,
}

pub fn looks_like(head: &[u8]) -> bool {
    let at = head.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
    let h = head[at..].strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&head[at..]);
    h.starts_with(b"From ") && separator(h).is_some()
}

/// Whether text starting with `From ` really separates two messages. Gives the length of the line.
fn separator(b: &[u8]) -> Option<usize> {
    let end = memchr::memchr(b'\n', b)?;
    let line = &b[5..end];
    let words = line.split(u8::is_ascii_whitespace).filter(|w| !w.is_empty()).count();
    let time = line.windows(5).any(|w| {
        w[2] == b':' && w[0].is_ascii_digit() && w[1].is_ascii_digit() && w[3].is_ascii_digit() && w[4].is_ascii_digit()
    });
    if !(time && words >= 4 || words <= 2) {
        return None;
    }
    let next = &b[end + 1..];
    if next.is_empty() {
        return Some(end + 1);
    }
    let colon = next.iter().take(200).position(|c| !(33..127).contains(c) || *c == b':');
    let header = colon.is_some_and(|c| c > 0 && next[c] == b':');
    (header || next.starts_with(b">From ") || (time && (next[0] == b'\n' || next.starts_with(b"\r\n")))).then_some(end + 1)
}

/// Calls `found` for each message in order. Return false from it to stop.
pub fn scan(file: &dyn ReadAt, from: u64, mut found: impl FnMut(Span) -> bool) -> std::io::Result<()> {
    let size = file.len();
    let mut buf = vec![0u8; BACK + CHUNK + LOOK];
    let finder = memchr::memmem::Finder::new(b"From ");
    let mut open: Option<u64> = None;
    let mut at = from;
    while at < size {
        // The buffer begins a little before `at`, so the text before a match is always there.
        let base = at.saturating_sub(BACK as u64);
        let skip = (at - base) as usize;
        let mut got = 0;
        while got < buf.len() {
            let n = file.read_at(base + got as u64, &mut buf[got..])?;
            if n == 0 {
                break;
            }
            got += n;
        }
        let b = &buf[..got];
        let last = got < buf.len();
        let limit = if last { got } else { skip + CHUNK };
        let mut p = skip;
        while let Some(i) = finder.find(&b[p..]).map(|i| p + i).filter(|i| *i < limit) {
            p = i + 5;
            let absolute = base + i as u64;
            let before = &b[..i];
            let blank = absolute == 0
                || before.ends_with(b"\n\n")
                || before.ends_with(b"\n\r\n")
                || (i <= BACK && before.iter().all(u8::is_ascii_whitespace));
            if !blank {
                continue;
            }
            let Some(line) = separator(&b[i..]) else { continue };
            if let Some(s) = open.replace(absolute + line as u64) {
                let gap = if before.ends_with(b"\r\n") { 2 } else { 1 };
                if !found(Span { start: s, len: absolute.saturating_sub(gap).saturating_sub(s) }) {
                    return Ok(());
                }
            }
        }
        if last {
            break;
        }
        at = base + limit as u64;
    }
    if let Some(s) = open {
        // The blank line after the last message belongs to the file, not to the message.
        let mut tail = [0u8; 4];
        let n = file.read_at(size.saturating_sub(4), &mut tail)?;
        let gap = match &tail[..n] {
            t if t.ends_with(b"\r\n\r\n") => 2,
            t if t.ends_with(b"\n\n") => 1,
            _ => 0,
        };
        found(Span { start: s, len: size.saturating_sub(gap).saturating_sub(s) });
    }
    Ok(())
}

/// Undoes the `>` that writers put before lines starting with `From `.
pub fn unquote(raw: Vec<u8>) -> Vec<u8> {
    if memchr::memmem::find(&raw, b">From ").is_none() {
        return raw;
    }
    let mut out = Vec::with_capacity(raw.len());
    for l in raw.split_inclusive(|b| *b == b'\n') {
        let marks = l.iter().take_while(|b| **b == b'>').count();
        out.extend_from_slice(if marks > 0 && l[marks..].starts_with(b"From ") { &l[1..] } else { l });
    }
    out
}

/// Adds one message to an MBOX file being written, in the reversible `mboxrd` style.
pub fn append(out: &mut impl std::io::Write, raw: &[u8], from: &str, when: i64) -> std::io::Result<()> {
    let c = super::dates::civil(when, 0);
    let who: String = from.chars().filter(|c| c.is_ascii_graphic()).collect();
    writeln!(
        out,
        "From {} {} {} {:2} {:02}:{:02}:{:02} {}",
        if who.is_empty() { "MAILER-DAEMON" } else { &who },
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][c.weekday as usize % 7],
        &super::dates::MONTHS[c.month as usize - 1][..3],
        c.day,
        c.hour,
        c.minute,
        c.second,
        c.year
    )?;
    for l in raw.split_inclusive(|b| *b == b'\n') {
        let marks = l.iter().take_while(|b| **b == b'>').count();
        if l[marks..].starts_with(b"From ") {
            out.write_all(b">")?;
        }
        out.write_all(l)?;
    }
    if !raw.ends_with(b"\n") {
        out.write_all(b"\n")?;
    }
    out.write_all(b"\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(b: &[u8]) -> Vec<String> {
        let v = b.to_vec();
        let mut out = vec![];
        scan(&v, 0, |s| {
            out.push(String::from_utf8_lossy(&b[s.start as usize..(s.start + s.len) as usize]).into_owned());
            true
        })
        .unwrap();
        out
    }

    #[test]
    fn splits_on_real_separators_only() {
        let m = all(b"From a@b Thu Jan  1 00:00:00 1998\nSubject: one\n\nFrom here on it is text\n\nFrom now 12:30 we met there at noon\nand left\n\n\nFrom - Fri Mar 12 09:15:00 2004\r\nSubject: two\r\n\r\nbye\r\n\r\nFrom ???@??? Fri Mar 12 09:15:00 2004\r\nTo: x\r\n\r\n");
        assert_eq!(m.len(), 3, "{m:?}");
        assert!(m[0].contains("From here on") && m[0].contains("and left"));
        assert_eq!(m[1], "Subject: two\r\n\r\nbye\r\n");
        assert!(m[2].starts_with("To: x"));
        assert!(all(b"").is_empty() && all(b"hello\n").is_empty());
    }

    #[test]
    fn separators_on_chunk_edges_are_found() {
        for shift in 0..40usize {
            let mut b = b"From a Thu Jan  1 00:00:00 1998\nA: 1\n\n".to_vec();
            b.resize(CHUNK - 20 + shift, b'x');
            b.extend_from_slice(b"\n\nFrom b Thu Jan  1 00:00:00 1998\nA: 2\n\nend\n");
            let mut n = vec![];
            scan(&b, 0, |s| {
                n.push(s);
                true
            })
            .unwrap();
            assert_eq!(n.len(), 2, "shift {shift}");
            assert!(b[n[1].start as usize..].starts_with(b"A: 2"));
        }
    }

    #[test]
    fn writing_and_reading_agree() {
        let bodies = ["Subject: a\n\nFrom me\n>From you\n>>From all\n", "Subject: b\n\nplain", "Subject: c\n\n\n\n"];
        let mut f = vec![];
        for b in bodies {
            append(&mut f, b.as_bytes(), "a@b.c", 1_079_079_300).unwrap();
        }
        let got = all(&f);
        assert_eq!(got.len(), 3);
        assert_eq!(unquote(got[0].clone().into_bytes()), bodies[0].as_bytes());
        assert_eq!(unquote(got[2].clone().into_bytes()), bodies[2].as_bytes());
    }
}
