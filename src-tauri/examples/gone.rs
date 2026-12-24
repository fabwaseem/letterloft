// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Lists the letters an archive misses: `cargo run --example gone -- <data folder> <archive>…`
use letterloft_lib::service::App;
use letterloft_lib::service::archive::{Stage, lock};
use letterloft_lib::service::export::Job;
use std::sync::Arc;

fn main() {
    let mut args = std::env::args().skip(1);
    let exe =
        std::env::current_exe().expect("has a path").parent().and_then(|p| p.parent()).expect("a folder").join("letterloft.exe");
    let _ = letterloft_lib::service::worker::PROGRAM.set(exe);
    let app = Arc::new(App::open(args.next().expect("data folder").into()).expect("opens"));
    app.start(Box::new(|_| {}));
    for p in args {
        let id = app.add(p.as_ref(), None, false).expect("adds");
        let a = app.archive(id).expect("there");
        while !matches!(lock(&a.status).stage, Stage::Ready | Stage::Failed | Stage::Attachments) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    let t = std::time::Instant::now();
    let m = app.missing(None, "").expect("works");
    println!("{} letters, {} missing, {} readable, {:?}, quiet {:?}", m.searched, m.total, m.readable, t.elapsed(), m.quiet);
    for l in m.lines.iter().take(40) {
        println!(
            "{} <{}>{} | {} | {:?} by {:?} | {} words, {} letters, id {}",
            l.who,
            l.address,
            if l.guessed { "?" } else { "" },
            l.subject,
            l.date,
            l.by,
            l.words,
            l.letters,
            l.named
        );
        if let Some(v) = app.gone_letter(&l.key).expect("reads").versions.first() {
            println!("    {}: {:?}", v.level, v.text.chars().take(160).collect::<String>());
        }
    }
    let q = app.altered(None, &Job::silent()).expect("compares");
    println!("compared {}, different {}", q.compared, q.quotes.len());
    for x in q.quotes.iter().take(12) {
        println!("  {} / {}: {:?}", x.original.subject, x.quoted_in.from, x.changes);
    }
}
