// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Letters that nobody kept. Replies name the letter they answer and often carry its words.
//! Put together over all open archives, that shows which letters are gone, gives back what
//! can still be read of them, and shows where a quote does not say what the letter said.
use super::archive::{Archive, NO_DATE, lock, read};
use super::export::{Job, Outcome, Result2, row, tinted};
use super::search::{Item, Line, Shelf};
use super::{App, now};
use crate::core::dates;
use crate::core::mail::plain_subject;
use crate::core::mapi::Want;
use crate::core::names;
use crate::core::paper::{Fonts, Look, Paper};
use crate::core::quotes::{self, Change};
use crate::error::{AppError, Result};
use rusqlite::OptionalExtension;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where a missing letter was noticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Trace {
    item: Item,
    /// The number of the quote in that letter that carries its words.
    quote: Option<u32>,
    words: u32,
}

/// A letter that others answer or quote and no open archive holds.
#[derive(Debug, Clone)]
pub struct Gone {
    pub key: u64,
    who: String,
    address: String,
    /// The writer is only likely: the person who got the answer.
    guessed: bool,
    subject: String,
    date: Option<i64>,
    /// Only the day is known.
    day: bool,
    zone: Option<i16>,
    /// The date of the earliest letter that answers or quotes it.
    by: Option<i64>,
    /// The id others gave for it, which means that it certainly existed.
    id: Option<u64>,
    traces: Vec<Trace>,
}
impl Gone {
    fn best(&self) -> Option<&Trace> {
        self.traces.iter().filter(|t| t.quote.is_some()).max_by_key(|t| t.words)
    }
    fn order(&self) -> i64 {
        self.date.or(self.by).unwrap_or(i64::MAX)
    }
}

pub struct Kept {
    of: State,
    all: Arc<Vec<Gone>>,
}

/// One missing letter as the page lists it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoneLine {
    /// As text, since pages cannot hold such large numbers.
    pub key: String,
    pub who: String,
    pub address: String,
    pub guessed: bool,
    pub subject: String,
    pub date: Option<i64>,
    /// Only the day is known.
    pub day: bool,
    pub zone: Option<i16>,
    pub by: Option<i64>,
    pub named: bool,
    /// Words that can still be read, or 0.
    pub words: u32,
    pub letters: usize,
}

/// Months with far fewer letters than those around them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quiet {
    /// Months since the year 0.
    pub from: i32,
    pub to: i32,
    pub letters: u32,
    /// The usual number for one month around that time.
    pub usual: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Missing {
    pub lines: Vec<GoneLine>,
    pub total: usize,
    pub readable: usize,
    pub quiet: Vec<Quiet>,
    /// How many letters were looked at.
    pub searched: usize,
    /// Letters for every month from `start`, with those missing beside them.
    pub start: i32,
    pub months: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub line: Line,
    pub place: String,
    pub text: String,
    pub name: String,
    pub to: String,
    pub level: u8,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoneLetter {
    pub gone: GoneLine,
    /// The words as each letter quotes them, the longest first.
    pub versions: Vec<Version>,
    /// Letters that answer it without quoting it.
    pub answers: Vec<Line>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlteredQuote {
    pub original: Line,
    pub quoted_in: Line,
    pub changes: Vec<Change>,
}
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Altered {
    pub compared: usize,
    pub unreadable: usize,
    pub quotes: Vec<AlteredQuote>,
}

/// What the open archives say about the letters of one case.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Story {
    pub missing: Vec<GoneLine>,
    /// Letters of the same conversations that are not in the case yet, without copies.
    pub rest: Vec<Line>,
    pub rest_total: usize,
}

/// Letters that were missing until this archive was opened.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundAgain {
    pub archive: i64,
    pub name: String,
    pub total: usize,
    pub letters: Vec<Line>,
}

struct Seen {
    level: u8,
    n: u32,
    name: String,
    address: String,
    subject: String,
    at: Option<i64>,
    or_at: Option<i64>,
    zone: Option<i16>,
    opening: u64,
    words: u32,
}

/// Every letter that is there, by all the ways a quote can name it.
struct Known {
    archives: Vec<Arc<Archive>>,
    ids: HashMap<u64, Item>,
    /// In order, since letters that are sent every week begin alike.
    openings: Vec<(u64, Item)>,
    /// Archive and person number, by address and by name.
    people: HashMap<String, Vec<(i64, u32)>>,
    /// Dates of letters by writer, in order.
    dates: HashMap<(i64, u32), Vec<(i64, u32)>>,
}
impl Known {
    fn new(archives: Vec<Arc<Archive>>) -> Result<Self> {
        let mut k =
            Self { archives: vec![], ids: HashMap::new(), openings: vec![], people: HashMap::new(), dates: HashMap::new() };
        for a in &archives {
            for (i, r) in read(&a.rows).iter().enumerate() {
                let id = i as u32 + 1;
                if r.mid != 0 {
                    k.ids.entry(r.mid).or_insert(Item { archive: a.id, id });
                }
                if r.date != NO_DATE {
                    k.dates.entry((a.id, r.person)).or_default().push((r.date, id));
                }
            }
            for (i, p) in read(&a.people).iter().enumerate() {
                for key in [p.address.trim().to_lowercase(), p.name.trim().to_lowercase()] {
                    if !key.is_empty() {
                        k.people.entry(key).or_default().push((a.id, i as u32));
                    }
                }
            }
            a.index.with(|c| {
                let mut q = c.prepare("SELECT id, opening FROM messages WHERE opening != 0")?;
                let mut r = q.query([])?;
                while let Some(x) = r.next()? {
                    k.openings.push((x.get::<_, i64>(1)? as u64, Item { archive: a.id, id: x.get(0)? }));
                }
                Ok(())
            })?;
        }
        k.dates.values_mut().for_each(|d| d.sort_unstable());
        k.openings.sort_unstable_by_key(|x| (x.0, x.1.archive, x.1.id));
        k.archives = archives;
        Ok(k)
    }

    fn row(&self, i: Item) -> Option<super::archive::Row> {
        let a = self.archives.iter().find(|a| a.id == i.archive)?;
        read(&a.rows).get((i.id as usize).wrapping_sub(1)).copied()
    }

    fn subject(&self, i: Item) -> String {
        let Some(a) = self.archives.iter().find(|a| a.id == i.archive) else { return String::new() };
        a.index
            .with(|c| {
                Ok(c.prepare_cached("SELECT subject FROM letters WHERE id = ?1")?.query_row([i.id], |r| r.get(0)).optional()?)
            })
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// The letter a quote was taken from, when it is there. `zone` is that of the letter
    /// that quotes, whose program wrote the time down.
    /// `named` is the id that letter gives for it.
    fn find(&self, q: &Seen, inside: Item, zone: Option<i16>, named: Option<u64>) -> Option<Item> {
        // A letter with another id is another letter, however alike they are.
        let may = |i: &Item| {
            *i != inside && {
                let id = self.row(*i).map_or(0, |r| r.mid);
                id == 0 || named.is_none_or(|n| n == id)
            }
        };
        if q.opening != 0 {
            let first = self.openings.partition_point(|x| x.0 < q.opening);
            let near = |i: &Item| {
                let Some(date) = self.row(*i).map(|r| r.date).filter(|d| *d != NO_DATE) else { return true };
                let mut read = [q.at, q.or_at].into_iter().flatten().peekable();
                read.peek().is_none() || read.any(|at| (at - 15 * 3600..=at + 39 * 3600).contains(&date))
            };
            if let Some(x) =
                self.openings[first..].iter().take_while(|x| x.0 == q.opening).take(5000).find(|x| may(&x.1) && near(&x.1))
            {
                return Some(x.1);
            }
        }
        let mut writers: Vec<(i64, u32)> = vec![];
        for key in [q.address.to_lowercase(), q.name.trim().to_lowercase()] {
            if !key.is_empty() {
                writers.extend(self.people.get(&key).into_iter().flatten());
            }
        }
        let mut about: Option<String> = None;
        for at in [q.at, q.or_at].into_iter().flatten() {
            // Without a time of day, or a known clock, only the subject can settle it.
            let whole_day = at.rem_euclid(86_400) == 0;
            let own = q.zone.or(zone).map(|z| at - i64::from(z) * 60);
            for w in &writers {
                let Some(d) = self.dates.get(w) else { continue };
                let (from, to) = (at - 15 * 3600, at + if whole_day { 39 } else { 15 } * 3600);
                let first = d.partition_point(|x| x.0 < from);
                for (date, id) in d[first..].iter().take_while(|x| x.0 <= to).take(400) {
                    let item = Item { archive: w.0, id: *id };
                    if !may(&item) {
                        continue;
                    }
                    if !whole_day && own.is_some_and(|o| (o - date).abs() < 60) {
                        return Some(item);
                    }
                    // Any other clock differs by quarters of an hour.
                    let off = (at - date).rem_euclid(900);
                    if !whole_day && !!(60..=840).contains(&off) {
                        continue;
                    }
                    let about = about.get_or_insert_with(|| {
                        let s = if q.subject.is_empty() { self.subject(inside) } else { q.subject.clone() };
                        plain_subject(&s).to_lowercase()
                    });
                    if plain_subject(&self.subject(item)).to_lowercase() == *about {
                        return Some(item);
                    }
                }
            }
        }
        None
    }

    /// Goes through all letters that answer or quote others.
    fn walk(&self, mut visit: impl FnMut(Item, Option<i16>, i64, &[u64], &[Seen]) -> Result<bool>) -> Result<()> {
        for a in &self.archives {
            let rows: Vec<(i64, Option<i16>)> = read(&a.rows).iter().map(|r| (r.date, r.zone)).collect();
            let mut from = 0u32;
            loop {
                // A part at a time, so that memory stays small in large archives.
                let to = from.saturating_add(20_000);
                let mut answers: HashMap<u32, Vec<u64>> = HashMap::new();
                let mut seen: BTreeMap<u32, Vec<Seen>> = BTreeMap::new();
                a.index.with(|c| {
                    let mut q = c.prepare_cached(
                        "SELECT message, hash FROM answers WHERE message > ?1 AND message <= ?2 ORDER BY message, step",
                    )?;
                    let mut r = q.query([from, to])?;
                    while let Some(x) = r.next()? {
                        let id: u32 = x.get(0)?;
                        answers.entry(id).or_default().push(x.get::<_, i64>(1)? as u64);
                        seen.entry(id).or_default();
                    }
                    let mut q = c.prepare_cached(
                        "SELECT message, level, name, address, subject, at, or_at, zone, opening, words, n FROM quotes
                         WHERE message > ?1 AND message <= ?2 ORDER BY message, n",
                    )?;
                    let mut r = q.query([from, to])?;
                    while let Some(x) = r.next()? {
                        seen.entry(x.get(0)?).or_default().push(Seen {
                            level: x.get(1)?,
                            name: x.get(2)?,
                            address: x.get(3)?,
                            subject: x.get(4)?,
                            at: x.get(5)?,
                            or_at: x.get(6)?,
                            zone: x.get(7)?,
                            opening: x.get::<_, i64>(8)? as u64,
                            words: x.get(9)?,
                            n: x.get(10)?,
                        });
                    }
                    Ok(())
                })?;
                for (id, quotes) in &seen {
                    let Some((date, zone)) = rows.get((*id as usize).wrapping_sub(1)) else { continue };
                    let ids = answers.get(id).map_or(&[][..], Vec::as_slice);
                    if !visit(Item { archive: a.id, id: *id }, *zone, *date, ids, quotes)? {
                        return Ok(());
                    }
                }
                from = to;
                if from as usize >= rows.len() {
                    break;
                }
            }
        }
        Ok(())
    }
}

fn mix(a: u64, b: u64) -> u64 {
    let mut x = a ^ b.rotate_left(29) ^ 0x9E37_79B9_7F4A_7C15;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^ (x >> 31)
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3))
}

fn gather(known: &Known) -> Result<Vec<Gone>> {
    let mut all: Vec<Gone> = vec![];
    let mut by: HashMap<u64, usize> = HashMap::new();
    let print = |i: Item| {
        known.archives.iter().find(|a| a.id == i.archive).and_then(|a| read(&a.rows).get(i.id as usize - 1).map(|r| r.print))
    };
    known.walk(|item, zone, date, ids, seen| {
        let mut add = |id: Option<u64>, q: Option<&Seen>| {
            let writer =
                q.map(|q| if q.address.is_empty() { q.name.to_lowercase() } else { q.address.clone() }).unwrap_or_default();
            let mut keys: Vec<u64> = vec![];
            keys.extend(id.map(|i| mix(i, 1)));
            if let Some(q) = q {
                if q.opening != 0 {
                    // Weekly letters begin alike, so the day counts too.
                    keys.push(mix(q.opening, q.at.map_or(2, |at| at.div_euclid(86_400) as u64)));
                }
                if let Some(at) = q.at.filter(|at| at % 86_400 != 0 && !writer.is_empty()) {
                    keys.push(mix(hash(&writer), at as u64));
                }
            }
            let Some(first) = keys.first().copied() else { return };
            let same = |g: &Gone| g.id.is_none() || id.is_none() || g.id == id;
            let at = keys.iter().filter_map(|k| by.get(k)).copied().find(|i| same(&all[*i])).unwrap_or_else(|| {
                all.push(Gone {
                    key: first,
                    who: String::new(),
                    address: String::new(),
                    guessed: false,
                    subject: String::new(),
                    date: None,
                    day: false,
                    zone: None,
                    by: None,
                    id: None,
                    traces: vec![],
                });
                all.len() - 1
            });
            for k in keys {
                by.entry(k).or_insert(at);
            }
            let g = &mut all[at];
            g.id = g.id.or(id);
            if date != NO_DATE {
                g.by = Some(g.by.map_or(date, |b| b.min(date)));
            }
            if let Some(q) = q {
                if g.who.is_empty() {
                    g.who.clone_from(&q.name);
                }
                if g.address.is_empty() {
                    g.address.clone_from(&q.address);
                }
                if g.subject.is_empty() {
                    g.subject.clone_from(&q.subject);
                }
                if g.date.is_none() {
                    // A date that would be later than the answer was read the wrong way round.
                    let z = q.zone.or(zone);
                    let real = |at: i64| at - i64::from(z.unwrap_or(0)) * 60;
                    let fits = |at: &i64| date == NO_DATE || real(*at) <= date + 86_400;
                    let at =
                        [q.at, q.or_at].into_iter().flatten().filter(fits).max_by_key(|at| if date == NO_DATE { 0 } else { *at });
                    (g.date, g.zone, g.day) = (at.map(real), z, at.is_some_and(|a| a % 86_400 == 0));
                }
            }
            g.traces.push(Trace { item, quote: q.filter(|q| q.words > 0).map(|q| q.n), words: q.map_or(0, |q| q.words) });
        };
        for (step, id) in ids.iter().enumerate() {
            if known.ids.contains_key(id) {
                continue;
            }
            let q = seen.iter().find(|q| usize::from(q.level) == step + 1);
            // Outlook keeps no id for letters it sent, so a letter may be there without one.
            if q.is_some_and(|q| known.find(q, item, zone, Some(*id)).is_some()) {
                continue;
            }
            add(Some(*id), q);
        }
        let mut done = vec![];
        for q in seen {
            let level = usize::from(q.level);
            if level <= ids.len() && !done.contains(&level) {
                done.push(level);
                continue;
            }
            if (q.name.is_empty() && q.address.is_empty()) || q.at.is_none() || known.find(q, item, zone, None).is_some() {
                continue;
            }
            add(None, Some(q));
        }
        Ok(true)
    })?;
    // Two traces may turn out to be one letter only after a third tied them together, and
    // copies of one answer count once.
    for g in &mut all {
        let mut prints = HashSet::new();
        g.traces.retain(|t| prints.insert((print(t.item), t.quote)));
    }
    // What the quotes do not say is taken from the letters that answer.
    for g in &mut all {
        let Some(t) = g.traces.first() else { continue };
        let Some(a) = known.archives.iter().find(|a| a.id == t.item.archive) else { continue };
        let facts: Option<(String, String)> = a.index.with(|c| {
            Ok(c.prepare_cached("SELECT subject, recipients FROM letters WHERE id = ?1")?
                .query_row([t.item.id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?)
        })?;
        let Some((subject, to)) = facts else { continue };
        if g.subject.is_empty() {
            g.subject = plain_subject(&subject).to_owned();
        }
        if g.who.is_empty() && g.address.is_empty() {
            g.guessed = true;
            g.who = to.split(", ").next().unwrap_or("").trim().to_owned();
        }
    }
    all.sort_by_key(|g| (g.order(), g.key));
    Ok(all)
}

/// Letters of one archive that the others answer or quote and do not hold.
fn fills(others: &Known, new: &Known) -> Result<HashSet<Item>> {
    let mut out = HashSet::new();
    others.walk(|item, zone, _, ids, seen| {
        for (step, id) in ids.iter().enumerate() {
            let q = seen.iter().find(|q| usize::from(q.level) == step + 1);
            if others.ids.contains_key(id) || q.is_some_and(|q| others.find(q, item, zone, Some(*id)).is_some()) {
                continue;
            }
            out.extend(new.ids.get(id).copied().or_else(|| q.and_then(|q| new.find(q, item, zone, Some(*id)))));
        }
        for q in seen.iter().filter(|q| usize::from(q.level) > ids.len()) {
            if q.at.is_some() && !(q.name.is_empty() && q.address.is_empty()) && others.find(q, item, zone, None).is_none() {
                out.extend(new.find(q, item, zone, None));
            }
        }
        Ok(true)
    })?;
    Ok(out)
}

/// Runs of months that hold far less than the time around them. Only for times with enough
/// letters to say anything.
pub fn quiet(start: i32, months: &[u32]) -> Vec<Quiet> {
    let mut out: Vec<Quiet> = vec![];
    let mut i = 0;
    let usual = |at: usize, back: bool| {
        let near: Vec<u32> = if back {
            months[..at].iter().rev().take(6).copied().collect()
        } else {
            months.get(at..).unwrap_or(&[]).iter().take(6).copied().collect()
        };
        let mut n = near;
        n.sort_unstable();
        if n.len() < 3 { 0 } else { n[n.len() / 2] }
    };
    while i < months.len() {
        let before = usual(i, true);
        let low = |n: u32, usual: u32| usual >= 6 && f64::from(n) <= f64::from(usual) * 0.2;
        if !low(months[i], before) {
            i += 1;
            continue;
        }
        let mut end = i;
        while end + 1 < months.len() && low(months[end + 1], before) {
            end += 1;
        }
        let after = usual(end + 1, false);
        // Letters must come back afterwards; otherwise the archive just ends.
        if after * 3 >= before {
            out.push(Quiet {
                from: start + i as i32,
                to: start + end as i32,
                letters: months[i..=end].iter().sum(),
                usual: (before + after) / 2,
            });
        }
        i = end + 1;
    }
    out
}

/// Which archives a finding is about, and how much of each had been read.
pub type State = Vec<(i64, usize)>;
fn state_of(archives: &[Arc<Archive>]) -> State {
    archives.iter().map(|a| (a.id, read(&a.rows).len())).collect()
}

fn month_of(date: i64, zone: Option<i16>) -> i32 {
    let c = dates::civil(date, zone.unwrap_or(0));
    c.year * 12 + c.month as i32 - 1
}

impl App {
    fn gone(&self) -> Result<Arc<Vec<Gone>>> {
        // One at a time, or two views would work out the same thing side by side.
        let _one = lock(&self.gathering);
        let archives = self.covered(None);
        let of = state_of(&archives);
        if let Some(k) = lock(&self.gone).as_ref().filter(|k| k.of == of) {
            return Ok(k.all.clone());
        }
        let all = Arc::new(gather(&Known::new(archives)?)?);
        *lock(&self.gone) = Some(Kept { of, all: all.clone() });
        Ok(all)
    }

    /// What the archive that was added last brought back: letters that were missing before it.
    pub fn found_again(&self) -> Result<Option<FoundAgain>> {
        let _one = lock(&self.gathering);
        let mut archives = self.covered(None);
        archives.sort_by_key(|a| a.id);
        let of = state_of(&archives);
        if let Some((_, f)) = lock(&self.found).as_ref().filter(|(k, _)| *k == of) {
            return Ok(f.clone());
        }
        let found = match archives.pop() {
            Some(new) if !archives.is_empty() => {
                let items: Vec<Item> = fills(&Known::new(archives)?, &Known::new(vec![new.clone()])?)?.into_iter().collect();
                let mut dated: Vec<(i64, Item)> = {
                    let rows = read(&new.rows);
                    items.into_iter().map(|i| (rows.get(i.id as usize - 1).map_or(NO_DATE, |r| r.date), i)).collect()
                };
                dated.sort_unstable_by_key(|(d, i)| (*d, i.id));
                let total = dated.len();
                let first: Vec<Item> = dated.into_iter().take(500).map(|x| x.1).collect();
                Some(FoundAgain { archive: new.id, name: read(&new.name).clone(), total, letters: self.some_lines(&first)? })
            }
            _ => None,
        };
        *lock(&self.found) = Some((of, found.clone()));
        Ok(found)
    }

    fn gone_line(g: &Gone) -> GoneLine {
        GoneLine {
            key: g.key.to_string(),
            who: if g.who.is_empty() { g.address.clone() } else { g.who.clone() },
            address: g.address.clone(),
            guessed: g.guessed,
            subject: g.subject.clone(),
            date: g.date,
            day: g.day,
            zone: g.zone,
            by: g.by,
            named: g.id.is_some(),
            words: g.best().map_or(0, |t| t.words),
            letters: g.traces.iter().map(|t| t.item).collect::<HashSet<_>>().len(),
        }
    }

    pub fn missing(&self, archive: Option<i64>, text: &str) -> Result<Missing> {
        let all = self.gone()?;
        let low = text.trim().to_lowercase();
        let wanted: Vec<&Gone> = all
            .iter()
            .filter(|g| archive.is_none_or(|a| g.traces.iter().any(|t| t.item.archive == a)))
            .filter(|g| {
                low.split_whitespace().all(|w| [&g.who, &g.address, &g.subject].iter().any(|s| s.to_lowercase().contains(w)))
            })
            .collect();
        let mut months: BTreeMap<i32, (u32, u32)> = BTreeMap::new();
        let mut searched = 0;
        for a in self.covered(archive) {
            let rows = read(&a.rows);
            searched += rows.len();
            for r in rows.iter().filter(|r| r.date != NO_DATE) {
                months.entry(month_of(r.date, r.zone)).or_default().0 += 1;
            }
        }
        // Nonsense dates must not stretch the picture over centuries.
        let years = 1970 * 12..=2100 * 12;
        months.retain(|m, _| years.contains(m));
        let (first, last) = (months.keys().next().copied(), months.keys().last().copied());
        let (start, line) = match (first, last) {
            (Some(a), Some(b)) => {
                for g in &wanted {
                    if let Some(d) = g.date.or(g.by) {
                        months.entry(month_of(d, g.zone).clamp(a, b)).or_default().1 += 1;
                    }
                }
                (a, (a..=b).map(|m| months.get(&m).copied().unwrap_or_default()).collect())
            }
            _ => (0, vec![]),
        };
        let line: Vec<(u32, u32)> = line;
        Ok(Missing {
            total: wanted.len(),
            readable: wanted.iter().filter(|g| g.best().is_some()).count(),
            quiet: quiet(start, &line.iter().map(|m| m.0).collect::<Vec<_>>()),
            lines: wanted.iter().take(20_000).map(|g| Self::gone_line(g)).collect(),
            searched,
            start,
            months: line,
        })
    }

    pub fn gone_letter(&self, key: &str) -> Result<GoneLetter> {
        let all = self.gone()?;
        let g = key.parse::<u64>().ok().and_then(|k| all.iter().find(|g| g.key == k)).ok_or_else(|| {
            AppError::input("This letter is no longer missing.")
                .hint("An archive that was added may hold it. The list shows what is still missing.")
        })?;
        self.read_gone(g)
    }

    /// Missing letters that one letter answers or quotes.
    pub fn gone_in(&self, item: Item) -> Result<Vec<GoneLine>> {
        let mut found: Vec<GoneLine> =
            self.gone()?.iter().filter(|g| g.traces.iter().any(|t| t.item == item)).map(Self::gone_line).collect();
        found.sort_by_key(|g| std::cmp::Reverse(g.words));
        Ok(found)
    }

    fn read_gone(&self, g: &Gone) -> Result<GoneLetter> {
        let stars = read(&self.stars);
        let shelf = Shelf { archives: self.all(), stars: &stars };
        let mut traces = g.traces.clone();
        traces.sort_by_key(|t| std::cmp::Reverse(t.words));
        let (mut versions, mut answers): (Vec<Version>, Vec<Line>) = (vec![], vec![]);
        for t in traces.iter().take(40) {
            let Ok(line) = shelf.line(t.item, 1) else { continue };
            let quote = t.quote.filter(|_| versions.len() < 12).and_then(|n| {
                let m = self.mail(t.item, Want::Outline).ok()?;
                quotes::split(&quotes::source(&m)).quotes.into_iter().nth(n as usize)
            });
            match quote {
                Some(q) if !q.text.trim().is_empty() => {
                    versions.push(Version {
                        line,
                        place: self.place_of(t.item)?,
                        text: q.text,
                        name: q.name,
                        to: q.to,
                        level: q.level,
                    });
                }
                _ => answers.push(line),
            }
        }
        answers.sort_by_key(|l| l.date);
        Ok(GoneLetter { gone: Self::gone_line(g), versions, answers })
    }

    // ---- Quotes that say something else ---------------------------------------------------

    pub fn compare_quotes(self: &Arc<Self>) -> Result<u32> {
        self.job(|app, job| {
            let found = app.altered(None, job)?;
            let mut out = Outcome::new(Path::new(""));
            out.letters = found.compared;
            out.failures = found.unreadable;
            *lock(&app.altered) = Some(Arc::new(found));
            Ok(out)
        })
    }
    pub fn altered_quotes(&self) -> Option<Arc<Altered>> {
        lock(&self.altered).clone()
    }

    /// Compares every quote with the letter it comes from, when that letter is there.
    pub fn altered(&self, among: Option<&HashSet<Item>>, job: &Job) -> Result<Altered> {
        let known = Known::new(self.covered(None))?;
        let mut pairs: Vec<(Item, u32, Item)> = vec![];
        known.walk(|item, zone, _, ids, seen| {
            for q in seen.iter().filter(|q| q.words >= 7) {
                let step = usize::from(q.level).wrapping_sub(1);
                let only = seen.iter().filter(|x| x.level == q.level).count() == 1;
                // The id says it for certain; the rest is for letters that have none.
                let named = ids.get(step).filter(|_| only);
                let from = named.and_then(|i| known.ids.get(i)).copied().or_else(|| known.find(q, item, zone, named.copied()));
                if let Some(from) = from.filter(|f| *f != item)
                    && among.is_none_or(|a| a.contains(&item) || a.contains(&from))
                {
                    pairs.push((item, q.n, from));
                }
            }
            Ok(!job.stopped())
        })?;
        let mut out = Altered::default();
        let mut seen = HashSet::new();
        let stars = read(&self.stars);
        let shelf = Shelf { archives: self.all(), stars: &stars };
        let total = pairs.len();
        for (i, (item, n, from)) in pairs.into_iter().enumerate() {
            if job.stopped() {
                return Err(AppError::cancelled());
            }
            job.tell(self, i, total, "Comparing quotes with the letters");
            let both = self.mail(item, Want::Outline).and_then(|a| Ok((a, self.mail(from, Want::Outline)?)));
            let Ok((reply, letter)) = both else {
                out.unreadable += 1;
                continue;
            };
            let Some(q) = quotes::split(&quotes::source(&reply)).quotes.into_iter().nth(n as usize) else { continue };
            out.compared += 1;
            let changes = quotes::changes(&quotes::split(&quotes::source(&letter)).own, &q.text);
            // The same change is carried on by every later reply; the first one matters.
            if changes.is_empty()
                || !seen.insert((from, changes.iter().map(|c| (c.was.clone(), c.quoted.clone())).collect::<Vec<_>>()))
            {
                continue;
            }
            out.quotes.push(AlteredQuote { original: shelf.line(from, 1)?, quoted_in: shelf.line(item, 1)?, changes });
        }
        out.quotes.sort_by_key(|q| q.original.date);
        Ok(out)
    }

    // ---- A case ---------------------------------------------------------------------------

    /// Everything in the same conversations, through all open archives, without copies.
    pub fn relatives(&self, of: &[Item]) -> Vec<Item> {
        let archives = self.covered(None);
        let mut inside: HashSet<Item> = of.iter().copied().collect();
        let mut out: Vec<(i64, Item)> = vec![];
        let (mut prints, mut ids): (HashSet<u64>, HashSet<u64>) = (HashSet::new(), HashSet::new());
        let row = |i: &Item| {
            archives.iter().find(|a| a.id == i.archive).and_then(|a| read(&a.rows).get((i.id as usize).wrapping_sub(1)).copied())
        };
        for r in of.iter().filter_map(row) {
            prints.insert(r.print);
            ids.insert(r.mid);
        }
        let had = prints.clone();
        // Copies of these letters tie conversations of different archives together.
        for _ in 0..4 {
            let before = inside.len();
            for a in &archives {
                let rows = read(&a.rows);
                let threads: HashSet<u32> = rows
                    .iter()
                    .enumerate()
                    .filter(|(i, r)| {
                        inside.contains(&Item { archive: a.id, id: *i as u32 + 1 })
                            || prints.contains(&r.print)
                            || (r.mid != 0 && ids.contains(&r.mid))
                    })
                    .map(|(_, r)| r.thread)
                    .collect();
                for (i, r) in rows.iter().enumerate().filter(|(_, r)| threads.contains(&r.thread)) {
                    let item = Item { archive: a.id, id: i as u32 + 1 };
                    if inside.insert(item) && prints.insert(r.print) && !had.contains(&r.print) {
                        out.push((r.date, item));
                    }
                    ids.insert(r.mid);
                }
            }
            if inside.len() == before {
                break;
            }
        }
        out.sort_unstable_by_key(|x| (x.0, x.1.archive, x.1.id));
        out.into_iter().map(|x| x.1).collect()
    }

    /// Where else the same letter was found.
    pub fn copies_of(&self, items: &[Item]) -> HashMap<Item, Vec<Item>> {
        let archives = self.covered(None);
        let mut wanted: HashMap<u64, Vec<Item>> = HashMap::new();
        for i in items {
            if let Some(a) = archives.iter().find(|a| a.id == i.archive)
                && let Some(r) = read(&a.rows).get((i.id as usize).wrapping_sub(1))
            {
                wanted.entry(r.print).or_default().push(*i);
            }
        }
        let mut out: HashMap<Item, Vec<Item>> = HashMap::new();
        for a in &archives {
            for (n, r) in read(&a.rows).iter().enumerate() {
                let here = Item { archive: a.id, id: n as u32 + 1 };
                for i in wanted.get(&r.print).into_iter().flatten().filter(|i| **i != here) {
                    out.entry(*i).or_default().push(here);
                }
            }
        }
        out
    }

    fn gone_around(&self, items: &[Item]) -> Result<Vec<Gone>> {
        let mut near: HashSet<Item> = self.relatives(items).into_iter().collect();
        near.extend(items);
        let prints: HashSet<u64> = {
            let archives = self.covered(None);
            near.iter()
                .filter_map(|i| {
                    archives
                        .iter()
                        .find(|a| a.id == i.archive)
                        .and_then(|a| read(&a.rows).get(i.id as usize - 1).map(|r| r.print))
                })
                .collect()
        };
        let archives = self.covered(None);
        let close = |i: &Item| {
            near.contains(i)
                || archives
                    .iter()
                    .find(|a| a.id == i.archive)
                    .and_then(|a| read(&a.rows).get(i.id as usize - 1).map(|r| prints.contains(&r.print)))
                    == Some(true)
        };
        Ok(self.gone()?.iter().filter(|g| g.traces.iter().any(|t| close(&t.item))).cloned().collect())
    }

    fn case_letters(&self, case: i64) -> Result<Vec<Item>> {
        Ok(self.case(case)?.items.iter().filter(|i| i.available).map(|i| Item { archive: i.archive, id: i.message }).collect())
    }

    pub fn story(&self, case: i64) -> Result<Story> {
        let items = self.case_letters(case)?;
        if items.is_empty() {
            return Ok(Story { missing: vec![], rest: vec![], rest_total: 0 });
        }
        let rest = self.relatives(&items);
        Ok(Story {
            missing: self.gone_around(&items)?.iter().map(Self::gone_line).collect(),
            rest_total: rest.len(),
            rest: self.some_lines(&rest[..rest.len().min(200)])?,
        })
    }

    pub fn add_rest(self: &Arc<Self>, case: i64) -> Result<u32> {
        let rest = self.relatives(&self.case_letters(case)?);
        if rest.is_empty() {
            return Err(AppError::input(
                "The case already holds every letter of these conversations that the open archives have.",
            ));
        }
        self.job(move |app, job| app.collect(case, &rest, job))
    }

    // ---- On paper -------------------------------------------------------------------------

    pub(crate) fn print_missing(&self, p: &mut Paper, all: &[Gone], csv: &mut Vec<u8>, job: &Job) -> Result<()> {
        csv.extend_from_slice(b"\xEF\xBB\xBF");
        row(
            csv,
            &[
                "No.",
                "Written",
                "Answered or quoted by",
                "Writer",
                "Writer is",
                "Subject",
                "Named by an id",
                "Words recovered",
                "Found in",
                "Text as quoted",
            ],
        )?;
        let small = Look::small();
        p.line(
            "None of the archives that were searched holds these letters. Each is known because another letter answers it or quotes it. The words below are as they stand in that other letter: they may be shortened or changed, and are not the letter itself.",
            &small,
        );
        p.gap(8.0);
        for (n, g) in all.iter().enumerate() {
            if job.stopped() {
                return Err(AppError::cancelled());
            }
            job.tell(self, n, all.len(), "Writing down missing letters");
            let l = self.read_gone(g)?;
            let when = g.date.map_or_else(
                || g.by.map_or_else(|| "Date unknown".into(), |b| format!("Before {}", dates::long(b, None))),
                |d| if g.day { dates::iso(d, g.zone)[..10].to_owned() } else { dates::long(d, g.zone) },
            );
            let who = if l.gone.who.is_empty() {
                "Unknown writer".to_owned()
            } else if g.guessed {
                format!("Probably {}", l.gone.who)
            } else {
                l.gone.who.clone()
            };
            p.gap(10.0);
            p.need(70.0);
            p.rule([190, 184, 170], 0.5);
            p.gap(6.0);
            let subject = if g.subject.is_empty() { "No subject" } else { &g.subject };
            p.text(&tinted(&[(&format!("{}. ", n + 1), None, false), (subject, None, true)]), &Look::plain(), 0.0, 0.0, None);
            p.line(&format!("{who}. {when}."), &Look::plain());
            let mut places = vec![];
            for v in &l.versions {
                places.push(format!(
                    "quoted in “{}” of {} ({})",
                    v.line.subject,
                    v.line.date.map_or_else(|| "unknown date".into(), |d| dates::long(d, v.line.zone)),
                    v.place
                ));
            }
            for a in l.answers.iter().take(5) {
                places.push(format!(
                    "answered by “{}” of {}",
                    a.subject,
                    a.date.map_or_else(|| "unknown date".into(), |d| dates::long(d, a.zone))
                ));
            }
            let mut found = places.join("; ");
            if let Some(c) = found.get(..1).map(str::to_uppercase) {
                found.replace_range(..1, &c);
            }
            p.line(&format!("{found}."), &small);
            let text = l.versions.first().map_or("", |v| v.text.as_str());
            if text.is_empty() {
                p.line("Nothing of its text was quoted.", &small);
            } else {
                p.gap(4.0);
                let look = Look::letter();
                for part in text.chars().take(20_000).collect::<String>().split("\n\n") {
                    p.text(&crate::core::flow::Text::plain(part), &look, 14.0, 0.0, Some(([197, 56, 43], 1)));
                    p.gap(5.0);
                }
            }
            row(
                csv,
                &[
                    (n + 1).to_string(),
                    g.date.map_or_else(String::new, |d| dates::iso(d, g.zone)),
                    g.by.map_or_else(String::new, |d| dates::iso(d, None)),
                    l.gone.who.clone(),
                    (if g.guessed { "likely" } else { "as quoted" }).to_owned(),
                    g.subject.clone(),
                    (if g.id.is_some() { "yes" } else { "no" }).to_owned(),
                    l.gone.words.to_string(),
                    places.join("; "),
                    text.to_owned(),
                ],
            )?;
        }
        Ok(())
    }

    pub(crate) fn missing_for_case(&self, items: &[Item]) -> Result<Vec<Gone>> {
        if items.is_empty() { Ok(vec![]) } else { self.gone_around(items) }
    }

    /// A folder with everything known about missing letters, to hand to somebody else.
    pub fn save_missing(self: &Arc<Self>, archive: Option<i64>, to: PathBuf) -> Result<u32> {
        self.job(move |app, job| app.write_missing(archive, &to, job))
    }
    pub fn write_missing(&self, archive: Option<i64>, to: &Path, job: &Job) -> Result2 {
        let all: Vec<Gone> = self
            .gone()?
            .iter()
            .filter(|g| archive.is_none_or(|a| g.traces.iter().any(|t| t.item.archive == a)))
            .cloned()
            .collect();
        if all.is_empty() {
            return Err(AppError::input("No letters are missing, so there is nothing to save."));
        }
        let dir = names::folder(to, &format!("Missing letters {}", super::export::stamp()))?;
        let mut out = Outcome::new(&dir);
        let mut work = || -> Result<()> {
            let mut fonts = Fonts::default();
            let mut csv = vec![];
            let mut p = Paper::new(&mut fonts, self.settings().paper, "Missing letters", "Missing letters");
            p.airmail();
            p.gap(18.0);
            p.line("Missing letters", &Look::heading(22.0));
            p.gap(4.0);
            let names: Vec<String> = self.covered(archive).iter().map(|a| read(&a.name).clone()).collect();
            p.line(
                &format!("Searched: {}. Made with Letterloft on {}.", names.join(", "), dates::long(now(), Some(0))),
                &Look::plain(),
            );
            p.gap(8.0);
            self.print_missing(&mut p, &all, &mut csv, job)?;
            let (b, _) = p.finish().map_err(|e| AppError::internal("The PDF could not be made.").detail(e))?;
            for (name, b) in [("Missing letters.pdf", b), ("Missing letters.csv", csv)] {
                out.files += 1;
                out.bytes += b.len() as u64;
                std::fs::write(dir.join(name), b)?;
            }
            out.letters = all.len();
            Ok(())
        };
        if let Err(e) = work() {
            // Made for this list alone; half of one would only mislead.
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_months_are_noticed() {
        let q = quiet(100, &[20, 22, 19, 21, 0, 1, 0, 18, 25, 20, 21]);
        assert_eq!(q, [Quiet { from: 104, to: 106, letters: 1, usual: 21 }]);
        assert!(quiet(0, &[20, 22, 19, 21, 20, 3, 0, 0, 0]).is_empty(), "an archive that ends is not a gap");
        assert!(quiet(0, &[2, 1, 2, 0, 0, 2, 1, 3]).is_empty(), "too few to say");
    }
}
