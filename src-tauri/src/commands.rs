// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! What the page can ask for. Each command only checks its arguments, moves the work off
//! the main thread and passes it on.
use crate::core::danger;
use crate::error::{AppError, ErrorKind, Result};
use crate::service::evidence::{Case, CaseFacts, CaseLine};
use crate::service::export::{ExportAsk, What};
use crate::service::letters::{Letter, Raw};
use crate::service::missing::{Altered, FoundAgain, GoneLetter, GoneLine, Missing, Story};
use crate::service::search::{Ask, FileAsk, FileItem, FileLine, Item, Line, Opened, Timeline};
use crate::service::{App, Copies, CopyGroup, Library, OpenedFiles, Problem, Settings};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

type S<'a> = State<'a, Arc<App>>;

/// Paths from the command line, kept until the page is ready for them.
#[derive(Default)]
pub struct Waiting(pub Mutex<Vec<String>>);

async fn off<T: Send + 'static>(app: S<'_>, f: impl FnOnce(&Arc<App>) -> Result<T> + Send + 'static) -> Result<T> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f(&app))
        .await
        .unwrap_or_else(|e| Err(AppError::internal("This stopped unexpectedly.").detail(e)))
}

/// Debug builds can be told which file a dialog would have given, so tests need no mouse.
#[cfg(debug_assertions)]
fn picked_by_test() -> Option<Vec<PathBuf>> {
    let list = std::fs::read_to_string(std::env::var_os("LETTERLOFT_TEST_PICK")?).ok()?;
    Some(list.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect())
}
#[cfg(not(debug_assertions))]
fn picked_by_test() -> Option<Vec<PathBuf>> {
    None
}

enum Pick {
    Files,
    Folder,
    Save(String),
}

async fn pick(app: &AppHandle, title: &str, what: Pick) -> Result<Vec<PathBuf>> {
    let (app, title) = (app.clone(), title.to_owned());
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(p) = picked_by_test() {
            return p;
        }
        let d = app.dialog().file().set_title(title);
        let one = |p: Option<tauri_plugin_dialog::FilePath>| p.into_iter().collect::<Vec<_>>();
        let found = match what {
            Pick::Files => d
                .add_filter("Mail archives", &["pst", "ost", "mbox", "mbx", "eml", "msg"])
                // MBOX files from Thunderbird and Unix have no ending at all.
                .add_filter("All files", &["*"])
                .blocking_pick_files()
                .unwrap_or_default(),
            Pick::Folder => one(d.blocking_pick_folder()),
            Pick::Save(name) => one(d.set_file_name(name).blocking_save_file()),
        };
        found.into_iter().filter_map(|p| p.into_path().ok()).collect()
    })
    .await
    .map_err(|e| AppError::internal("The file dialog could not be opened.").detail(e))
}

#[tauri::command]
async fn library(app: S<'_>) -> Result<Library> {
    off(app, |a| a.library()).await
}

#[tauri::command]
async fn waiting_paths(waiting: State<'_, Waiting>) -> Result<Vec<String>> {
    Ok(std::mem::take(&mut *crate::service::archive::lock(&waiting.0)))
}

#[derive(Serialize)]
struct Added {
    ids: Vec<i64>,
    errors: Vec<(String, AppError)>,
}

#[tauri::command]
async fn add_paths(app: S<'_>, paths: Vec<String>) -> Result<Added> {
    off(app, move |a| {
        let mut out = Added { ids: vec![], errors: vec![] };
        for p in paths {
            match a.add(Path::new(&p), None, false) {
                Ok(id) => out.ids.push(id),
                Err(e) => out.errors.push((p, e)),
            }
        }
        Ok(out)
    })
    .await
}

#[tauri::command]
async fn pick_archives(handle: AppHandle, folder: bool) -> Result<Vec<String>> {
    let (title, what) = if folder { ("Open a folder of mail", Pick::Folder) } else { ("Open mail archives", Pick::Files) };
    Ok(pick(&handle, title, what).await?.into_iter().map(|p| p.to_string_lossy().into_owned()).collect())
}

#[tauri::command]
async fn pick_folder(handle: AppHandle, title: String) -> Result<Option<String>> {
    Ok(pick(&handle, &title, Pick::Folder).await?.pop().map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn open_sample(app: S<'_>) -> Result<i64> {
    off(app, |a| a.open_sample()).await
}

#[tauri::command]
async fn rename_archive(app: S<'_>, id: i64, name: String) -> Result<()> {
    off(app, move |a| a.rename(id, &name)).await
}

#[tauri::command]
async fn remove_archive(app: S<'_>, id: i64) -> Result<()> {
    off(app, move |a| a.remove(id)).await
}

#[tauri::command]
async fn pause_archive(app: S<'_>, id: i64) -> Result<()> {
    off(app, move |a| a.pause(id)).await
}

#[tauri::command]
async fn continue_archive(app: S<'_>, id: i64) -> Result<()> {
    off(app, move |a| a.go_on(id)).await
}

#[tauri::command]
async fn read_again(app: S<'_>, id: i64) -> Result<()> {
    off(app, move |a| a.read_again(id)).await
}

/// Asks where a missing archive is now. False when the reader closed the dialog.
#[tauri::command]
async fn find_archive(app: S<'_>, handle: AppHandle, id: i64, folder: bool) -> Result<bool> {
    let what = if folder { Pick::Folder } else { Pick::Files };
    let Some(p) = pick(&handle, "Find the archive", what).await?.pop() else { return Ok(false) };
    off(app, move |a| a.relocate(id, &p)).await.map(|()| true)
}

#[derive(Serialize)]
struct Problems {
    total: usize,
    lines: Vec<Problem>,
}

#[tauri::command]
async fn problems(app: S<'_>, archive: Option<i64>, from: usize, count: usize) -> Result<Problems> {
    off(app, move |a| a.problems(archive, from, count.min(1000)).map(|(total, lines)| Problems { total, lines })).await
}

#[tauri::command]
async fn save_problems(app: S<'_>, handle: AppHandle, archive: Option<i64>) -> Result<Option<String>> {
    let Some(p) = pick(&handle, "Save the list", Pick::Save("Letterloft problems.csv".into())).await?.pop() else {
        return Ok(None);
    };
    off(app, move |a| a.save_problems(archive, &p).map(|()| Some(p.display().to_string()))).await
}

#[tauri::command]
async fn open_list(app: S<'_>, ask: Ask) -> Result<Opened> {
    off(app, move |a| a.open_list(&ask)).await
}

#[tauri::command]
async fn lines(app: S<'_>, list: u32, from: usize, count: usize) -> Result<Vec<Line>> {
    off(app, move |a| a.lines(list, from, count)).await
}

#[tauri::command]
async fn find_in_list(app: S<'_>, list: u32, item: Item) -> Result<Option<usize>> {
    off(app, move |a| a.find_in_list(list, item)).await
}

#[tauri::command]
async fn list_part(app: S<'_>, list: u32, from: usize, to: usize) -> Result<Vec<Item>> {
    off(app, move |a| a.list_part(list, from, to.min(from.saturating_add(20_000)))).await
}

#[tauri::command]
async fn letter(app: S<'_>, item: Item, path: Vec<usize>) -> Result<Letter> {
    off(app, move |a| a.letter(item, &path)).await
}

#[tauri::command]
async fn thread(app: S<'_>, item: Item) -> Result<Vec<Line>> {
    off(app, move |a| a.thread(item)).await
}

#[tauri::command]
async fn check_files(app: S<'_>, item: Item, path: Vec<usize>) -> Result<Vec<Option<String>>> {
    off(app, move |a| a.check_files(item, &path)).await
}

#[tauri::command]
async fn raw_letter(app: S<'_>, item: Item, path: Vec<usize>) -> Result<Raw> {
    off(app, move |a| a.raw(item, &path)).await
}

#[tauri::command]
async fn look_inside(app: S<'_>, item: Item, path: Vec<usize>) -> Result<String> {
    off(app, move |a| a.look_inside(item, &path)).await
}

#[tauri::command]
async fn save_attachment(app: S<'_>, handle: AppHandle, item: Item, path: Vec<usize>, name: String) -> Result<Option<String>> {
    let name = crate::core::names::safe(&name, "attachment", 120);
    let Some(p) = pick(&handle, "Save attachment", Pick::Save(name)).await?.pop() else { return Ok(None) };
    off(app, move |a| a.save_attachment(item, &path, &p).map(|()| Some(p.display().to_string()))).await
}

#[tauri::command]
async fn open_copy(app: S<'_>, handle: AppHandle, item: Item, path: Vec<usize>) -> Result<String> {
    let p = off(app, move |a| a.copy_to_open(item, &path)).await?;
    // Tests check the copy itself; opening it would put another program on the screen.
    if picked_by_test().is_none() {
        handle.opener().open_path(p.to_string_lossy(), None::<&str>).map_err(|e| {
            AppError::new(ErrorKind::Io, "Windows has no program that opens this file.").hint("Save it instead.").detail(e)
        })?;
    }
    Ok(p.display().to_string())
}

/// All attachments of one letter, which is always free.
#[tauri::command]
async fn save_letter_files(app: S<'_>, handle: AppHandle, item: Item) -> Result<Option<u32>> {
    let Some(p) = pick(&handle, "Save all attachments to", Pick::Folder).await?.pop() else { return Ok(None) };
    off(app, move |a| {
        let files = a.files_of(item)?;
        a.save_file_list(files, p, false).map(Some)
    })
    .await
}

#[tauri::command]
async fn save_files(
    app: S<'_>,
    handle: AppHandle,
    list: Option<u32>,
    files: Vec<FileItem>,
    by_letter: bool,
) -> Result<Option<u32>> {
    let files = match list {
        Some(l) => app.whole_files(l)?.to_vec(),
        None => files,
    };
    let Some(p) = pick(&handle, "Save attachments to", Pick::Folder).await?.pop() else { return Ok(None) };
    off(app, move |a| a.save_file_list(files, p, by_letter).map(Some)).await
}

#[tauri::command]
async fn open_files(app: S<'_>, ask: FileAsk) -> Result<OpenedFiles> {
    off(app, move |a| a.open_files(&ask)).await
}

#[tauri::command]
async fn file_lines(app: S<'_>, list: u32, from: usize, count: usize) -> Result<Vec<FileLine>> {
    off(app, move |a| a.file_lines(list, from, count)).await
}

/// Letters that others answer or quote and no open archive holds.
#[tauri::command]
async fn missing(app: S<'_>, archive: Option<i64>, text: String) -> Result<Missing> {
    off(app, move |a| a.missing(archive, &text)).await
}

/// Letters that were missing until the newest archive was opened.
#[tauri::command]
async fn found_again(app: S<'_>) -> Result<Option<FoundAgain>> {
    off(app, |a| a.found_again()).await
}

#[tauri::command]
async fn gone_letter(app: S<'_>, key: String) -> Result<GoneLetter> {
    off(app, move |a| a.gone_letter(&key)).await
}

#[tauri::command]
async fn gone_in(app: S<'_>, item: Item) -> Result<Vec<GoneLine>> {
    off(app, move |a| a.gone_in(item)).await
}

#[tauri::command]
async fn save_missing(app: S<'_>, handle: AppHandle, archive: Option<i64>) -> Result<Option<u32>> {
    let Some(p) = pick(&handle, "Save the missing letters to", Pick::Folder).await?.pop() else { return Ok(None) };
    off(app, move |a| a.save_missing(archive, p).map(Some)).await
}

#[tauri::command]
async fn compare_quotes(app: S<'_>) -> Result<u32> {
    off(app, |a| a.compare_quotes()).await
}

#[tauri::command]
async fn altered_quotes(app: S<'_>) -> Result<Option<Altered>> {
    off(app, |a| Ok(a.altered_quotes().map(|x| (*x).clone()))).await
}

#[tauri::command]
async fn case_story(app: S<'_>, case: i64) -> Result<Story> {
    off(app, move |a| a.story(case)).await
}

#[tauri::command]
async fn add_rest(app: S<'_>, case: i64) -> Result<u32> {
    off(app, move |a| a.add_rest(case)).await
}

/// The first words of documents, for the small pages in the gallery.
#[tauri::command]
async fn first_words(app: S<'_>, files: Vec<FileItem>) -> Result<Vec<Option<String>>> {
    off(app, move |a| Ok(a.first_words(&files))).await
}

#[tauri::command]
async fn timeline(app: S<'_>, archive: Option<i64>, text: String, who: String, zone: i16) -> Result<Timeline> {
    off(app, move |a| a.timeline(archive, &text, &who, zone)).await
}

#[tauri::command]
async fn copies(app: S<'_>) -> Result<Copies> {
    off(app, |a| a.copies()).await
}

#[tauri::command]
async fn copy_groups(app: S<'_>, from: usize, count: usize) -> Result<Vec<CopyGroup>> {
    off(app, move |a| a.copy_groups(from, count)).await
}

#[tauri::command]
async fn star(app: S<'_>, items: Vec<Item>, on: bool) -> Result<()> {
    off(app, move |a| a.star(&items, on)).await
}

#[tauri::command]
async fn save_search(app: S<'_>, name: String, query: String) -> Result<i64> {
    off(app, move |a| a.save_search(&name, &query)).await
}

#[tauri::command]
async fn delete_search(app: S<'_>, id: i64) -> Result<()> {
    off(app, move |a| a.delete_search(id)).await
}

#[tauri::command]
async fn used_search(app: S<'_>, query: String) -> Result<()> {
    off(app, move |a| a.used_search(&query)).await
}

#[tauri::command]
async fn forget_recent(app: S<'_>) -> Result<()> {
    off(app, |a| a.forget_recent()).await
}

#[tauri::command]
async fn change_settings(app: S<'_>, part: serde_json::Value) -> Result<Settings> {
    off(app, move |a| a.change(part)).await
}

#[tauri::command]
async fn export(app: S<'_>, ask: ExportAsk) -> Result<u32> {
    off(app, move |a| a.export(ask)).await
}

#[tauri::command]
async fn cancel_job(app: S<'_>, id: u32) -> Result<()> {
    app.cancel_job(id);
    Ok(())
}

#[derive(Deserialize)]
struct PrintAsk {
    what: What,
    #[serde(default)]
    path: Vec<usize>,
}

#[tauri::command]
async fn print_page(app: S<'_>, ask: PrintAsk) -> Result<String> {
    off(app, move |a| {
        let items = a.which(&ask.what)?;
        if items.len() > 200 {
            return Err(AppError::input("At most 200 letters can be printed at once.")
                .hint("Export them as one PDF and print that instead."));
        }
        a.print_page(&items, &ask.path, a.settings().text_size)
    })
    .await
}

#[tauri::command]
async fn cases(app: S<'_>) -> Result<Vec<CaseLine>> {
    off(app, |a| a.cases()).await
}

#[tauri::command]
async fn case(app: S<'_>, id: i64) -> Result<Case> {
    off(app, move |a| a.case(id)).await
}

#[tauri::command]
async fn new_case(app: S<'_>, facts: CaseFacts) -> Result<i64> {
    off(app, move |a| a.new_case(&facts)).await
}

#[tauri::command]
async fn change_case(app: S<'_>, id: i64, facts: CaseFacts) -> Result<()> {
    off(app, move |a| a.change_case(id, &facts)).await
}

#[tauri::command]
async fn delete_case(app: S<'_>, id: i64) -> Result<()> {
    off(app, move |a| a.delete_case(id)).await
}

#[tauri::command]
async fn add_to_case(app: S<'_>, id: i64, what: What) -> Result<u32> {
    off(app, move |a| {
        let items = a.which(&what)?;
        a.add_to_case(id, items)
    })
    .await
}

#[tauri::command]
async fn remove_from_case(app: S<'_>, id: i64, items: Vec<i64>) -> Result<()> {
    off(app, move |a| a.remove_from_case(id, &items)).await
}

#[tauri::command]
async fn note_on_item(app: S<'_>, id: i64, item: i64, note: String) -> Result<()> {
    off(app, move |a| a.note_on_item(id, item, &note)).await
}

#[tauri::command]
async fn check_sources(app: S<'_>, id: i64) -> Result<u32> {
    off(app, move |a| a.check_sources(id)).await
}

#[tauri::command]
async fn package_case(app: S<'_>, handle: AppHandle, id: i64) -> Result<Option<u32>> {
    let Some(p) = pick(&handle, "Write the package to", Pick::Folder).await?.pop() else { return Ok(None) };
    off(app, move |a| a.package(id, p).map(Some)).await
}

#[tauri::command]
async fn export_own_data(app: S<'_>, handle: AppHandle) -> Result<Option<String>> {
    let Some(p) = pick(&handle, "Export your Letterloft data", Pick::Save("Letterloft data.json".into())).await?.pop() else {
        return Ok(None);
    };
    off(app, move |a| a.export_own_data(&p).map(|()| Some(p.display().to_string()))).await
}

/// Opens a web or mail address in the reader's own browser or mail program.
#[tauri::command]
async fn open_link(handle: AppHandle, url: String) -> Result<()> {
    let low = url.to_ascii_lowercase();
    if url.len() > 8000
        || url.chars().any(char::is_control)
        || !["https://", "http://", "mailto:"].iter().any(|p| low.starts_with(p))
    {
        return Err(AppError::input("Letterloft opens only web and mail links."));
    }
    if picked_by_test().is_some() {
        return Ok(());
    }
    handle
        .opener()
        .open_url(url, None::<&str>)
        .map_err(|e| AppError::new(ErrorKind::Io, "The link could not be opened.").detail(e))
}

/// Shows a file or folder in Explorer without opening it.
#[tauri::command]
async fn show_path(app: S<'_>, handle: AppHandle, path: Option<String>) -> Result<()> {
    let p = path.map_or_else(|| app.dir.join("library.db"), PathBuf::from);
    if !p.is_absolute() || !p.exists() {
        return Err(AppError::input("That file or folder is not there any more."));
    }
    if picked_by_test().is_some() {
        return Ok(());
    }
    handle.opener().reveal_item_in_dir(&p).map_err(|e| AppError::new(ErrorKind::Io, "The folder could not be opened.").detail(e))
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        library,
        waiting_paths,
        add_paths,
        pick_archives,
        pick_folder,
        open_sample,
        rename_archive,
        remove_archive,
        pause_archive,
        continue_archive,
        read_again,
        find_archive,
        problems,
        save_problems,
        open_list,
        lines,
        find_in_list,
        list_part,
        letter,
        thread,
        check_files,
        raw_letter,
        look_inside,
        save_attachment,
        open_copy,
        save_letter_files,
        save_files,
        open_files,
        file_lines,
        first_words,
        missing,
        found_again,
        gone_letter,
        gone_in,
        save_missing,
        compare_quotes,
        altered_quotes,
        case_story,
        add_rest,
        timeline,
        copies,
        copy_groups,
        star,
        save_search,
        delete_search,
        used_search,
        forget_recent,
        change_settings,
        export,
        cancel_job,
        print_page,
        cases,
        case,
        new_case,
        change_case,
        delete_case,
        add_to_case,
        remove_from_case,
        note_on_item,
        check_sources,
        package_case,
        export_own_data,
        open_link,
        show_path,
    ]
}

/// Answers `loft://localhost/…`, or `http://loft.localhost/…` on Windows: pictures from letters, and nothing else.
pub fn picture(app: &App, path: &str) -> tauri::http::Response<Vec<u8>> {
    let answer = |status: u16, kind: &str, body: Vec<u8>| {
        tauri::http::Response::builder()
            .status(status)
            .header("Content-Type", kind)
            .header("X-Content-Type-Options", "nosniff")
            .header("Content-Security-Policy", "default-src 'none'; sandbox")
            .header("Cache-Control", "no-store")
            .body(body)
            .unwrap_or_default()
    };
    let mut parts = path.trim_start_matches('/').split('/');
    let found = (|| match (parts.next()?, parts.next()?.parse().ok()?, parts.next()?, parts.next()) {
        ("part", archive, id, Some(at)) => {
            let at: Vec<usize> = at.split('-').take(20).map(str::parse).collect::<std::result::Result<_, _>>().ok()?;
            app.picture(Item { archive, id: id.parse().ok()? }, &at).map(|(k, b)| (k.to_owned(), b))
        }
        ("thumb", archive, file, side) => {
            let side = side.and_then(|s| s.parse().ok()).unwrap_or(320);
            let b = app.thumb(FileItem { archive, file: file.parse().ok()? }, side)?;
            danger::picture(&b).map(|k| (k.to_owned(), b))
        }
        _ => None,
    })();
    match found {
        Some((kind, b)) => answer(200, &kind, b),
        None => answer(404, "text/plain", vec![]),
    }
}
