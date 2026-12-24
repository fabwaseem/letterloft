// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! The app's state: which archives there are, what is being read, which lists are open,
//! and the reader's own stars, searches and settings.
pub mod archive;
pub mod evidence;
pub mod export;
pub mod letters;
pub mod missing;
pub mod reading;
pub mod sample;
pub mod search;
pub mod worker;

use crate::core::source::sniff;
use crate::db;
use crate::error::{AppError, ErrorKind, Result};
use archive::{Archive, ArchiveInfo, Stage, Status, lock, read, write};
use rusqlite::{Connection, OptionalExtension, params};
use search::{Ask, FileAsk, FileItem, Item, Opened, Shelf, Year};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::Duration;

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// What the page is told without asking.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    /// One archive went on; `letters` is how many can be read already.
    Reading {
        archive: i64,
        status: Status,
        letters: usize,
        problems: u64,
    },
    /// Archives were added, removed or finished.
    Library,
    Job(export::Progress),
    /// Files given on the command line or by a second start of the app.
    Open {
        paths: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// Size of letters in pixels.
    pub text_size: u8,
    /// Search the words inside attachments too.
    pub read_attachments: bool,
    pub hide_copies: bool,
    pub paper: crate::core::paper::Sheet,
    /// Sizes and choices of the page itself.
    pub view: serde_json::Value,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            text_size: 16,
            read_attachments: true,
            hide_copies: false,
            paper: Default::default(),
            view: serde_json::Value::Null,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub id: i64,
    pub name: String,
    pub query: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub archives: Vec<ArchiveInfo>,
    pub settings: Settings,
    pub searches: Vec<Saved>,
    pub recent: Vec<String>,
    pub stars: usize,
    pub data_folder: String,
    pub version: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Letters,
    Files,
}

struct Kept {
    id: u32,
    items: Arc<Vec<Item>>,
    sizes: Option<Vec<u32>>,
    /// Every letter behind a grouped list.
    all: Option<Arc<Vec<Item>>>,
}

struct KeptFiles {
    id: u32,
    items: Arc<Vec<FileItem>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedFiles {
    pub list: u32,
    pub count: usize,
    pub bytes: u64,
    pub sorts: BTreeMap<&'static str, u32>,
    pub risky: u32,
    pub years: Vec<(i32, u32)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub archive: i64,
    pub place: String,
    pub what: String,
    pub message: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Copies {
    /// Groups of letters stored more than once.
    pub groups: usize,
    /// Letters that are there again.
    pub extra: usize,
    pub bytes: u64,
    /// Groups with one message id but different contents.
    pub similar: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyGroup {
    /// False when only the message id is the same.
    pub same: bool,
    pub total: usize,
    pub letters: Vec<Copy1>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Copy1 {
    #[serde(flatten)]
    pub line: search::Line,
    pub place: String,
}

type Emit = Box<dyn Fn(Event) + Send + Sync>;
type Groups = Arc<Vec<(bool, Vec<Item>)>>;

pub struct App {
    pub dir: PathBuf,
    db: Mutex<Connection>,
    archives: RwLock<Vec<Arc<Archive>>>,
    stars: RwLock<HashSet<Item>>,
    lists: Mutex<VecDeque<Kept>>,
    file_lists: Mutex<VecDeque<KeptFiles>>,
    groups: Mutex<Option<Groups>>,
    gone: Mutex<Option<missing::Kept>>,
    found: Mutex<Option<(missing::State, Option<missing::FoundAgain>)>>,
    gathering: Mutex<()>,
    altered: Mutex<Option<Arc<missing::Altered>>>,
    next: AtomicU32,
    queue: Mutex<VecDeque<(i64, Step)>>,
    wake: Condvar,
    current: AtomicI64,
    emit: OnceLock<Emit>,
    pub(crate) jobs: Mutex<HashMap<u32, Arc<AtomicBool>>>,
    pub(crate) mails: Mutex<VecDeque<letters::Cached>>,
    pub(crate) gate: letters::Gate,
}

const GONE: &str = "That archive is no longer in the library.";

impl App {
    pub fn open(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(dir.join("indexes"))?;
        let c = db::library(&dir.join("library.db"))?;
        let stars = c
            .prepare("SELECT archive, message FROM stars")?
            .query_map([], |r| Ok(Item { archive: r.get(0)?, id: r.get(1)? }))?
            .collect::<rusqlite::Result<_>>()?;
        let list: Vec<(i64, String, String, bool)> = c
            .prepare("SELECT id, name, path, sample FROM archives ORDER BY position, id")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut archives = vec![];
        for (id, name, path, sample) in list {
            let index = index_path(&dir, id);
            let open = || Archive::open(id, name.clone(), PathBuf::from(&path), sample, index.clone());
            let a = open().or_else(|e| {
                // An index can always be made again from the archive itself.
                tracing::warn!("the index of archive {id} is damaged and will be made again: {e}");
                db::remove_files(&index);
                open()
            })?;
            archives.push(Arc::new(a));
        }
        letters::clean_opened(&dir);
        Ok(Self {
            dir,
            db: Mutex::new(c),
            archives: RwLock::new(archives),
            stars: RwLock::new(stars),
            lists: Mutex::default(),
            file_lists: Mutex::default(),
            groups: Mutex::default(),
            gone: Mutex::default(),
            found: Mutex::default(),
            gathering: Mutex::default(),
            altered: Mutex::default(),
            next: AtomicU32::new(1),
            queue: Mutex::default(),
            wake: Condvar::new(),
            current: AtomicI64::new(0),
            emit: OnceLock::new(),
            jobs: Mutex::default(),
            mails: Mutex::default(),
            gate: letters::Gate::default(),
        })
    }

    /// Starts the thread that reads archives, and goes on where it stopped last time.
    pub fn start(self: &Arc<Self>, emit: Emit) {
        let _ = self.emit.set(emit);
        let settings = self.settings();
        for a in read(&self.archives).iter() {
            let (stage, paused) =
                a.index.with(|c| Ok((db::get_meta(c, "stage")?, db::get_meta(c, "paused")?.is_some()))).unwrap_or_default();
            let now = lock(&a.status).stage;
            match (now, stage.as_deref()) {
                (Stage::Paused, Some("attachments")) if !settings.read_attachments => {
                    a.set_status(Stage::Ready, 0, 0, false);
                }
                (Stage::Paused, _) if paused => {}
                (Stage::Paused, Some("attachments")) => self.push(a.id, Step::Files),
                (Stage::Paused | Stage::Waiting, _) => self.push(a.id, Step::Letters),
                _ => {}
            }
        }
        let app = self.clone();
        let _ = std::thread::Builder::new().name("reading".into()).spawn(move || app.read_archives());
    }

    pub fn tell(&self, e: Event) {
        if let Some(f) = self.emit.get() {
            f(e);
        }
    }

    pub fn next_id(&self) -> u32 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn with_db<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        f(&mut lock(&self.db))
    }

    // ---- Reading archives --------------------------------------------------------------

    fn push(&self, id: i64, step: Step) {
        let mut q = lock(&self.queue);
        if !q.contains(&(id, step)) {
            // Letters of a new archive matter more than words inside old attachments.
            let at = if step == Step::Letters { q.iter().position(|x| x.1 == Step::Files).unwrap_or(q.len()) } else { q.len() };
            q.insert(at, (id, step));
        }
        drop(q);
        self.wake.notify_all();
    }

    fn read_archives(self: Arc<Self>) {
        loop {
            let (id, step) = {
                let mut q = lock(&self.queue);
                loop {
                    if let Some(x) = q.pop_front() {
                        self.current.store(x.0, Ordering::SeqCst);
                        break x;
                    }
                    self.current.store(0, Ordering::SeqCst);
                    q = self.wake.wait(q).unwrap_or_else(std::sync::PoisonError::into_inner);
                }
            };
            let Ok(a) = self.archive(id) else { continue };
            if a.stopped() {
                continue;
            }
            let notify: reading::Notify = {
                let (app, a) = (self.clone(), a.clone());
                Arc::new(move || {
                    app.tell(Event::Reading {
                        archive: a.id,
                        status: lock(&a.status).clone(),
                        letters: read(&a.rows).len(),
                        problems: a.problems.load(Ordering::Relaxed),
                    });
                })
            };
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reading::run(&a, step == Step::Files, &notify)))
                .unwrap_or_else(|_| Err(AppError::internal("Reading this archive stopped unexpectedly.")));
            match r {
                Ok(()) if !a.stopped() => {
                    if step == Step::Letters {
                        if let Err(e) = self.restore(&a) {
                            tracing::warn!("stars could not be put back: {e}");
                        }
                        if self.settings().read_attachments {
                            self.push(id, Step::Files);
                        }
                    }
                }
                Ok(()) => {}
                Err(e) => {
                    let mut s = lock(&a.status);
                    // Letters that were read stay readable.
                    *s = Status { stage: Stage::Failed, done: 0, total: 0, bytes: false, error: Some(e) };
                }
            }
            notify();
            self.forget_findings();
            self.current.store(0, Ordering::SeqCst);
            self.tell(Event::Library);
        }
    }

    /// Stops reading one archive and waits until it has really stopped.
    fn halt(&self, a: &Archive) {
        a.stop.store(true, Ordering::SeqCst);
        lock(&self.queue).retain(|x| x.0 != a.id);
        for _ in 0..1200 {
            if self.current.load(Ordering::SeqCst) != a.id {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn pause(&self, id: i64) -> Result<()> {
        let a = self.archive(id)?;
        self.halt(&a);
        a.index.with(|c| db::set_meta(c, "paused", "1"))?;
        lock(&a.status).stage = Stage::Paused;
        self.tell(Event::Library);
        Ok(())
    }

    pub fn go_on(&self, id: i64) -> Result<()> {
        let a = self.archive(id)?;
        self.halt(&a);
        a.stop.store(false, Ordering::SeqCst);
        let stage = a.index.with(|c| {
            c.execute("DELETE FROM meta WHERE key = 'paused'", [])?;
            db::get_meta(c, "stage")
        })?;
        a.set_status(Stage::Waiting, 0, 0, false);
        self.push(id, if stage.as_deref() == Some("attachments") { Step::Files } else { Step::Letters });
        self.tell(Event::Library);
        Ok(())
    }

    /// Reads an archive afresh, keeping stars and case letters on the same letters.
    pub fn read_again(&self, id: i64) -> Result<()> {
        let a = self.archive(id)?;
        self.halt(&a);
        let marks = self.with_db(|c| {
            let rows = read(&a.rows);
            let print = |m: u32| rows.get((m as usize).wrapping_sub(1)).map(|r| r.print);
            let mut out: Vec<(bool, u32, u64)> = vec![];
            for (table, star) in [
                ("SELECT DISTINCT message FROM stars WHERE archive = ?1", true),
                ("SELECT DISTINCT message FROM case_items WHERE archive = ?1", false),
            ] {
                let mut q = c.prepare(table)?;
                let mut r = q.query([id])?;
                while let Some(x) = r.next()? {
                    let m: u32 = x.get(0)?;
                    out.extend(print(m).map(|p| (star, m, p)));
                }
            }
            Ok(out)
        })?;
        self.set(&format!("marks:{id}"), &serde_json::to_string(&marks)?)?;
        a.source().close();
        lock(&self.mails).clear();
        reading::reset(&a)?;
        a.stop.store(false, Ordering::SeqCst);
        self.push(id, Step::Letters);
        self.tell(Event::Library);
        Ok(())
    }

    fn restore(&self, a: &Archive) -> Result<()> {
        let key = format!("marks:{}", a.id);
        let Some(marks) = self.get(&key)? else { return Ok(()) };
        let marks: Vec<(bool, u32, u64)> = serde_json::from_str(&marks)?;
        let mut now: HashMap<u64, u32> = HashMap::new();
        for (i, r) in read(&a.rows).iter().enumerate() {
            now.entry(r.print).or_insert(i as u32 + 1);
        }
        self.with_db(|c| {
            let t = c.transaction()?;
            t.execute("DELETE FROM stars WHERE archive = ?1", [a.id])?;
            // Numbers move past each other, so they first step out of the way.
            t.execute("UPDATE case_items SET message = -message WHERE archive = ?1 AND message > 0", [a.id])?;
            for (star, old, print) in marks {
                let Some(new) = now.get(&print) else { continue };
                if star {
                    t.execute("INSERT OR IGNORE INTO stars VALUES (?1, ?2, ?3)", params![a.id, new, self::now()])?;
                } else {
                    t.execute(
                        "UPDATE OR IGNORE case_items SET message = ?1 WHERE archive = ?2 AND message = ?3",
                        params![new, a.id, -i64::from(old)],
                    )?;
                }
            }
            t.execute("DELETE FROM settings WHERE key = ?1", [&key])?;
            t.commit()?;
            let mut s = write(&self.stars);
            s.retain(|i| i.archive != a.id);
            let mut q = c.prepare("SELECT message FROM stars WHERE archive = ?1")?;
            let mut r = q.query([a.id])?;
            while let Some(x) = r.next()? {
                s.insert(Item { archive: a.id, id: x.get(0)? });
            }
            Ok(())
        })
    }

    // ---- The library ---------------------------------------------------------------------

    pub fn archive(&self, id: i64) -> Result<Arc<Archive>> {
        read(&self.archives).iter().find(|a| a.id == id).cloned().ok_or_else(|| AppError::input(GONE))
    }

    pub fn all(&self) -> Vec<Arc<Archive>> {
        read(&self.archives).clone()
    }

    /// The archives a question about "everything" covers. The sample stays out of the way
    /// once there is real mail.
    fn covered(&self, one: Option<i64>) -> Vec<Arc<Archive>> {
        let open = self.all();
        if one.is_none() && open.iter().any(|a| !a.sample) {
            return open.into_iter().filter(|a| !a.sample).collect();
        }
        open.into_iter().filter(|a| one.is_none_or(|x| x == a.id)).collect()
    }

    pub fn library(&self) -> Result<Library> {
        let archives = self.all().iter().map(|a| a.info()).collect();
        let (searches, recent) = self.with_db(|c| {
            let searches = c
                .prepare_cached("SELECT id, name, query FROM searches ORDER BY name COLLATE NOCASE")?
                .query_map([], |r| Ok(Saved { id: r.get(0)?, name: r.get(1)?, query: r.get(2)? }))?
                .collect::<rusqlite::Result<_>>()?;
            let recent = c
                .prepare_cached("SELECT query FROM recent ORDER BY used DESC LIMIT 12")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            Ok((searches, recent))
        })?;
        Ok(Library {
            archives,
            settings: self.settings(),
            searches,
            recent,
            stars: read(&self.stars).len(),
            data_folder: self.dir.display().to_string(),
            version: env!("CARGO_PKG_VERSION"),
        })
    }

    /// Adds one file or folder. An archive that is there already is simply opened.
    pub fn add(&self, path: &Path, name: Option<String>, sample: bool) -> Result<i64> {
        let path = std::path::absolute(path)?;
        let m = std::fs::metadata(&path)?;
        if m.is_file() {
            if m.len() == 0 {
                return Err(
                    AppError::new(ErrorKind::Unreadable, "This file is empty.").hint("Choose another copy of the archive.")
                );
            }
            if sniff(&path)?.is_none() {
                return Err(AppError::new(ErrorKind::Unreadable, "This does not look like a mail archive.")
                    .hint("Letterloft opens PST, OST, MBOX, EML and MSG files, or a folder that holds them."));
            }
        }
        if let Some(a) = self.all().iter().find(|a| reading::same_path(&read(&a.path), &path)) {
            self.change(serde_json::json!({ "active": a.id }))?;
            return Ok(a.id);
        }
        let name = name.unwrap_or_else(|| {
            let n = if m.is_file() { path.file_stem() } else { path.file_name() };
            n.map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
        });
        let id = self.with_db(|c| {
            c.execute(
                "INSERT INTO archives (path, name, added, sample, position) VALUES (?1, ?2, ?3, ?4, (SELECT coalesce(max(position), 0) + 1 FROM archives))",
                params![path.to_string_lossy(), name, now(), sample],
            )?;
            Ok(c.last_insert_rowid())
        })?;
        let index = index_path(&self.dir, id);
        db::remove_files(&index);
        let a = Archive::open(id, name, path, sample, index)?;
        write(&self.archives).push(Arc::new(a));
        self.change(serde_json::json!({ "active": id }))?;
        self.push(id, Step::Letters);
        self.tell(Event::Library);
        Ok(id)
    }

    pub fn rename(&self, id: i64, name: &str) -> Result<()> {
        let name = crate::core::mail::one_line(name, 80);
        if name.is_empty() {
            return Err(AppError::input("Give the archive a name."));
        }
        let a = self.archive(id)?;
        self.with_db(|c| Ok(c.execute("UPDATE archives SET name = ?1 WHERE id = ?2", params![name, id])?))?;
        *write(&a.name) = name;
        self.tell(Event::Library);
        Ok(())
    }

    /// Takes an archive out of the library. The mail file itself is never touched.
    pub fn remove(&self, id: i64) -> Result<()> {
        let a = self.archive(id)?;
        a.removed.store(true, Ordering::SeqCst);
        self.halt(&a);
        write(&self.archives).retain(|x| x.id != id);
        write(&self.stars).retain(|i| i.archive != id);
        lock(&self.mails).clear();
        lock(&self.lists).clear();
        lock(&self.file_lists).clear();
        self.forget_findings();
        self.with_db(|c| Ok(c.execute("DELETE FROM archives WHERE id = ?1", [id])?))?;
        a.source().close();
        a.index.close();
        db::remove_files(&a.index.path);
        if a.sample {
            let _ = std::fs::remove_dir_all(self.dir.join("sample"));
        }
        self.tell(Event::Library);
        Ok(())
    }

    /// Points an archive at the place its file was moved to.
    pub fn relocate(&self, id: i64, path: &Path) -> Result<()> {
        let a = self.archive(id)?;
        let path = std::path::absolute(path)?;
        let m = std::fs::metadata(&path)?;
        let (size, single): (i64, bool) = a.index.with(|c| {
            Ok(c.query_row("SELECT coalesce(sum(size), 0), count(*) = 1 AND max(path) = '' FROM files", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?)
        })?;
        if single && m.is_file() && m.len() as i64 != size {
            return Err(AppError::input("This is a different file: its size does not match the archive.")
                .hint("To open it as well, use “Open archive” instead."));
        }
        if single != m.is_file() {
            return Err(AppError::input(if single {
                "Choose the archive file, not a folder."
            } else {
                "Choose the folder that holds the archive."
            }));
        }
        self.with_db(|c| Ok(c.execute("UPDATE archives SET path = ?1 WHERE id = ?2", params![path.to_string_lossy(), id])?))?;
        a.source().close();
        a.relocate(&path)?;
        lock(&self.mails).clear();
        self.tell(Event::Library);
        Ok(())
    }

    pub fn problems(&self, archive: Option<i64>, from: usize, count: usize) -> Result<(usize, Vec<Problem>)> {
        let mut out = vec![];
        let mut skip = from;
        let mut total = 0;
        for a in self.covered(archive) {
            let n = a.problems.load(Ordering::Relaxed) as usize;
            total += n;
            if skip >= n || out.len() >= count {
                skip = skip.saturating_sub(n);
                continue;
            }
            let room = count - out.len();
            out.extend(a.index.with(|c| {
                Ok(c.prepare_cached("SELECT place, what, message FROM problems ORDER BY id LIMIT ?1 OFFSET ?2")?
                    .query_map([room as i64, skip as i64], |r| {
                        Ok(Problem { archive: a.id, place: r.get(0)?, what: r.get(1)?, message: r.get(2)? })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?)
            })?);
            skip = 0;
        }
        Ok((total, out))
    }

    // ---- Lists ---------------------------------------------------------------------------

    pub fn shelf<T>(&self, archive: Option<i64>, f: impl FnOnce(&Shelf) -> Result<T>) -> Result<T> {
        let stars = read(&self.stars);
        f(&Shelf { archives: self.covered(archive), stars: &stars })
    }

    pub fn open_list(&self, ask: &Ask) -> Result<Opened> {
        let mut ask = ask.clone();
        let stars_only = crate::core::query::parse(&ask.text, false).starred;
        if ask.archive.is_some_and(|x| !self.all().iter().any(|a| a.id == x)) {
            ask.archive = None;
        }
        ask.hide_copies |= self.settings().hide_copies && !stars_only;
        let (list, years, problem, letters, hidden_copies): (_, Vec<Year>, _, _, _) =
            self.shelf(ask.archive, |s| s.open(&ask))?;
        let id = self.next_id();
        let count = list.items.len();
        let mut kept = lock(&self.lists);
        kept.push_back(Kept { id, items: Arc::new(list.items), sizes: list.sizes, all: list.all.map(Arc::new) });
        while kept.len() > 6 {
            kept.pop_front();
        }
        Ok(Opened { list: id, count, letters, years, marks: list.marks, problem, hidden_copies })
    }

    fn kept<T>(&self, list: u32, f: impl FnOnce(&Kept) -> T) -> Result<T> {
        lock(&self.lists).iter().find(|k| k.id == list).map(f).ok_or_else(stale)
    }

    pub fn lines(&self, list: u32, from: usize, count: usize) -> Result<Vec<search::Line>> {
        let part: Vec<(Item, u32)> = self.kept(list, |k| {
            let to = (from + count.min(500)).min(k.items.len());
            (from.min(to)..to).map(|i| (k.items[i], k.sizes.as_ref().map_or(1, |s| s[i]))).collect()
        })?;
        let stars = read(&self.stars);
        let shelf = Shelf { archives: self.all(), stars: &stars };
        part.into_iter().map(|(i, n)| shelf.line(i, n)).collect()
    }

    pub fn some_lines(&self, items: &[Item]) -> Result<Vec<search::Line>> {
        let stars = read(&self.stars);
        let shelf = Shelf { archives: self.all(), stars: &stars };
        items.iter().take(500).map(|i| shelf.line(*i, 1)).collect()
    }

    pub fn find_in_list(&self, list: u32, item: Item) -> Result<Option<usize>> {
        self.kept(list, |k| k.items.iter().position(|i| *i == item))
    }

    pub fn list_part(&self, list: u32, from: usize, to: usize) -> Result<Vec<Item>> {
        self.kept(list, |k| k.items.get(from..to.min(k.items.len())).map_or_else(Vec::new, <[Item]>::to_vec))
    }

    /// Every letter of a list, with whole conversations when it is grouped.
    pub fn whole_list(&self, list: u32) -> Result<Arc<Vec<Item>>> {
        self.kept(list, |k| k.all.clone().unwrap_or_else(|| k.items.clone()))
    }

    pub fn thread(&self, item: Item) -> Result<Vec<search::Line>> {
        let stars = read(&self.stars);
        let shelf = Shelf { archives: self.all(), stars: &stars };
        shelf.thread(item)?.into_iter().take(500).map(|i| shelf.line(i, 1)).collect()
    }

    pub fn open_files(&self, ask: &FileAsk) -> Result<OpenedFiles> {
        let f = self.shelf(ask.archive, |s| s.files(ask))?;
        let id = self.next_id();
        let count = f.items.len();
        let mut kept = lock(&self.file_lists);
        kept.push_back(KeptFiles { id, items: Arc::new(f.items) });
        while kept.len() > 4 {
            kept.pop_front();
        }
        Ok(OpenedFiles { list: id, count, bytes: f.sizes, sorts: f.sorts, risky: f.risky, years: f.years.into_iter().collect() })
    }

    pub fn whole_files(&self, list: u32) -> Result<Arc<Vec<FileItem>>> {
        lock(&self.file_lists).iter().find(|k| k.id == list).map(|k| k.items.clone()).ok_or_else(stale)
    }

    pub fn file_lines(&self, list: u32, from: usize, count: usize) -> Result<Vec<search::FileLine>> {
        let all = self.whole_files(list)?;
        let stars = read(&self.stars);
        let shelf = Shelf { archives: self.all(), stars: &stars };
        all.iter().skip(from).take(count.min(500)).map(|i| shelf.file_line(*i)).collect()
    }

    pub fn timeline(&self, archive: Option<i64>, text: &str, who: &str, zone: i16) -> Result<search::Timeline> {
        self.shelf(archive, |s| {
            let among = if text.trim().is_empty() {
                None
            } else {
                Some(
                    s.open(&Ask { text: text.into(), typing: true, archive, zone, ..Ask::default() })?
                        .0
                        .items
                        .iter()
                        .copied()
                        .collect(),
                )
            };
            Ok(s.timeline(archive, among.as_ref(), who, zone))
        })
    }

    /// Everything worked out from the open archives, which are no longer the same.
    fn forget_findings(&self) {
        *lock(&self.groups) = None;
        *lock(&self.gone) = None;
        *lock(&self.found) = None;
        *lock(&self.altered) = None;
    }

    fn groups(&self) -> Result<Groups> {
        if let Some(g) = lock(&self.groups).clone() {
            return Ok(g);
        }
        let g = Arc::new(self.shelf(None, |s| Ok(s.copy_groups()))?);
        *lock(&self.groups) = Some(g.clone());
        Ok(g)
    }

    pub fn copies(&self) -> Result<Copies> {
        *lock(&self.groups) = None;
        let g = self.groups()?;
        let sizes: HashMap<i64, Arc<Archive>> = self.all().into_iter().map(|a| (a.id, a)).collect();
        let size = |i: &Item| {
            sizes
                .get(&i.archive)
                .and_then(|a| read(&a.rows).get((i.id as usize).wrapping_sub(1)).map(|r| u64::from(r.size)))
                .unwrap_or(0)
        };
        let same = || g.iter().filter(|x| x.0);
        Ok(Copies {
            groups: same().count(),
            extra: same().map(|x| x.1.len() - 1).sum(),
            bytes: same().flat_map(|x| x.1.iter().skip(1)).map(size).sum(),
            similar: g.iter().filter(|x| !x.0).count(),
        })
    }

    pub fn copy_groups(&self, from: usize, count: usize) -> Result<Vec<CopyGroup>> {
        let g = self.groups()?;
        let stars = read(&self.stars);
        let shelf = Shelf { archives: self.all(), stars: &stars };
        g.iter()
            .skip(from)
            .take(count.min(200))
            .map(|(same, items)| {
                let letters = items
                    .iter()
                    .take(12)
                    .map(|i| Ok(Copy1 { line: shelf.line(*i, 1)?, place: self.place_of(*i)? }))
                    .collect::<Result<_>>()?;
                Ok(CopyGroup { same: *same, total: items.len(), letters })
            })
            .collect()
    }

    /// Where a letter is: archive and folder, as people read it.
    pub fn place_of(&self, item: Item) -> Result<String> {
        let a = self.archive(item.archive)?;
        let folder = self.folder_of(&a, item.id);
        let name = read(&a.name).clone();
        Ok(if folder.is_empty() { name } else { format!("{name} › {}", folder.replace('/', " › ")) })
    }

    pub(crate) fn folder_of(&self, a: &Archive, message: u32) -> String {
        let f = read(&a.rows).get((message as usize).wrapping_sub(1)).map_or(0, |r| r.folder);
        read(&a.folders).get((f as usize).wrapping_sub(1)).map_or_else(String::new, |f| f.path.clone())
    }

    // ---- The reader's own things ----------------------------------------------------------

    pub fn star(&self, items: &[Item], on: bool) -> Result<()> {
        self.with_db(|c| {
            let t = c.transaction()?;
            for i in items {
                if on {
                    t.execute("INSERT OR IGNORE INTO stars VALUES (?1, ?2, ?3)", params![i.archive, i.id, now()])?;
                } else {
                    t.execute("DELETE FROM stars WHERE archive = ?1 AND message = ?2", params![i.archive, i.id])?;
                }
            }
            Ok(t.commit()?)
        })?;
        let mut s = write(&self.stars);
        for i in items {
            if on {
                s.insert(*i)
            } else {
                s.remove(i)
            };
        }
        Ok(())
    }

    pub fn save_search(&self, name: &str, query: &str) -> Result<i64> {
        let (name, query) = (crate::core::mail::one_line(name, 60), query.trim());
        if name.is_empty() || query.is_empty() {
            return Err(AppError::input("Give the search a name."));
        }
        self.with_db(|c| {
            c.execute("INSERT INTO searches (name, query, added) VALUES (?1, ?2, ?3)", params![name, query, now()])?;
            Ok(c.last_insert_rowid())
        })
    }

    pub fn delete_search(&self, id: i64) -> Result<()> {
        self.with_db(|c| Ok(c.execute("DELETE FROM searches WHERE id = ?1", [id])?)).map(|_| ())
    }

    pub fn used_search(&self, query: &str) -> Result<()> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(());
        }
        self.with_db(|c| {
            c.execute("INSERT INTO recent VALUES (?1, ?2) ON CONFLICT (query) DO UPDATE SET used = ?2", params![q, now_ms()])?;
            c.execute("DELETE FROM recent WHERE query NOT IN (SELECT query FROM recent ORDER BY used DESC LIMIT 12)", [])?;
            Ok(())
        })
    }

    pub fn forget_recent(&self) -> Result<()> {
        self.with_db(|c| Ok(c.execute("DELETE FROM recent", [])?)).map(|_| ())
    }

    pub fn get(&self, key: &str) -> Result<Option<String>> {
        self.with_db(|c| {
            Ok(c.prepare_cached("SELECT value FROM settings WHERE key = ?1")?.query_row([key], |r| r.get(0)).optional()?)
        })
    }

    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        self.with_db(|c| {
            c.prepare_cached("INSERT INTO settings VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2")?
                .execute([key, value])?;
            Ok(())
        })
    }

    pub fn settings(&self) -> Settings {
        self.get("settings").ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// Changes only the settings that are named.
    pub fn change(&self, part: serde_json::Value) -> Result<Settings> {
        let before = self.settings();
        let mut all = serde_json::to_value(&before)?;
        if let (Some(all), serde_json::Value::Object(part)) = (all.as_object_mut(), part) {
            for (k, v) in part {
                if all.contains_key(&k) {
                    all.insert(k, v);
                }
            }
        }
        let mut s: Settings = serde_json::from_value(all).map_err(|e| AppError::input("That setting is not valid.").detail(e))?;
        s.text_size = s.text_size.clamp(13, 24);
        if !["system", "light", "dark"].contains(&s.theme.as_str()) {
            s.theme = "system".into();
        }
        self.set("settings", &serde_json::to_string(&s)?)?;
        if s.read_attachments != before.read_attachments {
            for a in self.all() {
                let stage = a.index.with(|c| db::get_meta(c, "stage"))?;
                if stage.as_deref() != Some("attachments") {
                    continue;
                }
                if s.read_attachments {
                    self.go_on(a.id)?;
                } else {
                    self.halt(&a);
                    a.stop.store(false, Ordering::SeqCst);
                    a.set_status(Stage::Ready, 0, 0, false);
                }
            }
            self.tell(Event::Library);
        }
        Ok(s)
    }

    /// Everything the reader made in the app, as one readable file. The mail is not in it.
    pub fn export_own_data(&self, path: &Path) -> Result<()> {
        let name = |id: i64| self.archive(id).map_or_else(|_| "(removed)".to_owned(), |a| read(&a.name).clone());
        let mut stars: Vec<Item> = read(&self.stars).iter().copied().collect();
        stars.sort_unstable_by_key(|i| (i.archive, i.id));
        let stars: Vec<_> = stars
            .iter()
            .filter_map(|i| {
                let l = self.some_lines(&[*i]).ok()?.pop()?;
                Some(serde_json::json!({ "archive": name(i.archive), "subject": l.subject, "from": l.from, "address": l.address,
                    "date": l.date.map(|d| crate::core::dates::iso(d, l.zone)) }))
            })
            .collect();
        let archives: Vec<_> = self
            .all()
            .iter()
            .map(|a| serde_json::json!({ "name": *read(&a.name), "path": read(&a.path).display().to_string(), "letters": read(&a.rows).len() }))
            .collect();
        let l = self.library()?;
        let cases = self.cases()?.iter().map(|c| self.case(c.id)).collect::<Result<Vec<_>>>()?;
        let all = serde_json::json!({
            "app": "Letterloft", "version": l.version, "saved": crate::core::dates::iso(now(), None),
            "archives": archives, "stars": stars, "searches": l.searches, "recentSearches": l.recent,
            "settings": l.settings, "cases": cases,
        });
        std::fs::write(path, serde_json::to_vec_pretty(&all)?)?;
        Ok(())
    }
}

fn stale() -> AppError {
    AppError::new(ErrorKind::Input, "This list is out of date.").hint("Search again to refresh it.")
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn index_path(dir: &Path, id: i64) -> PathBuf {
    dir.join("indexes").join(format!("{id}.db"))
}
