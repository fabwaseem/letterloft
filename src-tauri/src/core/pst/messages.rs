// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Folders, messages and attachments on top of tables and property bags.
use super::ltp::{Heap, Props, Table, Value};
use super::ndb::{Node, Pst};
use super::*;
use crate::core::mail::Mail;
use crate::core::mapi::{self, AttachmentBag, Bag, Named, Want};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const ROOT: u32 = 0x122;
const STORE: u32 = 0x21;
const NAMES: u32 = 0x61;
const FOLDER: u32 = 0x02;
const MESSAGE: u32 = 0x04;
const ATTACHMENT: u32 = 0x05;
const ATTACHMENT_TABLE: u32 = 0x671;
const RECIPIENT_TABLE: u32 = 0x692;
const MAX_NESTING: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderInfo {
    pub nid: u32,
    pub name: String,
    pub parent: Option<usize>,
}

/// What the file holds, before any message is read.
#[derive(Debug, Default)]
pub struct Outline {
    /// Parents always come before their children.
    pub folders: Vec<FolderInfo>,
    /// Message id and index into `folders`, or none for messages no folder lists.
    pub messages: Vec<(u32, Option<usize>)>,
    /// Messages a folder lists but the file no longer holds.
    pub lost: Vec<(u32, usize)>,
    /// Index pages that could not be read.
    pub bad_pages: u64,
    /// Folders whose own list could not be read, so their messages were found another way.
    pub bad_lists: Vec<String>,
}

pub fn outline(pst: &Arc<Pst>) -> Result<Outline> {
    let mut folders: HashMap<u32, Node> = HashMap::new();
    let mut found: HashMap<u32, Vec<u32>> = HashMap::new();
    let bad_pages = pst.every_node(|n| match n.nid & 0x1F {
        FOLDER => {
            folders.insert(n.nid, n);
        }
        MESSAGE => found.entry(n.parent).or_default().push(n.nid),
        _ => {}
    })?;
    let mut out = Outline { bad_pages, ..Default::default() };

    let top = pst
        .node(STORE)
        .ok()
        .flatten()
        .and_then(|n| Props::open(pst, n).ok())
        .and_then(|p| match p.get(0x35E0) {
            Some(Value::Binary(b)) => u32_at(&b, 20),
            _ => None,
        })
        .filter(|n| folders.contains_key(n));
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for n in folders.values() {
        if n.parent != n.nid {
            children.entry(n.parent).or_default().push(n.nid);
        }
    }
    children.values_mut().for_each(|c| c.sort_unstable());

    // The visible folders first, then any others that hold messages, then lost ones.
    let mut placed: HashMap<u32, usize> = HashMap::new();
    let mut starts: Vec<u32> = vec![];
    for root in top.into_iter().chain([ROOT]) {
        starts.extend(children.get(&root).into_iter().flatten().copied().filter(|n| Some(*n) != top));
        starts.push(root);
    }
    let mut strays: Vec<u32> = folders.values().filter(|n| !folders.contains_key(&n.parent)).map(|n| n.nid).collect();
    strays.sort_unstable();
    starts.extend(strays);
    let has_mail = |nid: u32| {
        let (mut stack, mut seen) = (vec![nid], HashSet::new());
        while let Some(n) = stack.pop() {
            if found.contains_key(&n) {
                return true;
            }
            if seen.insert(n) {
                stack.extend(children.get(&n).into_iter().flatten());
            }
        }
        false
    };
    let in_top = |nid: u32| top.is_some_and(|t| folders.get(&nid).is_some_and(|n| n.parent == t));
    for start in starts {
        let own_only = start == ROOT || Some(start) == top;
        let mut stack = vec![(start, None)];
        while let Some((nid, parent)) = stack.pop() {
            if placed.contains_key(&nid) {
                continue;
            }
            // Plumbing folders are shown only when there is something in them.
            let show = if own_only { found.contains_key(&nid) } else { in_top(start) || has_mail(nid) };
            if !show {
                continue;
            }
            let name = folders.get(&nid).and_then(|n| folder_name(pst, *n));
            let at = out.folders.len();
            placed.insert(nid, at);
            out.folders.push(FolderInfo { nid, name: name.unwrap_or_else(|| "(unnamed folder)".into()), parent });
            if !own_only {
                stack.extend(children.get(&nid).into_iter().flatten().rev().map(|c| (*c, Some(at))));
            }
        }
    }

    drop_wrappers(&mut out.folders, &found);
    for at in 0..out.folders.len() {
        let nid = out.folders[at].nid;
        let mut mine = found.remove(&nid).unwrap_or_default();
        mine.sort_unstable();
        let listed =
            pst.node((nid & !0x1F) | 0x0E).and_then(|n| n.ok_or(PstError::Missing("folder list"))).and_then(|n| listed(pst, n));
        match listed {
            Ok(ids) if !ids.is_empty() || mine.is_empty() => {
                let have: HashSet<u32> = mine.iter().copied().collect();
                let (yes, no): (Vec<u32>, Vec<u32>) = mine.into_iter().partition(|m| ids.contains(m));
                out.messages.extend(yes.into_iter().map(|m| (m, Some(at))));
                out.messages.extend(no.into_iter().map(|m| (m, None)));
                let mut lost: Vec<u32> = ids.into_iter().filter(|m| m & 0x1F == MESSAGE && !have.contains(m)).collect();
                lost.sort_unstable();
                out.lost.extend(lost.into_iter().map(|m| (m, at)));
            }
            other => {
                if other.is_err() && !mine.is_empty() {
                    out.bad_lists.push(out.folders[at].name.clone());
                }
                out.messages.extend(mine.into_iter().map(|m| (m, Some(at))));
            }
        }
    }
    let mut rest: Vec<u32> = found.into_values().flatten().collect();
    rest.sort_unstable();
    out.messages.extend(rest.into_iter().map(|m| (m, None)));
    Ok(out)
}

/// OST files wrap everything in folders that Outlook itself never shows.
fn drop_wrappers(folders: &mut Vec<FolderInfo>, found: &HashMap<u32, Vec<u32>>) {
    while let Some(at) = folders.iter().position(|f| {
        matches!(f.name.as_str(), "IPM_SUBTREE" | "Root - Mailbox" | "Root - Public") && !found.contains_key(&f.nid)
    }) {
        let gone = folders.remove(at);
        for f in folders.iter_mut() {
            f.parent = match f.parent {
                Some(p) if p == at => gone.parent,
                Some(p) if p > at => Some(p - 1),
                p => p,
            };
        }
    }
}

fn listed(pst: &Arc<Pst>, node: Node) -> Result<HashSet<u32>> {
    Ok(Heap::open(pst, node)?.table_ids()?.into_iter().collect())
}

fn folder_name(pst: &Arc<Pst>, node: Node) -> Option<String> {
    match Props::open(pst, node).ok()?.get(0x3001)? {
        Value::Text(t) => Some(t),
        Value::Bytes8(b) => Some(mapi::decode8(&b, None)),
        _ => None,
    }
    .filter(|t| !t.trim().is_empty())
}

/// Named properties: which id stands for which name in this file.
pub fn names(pst: &Arc<Pst>) -> Named {
    let read = || -> Option<Named> {
        let p = Props::open(pst, pst.node(NAMES).ok()??).ok()?;
        let bin = |id| p.bytes(id).map(|b| b.0).unwrap_or_default();
        Some(Named::from_streams(&bin(2), &bin(3), &bin(4)))
    };
    read().unwrap_or_default()
}

pub struct PstMessage {
    pst: Arc<Pst>,
    props: Props,
    recipients: Option<Table>,
    attachments: Vec<Node>,
    names: Arc<Named>,
    depth: usize,
}

impl PstMessage {
    pub fn open(pst: &Arc<Pst>, names: &Arc<Named>, nid: u32) -> Result<Self> {
        let node = pst.node(nid)?.ok_or(PstError::Missing("message"))?;
        Self::from_node(pst, names, node, 0)
    }

    fn from_node(pst: &Arc<Pst>, names: &Arc<Named>, node: Node, depth: usize) -> Result<Self> {
        let props = Props::open(pst, node)?;
        let table = |id| props.subs().get(&id).and_then(|n| Table::open(pst, *n).ok());
        let recipients = table(RECIPIENT_TABLE);
        let listed: Option<Vec<u32>> = table(ATTACHMENT_TABLE).map(|t| (0..t.len()).map(|r| t.row_id(r)).collect());
        let mut attachments: Vec<Node> = props.subs().values().filter(|n| n.nid & 0x1F == ATTACHMENT).copied().collect();
        attachments.sort_unstable_by_key(|n| n.nid);
        if let Some(l) = listed {
            attachments.sort_by_key(|n| l.iter().position(|x| *x == n.nid).unwrap_or(usize::MAX));
        }
        Ok(Self { pst: pst.clone(), props, recipients, attachments, names: names.clone(), depth })
    }

    pub fn read(&self, want: Want) -> Mail {
        let recipients: Vec<Row> =
            self.recipients.iter().flat_map(|t| (0..t.len()).map(move |row| Row { table: t, row })).collect();
        let bags: Vec<&dyn Bag> = recipients.iter().map(|r| r as &dyn Bag).collect();
        let attachments: Vec<Attached> =
            self.attachments.iter().map(|n| Attached { owner: self, props: Props::open(&self.pst, *n).ok() }).collect();
        let atts: Vec<&dyn AttachmentBag> = attachments.iter().map(|a| a as &dyn AttachmentBag).collect();
        mapi::build(&self.props, &self.names, &bags, &atts, want)
    }
}

impl Bag for Props {
    fn get(&self, id: u16) -> Option<Value> {
        Props::get(self, id)
    }
    fn size(&self, id: u16) -> Option<u64> {
        Props::size(self, id)
    }
    fn bytes(&self, id: u16) -> Option<(Vec<u8>, u32)> {
        Props::bytes(self, id)
    }
}

struct Row<'t> {
    table: &'t Table,
    row: usize,
}
impl Bag for Row<'_> {
    fn get(&self, id: u16) -> Option<Value> {
        self.table.get(self.row, id)
    }
}

struct Attached<'m> {
    owner: &'m PstMessage,
    /// None when the attachment's own record is damaged.
    props: Option<Props>,
}
impl Bag for Attached<'_> {
    fn get(&self, id: u16) -> Option<Value> {
        self.props.as_ref()?.get(id)
    }
    fn size(&self, id: u16) -> Option<u64> {
        self.props.as_ref()?.size(id)
    }
    fn bytes(&self, id: u16) -> Option<(Vec<u8>, u32)> {
        self.props.as_ref()?.bytes(id)
    }
}
impl AttachmentBag for Attached<'_> {
    fn readable(&self) -> bool {
        self.props.is_some()
    }
    fn embedded(&self, want: Want) -> Option<Mail> {
        let props = self.props.as_ref()?;
        let Some(Value::Object(nid)) = props.get(0x3701) else { return None };
        let o = self.owner;
        if o.depth >= MAX_NESTING {
            return None;
        }
        let node = *props.subs().get(&nid)?;
        PstMessage::from_node(&o.pst, &o.names, node, o.depth + 1).ok().map(|m| m.read(want))
    }
}
