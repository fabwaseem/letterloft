// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Two kinds of database: one for the library itself, and one index for each archive, so
//! that removing an archive is only deleting a file and damage never spreads.
use crate::error::Result;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Raised whenever the way archives are read changes enough to need reading them again.
pub const INDEX_VERSION: i64 = 1;

const LIBRARY: &[&str] = &["
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE archives (
  id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL, name TEXT NOT NULL, added INTEGER NOT NULL,
  sample INTEGER NOT NULL DEFAULT 0, position INTEGER NOT NULL DEFAULT 0);
CREATE TABLE stars (archive INTEGER NOT NULL REFERENCES archives ON DELETE CASCADE, message INTEGER NOT NULL,
  added INTEGER NOT NULL, PRIMARY KEY (archive, message)) WITHOUT ROWID;
CREATE TABLE searches (id INTEGER PRIMARY KEY, name TEXT NOT NULL, query TEXT NOT NULL, added INTEGER NOT NULL);
CREATE TABLE recent (query TEXT PRIMARY KEY, used INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE cases (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, reference TEXT NOT NULL DEFAULT '',
  examiner TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '', prefix TEXT NOT NULL DEFAULT '',
  created INTEGER NOT NULL);
CREATE TABLE case_sources (case_id INTEGER NOT NULL REFERENCES cases ON DELETE CASCADE, path TEXT NOT NULL,
  size INTEGER NOT NULL, modified INTEGER, sha256 TEXT NOT NULL, hashed INTEGER NOT NULL,
  PRIMARY KEY (case_id, path)) WITHOUT ROWID;
CREATE TABLE case_items (id INTEGER PRIMARY KEY, case_id INTEGER NOT NULL REFERENCES cases ON DELETE CASCADE,
  archive INTEGER NOT NULL, message INTEGER NOT NULL, note TEXT NOT NULL DEFAULT '', added INTEGER NOT NULL,
  subject TEXT NOT NULL, sender TEXT NOT NULL, date INTEGER, place TEXT NOT NULL, sha256 TEXT NOT NULL,
  UNIQUE (case_id, archive, message));
CREATE TABLE case_log (id INTEGER PRIMARY KEY, case_id INTEGER NOT NULL REFERENCES cases ON DELETE CASCADE,
  at INTEGER NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL, previous TEXT NOT NULL, hash TEXT NOT NULL);
"];

const ARCHIVE: &[&str] = &["
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE files (id INTEGER PRIMARY KEY, path TEXT NOT NULL, kind INTEGER NOT NULL, size INTEGER NOT NULL,
  modified INTEGER);
CREATE TABLE folders (id INTEGER PRIMARY KEY, parent INTEGER, name TEXT NOT NULL, path TEXT NOT NULL);
CREATE TABLE people (id INTEGER PRIMARY KEY, address TEXT NOT NULL, name TEXT NOT NULL);
CREATE TABLE messages (id INTEGER PRIMARY KEY, folder INTEGER NOT NULL, file INTEGER NOT NULL, at INTEGER NOT NULL,
  len INTEGER NOT NULL, kind INTEGER NOT NULL, flags INTEGER NOT NULL, date INTEGER, person INTEGER NOT NULL,
  size INTEGER NOT NULL, print INTEGER NOT NULL, mid INTEGER NOT NULL, thread INTEGER NOT NULL,
  zone INTEGER, opening INTEGER NOT NULL DEFAULT 0);
CREATE TABLE answers (message INTEGER NOT NULL, step INTEGER NOT NULL, hash INTEGER NOT NULL,
  PRIMARY KEY (message, step)) WITHOUT ROWID;
CREATE TABLE quotes (message INTEGER NOT NULL, n INTEGER NOT NULL, level INTEGER NOT NULL, name TEXT NOT NULL,
  address TEXT NOT NULL, subject TEXT NOT NULL, at INTEGER, or_at INTEGER, zone INTEGER, opening INTEGER NOT NULL,
  words INTEGER NOT NULL, PRIMARY KEY (message, n)) WITHOUT ROWID;
CREATE TABLE letters (id INTEGER PRIMARY KEY, subject TEXT NOT NULL, from_name TEXT NOT NULL, from_addr TEXT NOT NULL,
  recipients TEXT NOT NULL, preview TEXT NOT NULL, labels TEXT NOT NULL, zone INTEGER);
CREATE TABLE attachments (id INTEGER PRIMARY KEY, message INTEGER NOT NULL, idx INTEGER NOT NULL, name TEXT NOT NULL,
  mime TEXT NOT NULL, size INTEGER NOT NULL, sort INTEGER NOT NULL, flags INTEGER NOT NULL,
  state INTEGER NOT NULL DEFAULT 0);
CREATE INDEX attachments_message ON attachments (message);
CREATE TABLE links (message INTEGER NOT NULL, hash INTEGER NOT NULL);
CREATE TABLE problems (id INTEGER PRIMARY KEY, place TEXT NOT NULL, what TEXT NOT NULL, message INTEGER);
CREATE VIRTUAL TABLE fts USING fts5 (subject, sender, recipients, body, labels, files,
  content='', contentless_delete=0, tokenize='unicode61 remove_diacritics 2');
CREATE VIRTUAL TABLE fts_files USING fts5 (name, body, content='', contentless_delete=0,
  tokenize='unicode61 remove_diacritics 2');
"];

fn migrate(c: &mut Connection, steps: &[&str]) -> Result<()> {
    let at: usize = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?.max(0) as usize;
    for (i, step) in steps.iter().enumerate().skip(at) {
        let t = c.transaction()?;
        t.execute_batch(step)?;
        t.pragma_update(None, "user_version", i as i64 + 1)?;
        t.commit()?;
    }
    Ok(())
}

fn connect(path: &Path) -> Result<Connection> {
    let c = Connection::open(path)?;
    c.busy_timeout(std::time::Duration::from_secs(20))?;
    c.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY; PRAGMA cache_size = -32000;",
    )?;
    c.set_prepared_statement_cache_capacity(64);
    Ok(c)
}

pub fn library(path: &Path) -> Result<Connection> {
    let mut c = connect(path)?;
    migrate(&mut c, LIBRARY)?;
    Ok(c)
}

/// The index of one archive, with a few connections kept for reading.
pub struct Index {
    pub path: PathBuf,
    idle: Mutex<Vec<Connection>>,
}

impl Index {
    pub fn open(path: PathBuf) -> Result<Self> {
        let mut c = connect(&path)?;
        migrate(&mut c, ARCHIVE)?;
        Ok(Self { path, idle: Mutex::new(vec![c]) })
    }

    /// A connection of one's own, for writing.
    pub fn writer(&self) -> Result<Connection> {
        let c = connect(&self.path)?;
        c.execute_batch("PRAGMA cache_size = -200000; PRAGMA wal_autocheckpoint = 8000;")?;
        Ok(c)
    }

    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let kept = self.idle.lock().ok().and_then(|mut v| v.pop());
        let c = match kept {
            Some(c) => c,
            None => connect(&self.path)?,
        };
        let r = f(&c);
        if let Ok(mut v) = self.idle.lock()
            && v.len() < 4
        {
            v.push(c);
        }
        r
    }

    /// Closes every idle connection, so the file can be deleted.
    pub fn close(&self) {
        if let Ok(mut v) = self.idle.lock() {
            v.clear();
        }
    }
}

pub fn remove_files(path: &Path) {
    for end in ["", "-wal", "-shm"] {
        let mut p = path.as_os_str().to_owned();
        p.push(end);
        // Windows may hold a file for a moment after it is closed.
        for _ in 0..20 {
            match std::fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                _ => break,
            }
        }
    }
}

pub fn get_meta(c: &Connection, key: &str) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    Ok(c.prepare_cached("SELECT value FROM meta WHERE key = ?1")?.query_row([key], |r| r.get(0)).optional()?)
}
pub fn set_meta(c: &Connection, key: &str, value: &str) -> Result<()> {
    c.prepare_cached("INSERT INTO meta VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2")?.execute([key, value])?;
    Ok(())
}
