//! The diagnostic bundle: one zip of the logs, system info and settings, never the World file.
use std::fs;
use std::io::Read;
use std::path::Path;

use diagnostics::{write_bundle, BundleContents, Level, LogConfig, Logger, Origin};
use serde_json::json;
use tempfile::tempdir;

/// Names and contents of a zip's entries, read from its central directory.
fn read_zip(path: &Path) -> Vec<(String, Vec<u8>)> {
    let bytes = fs::read(path).unwrap();
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    let eocd = (0..bytes.len() - 21)
        .rev()
        .find(|&i| u32_at(i) == 0x0605_4b50)
        .expect("end record");
    let count = u16_at(eocd + 10);
    let mut at = u32_at(eocd + 16);
    let mut out = Vec::new();
    for _ in 0..count {
        assert_eq!(u32_at(at), 0x0201_4b50);
        let method = u16_at(at + 10);
        let crc = u32_at(at + 16) as u32;
        let compressed = u32_at(at + 20);
        let size = u32_at(at + 24);
        let name_len = u16_at(at + 28);
        let extra = u16_at(at + 30);
        let comment = u16_at(at + 32);
        let local = u32_at(at + 42);
        let name = String::from_utf8(bytes[at + 46..at + 46 + name_len].to_vec()).unwrap();
        let data_start = local + 30 + u16_at(local + 26) + u16_at(local + 28);
        let raw = &bytes[data_start..data_start + compressed];
        let data = match method {
            0 => raw.to_vec(),
            8 => {
                let mut v = Vec::new();
                flate2::read::DeflateDecoder::new(raw)
                    .read_to_end(&mut v)
                    .unwrap();
                v
            }
            m => panic!("method {m}"),
        };
        assert_eq!(data.len(), size);
        assert_eq!(crc32fast::hash(&data), crc, "{name} crc");
        out.push((name, data));
        at += 46 + name_len + extra + comment;
    }
    out
}

#[test]
fn the_bundle_holds_the_logs_system_info_and_settings_and_no_world() {
    let data = tempdir().unwrap();
    // A data folder as the app has it: a World, a Checkpoint, the recent list, logs and settings.
    fs::create_dir_all(data.path().join("worlds")).unwrap();
    fs::write(data.path().join("worlds/Khazan.world"), b"SQLite format 3").unwrap();
    fs::create_dir_all(data.path().join("checkpoints")).unwrap();
    fs::write(data.path().join("checkpoints/x.world"), b"SQLite format 3").unwrap();
    let logs = data.path().join("logs");
    let mut config = LogConfig::new(&logs);
    config.max_bytes = 300;
    let logger = Logger::open(config).unwrap();
    for i in 0..20 {
        logger.write(Level::Info, Origin::Engine, "tick", json!({ "i": i }));
    }

    let out = tempdir().unwrap();
    let contents = BundleContents {
        log_files: logger.log_files(),
        system_info: json!({ "app_version": "0.1.0", "os": { "family": "windows" } }),
        settings: json!({ "debug_logging": false, "verbose_ai_logging": false }),
    };
    let path = write_bundle(out.path(), 1_796_049_125_000, &contents).unwrap();
    assert_eq!(path.parent().unwrap(), out.path());
    assert_eq!(
        path.file_name().unwrap().to_string_lossy(),
        "dm-world-diagnostics-20261130-143205.zip"
    );

    let entries = read_zip(&path);
    let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"system-info.json"), "{names:?}");
    assert!(names.contains(&"settings.json"), "{names:?}");
    assert!(names.contains(&"README.txt"), "{names:?}");
    assert!(names.contains(&"logs/app.jsonl"), "{names:?}");
    assert_eq!(
        names.iter().filter(|n| n.starts_with("logs/")).count(),
        logger.log_files().len()
    );
    assert!(!names.iter().any(|n| n.ends_with(".world")), "{names:?}");
    let current = entries.iter().find(|(n, _)| n == "logs/app.jsonl").unwrap();
    assert_eq!(current.1, fs::read(logger.current_path()).unwrap());
    let info: serde_json::Value = serde_json::from_slice(
        &entries
            .iter()
            .find(|(n, _)| n == "system-info.json")
            .unwrap()
            .1,
    )
    .unwrap();
    assert_eq!(info["app_version"], "0.1.0");
}

#[test]
fn a_second_bundle_in_the_same_second_does_not_overwrite_the_first() {
    let out = tempdir().unwrap();
    let contents = BundleContents {
        log_files: vec![],
        system_info: json!({}),
        settings: json!({}),
    };
    let a = write_bundle(out.path(), 1_796_049_125_000, &contents).unwrap();
    let b = write_bundle(out.path(), 1_796_049_125_000, &contents).unwrap();
    assert_ne!(a, b);
    assert!(a.exists() && b.exists());
}
