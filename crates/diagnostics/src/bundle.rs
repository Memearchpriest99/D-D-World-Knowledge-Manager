//! The diagnostic bundle: one zip of the logs, system info and settings. It never holds a World file.
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::time::parts;
use crate::zip::ZipWriter;

/// What goes into a bundle. The caller gathers it; this module only packs it.
pub struct BundleContents {
    /// Log files, oldest first. They are stored as `logs/<file name>`.
    pub log_files: Vec<PathBuf>,
    pub system_info: Value,
    pub settings: Value,
}

const README: &str = "DM World Knowledge Graph diagnostic bundle\r\n\r\n\
This zip holds the app's recent logs, system information (app version, operating system, graphics devices)\r\n\
and diagnostic settings. It never holds your World file. The logs hold ids, lengths, hashes and durations,\r\n\
not lore text, unless verbose AI logging was on (see settings.json).\r\n\
Nothing is uploaded automatically: send this file yourself if you choose to.\r\n";

/// `dm-world-diagnostics-YYYYMMDD-HHMMSS.zip` for a time in ms since the Unix epoch (UTC).
pub fn bundle_file_name(ms: u64) -> String {
    let p = parts(ms);
    format!(
        "dm-world-diagnostics-{:04}{:02}{:02}-{:02}{:02}{:02}.zip",
        p.year, p.month, p.day, p.hour, p.minute, p.second
    )
}

/// Writes a bundle into `dir` and returns its path. An existing bundle with the same name is kept: the new
/// one gets a `-2`, `-3`... suffix.
pub fn write_bundle(dir: &Path, now_ms: u64, contents: &BundleContents) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let base = bundle_file_name(now_ms);
    let stem = base.trim_end_matches(".zip");
    let mut n = 1;
    let (path, file) = loop {
        let name = if n == 1 {
            base.clone()
        } else {
            format!("{stem}-{n}.zip")
        };
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => break (path, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    };
    let result = pack(file, now_ms, contents);
    if result.is_err() {
        let _ = fs::remove_file(&path);
    }
    result.map(|_| path)
}

fn pack(file: fs::File, now_ms: u64, contents: &BundleContents) -> io::Result<()> {
    let mut zip = ZipWriter::new(BufWriter::new(file), now_ms);
    zip.add("README.txt", README.as_bytes())?;
    zip.add(
        "system-info.json",
        &serde_json::to_vec_pretty(&contents.system_info)?,
    )?;
    zip.add(
        "settings.json",
        &serde_json::to_vec_pretty(&contents.settings)?,
    )?;
    for log in &contents.log_files {
        // Never pack a World, however the caller got it into the list.
        if log.extension().is_some_and(|e| e == "world") {
            continue;
        }
        let Some(name) = log.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if let Ok(bytes) = fs::read(log) {
            zip.add(&format!("logs/{name}"), &bytes)?;
        }
    }
    zip.finish()?;
    Ok(())
}
