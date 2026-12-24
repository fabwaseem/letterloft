// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Damaged files, a second opinion on PST files, and the oldest PST format.
mod common;
use common::*;
use letterloft_lib::core::pst::{self, Pst, codec, messages, ndb::Format};
use letterloft_lib::core::{eml, html, mapi::Want, mbox, msg, quotes, rtf, tnef};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Changes, cuts and doubles pieces, the way broken disks and hostile senders do.
fn damage(b: &[u8], d: &mut Dice) -> Vec<u8> {
    let mut b = b.to_vec();
    if b.is_empty() {
        return b;
    }
    for _ in 0..=d.roll(24) {
        let at = d.roll(b.len());
        match d.roll(7) {
            0 => b[at] = d.0 as u8,
            1 => b[at] ^= 1 << d.roll(8),
            2 => b[at] = [0, 0xFF, 0x7F, 0x80][d.roll(4)],
            3 => {
                let end = (at + 4).min(b.len());
                b[at..end].fill(0xFF);
            }
            4 => {
                let (from, n) = (d.roll(b.len()), d.roll(200));
                for i in 0..n {
                    if at + i < b.len() && from + i < b.len() {
                        b[at + i] = b[from + i];
                    }
                }
            }
            5 if d.roll(6) == 0 => b.truncate(at.max(1)),
            _ => {
                let end = (at + d.roll(64)).min(b.len());
                b[at..end].fill(0);
            }
        }
    }
    b
}

fn read_pst(b: Vec<u8>) -> usize {
    let Ok(p) = Pst::open(Box::new(b)) else { return 0 };
    let p = Arc::new(p);
    let names = Arc::new(messages::names(&p));
    let Ok(o) = messages::outline(&p) else { return 0 };
    o.messages
        .iter()
        .take(60)
        .filter(|(nid, _)| {
            messages::PstMessage::open(&p, &names, *nid).is_ok_and(|m| !m.read(Want::Everything).subject.is_empty())
        })
        .count()
}

/// Runs a reader over thousands of damaged versions of real files. It may refuse them, but
/// it must not crash, hang or use endless memory.
fn fuzz(what: &str, files: Vec<PathBuf>, seconds: u64, read: fn(Vec<u8>)) {
    if files.is_empty() {
        eprintln!("{what} was not tested: its files are not on this PC, see docs/DEVELOPMENT.md");
        return;
    }
    let seeds: Vec<Vec<u8>> = files.iter().map(|f| std::fs::read(f).unwrap()).collect();
    let mut d = Dice(0x9E37_79B9_7F4A_7C15);
    let (start, mut n, mut slowest) = (Instant::now(), 0u32, Duration::ZERO);
    std::panic::set_hook(Box::new(|_| {}));
    while start.elapsed() < Duration::from_secs(seconds) {
        for (i, s) in seeds.iter().enumerate() {
            let before = d.0;
            let b = damage(s, &mut d);
            let t = Instant::now();
            let ok = std::panic::catch_unwind(|| read(b)).is_ok();
            slowest = slowest.max(t.elapsed());
            if !ok {
                let _ = std::panic::take_hook();
                let b = damage(s, &mut Dice(before));
                eprintln!("{what} crashed on {} with dice {before}", files[i].display());
                read(b);
                panic!("{what} crashed once and not again");
            }
            n += 1;
        }
    }
    println!("{what}: {n} damaged files, slowest {slowest:?}");
    assert!(slowest < Duration::from_secs(20), "{what} took {slowest:?}");
}

fn all(folder: &str, end: &str) -> Vec<PathBuf> {
    published(folder)
        .into_iter()
        .flat_map(|d| std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()))
        .filter(|p| p.to_string_lossy().ends_with(end))
        .collect()
}
const LONG: u64 = 12;

/// A small Outlook file from invented letters. The published archives named in
/// docs/DEVELOPMENT.md are not in the repository; tests use them as well where they are there.
fn made(room: &Room) -> PathBuf {
    use pstsmith::convert::{ManifestOptions, Output, mail::Converter};
    let p = room.0.join("made.pst");
    let mut c = Converter::create(Output::File(p.clone()), &ManifestOptions::default()).unwrap();
    for (i, m) in office().iter().enumerate() {
        c.add_eml(&[if i % 2 == 0 { "Inbox" } else { "Sent" }], &m.raw()).unwrap();
    }
    c.finish().unwrap();
    p
}

#[test]
fn damaged_pst_files_do_no_harm() {
    let room = Room::new("fuzz-pst");
    let mut f = vec![made(&room)];
    f.extend(all("libpst", ".pst"));
    f.extend(all("tika", ".pst"));
    f.extend(all("ms", ".pst"));
    f.retain(|p| std::fs::metadata(p).unwrap().len() < 1_500_000);
    fuzz("PST", f, LONG * 2, |b| {
        read_pst(b);
    });
}

#[test]
fn damaged_msg_and_tnef_files_do_no_harm() {
    let mut f = all("poi", ".msg");
    f.extend(all("tika", ".msg"));
    f.retain(|p| std::fs::metadata(p).unwrap().len() < 400_000);
    fuzz("MSG", f, LONG, |b| {
        msg::read(&b, Want::Everything);
    });
    let mut f = all("poi", ".dat");
    f.extend(all("tika", ".dat"));
    fuzz("TNEF", f, LONG / 2, |b| {
        tnef::read(&b, Want::Everything);
    });
}

#[test]
fn damaged_mail_rtf_and_html_do_no_harm() {
    let room = Room::new("fuzz");
    let mut f = all("tika", ".mbox");
    f.extend(office().iter().enumerate().map(|(i, m)| room.put(&format!("{i}.eml"), &m.raw())));
    f.push(room.put(
        "a.html",
        b"<table><tr><td style='width:3px;background:url(http://a.example/x)'><img src=cid:a><a href='javascript:1'>x</a><svg><script>1</script></svg><style>@import 'x';p{color:red}</style><math><mi>",
    ));
    f.push(room.put(
        "a.rtf",
        br"{\rtf1\ansi\ansicpg1252\fromhtml1{\*\htmltag64 <p>}Gr\'fc\'dfe \u8364?{\*\htmltag72 </p>}\par{\pict\bin4 abcd}}",
    ));
    fuzz("mail", f, LONG, |b| {
        let m = eml::read(&b, Want::Everything);
        m.body_text();
        let text = String::from_utf8_lossy(&b).into_owned();
        for h in m.html.iter().chain([&text]) {
            let c = html::clean(h, &|_| None);
            assert!(!c.html.to_lowercase().contains("<script"));
        }
        let parts = quotes::split(&quotes::source(&m));
        quotes::changes(&parts.own, &text);
        rtf::convert(&b);
        rtf::unpack(&b);
        let _ = mbox::scan(&b, 0, |_| true);
    });
}

/// Every folder and subject as Microsoft's own open source reader sees them.
fn second_opinion(path: &Path) -> BTreeMap<String, Vec<String>> {
    use outlook_pst::ltp::prop_context::PropertyValue;
    use outlook_pst::messaging::{folder::Folder, store::Store};
    use outlook_pst::ndb::node_id::NodeId;
    use std::rc::Rc;
    fn walk(s: &Rc<dyn Store>, f: &Rc<dyn Folder>, at: &str, out: &mut BTreeMap<String, Vec<String>>) {
        let id = |row: u32| s.properties().make_entry_id(NodeId::from(row)).unwrap();
        let list = out.entry(at.to_owned()).or_default();
        for r in f.contents_table().iter().flat_map(|t| t.rows_matrix()) {
            // It refuses a few letters that miss their list of recipients.
            let m = match s.open_message(&id(u32::from(r.id())), None) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let subject = match m.properties().get(0x0037) {
                Some(PropertyValue::Unicode(v)) => v.to_string(),
                Some(PropertyValue::String8(v)) => v.to_string(),
                _ => String::new(),
            };
            // Subjects begin with two characters that say how long their "Re:" is.
            let mut c = subject.chars();
            if c.clone().next() == Some('\u{1}') {
                c.next();
                c.next();
            }
            list.push(c.as_str().trim().to_owned());
        }
        list.sort();
        for r in f.hierarchy_table().iter().flat_map(|t| t.rows_matrix()) {
            let Ok(g) = s.open_folder(&id(u32::from(r.id()))) else { continue };
            let name = g.properties().display_name().unwrap_or_default();
            walk(s, &g, &format!("{at}/{name}"), out);
        }
    }
    let s = outlook_pst::open_store(path).unwrap();
    let root = s.open_folder(&s.properties().ipm_sub_tree_entry_id().unwrap()).unwrap();
    let mut out = BTreeMap::new();
    walk(&s, &root, "", &mut out);
    out.retain(|_, v| !v.is_empty());
    out
}

fn own_opinion(path: &Path) -> BTreeMap<String, Vec<String>> {
    let p = Arc::new(Pst::open(Box::new(std::fs::read(path).unwrap())).unwrap());
    let names = Arc::new(messages::names(&p));
    let o = messages::outline(&p).unwrap();
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (nid, f) in &o.messages {
        let mut at = String::new();
        let mut f = *f;
        while let Some(i) = f {
            at = format!("/{}{at}", o.folders[i].name);
            f = o.folders[i].parent;
        }
        let m = messages::PstMessage::open(&p, &names, *nid).unwrap().read(Want::Outline);
        out.entry(at).or_default().push(m.subject.trim().to_owned());
    }
    out.values_mut().for_each(|v| v.sort());
    out
}

#[test]
fn a_second_reader_sees_the_same_letters() {
    let room = Room::new("second");
    let mut f = vec![made(&room)];
    f.extend(all("libpst", ".pst"));
    f.extend(all("tika", ".pst"));
    f.extend(all("ms", ".pst"));
    f.extend(all("pstx", ".pst"));
    for p in f {
        let theirs = second_opinion(&p);
        let own = own_opinion(&p);
        for (at, list) in &theirs {
            // Letters outside every folder are shown in one named after the file.
            let mut own = match at.as_str() {
                "" => own.iter().find(|(k, _)| k.matches('/').count() == 1).map(|x| x.1.clone()).unwrap_or_default(),
                _ => own.get(at).cloned().unwrap_or_default(),
            };
            for subject in list {
                let i = own
                    .iter()
                    .position(|x| x == subject)
                    .unwrap_or_else(|| panic!("{} {at:?}: {subject:?} in {own:?}", p.display()));
                own.remove(i);
            }
        }
        let count = |m: &BTreeMap<String, Vec<String>>| m.values().map(Vec::len).sum::<usize>();
        println!("{}: {} letters agree of {}", p.display(), count(&theirs), count(&own));
    }
}

/* The oldest format ------------------------------------------------------- */

/// Writes the contents of a Unicode PST again in the format of Outlook 97 to 2002, as
/// described in [MS-PST]. There is no openly published sample of that format.
struct Ansi {
    out: Vec<u8>,
    blocks: Vec<(u32, u32, u16)>,
    next: u32,
}
const START: usize = 0x4600;
fn signature(at: u32, id: u32) -> u16 {
    let x = at ^ id;
    ((x >> 16) ^ (x & 0xFFFF)) as u16
}
/// Tables of the old format number their rows with two bytes instead of four.
fn narrow(b: &[u8]) -> Vec<u8> {
    let u16_at = |at: usize| usize::from(u16::from_le_bytes([b[at], b[at + 1]]));
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let map = u16_at(0);
    let ends: Vec<usize> = (0..=u16_at(map)).map(|i| u16_at(map + 4 + i * 2)).collect();
    let mut parts: Vec<Vec<u8>> = ends.windows(2).map(|w| b[w[0]..w[1]].to_vec()).collect();
    let slot = |hid: u32| (hid >> 5) as usize - 1;
    let index = slot(u32_at(&parts[slot(u32_at(b, 4))], 10));
    assert_eq!(parts[index][..4], [0xB5, 4, 4, 0], "only small tables are written");
    parts[index][2] = 2;
    let rows = u32_at(&parts[index], 4);
    if rows != 0 {
        let r = &mut parts[slot(rows)];
        *r = r.as_chunks::<8>().0.iter().flat_map(|r| r[..6].to_vec()).collect();
    }
    let mut out = b[..ends[0]].to_vec();
    let mut starts = vec![];
    for p in &parts {
        starts.push(out.len() as u16);
        out.extend(p);
    }
    starts.push(out.len() as u16);
    out.resize(out.len().next_multiple_of(2), 0);
    let at = out.len() as u16;
    out[..2].copy_from_slice(&at.to_le_bytes());
    out.extend(&b[map..map + 4]);
    out.extend(starts.iter().flat_map(|s| s.to_le_bytes()));
    out
}
impl Ansi {
    fn block(&mut self, data: &[u8], internal: bool) -> u32 {
        assert!(data.len() <= 8180);
        self.next += 4;
        let id = self.next | if internal { 2 } else { 0 };
        let at = self.out.len() as u32;
        let total = (data.len() + 12).next_multiple_of(64);
        self.out.extend_from_slice(data);
        self.out.resize(at as usize + total - 12, 0);
        self.out.extend((data.len() as u16).to_le_bytes());
        self.out.extend(signature(at, id).to_le_bytes());
        self.out.extend(id.to_le_bytes());
        self.out.extend(codec::crc(data).to_le_bytes());
        self.blocks.push((id, at, data.len() as u16));
        id
    }
    fn data(&mut self, from: &Pst, bid: u64) -> u32 {
        let leaves = from.leaves(bid).unwrap();
        let ids: Vec<u32> = leaves
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let mut b = from.block(*l).unwrap();
                if i == 0 && b.get(2..4) == Some(&[0xEC, 0x7C]) {
                    b = narrow(&b);
                }
                self.block(&b, false)
            })
            .collect();
        match ids[..] {
            [] => 0,
            [one] => one,
            _ => {
                let total = from.data(bid).unwrap().len() as u32;
                let mut b = vec![1, 1];
                b.extend((ids.len() as u16).to_le_bytes());
                b.extend(total.to_le_bytes());
                b.extend(ids.iter().flat_map(|i| i.to_le_bytes()));
                self.block(&b, true)
            }
        }
    }
    fn subs(&mut self, from: &Pst, bid: u64) -> u32 {
        let mut all: Vec<_> = from.subnodes(bid).unwrap().into_values().collect();
        if all.is_empty() {
            return 0;
        }
        all.sort_by_key(|n| n.nid);
        let mut b = vec![2, 0];
        b.extend((all.len() as u16).to_le_bytes());
        for n in all {
            let (d, s) = (self.data(from, n.data), self.subs(from, n.sub));
            b.extend([n.nid, d, s].iter().flat_map(|x| x.to_le_bytes()));
        }
        self.block(&b, true)
    }
    fn page(&mut self, kind: u8, level: u8, size: usize, entries: &[Vec<u8>]) -> (u32, u32) {
        self.out.resize(self.out.len().next_multiple_of(512), 0);
        self.next += 4;
        let (at, id) = (self.out.len() as u32, self.next);
        let mut p: Vec<u8> = entries.concat();
        p.resize(496, 0);
        p.extend([entries.len() as u8, (496 / size) as u8, size as u8, level]);
        let crc = codec::crc(&p);
        p.extend([kind, kind]);
        p.extend(signature(at, id).to_le_bytes());
        p.extend(id.to_le_bytes());
        p.extend(crc.to_le_bytes());
        assert_eq!(p.len(), 512);
        self.out.extend(p);
        (id, at)
    }
    /// A tree of pages over entries that begin with their key.
    fn tree(&mut self, kind: u8, size: usize, entries: Vec<Vec<u8>>) -> (u32, u32) {
        let (mut level, mut size, mut now) = (0, size, entries);
        loop {
            let mut up = vec![];
            let single = now.len() <= 496 / size;
            for part in now.chunks(496 / size) {
                let (id, at) = self.page(kind, level, size, part);
                if single {
                    return (id, at);
                }
                up.push([&part[0][..4], &id.to_le_bytes(), &at.to_le_bytes()].concat());
            }
            (now, size, level) = (up, 12, level + 1);
        }
    }
}

fn as_ansi(from: &Pst) -> Vec<u8> {
    let mut w = Ansi { out: vec![0; START], blocks: vec![], next: 0x100 };
    let mut nodes = vec![];
    from.every_node(|n| nodes.push(n)).unwrap();
    nodes.sort_by_key(|n| n.nid);
    let entries = nodes
        .iter()
        .map(|n| [n.nid, w.data(from, n.data), w.subs(from, n.sub), n.parent].iter().flat_map(|x| x.to_le_bytes()).collect())
        .collect();
    let mut blocks = w.blocks.clone();
    blocks.sort_unstable();
    let blocks = blocks
        .iter()
        .map(|(id, at, len)| [&id.to_le_bytes()[..], &at.to_le_bytes(), &len.to_le_bytes(), &2u16.to_le_bytes()].concat())
        .collect();
    let nbt = w.tree(0x81, 16, entries);
    let bbt = w.tree(0x80, 12, blocks);
    assert!(w.out.len() < 0x4400 + 253_952, "larger files need more allocation maps");
    let mut h = vec![0u8; 512];
    h[..4].copy_from_slice(b"!BDN");
    h[8..10].copy_from_slice(b"SM");
    h[10..12].copy_from_slice(&14u16.to_le_bytes());
    h[12..14].copy_from_slice(&19u16.to_le_bytes());
    h[14] = 1;
    h[15] = 1;
    let mut put = |at: usize, v: u32| h[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(24, w.next + 4);
    put(28, w.next + 4);
    put(32, 1);
    for i in 0..32 {
        put(36 + i * 4, 0x4000);
    }
    put(168, w.out.len() as u32);
    put(172, 0x4400);
    put(184, nbt.0);
    put(188, nbt.1);
    put(192, bbt.0);
    put(196, bbt.1);
    h[204..460].fill(0xFF);
    h[460] = 0x80;
    let crc = codec::crc(&h[8..479]);
    h[4..8].copy_from_slice(&crc.to_le_bytes());
    w.out[..512].copy_from_slice(&h);
    // The first allocation map says that everything is taken.
    let map = 0x4400;
    w.out[map..map + 496].fill(0xFF);
    let crc = codec::crc(&w.out[map..map + 500]);
    w.out[map + 500..map + 502].fill(0x84);
    w.out[map + 504..map + 508].copy_from_slice(&(map as u32).to_le_bytes());
    w.out[map + 508..map + 512].copy_from_slice(&crc.to_le_bytes());
    w.out
}

#[test]
fn the_oldest_pst_format_is_read() {
    let room = Room::new("ansi");
    let p = made(&room);
    let new = Pst::open(Box::new(std::fs::read(&p).unwrap())).unwrap();
    let old = room.put("old.pst", &as_ansi(&new));
    let q = Pst::open(Box::new(std::fs::read(&old).unwrap())).unwrap();
    assert_eq!(q.format, Format::Ansi);
    assert_eq!(own_opinion(&old), own_opinion(&p));
    assert_eq!(own_opinion(&old).values().map(Vec::len).sum::<usize>(), 6);
    assert_eq!(second_opinion(&old), second_opinion(&p), "the other reader agrees that this is an old PST");
    // And through the whole app, attachments included.
    let app = room.app();
    let id = app.add(&old, None, false).unwrap();
    let a = ready(&app, id);
    assert_eq!((letters(&a), a.problems.load(std::sync::atomic::Ordering::Relaxed)), (6, 0));
    assert_eq!(find(&app, "zanzibar").len(), 1);
    let _ = pst::PstError::NotPst;
}

#[test]
fn winmail_files_are_unpacked() {
    let mut n = 0;
    for p in all("poi", ".dat").into_iter().chain(all("tika", ".dat")) {
        let m = tnef::read(&std::fs::read(&p).unwrap(), Want::Everything).unwrap_or_else(|| panic!("{}", p.display()));
        println!(
            "{}: {:?}, {} characters, {:?}",
            p.display(),
            m.subject,
            m.body_text().len(),
            m.attachments.iter().map(|a| (&a.name, a.data.as_ref().map(Vec::len))).collect::<Vec<_>>()
        );
        assert!(m.attachments.iter().all(|a| a.data.is_some()));
        n += m.attachments.len();
    }
    assert!(n > 5 || n == 0 && published("poi").is_none());
}
