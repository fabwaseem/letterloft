// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Decides which attachments could harm the PC if opened, and what kind each one is.

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum Sort {
    Picture = 0,
    Pdf = 1,
    Document = 2,
    Sheet = 3,
    Slides = 4,
    Message = 5,
    Media = 6,
    Zip = 7,
    Other = 8,
}

impl Sort {
    pub fn from_u8(n: u8) -> Self {
        [Self::Picture, Self::Pdf, Self::Document, Self::Sheet, Self::Slides, Self::Message, Self::Media, Self::Zip]
            .get(usize::from(n))
            .copied()
            .unwrap_or(Self::Other)
    }
}

/// The last file ending in lower case, without its dot.
pub fn ending(name: &str) -> String {
    let n = name.trim_end_matches(['.', ' ']);
    match n.rsplit_once('.') {
        Some((_, e)) if e.len() <= 12 => e.to_lowercase(),
        _ => String::new(),
    }
}

pub fn sort(name: &str, mime: &str) -> Sort {
    match ending(name).as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "heic" | "svg" | "ico" => {
            Sort::Picture
        }
        "pdf" => Sort::Pdf,
        "doc" | "docx" | "docm" | "dot" | "dotx" | "rtf" | "odt" | "txt" | "md" | "wpd" | "wps" | "pages" | "log" | "htm"
        | "html" | "xml" | "json" => Sort::Document,
        "xls" | "xlsx" | "xlsm" | "xlsb" | "csv" | "tsv" | "ods" | "numbers" => Sort::Sheet,
        "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "odp" | "key" => Sort::Slides,
        "eml" | "msg" => Sort::Message,
        "mp3" | "wav" | "wma" | "m4a" | "aac" | "ogg" | "flac" | "mid" | "mp4" | "avi" | "mov" | "wmv" | "mpg" | "mpeg"
        | "mkv" | "3gp" | "flv" => Sort::Media,
        "zip" | "rar" | "7z" | "gz" | "tar" | "tgz" | "bz2" | "cab" | "arj" | "lzh" => Sort::Zip,
        // What the sender calls a program does not make it a document.
        e if RUNS.contains(&e) => Sort::Other,
        _ => match mime {
            m if m.starts_with("image/") => Sort::Picture,
            m if m.starts_with("audio/") || m.starts_with("video/") => Sort::Media,
            "application/pdf" => Sort::Pdf,
            "message/rfc822" => Sort::Message,
            m if m.starts_with("text/") => Sort::Document,
            _ => Sort::Other,
        },
    }
}

/// Endings Windows runs, installs or trusts when a file is opened.
const RUNS: &[&str] = &[
    "ade",
    "adp",
    "app",
    "appx",
    "appxbundle",
    "appinstaller",
    "application",
    "appref-ms",
    "bas",
    "bat",
    "bgi",
    "chm",
    "cmd",
    "com",
    "cpl",
    "crt",
    "dll",
    "diagcab",
    "drv",
    "exe",
    "gadget",
    "hlp",
    "hta",
    "inf",
    "ins",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "isp",
    "jar",
    "jnlp",
    "js",
    "jse",
    "library-ms",
    "lnk",
    "mad",
    "maf",
    "mam",
    "maq",
    "mar",
    "mas",
    "mat",
    "mau",
    "mav",
    "maw",
    "mcf",
    "mda",
    "mde",
    "mdt",
    "mdw",
    "mdz",
    "msc",
    "msh",
    "msi",
    "msix",
    "msp",
    "mst",
    "msu",
    "ocx",
    "ops",
    "osd",
    "pcd",
    "pif",
    "pl",
    "plg",
    "prf",
    "ps1",
    "ps1xml",
    "ps2",
    "psc1",
    "psd1",
    "psm1",
    "py",
    "pyc",
    "pyw",
    "rdp",
    "reg",
    "scf",
    "scr",
    "sct",
    "search-ms",
    "settingcontent-ms",
    "shb",
    "shs",
    "sys",
    "theme",
    "tmp",
    "url",
    "vb",
    "vbe",
    "vbp",
    "vbs",
    "vxd",
    "website",
    "ws",
    "wsc",
    "wsf",
    "wsh",
    "xbap",
    "xll",
    "xnk",
    "one",
    "slk",
    "iqy",
];
const MACROS: &[&str] = &["docm", "dotm", "xlsm", "xltm", "xlam", "pptm", "potm", "ppam", "ppsm", "sldm"];

/// Why an attachment is risky, or nothing. `head` is the start of its content when known.
pub fn risk(name: &str, head: Option<&[u8]>) -> Option<&'static str> {
    let end = ending(name);
    let hidden = name.chars().any(|c| matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'));
    if hidden {
        return Some("Its name uses hidden characters to look like another kind of file.");
    }
    if RUNS.contains(&end.as_str()) {
        let stem = &name[..name.trim_end_matches(['.', ' ']).len().saturating_sub(end.len() + 1)];
        let mask = ending(stem);
        let known = ["pdf", "doc", "docx", "xls", "xlsx", "jpg", "jpeg", "png", "gif", "txt", "zip", "mp3", "htm", "html"];
        return Some(if known.contains(&mask.as_str()) {
            "This is a program with a second ending that makes it look like a document."
        } else {
            "This kind of file can run a program or change Windows settings when opened."
        });
    }
    if let Some(h) = head {
        if h.starts_with(b"MZ") {
            return Some("This is a Windows program, although its name says otherwise.");
        }
        if h.starts_with(b"\x7FELF") || h.starts_with(b"#!") {
            return Some("This is a program, although its name says otherwise.");
        }
        if h.starts_with(&[0x4C, 0, 0, 0, 1, 0x14, 2, 0]) {
            return Some("This is a Windows shortcut that can start a program.");
        }
    }
    if MACROS.contains(&end.as_str()) {
        return Some("This Office file contains macros, which are small programs.");
    }
    if matches!(end.as_str(), "html" | "htm" | "shtml" | "mht" | "mhtml" | "xhtml" | "svg") {
        return Some("Web pages sent by mail are often used to steal passwords.");
    }
    None
}

/// Checks a whole file, which can show more than its first bytes.
pub fn inspect(name: &str, data: &[u8]) -> Option<&'static str> {
    let head = &data[..data.len().min(512)];
    if let Some(r) = risk(name, Some(head)) {
        return Some(r);
    }
    if head.starts_with(b"PK\x03\x04") {
        if memchr::memmem::find(data, b"vbaProject.bin").is_some() {
            return Some("This Office file contains macros, which are small programs.");
        }
        if let Ok(z) = zip::ZipArchive::new(std::io::Cursor::new(data))
            && z.file_names().take(5000).flatten().any(|n| RUNS.contains(&ending(&n).as_str()))
        {
            return Some("This compressed file has a program inside.");
        }
    }
    if head.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        // Old Office files keep macros in a storage with this name, in UTF-16.
        let vba: Vec<u8> = "_VBA_PROJECT".encode_utf16().flat_map(u16::to_le_bytes).collect();
        if memchr::memmem::find(data, &vba).is_some() {
            return Some("This Office file contains macros, which are small programs.");
        }
    }
    None
}

/// A picture type the app may show, judged by content alone.
pub fn picture(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if b.starts_with(b"BM") && b.len() > 26 {
        Some("image/bmp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risky_files_are_named() {
        for n in ["a.exe", "Invoice.pdf.exe", "x.SCR", "photo.jpg.lnk ", "y.js.", "z.docm", "i.iso", "pay.html"] {
            assert!(risk(n, None).is_some(), "{n}");
        }
        assert!(risk("invoice.pdf.exe", None).unwrap().contains("second ending"));
        assert!(risk("cute\u{202E}gpj.exe", None).unwrap().contains("hidden"));
        assert!(risk("photo.jpg", Some(b"MZ\x90")).unwrap().contains("Windows program"));
        for n in ["a.pdf", "report.doc", "x", "2004.xls", "exe", "a.jpg"] {
            assert_eq!(risk(n, Some(b"%PDF")), None, "{n}");
        }
    }

    #[test]
    fn looks_inside_zip_files() {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        z.start_file("docs/readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"hi").unwrap();
        z.start_file("setup.exe", zip::write::SimpleFileOptions::default()).unwrap();
        let b = z.finish().unwrap().into_inner();
        assert!(inspect("a.zip", &b).unwrap().contains("program inside"));
        assert_eq!(inspect("a.zip", b"PK\x03\x04junk"), None);
    }
}
