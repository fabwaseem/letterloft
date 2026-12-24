// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! The whole engine from opening a file to exports, on made and on published archives.
mod common;
use common::*;
use letterloft_lib::core::mapi::Want;
use letterloft_lib::service::archive::read;
use letterloft_lib::service::evidence::CaseFacts;
use letterloft_lib::service::export::{ExportAsk, Format, Outcome, What};
use letterloft_lib::service::search::{Ask, FileAsk, Item};
use letterloft_lib::service::{App, Event, export::Progress};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

/// An app whose jobs can be waited for.
fn listening(room: &Room) -> (Arc<App>, impl Fn(u32) -> Result<Outcome, String>) {
    let (tx, rx) = mpsc::channel::<Progress>();
    let tx = Mutex::new(tx);
    let app = Arc::new(App::open(room.0.join("data")).unwrap());
    app.start(Box::new(move |e| {
        if let Event::Job(p) = e {
            let _ = tx.lock().unwrap().send(p);
        }
    }));
    (app, move |id| {
        loop {
            let p = rx.recv_timeout(std::time::Duration::from_secs(120)).unwrap();
            if p.job == id
                && let Some(o) = p.finished
            {
                return Ok(o);
            }
            if p.job == id
                && let Some(e) = p.error
            {
                return Err(format!("{} {:?}", e.message, e.detail));
            }
        }
    })
}

fn files_in(d: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![d.to_owned()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() { stack.push(p) } else { out.push(p) }
        }
    }
    out.sort();
    out
}

#[test]
fn searches_by_words_people_dates_folders_and_attachments() {
    let room = Room::new("search");
    let app = room.app();
    let p = room.put("Shop.mbox", &mbox(&office()));
    let before = sha(&p);
    let id = app.add(&p, None, false).unwrap();
    let a = ready(&app, id);
    assert_eq!(letters(&a), 6);
    for (q, n) in [
        ("rye", 1),
        ("zanzibar", 1),
        ("from:ben", 1),
        ("from:ann@bakery.example", 1),
        ("to:ann", 4),
        ("subject:order", 2),
        ("after:2005 before:2010", 2),
        ("in:shop", 0),
        ("has:attachment", 2),
        ("type:pdf", 0),
        ("file:contract", 1),
        ("is:risky", 1),
        ("größe", 1),
        ("grosse", 0),
        ("cafe", 1),
        ("東京", 1),
        ("\"open early\"", 1),
        ("rye -sacks", 0),
        ("zanzibar from:zoe", 1),
        ("zanzibar from:ben", 0),
        ("zanzibar OR from:ben", 1),
        ("rye OR offer", 2),
        ("", 6),
    ] {
        assert_eq!(find(&app, q).len(), n, "{q}: {:?}", subjects(&app, &find(&app, q)));
    }
    let ask = |o: Ask| app.open_list(&o).unwrap();
    let all = ask(Ask::default());
    assert_eq!(
        all.years.iter().map(|y| (y.year, y.total)).collect::<Vec<_>>(),
        [(0, 1), (2004, 2), (2005, 1), (2009, 1), (2010, 1)]
    );
    assert_eq!(ask(Ask { year: Some(2004), month: Some(3), ..Ask::default() }).letters, 2);
    let g = ask(Ask { grouped: true, ..Ask::default() });
    assert_eq!((g.count, g.letters), (5, 6));
    let first = find(&app, "rye")[0];
    assert_eq!(app.thread(first).unwrap().len(), 2);
    app.star(&[first], true).unwrap();
    assert_eq!(find(&app, "is:starred"), [first]);

    let f = app.open_files(&FileAsk::default()).unwrap();
    assert_eq!(f.count, 3);
    assert_eq!(app.open_files(&FileAsk { text: "zanzibar".into(), ..FileAsk::default() }).unwrap().count, 1);
    assert!(app.file_lines(f.list, 0, 10).unwrap().iter().any(|l| l.risk.is_some()));
    let t = app.timeline(None, "", "", 0).unwrap();
    assert_eq!(t.months.iter().sum::<u32>(), 5);
    let t = app.timeline(None, "from:ben", "", 0).unwrap();
    assert_eq!((t.months.iter().sum::<u32>(), t.people), (1, 1));
    assert_eq!(app.timeline(None, "", "zoë", 0).unwrap().writers.len(), 1);

    // Reading it again keeps the star on the same letter.
    app.read_again(id).unwrap();
    ready(&app, id);
    assert_eq!(subjects(&app, &find(&app, "is:starred")), ["Flour order"]);
    assert_eq!(sha(&p), before);
}

#[test]
fn letters_are_shown_safely_and_attachments_saved_with_a_warning_mark() {
    let room = Room::new("safe");
    let app = room.app();
    let id = app.add(&room.put("a.mbox", &mbox(&office())), None, false).unwrap();
    ready(&app, id);
    let offer = find(&app, "subject:weekly")[0];
    let l = app.letter(offer, &[]).unwrap();
    let h = l.html.unwrap();
    assert!(h.contains("bold offer") && !h.contains("script") && !h.contains("tracker"), "{h}");
    assert_eq!(l.blocked, 1);
    let bad = find(&app, "from:eve")[0];
    let l = app.letter(bad, &[]).unwrap();
    assert!(l.files[0].risk.is_some() && l.files[1].risk.is_none());
    assert!(app.copy_to_open(bad, &[0]).is_err());
    let copy = app.copy_to_open(bad, &[1]).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), png());
    let mark = std::fs::read_to_string(format!("{}:Zone.Identifier", copy.display())).unwrap();
    assert!(mark.contains("ZoneId=3"));
    assert_eq!(app.picture(bad, &[1]).unwrap().0, "image/png");
    assert!(app.picture(bad, &[0]).is_none());
    let page = app.print_page(&[bad, offer], &[], 16).unwrap();
    assert!(page.contains("invoice.pdf.exe") && !page.contains("tracker"));
    let doc = find(&app, "zanzibar")[0];
    assert!(app.look_inside(doc, &[0]).unwrap().contains("zanzibar clause"));
}

fn ask(to: &Path, format: Format, list: u32) -> ExportAsk {
    ExportAsk {
        what: What { list: Some(list), items: vec![] },
        format,
        to: to.to_string_lossy().into_owned(),
        keep_folders: true,
        separate: false,
        attachments: true,
        skip_copies: false,
    }
}

#[test]
fn exports_can_be_opened_again_and_lose_nothing() {
    let room = Room::new("export");
    let (app, wait) = listening(&room);
    let id = app.add(&room.put("Shop.mbox", &mbox(&office())), None, false).unwrap();
    ready(&app, id);
    let list = app.open_list(&Ask::default()).unwrap().list;
    let out = room.0.join("out");
    std::fs::create_dir_all(&out).unwrap();

    let e = wait(app.export(ask(&out, Format::Eml, list)).unwrap()).unwrap();
    assert_eq!((e.letters, e.files, e.failures, e.rebuilt), (6, 6, 0, 0));
    let emls = files_in(Path::new(&e.folder));
    assert!(emls.iter().any(|p| p.to_string_lossy().contains("2004-03-01 0915 Flour order.eml")), "{emls:?}");
    let when =
        std::fs::metadata(emls.iter().find(|p| p.to_string_lossy().contains("0915")).unwrap()).unwrap().modified().unwrap();
    assert_eq!(when.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(), 1_078_128_900);
    let own: Vec<Vec<u8>> = office().iter().map(Made::raw).collect();
    for p in &emls {
        assert!(own.contains(&std::fs::read(p).unwrap()), "{p:?} is not byte for byte the same");
    }

    let m = wait(app.export(ask(&out, Format::Mbox, list)).unwrap()).unwrap();
    assert_eq!((m.letters, m.files), (6, 1));
    let again = app.add(&files_in(Path::new(&m.folder))[0], Some("Again".into()), false).unwrap();
    let b = ready(&app, again);
    let (x, y) = (app.archive(id).unwrap(), b);
    let prints = |a: &letterloft_lib::service::archive::Archive| {
        let mut v: Vec<u64> = read(&a.rows).iter().map(|r| r.print).collect();
        v.sort_unstable();
        v
    };
    assert_eq!(prints(&x), prints(&y));
    let c = app.copies().unwrap();
    assert_eq!((c.groups, c.extra), (6, 6));
    assert_eq!(app.copy_groups(0, 10).unwrap()[0].letters.len(), 2);
    let o = app.open_list(&Ask { hide_copies: true, ..Ask::default() }).unwrap();
    assert_eq!((o.letters, o.hidden_copies), (6, 6));
    let both = app.open_list(&Ask::default()).unwrap().list;
    let s = wait(app.export(ExportAsk { skip_copies: true, ..ask(&out, Format::Eml, both) }).unwrap()).unwrap();
    assert_eq!((s.letters, s.skipped_copies), (6, 6));

    let c = wait(app.export(ask(&out, Format::Csv, list)).unwrap()).unwrap();
    let csv = std::fs::read_to_string(Path::new(&c.folder).join("Letters.csv")).unwrap();
    assert!(csv.contains("2004-03-01T09:15:00+01:00") && csv.contains("'=cmd") && csv.contains("Größe"), "{csv}");
    assert_eq!(files_in(Path::new(&c.folder)).len(), 4);

    let p = wait(app.export(ask(&out, Format::Pdf, list)).unwrap()).unwrap();
    let pdf = std::fs::read(Path::new(&p.folder).join("Letters.pdf")).unwrap();
    let text = pdf_extract::extract_text_from_mem(&pdf).unwrap();
    for w in ["Flour order", "Forty sacks of rye", "Monday 1 March 2004", "contract.docx", "bold offer", "not fetched"] {
        assert!(text.contains(w), "{w} is missing:\n{text}");
    }
    let p = wait(app.export(ExportAsk { separate: true, ..ask(&out, Format::Pdf, list) }).unwrap()).unwrap();
    assert_eq!(files_in(Path::new(&p.folder)).iter().filter(|p| p.extension().is_some_and(|e| e == "pdf")).count(), 6);
}

#[test]
fn a_cancelled_export_leaves_nothing_behind() {
    let room = Room::new("cancel");
    let (app, wait) = listening(&room);
    let many: Vec<Made> = (0..400).flat_map(|_| office()).collect();
    let id = app.add(&room.put("a.mbox", &mbox(&many)), None, false).unwrap();
    ready(&app, id);
    let out = room.0.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let list = app.open_list(&Ask::default()).unwrap().list;
    let job = app.export(ask(&out, Format::Pdf, list)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    app.cancel_job(job);
    assert!(wait(job).unwrap_err().contains("Stopped"));
    assert_eq!(files_in(&out).len(), 0);
}

#[test]
fn evidence_packages_have_true_checksums_and_an_honest_log() {
    let room = Room::new("evidence");
    let (app, wait) = listening(&room);
    let p = room.put("Shop.mbox", &mbox(&office()));
    let id = app.add(&p, None, false).unwrap();
    ready(&app, id);
    let facts =
        CaseFacts { name: "Smith v. Bakery".into(), reference: "2024/17".into(), prefix: "SB-".into(), ..CaseFacts::default() };
    let case = app.new_case(&facts).unwrap();
    let list = app.open_list(&Ask::default()).unwrap().list;
    let items = app.which(&What { list: Some(list), items: vec![] }).unwrap();
    assert_eq!(wait(app.add_to_case(case, items.clone()).unwrap()).unwrap().letters, 6);
    assert_eq!(wait(app.add_to_case(case, items).unwrap()).unwrap().skipped_copies, 6);
    let c = app.case(case).unwrap();
    assert!(c.log_intact && c.items.len() == 6);
    app.note_on_item(case, c.items[0].id, "First contact").unwrap();
    app.remove_from_case(case, &[c.items[5].id]).unwrap();
    let out = room.0.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let o = wait(app.package(case, out.clone()).unwrap()).unwrap();
    assert_eq!((o.letters, o.failures), (5, 0), "{o:?}");
    let dir = PathBuf::from(&o.folder);
    let sums = std::fs::read_to_string(dir.join("Checksums.txt")).unwrap();
    assert_eq!(sums.lines().count(), 5 + 4);
    for l in sums.lines() {
        let (h, name) = l.split_once(" *").unwrap();
        assert_eq!(h, sha(&dir.join(name)), "{name}");
    }
    let report = pdf_extract::extract_text(dir.join("Report.pdf")).unwrap();
    for w in [
        "Smith v. Bakery",
        "not a legal certification",
        "SB-000001",
        "First contact",
        "The same before and after",
        "chain was checked",
    ] {
        assert!(report.contains(w), "{w} is missing:\n{report}");
    }
    assert!(report.contains(&sha(&p)));
    let pages = pdf_extract::extract_text(dir.join("Pages.pdf")).unwrap();
    assert!(pages.contains("SB-000005"));

    // A changed archive and a changed log both show.
    let mut b = std::fs::read(&p).unwrap();
    let at = b.windows(3).position(|w| w == b"rye").unwrap_or(500);
    b[at] = b'R';
    std::fs::write(&p, b).unwrap();
    let r = wait(app.check_sources(case).unwrap()).unwrap();
    assert_eq!(r.failures, 1);
    let db = rusqlite::Connection::open(room.0.join("data/library.db")).unwrap();
    db.execute("UPDATE case_log SET detail = 'nothing' WHERE id = 3", []).unwrap();
    assert!(!app.case(case).unwrap().log_intact);
}

#[test]
fn stopping_and_going_on_reads_every_letter_once() {
    let room = Room::new("resume");
    let many: Vec<Made> =
        (0..3000).flat_map(|n| office().into_iter().map(move |m| Made { subject: format!("{} {n}", m.subject), ..m })).collect();
    let p = room.put("big.mbox", &mbox(&many));
    let app = room.app();
    let id = app.add(&p, None, false).unwrap();
    let mut seen = vec![];
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        app.pause(id).unwrap();
        seen.push(letters(&app.archive(id).unwrap()));
        app.go_on(id).unwrap();
    }
    app.change(serde_json::json!({ "readAttachments": false })).unwrap();
    let a = app.archive(id).unwrap();
    let t = std::time::Instant::now();
    while letters(&a) < many.len() && t.elapsed().as_secs() < 100 {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(letters(&a), many.len(), "seen {seen:?}");
    assert_eq!(find(&app, "subject:2999").len(), 6);
    // A second start finds everything ready.
    drop(a);
    let again = App::open(room.0.join("data")).unwrap();
    assert_eq!(letters(&again.archive(id).unwrap()), many.len());
}

#[test]
fn folders_of_files_and_moved_archives() {
    let room = Room::new("folders");
    let app = room.app();
    for (i, m) in office().iter().enumerate() {
        room.put(&format!("mail/2004/In box/{i}.eml"), &m.raw());
    }
    room.put("mail/readme.txt", b"not mail at all");
    room.put("mail/Sent.sbd/Old", &mbox(&office()[..2]));
    let dir = room.0.join("mail");
    let id = app.add(&dir, None, false).unwrap();
    let a = ready(&app, id);
    assert_eq!(letters(&a), 8);
    let paths: Vec<String> = read(&a.folders).iter().map(|f| f.path.clone()).collect();
    assert!(paths.contains(&"2004/In box".into()) && paths.contains(&"Sent/Old".into()), "{paths:?}");
    assert_eq!(find(&app, "in:\"in box\"").len(), 6);
    let to = room.0.join("moved");
    a.source().close();
    std::fs::rename(&dir, &to).unwrap();
    assert!(app.library().unwrap().archives[0].info.missing);
    let i = Item { archive: id, id: 1 };
    assert!(app.letter(i, &[]).is_err());
    app.relocate(id, &to).unwrap();
    assert!(app.letter(i, &[]).is_ok());
    app.remove(id).unwrap();
    assert!(to.join("readme.txt").exists() && !room.0.join("data/indexes/1.db").exists());
    assert!(app.add(&room.put("x.pst", b"hello"), None, false).unwrap_err().message.contains("not look like"));
}

#[test]
fn all_archives_are_searched_together_and_old_paid_data_is_ignored() {
    let room = Room::new("all");
    {
        let app = room.app();
        let one = app.add(&room.put("one.mbox", &mbox(&office()[..2])), None, false).unwrap();
        let two = app.add(&room.put("two.mbox", &mbox(&office()[2..5])), None, false).unwrap();
        ready(&app, one);
        ready(&app, two);
        assert_eq!(find(&app, "").len(), 5);
    }
    // Versions before 0.1.0 kept a licence key, the start of a trial and one chosen archive.
    let c = rusqlite::Connection::open(room.0.join("data/library.db")).unwrap();
    c.execute_batch(
        r#"INSERT OR REPLACE INTO settings VALUES ('licence', 'LL1.x.y'), ('trial', '1'),
           ('settings', '{"theme":"dark","active":1}');"#,
    )
    .unwrap();
    drop(c);
    let app = room.app();
    assert_eq!(app.settings().theme, "dark");
    assert_eq!(find(&app, "").len(), 5);
}

/// Letters written into a PST by another program must come back with everything in them.
#[test]
fn pst_files_made_by_another_program_read_back() {
    use pstsmith::convert::{ManifestOptions, Output, mail::Converter};
    let room = Room::new("pst");
    let p = room.0.join("made.pst");
    let mut c = Converter::create(Output::File(p.clone()), &ManifestOptions::default()).unwrap();
    for (i, m) in office().iter().enumerate() {
        c.add_eml(&[if i % 2 == 0 { "Inbox" } else { "Sent" }], &m.raw()).unwrap();
    }
    c.finish().unwrap();
    let before = sha(&p);
    let (app, wait) = listening(&room);
    let id = app.add(&p, None, false).unwrap();
    let a = ready(&app, id);
    assert_eq!(letters(&a), 6);
    assert_eq!(a.problems.load(std::sync::atomic::Ordering::Relaxed), 0);
    let doc = find(&app, "zanzibar")[0];
    let m = app.mail(doc, Want::Everything).unwrap();
    assert_eq!(m.from.name, "Zoë Ångström");
    assert_eq!(m.attachments[0].data.as_deref(), Some(&docx("The zanzibar clause applies")[..]));
    assert!(m.body_text().contains("Größe: café, 東京"));
    let out = room.0.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let list = app.open_list(&Ask::default()).unwrap().list;
    let e = wait(app.export(ask(&out, Format::Eml, list)).unwrap()).unwrap();
    assert_eq!((e.letters, e.rebuilt), (6, 6));
    // The rebuilt files hold the same letters as the archive.
    let back = app.add(Path::new(&e.folder), Some("back".into()), false).unwrap();
    ready(&app, back);
    assert_eq!(app.copies().unwrap().groups, 6);
    assert_eq!(sha(&p), before, "the archive was changed");
}

#[test]
fn published_archives_open_without_being_changed() {
    let expected = [
        ("tika/testPST.pst", 7),
        ("tika/testPST_variousBodyTypes.pst", 4),
        ("libpst/dist-list.pst", 4),
        ("libpst/passworded.pst", 3),
        ("ms/Empty.pst", 0),
        ("pstx/enron.pst", 71),
        ("libpst/example-2013.ost", 3),
        ("pstx/test.ost", 183),
        ("pstx/testpdf.ost", 162),
        ("tika/testMBOX_complex.mbox", 0),
        ("poi", 0),
    ];
    let room = Room::new("published");
    let app = room.app();
    for (name, n) in expected {
        let Some(p) = published(name) else {
            eprintln!("{name} is not on this PC, see the README");
            continue;
        };
        let files = if p.is_dir() { files_in(&p) } else { vec![p.clone()] };
        let before: Vec<String> = files.iter().map(|f| sha(f)).collect();
        let id = app.add(&p, None, false).unwrap();
        let a = ready(&app, id);
        println!(
            "{name}: {} letters, {} attachments, {} problems",
            letters(&a),
            read(&a.files).len(),
            a.problems.load(std::sync::atomic::Ordering::Relaxed)
        );
        assert!(letters(&a) >= n, "{name}");
        for i in 1..=letters(&a) as u32 {
            let item = Item { archive: id, id: i };
            app.letter(item, &[]).unwrap();
            app.eml(item).unwrap();
        }
        let after: Vec<String> = files.iter().map(|f| sha(f)).collect();
        assert_eq!(before, after, "{name} was changed");
    }
    app.copies().unwrap();
}

#[test]
fn what_is_lost_from_a_damaged_outlook_file_is_said() {
    let room = Room::new("cut");
    let app = room.app();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.fixtures/published/tika/testPST.pst");
    let Ok(whole) = std::fs::read(source) else { return };
    let said = |name: &str, b: &[u8]| {
        let p = room.0.join(name);
        std::fs::write(&p, b).unwrap();
        let id = app.add(&p, None, false).unwrap();
        ready(&app, id);
        let (_, lines) = app.problems(Some(id), 0, 100).unwrap();
        lines.into_iter().map(|l| l.what).collect::<Vec<_>>().join("\n")
    };
    let whole_says = said("whole.pst", &whole);
    assert!(!whole_says.contains("missing") && !whole_says.contains("checksums"), "{whole_says}");
    assert!(said("cut.pst", &whole[..whole.len() * 6 / 10]).contains("The end of this file is missing"));
    // One letter's text changed inside the file, past everything the index needs.
    let mut bent = whole.clone();
    for at in (0x4400..bent.len()).step_by(9973) {
        bent[at] ^= 0x41;
    }
    let s = said("bent.pst", &bent);
    assert!(s.contains("checksums") || s.contains("damaged"), "{s}");
}

#[test]
fn an_impossibly_large_letter_is_cut_and_said() {
    use std::io::{Seek, SeekFrom, Write};
    let room = Room::new("giant");
    let app = room.app();
    let p = room.0.join("giant.mbox");
    let letter = |n: u32| {
        format!(
            "From a@b.example Thu Jan  1 00:00:00 1998\nFrom: a@b.example\nSubject: letter {n}\nDate: Thu, 1 Jan 1998 00:00:00 +0000\n\nhello {n}\n\n"
        )
    };
    let mut f = std::fs::File::create(&p).unwrap();
    // A hole instead of 2 GB of real zeros. Other systems leave one by themselves.
    #[cfg(windows)]
    std::process::Command::new("fsutil").args(["sparse", "setflag"]).arg(&p).output().unwrap();
    f.write_all(letter(1).as_bytes()).unwrap();
    f.write_all(letter(2).as_bytes()).unwrap();
    f.seek(SeekFrom::Start(2 << 30)).unwrap();
    f.write_all(b"\n\n").unwrap();
    f.write_all(letter(3).as_bytes()).unwrap();
    drop(f);
    let id = app.add(&p, None, false).unwrap();
    let a = ready(&app, id);
    assert_eq!(letters(&a), 3);
    let (_, lines) = app.problems(Some(id), 0, 10).unwrap();
    assert!(lines.len() == 1 && lines[0].what.contains("larger than 512 MB"), "{lines:?}");
    let shown = app.letter(Item { archive: id, id: 2 }, &[]).unwrap();
    assert_eq!(shown.subject, "letter 2");
    assert!(app.eml(Item { archive: id, id: 2 }).is_err());
}
