// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Prevents a console window from opening beside the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The same program, started a second time by the app, reads documents in a process
    // that may crash without harm.
    if std::env::args().nth(1).as_deref() == Some(letterloft_lib::service::worker::ARGUMENT) {
        letterloft_lib::service::worker::serve();
        return;
    }
    letterloft_lib::run();
}
