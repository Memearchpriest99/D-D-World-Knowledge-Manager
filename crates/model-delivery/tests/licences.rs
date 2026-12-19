//! The licence screen's facts (ADR 0013 condition 4): every engine and model in the manifest with its licence names,
//! its source and its notice texts, and whether each notice is on disk with its pinned checksum. Works with an empty
//! model folder, so a DM who has installed no model still sees what ships.
use std::fs;

use inference::{file_sha256, ModelFolder};
use model_delivery::{
    licence_components, read_notice, AssetFile, AssetManifest, NoticeStatus, Part,
};
use tempfile::{tempdir, TempDir};
use world_engine::parse_model_tiers;

const TIERS: &str = include_str!("../../../data/ai/model-tiers.json");
const ASSETS: &str = include_str!("../../../data/ai/model-assets.json");

/// A model folder inside a fresh temporary directory, with the checksum cache beside it.
fn folder() -> (TempDir, ModelFolder, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let folder = ModelFolder::new(dir.path().join("ai"));
    fs::create_dir_all(folder.root()).unwrap();
    let cache = dir.path().join("checksums.json");
    (dir, folder, cache)
}

fn shipped_manifest() -> AssetManifest {
    let tiers = parse_model_tiers(TIERS).unwrap();
    model_delivery::parse_asset_manifest(ASSETS, &tiers).unwrap()
}

/// A file entry for a hand-made manifest. The checksum is pinned by the caller.
fn entry(path: &str, licence: &str, sha256: &str, size: u64) -> AssetFile {
    AssetFile {
        path: path.to_string(),
        size_bytes: size,
        sha256: sha256.to_string(),
        licence: licence.to_string(),
        model: None,
        backend: None,
        source: None,
        provenance: None,
        parts: vec![Part {
            name: path.rsplit('/').next().unwrap().to_string(),
            url: None,
            size_bytes: size,
            sha256: sha256.to_string(),
        }],
    }
}

#[test]
fn every_engine_and_model_in_the_manifest_is_listed_with_its_licence_names_and_notices() {
    let (_dir, folder, cache) = folder();
    let tiers = parse_model_tiers(TIERS).unwrap();
    let components = licence_components(&shipped_manifest(), &tiers, &folder, &cache);

    // Two engines (Vulkan, CUDA) then the three model files the manifest pins.
    let names: Vec<&str> = components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "llama.cpp engine (Vulkan)",
            "llama.cpp engine (CUDA)",
            "Qwen3.5 2B (Q4_K_M)",
            "Qwen3.5 4B (Q4_K_M)",
            "Qwen3-Embedding 0.6B (Q5_K_M)",
        ]
    );

    let vulkan = &components[0];
    assert_eq!(
        vulkan.licences,
        vec!["MIT", "Apache-2.0 WITH LLVM-exception"]
    );
    assert_eq!(
        vulkan.source.as_deref(),
        Some("llama.cpp b12900 (commit 441d04598)")
    );
    let vulkan_notices: Vec<&str> = vulkan.notices.iter().map(|n| n.path.as_str()).collect();
    assert_eq!(
        vulkan_notices,
        vec!["bin/LICENSE", "bin/LICENSE-LLVM-OpenMP"]
    );

    let cuda = &components[1];
    let cuda_notices: Vec<&str> = cuda.notices.iter().map(|n| n.path.as_str()).collect();
    assert_eq!(
        cuda_notices,
        vec![
            "bin/cuda/LICENSE",
            "bin/cuda/LICENSE-LLVM-OpenMP",
            "bin/cuda/LICENSE-NVIDIA-ATTACHMENT-B.txt",
            "bin/cuda/LICENSE-NVIDIA-CUDA-EULA.txt",
        ]
    );
    assert!(cuda.licences.contains(&"NVIDIA CUDA EULA".to_string()));

    let model = &components[2];
    assert_eq!(model.licences, vec!["Apache-2.0"]);
    assert_eq!(
        model.source.as_deref(),
        Some("bartowski/Qwen_Qwen3.5-2B-GGUF")
    );
    let model_notices: Vec<&str> = model.notices.iter().map(|n| n.path.as_str()).collect();
    assert_eq!(model_notices, vec!["models/LICENSE-Qwen3.5-2B.txt"]);
    assert_eq!(
        model.notices[0].source.as_deref(),
        Some("https://huggingface.co/Qwen/Qwen3.5-2B/blob/15852e8c16360a2fea060d615a32b45270f8a8fc/LICENSE")
    );

    let embedding = &components[4];
    assert_eq!(
        embedding.notices[0]
            .provenance
            .as_deref()
            .map(|p| p.starts_with("The publisher")),
        Some(true),
        "the embedding notice records how its text was obtained"
    );
}

#[test]
fn with_no_model_installed_every_notice_is_missing() {
    let (_dir, folder, cache) = folder();
    let tiers = parse_model_tiers(TIERS).unwrap();
    let components = licence_components(&shipped_manifest(), &tiers, &folder, &cache);
    let statuses: Vec<NoticeStatus> = components
        .iter()
        .flat_map(|c| c.notices.iter().map(|n| n.status))
        .collect();
    assert_eq!(statuses.len(), 9);
    assert!(statuses.iter().all(|s| *s == NoticeStatus::Missing));
}

/// A hand-made manifest: one model with a licence text that is present, one whose text is damaged, one whose text is
/// absent, and a model file that is not a notice. The checksums are pinned from the files as they are on disk.
fn small_manifest(folder: &ModelFolder, cache: &std::path::Path) -> AssetManifest {
    let root = folder.root();
    fs::create_dir_all(root.join("models")).unwrap();
    fs::write(
        root.join("models/LICENSE-good.txt"),
        b"Apache License, the real text\n",
    )
    .unwrap();
    fs::write(root.join("models/LICENSE-bad.txt"), b"not the pinned text").unwrap();
    let good = root.join("models/LICENSE-good.txt");
    let sha = file_sha256(&good, cache).unwrap();
    let size = fs::metadata(&good).unwrap().len();

    let mut good_entry = entry("models/LICENSE-good.txt", "Apache-2.0", &sha, size);
    good_entry.model = Some("m1".into());
    let mut bad_entry = entry("models/LICENSE-bad.txt", "Apache-2.0", &"0".repeat(64), 999);
    bad_entry.model = Some("m1".into());
    let mut absent_entry = entry(
        "models/LICENSE-absent.txt",
        "Apache-2.0",
        &"1".repeat(64),
        5,
    );
    absent_entry.model = Some("m1".into());
    let mut weights = entry("models/m1.gguf", "Apache-2.0", &"2".repeat(64), 10);
    weights.model = Some("m1".into());
    AssetManifest {
        schema_version: 2,
        base_url: String::new(),
        files: vec![good_entry, bad_entry, absent_entry, weights],
    }
}

#[test]
fn a_notice_is_present_only_with_its_pinned_checksum_damaged_when_the_bytes_differ_and_missing_when_absent(
) {
    let (_dir, folder, cache) = folder();
    let tiers = parse_model_tiers(TIERS).unwrap();
    let manifest = small_manifest(&folder, &cache);
    let components = licence_components(&manifest, &tiers, &folder, &cache);

    // One component for the model, named by its id because the tier file does not know this one. The model file itself is
    // not a notice, so it is not listed as one.
    assert_eq!(components.len(), 1);
    let notices: Vec<(&str, NoticeStatus)> = components[0]
        .notices
        .iter()
        .map(|n| (n.path.as_str(), n.status))
        .collect();
    assert_eq!(
        notices,
        vec![
            ("models/LICENSE-good.txt", NoticeStatus::Present),
            ("models/LICENSE-bad.txt", NoticeStatus::Damaged),
            ("models/LICENSE-absent.txt", NoticeStatus::Missing),
        ]
    );
    assert_eq!(components[0].licences, vec!["Apache-2.0"]);
    assert!(components[0]
        .notices
        .iter()
        .all(|n| n.origin == model_delivery::NoticeOrigin::Folder));
}

#[test]
fn the_text_of_a_present_notice_is_read_and_anything_else_is_refused() {
    let (_dir, folder, cache) = folder();
    let manifest = small_manifest(&folder, &cache);

    assert_eq!(
        read_notice(&manifest, &folder, &cache, "models/LICENSE-good.txt").unwrap(),
        "Apache License, the real text\n"
    );
    // A damaged text is not shown: it is not the text the release pinned.
    assert!(read_notice(&manifest, &folder, &cache, "models/LICENSE-bad.txt").is_err());
    // A notice that is not on disk is refused, not shown as empty.
    assert!(read_notice(&manifest, &folder, &cache, "models/LICENSE-absent.txt").is_err());
    // A model file is not a notice, and a path outside the manifest is not read at all.
    assert!(read_notice(&manifest, &folder, &cache, "models/m1.gguf").is_err());
    assert!(read_notice(&manifest, &folder, &cache, "../../secrets.txt").is_err());
}

#[test]
fn an_installer_notice_is_present_only_with_its_build_time_checksum() {
    // The installer's own notice texts are checked the way a model's are (ticket 34): an altered file is damaged.
    let (dir, _folder, cache) = folder();
    let path = dir.path().join("LICENSE");
    fs::write(&path, b"Apache text").unwrap();
    let pinned = file_sha256(&path, &cache).unwrap();
    assert_eq!(
        model_delivery::bundled_notice_status(&path, &pinned, &cache),
        NoticeStatus::Present
    );
    fs::write(&path, b"Apache text, edited").unwrap();
    assert_eq!(
        model_delivery::bundled_notice_status(&path, &pinned, &cache),
        NoticeStatus::Damaged
    );
    assert_eq!(
        model_delivery::bundled_notice_status(&dir.path().join("gone"), &pinned, &cache),
        NoticeStatus::Missing
    );
}
