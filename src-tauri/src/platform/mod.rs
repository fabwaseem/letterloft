// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Code that depends on the operating system, behind one trait. macOS draws its own window
//! buttons, and on Linux the drawn ones need nothing from the system.
#[cfg(windows)]
mod windows;

/// What the custom title bar needs from the system.
pub trait WindowChrome {
    /// Connects the drawn maximise button to the system's own window features.
    fn attach(window: &tauri::WebviewWindow);
}

#[cfg(windows)]
pub use windows::Windows as Platform;

#[cfg(not(windows))]
pub struct Platform;
#[cfg(not(windows))]
impl WindowChrome for Platform {
    fn attach(_: &tauri::WebviewWindow) {}
}
