//! What a delivery fetches: the chosen tier's model files and, when it is not installed, the inference
//! engine, leaving out every file already in the model folder with the right checksum.

use std::path::Path;

use inference::{file_sha256, ModelFolder};
use serde::Serialize;
use world_engine::ModelTier;

use crate::manifest::{AssetFile, AssetManifest};

/// The files to fetch for one tier on one backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryPlan {
    pub tier_id: String,
    pub tier_label: String,
    /// The inference backend whose engine the plan fetches (ticket 07).
    pub backend: String,
    /// The GPU the tier was chosen for.
    pub device: Option<String>,
    /// Missing or damaged files only; empty when the tier is installed.
    pub files: Vec<AssetFile>,
    pub total_bytes: u64,
}

impl DeliveryPlan {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// The files `tier` needs on `backend` that `folder` does not hold with the pinned checksum. The engine's
/// files of that backend are needed only when the folder has no engine at all (a development folder keeps
/// its own release folder).
pub fn plan_delivery(
    manifest: &AssetManifest,
    tier: &ModelTier,
    backend: &str,
    folder: &ModelFolder,
    checksum_cache: &Path,
) -> DeliveryPlan {
    let needs_engine = folder.llama_server_for(backend).is_none();
    let wanted = |file: &AssetFile| {
        if file.is_engine() {
            needs_engine && file.backend.as_deref() == Some(backend)
        } else {
            file.model.as_deref() == Some(tier.generation.as_str())
                || file.model.as_deref() == Some(tier.embedding.as_str())
        }
    };
    // The engine's libraries, then llama-server itself (its presence marks the engine installed, so it
    // comes last), then the generation model, then the embedding model.
    let order = |file: &AssetFile| match file.model.as_deref() {
        None if file.path.starts_with("bin/llama-server") => 1,
        None => 0,
        Some(id) if id == tier.generation => 2,
        Some(_) => 3,
    };
    let mut files: Vec<AssetFile> = manifest
        .files
        .iter()
        .filter(|f| wanted(f) && !installed(f, folder, checksum_cache))
        .cloned()
        .collect();
    files.sort_by_key(order);
    DeliveryPlan {
        tier_id: tier.id.clone(),
        tier_label: tier.label.clone(),
        backend: backend.to_string(),
        device: None,
        total_bytes: files.iter().map(|f| f.size_bytes).sum(),
        files,
    }
}

/// The file is in the folder with its pinned checksum.
pub(crate) fn installed(file: &AssetFile, folder: &ModelFolder, checksum_cache: &Path) -> bool {
    let path = folder.root().join(&file.path);
    path.is_file()
        && std::fs::metadata(&path).is_ok_and(|m| m.len() == file.size_bytes)
        && file_sha256(&path, checksum_cache).is_ok_and(|sha| sha == file.sha256)
}
