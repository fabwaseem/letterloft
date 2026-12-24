// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! The node database layer: header, the two B-trees, blocks, data trees and subnodes.
use super::codec;
use super::*;
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Outlook 97 to 2002, limited to 2 GB.
    Ansi,
    /// Outlook 2003 and later PST, and OST up to Outlook 2010.
    Unicode,
    /// OST from Outlook 2013 and later: 4 KB pages and compressed blocks.
    Ost4k,
}

impl Format {
    fn page_size(self) -> usize {
        if self == Self::Ost4k { 4096 } else { 512 }
    }
    fn wide(self) -> bool {
        self != Self::Ansi
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Ansi => "Outlook 97-2002 (ANSI)",
            Self::Unicode => "Outlook 2003 and later (Unicode)",
            Self::Ost4k => "Outlook 2013 and later OST",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Node {
    pub nid: u32,
    pub data: u64,
    pub sub: u64,
    pub parent: u32,
}

#[derive(Debug, Clone, Copy)]
struct BlockInfo {
    offset: u64,
    stored: u16,
    /// Differs from `stored` only for compressed blocks in the newest OST format.
    full: u16,
}

pub struct Pst {
    file: Box<dyn ReadAt>,
    pub format: Format,
    crypt: u8,
    nodes: u64,
    blocks: u64,
    /// How long the file says it is.
    claimed: u64,
    pages: Mutex<HashMap<u64, Arc<Vec<u8>>>>,
    /// Blocks whose checksum did not match. The data is still used, and the caller is told.
    bad_checksums: AtomicU64,
}

const MAX_DEPTH: usize = 12;
const MAX_CACHED_PAGES: usize = 24_000;
/// No single property or attachment may claim more than this.
pub const MAX_DATA: u64 = 2 << 30;

impl Pst {
    pub fn open(file: Box<dyn ReadAt>) -> Result<Self> {
        let mut h = vec![0u8; 564];
        read_full(&*file, 0, &mut h).map_err(|_| PstError::NotPst)?;
        if &h[0..4] != b"!BDN" {
            return Err(PstError::NotPst);
        }
        let client = &h[8..10];
        if client != b"SM" && client != b"SO" {
            return Err(PstError::NotPst);
        }
        let version = u16_at(&h, 10).unwrap_or(0);
        let format = match version {
            14 | 15 => Format::Ansi,
            // 23 is the usual value, 36 the OST with 4 KB pages; 37 is a protected file.
            21..=23 => Format::Unicode,
            36 => Format::Ost4k,
            37 => return Err(PstError::Protected),
            v => return Err(PstError::Version(v)),
        };
        let bad = PstError::Damaged("file header");
        let (nodes, blocks, crypt) = if format == Format::Ansi {
            (u64::from(u32_at(&h, 188).ok_or(bad.clone())?), u64::from(u32_at(&h, 196).ok_or(bad)?), h[461])
        } else {
            (u64_at(&h, 224).ok_or(bad.clone())?, u64_at(&h, 240).ok_or(bad)?, h[513])
        };
        let claimed = if format == Format::Ansi { u32_at(&h, 168).map(u64::from) } else { u64_at(&h, 184) };
        if crypt == 0x10 {
            return Err(PstError::Protected);
        }
        Ok(Self {
            file,
            format,
            crypt,
            nodes,
            blocks,
            claimed: claimed.unwrap_or(0),
            pages: Mutex::new(HashMap::new()),
            bad_checksums: AtomicU64::new(0),
        })
    }

    pub fn len(&self) -> u64 {
        self.file.len()
    }
    pub fn is_empty(&self) -> bool {
        self.file.is_empty()
    }
    /// How many bytes are gone from the end of the file, such as after a copy that broke off.
    pub fn cut_short(&self) -> u64 {
        self.claimed.saturating_sub(self.file.len())
    }
    pub fn bad_checksums(&self) -> u64 {
        self.bad_checksums.load(Ordering::Relaxed)
    }

    fn page(&self, offset: u64) -> Result<Arc<Vec<u8>>> {
        if let Ok(c) = self.pages.lock()
            && let Some(p) = c.get(&offset)
        {
            return Ok(p.clone());
        }
        let mut buf = vec![0u8; self.format.page_size()];
        read_full(&*self.file, offset, &mut buf).map_err(|_| PstError::Damaged("index page"))?;
        let page = Arc::new(buf);
        if let Ok(mut c) = self.pages.lock() {
            if c.len() > MAX_CACHED_PAGES {
                c.clear();
            }
            c.insert(offset, page.clone());
        }
        Ok(page)
    }

    /// Entries of one B-tree page: (level, entry size, bytes of all entries).
    fn entries<'p>(&self, page: &'p [u8], kind: u8) -> Result<(u8, usize, &'p [u8])> {
        let bad = PstError::Damaged("index page");
        let (meta, trailer, end) = match self.format {
            Format::Ansi => (496, 500, 496),
            Format::Unicode => (488, 496, 488),
            Format::Ost4k => (4056, 4072, 4056),
        };
        if page.get(trailer) != Some(&kind) || page.get(trailer + 1) != Some(&kind) {
            return Err(bad);
        }
        let (count, size, level) = if self.format == Format::Ost4k {
            (usize::from(u16_at(page, meta).ok_or(bad.clone())?), page[meta + 4], page[meta + 5])
        } else {
            (usize::from(page[meta]), page[meta + 2], page[meta + 3])
        };
        let size = usize::from(size);
        let least = match (level, self.format.wide(), kind) {
            (0, true, NBT) => 28,
            (0, true, _) => 20,
            (0, false, NBT) => 16,
            (_, true, _) => 24,
            _ => 12,
        };
        if size < least || count * size > end || usize::from(level) > MAX_DEPTH {
            return Err(bad);
        }
        Ok((level, size, &page[..count * size]))
    }

    fn key(&self, e: &[u8]) -> u64 {
        if self.format.wide() { u64_at(e, 0).unwrap_or(0) } else { u64::from(u32_at(e, 0).unwrap_or(0)) }
    }
    /// The page offset inside an intermediate entry.
    fn child(&self, e: &[u8]) -> u64 {
        if self.format.wide() { u64_at(e, 16).unwrap_or(0) } else { u64::from(u32_at(e, 8).unwrap_or(0)) }
    }

    fn find(&self, root: u64, kind: u8, key: u64) -> Result<Option<Vec<u8>>> {
        let mut at = root;
        let mut last_level = u8::MAX;
        for _ in 0..=MAX_DEPTH {
            let page = self.page(at)?;
            let (level, size, all) = self.entries(&page, kind)?;
            if level >= last_level {
                return Err(PstError::Damaged("index"));
            }
            last_level = level;
            let n = all.len() / size;
            let entry = |i: usize| &all[i * size..(i + 1) * size];
            // The last entry whose key is not above the wanted one.
            let (mut lo, mut hi) = (0, n);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if self.key(entry(mid)) <= key { lo = mid + 1 } else { hi = mid }
            }
            if lo == 0 {
                return Ok(None);
            }
            let e = entry(lo - 1);
            if level == 0 {
                return Ok((self.key(e) == key).then(|| e.to_vec()));
            }
            at = self.child(e);
        }
        Err(PstError::Damaged("index"))
    }

    fn parse_node(&self, e: &[u8]) -> Node {
        if self.format.wide() {
            Node {
                nid: u64_at(e, 0).unwrap_or(0) as u32,
                data: u64_at(e, 8).unwrap_or(0),
                sub: u64_at(e, 16).unwrap_or(0),
                parent: u32_at(e, 24).unwrap_or(0),
            }
        } else {
            let f = |at| u32_at(e, at).unwrap_or(0);
            Node { nid: f(0), data: f(4).into(), sub: f(8).into(), parent: f(12) }
        }
    }

    pub fn node(&self, nid: u32) -> Result<Option<Node>> {
        Ok(self.find(self.nodes, NBT, nid.into())?.map(|e| self.parse_node(&e)))
    }

    /// Visits every node in the file. Damaged index pages are skipped and counted.
    pub fn every_node(&self, mut visit: impl FnMut(Node)) -> Result<u64> {
        // Fails only when the very first page is unreadable.
        self.page(self.nodes).and_then(|p| self.entries(&p, NBT).map(|_| ()))?;
        let mut bad = 0;
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![(self.nodes, u8::MAX)];
        while let Some((at, above)) = stack.pop() {
            if !seen.insert(at) {
                bad += 1;
                continue;
            }
            let Ok(page) = self.page(at) else {
                bad += 1;
                continue;
            };
            match self.entries(&page, NBT) {
                Ok((level, size, all)) if level < above => {
                    if level == 0 {
                        for e in all.chunks_exact(size) {
                            visit(self.parse_node(e));
                        }
                    } else {
                        for e in all.chunks_exact(size).rev() {
                            stack.push((self.child(e), level));
                        }
                    }
                }
                _ => bad += 1,
            }
        }
        Ok(bad)
    }

    fn block_info(&self, bid: u64) -> Result<BlockInfo> {
        // The lowest bit is reserved and never part of the key.
        let e = self.find(self.blocks, BBT, bid & !1)?.ok_or(PstError::Missing("data block"))?;
        let gone = PstError::Damaged("block entry");
        if self.format.wide() {
            let stored = u16_at(&e, 16).ok_or(gone)?;
            let full = if self.format == Format::Ost4k { u16_at(&e, 18).unwrap_or(stored) } else { stored };
            Ok(BlockInfo { offset: u64_at(&e, 8).unwrap_or(0), stored, full })
        } else {
            let stored = u16_at(&e, 8).ok_or(gone)?;
            Ok(BlockInfo { offset: u32_at(&e, 4).unwrap_or(0).into(), stored, full: stored })
        }
    }

    /// One block, checked and decoded.
    pub fn block(&self, bid: u64) -> Result<Vec<u8>> {
        let info = self.block_info(bid)?;
        let (trailer, align) = match self.format {
            Format::Ansi => (12, 64),
            Format::Unicode => (16, 64),
            Format::Ost4k => (24, 512),
        };
        let len = usize::from(info.stored);
        let total = (len + trailer).next_multiple_of(align);
        let mut buf = vec![0u8; total];
        let got = read_some(&*self.file, info.offset, &mut buf)?;
        if got < len {
            return Err(PstError::Damaged("data block (the file ends too early)"));
        }
        // ANSI trailers hold the block id before the checksum, the others after it.
        let at = total - trailer + if self.format == Format::Ansi { 8 } else { 4 };
        if got == total && u32_at(&buf, at) != Some(codec::crc(&buf[..len])) {
            self.bad_checksums.fetch_add(1, Ordering::Relaxed);
        }
        buf.truncate(len);
        if info.full != info.stored && info.full != 0 {
            let mut out = Vec::with_capacity(info.full.into());
            flate2::read::ZlibDecoder::new(&buf[..])
                .take(u64::from(info.full))
                .read_to_end(&mut out)
                .map_err(|_| PstError::Damaged("compressed block"))?;
            buf = out;
        }
        if bid & 2 == 0 {
            codec::decode(self.crypt, bid as u32, &mut buf);
        }
        Ok(buf)
    }

    /// The leaf blocks behind a data block id, in order.
    pub fn leaves(&self, bid: u64) -> Result<Vec<u64>> {
        if bid & !1 == 0 {
            return Ok(vec![]);
        }
        let mut out = vec![];
        self.collect_leaves(bid, 0, &mut out)?;
        Ok(out)
    }

    fn collect_leaves(&self, bid: u64, depth: usize, out: &mut Vec<u64>) -> Result<()> {
        if bid & 2 == 0 {
            out.push(bid);
            return Ok(());
        }
        let bad = PstError::Damaged("data tree");
        if depth > 2 || out.len() > 1 << 20 {
            return Err(bad);
        }
        let b = self.block(bid)?;
        if b.first() != Some(&1) {
            return Err(bad);
        }
        let n = usize::from(u16_at(&b, 2).ok_or(bad.clone())?);
        let width = if self.format.wide() { 8 } else { 4 };
        let ids = b.get(8..8 + n * width).ok_or(bad)?;
        for e in ids.chunks_exact(width) {
            self.collect_leaves(self.key(e), depth + 1, out)?;
        }
        Ok(())
    }

    /// Everything stored behind a data block id, joined.
    pub fn data(&self, bid: u64) -> Result<Vec<u8>> {
        let leaves = self.leaves(bid)?;
        let mut out = vec![];
        for l in leaves {
            out.extend_from_slice(&self.block(l)?);
            if out.len() as u64 > MAX_DATA {
                return Err(PstError::Damaged("oversized value"));
            }
        }
        Ok(out)
    }

    /// Like `data`, but keeps going past unreadable blocks. Returns how many were lost.
    pub fn data_lossy(&self, bid: u64) -> Result<(Vec<u8>, u32)> {
        let leaves = self.leaves(bid)?;
        let (mut out, mut lost) = (vec![], 0);
        for l in leaves {
            match self.block(l) {
                Ok(b) => out.extend_from_slice(&b),
                Err(_) => lost += 1,
            }
            if out.len() as u64 > MAX_DATA {
                return Err(PstError::Damaged("oversized value"));
            }
        }
        Ok((out, lost))
    }

    /// The subnodes of a node, by id.
    pub fn subnodes(&self, bid: u64) -> Result<HashMap<u32, Node>> {
        let mut out = HashMap::new();
        if bid & !1 != 0 {
            self.collect_subnodes(bid, 0, &mut out)?;
        }
        Ok(out)
    }

    fn collect_subnodes(&self, bid: u64, depth: usize, out: &mut HashMap<u32, Node>) -> Result<()> {
        let bad = PstError::Damaged("subnode list");
        let b = self.block(bid)?;
        if depth > 3 || b.first() != Some(&2) || out.len() > 1 << 20 {
            return Err(bad);
        }
        let level = b.get(1).copied().unwrap_or(0);
        let n = usize::from(u16_at(&b, 2).ok_or(bad.clone())?);
        let (start, w) = if self.format.wide() { (8, 8) } else { (4, 4) };
        let size = if level == 0 { 3 * w } else { 2 * w };
        for e in b.get(start..start + n * size).ok_or(bad)?.chunks_exact(size) {
            if level == 0 {
                let nid = self.key(e) as u32;
                out.insert(nid, Node { nid, data: self.key(&e[w..]), sub: self.key(&e[2 * w..]), parent: 0 });
            } else {
                self.collect_subnodes(self.key(&e[w..]), depth + 1, out)?;
            }
        }
        Ok(())
    }
}

const NBT: u8 = 0x81;
const BBT: u8 = 0x80;

fn read_some(f: &dyn ReadAt, mut at: u64, buf: &mut [u8]) -> Result<usize> {
    let mut done = 0;
    while done < buf.len() {
        match f.read_at(at, &mut buf[done..]) {
            Ok(0) => break,
            Ok(n) => {
                done += n;
                at += n as u64;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            // Windows reports reading past the end as an error in some cases.
            Err(e) if at >= f.len() => {
                tracing::debug!("read past the end: {e}");
                break;
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(done)
}

fn read_full(f: &dyn ReadAt, at: u64, buf: &mut [u8]) -> Result<()> {
    if read_some(f, at, buf)? == buf.len() { Ok(()) } else { Err(PstError::Damaged("file (it ends too early)")) }
}
