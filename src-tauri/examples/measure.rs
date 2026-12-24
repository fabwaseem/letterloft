// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Opens an archive with the app's own engine and says how long each part takes.
//! cargo run --release --example measure -- <data folder> <archive> [query]...
use letterloft_lib::service::{
    App,
    archive::{Stage, lock, read},
    search::Ask,
    worker,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn memory() -> f64 {
    let ask = format!("(Get-Process -Id {}).PeakWorkingSet64", std::process::id());
    let o = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ask]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().unwrap_or(0.0) / 1e6
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exe = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("letterloft.exe");
    let _ = worker::PROGRAM.set(exe);
    let t = Instant::now();
    let app = Arc::new(App::open(PathBuf::from(&args[0])).unwrap());
    app.start(Box::new(|_| {}));
    println!("library open after {:.2} s", t.elapsed().as_secs_f64());
    let id = app.add(&PathBuf::from(&args[1]), None, false).unwrap();
    let a = app.archive(id).unwrap();
    let mut stage = None;
    let mut told = Instant::now();
    loop {
        let s = lock(&a.status).clone();
        if Some(s.stage) != stage || told.elapsed() > Duration::from_secs(20) {
            println!(
                "{:8.2} s  {:?} {}/{}  {} letters",
                t.elapsed().as_secs_f64(),
                s.stage,
                s.done,
                s.total,
                read(&a.rows).len()
            );
            stage = Some(s.stage);
            told = Instant::now();
        }
        let over = s.stage == Stage::Failed
            || a.index.with(|c| letterloft_lib::db::get_meta(c, "stage")).unwrap().as_deref() == Some("ready");
        if over {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("{:?}", lock(&a.status).error);
    println!("problems {}", a.problems.load(std::sync::atomic::Ordering::Relaxed));
    for q in std::iter::once("").chain(args[2..].iter().map(String::as_str)) {
        for round in 0..2 {
            let t = Instant::now();
            let o = app.open_list(&Ask { text: q.into(), grouped: false, ..Ask::default() }).unwrap();
            let l = t.elapsed();
            let t = Instant::now();
            app.lines(o.list, o.count.saturating_sub(60) / 2, 60).unwrap();
            println!(
                "{q:>20} round {round}: {} found in {:.1} ms, a page of lines in {:.1} ms",
                o.letters,
                l.as_secs_f64() * 1e3,
                t.elapsed().as_secs_f64() * 1e3
            );
        }
    }
    for round in 0..2 {
        let t = Instant::now();
        let m = app.missing(None, "").unwrap();
        println!(
            "missing letters round {round}: {} of {} looked at, {} readable, in {:.0} ms",
            m.total,
            m.searched,
            m.readable,
            t.elapsed().as_secs_f64() * 1e3
        );
    }
    let t = Instant::now();
    let c = app.copies().map(|_| "counted");
    println!("copies {c:?} in {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    let mut slowest = 0f64;
    for i in 0..200u32 {
        let t = Instant::now();
        app.letter(letterloft_lib::service::search::Item { archive: id, id: 1 + i * (read(&a.rows).len() as u32 / 201) }, &[])
            .unwrap();
        slowest = slowest.max(t.elapsed().as_secs_f64() * 1e3);
    }
    println!("slowest of 200 letters opened across the archive {slowest:.0} ms");
    println!("peak {:.0} MB", memory());
}
