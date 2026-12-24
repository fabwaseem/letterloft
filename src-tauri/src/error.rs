// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
use serde::Serialize;

/// Every failure the user can see: a plain sentence, what to do next, and the raw detail.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
pub struct AppError {
    pub kind: ErrorKind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// The archive is not where it was.
    Gone,
    /// This message or file cannot be read.
    Unreadable,
    Cancelled,
    Input,
    Io,
    Network,
    Internal,
}

pub type Result<T> = std::result::Result<T, AppError>;

impl AppError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into(), hint: None, detail: None }
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    pub fn detail(mut self, detail: impl std::fmt::Display) -> Self {
        self.detail = Some(detail.to_string());
        self
    }
    pub fn input(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Input, message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, message).hint("Try again. If it keeps happening, restart Letterloft.")
    }
    pub fn cancelled() -> Self {
        Self::new(ErrorKind::Cancelled, "Stopped.")
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        let (message, hint) = match e.kind() {
            K::NotFound => ("That file or folder is not there.", "Check that the drive is connected and try again."),
            K::PermissionDenied => (
                "Windows refused access to that file.",
                "Close Outlook or any other program using it, or choose a different folder.",
            ),
            K::StorageFull => ("The disk is full.", "Free some space, then try again."),
            // 32 and 33 are sharing and lock violations, which have no kind of their own.
            _ if matches!(e.raw_os_error(), Some(32 | 33)) => (
                "Another program has locked that file.",
                "Close Outlook, or wait until a backup or virus scan has finished, then try again.",
            ),
            _ => ("A file could not be read or written.", "Check that the drive is available and try again."),
        };
        Self::new(ErrorKind::Io, message).hint(hint).detail(e)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        if let rusqlite::Error::SqliteFailure(f, _) = &e
            && f.code == rusqlite::ErrorCode::DiskFull
        {
            return Self::new(ErrorKind::Io, "The disk is full, so the index could not be written.")
                .hint("Free some space, then continue reading the archive.");
        }
        Self::internal("Letterloft could not read or write its own index.").detail(e)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::internal("Some saved data could not be understood.").detail(e)
    }
}

impl From<crate::core::source::ReadError> for AppError {
    fn from(e: crate::core::source::ReadError) -> Self {
        use crate::core::source::ReadError as R;
        match e {
            R::Gone(path) => Self::new(ErrorKind::Gone, "The archive file is not where it was.")
                .hint("Connect the drive it is on, or use “Find the file” on the archive.")
                .detail(path.display()),
            R::Broken(why) => Self::new(ErrorKind::Unreadable, "This letter could not be read from the archive.").detail(why),
        }
    }
}
