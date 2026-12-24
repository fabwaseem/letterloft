// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! A made-up archive that comes with the app, so that everything can be tried before
//! opening one's own mail. All people and firms in it are invented.
use super::App;
use crate::error::{AppError, Result};
use std::io::Read;

const SAMPLE: &[u8] = include_bytes!("../../sample/sample.zip");
pub const NAME: &str = "Harbour Street Bakery (sample)";

impl App {
    pub fn open_sample(&self) -> Result<i64> {
        if let Some(a) = self.all().iter().find(|a| a.sample) {
            self.change(serde_json::json!({ "active": a.id }))?;
            return Ok(a.id);
        }
        let dir = self.dir.join("sample");
        std::fs::create_dir_all(&dir)?;
        let broken = |e: zip::result::ZipError| AppError::internal("The sample archive could not be unpacked.").detail(e);
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(SAMPLE)).map_err(broken)?;
        let mut data = vec![];
        z.by_index(0).map_err(broken)?.read_to_end(&mut data)?;
        let path = dir.join("Harbour Street Bakery.pst");
        std::fs::write(&path, data)?;
        self.add(&path, Some(NAME.into()), true)
    }
}
