// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Prints what a mail file holds. A development tool: `cargo run --example probe -- file…`
use letterloft_lib::core::{mapi::Want, pst, source::*};
use std::path::PathBuf;

fn main() {
    for path in std::env::args().skip(1).map(PathBuf::from) {
        let kind = sniff(&path).expect("readable");
        println!("== {} {kind:?}", path.display());
        let Some(kind) = kind else { continue };
        let s = Source::new(vec![FileEntry { path: path.clone(), kind }]);
        let mut places = vec![];
        if kind == FileKind::Pst {
            let (p, _) = s.pst(0).expect("opens");
            let o = pst::messages::outline(&p).expect("outline");
            println!(
                "{:?} folders {} messages {} lost {:?} bad pages {} lists {:?}",
                p.format,
                o.folders.len(),
                o.messages.len(),
                o.lost,
                o.bad_pages,
                o.bad_lists
            );
            for (i, f) in o.folders.iter().enumerate() {
                println!("  [{i}] {:?} in {:?}: {}", f.name, f.parent, o.messages.iter().filter(|m| m.1 == Some(i)).count());
            }
            places.extend(o.messages.iter().map(|m| Place { file: 0, at: m.0.into(), len: 0 }));
        } else {
            places.push(Place { file: 0, at: 0, len: u64::MAX });
        }
        let (mut bad, mut html, mut text, mut atts, mut empty) = (0, 0, 0, 0, 0);
        for (i, p) in places.iter().enumerate() {
            match s.read(*p, Want::Everything) {
                Ok(m) => {
                    html += usize::from(m.html.is_some());
                    text += usize::from(m.text.is_some());
                    empty += usize::from(m.body_text().trim().is_empty());
                    atts += m.attachments.len();
                    if i < 6 {
                        println!(
                            "  {:?} | {} | {} -> {:?} | {:?} | {:?}",
                            m.kind,
                            m.subject,
                            m.from.full(),
                            m.to.iter().map(|p| p.full()).collect::<Vec<_>>(),
                            m.when(),
                            m.body_text().chars().take(90).collect::<String>()
                        );
                        println!("     facts {:?} problems {:?} labels {:?}", m.facts, m.problems, m.labels);
                        for a in &m.attachments {
                            println!(
                                "     + {} {} {} {:?} inline {} data {:?} {:?}",
                                a.name,
                                a.mime,
                                a.size,
                                a.cid,
                                a.inline,
                                a.data.as_ref().map(Vec::len),
                                a.problem
                            );
                        }
                    }
                }
                Err(e) => {
                    bad += 1;
                    println!("  UNREADABLE {p:?} {e:?}");
                }
            }
        }
        println!("  html {html} text {text} attachments {atts} empty {empty} unreadable {bad}");
        if kind == FileKind::Pst {
            println!("  bad checksums {}", s.pst(0).unwrap().0.bad_checksums());
        }
    }
}
