// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Writes letters out as PDF, EML, MBOX or CSV. Everything goes into a new folder, nothing
//! is ever replaced, and what could not be written is listed by name.
use super::archive::read;
use super::letters::mark;
use super::search::{FileItem, Item};
use super::{App, letters};
use crate::core::flow::{self, Style, Text};
use crate::core::mail::{Mail, Person, one_line};
use crate::core::mapi::Want;
use crate::core::paper::{Fonts, Look, Paper, Sheet};
use crate::core::{dates, mbox, names, rfc822};
use crate::error::{AppError, ErrorKind, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub job: u32,
    pub done: usize,
    pub total: usize,
    pub doing: String,
    pub finished: Option<Outcome>,
    pub error: Option<AppError>,
}

pub struct Job {
    pub id: u32,
    pub stop: Arc<AtomicBool>,
    told: AtomicI64,
}
impl Job {
    /// Work that nobody watches.
    pub fn silent() -> Self {
        Self { id: 0, stop: Arc::default(), told: AtomicI64::new(i64::MAX) }
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    /// At most ten times a second, which is enough for a moving bar.
    pub fn tell(&self, app: &App, done: usize, total: usize, doing: &str) {
        let now = super::now_ms();
        if now - self.told.load(Ordering::Relaxed) >= 100 {
            self.told.store(now, Ordering::Relaxed);
            app.job_event(Progress { job: self.id, done, total, doing: doing.into(), finished: None, error: None });
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    pub what: String,
    pub why: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub folder: String,
    pub files: usize,
    pub letters: usize,
    pub bytes: u64,
    /// The first ones; all of them are in the report beside the files.
    pub failed: Vec<Failure>,
    pub failures: usize,
    pub skipped_copies: usize,
    /// Letters written from their parts, because their archive has no internet form of them.
    pub rebuilt: usize,
    #[serde(skip)]
    dir: PathBuf,
    #[serde(skip)]
    all: Vec<Failure>,
}
pub type Result2 = Result<Outcome>;

impl Outcome {
    pub fn new(dir: &Path) -> Self {
        Self {
            folder: names::shown(dir),
            files: 0,
            letters: 0,
            bytes: 0,
            failed: vec![],
            failures: 0,
            skipped_copies: 0,
            rebuilt: 0,
            dir: dir.to_owned(),
            all: vec![],
        }
    }
    pub fn fail(&mut self, what: String, e: AppError) {
        let why = match e.detail {
            Some(d) => format!("{} ({d})", e.message),
            None => e.message,
        };
        self.failures += 1;
        if self.all.len() < 100_000 {
            self.all.push(Failure { what, why });
        }
    }
    pub fn every_failure(&self) -> impl Iterator<Item = &Failure> {
        self.all.iter()
    }
    /// For work that writes no files of its own.
    pub fn report_only(&mut self) {
        self.failed = self.all.iter().take(100).cloned().collect();
    }
    /// Writes the list of what went wrong, if anything did.
    pub fn report(&mut self) -> Result<()> {
        self.failed = self.all.iter().take(100).cloned().collect();
        if self.all.is_empty() {
            return Ok(());
        }
        let (f, _) = names::create(&self.dir, "Not exported.csv")?;
        let mut f = BufWriter::new(f);
        f.write_all(b"\xEF\xBB\xBF")?;
        row(&mut f, &["What", "Why"])?;
        for x in &self.all {
            row(&mut f, &[&x.what, &x.why])?;
        }
        Ok(f.flush()?)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Pdf,
    Eml,
    Mbox,
    Csv,
}

/// Which letters: a whole open list, or some by name.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct What {
    pub list: Option<u32>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportAsk {
    pub what: What,
    pub format: Format,
    pub to: String,
    #[serde(default)]
    pub keep_folders: bool,
    /// One PDF for each letter instead of one for all.
    #[serde(default)]
    pub separate: bool,
    /// Also save attachments as files, beside a PDF or CSV.
    #[serde(default)]
    pub attachments: bool,
    #[serde(default)]
    pub skip_copies: bool,
}

pub(crate) fn stamp() -> String {
    let c = dates::civil(super::now(), local_zone());
    format!("{:04}-{:02}-{:02} {:02}{:02}", c.year, c.month, c.day, c.hour, c.minute)
}

/// Minutes from UTC on this PC now.
pub(crate) fn local_zone() -> i16 {
    #[cfg(windows)]
    {
        use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        let mut t = TIME_ZONE_INFORMATION::default();
        // SAFETY: the call only fills the structure given to it.
        let r = unsafe { GetTimeZoneInformation(&mut t) };
        let extra = if r == 2 { t.DaylightBias } else { t.StandardBias };
        i16::try_from(-(t.Bias + extra)).unwrap_or(0)
    }
    #[cfg(unix)]
    {
        let now = super::now() as libc::time_t;
        // SAFETY: both pointers are to values that live through the call, which fills `t`.
        let t = unsafe {
            let mut t: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&now, &mut t).is_null() {
                return 0;
            }
            t
        };
        i16::try_from(t.tm_gmtoff / 60).unwrap_or(0)
    }
}

pub(crate) fn set_time(f: &std::fs::File, secs: i64) {
    let t = if secs >= 0 {
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs as u64)
    } else {
        std::time::UNIX_EPOCH - std::time::Duration::from_secs(secs.unsigned_abs())
    };
    let _ = f.set_modified(t);
}

/// One line of CSV. Cells that a spreadsheet would run as a formula get a leading quote,
/// because their text came from strangers.
pub(crate) fn row<S: AsRef<str>>(out: &mut impl Write, cells: &[S]) -> std::io::Result<()> {
    for (i, c) in cells.iter().enumerate() {
        let c = c.as_ref();
        if i > 0 {
            out.write_all(b",")?;
        }
        let formula = c.starts_with(['=', '+', '-', '@', '\t', '\r']) && c.parse::<f64>().is_err();
        if formula || c.contains(['"', ',', '\n', '\r', ';']) || c.starts_with(' ') || c.ends_with(' ') {
            write!(out, "\"{}{}\"", if formula { "'" } else { "" }, c.replace('"', "\"\""))?;
        } else {
            out.write_all(c.as_bytes())?;
        }
    }
    out.write_all(b"\r\n")
}

pub(crate) fn people(v: &[Person]) -> String {
    v.iter().map(Person::full).collect::<Vec<_>>().join("; ")
}

/// `2004-03-12 0915 Subject`, which sorts by date in any folder.
fn file_stem(m: &Mail) -> String {
    let day = m.when().map_or_else(
        || "No date".to_owned(),
        |d| {
            let c = dates::civil(d, m.zone.unwrap_or(0));
            format!("{:04}-{:02}-{:02} {:02}{:02}", c.year, c.month, c.day, c.hour, c.minute)
        },
    );
    let subject = if m.subject.trim().is_empty() { "No subject" } else { m.subject.as_str() };
    format!("{day} {subject}")
}

/// One letter on paper. `label` stands in the head when letters are numbered.
pub(crate) fn print_letter(p: &mut Paper, item: Item, m: &Mail, place: &str, label: Option<&str>) {
    let subject = if m.subject.trim().is_empty() { "No subject".to_owned() } else { one_line(&m.subject, 400) };
    p.mark(&match m.when() {
        Some(d) => format!("{} {subject}", &dates::iso(d, m.zone)[..10]),
        None => subject.clone(),
    });
    p.airmail();
    p.gap(12.0);
    if let Some(l) = label {
        p.line(l, &Look::small());
        p.gap(2.0);
    }
    p.line(&subject, &Look::heading(16.0));
    p.gap(6.0);
    let look = Look::plain();
    let from = m.from.full();
    p.fact("From", &Text::plain(if from.is_empty() { "Unknown sender".into() } else { from }), &look);
    p.fact("To", &Text::plain(people(&m.to)), &look);
    p.fact("Cc", &Text::plain(people(&m.cc)), &look);
    p.fact("Bcc", &Text::plain(people(&m.bcc)), &look);
    p.fact("Date", &Text::plain(m.when().map_or_else(|| "No date".into(), |d| dates::long(d, m.zone))), &look);
    let files: Vec<String> =
        m.attachments.iter().filter(|a| !a.inline).map(|a| format!("{} ({})", one_line(&a.name, 200), size(a.size))).collect();
    p.fact("Attachments", &Text::plain(files.join("\n")), &look);
    p.fact("Kept in", &Text::plain(place), &look);
    for (k, v) in &m.facts {
        p.fact(&one_line(k, 30), &Text::plain(one_line(v, 500)), &look);
    }
    for w in &m.problems {
        p.fact("Note", &Text::plain(w.clone()), &look);
    }
    p.gap(8.0);
    p.rule([190, 194, 200], 0.6);
    p.gap(8.0);
    if m.html.as_ref().is_some_and(|h| !h.trim().is_empty()) {
        let s = letters::safe_body(item, &[], m);
        let mut picture = |src: &str| -> Option<Vec<u8>> {
            if let Some((_, b)) = src.split_once(";base64,") {
                use base64::Engine;
                let b: String = b.chars().filter(|c| !c.is_whitespace()).collect();
                return base64::engine::general_purpose::STANDARD.decode(b).ok();
            }
            let i: usize = src.rsplit('/').next()?.parse().ok()?;
            m.attachments.get(i)?.data.clone()
        };
        p.blocks(&flow::from_html(&s.html, &s.links), &mut picture);
        if s.blocked > 0 {
            p.gap(8.0);
            let n = s.blocked;
            p.line(
                &format!(
                    "{n} {} on the internet {} not fetched.",
                    if n == 1 { "picture" } else { "pictures" },
                    if n == 1 { "was" } else { "were" }
                ),
                &Look::small(),
            );
        }
    } else {
        p.blocks(&flow::from_text(m.text.as_deref().unwrap_or("")), &mut |_| None);
    }
}

pub(crate) fn size(n: u64) -> String {
    match n {
        0..1024 => format!("{n} bytes"),
        1024..1_048_576 => format!("{:.0} KB", n as f64 / 1024.0),
        1_048_576..1_073_741_824 => format!("{:.1} MB", n as f64 / 1_048_576.0),
        _ => format!("{:.2} GB", n as f64 / 1_073_741_824.0),
    }
}

/// One combined PDF holds this many letters; more go into further parts, since the whole
/// document is built in memory.
const PART: usize = 400;

impl App {
    /// Runs work in the background and tells the page how it goes.
    pub fn job(self: &Arc<Self>, work: impl FnOnce(&App, &Job) -> Result2 + Send + 'static) -> Result<u32> {
        let job = Job { id: self.next_id(), stop: Arc::default(), told: AtomicI64::new(0) };
        let id = job.id;
        super::archive::lock(&self.jobs).insert(id, job.stop.clone());
        let app = self.clone();
        std::thread::Builder::new().name("job".into()).stack_size(16 << 20).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&app, &job)))
                .unwrap_or_else(|_| Err(AppError::internal("This stopped unexpectedly.")));
            super::archive::lock(&app.jobs).remove(&id);
            let (finished, error) = match r {
                Ok(o) => (Some(o), None),
                Err(e) => (None, Some(e)),
            };
            app.job_event(Progress { job: id, done: 1, total: 1, doing: String::new(), finished, error });
        })?;
        Ok(id)
    }

    pub fn cancel_job(&self, id: u32) {
        if let Some(s) = super::archive::lock(&self.jobs).get(&id) {
            s.store(true, Ordering::SeqCst);
        }
    }

    pub fn which(&self, what: &What) -> Result<Vec<Item>> {
        let mut v = match what.list {
            Some(l) => self.whole_list(l)?.to_vec(),
            None => what.items.clone(),
        };
        let mut seen = HashSet::new();
        v.retain(|i| seen.insert(*i));
        if v.is_empty() { Err(AppError::input("There are no letters to export.")) } else { Ok(v) }
    }

    pub fn export(self: &Arc<Self>, ask: ExportAsk) -> Result<u32> {
        let items = self.which(&ask.what)?;
        if !Path::new(&ask.to).is_dir() {
            return Err(AppError::input("That folder is not there any more.").hint("Choose another folder."));
        }
        self.job(move |app, job| app.write_out(&items, &ask, job))
    }

    pub fn write_out(&self, items: &[Item], ask: &ExportAsk, job: &Job) -> Result2 {
        let dir = names::folder(Path::new(&ask.to), &format!("Letterloft export {}", stamp()))?;
        let mut out = Outcome::new(&dir);
        let mut work = Writer {
            app: self,
            ask,
            dir: dir.clone(),
            dirs: HashMap::new(),
            seen: HashSet::new(),
            boxes: HashMap::new(),
            csv: None,
            fonts: Fonts::default(),
            sheet: self.settings().paper,
        };
        let r = work.run(items, &mut out, job);
        drop(work);
        match r {
            Ok(()) => {
                out.report()?;
                Ok(out)
            }
            Err(e) => {
                // The folder was made for this export alone, so nothing else can be in it.
                let _ = std::fs::remove_dir_all(&dir);
                Err(e)
            }
        }
    }
}

struct Writer<'a> {
    app: &'a App,
    ask: &'a ExportAsk,
    dir: PathBuf,
    dirs: HashMap<(i64, String), PathBuf>,
    seen: HashSet<u64>,
    boxes: HashMap<PathBuf, BufWriter<std::fs::File>>,
    csv: Option<BufWriter<std::fs::File>>,
    fonts: Fonts,
    sheet: Sheet,
}

impl Writer<'_> {
    fn run(&mut self, items: &[Item], out: &mut Outcome, job: &Job) -> Result<()> {
        let combined = self.ask.format == Format::Pdf && !self.ask.separate;
        let doing = match self.ask.format {
            Format::Pdf => "Writing PDF",
            Format::Eml => "Writing EML files",
            Format::Mbox => "Writing MBOX",
            Format::Csv => "Writing CSV",
        };
        if combined {
            let parts = items.len().div_ceil(PART);
            for (n, part) in items.chunks(PART).enumerate() {
                let name = if parts > 1 { format!("Letters, part {} of {parts}.pdf", n + 1) } else { "Letters.pdf".into() };
                let mut fonts = std::mem::take(&mut self.fonts);
                let mut p = Paper::new(&mut fonts, self.sheet, name.trim_end_matches(".pdf"), "Exported with Letterloft");
                let mut any = false;
                for (i, item) in part.iter().enumerate() {
                    if job.stopped() {
                        return Err(AppError::cancelled());
                    }
                    job.tell(self.app, n * PART + i, items.len(), doing);
                    if self.is_copy(*item, out) {
                        continue;
                    }
                    match self.app.mail(*item, Want::Everything) {
                        Ok(m) => {
                            if any {
                                p.turn();
                            }
                            any = true;
                            print_letter(&mut p, *item, &m, &self.app.place_of(*item)?, None);
                            self.save_files(&m, out)?;
                            out.letters += 1;
                        }
                        Err(e) => self.failed(*item, e, out),
                    }
                }
                if any {
                    let (b, _) = p.finish().map_err(|e| AppError::internal("The PDF could not be made.").detail(e))?;
                    let (mut f, _) = names::create(&self.dir, &name)?;
                    f.write_all(&b)?;
                    out.files += 1;
                    out.bytes += b.len() as u64;
                }
                self.fonts = fonts;
            }
            return Ok(());
        }
        for (n, item) in items.iter().enumerate() {
            if job.stopped() {
                return Err(AppError::cancelled());
            }
            job.tell(self.app, n, items.len(), doing);
            if self.is_copy(*item, out) {
                continue;
            }
            match self.one(*item, out) {
                Ok(()) => out.letters += 1,
                // Without room or a drive, every further letter would fail the same way.
                Err(e) if e.kind == ErrorKind::Io => return Err(e),
                Err(e) => self.failed(*item, e, out),
            }
        }
        for f in self.boxes.values_mut().chain(self.csv.iter_mut()) {
            f.flush()?;
            out.bytes += f.get_ref().metadata().map_or(0, |m| m.len());
        }
        out.files += self.boxes.len() + usize::from(self.csv.is_some());
        Ok(())
    }

    fn is_copy(&mut self, item: Item, out: &mut Outcome) -> bool {
        if !self.ask.skip_copies {
            return false;
        }
        let print = self
            .app
            .archive(item.archive)
            .ok()
            .and_then(|a| read(&a.rows).get((item.id as usize).wrapping_sub(1)).map(|r| r.print));
        let copy = print.is_some_and(|p| !self.seen.insert(p));
        out.skipped_copies += usize::from(copy);
        copy
    }

    fn failed(&self, item: Item, e: AppError, out: &mut Outcome) {
        let l = self.app.some_lines(&[item]).ok().and_then(|mut l| l.pop());
        let place = self.app.place_of(item).unwrap_or_default();
        out.fail(l.map_or(place.clone(), |l| format!("{place} › {}", l.subject)), e);
    }

    /// The folder a letter goes to, made when first needed.
    fn place(&mut self, item: Item) -> Result<PathBuf> {
        if !self.ask.keep_folders {
            return Ok(self.dir.clone());
        }
        let a = self.app.archive(item.archive)?;
        let path = self.app.folder_of(&a, item.id);
        if let Some(d) = self.dirs.get(&(item.archive, path.clone())) {
            return Ok(d.clone());
        }
        let root = match self.dirs.get(&(item.archive, String::new())) {
            Some(d) => d.clone(),
            None => {
                let d = names::folder(&self.dir, &names::safe(&read(&a.name), "Archive", 50))?;
                self.dirs.insert((item.archive, String::new()), d.clone());
                d
            }
        };
        let (mut dir, mut full) = (root, String::new());
        for part in path.split('/').filter(|p| !p.is_empty()) {
            full = if full.is_empty() { part.to_owned() } else { format!("{full}/{part}") };
            dir = match self.dirs.get(&(item.archive, full.clone())) {
                Some(d) => d.clone(),
                None => {
                    // Two folders may differ only in letters that Windows treats alike.
                    let d = names::folder(&dir, &names::safe(part, "Folder", 50))?;
                    self.dirs.insert((item.archive, full.clone()), d.clone());
                    d
                }
            };
        }
        Ok(dir)
    }

    fn one(&mut self, item: Item, out: &mut Outcome) -> Result<()> {
        match self.ask.format {
            Format::Eml => {
                let (b, original) = self.app.eml(item)?;
                let m = self.app.mail(item, Want::Outline)?;
                out.rebuilt += usize::from(!original);
                let dir = self.place(item)?;
                let (mut f, path) = names::create(&dir, &format!("{}.eml", names::safe(&file_stem(&m), "Letter", 90)))?;
                f.write_all(&b)?;
                drop(f);
                mark(&path, m.when());
                out.files += 1;
                out.bytes += b.len() as u64;
            }
            Format::Mbox => {
                let (b, original) = self.app.eml(item)?;
                let m = self.app.mail(item, Want::Outline)?;
                out.rebuilt += usize::from(!original);
                let key = if self.ask.keep_folders {
                    let d = self.place(item)?;
                    let name = d.file_name().map_or_else(|| "Letters".into(), |n| n.to_string_lossy().into_owned());
                    d.join(format!("{name}.mbox"))
                } else {
                    self.dir.join("Letters.mbox")
                };
                if self.boxes.len() > 200 && !self.boxes.contains_key(&key) {
                    for f in self.boxes.values_mut() {
                        f.flush()?;
                    }
                }
                let f = match self.boxes.entry(key.clone()) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(BufWriter::with_capacity(1 << 16, std::fs::File::create_new(&key)?))
                    }
                };
                mbox::append(f, &b, &m.from.address, m.when().unwrap_or(0))?;
            }
            Format::Csv => {
                let m = self.app.mail(item, if self.ask.attachments { Want::Everything } else { Want::Outline })?;
                if self.csv.is_none() {
                    let (f, _) = names::create(&self.dir, "Letters.csv")?;
                    let mut f = BufWriter::new(f);
                    // The mark tells Excel that this is Unicode.
                    f.write_all(b"\xEF\xBB\xBF")?;
                    row(
                        &mut f,
                        &[
                            "Date",
                            "From",
                            "From address",
                            "To",
                            "Cc",
                            "Bcc",
                            "Subject",
                            "Archive",
                            "Folder",
                            "Attachments",
                            "Size",
                            "Message-ID",
                            "Text",
                        ],
                    )?;
                    self.csv = Some(f);
                }
                let a = self.app.archive(item.archive)?;
                let files: Vec<&str> = m.attachments.iter().filter(|a| !a.inline).map(|a| a.name.as_str()).collect();
                let mut text = m.body_text();
                // The most one cell can hold in Excel.
                if text.chars().count() > 32_000 {
                    text = text.chars().take(32_000).collect::<String>() + "…";
                }
                let bytes = read(&a.rows).get((item.id as usize).wrapping_sub(1)).map_or(0, |r| r.size);
                let cells = [
                    m.when().map_or_else(String::new, |d| dates::iso(d, m.zone)),
                    m.from.name.clone(),
                    m.from.address.clone(),
                    people(&m.to),
                    people(&m.cc),
                    people(&m.bcc),
                    m.subject.clone(),
                    read(&a.name).clone(),
                    self.app.folder_of(&a, item.id),
                    files.join("; "),
                    bytes.to_string(),
                    m.message_id.clone(),
                    text,
                ];
                if let Some(f) = &mut self.csv {
                    row(f, &cells)?;
                }
                self.save_files(&m, out)?;
            }
            Format::Pdf => {
                let m = self.app.mail(item, Want::Everything)?;
                let place = self.app.place_of(item)?;
                let mut p = Paper::new(&mut self.fonts, self.sheet, &one_line(&m.subject, 200), "Exported with Letterloft");
                print_letter(&mut p, item, &m, &place, None);
                let (b, _) =
                    p.finish().map_err(|e| AppError::new(ErrorKind::Unreadable, "The PDF could not be made.").detail(e))?;
                let dir = self.place(item)?;
                let (mut f, _) = names::create(&dir, &format!("{}.pdf", names::safe(&file_stem(&m), "Letter", 90)))?;
                f.write_all(&b)?;
                if let Some(d) = m.when() {
                    set_time(&f, d);
                }
                out.files += 1;
                out.bytes += b.len() as u64;
                self.save_files(&m, out)?;
            }
        }
        Ok(())
    }

    fn save_files(&mut self, m: &Mail, out: &mut Outcome) -> Result<()> {
        if !self.ask.attachments || !m.attachments.iter().any(|a| !a.inline) {
            return Ok(());
        }
        let all = match self.dirs.get(&(0, "attachments".into())) {
            Some(d) => d.clone(),
            None => {
                let d = names::folder(&self.dir, "Attachments")?;
                self.dirs.insert((0, "attachments".into()), d.clone());
                d
            }
        };
        let dir = names::folder(&all, &names::safe(&file_stem(m), "Letter", 80))?;
        for a in m.attachments.iter().filter(|a| !a.inline) {
            match &a.data {
                Some(d) => {
                    let mut name = names::safe(&a.name, "attachment", 120);
                    if crate::core::danger::ending(&name).is_empty() {
                        name.push_str(rfc822::extension(&a.mime));
                    }
                    let (mut f, path) = names::create(&dir, &name)?;
                    f.write_all(d)?;
                    drop(f);
                    mark(&path, m.when());
                    out.files += 1;
                    out.bytes += d.len() as u64;
                }
                None => out.fail(
                    format!("{} › {}", m.subject, a.name),
                    AppError::new(
                        ErrorKind::Unreadable,
                        a.problem.clone().unwrap_or_else(|| "The attachment could not be read from the archive.".into()),
                    ),
                ),
            }
        }
        Ok(())
    }
}

/// The checksum of a whole file, read in order with the file left open to others.
pub(crate) fn hash_file(path: &Path, stopped: &dyn Fn() -> bool, mut told: impl FnMut(u64)) -> Result<(String, u64)> {
    use crate::core::pst::ReadAt;
    let f = crate::core::source::DiskFile::open(path)?;
    let (mut h, mut at, mut buf) = (Sha256::new(), 0u64, vec![0u8; 4 << 20]);
    loop {
        if stopped() {
            return Err(AppError::cancelled());
        }
        let n = f.read_at(at, &mut buf)?;
        if n == 0 {
            return Ok((rfc822::hex(&h.finalize()), at));
        }
        h.update(&buf[..n]);
        at += n as u64;
        told(at);
    }
}

impl App {
    pub fn save_file_list(self: &Arc<Self>, files: Vec<FileItem>, to: PathBuf, by_letter: bool) -> Result<u32> {
        if files.is_empty() {
            return Err(AppError::input("There are no attachments to save."));
        }
        self.job(move |app, job| app.save_files(&files, &to, by_letter, job))
    }

    /// The list of everything that could not be read, for someone else to look at.
    pub fn save_problems(&self, archive: Option<i64>, to: &Path) -> Result<()> {
        let mut f = BufWriter::new(std::fs::File::create(to)?);
        f.write_all(b"\xEF\xBB\xBF")?;
        row(&mut f, &["Archive", "Where", "What"])?;
        let mut at = 0;
        loop {
            let (_, part) = self.problems(archive, at, 1000)?;
            if part.is_empty() {
                return Ok(f.flush()?);
            }
            at += part.len();
            for p in part {
                let name = self.archive(p.archive).map_or_else(|_| String::new(), |a| read(&a.name).clone());
                row(&mut f, &[name, p.place, p.what])?;
            }
        }
    }
}

/// A coloured word or two inside ordinary text.
pub(crate) fn tinted(parts: &[(&str, Option<[u8; 3]>, bool)]) -> Text {
    let mut t = Text::default();
    for (s, color, bold) in parts {
        t.push(s, &Style { scale: 1.0, color: *color, bold: *bold, ..Style::default() });
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_quoted_and_formulas_defused() {
        let mut b = vec![];
        row(&mut b, &["a", "b,c", "say \"hi\"", "=1+1", "-5", "+49 30 1", "line\nbreak"]).unwrap();
        assert_eq!(String::from_utf8(b).unwrap(), "a,\"b,c\",\"say \"\"hi\"\"\",\"'=1+1\",-5,\"'+49 30 1\",\"line\nbreak\"\r\n");
    }
}
