// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! A read-only reader for Outlook data files (PST and OST), written from the public
//! [MS-PST] specification. Files come from anywhere, so every offset, count and length is
//! treated as hostile: reads are bounds-checked, walks are limited, and damage is reported
//! instead of stopping the whole file.
pub mod codec;
pub mod ltp;
pub mod messages;
pub mod ndb;

pub use messages::{FolderInfo, Outline, PstMessage};
pub use ndb::{Format, Pst};

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PstError {
    /// The file does not start like a PST or OST.
    NotPst,
    /// A version this reader does not know.
    Version(u16),
    /// Protected with Windows Information Protection.
    Protected,
    /// Part of the file is missing or does not make sense.
    Damaged(&'static str),
    Missing(&'static str),
    Io(std::io::ErrorKind),
}

impl fmt::Display for PstError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPst => write!(f, "this is not an Outlook data file"),
            Self::Version(v) => write!(f, "unknown Outlook file version {v}"),
            Self::Protected => write!(f, "the file is locked by Windows Information Protection"),
            Self::Damaged(what) => write!(f, "damaged {what}"),
            Self::Missing(what) => write!(f, "missing {what}"),
            Self::Io(k) => write!(f, "the disk could not be read ({k})"),
        }
    }
}
impl std::error::Error for PstError {}
impl From<std::io::Error> for PstError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.kind())
    }
}
pub type Result<T> = std::result::Result<T, PstError>;

/// Reads from any position without moving a shared cursor, so many threads can read at once.
pub trait ReadAt: Send + Sync {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize>;
    fn len(&self) -> u64;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl ReadAt for Vec<u8> {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(Vec::len(self));
        let n = buf.len().min(Vec::len(self) - start);
        buf[..n].copy_from_slice(&self[start..start + n]);
        Ok(n)
    }
    fn len(&self) -> u64 {
        Vec::len(self) as u64
    }
}

pub(crate) fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
pub(crate) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
pub(crate) fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at.checked_add(8)?)?.try_into().ok()?))
}
