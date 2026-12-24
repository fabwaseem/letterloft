// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! File names that every system accepts, made from names that came by mail.
use std::fs::File;
use std::path::{Path, PathBuf};

const TAKEN: &[&str] = &[
    "con", "prn", "aux", "nul", "com0", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt0", "lpt1",
    "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9", "conin$", "conout$",
];

/// One safe part of a path, never empty, with its file ending kept when it is cut short.
pub fn safe(name: &str, other: &str, max: usize) -> String {
    let clean: String = super::mail::one_line(name, 1000)
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() { '_' } else { c })
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    let clean = if clean.is_empty() { other } else { clean };
    let end = super::danger::ending(clean);
    let stem_len = if end.is_empty() { clean.len() } else { clean.len() - end.len() - 1 };
    // Lower case can be longer than the original in a few scripts, so be careful here.
    let (stem, end) = match clean.get(..stem_len) {
        Some(s) if !end.is_empty() && clean.is_ascii() => (s, &clean[stem_len..]),
        _ => (clean, ""),
    };
    let room = max.saturating_sub(end.chars().count()).max(1);
    let mut stem: String = stem.chars().take(room).collect();
    // Linux counts bytes, and allows 255 of them.
    while stem.len() > 200 {
        stem.pop();
    }
    stem.truncate(stem.trim_end_matches([' ', '.']).len());
    let first = stem.split('.').next().unwrap_or("").trim().to_lowercase();
    if TAKEN.contains(&first.as_str()) {
        stem.insert(0, '_');
    }
    format!("{stem}{end}")
}

/// Creates a new file and never replaces one: `name.pdf`, `name (2).pdf` and so on.
pub fn create(dir: &Path, name: &str) -> std::io::Result<(File, PathBuf)> {
    let end = super::danger::ending(name);
    let (stem, end) = match name.len().checked_sub(end.len() + 1) {
        Some(n) if !end.is_empty() && name.is_char_boundary(n) => name.split_at(n),
        _ => (name, ""),
    };
    let mut n = 1u32;
    loop {
        let path = dir.join(if n == 1 { name.to_owned() } else { format!("{stem} ({n}){end}") });
        match File::create_new(&path) {
            Ok(f) => return Ok((f, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += if n < 50 { 1 } else { 37 },
            Err(e) => return Err(e),
        }
        if n > 5_000_000 {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
    }
}

/// A new folder of one's own. The answer allows paths longer than 260 characters.
pub fn folder(parent: &Path, name: &str) -> std::io::Result<PathBuf> {
    let parent = std::fs::canonicalize(parent)?;
    for n in 1..10_000 {
        let p = parent.join(if n == 1 { name.to_owned() } else { format!("{name} ({n})") });
        match std::fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// The path as people write it, without the marks for long paths.
pub fn shown(p: &Path) -> String {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        for (a, b) in [
            ("report.pdf", "report.pdf"),
            ("../../etc/passwd", "_._etc_passwd"),
            ("C:\\x\\y.txt", "C__x_y.txt"),
            ("con.txt", "_con.txt"),
            ("LPT1", "_LPT1"),
            ("  .. ", "file"),
            ("name. . .", "name"),
            ("a:b.txt:stream", "a_b.txt_stream"),
            ("photo\u{202E}gpj.exe", "photogpj.exe"),
        ] {
            assert_eq!(safe(a, "file", 100), b, "{a}");
        }
        let long = safe(&format!("{}.docx", "x".repeat(400)), "file", 80);
        assert!(long.ends_with("x.docx") && long.len() == 80);
        assert_eq!(safe(&"ü".repeat(300), "f", 50).chars().count(), 50);
        assert_eq!(shown(Path::new(r"\\?\C:\a")), r"C:\a");
    }

    #[test]
    fn files_are_never_replaced() {
        let d = std::env::temp_dir().join(format!("loft-names-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let a = create(&d, "a.b.txt").unwrap().1;
        let b = create(&d, "a.b.txt").unwrap().1;
        assert!(a.ends_with("a.b.txt") && b.ends_with("a.b (2).txt"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
