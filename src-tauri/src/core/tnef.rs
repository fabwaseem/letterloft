// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! `winmail.dat`: the wrapper Outlook sent to people who did not use Outlook, hiding their
//! attachments. This opens it.
use super::mail::Mail;
use super::mapi::{self, AttachmentBag, Bag, MemBag, Named, Value, Want};
use super::pst::ltp::decode;
use super::pst::{u16_at, u32_at};

const SIGNATURE: u32 = 0x223E_9F78;

struct Att(MemBag, usize);
impl Bag for Att {
    fn get(&self, id: u16) -> Option<Value> {
        self.0.get(id)
    }
}
impl AttachmentBag for Att {
    fn embedded(&self, want: Want) -> Option<Mail> {
        match self.0.get(0x3701)? {
            // An embedded message is a whole TNEF stream after a 16-byte id.
            Value::Binary(b) if self.1 < 8 => read_at(b.get(16..)?, want, self.1 + 1),
            _ => None,
        }
    }
}

pub fn read(b: &[u8], want: Want) -> Option<Mail> {
    read_at(b, want, 0)
}

fn read_at(b: &[u8], want: Want, depth: usize) -> Option<Mail> {
    if u32_at(b, 0) != Some(SIGNATURE) {
        return None;
    }
    let mut message = MemBag::default();
    let mut atts: Vec<Att> = vec![];
    let mut at = 6;
    while let (Some(id), Some(len)) = (u32_at(b, at + 1), u32_at(b, at + 5)) {
        let start = at + 9;
        let Some(data) = b.get(start..start.checked_add(len as usize)?) else { break };
        at = start + len as usize + 2;
        let last = atts.last_mut().map(|a| &mut a.0);
        match id & 0xFFFF {
            0x9003 => props(data, &mut message),
            0x9002 => {
                if atts.len() >= 5000 {
                    break;
                }
                atts.push(Att(MemBag::default(), depth));
            }
            0x9005 => last.into_iter().for_each(|a| props(data, a)),
            0x800F => last.into_iter().for_each(|a| {
                a.0.entry(0x3701).or_insert_with(|| Value::Binary(data.to_vec()));
            }),
            0x8010 => last.into_iter().for_each(|a| {
                a.0.entry(0x3704).or_insert_with(|| Value::Bytes8(data.to_vec()));
            }),
            0x800C => {
                message.0.entry(0x1000).or_insert_with(|| Value::Bytes8(data.to_vec()));
            }
            _ => {}
        }
    }
    let bags: Vec<&dyn AttachmentBag> = atts.iter().map(|a| a as &dyn AttachmentBag).collect();
    Some(mapi::build(&message, &Named::default(), &[], &bags, want))
}

fn props(b: &[u8], into: &mut MemBag) {
    let mut read = || -> Option<()> {
        let count = u32_at(b, 0)?;
        let mut at = 4usize;
        for _ in 0..count.min(10_000) {
            let (ty, id) = (u16_at(b, at)?, u16_at(b, at + 2)?);
            at += 4;
            if id >= 0x8000 {
                let kind = u32_at(b, at + 16)?;
                let len = u32_at(b, at + 20)? as usize;
                at += 24;
                if kind == 1 {
                    at = at.checked_add(len.next_multiple_of(4))?;
                }
            }
            let many = ty & 0x1000 != 0;
            let base = ty & !0x1000;
            let variable = matches!(base, 0x001E | 0x001F | 0x0102 | 0x000D);
            let n = if many || variable {
                at += 4;
                u32_at(b, at - 4)?
            } else {
                1
            };
            for i in 0..n.min(100_000) {
                let len = if variable {
                    at += 4;
                    u32_at(b, at - 4)? as usize
                } else {
                    match base {
                        0x0005 | 0x0006 | 0x0007 | 0x0014 | 0x0040 => 8,
                        0x0048 => 16,
                        _ => 4,
                    }
                };
                let data = b.get(at..at.checked_add(len)?)?;
                at = at.checked_add(len.next_multiple_of(4))?;
                if i == 0 && !many {
                    let ty = if base == 0x000D { 0x0102 } else { base };
                    if let Some(v) = decode(ty, data.to_vec()) {
                        into.0.insert(id, v);
                    }
                }
            }
        }
        Some(())
    };
    if read().is_none() {
        tracing::debug!("a winmail.dat property list ended early");
    }
}
