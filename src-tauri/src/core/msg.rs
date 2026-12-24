// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Single messages saved from Outlook (`.msg`).
use super::mail::Mail;
use super::mapi::{self, AttachmentBag, Bag, MemBag, Named, Value, Want};
use super::pst::ltp::decode;
use super::pst::u16_at;
use std::cell::RefCell;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

type File<'a> = RefCell<cfb::CompoundFile<Cursor<&'a [u8]>>>;

fn stream(f: &File, path: &Path) -> Option<Vec<u8>> {
    let mut out = vec![];
    f.borrow_mut().open_stream(path).ok()?.take(super::pst::ndb::MAX_DATA).read_to_end(&mut out).ok()?;
    Some(out)
}

struct Entry {
    name: String,
    path: PathBuf,
    folder: bool,
}

fn list(f: &File, path: &Path) -> Vec<Entry> {
    f.borrow()
        .read_storage(path)
        .map(|es| {
            es.take(50_000)
                .map(|e| Entry { name: e.name().to_owned(), path: e.path().to_owned(), folder: e.is_storage() })
                .collect()
        })
        .unwrap_or_default()
}

fn load(f: &File, at: &Path, header: usize) -> MemBag {
    let mut bag = MemBag::default();
    for e in list(f, at) {
        let Some(tag) = e.name.strip_prefix("__substg1.0_").filter(|t| t.len() == 8) else { continue };
        let Ok(tag) = u32::from_str_radix(tag, 16) else { continue };
        let (id, ty) = ((tag >> 16) as u16, tag as u16);
        if e.folder {
            continue;
        }
        let Some(b) = stream(f, &e.path) else { continue };
        if ty & 0x1000 != 0 {
            // The values of a list are in numbered streams beside this one.
            let texts: Vec<String> = (0..b.len() / 4)
                .take(1000)
                .map_while(|i| stream(f, &at.join(format!("{}-{i:08X}", e.name))))
                .map(|v| if ty == 0x101F { super::pst::ltp::utf16(&v) } else { mapi::decode8(&v, None) })
                .collect();
            bag.0.insert(id, Value::Texts(texts));
        } else if let Some(v) = decode(ty, b) {
            bag.0.insert(id, v);
        }
    }
    if let Some(p) = stream(f, &at.join("__properties_version1.0")) {
        for e in p.get(header..).unwrap_or_default().as_chunks::<16>().0 {
            let (Some(ty), Some(id)) = (u16_at(e, 0), u16_at(e, 2)) else { continue };
            if matches!(ty, 2 | 3 | 5 | 6 | 7 | 0xA | 0xB | 0x14 | 0x40)
                && let Some(v) = decode(ty, e[8..16].to_vec())
            {
                bag.0.entry(id).or_insert(v);
            }
        }
    }
    bag
}

struct Att<'f, 'a> {
    file: &'f File<'a>,
    path: PathBuf,
    bag: MemBag,
    names: &'f Named,
    depth: usize,
}
impl Bag for Att<'_, '_> {
    fn get(&self, id: u16) -> Option<Value> {
        self.bag.get(id)
    }
}
impl AttachmentBag for Att<'_, '_> {
    fn embedded(&self, want: Want) -> Option<Mail> {
        let inner = self.path.join("__substg1.0_3701000D");
        (self.depth < 8 && self.file.borrow().is_storage(&inner))
            .then(|| message(self.file, &inner, self.names, self.depth + 1, want))
    }
}

fn message(f: &File, at: &Path, names: &Named, depth: usize, want: Want) -> Mail {
    let bag = load(f, at, if depth == 0 { 32 } else { 24 });
    let (mut people, mut atts) = (vec![], vec![]);
    let mut parts = list(f, at);
    parts.sort_by(|a, b| a.name.cmp(&b.name));
    for e in parts.into_iter().filter(|e| e.folder) {
        if e.name.starts_with("__recip_version1.0_") {
            people.push(load(f, &e.path, 8));
        } else if e.name.starts_with("__attach_version1.0_") {
            atts.push(Att { file: f, bag: load(f, &e.path, 8), path: e.path, names, depth });
        }
    }
    let people: Vec<&dyn Bag> = people.iter().map(|b| b as &dyn Bag).collect();
    let atts: Vec<&dyn AttachmentBag> = atts.iter().map(|a| a as &dyn AttachmentBag).collect();
    mapi::build(&bag, names, &people, &atts, want)
}

pub fn read(bytes: &[u8], want: Want) -> Option<Mail> {
    let f = RefCell::new(cfb::CompoundFile::open(Cursor::new(bytes)).ok()?);
    if !f.borrow().is_stream("/__properties_version1.0") {
        return None;
    }
    let n = |id: &str| stream(&f, &Path::new("/__nameid_version1.0").join(format!("__substg1.0_{id}0102"))).unwrap_or_default();
    let names = Named::from_streams(&n("0002"), &n("0003"), &n("0004"));
    Some(message(&f, Path::new("/"), &names, 0, want))
}
