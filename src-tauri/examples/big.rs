// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Writes a large archive of invented letters, with real conversations and a few letters left out.
//! cargo run --release --example big -- mbox|pst <out> <letters> [attachment KB]
use base64::Engine;
use pstsmith::convert::{ManifestOptions, Output, mail::Converter};
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}
const SOUNDS: [&str; 24] = [
    "ba", "co", "der", "fen", "gor", "hal", "in", "jur", "ka", "lo", "mer", "ne", "os", "per", "qua", "ri", "sta", "tor", "un",
    "ver", "wen", "xi", "ya", "zel",
];
fn word(n: usize) -> String {
    let mut n = n + 24;
    let mut s = String::new();
    while n > 0 {
        s.push_str(SOUNDS[n % 24]);
        n /= 24;
    }
    s
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (kind, out, count) = (a[0].as_str(), PathBuf::from(&a[1]), a[2].parse::<usize>().unwrap());
    let kb = a.get(3).map_or(0, |s| s.parse::<usize>().unwrap());
    let started = Instant::now();
    let mut d = Dice(0x9E37_79B9_7F4A_7C15);
    // A few words are common and most are rare, as in real mail.
    let pick = |d: &mut Dice| {
        let r = d.below(1000) as f64 / 1000.0;
        word((r.powi(4) * 40_000.0) as usize)
    };
    let mut mbox = (kind == "mbox").then(|| std::io::BufWriter::with_capacity(4 << 20, std::fs::File::create(&out).unwrap()));
    let mut pst = (kind == "pst").then(|| {
        let _ = std::fs::remove_file(&out);
        Converter::create(Output::File(out.clone()), &ManifestOptions::default()).unwrap()
    });
    let (mut written, mut left_out, mut thread) = (0usize, 0usize, 0usize);
    let days = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    while written < count {
        thread += 1;
        let subject = format!("{} {} {}", pick(&mut d), pick(&mut d), pick(&mut d));
        let mut at = 946_684_800 + (thread as i64 * 473_000_000 / (count as i64 / 3).max(1)) + d.below(80_000) as i64;
        let people = [d.below(3000), d.below(3000)];
        let mut before: Option<(String, String, String, String)> = None;
        let mut refs = String::new();
        for step in 0..1 + d.below(5) {
            at += 600 + d.below(200_000) as i64;
            let who = people[step % 2];
            let (name, mail) =
                (format!("{} {}", word(who + 50), word(who * 7 + 90)), format!("p{who}@firm{}.example", who % 400));
            let to = people[(step + 1) % 2];
            let day = at.div_euclid(86400);
            let (h, m, s) = (at.rem_euclid(86400) / 3600, at / 60 % 60, at % 60);
            // Days since 1970 to a calendar date.
            let z = day + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z.rem_euclid(146_097);
            let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let (dd, mm) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
            let yy = yoe + era * 400 + i64::from(mm <= 2);
            let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(mm - 1) as usize];
            let id = format!("{thread}.{step}@big.example");
            let mut own = String::new();
            for _ in 0..2 + d.below(5) {
                for _ in 0..20 + d.below(50) {
                    own.push_str(&pick(&mut d));
                    own.push(' ');
                }
                own.push_str("\n\n");
            }
            let mut body = own.clone();
            if let Some((_, who, when, text)) = &before {
                body.push_str(&format!("On {when}, {who} wrote:\n"));
                for l in text.lines() {
                    body.push_str("> ");
                    body.push_str(l);
                    body.push('\n');
                }
            }
            let mut b = format!(
                "From: {name} <{mail}>\nTo: {} {} <p{to}@firm{}.example>\nDate: {}, {dd} {month} {yy} {h:02}:{m:02}:{s:02} +0000\nMessage-ID: <{id}>\nSubject: {}{subject}\n",
                word(to + 50),
                word(to * 7 + 90),
                to % 400,
                days[day.rem_euclid(7) as usize],
                if step > 0 { "Re: " } else { "" }
            );
            if let Some((parent, ..)) = &before {
                b.push_str(&format!("In-Reply-To: <{parent}>\nReferences: {refs}\n"));
            }
            refs.push_str(&format!("<{id}> "));
            b.push_str("MIME-Version: 1.0\n");
            if kb > 0 && d.below(5) == 0 {
                let mut raw = vec![0u8; kb * 1024 / 2 + d.below(kb * 1024)];
                for c in raw.chunks_mut(8) {
                    let v = d.next().to_le_bytes();
                    c.copy_from_slice(&v[..c.len()]);
                }
                b.push_str(
                    "Content-Type: multipart/mixed; boundary=\"==b==\"\n\n--==b==\nContent-Type: text/plain; charset=utf-8\n\n",
                );
                b.push_str(&body);
                b.push_str(&format!("\n--==b==\nContent-Type: application/octet-stream\nContent-Disposition: attachment; filename=\"{}.bin\"\nContent-Transfer-Encoding: base64\n\n", pick(&mut d)));
                for l in base64::engine::general_purpose::STANDARD.encode(&raw).as_bytes().chunks(76) {
                    b.push_str(std::str::from_utf8(l).unwrap());
                    b.push('\n');
                }
                b.push_str("--==b==--\n");
            } else {
                b.push_str("Content-Type: text/plain; charset=utf-8\n\n");
                b.push_str(&body);
            }
            before = Some((id, name, format!("{dd} {month} {yy} at {h:02}:{m:02}"), own));
            // One in 500 is lost. It is only known when somebody answered it.
            if d.below(500) == 0 {
                left_out += 1;
                continue;
            }
            if let Some(w) = &mut mbox {
                write!(w, "From {mail} Thu Jan  1 00:00:00 2000\n{b}\n").unwrap();
            }
            if let Some(c) = &mut pst {
                c.add_eml(&["Inbox", &format!("Year {yy}")], b.replace('\n', "\r\n").as_bytes()).unwrap();
            }
            written += 1;
            if written >= count {
                break;
            }
        }
    }
    if let Some(mut w) = mbox {
        w.flush().unwrap();
    }
    if let Some(c) = pst {
        c.finish().unwrap();
    }
    println!(
        "{written} letters, {left_out} left out, {} MB in {:.0} s",
        std::fs::metadata(&out).unwrap().len() >> 20,
        started.elapsed().as_secs_f64()
    );
}
