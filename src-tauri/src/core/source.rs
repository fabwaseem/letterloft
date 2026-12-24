// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! An archive on disk: one file, or a folder full of them. Files are only ever opened for
//! reading, and other programs may keep using them meanwhile.
use super::mail::Mail;
use super::mapi::{Named, Want};
use super::pst::{Pst, PstMessage, ReadAt, messages};
use super::{eml, mbox, msg};
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// One message may not use more memory than this.
const MAX_MESSAGE: u64 = 512 << 20;
/// Letters above this size take turns, so that several at once cannot fill the memory.
const LARGE: u64 = 48 << 20;
static ONE_LARGE: Mutex<()> = Mutex::new(());
const TOO_LARGE: &str = "it is larger than 512 MB, which no mail program writes, so the archive is probably damaged there";

pub struct DiskFile {
    file: File,
    len: u64,
}

impl DiskFile {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        let mut o = std::fs::OpenOptions::new();
        o.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Let others read, write and delete, so opening an archive never gets in the way.
            o.share_mode(7);
        }
        let file = o.open(path)?;
        let len = file.metadata()?.len();
        Ok(Self { file, len })
    }
}

impl ReadAt for DiskFile {
    #[cfg(windows)]
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        std::os::windows::fs::FileExt::seek_read(&self.file, buf, offset)
    }
    #[cfg(unix)]
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        std::os::unix::fs::FileExt::read_at(&self.file, buf, offset)
    }
    fn len(&self) -> u64 {
        self.len
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    Pst,
    Mbox,
    Eml,
    Msg,
}

impl FileKind {
    pub fn code(self) -> i64 {
        self as i64
    }
    pub fn from_code(n: i64) -> Self {
        match n {
            0 => Self::Pst,
            1 => Self::Mbox,
            3 => Self::Msg,
            _ => Self::Eml,
        }
    }
}

/// Works out what a file is from its content first and its name second.
pub fn sniff(path: &Path) -> std::io::Result<Option<FileKind>> {
    let f = DiskFile::open(path)?;
    let mut b = vec![0; 4096];
    let n = f.read_at(0, &mut b).or_else(|e| if f.len == 0 { Ok(0) } else { Err(e) })?;
    let b = &b[..n];
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let in_maildir =
        path.parent().and_then(Path::file_name).is_some_and(|d| d.eq_ignore_ascii_case("cur") || d.eq_ignore_ascii_case("new"));
    Ok(if b.starts_with(b"!BDN") {
        Some(FileKind::Pst)
    } else if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        (ext == "msg").then_some(FileKind::Msg)
    } else if mbox::looks_like(b) {
        Some(FileKind::Mbox)
    } else if ext == "eml" || ((ext == "mht" || in_maildir) && header_like(b)) {
        Some(FileKind::Eml)
    } else {
        None
    })
}

fn header_like(b: &[u8]) -> bool {
    let c = b.iter().take(100).position(|c| !(33..127).contains(c));
    c.is_some_and(|c| c > 1 && b[c - 1] == b':')
}

/// Where a message is: which file, and where in it. For PST files `at` is the message's own
/// number; for the others it is a byte offset and `len` a length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub file: u32,
    pub at: u64,
    pub len: u64,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub kind: FileKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The archive itself is not where it was.
    Gone(PathBuf),
    /// This one message cannot be read.
    Broken(String),
}

type OpenPst = (Arc<Pst>, Arc<Named>);

/// Reads messages from the files of one archive, keeping them open between reads.
pub struct Source {
    pub files: Vec<FileEntry>,
    psts: Mutex<HashMap<u32, OpenPst>>,
    plain: Mutex<HashMap<u32, Arc<DiskFile>>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Source {
    pub fn new(files: Vec<FileEntry>) -> Self {
        Self { files, psts: Mutex::default(), plain: Mutex::default() }
    }

    fn entry(&self, file: u32) -> Result<&FileEntry, ReadError> {
        self.files.get(file as usize).ok_or_else(|| ReadError::Broken("its file is not part of this archive".into()))
    }

    pub fn pst(&self, file: u32) -> Result<OpenPst, ReadError> {
        if let Some(p) = lock(&self.psts).get(&file) {
            return Ok(p.clone());
        }
        let path = &self.entry(file)?.path;
        let f = DiskFile::open(path).map_err(|_| ReadError::Gone(path.clone()))?;
        let pst = Arc::new(Pst::open(Box::new(f)).map_err(|e| ReadError::Broken(e.to_string()))?);
        let names = Arc::new(messages::names(&pst));
        lock(&self.psts).insert(file, (pst.clone(), names.clone()));
        Ok((pst, names))
    }

    pub fn disk(&self, file: u32) -> Result<Arc<DiskFile>, ReadError> {
        if let Some(f) = lock(&self.plain).get(&file) {
            return Ok(f.clone());
        }
        let path = &self.entry(file)?.path;
        let f = Arc::new(DiskFile::open(path).map_err(|_| ReadError::Gone(path.clone()))?);
        let mut open = lock(&self.plain);
        // Folders of single messages can hold more files than a process may keep open.
        if open.len() > 64 {
            open.clear();
        }
        open.insert(file, f.clone());
        Ok(f)
    }

    /// Lets go of every file, so the archive can be moved or a drive removed.
    pub fn close(&self) {
        lock(&self.psts).clear();
        lock(&self.plain).clear();
    }

    /// The bytes of a message exactly as stored, for the kinds of file that have such a thing.
    pub fn stored(&self, p: Place) -> Result<Option<Vec<u8>>, ReadError> {
        if self.entry(p.file)?.kind == FileKind::Pst {
            return Ok(None);
        }
        let f = self.disk(p.file)?;
        if p.at >= f.len() && p.len > 0 {
            return Err(ReadError::Broken("the archive is shorter than it was when it was opened".into()));
        }
        let len = p.len.min(f.len().saturating_sub(p.at)).min(MAX_MESSAGE) as usize;
        let mut b = vec![0; len];
        let mut got = 0;
        while got < len {
            match f.read_at(p.at + got as u64, &mut b[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) => return Err(ReadError::Broken(format!("the disk could not be read ({})", e.kind()))),
            }
        }
        b.truncate(got);
        Ok(Some(b))
    }

    /// The original internet form of a message, if the archive has it.
    pub fn original(&self, p: Place) -> Result<Option<Vec<u8>>, ReadError> {
        // Never hand on a part as if it were the whole.
        if p.len > MAX_MESSAGE {
            return Err(ReadError::Broken(TOO_LARGE.into()));
        }
        Ok(match self.entry(p.file)?.kind {
            FileKind::Mbox => self.stored(p)?.map(mbox::unquote),
            FileKind::Eml => self.stored(p)?,
            _ => None,
        })
    }

    pub fn read(&self, p: Place, want: Want) -> Result<Mail, ReadError> {
        let kind = self.entry(p.file)?.kind;
        let _turn = (p.len > LARGE).then(|| lock(&ONE_LARGE));
        // Of an impossibly large letter, the start is enough to show what it is.
        let cut = p.len > MAX_MESSAGE && matches!(kind, FileKind::Mbox | FileKind::Eml);
        let p = if cut { Place { len: 1 << 20, ..p } } else { p };
        // A parser bug on a strange file must cost one message, never the app.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.read_inner(p, kind, want)));
        let mut r =
            r.unwrap_or_else(|_| Err(ReadError::Broken("its content is damaged in a way Letterloft does not understand".into())));
        if let (true, Ok(m)) = (cut, &mut r) {
            m.problems.push(
                "This letter is larger than 512 MB, so the archive is probably damaged there. Only its beginning is shown."
                    .into(),
            );
        }
        r
    }

    fn read_inner(&self, p: Place, kind: FileKind, want: Want) -> Result<Mail, ReadError> {
        match kind {
            FileKind::Pst => {
                let (pst, names) = self.pst(p.file)?;
                let nid = u32::try_from(p.at).map_err(|_| ReadError::Broken("its number is not valid".into()))?;
                PstMessage::open(&pst, &names, nid).map(|m| m.read(want)).map_err(|e| ReadError::Broken(e.to_string()))
            }
            FileKind::Msg if p.len > MAX_MESSAGE => Err(ReadError::Broken(TOO_LARGE.into())),
            FileKind::Msg => {
                let b = self.stored(p)?.unwrap_or_default();
                msg::read(&b, want).ok_or_else(|| ReadError::Broken("the Outlook message file is damaged".into()))
            }
            FileKind::Mbox => Ok(eml::read(&mbox::unquote(self.stored(p)?.unwrap_or_default()), want)),
            FileKind::Eml => Ok(eml::read(&self.stored(p)?.unwrap_or_default(), want)),
        }
    }
}
