// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Lists, tables and properties: heaps inside nodes, small B-trees, property bags and tables.
use super::ndb::{Format, Node, Pst};
use super::*;
use std::collections::HashMap;
use std::sync::Arc;

/// A node opened for reading its heap and subnodes.
pub struct Heap {
    pst: Arc<Pst>,
    blocks: Vec<Option<Vec<u8>>>,
    subs: HashMap<u32, Node>,
    root: u32,
    client: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    /// Windows file time, 100 ns steps since 1601.
    Time(u64),
    Text(String),
    /// Text in an 8-bit code page, to be decoded by whoever knows which one.
    Bytes8(Vec<u8>),
    Binary(Vec<u8>),
    Texts(Vec<String>),
    /// An embedded object: the id of the subnode that holds it.
    Object(u32),
}

impl Heap {
    pub fn open(pst: &Arc<Pst>, node: Node) -> Result<Self> {
        let blocks: Vec<_> = pst.leaves(node.data)?.into_iter().map(|b| pst.block(b).ok()).collect();
        let first = blocks.first().and_then(|b| b.as_ref()).ok_or(PstError::Missing("item data"))?;
        if first.get(2) != Some(&0xEC) {
            return Err(PstError::Damaged("item data"));
        }
        let root = u32_at(first, 4).ok_or(PstError::Damaged("item data"))?;
        let client = first[3];
        // A lost subnode list costs large values, not the whole item.
        let subs = pst.subnodes(node.sub).unwrap_or_default();
        Ok(Self { pst: pst.clone(), blocks, subs, root, client })
    }

    pub fn subs(&self) -> &HashMap<u32, Node> {
        &self.subs
    }

    fn alloc(&self, hid: u32) -> Option<&[u8]> {
        let (index, block) =
            if self.pst.format == Format::Ost4k { ((hid >> 5) & 0x3FFF, hid >> 19) } else { ((hid >> 5) & 0x7FF, hid >> 16) };
        if hid & 0x1F != 0 || index == 0 {
            return None;
        }
        let b = self.blocks.get(block as usize)?.as_ref()?;
        let map = usize::from(u16_at(b, 0)?);
        let count = u32::from(u16_at(b, map)?);
        if index > count {
            return None;
        }
        let at = map + 4 + (index as usize - 1) * 2;
        b.get(usize::from(u16_at(b, at)?)..usize::from(u16_at(b, at + 2)?))
    }

    /// The ids of the rows of a table, without reading the rows themselves.
    pub fn table_ids(&self) -> Result<Vec<u32>> {
        let bad = PstError::Damaged("table");
        let info = self.alloc(self.root).ok_or(bad.clone())?;
        if self.client != 0x7C || info.first() != Some(&0x7C) {
            return Err(bad);
        }
        let mut out = vec![];
        self.records(u32_at(info, 10).ok_or(bad)?, &mut |k, _| out.extend(u32_at(k, 0)))?;
        Ok(out)
    }

    /// The bytes behind a heap id or subnode id.
    fn value(&self, hnid: u32) -> Option<Vec<u8>> {
        if hnid == 0 {
            return Some(vec![]);
        }
        if hnid & 0x1F == 0 {
            return self.alloc(hnid).map(<[u8]>::to_vec);
        }
        let n = self.subs.get(&hnid)?;
        self.pst.data_lossy(n.data).ok().map(|d| d.0)
    }

    /// All records of the small B-tree at `root`: (key bytes, value bytes).
    fn records(&self, root: u32, visit: &mut dyn FnMut(&[u8], &[u8])) -> Result<()> {
        let bad = PstError::Damaged("property list");
        let h = self.alloc(root).ok_or(bad.clone())?;
        if h.len() < 8 || h[0] != 0xB5 {
            return Err(bad);
        }
        let (key, ent, levels) = (usize::from(h[1]), usize::from(h[2]), h[3]);
        let top = u32_at(h, 4).ok_or(bad.clone())?;
        if key == 0 || ent == 0 || levels > 8 {
            return Err(bad);
        }
        if top != 0 {
            let mut budget = 1 << 20;
            self.walk(top, levels, key, ent, &mut budget, visit);
        }
        Ok(())
    }

    fn walk(&self, hid: u32, level: u8, key: usize, ent: usize, budget: &mut usize, visit: &mut dyn FnMut(&[u8], &[u8])) {
        let Some(b) = self.alloc(hid) else { return };
        if level == 0 {
            for r in b.chunks_exact(key + ent) {
                visit(&r[..key], &r[key..]);
            }
            return;
        }
        for r in b.chunks_exact(key + 4) {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            self.walk(u32_at(r, key).unwrap_or(0), level - 1, key, ent, budget, visit);
        }
    }
}

/// A property bag. Values are read only when asked for.
pub struct Props {
    heap: Heap,
    list: HashMap<u16, (u16, u32)>,
}

impl Props {
    pub fn open(pst: &Arc<Pst>, node: Node) -> Result<Self> {
        let heap = Heap::open(pst, node)?;
        if heap.client != 0xBC {
            return Err(PstError::Damaged("property list"));
        }
        let mut list = HashMap::new();
        heap.records(heap.root, &mut |k, v| {
            if let (Some(id), Some(ty), Some(val)) = (u16_at(k, 0), u16_at(v, 0), u32_at(v, 2)) {
                list.insert(id, (ty, val));
            }
        })?;
        Ok(Self { heap, list })
    }

    pub fn subs(&self) -> &HashMap<u32, Node> {
        &self.heap.subs
    }
    pub fn ids(&self) -> impl Iterator<Item = u16> + '_ {
        self.list.keys().copied()
    }
    pub fn kind(&self, id: u16) -> Option<u16> {
        self.list.get(&id).map(|v| v.0)
    }

    pub fn get(&self, id: u16) -> Option<Value> {
        let &(ty, raw) = self.list.get(&id)?;
        match ty {
            0x0002 => Some(Value::Int((raw as u16 as i16).into())),
            0x0003 | 0x000A => Some(Value::Int((raw as i32).into())),
            0x000B => Some(Value::Bool(raw & 0xFF != 0)),
            0x0004 => Some(Value::Float(f32::from_bits(raw).into())),
            0x000D => u32_at(&self.heap.value(raw)?, 0).map(Value::Object),
            _ => decode(ty, self.heap.value(raw)?),
        }
    }

    /// How many bytes a value has, without reading them all.
    pub fn size(&self, id: u16) -> Option<u64> {
        let &(_, raw) = self.list.get(&id)?;
        if raw & 0x1F == 0 {
            return self.heap.alloc(raw).map(|b| b.len() as u64);
        }
        let n = self.heap.subs.get(&raw)?;
        let leaves = self.heap.pst.leaves(n.data).ok()?;
        let last = self.heap.pst.block(*leaves.last()?).ok()?.len() as u64;
        let each = match self.heap.pst.format {
            Format::Ansi => 8180,
            Format::Unicode => 8176,
            Format::Ost4k => 65512,
        };
        Some((leaves.len() as u64 - 1) * each + last)
    }

    /// Bytes of a value, and how many blocks of it could not be read.
    pub fn bytes(&self, id: u16) -> Option<(Vec<u8>, u32)> {
        let &(_, raw) = self.list.get(&id)?;
        if raw & 0x1F == 0 {
            return self.heap.value(raw).map(|v| (v, 0));
        }
        self.heap.pst.data_lossy(self.heap.subs.get(&raw)?.data).ok()
    }
}

pub fn decode(ty: u16, b: Vec<u8>) -> Option<Value> {
    Some(match ty {
        0x0002 => Value::Int((u16_at(&b, 0)? as i16).into()),
        0x0003 | 0x000A => Value::Int((u32_at(&b, 0)? as i32).into()),
        0x000B => Value::Bool(b.first().is_some_and(|x| *x != 0)),
        0x0005 | 0x0007 => Value::Float(f64::from_bits(u64_at(&b, 0)?)),
        0x0006 | 0x0014 => Value::Int(u64_at(&b, 0)? as i64),
        0x0040 => Value::Time(u64_at(&b, 0)?),
        0x001F => Value::Text(utf16(&b)),
        0x001E => Value::Bytes8(b),
        0x0102 | 0x0048 => Value::Binary(b),
        0x101F | 0x101E => {
            let n = u32_at(&b, 0)? as usize;
            let mut out = vec![];
            for i in 0..n.min(b.len() / 4) {
                let from = u32_at(&b, 4 + i * 4)? as usize;
                let to = if i + 1 < n { u32_at(&b, 8 + i * 4)? as usize } else { b.len() };
                let part = b.get(from..to)?;
                out.push(if ty == 0x101F { utf16(part) } else { String::from_utf8_lossy(part).into_owned() });
            }
            Value::Texts(out)
        }
        _ => return None,
    })
}

pub fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let mut s = String::from_utf16_lossy(&units);
    s.truncate(s.trim_end_matches('\0').len());
    s
}

/// A table: rows of columns, as used for folder contents, recipients and attachments.
pub struct Table {
    heap: Heap,
    columns: Vec<(u32, usize, usize, usize)>,
    existence: usize,
    rows: Vec<Vec<u8>>,
}

impl Table {
    pub fn open(pst: &Arc<Pst>, node: Node) -> Result<Self> {
        let bad = PstError::Damaged("table");
        let heap = Heap::open(pst, node)?;
        if heap.client != 0x7C {
            return Err(bad);
        }
        let info = heap.alloc(heap.root).ok_or(bad.clone())?.to_vec();
        if info.len() < 22 || info[0] != 0x7C {
            return Err(bad);
        }
        let existence = usize::from(u16_at(&info, 6).unwrap_or(0));
        let row_size = usize::from(u16_at(&info, 8).unwrap_or(0));
        let index = u32_at(&info, 10).unwrap_or(0);
        let rows_at = u32_at(&info, 14).unwrap_or(0);
        let columns: Vec<_> = info[22..]
            .as_chunks::<8>()
            .0
            .iter()
            .take(info[1].into())
            .map(|c| (u32_at(c, 0).unwrap_or(0), u16_at(c, 4).unwrap_or(0).into(), c[6].into(), c[7].into()))
            .collect();
        if row_size < 4 || existence > row_size {
            return Err(bad);
        }
        // Rows never cross a block, so each block holds a whole number of them.
        let mut matrix = vec![];
        if rows_at != 0 {
            let blocks: Vec<Option<Vec<u8>>> = if rows_at & 0x1F == 0 {
                vec![heap.alloc(rows_at).map(<[u8]>::to_vec)]
            } else {
                let n = heap.subs.get(&rows_at).ok_or(PstError::Missing("table rows"))?;
                pst.leaves(n.data)?.into_iter().map(|b| pst.block(b).ok()).collect()
            };
            let per_block = blocks.first().and_then(|b| b.as_ref()).map_or(0, |b| b.len() / row_size);
            for b in blocks {
                match b {
                    Some(b) => matrix.extend(b.chunks_exact(row_size).map(|r| Some(r.to_vec()))),
                    None => matrix.extend(std::iter::repeat_n(None, per_block)),
                }
            }
        }
        // Only rows named in the row index are alive.
        let mut live = vec![];
        let indexed = heap.records(index, &mut |k, v| {
            let at = match v.len() {
                2 => u16_at(v, 0).map(usize::from),
                _ => u32_at(v, 0).map(|x| x as usize),
            };
            if let (Some(id), Some(at)) = (u32_at(k, 0), at) {
                live.push((at, id));
            }
        });
        live.sort_unstable();
        let rows = if indexed.is_ok() {
            live.into_iter()
                .map(|(at, id)| matrix.get_mut(at).and_then(Option::take).unwrap_or_else(|| id.to_le_bytes().to_vec()))
                .collect()
        } else {
            matrix.into_iter().flatten().collect()
        };
        Ok(Self { heap, columns, existence, rows })
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub fn row_id(&self, row: usize) -> u32 {
        self.rows.get(row).and_then(|r| u32_at(r, 0)).unwrap_or(0)
    }

    pub fn get(&self, row: usize, id: u16) -> Option<Value> {
        let r = self.rows.get(row)?;
        let &(tag, at, size, bit) = self.columns.iter().find(|c| (c.0 >> 16) as u16 == id)?;
        if r.get(self.existence + bit / 8)? & (0x80 >> (bit % 8)) == 0 {
            return None;
        }
        let cell = r.get(at..at + size)?;
        let ty = tag as u16;
        match ty {
            0x0002 | 0x0003 | 0x000A | 0x000B | 0x0005 | 0x0007 | 0x0006 | 0x0014 | 0x0040 => decode(ty, cell.to_vec()),
            _ => decode(ty, self.heap.value(u32_at(cell, 0)?)?),
        }
    }
}
