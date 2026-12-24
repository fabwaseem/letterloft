// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Opening one letter: what the page shows, the pictures inside it, saving attachments and
//! the printed page. Nothing from a letter reaches the page without being checked here.
use super::archive::{INLINE, MESSAGE, lock, read};
use super::export::{Progress, Result2};
use super::search::{FileItem, Item};
use super::{App, Event};
use crate::core::mail::{Kind, Mail, Person, one_line};
use crate::core::mapi::Want;
use crate::core::{danger, dates, eml, extract, html, msg, names, paper, rfc822};
use crate::error::{AppError, ErrorKind, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

/// A letter kept for a moment, since its pictures are asked for one by one.
pub struct Cached {
    item: Item,
    path: Vec<usize>,
    mail: Arc<Mail>,
}

/// Lets only a few pictures be unpacked at once.
#[derive(Default)]
pub struct Gate(Mutex<u32>, Condvar);
struct Pass<'a>(&'a Gate);
impl Gate {
    fn enter(&self) -> Pass<'_> {
        let mut n = lock(&self.0);
        while *n >= 4 {
            n = self.1.wait(n).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        *n += 1;
        Pass(self)
    }
}
impl Drop for Pass<'_> {
    fn drop(&mut self) {
        *lock(&self.0.0) -= 1;
        self.0.1.notify_one();
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileView {
    pub idx: usize,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub sort: danger::Sort,
    pub risk: Option<String>,
    pub inline: bool,
    pub message: bool,
    pub link: Option<String>,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Letter {
    pub archive: i64,
    pub id: u32,
    pub path: Vec<usize>,
    pub kind: Kind,
    pub subject: String,
    pub from: Person,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    pub reply_to: Vec<Person>,
    pub date: Option<i64>,
    pub zone: Option<i16>,
    pub received: Option<i64>,
    pub html: Option<String>,
    pub text: Option<String>,
    pub links: Vec<String>,
    /// Things that would have been fetched from the internet and were not.
    pub blocked: u32,
    pub files: Vec<FileView>,
    pub labels: Vec<String>,
    pub facts: Vec<(String, String)>,
    pub problems: Vec<String>,
    pub encrypted: bool,
    pub place: String,
    /// The archive holds the letter's own internet form, not only its parts.
    pub original: bool,
    pub starred: bool,
    pub cases: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Raw {
    pub text: String,
    pub cut: bool,
    pub original: bool,
    pub size: usize,
    pub sha256: String,
}

fn nested(data: &[u8], want: Want) -> Option<Mail> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if data.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) { msg::read(data, want) } else { Some(eml::read(data, want)) }
    }))
    .ok()
    .flatten()
}

fn unreadable(what: &str) -> AppError {
    AppError::new(ErrorKind::Unreadable, format!("{what} could not be read from the archive."))
        .hint("The archive may be damaged at this place. Other letters are not affected.")
}

/// Content ids as they are written in letters and in headers.
fn same_id(a: &str, b: &str) -> bool {
    let t = |s: &str| s.trim_matches(['<', '>', ' ']).to_lowercase();
    t(a) == t(b)
}

/// Where the page asks for pictures. WebView2 gives own addresses an http form.
#[cfg(windows)]
pub(crate) const LOFT: &str = "http://loft.localhost";
#[cfg(not(windows))]
pub(crate) const LOFT: &str = "loft://localhost";

/// The bodies as they go on the page, with pictures pointing at this app.
pub(crate) fn safe_body(item: Item, path: &[usize], m: &Mail) -> html::Safe {
    let base: String = path.iter().map(|p| format!("{p}-")).collect();
    let url = |i: usize| format!("{LOFT}/part/{}/{}/{base}{i}", item.archive, item.id);
    let find = |id: &str| {
        let by_id = m.attachments.iter().position(|a| a.cid.as_deref().is_some_and(|c| same_id(c, id)));
        by_id.or_else(|| m.attachments.iter().position(|a| a.name.eq_ignore_ascii_case(id))).map(url)
    };
    html::clean(m.html.as_deref().unwrap_or(""), &find)
}

impl App {
    pub fn mail(&self, item: Item, want: Want) -> Result<Mail> {
        let a = self.archive(item.archive)?;
        Ok(a.source().read(a.place(item.id)?, want)?)
    }

    /// A letter, or a letter attached to it, with everything inside.
    pub fn whole(&self, item: Item, path: &[usize]) -> Result<Arc<Mail>> {
        if let Some(c) = lock(&self.mails).iter().find(|c| c.item == item && c.path == path) {
            return Ok(c.mail.clone());
        }
        let mut mail = self.mail(item, Want::Everything)?;
        for i in path {
            let data = mail.attachments.into_iter().nth(*i).and_then(|a| a.data);
            mail = data.and_then(|d| nested(&d, Want::Everything)).ok_or_else(|| unreadable("The attached letter"))?;
        }
        let mail = Arc::new(mail);
        let size: u64 = mail.attachments.iter().map(|a| a.size).sum();
        let mut kept = lock(&self.mails);
        if size < 96 << 20 {
            kept.push_back(Cached { item, path: path.to_vec(), mail: mail.clone() });
        }
        while kept.len() > 4 {
            kept.pop_front();
        }
        Ok(mail)
    }

    pub fn letter(&self, item: Item, path: &[usize]) -> Result<Letter> {
        let a = self.archive(item.archive)?;
        let m = if path.is_empty() { self.mail(item, Want::Outline)? } else { (*self.whole(item, path)?).clone() };
        let has_html = m.html.as_ref().is_some_and(|h| !h.trim().is_empty());
        let safe = if has_html { safe_body(item, path, &m) } else { html::Safe::default() };
        let place = a.place(item.id)?;
        let kind = a.source().files.get(place.file as usize).map(|f| f.kind);
        let cases = self.cases_with(item)?;
        Ok(Letter {
            archive: item.archive,
            id: item.id,
            path: path.to_vec(),
            kind: m.kind,
            subject: one_line(&m.subject, 1000),
            date: m.when(),
            zone: m.zone,
            received: m.received,
            html: has_html.then_some(safe.html),
            text: m.text.filter(|t| !t.trim().is_empty()),
            links: safe.links,
            blocked: safe.blocked,
            files: m
                .attachments
                .iter()
                .enumerate()
                .map(|(idx, a)| FileView {
                    idx,
                    risk: danger::risk(&a.name, a.data.as_deref().map(|d| &d[..d.len().min(512)])).map(str::to_owned),
                    name: if a.name.trim().is_empty() { "Attachment without a name".into() } else { one_line(&a.name, 240) },
                    mime: a.mime.clone(),
                    size: a.size,
                    sort: danger::sort(&a.name, &a.mime),
                    inline: a.inline,
                    message: a.message || danger::sort(&a.name, &a.mime) == danger::Sort::Message,
                    link: a.link.clone(),
                    problem: a.problem.clone(),
                })
                .collect(),
            from: m.from,
            to: m.to,
            cc: m.cc,
            bcc: m.bcc,
            reply_to: m.reply_to,
            labels: m.labels,
            facts: m.facts,
            problems: m.problems,
            encrypted: m.encrypted,
            place: self.place_of(item)?,
            original: path.is_empty()
                && !matches!(kind, Some(crate::core::source::FileKind::Pst | crate::core::source::FileKind::Msg)),
            starred: read(&self.stars).contains(&item),
            cases,
        })
    }

    /// Looks into every attachment of a letter for things its name does not tell.
    pub fn check_files(&self, item: Item, path: &[usize]) -> Result<Vec<Option<String>>> {
        let m = self.whole(item, path)?;
        Ok(m.attachments.iter().map(|a| danger::inspect(&a.name, a.data.as_deref().unwrap_or(&[])).map(str::to_owned)).collect())
    }

    /// The letter as an EML file, and whether these are the archive's own bytes.
    pub fn eml(&self, item: Item) -> Result<(Vec<u8>, bool)> {
        let a = self.archive(item.archive)?;
        let (source, place) = (a.source(), a.place(item.id)?);
        if let Some(b) = source.original(place)? {
            return Ok((b, true));
        }
        Ok((rfc822::write(&source.read(place, Want::Everything)?), false))
    }

    pub fn raw(&self, item: Item, path: &[usize]) -> Result<Raw> {
        let (b, original) = if path.is_empty() {
            let m = self.mail(item, Want::Outline)?;
            match self.eml(item)? {
                // The headers Outlook kept are shown as they are, above the rebuilt letter.
                (b, true) => (b, true),
                (b, false) if m.headers.is_none() => (b, false),
                (b, false) => (b, false),
            }
        } else {
            (rfc822::write(&*self.whole(item, path)?), false)
        };
        const MOST: usize = 600_000;
        Ok(Raw {
            text: String::from_utf8_lossy(&b[..b.len().min(MOST)]).into_owned(),
            cut: b.len() > MOST,
            original,
            size: b.len(),
            sha256: rfc822::hex(&Sha256::digest(&b)),
        })
    }

    /// One attachment: its name and content.
    pub fn attachment(&self, item: Item, path: &[usize]) -> Result<(String, String, Vec<u8>)> {
        let Some((idx, outer)) = path.split_last() else { return Err(AppError::input("No attachment was named.")) };
        let cached = lock(&self.mails).iter().find(|c| c.item == item && c.path == outer).map(|c| c.mail.clone());
        let a = match cached {
            Some(m) => m.attachments.get(*idx).cloned(),
            None if outer.is_empty() => self.mail(item, Want::One(*idx))?.attachments.into_iter().nth(*idx),
            None => self.whole(item, outer)?.attachments.get(*idx).cloned(),
        };
        let a = a.ok_or_else(|| unreadable("This attachment"))?;
        let data = a.data.ok_or_else(|| match a.problem {
            Some(p) => unreadable("This attachment").detail(p),
            None => unreadable("This attachment"),
        })?;
        Ok((a.name, a.mime, data))
    }

    /// A picture inside a letter, judged by its content and never by its name.
    pub fn picture(&self, item: Item, path: &[usize]) -> Option<(&'static str, Vec<u8>)> {
        // The first picture of a letter brings the others with it.
        let (idx, outer) = path.split_last()?;
        let data = match self.whole(item, outer) {
            Ok(m) => m.attachments.get(*idx)?.data.clone()?,
            Err(_) => self.attachment(item, path).ok()?.2,
        };
        danger::picture(&data).map(|kind| (kind, data))
    }

    /// A small version of a picture for the gallery.
    pub fn thumb(&self, f: FileItem, side: u32) -> Option<Vec<u8>> {
        let _pass = self.gate.enter();
        let a = self.archive(f.archive).ok()?;
        let row = read(&a.files).get(f.file as usize)?.clone();
        let place = a.place(row.message).ok()?;
        let m = a.source().read(place, Want::One(row.idx as usize)).ok()?;
        let data = m.attachments.into_iter().nth(row.idx as usize)?.data?;
        danger::picture(&data)?;
        let i = paper::unpack(&data, side.clamp(32, 640))?;
        let mut out = std::io::Cursor::new(vec![]);
        if i.color().has_alpha() {
            i.write_to(&mut out, image::ImageFormat::Png).ok()?;
        } else {
            i.to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
        }
        Some(out.into_inner())
    }

    /// The words inside a document, read by the separate reader process.
    pub fn look_inside(&self, item: Item, path: &[usize]) -> Result<String> {
        let (name, mime, data) = self.attachment(item, path)?;
        if !extract::wanted(&name, &mime) {
            return Err(AppError::input("Letterloft cannot show the inside of this kind of file.")
                .hint("Save it, then open it with its own program."));
        }
        let mut text = super::worker::Reader::default()
            .read(&name, &mime, &data)
            .map_err(|e| AppError::new(ErrorKind::Unreadable, "The words in this file could not be read.").detail(e))?;
        if text.len() > 400_000 {
            let mut n = 400_000;
            while !text.is_char_boundary(n) {
                n -= 1;
            }
            text.truncate(n);
            text.push_str("\n…");
        }
        Ok(text)
    }

    pub fn first_words(&self, files: &[FileItem]) -> Vec<Option<String>> {
        let _pass = self.gate.enter();
        let mut reader = super::worker::Reader::default();
        let mut one = |f: &FileItem| -> Option<String> {
            let a = self.archive(f.archive).ok()?;
            let row = read(&a.files).get(f.file as usize)?.clone();
            // Large files would keep the others waiting, and risky ones stay closed.
            if row.size > 3_000_000 || row.flags & super::archive::RISK != 0 {
                return None;
            }
            let m = a.source().read(a.place(row.message).ok()?, Want::One(row.idx as usize)).ok()?;
            let x = m.attachments.into_iter().nth(row.idx as usize)?;
            if !extract::wanted(&x.name, &x.mime) {
                return None;
            }
            let t = reader.read(&x.name, &x.mime, &x.data?).ok()?;
            let t: String = t.lines().map(str::trim).filter(|l| !l.is_empty()).take(14).collect::<Vec<_>>().join("\n");
            (!t.is_empty()).then(|| t.chars().take(420).collect())
        };
        files.iter().take(64).map(&mut one).collect()
    }

    pub fn save_attachment(&self, item: Item, path: &[usize], to: &Path) -> Result<()> {
        let (_, _, data) = self.attachment(item, path)?;
        write_marked(to, &data)
    }

    /// Puts a copy in the app's own folder, marked as coming from the internet, and gives
    /// its path. Refuses anything that could run.
    pub fn copy_to_open(&self, item: Item, path: &[usize]) -> Result<PathBuf> {
        let (name, _, data) = self.attachment(item, path)?;
        if let Some(why) = danger::inspect(&name, &data) {
            return Err(AppError::input("Letterloft does not open this file.")
                .hint(format!("{why} You can still save it if you know it is safe.")));
        }
        let dir = opened(&self.dir);
        std::fs::create_dir_all(&dir)?;
        let dir = names::folder(&dir, &format!("{}-{}", item.archive, item.id))?;
        let to = dir.join(names::safe(&name, "attachment", 120));
        write_marked(&to, &data)?;
        Ok(PathBuf::from(names::shown(&to)))
    }

    /// Saves many attachments into a new folder.
    pub fn save_files(&self, files: &[FileItem], to: &Path, by_letter: bool, job: &super::export::Job) -> Result2 {
        let dir = names::folder(to, &format!("Letterloft attachments {}", super::export::stamp()))?;
        let mut out = super::export::Outcome::new(&dir);
        let mut last: Option<(Item, PathBuf)> = None;
        for (n, f) in files.iter().enumerate() {
            if job.stopped() {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(AppError::cancelled());
            }
            job.tell(self, n, files.len(), "Saving attachments");
            let r = (|| {
                let a = self.archive(f.archive)?;
                let row = read(&a.files).get(f.file as usize).cloned().ok_or_else(|| unreadable("This attachment"))?;
                let item = Item { archive: f.archive, id: row.message };
                let line = self.some_lines(&[item])?.pop();
                let day = line.as_ref().and_then(|l| l.date).map(|d| dates::iso(d, line.as_ref().and_then(|l| l.zone)));
                let place = if by_letter {
                    match &last {
                        Some((i, p)) if *i == item => p.clone(),
                        _ => {
                            let subject = line.as_ref().map_or("", |l| l.subject.as_str());
                            let name = format!("{} {subject}", day.as_deref().map_or("No date", |d| &d[..10]));
                            let p = names::folder(&dir, &names::safe(&name, "Letter", 70))?;
                            last = Some((item, p.clone()));
                            p
                        }
                    }
                } else {
                    dir.clone()
                };
                let (name, mime, data) = self.attachment(item, &[row.idx as usize])?;
                let mut name = names::safe(&name, "attachment", 120);
                if danger::ending(&name).is_empty() {
                    name.push_str(rfc822::extension(&mime));
                }
                let (mut file, path) = names::create(&place, &name)?;
                std::io::Write::write_all(&mut file, &data)?;
                drop(file);
                mark(&path, line.and_then(|l| l.date));
                Ok::<u64, AppError>(data.len() as u64)
            })();
            match r {
                Ok(b) => {
                    out.files += 1;
                    out.bytes += b;
                }
                Err(e) if matches!(e.kind, ErrorKind::Io) && e.message.contains("full") => {
                    let _ = std::fs::remove_dir_all(&dir);
                    return Err(e);
                }
                Err(e) => {
                    let name = self
                        .archive(f.archive)
                        .ok()
                        .and_then(|a| read(&a.files).get(f.file as usize).map(|r| r.name.to_string()));
                    out.fail(name.unwrap_or_default(), e);
                }
            }
        }
        out.report()?;
        Ok(out)
    }

    /// All attachments of one letter, by position in the archive's list.
    pub fn files_of(&self, item: Item) -> Result<Vec<FileItem>> {
        let a = self.archive(item.archive)?;
        let range = a.files_of(item.id);
        let files = read(&a.files);
        Ok(range
            .filter(|i| files[*i].flags & (INLINE | MESSAGE) != INLINE)
            .map(|i| FileItem { archive: a.id, file: i as u32 })
            .collect())
    }

    /// A page with several letters, ready for the printer. It holds no scripts and no
    /// addresses besides pictures of the letters themselves.
    pub fn print_page(&self, items: &[Item], path: &[usize], size: u8) -> Result<String> {
        let mut out = String::from(PRINT_HEAD);
        out.push_str(&format!("<style>body{{font-size:{}pt}}</style>", f32::from(size.clamp(13, 24)) * 0.68));
        for (n, item) in items.iter().take(200).enumerate() {
            let path = if items.len() == 1 { path } else { &[] };
            let l = self.letter(*item, path)?;
            let who = |v: &[Person]| v.iter().map(Person::full).collect::<Vec<_>>().join("; ");
            out.push_str(&format!(
                "<article><h1>{}</h1><dl>",
                text(if l.subject.is_empty() { "No subject" } else { &l.subject })
            ));
            let files: Vec<&str> = l.files.iter().filter(|f| !f.inline).map(|f| f.name.as_str()).collect();
            for (k, v) in [
                ("From", l.from.full()),
                ("To", who(&l.to)),
                ("Cc", who(&l.cc)),
                ("Bcc", who(&l.bcc)),
                ("Date", l.date.map_or_else(|| "No date".into(), |d| dates::long(d, l.zone))),
                ("Attachments", files.join("; ")),
                ("From archive", l.place.clone()),
            ] {
                if !v.is_empty() {
                    out.push_str(&format!("<dt>{k}</dt><dd>{}</dd>", text(&v)));
                }
            }
            out.push_str("</dl>");
            match (l.html, l.text) {
                (Some(h), _) => {
                    // Each letter's own styles stay inside that letter.
                    let (css, body) = match h.strip_prefix("<style>").and_then(|s| s.split_once("</style>")) {
                        Some((c, b)) => (c.to_owned(), b.to_owned()),
                        None => (String::new(), h),
                    };
                    out.push_str(&format!(
                        "<style>@scope (#l{n}) {{ {css} }}</style><div class=\"html\" id=\"l{n}\">{body}</div>"
                    ));
                }
                (None, t) => out.push_str(&format!("<div class=\"text\">{}</div>", text(&t.unwrap_or_default()))),
            }
            out.push_str("</article>");
        }
        Ok(out)
    }
}

const PRINT_HEAD: &str = "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" \
content=\"default-src 'none'; img-src http://loft.localhost loft: data:; style-src 'unsafe-inline'\"><title>Letterloft</title><style>\
@page{margin:16mm}body{font-family:Georgia,serif;line-height:1.5;color:#1d1f23;margin:0}article{break-after:page}\
article:last-child{break-after:auto}h1{font-size:1.5em;margin:0 0 .5em;line-height:1.25}\
dl{display:grid;grid-template-columns:max-content 1fr;gap:.15em 1.2em;margin:0 0 1.4em;padding:0 0 .9em;border-bottom:1px solid #999;\
font:.86em/1.45 'Segoe UI',sans-serif}dt{color:#666}dd{margin:0;overflow-wrap:anywhere}.text{white-space:pre-wrap;overflow-wrap:anywhere}\
.html{overflow-wrap:anywhere}img{max-width:100%;height:auto}table{max-width:100%}</style>";

/// Text made safe to stand in a page.
pub(crate) fn text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn opened(dir: &Path) -> PathBuf {
    dir.join("opened")
}
/// Copies made for opening are thrown away the next time the app starts.
pub fn clean_opened(dir: &Path) {
    let _ = std::fs::remove_dir_all(opened(dir));
}

/// Tells the system that a file came from outside: Windows then warns before running it, and
/// macOS checks it first. Linux has nothing of the kind.
/// The file also gets the date of its letter.
pub(crate) fn mark(path: &Path, date: Option<i64>) {
    // Drives formatted as FAT cannot hold the mark; the file is saved all the same.
    #[cfg(windows)]
    {
        let mut p = path.as_os_str().to_owned();
        p.push(":Zone.Identifier");
        let _ = std::fs::write(p, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(target_os = "macos")]
    let _ = xattr::set(path, "com.apple.quarantine", format!("0083;{:08x};Letterloft;", super::now()).as_bytes());
    // The mark counts as a change of the file, so the date has to come after it.
    if let Some(d) = date
        && let Ok(f) = std::fs::File::options().write(true).open(path)
    {
        super::export::set_time(&f, d);
    }
}

fn write_marked(to: &Path, data: &[u8]) -> Result<()> {
    std::fs::write(to, data)?;
    mark(to, None);
    Ok(())
}

impl App {
    pub(crate) fn job_event(&self, p: Progress) {
        self.tell(Event::Job(p));
    }
}
