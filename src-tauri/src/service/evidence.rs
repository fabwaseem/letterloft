// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Cases: letters collected with checksums, a log in which later changes show, and a
//! package of numbered pages with a report. It records what was done. It certifies nothing.
use super::archive::read;
use super::export::{Job, Outcome, Result2, hash_file, print_letter, row, size, stamp, tinted};
use super::search::Item;
use super::{App, now};
use crate::core::flow::Text;
use crate::core::mapi::Want;
use crate::core::paper::{BLUE, Fonts, Look, Paper, RED};
use crate::core::{dates, mail::one_line, names, rfc822};
use crate::error::{AppError, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseLine {
    pub id: i64,
    pub name: String,
    pub reference: String,
    pub created: i64,
    pub letters: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseFacts {
    pub name: String,
    #[serde(default)]
    pub reference: String,
    #[serde(default)]
    pub examiner: String,
    #[serde(default)]
    pub notes: String,
    /// Stands before every page number.
    #[serde(default)]
    pub prefix: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseItem {
    pub id: i64,
    pub archive: i64,
    pub message: u32,
    pub note: String,
    pub added: i64,
    pub subject: String,
    pub sender: String,
    pub date: Option<i64>,
    /// Minutes from UTC where it was written, while its archive is there.
    pub zone: Option<i16>,
    pub place: String,
    pub sha256: String,
    /// The archive is still in the library.
    pub available: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseSource {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub hashed: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub at: i64,
    pub action: String,
    pub detail: String,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Case {
    pub id: i64,
    pub created: i64,
    #[serde(flatten)]
    pub facts: CaseFacts,
    pub items: Vec<CaseItem>,
    pub sources: Vec<CaseSource>,
    pub log: Vec<LogLine>,
    /// Every line of the log still fits the one before it.
    pub log_intact: bool,
}

fn link(previous: &str, at: i64, action: &str, detail: &str) -> String {
    let mut h = Sha256::new();
    for part in [previous, &at.to_string(), action, detail] {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part);
    }
    rfc822::hex(&h.finalize())
}

fn note_down(c: &Connection, case: i64, action: &str, detail: &str) -> Result<()> {
    let previous: String = c
        .query_row("SELECT hash FROM case_log WHERE case_id = ?1 ORDER BY id DESC LIMIT 1", [case], |r| r.get(0))
        .optional()?
        .unwrap_or_default();
    let at = now();
    c.execute(
        "INSERT INTO case_log (case_id, at, action, detail, previous, hash) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![case, at, action, detail, previous, link(&previous, at, action, detail)],
    )?;
    Ok(())
}

fn tidy(f: &CaseFacts) -> Result<CaseFacts> {
    let name = one_line(&f.name, 120);
    if name.is_empty() {
        return Err(AppError::input("Give the case a name."));
    }
    let prefix: String =
        f.prefix.trim().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).take(16).collect();
    Ok(CaseFacts {
        name,
        reference: one_line(&f.reference, 80),
        examiner: one_line(&f.examiner, 120),
        notes: f.notes.trim().chars().take(20_000).collect(),
        prefix,
    })
}

fn many(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

const NO_CASE: &str = "That case is not there any more.";
pub const STATEMENT: &str = "This report was made with Letterloft, a program that reads mail archives. It records what the program found and did, with checksums that let others repeat the comparison. It is not a legal certification, and nothing in it states that this material is authentic, complete or admissible in any court.";

impl App {
    pub fn cases(&self) -> Result<Vec<CaseLine>> {
        self.with_db(|c| {
            Ok(c.prepare_cached(
                "SELECT id, name, reference, created, (SELECT count(*) FROM case_items WHERE case_id = cases.id) FROM cases ORDER BY id DESC",
            )?
            .query_map([], |r| {
                Ok(CaseLine { id: r.get(0)?, name: r.get(1)?, reference: r.get(2)?, created: r.get(3)?, letters: r.get::<_, i64>(4)? as usize })
            })?
            .collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn cases_with(&self, item: Item) -> Result<Vec<i64>> {
        self.with_db(|c| {
            Ok(c.prepare_cached("SELECT case_id FROM case_items WHERE archive = ?1 AND message = ?2")?
                .query_map(params![item.archive, item.id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn case(&self, id: i64) -> Result<Case> {
        let archives = self.all();
        let known: Vec<i64> = archives.iter().map(|a| a.id).collect();
        let mut case = self.with_db(|c| {
            let (created, facts) = c
                .query_row("SELECT created, name, reference, examiner, notes, prefix FROM cases WHERE id = ?1", [id], |r| {
                    Ok((
                        r.get(0)?,
                        CaseFacts {
                            name: r.get(1)?,
                            reference: r.get(2)?,
                            examiner: r.get(3)?,
                            notes: r.get(4)?,
                            prefix: r.get(5)?,
                        },
                    ))
                })
                .optional()?
                .ok_or_else(|| AppError::input(NO_CASE))?;
            let items = c
                .prepare(
                    "SELECT id, archive, message, note, added, subject, sender, date, place, sha256 FROM case_items
                     WHERE case_id = ?1 ORDER BY date IS NULL, date, id",
                )?
                .query_map([id], |r| {
                    let (archive, message): (i64, i64) = (r.get(1)?, r.get(2)?);
                    Ok(CaseItem {
                        id: r.get(0)?,
                        archive,
                        message: message.unsigned_abs() as u32,
                        note: r.get(3)?,
                        added: r.get(4)?,
                        subject: r.get(5)?,
                        sender: r.get(6)?,
                        date: r.get(7)?,
                        zone: None,
                        place: r.get(8)?,
                        sha256: r.get(9)?,
                        available: message > 0 && known.contains(&archive),
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            let sources = c
                .prepare("SELECT path, size, sha256, hashed FROM case_sources WHERE case_id = ?1 ORDER BY path")?
                .query_map([id], |r| {
                    Ok(CaseSource { path: r.get(0)?, size: r.get::<_, i64>(1)? as u64, sha256: r.get(2)?, hashed: r.get(3)? })
                })?
                .collect::<rusqlite::Result<_>>()?;
            let mut log = vec![];
            let mut log_intact = true;
            let mut before = String::new();
            let mut q = c.prepare("SELECT at, action, detail, previous, hash FROM case_log WHERE case_id = ?1 ORDER BY id")?;
            let mut r = q.query([id])?;
            while let Some(x) = r.next()? {
                let l = LogLine { at: x.get(0)?, action: x.get(1)?, detail: x.get(2)?, hash: x.get(4)? };
                let previous: String = x.get(3)?;
                log_intact &= previous == before && l.hash == link(&previous, l.at, &l.action, &l.detail);
                before.clone_from(&l.hash);
                log.push(l);
            }
            Ok(Case { id, created, facts, items, sources, log, log_intact })
        })?;
        for i in case.items.iter_mut().filter(|i: &&mut CaseItem| i.available) {
            let a = archives.iter().find(|a| a.id == i.archive);
            i.zone = a.and_then(|a| super::archive::read(&a.rows).get((i.message as usize).wrapping_sub(1)).and_then(|r| r.zone));
        }
        Ok(case)
    }

    pub fn new_case(&self, f: &CaseFacts) -> Result<i64> {
        let f = tidy(f)?;
        self.with_db(|c| {
            let t = c.transaction()?;
            t.execute(
                "INSERT INTO cases (name, reference, examiner, notes, prefix, created) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![f.name, f.reference, f.examiner, f.notes, f.prefix, now()],
            )?;
            let id = t.last_insert_rowid();
            note_down(&t, id, "Case opened", &format!("{} with Letterloft {}", f.name, env!("CARGO_PKG_VERSION")))?;
            t.commit()?;
            Ok(id)
        })
    }

    pub fn change_case(&self, id: i64, f: &CaseFacts) -> Result<()> {
        let f = tidy(f)?;
        let old = self.case(id)?.facts;
        let changed: Vec<&str> = [
            ("name", old.name != f.name),
            ("reference", old.reference != f.reference),
            ("examiner", old.examiner != f.examiner),
            ("notes", old.notes != f.notes),
            ("page prefix", old.prefix != f.prefix),
        ]
        .iter()
        .filter(|x| x.1)
        .map(|x| x.0)
        .collect();
        if changed.is_empty() {
            return Ok(());
        }
        self.with_db(|c| {
            let t = c.transaction()?;
            t.execute(
                "UPDATE cases SET name = ?2, reference = ?3, examiner = ?4, notes = ?5, prefix = ?6 WHERE id = ?1",
                params![id, f.name, f.reference, f.examiner, f.notes, f.prefix],
            )?;
            note_down(&t, id, "Details changed", &changed.join(", "))?;
            Ok(t.commit()?)
        })
    }

    pub fn delete_case(&self, id: i64) -> Result<()> {
        self.with_db(|c| Ok(c.execute("DELETE FROM cases WHERE id = ?1", [id])?)).map(|_| ())
    }

    pub fn add_to_case(self: &Arc<Self>, case: i64, items: Vec<Item>) -> Result<u32> {
        self.case(case)?;
        self.job(move |app, job| app.collect(case, &items, job))
    }

    pub fn collect(&self, case: i64, items: &[Item], job: &Job) -> Result2 {
        let mut out = Outcome::new(Path::new(""));
        for (n, item) in items.iter().enumerate() {
            if job.stopped() {
                break;
            }
            job.tell(self, n, items.len(), "Adding letters to the case");
            let r = self.eml(*item).and_then(|(b, _)| {
                Ok((rfc822::hex(&Sha256::digest(&b)), self.some_lines(&[*item])?.pop(), self.place_of(*item)?))
            });
            match r {
                Ok((sha, Some(l), place)) => {
                    let who = if l.address.is_empty() || l.address == l.from {
                        l.from.clone()
                    } else {
                        format!("{} <{}>", l.from, l.address)
                    };
                    let new = self.with_db(|c| {
                        let t = c.transaction()?;
                        let n = t.execute(
                            "INSERT OR IGNORE INTO case_items (case_id, archive, message, added, subject, sender, date, place, sha256)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                            params![case, item.archive, item.id, now(), l.subject, who, l.date, place, sha],
                        )?;
                        if n > 0 {
                            note_down(&t, case, "Letter added", &format!("“{}” from {place}, SHA-256 {sha}", l.subject))?;
                        }
                        t.commit()?;
                        Ok(n)
                    })?;
                    out.letters += new;
                    out.skipped_copies += 1 - new.min(1);
                }
                Ok(_) => {}
                Err(e) => out.fail(self.place_of(*item).unwrap_or_default(), e),
            }
        }
        // The archive files as they are on this day. The package compares them again.
        let now = self.case(case)?;
        let fresh: Vec<_> =
            self.case_files(&now).into_iter().filter(|f| !now.sources.iter().any(|s| s.path == names::shown(&f.0))).collect();
        if !job.stopped() && !fresh.is_empty() {
            let found = self.hash_files(fresh, job, "Taking a checksum of the archive")?;
            self.record_sources(&now, &found)?;
        }
        out.report_only();
        Ok(out)
    }

    /// Takes letters out of a case. The log keeps a note of it.
    pub fn remove_from_case(&self, case: i64, ids: &[i64]) -> Result<()> {
        self.with_db(|c| {
            let t = c.transaction()?;
            for id in ids {
                let s: Option<(String, String)> = t
                    .query_row("SELECT subject, sha256 FROM case_items WHERE id = ?1 AND case_id = ?2", [*id, case], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })
                    .optional()?;
                if let Some((subject, sha)) = s {
                    t.execute("DELETE FROM case_items WHERE id = ?1", [id])?;
                    note_down(&t, case, "Letter removed", &format!("“{subject}”, SHA-256 {sha}"))?;
                }
            }
            Ok(t.commit()?)
        })
    }

    pub fn note_on_item(&self, case: i64, id: i64, note: &str) -> Result<()> {
        let note = note.trim().chars().take(4000).collect::<String>();
        self.with_db(|c| {
            let t = c.transaction()?;
            let old: Option<(String, String)> = t
                .query_row("SELECT note, subject FROM case_items WHERE id = ?1 AND case_id = ?2", [id, case], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?;
            let Some((old, subject)) = old else { return Err(AppError::input("That letter is no longer in the case.")) };
            if old != note {
                t.execute("UPDATE case_items SET note = ?2 WHERE id = ?1", params![id, note])?;
                note_down(&t, case, "Note changed", &format!("on “{subject}”"))?;
            }
            Ok(t.commit()?)
        })
    }

    /// The files on disk that the letters of a case come from.
    fn case_files(&self, case: &Case) -> Vec<(PathBuf, i64)> {
        let mut out: BTreeMap<PathBuf, i64> = BTreeMap::new();
        for i in case.items.iter().filter(|i| i.available) {
            let Ok(a) = self.archive(i.archive) else { continue };
            let path = a.place(i.message).ok().and_then(|p| a.source().files.get(p.file as usize).map(|f| f.path.clone()));
            if let Some(p) = path {
                out.insert(p, a.id);
            }
        }
        out.into_iter().collect()
    }

    fn hash_sources(&self, case: &Case, job: &Job, doing: &str) -> Result<Vec<CaseSource>> {
        self.hash_files(self.case_files(case), job, doing)
    }

    fn hash_files(&self, files: Vec<(PathBuf, i64)>, job: &Job, doing: &str) -> Result<Vec<CaseSource>> {
        let total: u64 = files.iter().filter_map(|f| std::fs::metadata(&f.0).ok()).map(|m| m.len()).sum();
        let mut before = 0;
        let mut out = vec![];
        for (path, _) in files {
            // Megabytes, since a job counts in whole numbers that must stay small.
            let (sha256, len) = hash_file(&path, &|| job.stopped(), |at| {
                job.tell(self, ((before + at) >> 20) as usize, ((total >> 20) + 1) as usize, doing)
            })?;
            before += len;
            out.push(CaseSource { path: names::shown(&path), size: len, sha256, hashed: now() });
        }
        Ok(out)
    }

    pub fn check_sources(self: &Arc<Self>, case: i64) -> Result<u32> {
        let c = self.case(case)?;
        if c.items.is_empty() {
            return Err(AppError::input("Add letters to the case first."));
        }
        self.job(move |app, job| {
            let mut out = Outcome::new(Path::new(""));
            let found = app.hash_sources(&c, job, "Checking the archive files")?;
            for s in app.record_sources(&c, &found)? {
                out.fail(s, AppError::input("This file has changed since it was first checked for this case."));
            }
            out.files = found.len();
            out.report_only();
            Ok(out)
        })
    }

    /// Stores checksums the first time and compares them afterwards. Gives the files that
    /// are no longer the same.
    fn record_sources(&self, case: &Case, found: &[CaseSource]) -> Result<Vec<String>> {
        let mut changed = vec![];
        self.with_db(|c| {
            let t = c.transaction()?;
            for s in found {
                match case.sources.iter().find(|o| o.path == s.path) {
                    None => {
                        t.execute(
                            "INSERT OR REPLACE INTO case_sources (case_id, path, size, sha256, hashed) VALUES (?1, ?2, ?3, ?4, ?5)",
                            params![case.id, s.path, s.size as i64, s.sha256, s.hashed],
                        )?;
                        note_down(&t, case.id, "Archive file checked", &format!("{}, {} bytes, SHA-256 {}", s.path, s.size, s.sha256))?;
                    }
                    Some(o) if o.sha256 == s.sha256 => note_down(&t, case.id, "Archive file unchanged", &format!("{}, SHA-256 {}", s.path, s.sha256))?,
                    Some(_) => {
                        note_down(&t, case.id, "Archive file CHANGED", &format!("{}, SHA-256 is now {}", s.path, s.sha256))?;
                        changed.push(s.path.clone());
                    }
                }
            }
            Ok(t.commit()?)
        })?;
        Ok(changed)
    }

    pub fn package(self: &Arc<Self>, case: i64, to: PathBuf) -> Result<u32> {
        let c = self.case(case)?;
        if !c.items.iter().any(|i| i.available) {
            return Err(AppError::input("There are no letters in this case that can be exported.")
                .hint("Add letters, or open the archives they came from again."));
        }
        self.job(move |app, job| app.write_package(case, &to, job))
    }

    pub fn write_package(&self, id: i64, to: &Path, job: &Job) -> Result2 {
        let case = self.case(id)?;
        let title = if case.facts.reference.is_empty() { &case.facts.name } else { &case.facts.reference };
        let dir = names::folder(to, &format!("Evidence {} {}", names::safe(title, "case", 50), stamp()))?;
        let r = self.fill_package(&case, &dir, job);
        if r.is_err() {
            // Made for this package alone; half of one would only mislead.
            let _ = std::fs::remove_dir_all(&dir);
        }
        r
    }

    fn fill_package(&self, case: &Case, dir: &Path, job: &Job) -> Result2 {
        let id = case.id;
        let mut out = Outcome::new(dir);
        let first = self.hash_sources(case, job, "Checking the archive files")?;
        let mut changed = self.record_sources(case, &first)?;
        let prefix = if case.facts.prefix.is_empty() { String::new() } else { case.facts.prefix.clone() };
        let letters = dir.join("Letters");
        std::fs::create_dir(&letters)?;
        let mut sums: Vec<(String, String)> = vec![];
        let mut listed: Vec<(usize, &CaseItem, String, String, String)> = vec![];
        let mut fonts = Fonts::default();
        let sheet = self.settings().paper;
        let foot = format!(
            "{}{}",
            one_line(&case.facts.name, 80),
            if case.facts.reference.is_empty() { String::new() } else { format!(", {}", case.facts.reference) }
        );
        let mut page = 1u32;
        const PART: usize = 300;
        let parts = case.items.len().div_ceil(PART);
        for (n, part) in case.items.chunks(PART).enumerate() {
            let name = if parts > 1 { format!("Pages, part {} of {parts}.pdf", n + 1) } else { "Pages.pdf".into() };
            let mut p = Paper::new(&mut fonts, sheet, &format!("{} – pages", case.facts.name), &foot);
            p.number(&prefix, page);
            let mut any = false;
            for (i, it) in part.iter().enumerate() {
                if job.stopped() {
                    return Err(AppError::cancelled());
                }
                let no = n * PART + i + 1;
                job.tell(self, no, case.items.len(), "Writing letters");
                let item = Item { archive: it.archive, id: it.message };
                let read = if it.available {
                    self.eml(item).and_then(|e| Ok((e, self.mail(item, Want::Everything)?)))
                } else {
                    Err(AppError::input("Its archive is no longer in the library."))
                };
                let ((bytes, original), m) = match read {
                    Ok(x) => x,
                    Err(e) => {
                        out.fail(format!("Letter {no}: {}", it.subject), e);
                        continue;
                    }
                };
                let sha = rfc822::hex(&Sha256::digest(&bytes));
                if sha != it.sha256 {
                    out.fail(
                        format!("Letter {no}: {}", it.subject),
                        AppError::input(
                            "Its checksum is not the one noted when it was added. The archive file may have changed.",
                        ),
                    );
                }
                out.rebuilt += usize::from(!original);
                let (mut f, path) =
                    names::create(&letters, &format!("{no:05} {}.eml", names::safe(&it.subject, "No subject", 70)))?;
                f.write_all(&bytes)?;
                drop(f);
                super::letters::mark(&path, m.when());
                let file =
                    format!("Letters{}{}", std::path::MAIN_SEPARATOR, path.file_name().unwrap_or_default().to_string_lossy());
                sums.push((sha.clone(), file.clone()));
                if any {
                    p.turn();
                }
                any = true;
                let from = p.label(p.page());
                let label = format!("Letter {no} of {}, SHA-256 {sha}", case.items.len());
                print_letter(&mut p, item, &m, &it.place, Some(&label));
                let to = p.label(p.page());
                listed.push((no, it, from, to, file));
                out.letters += 1;
                out.files += 1;
                out.bytes += bytes.len() as u64;
            }
            if any {
                let (b, pages) = p.finish().map_err(|e| AppError::internal("The PDF could not be made.").detail(e))?;
                page += pages as u32;
                out.bytes += b.len() as u64;
                sums.push((rfc822::hex(&Sha256::digest(&b)), name.clone()));
                std::fs::write(dir.join(&name), b)?;
                out.files += 1;
            }
        }
        // The archives once more, to show that making this package did not touch them.
        let again = self.hash_sources(case, job, "Checking the archive files again")?;
        for s in &again {
            if first.iter().any(|f| f.path == s.path && f.sha256 != s.sha256) && !changed.contains(&s.path) {
                changed.push(s.path.clone());
            }
        }
        for c in &changed {
            out.fail(c.clone(), AppError::input("This archive file has changed since it was first checked for this case."));
        }
        self.with_db(|c| {
            let pages = (page - 1) as usize;
            note_down(
                c,
                id,
                "Package written",
                &format!("{} on {} to {}", many(out.letters, "letter"), many(pages, "page"), out.folder),
            )
        })?;
        let now_case = self.case(id)?;
        let items: Vec<Item> =
            case.items.iter().filter(|i| i.available).map(|i| Item { archive: i.archive, id: i.message }).collect();
        let copies = self.copies_of(&items);
        let also = |i: &CaseItem| -> String {
            let all = copies.get(&Item { archive: i.archive, id: i.message });
            all.into_iter().flatten().take(20).filter_map(|c| self.place_of(*c).ok()).collect::<Vec<_>>().join("; ")
        };
        let gone = self.missing_for_case(&items)?;
        let altered = self.altered(Some(&items.iter().copied().collect()), job)?;

        let mut manifest = vec![];
        manifest.extend_from_slice(b"\xEF\xBB\xBF");
        row(
            &mut manifest,
            &[
                "Letter",
                "First page",
                "Last page",
                "Date",
                "From",
                "Subject",
                "Kept in",
                "File",
                "SHA-256",
                "Note",
                "Copies also in",
            ],
        )?;
        for (no, it, from, to, file) in &listed {
            let date = it.date.map_or_else(String::new, |d| dates::iso(d, None));
            row(
                &mut manifest,
                &[&no.to_string(), from, to, &date, &it.sender, &it.subject, &it.place, file, &it.sha256, &it.note, &also(it)],
            )?;
        }
        let mut log = vec![];
        log.extend_from_slice(b"\xEF\xBB\xBF");
        row(&mut log, &["Time (UTC)", "What", "Detail", "Chain SHA-256"])?;
        for l in &now_case.log {
            row(&mut log, &[&dates::iso(l.at, None), &l.action, &l.detail, &l.hash])?;
        }
        let mut lost = vec![];
        let report = self.report(
            &now_case,
            &listed,
            &again,
            &changed,
            &out,
            page as usize - 1,
            &mut fonts,
            &foot,
            &gone,
            &altered,
            &mut lost,
            job,
        )?;
        let mut last = vec![("Letters.csv", manifest), ("Log.csv", log), ("Report.pdf", report)];
        if !gone.is_empty() {
            last.push(("Missing letters.csv", lost));
        }
        for (name, b) in last {
            sums.push((rfc822::hex(&Sha256::digest(&b)), name.into()));
            out.bytes += b.len() as u64;
            out.files += 1;
            std::fs::write(dir.join(name), b)?;
        }
        // The usual form of such lists, which `sha256sum -c` and other tools can check.
        let mut f = BufWriter::new(std::fs::File::create_new(dir.join("Checksums.txt"))?);
        for (sha, name) in sums {
            writeln!(f, "{sha} *{}", name.replace('\\', "/"))?;
        }
        f.flush()?;
        out.files += 1;
        out.report()?;
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn report(
        &self,
        case: &Case,
        listed: &[(usize, &CaseItem, String, String, String)],
        sources: &[CaseSource],
        changed: &[String],
        out: &Outcome,
        pages: usize,
        fonts: &mut Fonts,
        foot: &str,
        gone: &[super::missing::Gone],
        altered: &super::missing::Altered,
        lost: &mut Vec<u8>,
        job: &Job,
    ) -> Result<Vec<u8>> {
        let mut p = Paper::new(fonts, self.settings().paper, &format!("{} – report", case.facts.name), foot);
        let look = Look::plain();
        let small = Look { color: crate::core::paper::INK, ..Look::small() };
        let t = |s: &str| Text::plain(s);
        p.airmail();
        p.gap(20.0);
        p.mark("Summary");
        p.line("Report on selected letters", &Look::small());
        p.gap(2.0);
        p.line(&case.facts.name, &Look::heading(22.0));
        p.gap(12.0);
        p.fact("Reference", &t(&case.facts.reference), &look);
        p.fact("Examiner", &t(&case.facts.examiner), &look);
        p.fact("Case opened", &t(&dates::long(case.created, Some(0))), &look);
        p.fact("Report made", &t(&dates::long(now(), Some(0))), &look);
        p.fact("Made with", &t(&format!("Letterloft {}", env!("CARGO_PKG_VERSION"))), &look);
        p.fact("Contents", &t(&format!("{} on {}", many(listed.len(), "letter"), many(pages, "numbered page"))), &look);
        p.gap(10.0);
        p.line(STATEMENT, &Look { size: 9.0, ..Look::plain() });
        if !case.facts.notes.is_empty() {
            p.gap(14.0);
            p.line("Notes", &Look::heading(13.0));
            p.gap(4.0);
            p.line(&case.facts.notes, &Look::letter());
        }
        p.gap(16.0);
        p.need(60.0);
        p.mark("Archive files");
        p.line("Archive files", &Look::heading(13.0));
        p.gap(4.0);
        p.line(
            "Each file was opened for reading only. Its checksum was taken before and after the letters were written out.",
            &Look::small(),
        );
        p.gap(4.0);
        for s in sources {
            p.need(44.0);
            let ok = !changed.contains(&s.path);
            p.line(&s.path, &Look { bold: true, ..Look::plain() });
            p.line(&format!("SHA-256 {}", s.sha256), &Look::mono());
            let state = tinted(&[
                (&format!("{} ({} bytes). ", size(s.size), s.size), None, false),
                (
                    if ok { "The same before and after." } else { "CHANGED since it was first checked for this case." },
                    Some(if ok { BLUE } else { RED }),
                    true,
                ),
            ]);
            p.text(&state, &small, 0.0, 0.0, None);
            p.gap(8.0);
        }
        p.gap(8.0);
        p.need(80.0);
        p.mark("Letters");
        p.line("Letters", &Look::heading(13.0));
        p.gap(4.0);
        let explain = if out.rebuilt > 0 {
            "The checksum is that of the EML file in the folder “Letters”. Letters from MBOX and EML archives are the archive's own bytes. Outlook archives do not hold letters in this form, so theirs were rebuilt from the parts Outlook stored, always in the same way."
        } else {
            "The checksum is that of the EML file in the folder “Letters”, which holds the archive's own bytes."
        };
        p.line(explain, &Look::small());
        p.gap(6.0);
        let mut rows = vec![["No.", "Pages", "Date (UTC)", "From", "Subject and checksum"].map(t).to_vec()];
        for (no, it, from, to, _) in listed {
            let date = it.date.map_or_else(|| "No date".into(), |d| dates::iso(d, None)[..16].replace('T', " "));
            let range = if from == to { from.clone() } else { format!("{from} to {to}") };
            let mut last = tinted(&[(&it.subject, None, true), ("\n", None, false), (&it.sha256, Some([96, 100, 108]), false)]);
            if !it.note.is_empty() {
                last.push(
                    &format!("\nNote: {}", it.note),
                    &crate::core::flow::Style { scale: 1.0, italic: true, ..Default::default() },
                );
            }
            rows.push(vec![t(&no.to_string()), t(&range), t(&date), t(&it.sender), last]);
        }
        p.table(&rows, &[0.5, 1.5, 1.35, 2.2, 4.6], &Look { size: 8.0, ..Look::plain() }, true);
        if out.failures > 0 {
            p.gap(18.0);
            p.need(60.0);
            p.mark("Not as expected");
            p.line("Not as expected", &Look::heading(13.0));
            p.gap(4.0);
            for f in out.every_failure().take(500) {
                p.text(&tinted(&[(&f.what, None, true), (&format!("  {}", f.why), None, false)]), &look, 0.0, 0.0, None);
                p.gap(3.0);
            }
        }
        if !gone.is_empty() {
            p.gap(18.0);
            p.need(90.0);
            p.mark("Missing letters");
            p.line("Missing letters of these conversations", &Look::heading(13.0));
            p.gap(4.0);
            self.print_missing(&mut p, gone, lost, job)?;
        }
        if !altered.quotes.is_empty() {
            p.gap(18.0);
            p.need(90.0);
            p.mark("Quotes that differ");
            p.line("Quotes that differ from the letter", &Look::heading(13.0));
            p.gap(4.0);
            p.line("These letters quote another one with different words. That can have harmless reasons, such as a corrected typing error. Parts that were only left out are not listed.", &Look::small());
            for q in &altered.quotes {
                p.gap(8.0);
                p.need(50.0);
                let day = |l: &super::search::Line| l.date.map_or_else(|| "unknown date".into(), |d| dates::long(d, l.zone));
                p.line(
                    &format!(
                        "“{}” by {}, {}, as quoted by {}, {}",
                        q.original.subject,
                        q.original.from,
                        day(&q.original),
                        q.quoted_in.from,
                        day(&q.quoted_in)
                    ),
                    &look,
                );
                for c in &q.changes {
                    let (was, now) = (
                        if c.was.is_empty() { "nothing" } else { &c.was },
                        if c.quoted.is_empty() { "nothing" } else { &c.quoted },
                    );
                    p.text(
                        &tinted(&[
                            ("… ", None, false),
                            (&c.before, None, false),
                            (" [letter: ", None, false),
                            (was, Some(BLUE), true),
                            ("; quote: ", None, false),
                            (now, Some(RED), true),
                            ("] ", None, false),
                            (&c.after, None, false),
                            (" …", None, false),
                        ]),
                        &small,
                        14.0,
                        0.0,
                        None,
                    );
                    p.gap(3.0);
                }
            }
        }
        // Anything the archives hold but could not give is said plainly.
        let mut lines = vec![];
        for a in self.all().iter().filter(|a| case.items.iter().any(|i| i.archive == a.id)) {
            let n = a.problems.load(std::sync::atomic::Ordering::Relaxed);
            lines.push(format!(
                "{}: {} read, {} noted while reading.",
                read(&a.name),
                many(read(&a.rows).len(), "letter"),
                many(n as usize, "problem")
            ));
        }
        p.gap(18.0);
        p.need(60.0);
        p.mark("Completeness");
        p.line("Completeness of the archives", &Look::heading(13.0));
        p.gap(4.0);
        p.line(&lines.join("\n"), &look);
        p.gap(18.0);
        p.need(60.0);
        p.mark("Log");
        p.line("Log", &Look::heading(13.0));
        p.gap(4.0);
        p.line(
            if case.log_intact {
                "Times are in UTC. Each line's checksum covers the line before it, so a later change to the log would show. The chain was checked and is whole."
            } else {
                "Times are in UTC. Each line's checksum covers the line before it. THE CHAIN IS BROKEN: this log was changed outside Letterloft."
            },
            &Look::small(),
        );
        p.gap(6.0);
        let mut rows = vec![["Time", "What", "Detail"].map(t).to_vec()];
        for l in &case.log {
            rows.push(vec![t(&dates::iso(l.at, None).replace('T', " ").replace('Z', "")), t(&l.action), t(&l.detail)]);
        }
        p.table(&rows, &[1.6, 1.6, 6.0], &Look { size: 8.0, ..Look::plain() }, true);
        p.finish().map(|x| x.0).map_err(|e| AppError::internal("The report could not be made.").detail(e))
    }
}
