// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Reads an archive into its index: letters first, so people can start at once, and the
//! words inside attachments afterwards. It can stop at any moment and go on later.
use super::archive::{
    Archive, FileRow, Folder, INLINE, MESSAGE, NO_DATE, Person, RISK, Row, Stage, flag, lock, modified, read, write,
};
use super::worker::Reader;
use crate::core::mail::{Kind, Mail, one_line, plain_subject};
use crate::core::mapi::Want;
use crate::core::source::{FileEntry, FileKind, Place, ReadError, Source, sniff};
use crate::core::{danger, extract, mbox, pst, query, quotes};
use crate::db;
use crate::error::{AppError, ErrorKind, Result};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BATCH: usize = 64;
const MAX_BODY: usize = 1 << 20;
/// Attachments larger than this are not searched inside.
const MAX_FILE: i64 = 80 << 20;

/// 63 bits, since the database stores signed numbers.
fn hash(s: &[u8]) -> u64 {
    let h = Sha256::digest(s);
    u64::from_le_bytes([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]]) >> 1
}

struct Item {
    place: Place,
    folder: u32,
    recovered: bool,
    /// Where to go on after this item: file and position in it.
    next: (u32, u64),
}

struct Doc {
    item: Item,
    result: std::result::Result<Box<Letter>, String>,
}

struct Letter {
    kind: Kind,
    flags: u8,
    date: i64,
    zone: Option<i16>,
    size: u64,
    subject: String,
    from: crate::core::mail::Person,
    recipients: String,
    all_recipients: String,
    preview: String,
    labels: String,
    /// The folder a Gmail export puts this letter in.
    label_folder: Option<String>,
    print: u64,
    mid: u64,
    links: Vec<u64>,
    /// The letters this one answers, the nearest first.
    answers: Vec<u64>,
    opening: u64,
    quotes: Vec<quotes::Quote>,
    body: String,
    files: Vec<LetterFile>,
    problems: Vec<String>,
}

struct LetterFile {
    name: String,
    mime: String,
    size: u64,
    sort: danger::Sort,
    flags: u8,
}

/// How many steps back a conversation is followed.
const STEPS: usize = 12;

fn digest(m: Mail) -> Letter {
    let parts = quotes::split(&quotes::source(&m));
    let mut answers: Vec<u64> = vec![];
    for r in m.refs.iter().rev() {
        let h = hash(r.as_bytes());
        if h != 0 && !answers.contains(&h) && answers.len() < STEPS {
            answers.push(h);
        }
    }
    let body = m.body_text();
    let print = m.fingerprint(&body);
    let files: Vec<LetterFile> = m
        .attachments
        .iter()
        .map(|a| {
            let risky = danger::risk(&a.name, None).is_some();
            let mut flags = 0;
            flags |= if a.inline { INLINE } else { 0 };
            flags |= if a.message { MESSAGE } else { 0 };
            flags |= if risky { RISK } else { 0 };
            LetterFile {
                sort: danger::sort(&a.name, &a.mime),
                name: one_line(&a.name, 240),
                mime: one_line(&a.mime, 120),
                size: a.size,
                flags,
            }
        })
        .collect();
    let mut flags = 0;
    let mut set = |on: bool, f: u8| flags |= if on { f } else { 0 };
    set(files.iter().any(|f| f.flags & INLINE == 0), flag::FILES);
    set(files.iter().any(|f| f.flags & RISK != 0), flag::RISKY);
    set(m.unread, flag::UNREAD);
    set(m.important, flag::IMPORTANT);
    set(m.encrypted, flag::ENCRYPTED);
    set(!m.problems.is_empty(), flag::PROBLEM);

    let mut links: Vec<u64> = m.refs.iter().map(|r| hash(r.as_bytes())).collect();
    let mid = if m.message_id.is_empty() { 0 } else { hash(m.message_id.as_bytes()) };
    links.extend(m.conversation.iter().map(|c| hash(c)));
    if links.is_empty() && plain_subject(&m.subject).len() != m.subject.trim().len() {
        // A reply that names nothing is tied to others by its subject alone.
        links.push(hash(format!("subject:{}", plain_subject(&m.subject).to_lowercase()).as_bytes()));
    }
    links.push(mid);
    links.sort_unstable();
    links.dedup();
    links.retain(|l| *l != 0);

    let people: Vec<&crate::core::mail::Person> = m.to.iter().chain(&m.cc).chain(&m.bcc).collect();
    let mut recipients = people.iter().take(3).map(|p| p.label()).collect::<Vec<_>>().join(", ");
    if people.len() > 3 {
        recipients.push_str(&format!(" +{}", people.len() - 3));
    }
    let mut all = String::new();
    for p in people.iter().take(5000) {
        all.push_str(&p.name);
        all.push(' ');
        all.push_str(&p.address);
        all.push('\n');
    }
    let mut searchable = body;
    for (k, v) in &m.facts {
        searchable.push_str(&format!("\n{k}: {v}"));
    }
    if searchable.len() > MAX_BODY {
        let mut at = MAX_BODY;
        while !searchable.is_char_boundary(at) {
            at -= 1;
        }
        searchable.truncate(at);
    }
    let quoted = |l: &&str| {
        let l = l.trim_start();
        !l.starts_with('>') && !l.starts_with("-----Original") && !l.is_empty()
    };
    let preview: String = searchable.lines().filter(quoted).take(8).collect::<Vec<_>>().join(" ");
    Letter {
        kind: m.kind,
        flags,
        date: m.when().unwrap_or(NO_DATE),
        zone: m.zone,
        size: files.iter().map(|f| f.size).sum::<u64>()
            + m.text.as_ref().map_or(0, String::len) as u64
            + m.html.as_ref().map_or(0, String::len) as u64,
        subject: one_line(&m.subject, 500),
        from: crate::core::mail::Person::new(one_line(&m.from.name, 200), one_line(&m.from.address, 254)),
        recipients: one_line(&recipients, 200),
        all_recipients: all,
        preview: one_line(&preview, 180),
        label_folder: label_folder(&m),
        labels: m.labels.join(", "),
        print: u64::from_le_bytes([print[0], print[1], print[2], print[3], print[4], print[5], print[6], print[7]]) >> 1,
        mid,
        links,
        answers,
        opening: quotes::opening(&parts.own),
        quotes: parts.quotes,
        body: query::spread(&searchable),
        files,
        problems: m.problems,
    }
}

/// Google Takeout puts everything in one file and keeps the folders as labels.
fn label_folder(m: &Mail) -> Option<String> {
    if !m.headers.as_ref()?.contains("X-Gmail-Labels:") {
        return None;
    }
    let system = |l: &str| {
        l.starts_with("Category ")
            || matches!(l, "Unread" | "Opened" | "Important" | "Starred" | "Archived" | "IMAP_NotJunk" | "IMAP_$NotJunk")
    };
    let known = ["Inbox", "Sent", "Drafts", "Spam", "Trash", "Chat"];
    let own = m.labels.iter().find(|l| !system(l) && !known.contains(&l.as_str()));
    own.or_else(|| m.labels.iter().find(|l| known.contains(&l.as_str()))).cloned().or(Some("Archived".into()))
}

/// The files that make up an archive, with the folder each belongs to.
struct Found {
    entry: FileEntry,
    stored: String,
    folder: Vec<String>,
}

fn find_files(root: &Path, stopped: &dyn Fn() -> bool, problems: &mut Vec<(String, String)>) -> Result<Vec<Found>> {
    if !std::fs::metadata(root)?.is_dir() {
        let kind = sniff(root)?.ok_or_else(|| {
            AppError::new(ErrorKind::Unreadable, "This does not look like a mail archive.")
                .hint("Letterloft opens PST, OST, MBOX, EML and MSG files, or a folder that holds them.")
        })?;
        let entry = FileEntry { path: root.to_owned(), kind };
        return Ok(vec![Found { entry, stored: String::new(), folder: vec![] }]);
    }
    let mut out = vec![];
    let mut stack = vec![(root.to_owned(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if stopped() || out.len() > 3_000_000 {
            break;
        }
        let list = match std::fs::read_dir(&dir) {
            Ok(l) => l,
            Err(e) => {
                problems.push((dir.display().to_string(), format!("This folder could not be opened ({}).", e.kind())));
                continue;
            }
        };
        let mut entries: Vec<_> = list.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        let mut dirs = vec![];
        for e in entries {
            let Ok(t) = e.file_type() else { continue };
            // Links could lead anywhere, even in circles.
            if t.is_dir() && depth < 64 {
                dirs.push((e.path(), depth + 1));
            } else if t.is_file() {
                match sniff(&e.path()) {
                    Ok(Some(kind)) => out.push((e.path(), kind)),
                    Ok(None) => {}
                    Err(x) => {
                        problems.push((e.path().display().to_string(), format!("This file could not be opened ({}).", x.kind())))
                    }
                }
            }
        }
        stack.extend(dirs.into_iter().rev());
    }
    let found: Vec<Found> = out
        .into_iter()
        .map(|(path, kind)| {
            let rel = path.strip_prefix(root).unwrap_or(&path).to_owned();
            let mut folder: Vec<String> = rel
                .parent()
                .into_iter()
                .flat_map(Path::components)
                .map(|c| tidy_folder(&c.as_os_str().to_string_lossy()))
                .filter(|n| !matches!(n.as_str(), "cur" | "new"))
                .collect();
            if matches!(kind, FileKind::Mbox | FileKind::Pst) {
                let name = tidy_folder(&rel.file_name().unwrap_or_default().to_string_lossy());
                // Apple Mail keeps a file called `mbox` inside a folder with the real name.
                if name != "mbox" {
                    folder.push(name);
                }
            }
            Found { stored: rel.to_string_lossy().into_owned(), entry: FileEntry { path, kind }, folder }
        })
        .collect();
    if found.is_empty() && !stopped() {
        return Err(AppError::new(ErrorKind::Unreadable, "There is no mail in this folder.")
            .hint("Choose the folder or file that holds PST, OST, MBOX, EML or MSG files."));
    }
    Ok(found)
}

/// Thunderbird, Apple Mail and Eudora each add an ending to folder names.
fn tidy_folder(name: &str) -> String {
    let low = name.to_lowercase();
    for end in [".sbd", ".mbox", ".mbx", ".mbs", ".pst", ".ost"] {
        if low.ends_with(end) && name.len() > end.len() {
            return name[..name.len() - end.len()].to_owned();
        }
    }
    name.to_owned()
}

/// Folders by path, created as they are met.
struct Folders<'a> {
    archive: &'a Archive,
    known: HashMap<String, u32>,
    fresh: Vec<Folder>,
}

impl Folders<'_> {
    fn id(&mut self, path: &[String]) -> u32 {
        let mut parent = None;
        let mut full = String::new();
        for name in path {
            let name = one_line(name, 120).replace('/', "∕");
            if !full.is_empty() {
                full.push('/');
            }
            full.push_str(&name);
            parent = Some(match self.known.get(&full) {
                Some(id) => *id,
                None => {
                    let mut all = write(&self.archive.folders);
                    let f = Folder { id: all.len() as u32 + 1, parent, name, path: full.clone() };
                    self.known.insert(full.clone(), f.id);
                    all.push(f.clone());
                    self.fresh.push(f.clone());
                    f.id
                }
            });
        }
        parent.unwrap_or(0)
    }
    fn path_of(&self, id: u32) -> Vec<String> {
        read(&self.archive.folders)
            .get((id as usize).wrapping_sub(1))
            .map(|f| f.path.split('/').map(str::to_owned).collect())
            .unwrap_or_default()
    }
}

pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Reads or goes on reading an archive. Returns early, without an error, when stopped.
pub fn run(a: &Arc<Archive>, attachments: bool, notify: &Notify) -> Result<()> {
    let mut c = a.index.writer()?;
    let stage = db::get_meta(&c, "stage")?;
    if stage.as_deref() != Some("attachments") && stage.as_deref() != Some("ready") {
        letters(a, &mut c, notify)?;
        if a.stopped() {
            a.set_status(Stage::Paused, 0, 0, false);
            return Ok(());
        }
        threads(a, &mut c)?;
        db::set_meta(&c, "stage", "attachments")?;
    }
    if attachments {
        files(a, &mut c, notify)?;
        if a.stopped() {
            a.set_status(Stage::Paused, 0, 0, false);
            return Ok(());
        }
        db::set_meta(&c, "stage", "ready")?;
    }
    a.set_status(Stage::Ready, 0, 0, false);
    let _ = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;");
    Ok(())
}

fn letters(a: &Arc<Archive>, c: &mut Connection, notify: &Notify) -> Result<()> {
    let root = read(&a.path).clone();
    let mut problems: Vec<(String, String)> = vec![];
    a.set_status(Stage::Reading, 0, 0, true);
    notify();
    let found = find_files(&root, &|| a.stopped(), &mut problems)?;
    if a.stopped() {
        return Ok(());
    }
    let resume: Option<(u32, u64)> = db::get_meta(c, "next")?.and_then(|v| serde_json::from_str(&v).ok());
    let mut folders =
        Folders { archive: a, known: read(&a.folders).iter().map(|f| (f.path.clone(), f.id)).collect(), fresh: vec![] };
    if resume.is_none() {
        let t = c.transaction()?;
        {
            let mut q = t.prepare("INSERT INTO files (id, path, kind, size, modified) VALUES (?1, ?2, ?3, ?4, ?5)")?;
            for (i, f) in found.iter().enumerate() {
                let m = std::fs::metadata(&f.entry.path)?;
                q.execute(params![i as i64, f.stored, f.entry.kind.code(), m.len() as i64, modified(&m)])?;
            }
        }
        db::set_meta(&t, "version", &db::INDEX_VERSION.to_string())?;
        db::set_meta(&t, "stage", "reading")?;
        db::set_meta(&t, "next", "[0,0]")?;
        t.commit()?;
        *write(&a.source) = Arc::new(Source::new(found.iter().map(|f| f.entry.clone()).collect()));
    }
    let source = a.source();
    let total: u64 = found.iter().filter_map(|f| std::fs::metadata(&f.entry.path).ok()).map(|m| m.len()).sum();
    let mut before = vec![0u64; found.len()];
    let mut sum = 0;
    for (i, f) in found.iter().enumerate() {
        before[i] = sum;
        sum += std::fs::metadata(&f.entry.path).map_or(0, |m| m.len());
    }

    let mut format: Vec<&str> = vec![];
    let workers = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 8));
    let (send_work, work) = crossbeam_channel::bounded::<(u64, Vec<Item>)>(workers * 4);
    let (send_done, done) = crossbeam_channel::bounded::<(u64, Vec<Doc>)>(workers * 4);
    // Folder ids are needed by both sides, so the scanner resolves them ahead of the writer.
    let base: Vec<u32> = found.iter().map(|f| folders.id(&f.folder)).collect();
    let mut outlines: HashMap<u32, (pst::Outline, Vec<u32>)> = HashMap::new();
    for (i, f) in found.iter().enumerate() {
        let label = match f.entry.kind {
            FileKind::Pst => match source.pst(i as u32) {
                Ok((p, _)) => p.format.label(),
                Err(_) => "Outlook data file",
            },
            FileKind::Mbox => "MBOX",
            FileKind::Eml => "EML files",
            FileKind::Msg => "Outlook messages (MSG)",
        };
        if !format.contains(&label) {
            format.push(label);
        }
        if f.entry.kind != FileKind::Pst {
            continue;
        }
        let place = f.entry.path.display().to_string();
        let (p, _) = match source.pst(i as u32) {
            Ok(p) => p,
            Err(e) if found.len() == 1 => return Err(pst_error(e)),
            Err(e) => {
                problems.push((place, format!("This file could not be opened: {}.", reason(e))));
                continue;
            }
        };
        if p.cut_short() > 0 {
            problems.push((
                place.clone(),
                format!(
                    "The end of this file is missing: it should be {} but is {}. Look for a complete copy; letters kept in the lost part cannot be read here.",
                    super::export::size(p.len() + p.cut_short()),
                    super::export::size(p.len())
                ),
            ));
        }
        match pst::messages::outline(&p) {
            Ok(o) => {
                let mut ids = vec![];
                for f in &o.folders {
                    let mut path = folders.path_of(base[i]);
                    let mut chain = vec![f.name.clone()];
                    let mut up = f.parent;
                    while let Some(p) = up.and_then(|p| o.folders.get(p)) {
                        chain.push(p.name.clone());
                        up = p.parent;
                    }
                    chain.reverse();
                    path.extend(chain);
                    ids.push(folders.id(&path));
                }
                if o.bad_pages > 0 {
                    problems.push((
                        place.clone(),
                        format!(
                            "Parts of the file's index are damaged ({} pages). Letters listed only there cannot be found.",
                            o.bad_pages
                        ),
                    ));
                }
                for l in &o.bad_lists {
                    problems.push((
                        format!("{place} › {l}"),
                        "The folder's own list is damaged. Its letters were found another way.".into(),
                    ));
                }
                for (nid, at) in &o.lost {
                    problems.push((
                        format!("{place} › {} › item {nid:#x}", o.folders.get(*at).map_or("", |f| f.name.as_str())),
                        "The folder lists this item, but it is no longer in the file.".into(),
                    ));
                }
                outlines.insert(i as u32, (o, ids));
            }
            Err(e) if found.len() == 1 => return Err(pst_error(ReadError::Broken(e.to_string()))),
            Err(e) => problems.push((place, format!("This file's index could not be read: {e}."))),
        }
    }
    let rescued = |at: usize, folders: &mut Folders| {
        let mut p = folders.path_of(base[at]);
        p.push("Recovered letters".into());
        folders.id(&p)
    };
    let mut rescue: HashMap<u32, u32> = HashMap::new();
    for (i, (o, _)) in &outlines {
        if o.messages.iter().any(|m| m.1.is_none()) {
            rescue.insert(*i, rescued(*i as usize, &mut folders));
        }
    }
    if resume.is_none() {
        db::set_meta(c, "format", &format.join(", "))?;
        save_problems(c, a, &problems)?;
    }

    let begin = resume.unwrap_or((0, 0));
    let failure: Mutex<Option<AppError>> = Mutex::new(None);
    std::thread::scope(|s| -> Result<()> {
        let (found, outlines, base, rescue, source2, failure2) = (&found, &outlines, &base, &rescue, source.clone(), &failure);
        s.spawn(move || {
            let mut batch = vec![];
            let mut seq = 0u64;
            let mut push = |item: Item, flush: bool| -> bool {
                batch.push(item);
                if batch.len() >= BATCH || flush {
                    let sent = send_work.send((seq, std::mem::take(&mut batch))).is_ok();
                    seq += 1;
                    return sent && !a.stopped();
                }
                true
            };
            for (i, f) in found.iter().enumerate().skip(begin.0 as usize) {
                let file = i as u32;
                let from = if file == begin.0 { begin.1 } else { 0 };
                let ok = match f.entry.kind {
                    FileKind::Pst => {
                        let Some((o, ids)) = outlines.get(&file) else { continue };
                        o.messages.iter().enumerate().skip(from as usize).all(|(n, (nid, folder))| {
                            push(
                                Item {
                                    place: Place { file, at: (*nid).into(), len: 0 },
                                    folder: folder.map_or_else(|| rescue.get(&file).copied().unwrap_or(0), |x| ids[x]),
                                    recovered: folder.is_none(),
                                    next: (file, n as u64 + 1),
                                },
                                false,
                            )
                        })
                    }
                    FileKind::Mbox => {
                        let mut go = true;
                        let r = source2.disk(file).map_err(AppError::from).and_then(|d| {
                            Ok(mbox::scan(&*d, from, |span| {
                                go = push(
                                    Item {
                                        place: Place { file, at: span.start, len: span.len },
                                        folder: base[i],
                                        recovered: false,
                                        next: (file, span.start + span.len),
                                    },
                                    false,
                                );
                                go
                            })?)
                        });
                        if let Err(e) = r {
                            *lock(failure2) = Some(e);
                            return;
                        }
                        go
                    }
                    FileKind::Eml | FileKind::Msg => {
                        if from > 0 {
                            continue;
                        }
                        let len = std::fs::metadata(&f.entry.path).map_or(0, |m| m.len());
                        push(
                            Item { place: Place { file, at: 0, len }, folder: base[i], recovered: false, next: (file, 1) },
                            false,
                        )
                    }
                };
                if !ok {
                    return;
                }
            }
            if !batch.is_empty() {
                let _ = send_work.send((seq, batch));
            }
        });
        for _ in 0..workers {
            let (work, send_done, source) = (work.clone(), send_done.clone(), source.clone());
            std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(s, move || {
                for (seq, items) in work {
                    let docs = items
                        .into_iter()
                        .map(|item| {
                            let result = source.read(item.place, Want::Outline).map_err(reason).and_then(|m| {
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Box::new(digest(m))))
                                    .map_err(|_| "its content is damaged".to_owned())
                            });
                            Doc { item, result }
                        })
                        .collect();
                    if send_done.send((seq, docs)).is_err() {
                        return;
                    }
                }
            })?;
        }
        drop((work, send_done));

        // One thread writes, in the original order, so that stopping never leaves a gap.
        let mut waiting: BTreeMap<u64, Vec<Doc>> = BTreeMap::new();
        let mut turn = 0;
        let mut ready: Vec<Doc> = vec![];
        let mut people: HashMap<String, u32> = read(&a.people).iter().enumerate().map(|(i, p)| (p.key(), i as u32)).collect();
        let mut last = Instant::now();
        let mut told = Instant::now();
        let mut store = |ready: &mut Vec<Doc>, folders: &mut Folders| -> Result<()> {
            if ready.is_empty() {
                return Ok(());
            }
            let next = ready.last().map_or((0, 0), |d| d.item.next);
            save(a, c, std::mem::take(ready), folders, &mut people)?;
            let f = next.0 as usize;
            let size = found.get(f).map_or(0, |x| std::fs::metadata(&x.entry.path).map_or(0, |m| m.len()));
            let part = match outlines.get(&next.0) {
                Some((o, _)) => (size as u128 * u128::from(next.1) / (o.messages.len().max(1) as u128)) as u64,
                None if found.get(f).is_some_and(|x| x.entry.kind == FileKind::Mbox) => next.1,
                None => size,
            };
            a.set_status(Stage::Reading, before.get(f).copied().unwrap_or(0) + part, total, true);
            Ok(())
        };
        for (seq, docs) in &done {
            waiting.insert(seq, docs);
            while let Some(d) = waiting.remove(&turn) {
                ready.extend(d);
                turn += 1;
            }
            // Save soon at first, so there is something to read at once, then in larger steps.
            let few = read(&a.rows).len() < 2000;
            if ready.len() >= if few { 200 } else { 6000 } || last.elapsed() > Duration::from_secs(2) {
                store(&mut ready, &mut folders)?;
                last = Instant::now();
            }
            if told.elapsed() > Duration::from_millis(250) {
                notify();
                told = Instant::now();
            }
            if a.stopped() {
                break;
            }
        }
        drop(done);
        store(&mut ready, &mut folders)?;
        Ok(())
    })?;
    if let Some(e) = failure.into_inner().ok().flatten() {
        return Err(e);
    }
    if !folders.fresh.is_empty() {
        save_folders(c, &mut folders.fresh)?;
    }
    if !a.stopped() {
        let mut doubtful = vec![];
        for (i, f) in found.iter().enumerate().filter(|(_, f)| f.entry.kind == FileKind::Pst) {
            if source.pst(i as u32).is_ok_and(|(p, _)| p.bad_checksums() > 0) {
                doubtful.push((
                    f.entry.path.display().to_string(),
                    "Some of this file's data does not match the checksums stored with it. What could be read is shown, but words or attachments may be wrong.".to_owned(),
                ));
            }
        }
        save_problems(c, a, &doubtful)?;
    }
    Ok(())
}

fn reason(e: ReadError) -> String {
    match e {
        ReadError::Gone(p) => format!("{} is not there any more", p.display()),
        ReadError::Broken(w) => w,
    }
}

fn pst_error(e: ReadError) -> AppError {
    match e {
        ReadError::Broken(why) if why.contains("Protection") => {
            AppError::new(ErrorKind::Unreadable, "This Outlook file is locked by the organisation it came from.")
                .hint("Only Outlook on a PC signed in to that organisation can open it.")
        }
        ReadError::Broken(why) => AppError::new(ErrorKind::Unreadable, "This Outlook file is too damaged to open.")
            .hint("Try another copy of it. Microsoft's Inbox Repair Tool (scanpst.exe) can sometimes repair a copy.")
            .detail(why),
        gone => gone.into(),
    }
}

fn save_problems(c: &Connection, a: &Archive, list: &[(String, String)]) -> Result<()> {
    let mut q = c.prepare_cached("INSERT INTO problems (place, what) VALUES (?1, ?2)")?;
    for (place, what) in list {
        q.execute([place, what])?;
        a.problems.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

fn save_folders(c: &Connection, fresh: &mut Vec<Folder>) -> Result<()> {
    let mut q = c.prepare_cached("INSERT INTO folders (id, parent, name, path) VALUES (?1, ?2, ?3, ?4)")?;
    for f in fresh.drain(..) {
        q.execute(params![f.id, f.parent, f.name, f.path])?;
    }
    Ok(())
}

fn save(a: &Archive, c: &mut Connection, docs: Vec<Doc>, folders: &mut Folders, people: &mut HashMap<String, u32>) -> Result<()> {
    let mut id = read(&a.rows).len() as u32;
    let mut file_id = read(&a.files).len() as i64;
    let next = docs.last().map(|d| d.item.next);
    let (mut rows, mut files, mut fresh_people, mut bad) = (vec![], vec![], vec![], 0);
    let person_base = read(&a.people).len() as u32;
    let t = c.transaction()?;
    {
        let mut message = t.prepare_cached(
            "INSERT INTO messages (id, folder, file, at, len, kind, flags, date, person, size, print, mid, thread, zone, opening)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?1, ?13, ?14)",
        )?;
        let mut letter = t.prepare_cached("INSERT INTO letters VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
        let mut words = t.prepare_cached(
            "INSERT INTO fts (rowid, subject, sender, recipients, body, labels, files) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        let mut file = t.prepare_cached(
            "INSERT INTO attachments (id, message, idx, name, mime, size, sort, flags, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        let mut answer = t.prepare_cached("INSERT INTO answers VALUES (?1, ?2, ?3)")?;
        let mut quote = t.prepare_cached("INSERT INTO quotes VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)")?;
        let mut link = t.prepare_cached("INSERT INTO links VALUES (?1, ?2)")?;
        let mut person = t.prepare_cached("INSERT INTO people (id, address, name) VALUES (?1, ?2, ?3)")?;
        let mut problem = t.prepare_cached("INSERT INTO problems (place, what, message) VALUES (?1, ?2, ?3)")?;
        for d in docs {
            let p = d.item.place;
            let l = match d.result {
                Ok(l) => l,
                Err(why) => {
                    bad += 1;
                    let f =
                        read(&a.folders).get((d.item.folder as usize).wrapping_sub(1)).map_or(String::new(), |f| f.path.clone());
                    let spot = if p.len == 0 { format!("item {:#x}", p.at) } else { format!("byte {}", p.at) };
                    problem.execute(params![
                        format!("{f} › {spot}"),
                        format!("This letter could not be read: {why}."),
                        None::<i64>
                    ])?;
                    continue;
                }
            };
            id += 1;
            let folder = match l.label_folder {
                Some(label) => {
                    let mut path = folders.path_of(d.item.folder);
                    path.extend(label.split('/').map(str::to_owned));
                    folders.id(&path)
                }
                None => d.item.folder,
            };
            let who = Person { address: l.from.address.as_str().into(), name: l.from.name.as_str().into() };
            let person_id = match people.get(&who.key()) {
                Some(p) => *p,
                None => {
                    let n = person_base + fresh_people.len() as u32;
                    people.insert(who.key(), n);
                    person.execute(params![n, &*who.address, &*who.name])?;
                    fresh_people.push(who);
                    n
                }
            };
            let flags = l.flags | if d.item.recovered { flag::RECOVERED } else { 0 };
            let size = u32::try_from(l.size).unwrap_or(u32::MAX);
            let date = (l.date != NO_DATE).then_some(l.date);
            message.execute(params![
                id,
                folder,
                p.file,
                p.at as i64,
                p.len as i64,
                l.kind as u8,
                flags,
                date,
                person_id,
                size,
                l.print as i64,
                l.mid as i64,
                l.zone,
                l.opening as i64
            ])?;
            letter.execute(params![id, l.subject, l.from.name, l.from.address, l.recipients, l.preview, l.labels, l.zone])?;
            let names: Vec<&str> = l.files.iter().filter(|f| f.flags & INLINE == 0).map(|f| f.name.as_str()).collect();
            words.execute(params![
                id,
                query::spread(&l.subject),
                query::spread(&format!("{} {}", l.from.name, l.from.address)),
                query::spread(&l.all_recipients),
                l.body,
                query::spread(&l.labels),
                query::spread(&names.join("\n"))
            ])?;
            for (step, h) in l.answers.iter().enumerate() {
                answer.execute(params![id, step as i64, *h as i64])?;
            }
            for (n, q) in l.quotes.iter().enumerate() {
                let opening = quotes::opening(&q.text);
                if opening == 0 && (q.at.is_none() || !q.is_signed()) {
                    continue;
                }
                let words = q.text.split_whitespace().count().min(1 << 20);
                quote.execute(params![
                    id,
                    n as i64,
                    q.level,
                    q.name,
                    q.address,
                    q.subject,
                    q.at,
                    q.or_at,
                    q.zone,
                    opening as i64,
                    words as i64
                ])?;
            }
            for h in &l.links {
                link.execute(params![id, *h as i64])?;
            }
            for w in &l.problems {
                bad += 1;
                problem.execute(params![l.subject, w, id])?;
            }
            for (idx, f) in l.files.into_iter().enumerate() {
                file_id += 1;
                let read_later =
                    f.flags & INLINE == 0 && f.size > 0 && f.size <= MAX_FILE as u64 && extract::wanted(&f.name, &f.mime);
                file.execute(params![
                    file_id,
                    id,
                    idx as i64,
                    f.name,
                    f.mime,
                    f.size as i64,
                    f.sort as u8,
                    f.flags,
                    i64::from(!read_later)
                ])?;
                files.push(FileRow {
                    message: id,
                    idx: idx as u32,
                    sort: f.sort,
                    flags: f.flags,
                    size: f.size,
                    name: f.name.into(),
                });
            }
            rows.push(Row {
                date: l.date,
                print: l.print,
                mid: l.mid,
                folder,
                person: person_id,
                thread: id,
                size,
                kind: l.kind as u8,
                flags,
                zone: l.zone,
            });
        }
    }
    save_folders(&t, &mut folders.fresh)?;
    if let Some(n) = next {
        db::set_meta(&t, "next", &serde_json::to_string(&n)?)?;
    }
    t.commit()?;
    // Shown only once safely stored.
    write(&a.people).extend(fresh_people);
    write(&a.files).extend(files);
    write(&a.rows).extend(rows);
    a.problems.fetch_add(bad, Ordering::Relaxed);
    Ok(())
}

/// Groups letters into conversations by the ids they share.
fn threads(a: &Archive, c: &mut Connection) -> Result<()> {
    let n = read(&a.rows).len();
    let mut up: Vec<u32> = (0..=n as u32).collect();
    fn root(up: &mut [u32], mut x: u32) -> u32 {
        while up[x as usize] != x {
            up[x as usize] = up[up[x as usize] as usize];
            x = up[x as usize];
        }
        x
    }
    {
        let mut first: HashMap<i64, u32> = HashMap::with_capacity(n);
        let mut q = c.prepare("SELECT message, hash FROM links")?;
        let mut r = q.query([])?;
        while let Some(x) = r.next()? {
            let (m, h): (u32, i64) = (x.get(0)?, x.get(1)?);
            if m as usize > n {
                continue;
            }
            match first.entry(h) {
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(m);
                }
                std::collections::hash_map::Entry::Occupied(e) => {
                    let (x, y) = (root(&mut up, *e.get()), root(&mut up, m));
                    // The earliest letter leads the conversation.
                    up[x.max(y) as usize] = x.min(y);
                }
            }
        }
    }
    let t = c.transaction()?;
    {
        let mut q = t.prepare("UPDATE messages SET thread = ?2 WHERE id = ?1")?;
        for id in 1..=n as u32 {
            let r = root(&mut up, id);
            if r != id {
                q.execute([id, r])?;
            }
        }
    }
    t.execute_batch("DELETE FROM links;")?;
    t.commit()?;
    for (i, row) in write(&a.rows).iter_mut().enumerate() {
        row.thread = root(&mut up, i as u32 + 1);
    }
    Ok(())
}

struct Task {
    id: i64,
    message: u32,
    idx: usize,
    name: String,
    mime: String,
}

fn files(a: &Arc<Archive>, c: &mut Connection, notify: &Notify) -> Result<()> {
    let total: i64 = c.query_row("SELECT count(*) FROM attachments WHERE state = 0", [], |r| r.get(0))?;
    if total == 0 {
        return Ok(());
    }
    a.set_status(Stage::Attachments, 0, total as u64, false);
    notify();
    let helpers = std::thread::available_parallelism().map_or(2, |n| (n.get() / 5).clamp(1, 3));
    let mut readers: Vec<Reader> = (0..helpers).map(|_| Reader::default()).collect();
    let (mut done, mut after, mut told) = (0u64, 0i64, Instant::now());
    let source = a.source();
    while !a.stopped() {
        let tasks: Vec<Task> = c
            .prepare_cached(
                "SELECT id, message, idx, name, mime FROM attachments WHERE state = 0 AND id > ?1 ORDER BY id LIMIT 96",
            )?
            .query_map([after], |r| {
                Ok(Task {
                    id: r.get(0)?,
                    message: r.get(1)?,
                    idx: r.get::<_, i64>(2)? as usize,
                    name: r.get(3)?,
                    mime: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let Some(l) = tasks.last() else { break };
        after = l.id;
        let next = std::sync::atomic::AtomicUsize::new(0);
        let ticked = Mutex::new(Instant::now());
        let results: Mutex<Vec<(usize, std::result::Result<String, String>)>> = Mutex::default();
        std::thread::scope(|s| {
            for reader in &mut readers {
                let (tasks, next, results, source, ticked) = (&tasks, &next, &results, &source, &ticked);
                s.spawn(move || {
                    while let Some((n, t)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|n| Some((n, tasks.get(n)?))) {
                        if a.stopped() {
                            return;
                        }
                        let r = a
                            .place(t.message)
                            .map_err(|e| e.message)
                            .and_then(|p| source.read(p, Want::One(t.idx)).map_err(reason))
                            .and_then(|m| {
                                m.attachments
                                    .into_iter()
                                    .nth(t.idx)
                                    .and_then(|x| x.data)
                                    .ok_or_else(|| "it could not be read from the archive".into())
                            })
                            .and_then(|d| reader.read(&t.name, &t.mime, &d));
                        let so_far = {
                            let mut l = lock(results);
                            l.push((n, r));
                            l.len() as u64
                        };
                        if let Ok(mut t) = ticked.try_lock()
                            && t.elapsed() > Duration::from_millis(250)
                        {
                            *t = Instant::now();
                            a.set_status(Stage::Attachments, done + so_far, total as u64, false);
                            notify();
                        }
                    }
                });
            }
        });
        let t = c.transaction()?;
        for (n, r) in results.into_inner().unwrap_or_default() {
            let task = &tasks[n];
            let state = match r {
                Ok(text) => {
                    t.prepare_cached("INSERT INTO fts_files (rowid, name, body) VALUES (?1, ?2, ?3)")?.execute(params![
                        task.id,
                        query::spread(&task.name),
                        query::spread(&text)
                    ])?;
                    1
                }
                Err(why) => {
                    t.prepare_cached("INSERT INTO problems (place, what, message) VALUES (?1, ?2, ?3)")?.execute(params![
                        task.name,
                        format!("The words inside this attachment cannot be searched: {}.", one_line(&why, 200)),
                        task.message
                    ])?;
                    a.problems.fetch_add(1, Ordering::Relaxed);
                    2
                }
            };
            t.prepare_cached("UPDATE attachments SET state = ?2 WHERE id = ?1")?.execute([task.id, state])?;
            done += 1;
        }
        t.commit()?;
        a.set_status(Stage::Attachments, done, total as u64, false);
        if told.elapsed() > Duration::from_millis(250) {
            notify();
            told = Instant::now();
        }
    }
    Ok(())
}

/// Forgets everything that was read, so the archive can be read afresh.
pub fn reset(a: &Archive) -> Result<()> {
    a.index.close();
    let mut c = a.index.writer()?;
    let t = c.transaction()?;
    t.execute_batch(
        "DELETE FROM meta; DELETE FROM files; DELETE FROM folders; DELETE FROM people; DELETE FROM messages;
         DELETE FROM letters; DELETE FROM attachments; DELETE FROM links; DELETE FROM answers; DELETE FROM quotes; DELETE FROM problems;
         INSERT INTO fts (fts) VALUES ('delete-all'); INSERT INTO fts_files (fts_files) VALUES ('delete-all');",
    )?;
    t.commit()?;
    drop(c);
    a.load()
}

/// Paths are compared without regard to letter case, as Windows does.
pub fn same_path(a: &Path, b: &Path) -> bool {
    let full = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
    full(a).to_string_lossy().to_lowercase() == full(b).to_string_lossy().to_lowercase()
}
