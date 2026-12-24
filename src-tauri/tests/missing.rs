// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Letters nobody kept, found again through the letters that answer them.
mod common;
use common::*;
use letterloft_lib::service::export::Job;
use letterloft_lib::service::missing::GoneLine;
use letterloft_lib::service::search::Item;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn mbox(all: &[&str]) -> Vec<u8> {
    all.iter().map(|m| format!("From x@x.test Mon May  4 09:00:00 2009\n{}\n\n", m.trim_start())).collect::<String>().into_bytes()
}
const ORDER: &str = "
From: Ann Lee <ann@x.test>
To: Bo Ray <bo@y.test>
Date: Sun, 3 May 2009 10:15:00 +0200
Message-ID: <a1@x.test>
Subject: The oven

Dear Bo, we agreed on twelve thousand euros for the oven, to be paid in March. The rest can wait until summer. Best, Ann";
const ANSWER: &str = "
From: Bo Ray <bo@y.test>
To: Ann Lee <ann@x.test>
Date: Mon, 4 May 2009 09:00:00 +0200
Message-ID: <b1@y.test>
In-Reply-To: <a1@x.test>
Subject: Re: The oven

That is right.

On 3 May 2009 at 10:15, Ann Lee <ann@x.test> wrote:
> Dear Bo, we agreed on two thousand euros for the oven, to be paid in March.
> The rest can wait until summer. Best, Ann";
const LAST: &str = "
From: Ann Lee <ann@x.test>
To: Bo Ray <bo@y.test>
Date: Tue, 5 May 2009 08:00:00 +0200
Message-ID: <a2@x.test>
In-Reply-To: <b9@y.test>
References: <a1@x.test> <b1@y.test> <b9@y.test>
Subject: Re: The oven

No, it is not.";

#[test]
fn letters_are_missed_found_and_compared_across_archives() {
    let room = Room::new("missing");
    let app = room.app();
    let one = app.add(&room.put("bo.mbox", &mbox(&[ANSWER, LAST])), None, false).unwrap();
    ready(&app, one);
    let m = app.missing(None, "").unwrap();
    // One can be read in a quote; of the other only its name is known.
    assert_eq!((m.total, m.readable, m.searched), (2, 1, 2), "{:?}", m.lines);
    let (a, b) = (&m.lines[0], &m.lines[1]);
    assert_eq!(
        (a.who.as_str(), a.subject.as_str(), a.date, a.named, a.guessed, a.letters),
        ("Ann Lee", "The oven", Some(1_241_338_500), true, false, 2)
    );
    assert_eq!((b.who.as_str(), b.date, b.words, b.named, b.guessed), ("Bo Ray", None, 0, true, true));
    let l = app.gone_letter(&a.key).unwrap();
    assert!(l.versions[0].text.starts_with("Dear Bo, we agreed on two thousand"));
    assert_eq!((l.versions.len(), l.answers.len()), (1, 1));
    assert_eq!(app.missing(None, "bo ray").unwrap().total, 1);

    // The other archive has it, so it is no longer missing, and the quote can be checked.
    let two = app.add(&room.put("ann.mbox", &mbox(&[ORDER, LAST])), None, false).unwrap();
    ready(&app, two);
    let m = app.missing(None, "").unwrap();
    assert_eq!(m.total, 1);
    assert!(app.gone_letter(&a.key).is_err());
    let f = app.found_again().unwrap().unwrap();
    assert_eq!(
        (f.archive, f.name.as_str(), f.total, f.letters[0].subject.as_str(), f.letters[0].id),
        (two, "ann", 1, "The oven", 1)
    );
    let q = app.altered(None, &Job::silent()).unwrap();
    assert_eq!((q.compared, q.quotes.len()), (1, 1));
    assert_eq!((q.quotes[0].changes[0].was.as_str(), q.quotes[0].changes[0].quoted.as_str()), ("twelve", "two"));

    // A case knows the rest of its conversations, without copies, through both archives.
    let case = app.new_case(&letterloft_lib::service::evidence::CaseFacts { name: "Oven".into(), ..Default::default() }).unwrap();
    app.collect(case, &[Item { archive: one, id: 1 }], &Job::silent()).unwrap();
    let s = app.story(case).unwrap();
    assert_eq!((s.missing.len(), s.rest_total), (1, 2), "{s:?}");
    app.collect(case, &app.relatives(&[Item { archive: one, id: 1 }]), &Job::silent()).unwrap();
    assert_eq!(app.story(case).unwrap().rest_total, 0);
    let out = app.write_package(case, &room.0, &Job::silent()).unwrap();
    assert_eq!((out.letters, out.failures), (3, 0));
    let read = |n: &str| std::fs::read_to_string(Path::new(&out.folder).join(n)).unwrap();
    assert!(read("Missing letters.csv").contains("Bo Ray"));
    assert!(read("Letters.csv").contains("bo") && read("Checksums.txt").contains("Missing letters.csv"));
    let text = pdf_extract::extract_text(Path::new(&out.folder).join("Report.pdf")).unwrap();
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("Quotes that differ") && flat.contains("twelve") && flat.contains("Missing letters"), "{flat}");
    let out = app.write_missing(None, &room.0, &Job::silent()).unwrap();
    assert_eq!((out.files, out.letters), (2, 1));
}

/// The letters of the made-up archive that comes with the app, and the five it is missing.
fn sample(room: &Room) -> Vec<(String, Vec<u8>)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut z = zip::ZipArchive::new(std::fs::File::open(here.join("sample/sample.zip")).unwrap()).unwrap();
    let p = room.0.join("source/sample.pst");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::io::copy(&mut z.by_name("sample.pst").unwrap(), &mut std::fs::File::create(&p).unwrap()).unwrap();
    let app = letterloft_lib::service::App::open(room.0.join("source/data")).map(std::sync::Arc::new).unwrap();
    app.start(Box::new(|_| {}));
    let id = app.add(&p, None, false).unwrap();
    let a = ready(&app, id);
    let mut out: Vec<(String, Vec<u8>)> =
        (1..=letters(&a) as u32).map(|i| ("Inbox".to_owned(), app.eml(Item { archive: id, id: i }).unwrap().0)).collect();
    for e in std::fs::read_dir(here.join("tests/data/lost")).unwrap().flatten() {
        out.push(("lost".into(), std::fs::read(e.path()).unwrap()));
    }
    out
}
/// Writes them as an Outlook file, without the letters `skip` picks.
fn pst_without(room: &Room, all: &[(String, Vec<u8>)], name: &str, skip: impl Fn(&str) -> bool) -> PathBuf {
    use pstsmith::convert::{ManifestOptions, Output, mail::Converter};
    let p = room.0.join(name);
    let mut c = Converter::create(Output::File(p.clone()), &ManifestOptions::default()).unwrap();
    for (folder, raw) in all.iter().filter(|(_, r)| !skip(id_of(r))) {
        c.add_eml(&[folder.as_str()], raw).unwrap();
    }
    c.finish().unwrap();
    p
}
fn header<'a>(raw: &'a [u8], name: &str) -> &'a str {
    let head = std::str::from_utf8(&raw[..raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap()]).unwrap();
    head.lines().find_map(|l| l.strip_prefix(name)).unwrap_or("").trim()
}
fn id_of(raw: &[u8]) -> &str {
    header(raw, "Message-ID:")
}

#[test]
fn exactly_the_removed_letters_are_missed() {
    let room = Room::new("removed");
    let all = sample(&room);
    let answered: BTreeSet<String> =
        all.iter().map(|(_, r)| header(r, "In-Reply-To:").to_owned()).filter(|s| !s.is_empty()).collect();
    let gone: BTreeSet<&String> = answered.iter().step_by(9).collect();
    assert!(gone.len() >= 15, "{}", gone.len());

    let app = room.app();
    let whole = app.add(&pst_without(&room, &all, "whole.pst", |_| false), None, false).unwrap();
    ready(&app, whole);
    let m = app.missing(None, "").unwrap();
    println!("whole: {} letters, {} missing, quiet {:?}", m.searched, m.total, m.quiet);
    let show = |l: &GoneLine| format!("{} | {} | {:?} | {} words | named {}", l.who, l.subject, l.date, l.words, l.named);
    assert_eq!(m.total, 0, "nothing is missing from the whole archive: {:?}", m.lines.iter().map(show).collect::<Vec<_>>());
    app.remove(whole).unwrap();

    let part = app.add(&pst_without(&room, &all, "part.pst", |id| gone.iter().any(|g| *g == id)), None, false).unwrap();
    ready(&app, part);
    let m = app.missing(None, "").unwrap();
    let mut found = 0;
    for id in &gone {
        let raw = &all.iter().find(|(_, r)| id_of(r) == **id).unwrap().1;
        let o = letterloft_lib::core::eml::read(raw, letterloft_lib::core::mapi::Want::Outline);
        let day = o.date.unwrap() / 86_400;
        let hit = m.lines.iter().find(|l| {
            let plain = letterloft_lib::core::mail::plain_subject(&o.subject);
            l.subject == plain && l.who == o.from.label() && l.date.is_some_and(|d| (d / 86_400 - day).abs() <= 1)
        });
        match hit {
            Some(l) => {
                found += 1;
                let t = app.gone_letter(&l.key).unwrap().versions[0].text.clone();
                let own = letterloft_lib::core::quotes::words(&o.body_text());
                assert!(letterloft_lib::core::quotes::words(&t).iter().zip(&own).take(8).all(|(a, b)| a == b), "{t}");
            }
            None => println!("not found: {} | {} | {:?}", o.from.label(), o.subject, o.date),
        }
    }
    println!("removed {}, found {found}, reported {}", gone.len(), m.total);
    assert_eq!((found, m.total), (gone.len(), gone.len()), "{:#?}", m.lines.iter().map(show).collect::<Vec<_>>());
}
