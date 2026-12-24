// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Reads documents in a separate copy of the program. If a hostile file crashes, hangs or
//! uses too much memory, only that copy is lost and the file is marked as unreadable.
use crate::core::extract;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// The program that answers `ARGUMENT`; this one, unless a test names another.
pub static PROGRAM: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
pub const ARGUMENT: &str = "--read-documents";
/// Comes before each answer, since parsers sometimes print messages of their own.
const MARK: &[u8; 8] = b"\x01\x02loft\x03\x04";
const PATIENCE: Duration = Duration::from_secs(25);
#[cfg(windows)]
const MEMORY: usize = 1 << 30;
/// Counts libraries and reserved addresses as well, so it has to be larger here.
#[cfg(unix)]
const MEMORY: usize = 3 << 30;

fn read_u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
fn read_block(r: &mut impl Read, most: u32) -> std::io::Result<Vec<u8>> {
    let n = read_u32(r)?;
    if n > most {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut b = vec![0; n as usize];
    r.read_exact(&mut b)?;
    Ok(b)
}
fn write_block(w: &mut impl Write, b: &[u8]) -> std::io::Result<()> {
    w.write_all(&(b.len() as u32).to_le_bytes())?;
    w.write_all(b)
}

/// On Windows the parent sets the limits, through a job object. Elsewhere the helper asks for
/// its own before it sees any document. macOS accepts the request but does not enforce it.
fn limit_self() {
    #[cfg(unix)]
    {
        let most = libc::rlimit { rlim_cur: MEMORY as libc::rlim_t, rlim_max: MEMORY as libc::rlim_t };
        // SAFETY: the structure lives through the call.
        unsafe { libc::setrlimit(libc::RLIMIT_AS, &most) };
    }
}

/// The whole life of the helper process: read a document, answer with its words, repeat.
pub fn serve() {
    std::panic::set_hook(Box::new(|_| {}));
    limit_self();
    let mut input = std::io::stdin().lock();
    loop {
        let (Ok(name), Ok(mime), Ok(data)) =
            (read_block(&mut input, 1 << 16), read_block(&mut input, 1 << 12), read_block(&mut input, u32::MAX))
        else {
            return;
        };
        let (name, mime) = (String::from_utf8_lossy(&name).into_owned(), String::from_utf8_lossy(&mime).into_owned());
        // Deeply nested documents need a lot of stack.
        let r = std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || extract::text(&name, &mime, &data))
            .map(|t| t.join().unwrap_or_else(|_| Err("the file is damaged".into())));
        let (code, text) = match r {
            Ok(Ok(t)) => (1u8, t),
            Ok(Err(e)) => (0, e),
            Err(e) => (0, e.to_string()),
        };
        let mut out = std::io::stderr().lock();
        let sent = out
            .write_all(MARK)
            .and_then(|()| out.write_all(&[code]))
            .and_then(|()| write_block(&mut out, text.as_bytes()))
            .and_then(|()| out.flush());
        if sent.is_err() {
            return;
        }
    }
}

struct Running {
    child: Child,
    answers: mpsc::Receiver<std::io::Result<(u8, Vec<u8>)>>,
    _limits: Option<Limits>,
}
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One helper, started when first needed and again after it was lost.
#[derive(Default)]
pub struct Reader(Option<Running>);

impl Reader {
    fn start() -> std::io::Result<Running> {
        let mut c = Command::new(match PROGRAM.get() {
            Some(p) => p.clone(),
            None => std::env::current_exe()?,
        });
        c.arg(ARGUMENT).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console at all, since the host of one would be a second process, which the
            // limits below forbid.
            c.creation_flags(0x0000_0008);
        }
        let mut child = c.spawn()?;
        let limits = Limits::apply(&child);
        let mut out = std::io::BufReader::new(child.stderr.take().ok_or(std::io::ErrorKind::BrokenPipe)?);
        let (tx, answers) = mpsc::channel();
        std::thread::spawn(move || {
            loop {
                let mut code = [0];
                let mut seen = 0;
                let r = std::iter::from_fn(|| {
                    if seen == MARK.len() {
                        return None;
                    }
                    let mut b = [0];
                    Some(out.read_exact(&mut b).map(|()| {
                        seen = if b[0] == MARK[seen] { seen + 1 } else { usize::from(b[0] == MARK[0]) };
                    }))
                })
                .collect::<std::io::Result<()>>()
                .and_then(|()| out.read_exact(&mut code))
                .and_then(|()| read_block(&mut out, extract::MAX_TEXT as u32 + 1024))
                .map(|b| (code[0], b));
                let stop = r.is_err();
                if tx.send(r).is_err() || stop {
                    return;
                }
            }
        });
        Ok(Running { child, answers, _limits: limits })
    }

    pub fn read(&mut self, name: &str, mime: &str, data: &[u8]) -> Result<String, String> {
        if self.0.is_none() {
            self.0 = Some(Self::start().map_err(|e| format!("the document reader could not start ({e})"))?);
        }
        let Some(r) = &mut self.0 else { return Err("the document reader could not start".into()) };
        let sent = r.child.stdin.as_mut().map_or(Err(std::io::ErrorKind::BrokenPipe.into()), |i| {
            write_block(i, name.as_bytes())?;
            write_block(i, mime.as_bytes())?;
            write_block(i, data)?;
            i.flush()
        });
        let answer = match sent {
            Ok(()) => r.answers.recv_timeout(PATIENCE),
            Err(_) => Err(mpsc::RecvTimeoutError::Disconnected),
        };
        match answer {
            Ok(Ok((1, t))) => Ok(String::from_utf8_lossy(&t).into_owned()),
            Ok(Ok((_, e))) => Err(String::from_utf8_lossy(&e).into_owned()),
            other => {
                // Dropping it ends the process.
                self.0 = None;
                Err(if matches!(other, Err(mpsc::RecvTimeoutError::Timeout)) {
                    "reading it took too long".into()
                } else {
                    "reading it failed in a way that can happen with damaged or malicious files".into()
                })
            }
        }
    }
}

/// Caps on the helper's memory, and a promise that it ends when the app does.
#[cfg(windows)]
struct Limits(windows::Win32::Foundation::HANDLE);
// SAFETY: a job handle belongs to the whole process and may be used from any thread.
#[cfg(windows)]
unsafe impl Send for Limits {}
#[cfg(windows)]
impl Limits {
    fn apply(child: &Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::*;
        // SAFETY: the job handle is owned by the returned value and the structure lives
        // through the call.
        unsafe {
            let job = Self(CreateJobObjectW(None, None).ok()?);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
            info.BasicLimitInformation.ActiveProcessLimit = 1;
            info.ProcessMemoryLimit = MEMORY;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of_val(&info) as u32,
            )
            .ok()?;
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())).ok()?;
            Some(job)
        }
    }
}
#[cfg(windows)]
impl Drop for Limits {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed only here.
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}
#[cfg(not(windows))]
struct Limits;
#[cfg(not(windows))]
impl Limits {
    fn apply(_: &Child) -> Option<Self> {
        None
    }
}
