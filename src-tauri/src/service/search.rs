// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Finds letters and puts them in order. Filters run over the facts in memory; words are
//! looked up in the index. A finished list stays here, and the page asks for the few rows
//! it is showing.
use super::archive::{Archive, FileRow, INLINE, MESSAGE, NO_DATE, RISK, Row, flag, read};
use crate::core::danger::Sort;
use crate::core::mail::Kind;
use crate::core::{dates, query};
use crate::error::{AppError, Result};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Item {
    pub archive: i64,
    pub id: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
    #[default]
    Newest,
    Oldest,
    Sender,
    Largest,
    Best,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ask {
    pub text: String,
    /// The last word may be unfinished.
    pub typing: bool,
    pub archive: Option<i64>,
    pub folder: Option<u32>,
    /// A year, and perhaps one month of it. Zero stands for letters without a date.
    pub year: Option<i32>,
    pub month: Option<u32>,
    /// One person, by the key from `Person::key`.
    pub person: Option<String>,
    pub order: Order,
    /// One line for each conversation.
    pub grouped: bool,
    pub hide_copies: bool,
    /// The reader's distance from UTC in minutes, so years turn at their own midnight.
    pub zone: i16,
}

#[derive(Debug, Clone, Serialize)]
pub struct Year {
    /// Zero for letters without a date.
    pub year: i32,
    /// All letters here, whatever was searched for.
    pub total: u32,
    pub found: u32,
    pub months: [u32; 12],
}

pub struct List {
    pub items: Vec<Item>,
    /// How many letters each line stands for, when grouped.
    pub sizes: Option<Vec<u32>>,
    /// Every letter, when grouped.
    pub all: Option<Vec<Item>>,
    pub marks: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub list: u32,
    /// Lines in the list.
    pub count: usize,
    /// Letters behind them.
    pub letters: usize,
    pub years: Vec<Year>,
    pub marks: Vec<String>,
    pub problem: Option<String>,
    pub hidden_copies: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub archive: i64,
    pub id: u32,
    pub subject: String,
    pub from: String,
    pub address: String,
    pub to: String,
    pub preview: String,
    pub labels: String,
    pub date: Option<i64>,
    pub zone: Option<i16>,
    pub kind: Kind,
    pub files: bool,
    pub unread: bool,
    pub important: bool,
    pub risky: bool,
    pub encrypted: bool,
    pub problem: bool,
    pub recovered: bool,
    pub starred: bool,
    pub size: u32,
    pub letters: u32,
}

/// Letters by position, as single bits.
struct Bits(Vec<u64>);
impl Bits {
    fn new(n: usize) -> Self {
        Self(vec![0; n.div_ceil(64)])
    }
    fn set(&mut self, i: usize) {
        if let Some(w) = self.0.get_mut(i / 64) {
            *w |= 1 << (i % 64);
        }
    }
    fn clear(&mut self, i: usize) {
        if let Some(w) = self.0.get_mut(i / 64) {
            *w &= !(1 << (i % 64));
        }
    }
    fn has(&self, i: usize) -> bool {
        self.0.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1)
    }
}

fn matches(a: &Archive, sql: &str, words: &str, mut each: impl FnMut(usize)) -> Result<()> {
    a.index.with(|c| {
        let mut q = c.prepare_cached(sql)?;
        let mut r = q.query([words])?;
        while let Some(x) = r.next()? {
            each(x.get::<_, i64>(0)?.max(0) as usize);
        }
        Ok(())
    })
}

const IN_MAIL: &str = "SELECT rowid FROM fts WHERE fts MATCH ?1";
const IN_FILES: &str = "SELECT rowid FROM fts_files WHERE fts_files MATCH ?1";

/// Letters that hold the words, in themselves or in an attachment.
fn wordy(a: &Archive, q: &query::Query, n: usize) -> Result<Option<Bits>> {
    if q.words.is_empty() && q.parts.is_empty() && q.without.is_empty() {
        return Ok(None);
    }
    let mut bits = Bits::new(n);
    if q.words.is_empty() {
        bits.0.fill(u64::MAX);
    } else {
        matches(a, IN_MAIL, &q.words, |id| bits.set(id.wrapping_sub(1)))?;
        if let Some(f) = &q.file_words {
            let files = read(&a.files);
            matches(a, IN_FILES, f, |id| {
                if let Some(f) = files.get(id.wrapping_sub(1)) {
                    bits.set(f.message as usize - 1);
                }
            })?;
        }
    }
    if !q.parts.is_empty() {
        let mut parts = Bits::new(n);
        matches(a, IN_MAIL, &q.parts, |id| parts.set(id.wrapping_sub(1)))?;
        for (w, p) in bits.0.iter_mut().zip(&parts.0) {
            *w &= p;
        }
    }
    if !q.without.is_empty() {
        matches(a, IN_MAIL, &q.without, |id| bits.clear(id.wrapping_sub(1)))?;
    }
    Ok(Some(bits))
}

/// Folder ids a filter covers: the named ones and everything inside them.
fn folders(a: &Archive, only: Option<u32>, names: &[String]) -> Option<HashSet<u32>> {
    if only.is_none() && names.is_empty() {
        return None;
    }
    let all = read(&a.folders);
    let mut out = HashSet::new();
    for f in all.iter() {
        let inside = f.parent.is_some_and(|p| out.contains(&p));
        let low = f.path.to_lowercase();
        let named = names.iter().all(|n| low.contains(n));
        if inside || (only.is_none_or(|o| o == f.id) && named) {
            out.insert(f.id);
        }
    }
    Some(out)
}

pub struct Shelf<'a> {
    pub archives: Vec<Arc<Archive>>,
    pub stars: &'a HashSet<Item>,
}

fn year_of(date: i64, zone: i16) -> (i32, u32) {
    if date == NO_DATE {
        return (0, 0);
    }
    let c = dates::civil(date, zone);
    (c.year, c.month)
}

/// Copies to hide: every letter that has an equal one earlier in the library.
pub fn copies(archives: &[Arc<Archive>]) -> HashSet<Item> {
    let mut seen: HashSet<u64> = HashSet::new();
    let mut out = HashSet::new();
    for a in archives {
        for (i, r) in read(&a.rows).iter().enumerate() {
            if !seen.insert(r.print) {
                out.insert(Item { archive: a.id, id: i as u32 + 1 });
            }
        }
    }
    out
}

impl Shelf<'_> {
    /// The list, the years for the shelf, a problem to show, letters found and copies hidden.
    #[allow(clippy::type_complexity)]
    pub fn open(&self, ask: &Ask) -> Result<(List, Vec<Year>, Option<String>, usize, usize)> {
        let q = query::parse(&ask.text, ask.typing);
        let mut years: BTreeMap<i32, Year> = BTreeMap::new();
        let hidden = if ask.hide_copies { copies(&self.archives) } else { HashSet::new() };
        let mut hidden_count = 0;
        let mut found: Vec<(Item, Row)> = vec![];
        for a in &self.archives {
            if ask.archive.is_some_and(|x| x != a.id) || !q.archive.iter().all(|n| read(&a.name).to_lowercase().contains(n)) {
                continue;
            }
            let rows = read(&a.rows);
            let words = wordy(a, &q, rows.len())?;
            let inside = folders(a, ask.folder, &q.folder);
            let person: Option<HashSet<u32>> = ask
                .person
                .as_ref()
                .map(|k| read(&a.people).iter().enumerate().filter(|(_, p)| p.key() == *k).map(|(i, _)| i as u32).collect());
            let by_file = (q.sort.is_some() || !q.file_name.is_empty()).then(|| {
                let mut b = Bits::new(rows.len());
                for f in read(&a.files).iter() {
                    if f.flags & INLINE == 0
                        && q.sort.is_none_or(|s| s == f.sort)
                        && (q.file_name.is_empty() || q.file_name.iter().all(|n| f.name.to_lowercase().contains(n)))
                    {
                        b.set(f.message as usize - 1);
                    }
                }
                b
            });
            for (i, r) in rows.iter().enumerate() {
                if inside.as_ref().is_some_and(|f| !f.contains(&r.folder)) {
                    continue;
                }
                let item = Item { archive: a.id, id: i as u32 + 1 };
                if !hidden.is_empty() && hidden.contains(&item) {
                    hidden_count += 1;
                    continue;
                }
                let (y, m) = year_of(r.date, r.zone.unwrap_or(ask.zone));
                let year = years.entry(y).or_insert(Year { year: y, total: 0, found: 0, months: [0; 12] });
                year.total += 1;
                let has = |f: u8| r.flags & f != 0;
                if words.as_ref().is_some_and(|w| !w.has(i))
                    || person.as_ref().is_some_and(|p| !p.contains(&r.person))
                    || by_file.as_ref().is_some_and(|b| !b.has(i))
                    || q.after.is_some_and(|t| r.date < t)
                    || q.before.is_some_and(|t| r.date >= t || r.date == NO_DATE)
                    || q.attached.is_some_and(|x| x != has(flag::FILES))
                    || q.larger.is_some_and(|n| u64::from(r.size) < n)
                    || q.smaller.is_some_and(|n| u64::from(r.size) > n)
                    || (q.unread && !has(flag::UNREAD))
                    || (q.risky && !has(flag::RISKY))
                    || (q.starred && !self.stars.contains(&item))
                {
                    continue;
                }
                year.found += 1;
                if m > 0 {
                    year.months[m as usize - 1] += 1;
                }
                if ask.year.is_some_and(|x| x != y) || ask.month.is_some_and(|x| x != m) {
                    continue;
                }
                found.push((item, *r));
            }
        }
        let letters = found.len();
        let ranks = if ask.order == Order::Best && !(q.words.is_empty() && q.parts.is_empty()) {
            self.ranks(if q.words.is_empty() { &q.parts } else { &q.words })?
        } else {
            HashMap::new()
        };
        self.sort(&mut found, ask.order, &ranks);
        let (items, sizes, all) = if ask.grouped {
            let mut first: HashMap<(i64, u32), usize> = HashMap::new();
            let mut items: Vec<Item> = vec![];
            let mut sizes: Vec<u32> = vec![];
            for (item, r) in &found {
                match first.entry((item.archive, r.thread)) {
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(items.len());
                        items.push(*item);
                        sizes.push(1);
                    }
                    std::collections::hash_map::Entry::Occupied(e) => sizes[*e.get()] += 1,
                }
            }
            (items, Some(sizes), Some(found.into_iter().map(|f| f.0).collect()))
        } else {
            (found.into_iter().map(|f| f.0).collect(), None, None)
        };
        let years = years.into_values().collect();
        Ok((List { items, sizes, all, marks: q.marks }, years, q.problem, letters, hidden_count))
    }

    fn ranks(&self, words: &str) -> Result<HashMap<Item, f64>> {
        let mut out = HashMap::new();
        for a in &self.archives {
            a.index.with(|c| {
                let mut q = c.prepare_cached(
                    "SELECT rowid, bm25(fts, 8, 4, 3, 1, 3, 4) FROM fts WHERE fts MATCH ?1 ORDER BY 2 LIMIT 20000",
                )?;
                let mut r = q.query([words])?;
                while let Some(x) = r.next()? {
                    out.insert(Item { archive: a.id, id: x.get(0)? }, x.get(1)?);
                }
                Ok(())
            })?;
        }
        Ok(out)
    }

    fn sort(&self, found: &mut [(Item, Row)], order: Order, ranks: &HashMap<Item, f64>) {
        // Letters without a date go last either way.
        let newest = |a: &(Item, Row), b: &(Item, Row)| b.1.date.cmp(&a.1.date).then(a.0.id.cmp(&b.0.id));
        match order {
            Order::Newest => found.sort_unstable_by(newest),
            Order::Oldest => found.sort_unstable_by_key(|f| (f.1.date == NO_DATE, f.1.date, f.0.id)),
            Order::Largest => found.sort_unstable_by(|a, b| b.1.size.cmp(&a.1.size).then_with(|| newest(a, b))),
            Order::Best => found.sort_unstable_by(|a, b| {
                let rank = |x: &(Item, Row)| ranks.get(&x.0).copied().unwrap_or(0.0);
                rank(a).total_cmp(&rank(b)).then_with(|| newest(a, b))
            }),
            Order::Sender => {
                let mut names: HashMap<(i64, u32), String> = HashMap::new();
                for a in &self.archives {
                    for (i, p) in read(&a.people).iter().enumerate() {
                        names.insert((a.id, i as u32), p.label().to_lowercase());
                    }
                }
                let empty = String::new();
                found.sort_unstable_by(|a, b| {
                    let name = |x: &(Item, Row)| names.get(&(x.0.archive, x.1.person)).unwrap_or(&empty);
                    let (x, y) = (name(a), name(b));
                    x.is_empty().cmp(&y.is_empty()).then_with(|| x.cmp(y)).then_with(|| newest(a, b))
                });
            }
        }
    }

    pub fn archive(&self, id: i64) -> Result<&Arc<Archive>> {
        self.archives.iter().find(|a| a.id == id).ok_or_else(|| AppError::input("That archive is no longer in the library."))
    }

    pub fn line(&self, item: Item, letters: u32) -> Result<Line> {
        let a = self.archive(item.archive)?;
        let row = *read(&a.rows)
            .get((item.id as usize).wrapping_sub(1))
            .ok_or_else(|| AppError::input("That letter is no longer in the library."))?;
        let has = |f: u8| row.flags & f != 0;
        a.index.with(|c| {
            let l = c
                .prepare_cached(
                    "SELECT subject, from_name, from_addr, recipients, preview, labels, zone FROM letters WHERE id = ?1",
                )?
                .query_row([item.id], |r| {
                    let name: String = r.get(1)?;
                    let address: String = r.get(2)?;
                    Ok(Line {
                        archive: item.archive,
                        id: item.id,
                        subject: r.get(0)?,
                        from: if name.is_empty() { address.clone() } else { name },
                        address,
                        to: r.get(3)?,
                        preview: r.get(4)?,
                        labels: r.get(5)?,
                        date: (row.date != NO_DATE).then_some(row.date),
                        zone: r.get(6)?,
                        kind: Kind::from_u8(row.kind),
                        files: has(flag::FILES),
                        unread: has(flag::UNREAD),
                        important: has(flag::IMPORTANT),
                        risky: has(flag::RISKY),
                        encrypted: has(flag::ENCRYPTED),
                        problem: has(flag::PROBLEM),
                        recovered: has(flag::RECOVERED),
                        starred: self.stars.contains(&item),
                        size: row.size,
                        letters,
                    })
                })
                .optional()?;
            l.ok_or_else(|| AppError::input("That letter is no longer in the library."))
        })
    }

    /// Every letter of the conversation one letter belongs to, oldest first.
    pub fn thread(&self, item: Item) -> Result<Vec<Item>> {
        let a = self.archive(item.archive)?;
        let rows = read(&a.rows);
        let Some(t) = rows.get((item.id as usize).wrapping_sub(1)).map(|r| r.thread) else { return Ok(vec![]) };
        let mut out: Vec<(i64, u32)> =
            rows.iter().enumerate().filter(|(_, r)| r.thread == t).map(|(i, r)| (r.date, i as u32 + 1)).collect();
        out.sort_unstable();
        Ok(out.into_iter().map(|(_, id)| Item { archive: item.archive, id }).collect())
    }
}

// ---- Attachments -------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileAsk {
    /// Matched against names, and against the words inside.
    pub text: String,
    pub archive: Option<i64>,
    pub sort: Option<String>,
    pub year: Option<i32>,
    pub order: FileOrder,
    pub risky: bool,
    /// Also small pictures that belong to the look of a letter, such as logos.
    pub inline: bool,
    pub zone: i16,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileOrder {
    #[default]
    Newest,
    Oldest,
    Name,
    Largest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileItem {
    pub archive: i64,
    /// Position in the archive's list of attachments.
    pub file: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileLine {
    pub archive: i64,
    pub file: u32,
    pub message: u32,
    pub idx: u32,
    pub name: String,
    pub size: u64,
    pub sort: Sort,
    pub risk: Option<&'static str>,
    pub inline: bool,
    pub is_message: bool,
    pub date: Option<i64>,
    pub from: String,
    pub subject: String,
}

fn sort_name(s: Sort) -> &'static str {
    match s {
        Sort::Picture => "picture",
        Sort::Pdf => "pdf",
        Sort::Document => "document",
        Sort::Sheet => "sheet",
        Sort::Slides => "slides",
        Sort::Message => "message",
        Sort::Media => "media",
        Sort::Zip => "zip",
        Sort::Other => "other",
    }
}

pub struct Files {
    pub items: Vec<FileItem>,
    pub sizes: u64,
    pub sorts: BTreeMap<&'static str, u32>,
    pub risky: u32,
    pub years: BTreeMap<i32, u32>,
}

impl Shelf<'_> {
    pub fn files(&self, ask: &FileAsk) -> Result<Files> {
        let mut found: Vec<(FileItem, i64, u64, Box<str>)> = vec![];
        let (mut sorts, mut years, mut risky) = (BTreeMap::new(), BTreeMap::new(), 0);
        let low = ask.text.trim().to_lowercase();
        let q = query::parse(&ask.text, true);
        for a in self.archives.iter().filter(|a| ask.archive.is_none_or(|x| x == a.id)) {
            let (rows, files) = (read(&a.rows), read(&a.files));
            let mut inside = Bits::new(files.len());
            if let Some(w) = &q.file_words {
                matches(a, IN_FILES, w, |id| inside.set(id.wrapping_sub(1)))?;
            }
            for (i, f) in files.iter().enumerate() {
                if f.flags & INLINE != 0 && !ask.inline {
                    continue;
                }
                if !low.is_empty() && !inside.has(i) && !f.name.to_lowercase().contains(&low) {
                    continue;
                }
                let (date, zone) = rows.get(f.message as usize - 1).map_or((NO_DATE, None), |r| (r.date, r.zone));
                let year = year_of(date, zone.unwrap_or(ask.zone)).0;
                let risk = f.flags & RISK != 0;
                let kind_fits = ask.sort.as_deref().is_none_or(|s| s == sort_name(f.sort)) && (risk || !ask.risky);
                let year_fits = ask.year.is_none_or(|y| y == year);
                // Each count ignores its own filter, so the other choices stay visible.
                if year_fits {
                    *sorts.entry(sort_name(f.sort)).or_insert(0) += 1;
                    risky += u32::from(risk);
                }
                if kind_fits {
                    *years.entry(year).or_insert(0) += 1;
                }
                if kind_fits && year_fits {
                    found.push((FileItem { archive: a.id, file: i as u32 }, date, f.size, f.name.clone()));
                }
            }
        }
        match ask.order {
            FileOrder::Newest => found.sort_by_key(|f| std::cmp::Reverse(f.1)),
            FileOrder::Oldest => found.sort_by_key(|f| (f.1 == NO_DATE, f.1)),
            FileOrder::Name => found.sort_by_cached_key(|f| f.3.to_lowercase()),
            FileOrder::Largest => found.sort_by_key(|f| std::cmp::Reverse(f.2)),
        }
        Ok(Files { sizes: found.iter().map(|f| f.2).sum(), items: found.into_iter().map(|f| f.0).collect(), sorts, risky, years })
    }

    pub fn file_row(&self, item: FileItem) -> Result<FileRow> {
        let a = self.archive(item.archive)?;
        read(&a.files)
            .get(item.file as usize)
            .cloned()
            .ok_or_else(|| AppError::input("That attachment is no longer in the library."))
    }

    pub fn file_line(&self, item: FileItem) -> Result<FileLine> {
        let f = self.file_row(item)?;
        let l = self.line(Item { archive: item.archive, id: f.message }, 1)?;
        Ok(FileLine {
            archive: item.archive,
            file: item.file,
            message: f.message,
            idx: f.idx,
            risk: crate::core::danger::risk(&f.name, None),
            name: f.name.into(),
            size: f.size,
            sort: f.sort,
            inline: f.flags & INLINE != 0,
            is_message: f.flags & MESSAGE != 0,
            date: l.date,
            from: l.from,
            subject: l.subject,
        })
    }
}

// ---- People and copies -------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Writer {
    pub key: String,
    pub name: String,
    pub address: String,
    pub letters: u32,
    pub first: i64,
    pub last: i64,
    /// Letters in each month from the start of the timeline.
    pub months: Vec<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    /// The first month, as year * 12 + month - 1.
    pub start: i32,
    pub months: Vec<u32>,
    pub writers: Vec<Writer>,
    pub people: usize,
    /// Letters by weekday (from Monday) and hour, in the reader's own time.
    pub hours: Vec<[u32; 24]>,
}

impl Shelf<'_> {
    /// Counts letters by month, writer and hour. `among` leaves only the letters of a search.
    pub fn timeline(&self, archive: Option<i64>, among: Option<&HashSet<Item>>, who: &str, zone: i16) -> Timeline {
        let mut start = i32::MAX;
        let mut end = i32::MIN;
        struct Tally {
            name: String,
            address: String,
            months: HashMap<i32, u32>,
            letters: u32,
            first: i64,
            last: i64,
        }
        let mut people: HashMap<String, Tally> = HashMap::new();
        let mut all: HashMap<i32, u32> = HashMap::new();
        let mut hours = vec![[0u32; 24]; 7];
        for a in self.archives.iter().filter(|a| archive.is_none_or(|x| x == a.id)) {
            let known = read(&a.people);
            let mut mine: HashMap<u32, (HashMap<i32, u32>, u32, i64, i64)> = HashMap::new();
            for (i, r) in read(&a.rows).iter().enumerate().filter(|(_, r)| r.date != NO_DATE && matches!(r.kind, 0 | 5)) {
                if among.is_some_and(|x| !x.contains(&Item { archive: a.id, id: i as u32 + 1 })) {
                    continue;
                }
                // The clock where the letter was written tells more than the reader's own.
                let c = dates::civil(r.date, r.zone.unwrap_or(zone));
                let m = c.year * 12 + c.month as i32 - 1;
                start = start.min(m);
                end = end.max(m);
                *all.entry(m).or_default() += 1;
                hours[(c.weekday as usize + 6) % 7][c.hour as usize] += 1;
                let t = mine.entry(r.person).or_insert((HashMap::new(), 0, i64::MAX, i64::MIN));
                *t.0.entry(m).or_default() += 1;
                t.1 += 1;
                t.2 = t.2.min(r.date);
                t.3 = t.3.max(r.date);
            }
            for (id, (months, letters, first, last)) in mine {
                let Some(p) = known.get(id as usize).filter(|p| !p.label().is_empty()) else { continue };
                let t = people.entry(p.key()).or_insert_with(|| Tally {
                    name: p.name.to_string(),
                    address: p.address.to_string(),
                    months: HashMap::new(),
                    letters: 0,
                    first: i64::MAX,
                    last: i64::MIN,
                });
                for (m, n) in months {
                    *t.months.entry(m).or_default() += n;
                }
                t.letters += letters;
                t.first = t.first.min(first);
                t.last = t.last.max(last);
            }
        }
        if start > end {
            return Timeline { start: 0, months: vec![], writers: vec![], people: 0, hours };
        }
        // One letter with a silly date must not stretch the picture over a century.
        let total: u32 = all.values().sum();
        let mut order: Vec<_> = all.iter().map(|(m, n)| (*m, *n)).collect();
        order.sort_unstable();
        if end - start > 600 {
            let cut = total / 200;
            let mut sum = 0;
            start = order
                .iter()
                .find(|(_, n)| {
                    sum += n;
                    sum > cut
                })
                .map_or(start, |x| x.0);
            sum = 0;
            end = order
                .iter()
                .rev()
                .find(|(_, n)| {
                    sum += n;
                    sum > cut
                })
                .map_or(end, |x| x.0);
        }
        let spread = |m: &HashMap<i32, u32>| (start..=end).map(|x| m.get(&x).copied().unwrap_or(0)).collect::<Vec<_>>();
        let low = who.trim().to_lowercase();
        let count = people.len();
        let mut writers: Vec<(String, Tally)> = people
            .into_iter()
            .filter(|(k, t)| low.is_empty() || k.contains(&low) || t.name.to_lowercase().contains(&low))
            .collect();
        writers.sort_by(|a, b| b.1.letters.cmp(&a.1.letters).then_with(|| a.0.cmp(&b.0)));
        writers.truncate(400);
        Timeline {
            start,
            months: spread(&all),
            people: count,
            hours,
            writers: writers
                .into_iter()
                .map(|(key, t)| Writer {
                    key,
                    months: spread(&t.months),
                    name: t.name,
                    address: t.address,
                    letters: t.letters,
                    first: t.first,
                    last: t.last,
                })
                .collect(),
        }
    }

    /// Letters stored more than once, as groups of at least two.
    pub fn copy_groups(&self) -> Vec<(bool, Vec<Item>)> {
        let mut same: HashMap<u64, Vec<Item>> = HashMap::new();
        let mut ids: HashMap<u64, Vec<(Item, u64)>> = HashMap::new();
        for a in &self.archives {
            for (i, r) in read(&a.rows).iter().enumerate() {
                let item = Item { archive: a.id, id: i as u32 + 1 };
                same.entry(r.print).or_default().push(item);
                if r.mid != 0 {
                    ids.entry(r.mid).or_default().push((item, r.print));
                }
            }
        }
        let mut out: Vec<(bool, Vec<Item>)> = same.into_values().filter(|g| g.len() > 1).map(|g| (true, g)).collect();
        // The same message id with different content: worth a look, never called a copy.
        for g in ids.into_values().filter(|g| g.len() > 1) {
            let mut seen = HashSet::new();
            let one_each: Vec<Item> = g.into_iter().filter(|(_, p)| seen.insert(*p)).map(|x| x.0).collect();
            if one_each.len() > 1 {
                out.push((false, one_each));
            }
        }
        for g in &mut out {
            g.1.sort_unstable_by_key(|i| (i.archive, i.id));
        }
        out.sort_unstable_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.len().cmp(&a.1.len()))
                .then_with(|| (a.1[0].archive, a.1[0].id).cmp(&(b.1[0].archive, b.1[0].id)))
        });
        out
    }
}
