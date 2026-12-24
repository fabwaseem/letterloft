// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Makes mail to test with. Nothing here is anyone's real mail.
#![allow(dead_code)]
use letterloft_lib::service::App;
use letterloft_lib::service::archive::{Archive, Stage, lock, read};
use letterloft_lib::service::search::{Ask, Item};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Room(pub PathBuf);
impl Room {
    pub fn new(name: &str) -> Self {
        let _ = letterloft_lib::service::worker::PROGRAM.set(env!("CARGO_BIN_EXE_letterloft").into());
        let p = std::env::temp_dir().join(format!("letterloft-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    pub fn app(&self) -> Arc<App> {
        let a = Arc::new(App::open(self.0.join("data")).unwrap());
        a.start(Box::new(|_| {}));
        a
    }
    pub fn put(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, data).unwrap();
        p
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn published(name: &str) -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.fixtures/published").join(name);
    p.exists().then_some(p)
}

pub fn sha(p: &Path) -> String {
    Sha256::digest(std::fs::read(p).unwrap()).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn ready(app: &App, id: i64) -> Arc<Archive> {
    let a = app.archive(id).unwrap();
    let t = Instant::now();
    loop {
        let s = lock(&a.status).clone();
        match s.stage {
            Stage::Failed => panic!("{:?}", s.error),
            // Between letters and attachments the stage is `Ready` for a moment.
            Stage::Ready if a.index.with(|c| letterloft_lib::db::get_meta(c, "stage")).unwrap().as_deref() == Some("ready") => {
                return a;
            }
            _ => {}
        }
        assert!(t.elapsed() < Duration::from_secs(300), "still {s:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn letters(a: &Archive) -> usize {
    read(&a.rows).len()
}

pub fn find(app: &App, q: &str) -> Vec<Item> {
    let o = app.open_list(&Ask { text: q.into(), ..Ask::default() }).unwrap();
    app.whole_list(o.list).unwrap().to_vec()
}

pub fn subjects(app: &App, items: &[Item]) -> Vec<String> {
    app.some_lines(items).unwrap().into_iter().map(|l| l.subject).collect()
}

pub fn b64(b: &[u8]) -> String {
    use base64::Engine;
    let s = base64::engine::general_purpose::STANDARD.encode(b);
    s.as_bytes().chunks(76).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("\r\n")
}

pub fn docx(text: &str) -> Vec<u8> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
    write!(
        z,
        "<?xml version=\"1.0\"?><w:document xmlns:w=\"x\"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"
    )
    .unwrap();
    z.finish().unwrap().into_inner()
}

pub struct Made {
    pub from: &'static str,
    pub to: &'static str,
    pub subject: String,
    pub date: &'static str,
    pub id: String,
    pub reply: Option<String>,
    pub html: Option<String>,
    pub text: String,
    pub files: Vec<(&'static str, &'static str, Vec<u8>)>,
}

impl Made {
    pub fn raw(&self) -> Vec<u8> {
        let mut o = format!(
            "From: {}\r\nTo: {}\r\nSubject: {}\r\nDate: {}\r\nMessage-ID: <{}>\r\n",
            self.from, self.to, self.subject, self.date, self.id
        );
        if let Some(r) = &self.reply {
            o += &format!("In-Reply-To: <{r}>\r\nReferences: <{r}>\r\n");
        }
        o += "MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"mix\"\r\n\r\n--mix\r\n";
        match &self.html {
            Some(h) => o += &format!("Content-Type: text/html; charset=utf-8\r\n\r\n{h}\r\n"),
            None => {
                o += &format!(
                    "Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",
                    b64(self.text.as_bytes())
                )
            }
        }
        for (name, mime, data) in &self.files {
            o += &format!(
                "--mix\r\nContent-Type: {mime}; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",
                b64(data)
            );
        }
        (o + "--mix--\r\n").into_bytes()
    }
}

/// A small office's mail with a bit of everything that search and safety care about.
pub fn office() -> Vec<Made> {
    let m = |from, to, subject: &str, date, id: &str, text: &str| Made {
        from,
        to,
        subject: subject.into(),
        date,
        id: id.into(),
        reply: None,
        html: None,
        text: text.into(),
        files: vec![],
    };
    const ANN: &str = "Ann Baker <ann@bakery.example>";
    const BEN: &str = "Ben Miller <ben@mill.example>";
    const ZOE: &str = "Zoë Ångström <zoe@bakery.example>";
    vec![
        m(
            ANN,
            BEN,
            "Flour order",
            "Mon, 01 Mar 2004 09:15:00 +0100",
            "1@x",
            "Forty sacks of rye please.\nFrom Monday on we open early.",
        ),
        Made {
            reply: Some("1@x".into()),
            ..m(BEN, ANN, "Re: Flour order", "Mon, 01 Mar 2004 11:00:00 +0100", "2@x", "Will arrive on Tuesday.")
        },
        Made {
            files: vec![(
                "contract.docx",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                docx("The zanzibar clause applies"),
            )],
            ..m(
                ZOE,
                ANN,
                "Contract für den Laden",
                "Thu, 15 Dec 2005 18:30:00 +0000",
                "3@x",
                "Bitte unterschreiben. Größe: café, 東京.",
            )
        },
        Made {
            files: vec![
                ("invoice.pdf.exe", "application/pdf", b"MZ\x90\0not really".to_vec()),
                ("photo.png", "image/png", png()),
            ],
            ..m("Eve <eve@evil.example>", ANN, "=cmd|' /C calc'!A0", "Fri, 02 Jan 2009 03:04:05 -0800", "4@x", "Open this now!")
        },
        Made {
            html: Some(
                "<p>Hello <img src=\"http://tracker.example/p.gif\"><script>alert(1)</script><b>bold offer</b></p>".into(),
            ),
            ..m("Shop <news@shop.example>", ANN, "Weekly offers", "Sat, 03 Jul 2010 08:00:00 +0200", "5@x", "")
        },
        m("", "", "", "", "6@x", "A letter without a date or a sender."),
    ]
}

pub fn png() -> Vec<u8> {
    let mut b = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(640, 400, |x, y| image::Rgb([x as u8, y as u8, 90]))
        .write_to(&mut b, image::ImageFormat::Png)
        .unwrap();
    b.into_inner()
}

pub fn mbox(list: &[Made]) -> Vec<u8> {
    let mut o = vec![];
    for m in list {
        letterloft_lib::core::mbox::append(&mut o, &m.raw(), "x@y.example", 0).unwrap();
    }
    o
}
