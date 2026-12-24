// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! One opened archive: its small facts in memory for speed, its words on disk.
use crate::core::danger::Sort;
use crate::core::source::{FileEntry, FileKind, Place, Source};
use crate::db::{self, Index};
use crate::error::{AppError, Result};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// The date of a letter that has none.
pub const NO_DATE: i64 = i64::MIN;

pub mod flag {
    pub const FILES: u8 = 1;
    pub const UNREAD: u8 = 2;
    pub const IMPORTANT: u8 = 4;
    pub const RISKY: u8 = 8;
    pub const ENCRYPTED: u8 = 16;
    pub const PROBLEM: u8 = 32;
    pub const RECOVERED: u8 = 64;
}

/// Everything needed to filter, sort and count a million letters without touching the disk.
/// A letter's id is its position in the list plus one.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub date: i64,
    /// Equal for copies of one message; see `Mail::fingerprint`.
    pub print: u64,
    /// The message id, hashed, or zero.
    pub mid: u64,
    pub folder: u32,
    pub person: u32,
    pub thread: u32,
    pub size: u32,
    pub kind: u8,
    pub flags: u8,
    /// Minutes from UTC where the letter was written, when it says so.
    pub zone: Option<i16>,
}

pub const INLINE: u8 = 1;
pub const MESSAGE: u8 = 2;
pub const RISK: u8 = 4;

#[derive(Debug, Clone)]
pub struct FileRow {
    pub message: u32,
    pub idx: u32,
    pub sort: Sort,
    pub flags: u8,
    pub size: u64,
    pub name: Box<str>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Default)]
pub struct Person {
    pub address: Box<str>,
    pub name: Box<str>,
}
impl Person {
    pub fn label(&self) -> &str {
        if self.name.is_empty() { &self.address } else { &self.name }
    }
    /// The same for one person in every archive.
    pub fn key(&self) -> String {
        if self.address.is_empty() { self.name.to_lowercase() } else { self.address.to_lowercase() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Waiting,
    /// Letters are being read.
    Reading,
    /// Letters are ready; the words inside attachments are still being read.
    Attachments,
    Ready,
    /// Stopped part way, and can go on.
    Paused,
    Failed,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub stage: Stage,
    pub done: u64,
    pub total: u64,
    /// True when `done` and `total` are bytes rather than letters or files.
    pub bytes: bool,
    pub error: Option<AppError>,
}

pub struct Archive {
    pub id: i64,
    pub name: RwLock<String>,
    pub path: RwLock<PathBuf>,
    pub sample: bool,
    pub index: Index,
    pub source: RwLock<Arc<Source>>,
    pub rows: RwLock<Vec<Row>>,
    pub files: RwLock<Vec<FileRow>>,
    pub folders: RwLock<Vec<Folder>>,
    pub people: RwLock<Vec<Person>>,
    pub status: Mutex<Status>,
    pub stop: AtomicBool,
    /// Set when the archive is being removed.
    pub removed: AtomicBool,
    pub problems: AtomicU64,
}

pub fn read<T>(l: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}
pub fn write<T>(l: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(std::sync::PoisonError::into_inner)
}
pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveInfo {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub sample: bool,
    pub format: String,
    pub size: u64,
    pub letters: usize,
    pub files: usize,
    pub problems: u64,
    pub first: Option<i64>,
    pub last: Option<i64>,
    pub status: Status,
    /// The file is not where it was.
    pub missing: bool,
    /// The file changed since it was read.
    pub changed: bool,
    pub folders: Vec<FolderInfo>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    #[serde(flatten)]
    pub folder: Folder,
    pub letters: usize,
}

pub fn modified(m: &std::fs::Metadata) -> Option<i64> {
    let t = m.modified().ok()?;
    Some(match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    })
}

impl Archive {
    pub fn open(id: i64, name: String, path: PathBuf, sample: bool, index: PathBuf) -> Result<Self> {
        let index = Index::open(index)?;
        let a = Self {
            id,
            name: RwLock::new(name),
            path: RwLock::new(path),
            sample,
            index,
            source: RwLock::new(Arc::new(Source::new(vec![]))),
            rows: RwLock::default(),
            files: RwLock::default(),
            folders: RwLock::default(),
            people: RwLock::default(),
            status: Mutex::new(Status { stage: Stage::Waiting, done: 0, total: 0, bytes: false, error: None }),
            stop: AtomicBool::new(false),
            removed: AtomicBool::new(false),
            problems: AtomicU64::new(0),
        };
        a.load()?;
        Ok(a)
    }

    /// Reads everything kept in memory back from the index.
    pub fn load(&self) -> Result<()> {
        self.index.with(|c| {
            let version = db::get_meta(c, "version")?.and_then(|v| v.parse().ok());
            let stage = db::get_meta(c, "stage")?;
            let stage = match (version, stage.as_deref()) {
                (Some(db::INDEX_VERSION), Some("ready")) => Stage::Ready,
                (Some(db::INDEX_VERSION), Some("attachments" | "reading")) => Stage::Paused,
                (Some(_), Some("failed")) => Stage::Failed,
                _ => Stage::Waiting,
            };
            let n: i64 = c.query_row("SELECT count(*) FROM problems", [], |r| r.get(0))?;
            self.problems.store(n as u64, Ordering::Relaxed);
            *write(&self.rows) = load_rows(c)?;
            *write(&self.folders) = c
                .prepare("SELECT id, parent, name, path FROM folders ORDER BY id")?
                .query_map([], |r| Ok(Folder { id: r.get(0)?, parent: r.get(1)?, name: r.get(2)?, path: r.get(3)? }))?
                .collect::<rusqlite::Result<_>>()?;
            *write(&self.people) = c
                .prepare("SELECT address, name FROM people ORDER BY id")?
                .query_map([], |r| Ok(Person { address: r.get::<_, String>(0)?.into(), name: r.get::<_, String>(1)?.into() }))?
                .collect::<rusqlite::Result<_>>()?;
            *write(&self.files) = c
                .prepare("SELECT message, idx, sort, flags, size, name FROM attachments ORDER BY id")?
                .query_map([], |r| {
                    Ok(FileRow {
                        message: r.get(0)?,
                        idx: r.get(1)?,
                        sort: Sort::from_u8(r.get(2)?),
                        flags: r.get(3)?,
                        size: r.get::<_, i64>(4)? as u64,
                        name: r.get::<_, String>(5)?.into(),
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            *write(&self.source) = Arc::new(Source::new(self.stored_files(c)?));
            lock(&self.status).stage = stage;
            Ok(())
        })
    }

    fn stored_files(&self, c: &Connection) -> Result<Vec<FileEntry>> {
        let root = read(&self.path).clone();
        Ok(c.prepare("SELECT path, kind FROM files ORDER BY id")?
            .query_map([], |r| {
                let rel: String = r.get(0)?;
                // The archive's own file is stored as an empty path, so it can be moved.
                let path = if rel.is_empty() { root.clone() } else { root.join(rel) };
                Ok(FileEntry { path, kind: FileKind::from_code(r.get(1)?) })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Points the archive at a new place on disk.
    pub fn relocate(&self, path: &Path) -> Result<()> {
        *write(&self.path) = path.to_owned();
        let files = self.index.with(|c| self.stored_files(c))?;
        *write(&self.source) = Arc::new(Source::new(files));
        Ok(())
    }

    pub fn source(&self) -> Arc<Source> {
        read(&self.source).clone()
    }

    pub fn place(&self, message: u32) -> Result<Place> {
        self.index.with(|c| {
            Ok(c.prepare_cached("SELECT file, at, len FROM messages WHERE id = ?1")?.query_row([message], |r| {
                Ok(Place { file: r.get(0)?, at: r.get::<_, i64>(1)? as u64, len: r.get::<_, i64>(2)? as u64 })
            })?)
        })
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || self.removed.load(Ordering::Relaxed)
    }

    pub fn set_status(&self, stage: Stage, done: u64, total: u64, bytes: bool) {
        *lock(&self.status) = Status { stage, done, total, bytes, error: None };
    }

    pub fn info(&self) -> ArchiveInfo {
        let rows = read(&self.rows);
        let folders = read(&self.folders);
        let mut counts = vec![0usize; folders.len() + 1];
        let (mut first, mut last) = (i64::MAX, i64::MIN);
        for r in rows.iter() {
            if let Some(n) = counts.get_mut(r.folder as usize) {
                *n += 1;
            }
            if r.date != NO_DATE {
                first = first.min(r.date);
                last = last.max(r.date);
            }
        }
        let path = read(&self.path).clone();
        let (format, size, was) = self
            .index
            .with(|c| {
                let sum: (i64, Option<i64>) =
                    c.query_row("SELECT coalesce(sum(size), 0), max(modified) FROM files", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
                Ok((db::get_meta(c, "format")?.unwrap_or_default(), sum.0 as u64, sum.1))
            })
            .unwrap_or_default();
        let now = std::fs::metadata(&path);
        let status = lock(&self.status).clone();
        // For a folder of files only its presence is checked, to stay quick.
        let changed = now.as_ref().is_ok_and(|m| m.is_file() && was.is_some() && (m.len() != size || modified(m) != was));
        ArchiveInfo {
            id: self.id,
            name: read(&self.name).clone(),
            path: path.display().to_string(),
            sample: self.sample,
            format,
            size,
            letters: rows.len(),
            files: read(&self.files).iter().filter(|f| f.flags & INLINE == 0).count(),
            problems: self.problems.load(Ordering::Relaxed),
            first: (first != i64::MAX).then_some(first),
            last: (last != i64::MIN).then_some(last),
            missing: now.is_err(),
            changed: changed && matches!(status.stage, Stage::Ready | Stage::Paused),
            status,
            folders: folders
                .iter()
                .map(|f| FolderInfo { letters: counts.get(f.id as usize).copied().unwrap_or(0), folder: f.clone() })
                .collect(),
        }
    }

    /// The attachments of one letter, by position in `files`.
    pub fn files_of(&self, message: u32) -> std::ops::Range<usize> {
        let f = read(&self.files);
        let a = f.partition_point(|x| x.message < message);
        a..a + f[a..].partition_point(|x| x.message == message)
    }
}

fn load_rows(c: &Connection) -> Result<Vec<Row>> {
    let n: i64 = c.query_row("SELECT coalesce(max(id), 0) FROM messages", [], |r| r.get(0))?;
    let mut out = Vec::with_capacity(n.max(0) as usize);
    let mut q =
        c.prepare("SELECT date, print, mid, folder, person, thread, size, kind, flags, zone FROM messages ORDER BY id")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        out.push(Row {
            date: r.get::<_, Option<i64>>(0)?.unwrap_or(NO_DATE),
            print: r.get::<_, i64>(1)? as u64,
            mid: r.get::<_, i64>(2)? as u64,
            folder: r.get(3)?,
            person: r.get(4)?,
            thread: r.get(5)?,
            size: r.get(6)?,
            kind: r.get(7)?,
            flags: r.get(8)?,
            zone: r.get(9)?,
        });
    }
    Ok(out)
}
