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
    /// What the plan fetches, each model and engine with its licence names (ticket 17).
    pub components: Vec<Component>,
    /// True when every missing file is a licence or notice text (ticket 27): AI works while they download.
    pub licences_only: bool,
    pub total_bytes: u64,
}

impl DeliveryPlan {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Whether the plan fetches a model or an engine file, rather than only licence and notice texts (ticket 34).
    pub fn fetches_models(&self) -> bool {
        self.files.iter().any(|f| !f.is_notice())
    }

    /// Recomputes the totals, the components and `licences_only` after `files` changed.
    pub fn refresh(&mut self, manifest: &AssetManifest) {
        self.components = components(manifest, &self.files);
        self.licences_only = !self.files.is_empty() && self.files.iter().all(AssetFile::is_notice);
        self.total_bytes = self.files.iter().map(|f| f.size_bytes).sum();
    }
}

/// One thing the download names to the DM: a model, or the engine of one backend, with the licences its files
/// carry (ADR 0013). A model's licence texts belong to the model; the engine's to the engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub name: String,
    /// The distinct licences of its files, in the order the plan fetches them.
    pub licences: Vec<String>,
}

/// The components of `files`, in the order their first file appears.
pub fn components(manifest: &AssetManifest, files: &[AssetFile]) -> Vec<Component> {
    let mut groups: Vec<(String, Component)> = Vec::new();
    for file in files {
        let (key, name) = if let Some(id) = &file.model {
            (format!("model:{id}"), model_name(manifest, id))
        } else if let Some(backend) = &file.backend {
            (
                format!("engine:{backend}"),
                format!("llama.cpp engine ({backend})"),
            )
        } else {
            continue;
        };
        let index = match groups.iter().position(|(k, _)| *k == key) {
            Some(index) => index,
            None => {
                groups.push((
                    key,
                    Component {
                        name,
                        licences: Vec::new(),
                    },
                ));
                groups.len() - 1
            }
        };
        let licences = &mut groups[index].1.licences;
        if !licences.contains(&file.licence) {
            licences.push(file.licence.clone());
        }
    }
    groups.into_iter().map(|(_, component)| component).collect()
}

/// A model's file name, as the offer shows it: the model file's name in the manifest, or its id.
fn model_name(manifest: &AssetManifest, id: &str) -> String {
    manifest
        .files
        .iter()
        .find(|f| f.model.as_deref() == Some(id) && !f.is_notice())
        .and_then(|f| f.path.rsplit('/').next())
        .map_or_else(|| id.to_string(), str::to_string)
}

/// The files `tier` needs on `backend` that `folder` does not hold with the pinned checksum. The engine's
/// files of that backend are needed when the folder has no engine at all (a development folder keeps its own
/// release folder), and again when the folder's llama-server is the pinned one, so its licence texts are
/// checked too (ADR 0013). A development folder is not damaged for want of a licence text (ticket 27).
pub fn plan_delivery(
    manifest: &AssetManifest,
    tier: &ModelTier,
    backend: &str,
    folder: &ModelFolder,
    checksum_cache: &Path,
) -> DeliveryPlan {
    let needs_engine = folder.llama_server_for(backend).is_none();
    let pinned_engine_installed = manifest.files.iter().any(|f| {
        f.is_engine()
            && f.backend.as_deref() == Some(backend)
            && f.path
                .rsplit('/')
                .next()
                .is_some_and(|n| n.starts_with("llama-server"))
            && installed(f, folder, checksum_cache)
    });
    let engine_wanted = needs_engine || pinned_engine_installed;
    let development = !needs_engine && !pinned_engine_installed;
    let wanted = |file: &AssetFile| {
        if file.is_notice() && development {
            false
        } else if file.is_engine() {
            engine_wanted && file.backend.as_deref() == Some(backend)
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
    let mut plan = DeliveryPlan {
        tier_id: tier.id.clone(),
        tier_label: tier.label.clone(),
        backend: backend.to_string(),
        device: None,
        components: Vec::new(),
        licences_only: false,
        total_bytes: 0,
        files,
    };
    plan.refresh(manifest);
    plan
}

/// The file is in the folder with its pinned checksum.
pub(crate) fn installed(file: &AssetFile, folder: &ModelFolder, checksum_cache: &Path) -> bool {
    let path = folder.root().join(&file.path);
    path.is_file()
        && std::fs::metadata(&path).is_ok_and(|m| m.len() == file.size_bytes)
        && file_sha256(&path, checksum_cache).is_ok_and(|sha| sha == file.sha256)
}
