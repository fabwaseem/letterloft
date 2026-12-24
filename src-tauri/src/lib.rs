// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
pub mod commands;
pub mod core;
pub mod db;
pub mod error;
pub mod platform;
pub mod service;

use platform::{Platform, WindowChrome};
use service::{App, Event};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_window_state::StateFlags;

/// Another folder for all of the app's data, for tests and for people who want it elsewhere.
const FOLDER: &str = "LETTERLOFT_DATA_DIR";

/// The window's place is kept beside the other data. The plugin joins this to the usual
/// folder, and an absolute path replaces it.
fn window_file() -> String {
    std::env::var_os(FOLDER)
        .filter(|d| !d.is_empty())
        .and_then(|d| std::path::absolute(d).ok())
        .map_or_else(|| ".window-state.json".into(), |d| d.join("window-state.json").to_string_lossy().into_owned())
}

fn data_dir(app: &tauri::App) -> tauri::Result<PathBuf> {
    match std::env::var_os(FOLDER) {
        Some(d) if !d.is_empty() => Ok(PathBuf::from(d)),
        _ => app.path().app_data_dir(),
    }
}

/// Files and folders named when the app was started.
fn named(args: impl Iterator<Item = String>, from: &std::path::Path) -> Vec<String> {
    args.skip(1)
        .filter(|a| !a.starts_with('-'))
        .map(|a| from.join(a))
        .filter(|p| p.exists())
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

pub fn run() {
    tracing_subscriber::fmt().with_max_level(tracing::Level::WARN).with_writer(std::io::stderr).init();
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
            let paths = named(args.into_iter(), std::path::Path::new(&cwd));
            if !paths.is_empty() {
                let _ = app.emit_to("main", "loft", Event::Open { paths });
            }
        }))
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_filename(window_file())
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .register_asynchronous_uri_scheme_protocol("loft", |ctx, request, responder| {
            let app = (ctx.webview_label() == "main")
                .then(|| ctx.app_handle().try_state::<Arc<App>>().map(|s| s.inner().clone()))
                .flatten();
            let path = request.uri().path().to_owned();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(match app {
                    Some(a) => commands::picture(&a, &path),
                    None => tauri::http::Response::default(),
                });
            });
        })
        .setup(|app| {
            let dir = data_dir(app)?;
            match std::fs::create_dir_all(&dir).map_err(Into::into).and_then(|()| App::open(dir.clone())) {
                Ok(state) => {
                    let state = Arc::new(state);
                    let handle = app.handle().clone();
                    state.start(Box::new(move |e| {
                        let _ = handle.emit_to("main", "loft", e);
                    }));
                    app.manage(state);
                }
                Err(e) => {
                    // The window is useless without its data, so say why and stop.
                    app.dialog()
                        .message(format!("{}\n\nFolder: {}\n{}", e.message, dir.display(), e.detail.unwrap_or_default()))
                        .title("Letterloft cannot start")
                        .kind(MessageDialogKind::Error)
                        .blocking_show();
                    std::process::exit(1);
                }
            }
            let cwd = std::env::current_dir().unwrap_or_default();
            app.manage(commands::Waiting(std::sync::Mutex::new(named(std::env::args(), &cwd))));
            if let Some(w) = app.get_webview_window("main") {
                Platform::attach(&w);
            }
            Ok(())
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!());
    if let Err(e) = built {
        tracing::error!("Letterloft stopped: {e}");
        std::process::exit(1);
    }
}
