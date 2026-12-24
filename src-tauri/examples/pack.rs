// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Turns folders of EML files into the PST of the sample archive.
//! cargo run --example pack -- <folder> <out.pst> [out.zip]
use pstsmith::convert::{ManifestOptions, Output, mail::Converter};
use std::io::Write;
use std::path::{Path, PathBuf};

fn all(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { all(&p, out) } else { out.push(p) }
    }
}

fn main() {
    let a: Vec<PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let _ = std::fs::remove_file(&a[1]);
    let mut c = Converter::create(Output::File(a[1].clone()), &ManifestOptions::default()).unwrap();
    let mut files = vec![];
    all(&a[0], &mut files);
    files.sort();
    for f in &files {
        let folder: Vec<String> =
            f.strip_prefix(&a[0]).unwrap().parent().unwrap().iter().map(|x| x.to_string_lossy().into_owned()).collect();
        let folder: Vec<&str> = folder.iter().map(String::as_str).collect();
        c.add_eml(&folder, &std::fs::read(f).unwrap()).unwrap();
    }
    println!("{} letters", c.finish().unwrap().written());
    if let Some(to) = a.get(2) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(9));
        z.start_file("sample.pst", o).unwrap();
        z.write_all(&std::fs::read(&a[1]).unwrap()).unwrap();
        z.finish().unwrap();
        println!("{} bytes", std::fs::metadata(to).unwrap().len());
    }
}
