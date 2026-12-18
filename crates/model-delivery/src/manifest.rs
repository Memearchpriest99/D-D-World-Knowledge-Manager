//! The asset manifest: which files a delivery may fetch, how each is split into parts, and the pinned
//! sha256 of every part and every whole file. Model entries must agree with the tier file (ADR 0010) and
//! carry an Apache-2.0 or MIT licence (ADR 0013).

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use world_engine::{ModelTiers, ALLOWED_LICENCES};

/// The only schema version this build reads.
pub const SUPPORTED_SCHEMA_VERSION: u32 = 2;
/// The largest part allowed: GitHub Releases refuses files of 2 GiB or more.
pub const MAX_PART_BYTES: u64 = 2 * 1024 * 1024 * 1024 - 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetManifest {
    pub schema_version: u32,
    /// Where parts without their own `url` are hosted: a part's URL is `baseUrl/name`. Empty means
    /// downloads are not set up in this build.
    pub base_url: String,
    pub files: Vec<AssetFile>,
}

/// One file of the model folder, as it is installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetFile {
    /// Relative to the model folder: `models/<file>.gguf` or `bin/<file>`.
    pub path: String,
    pub size_bytes: u64,
    pub sha256: String,
    /// The licence the file is redistributed under.
    pub licence: String,
    /// The tier file's model id, for model files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The inference backend this engine file belongs to (the tier file's backend id). Required for engine
    /// files and absent from model files, which every backend shares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    /// Where a licence or notice text was copied from: the upstream repository's URL, for a text the release
    /// pins (ADR 0013). Recorded for reviewers; the download does not read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// How a licence text was obtained when its upstream publisher does not ship one: what the publisher
    /// states, and where the text came from instead (ADR 0013). Recorded for reviewers only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    /// In order; concatenated they are the file.
    pub parts: Vec<Part>,
}

impl AssetFile {
    /// Part of the inference engine rather than a model.
    pub fn is_engine(&self) -> bool {
        self.path.starts_with("bin/")
    }

    /// A licence or notice text. It is delivered beside the files it covers and counts as one of them: a
    /// missing or altered one makes the folder damaged (ADR 0013).
    pub fn is_notice(&self) -> bool {
        self.path.rsplit('/').next().is_some_and(|name| {
            let upper = name.to_ascii_uppercase();
            upper.starts_with("LICENSE") || upper.starts_with("NOTICE")
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// The release asset's file name.
    pub name: String,
    /// A full URL for this part, instead of `baseUrl/name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub size_bytes: u64,
    pub sha256: String,
}

/// Why a manifest was refused; `rule` names the check that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    Json(String),
    Invalid { rule: &'static str, detail: String },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestError::Json(message) => {
                write!(f, "asset manifest is not valid JSON: {message}")
            }
            ManifestError::Invalid { rule, detail } => {
                write!(f, "asset manifest rule `{rule}` failed: {detail}")
            }
        }
    }
}

impl std::error::Error for ManifestError {}

fn invalid(rule: &'static str, detail: impl Into<String>) -> ManifestError {
    ManifestError::Invalid {
        rule,
        detail: detail.into(),
    }
}

/// Parses the manifest and checks it against the tier file.
pub fn parse_asset_manifest(
    json: &str,
    tiers: &ModelTiers,
) -> Result<AssetManifest, ManifestError> {
    let manifest: AssetManifest =
        serde_json::from_str(json).map_err(|e| ManifestError::Json(e.to_string()))?;
    validate_asset_manifest(&manifest, tiers)?;
    Ok(manifest)
}

pub fn validate_asset_manifest(
    manifest: &AssetManifest,
    tiers: &ModelTiers,
) -> Result<(), ManifestError> {
    if manifest.schema_version != SUPPORTED_SCHEMA_VERSION {
        return Err(invalid(
            "schema-version",
            format!("version {} is not supported", manifest.schema_version),
        ));
    }
    let mut paths = HashSet::new();
    let mut part_names = HashSet::new();
    for file in &manifest.files {
        if !paths.insert(file.path.as_str()) {
            return Err(invalid(
                "duplicate-file",
                format!("{} appears twice", file.path),
            ));
        }
        check_path(&file.path)?;
        if !is_sha256(&file.sha256) {
            return Err(invalid(
                "checksum",
                format!("{} has no valid sha256", file.path),
            ));
        }
        if file.licence.trim().is_empty() {
            return Err(invalid(
                "licence",
                format!("{} records no licence", file.path),
            ));
        }
        if file.parts.is_empty() {
            return Err(invalid("parts", format!("{} has no parts", file.path)));
        }
        let mut sum: u64 = 0;
        for part in &file.parts {
            if !part_names.insert(part.name.as_str()) {
                return Err(invalid(
                    "duplicate-part",
                    format!("part {} appears twice", part.name),
                ));
            }
            if part.name.is_empty() || part.name.contains(['/', '\\']) {
                return Err(invalid(
                    "part-name",
                    format!("{} has a bad part name", file.path),
                ));
            }
            if part.size_bytes == 0 || part.size_bytes > MAX_PART_BYTES {
                return Err(invalid(
                    "part-size",
                    format!("part {} is not between 1 byte and 2 GiB", part.name),
                ));
            }
            if !is_sha256(&part.sha256) {
                return Err(invalid(
                    "checksum",
                    format!("part {} has no valid sha256", part.name),
                ));
            }
            sum += part.size_bytes;
        }
        if sum != file.size_bytes {
            return Err(invalid(
                "part-sum",
                format!("the parts of {} do not add up to its size", file.path),
            ));
        }
        if file.path.starts_with("models/") {
            if file.is_notice() {
                check_model_notice(file, tiers)?;
            } else {
                check_model(file, tiers)?;
            }
            if file.backend.is_some() {
                return Err(invalid(
                    "backend",
                    format!("{} is a model, which every backend shares", file.path),
                ));
            }
        } else if file.model.is_some() {
            return Err(invalid(
                "model",
                format!("{} is not under models/", file.path),
            ));
        } else {
            check_engine_backend(file, tiers)?;
        }
    }
    for backend in &tiers.backends {
        for tier in &backend.tiers {
            for id in [&tier.generation, &tier.embedding] {
                if !manifest
                    .files
                    .iter()
                    .any(|f| f.model.as_deref() == Some(id.as_str()) && !f.is_notice())
                {
                    return Err(invalid(
                        "tier-model",
                        format!(
                            "tier {} uses {id}, which the manifest does not deliver",
                            tier.id
                        ),
                    ));
                }
            }
        }
        // Every backend in the tier file must be deliverable: its engine has to be in the manifest, with
        // llama-server itself, or the app could not start it.
        let engine: Vec<&AssetFile> = manifest
            .files
            .iter()
            .filter(|f| f.is_engine() && f.backend.as_deref() == Some(backend.id.as_str()))
            .collect();
        if !engine.iter().any(|f| {
            f.path
                .rsplit('/')
                .next()
                .is_some_and(|name| name.starts_with("llama-server"))
        }) {
            return Err(invalid(
                "engine",
                format!("backend {} has no llama-server in the manifest", backend.id),
            ));
        }
    }
    Ok(())
}

/// An engine file names a backend the tier file lists.
fn check_engine_backend(file: &AssetFile, tiers: &ModelTiers) -> Result<(), ManifestError> {
    let id = file.backend.as_deref().ok_or_else(|| {
        invalid(
            "backend",
            format!("{} is an engine file and names no backend", file.path),
        )
    })?;
    if tiers.backend(id).is_none() {
        return Err(invalid(
            "backend",
            format!(
                "{} names backend {id}, which the tier file does not list",
                file.path
            ),
        ));
    }
    // Vulkan's engine sits in bin/; every other backend's in bin/<id>/ (ticket 09), so the two never clash.
    let folder = if id == "vulkan" {
        "bin/".to_string()
    } else {
        format!("bin/{id}/")
    };
    let inside = file.path.strip_prefix(folder.as_str());
    if inside.is_none_or(|name| name.contains('/')) {
        return Err(invalid(
            "backend",
            format!("{} must sit in {folder} for backend {id}", file.path),
        ));
    }
    check_cuda_file(file)
}

/// The engine folders' NVIDIA files (ADR 0013). The driver library `nvcuda.dll` and NVIDIA's management library
/// `nvml.dll` come with the user's driver and are never shipped, in any engine folder (ticket 25). An NVIDIA
/// runtime library is one of the three Attachment A files the pinned build loads, under NVIDIA's licence.
fn check_cuda_file(file: &AssetFile) -> Result<(), ManifestError> {
    let name = file
        .path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.starts_with("nvcuda") || name.starts_with("nvml") {
        return Err(invalid(
            "cuda-runtime",
            format!("{} is the user's driver and is never shipped", file.path),
        ));
    }
    if file.backend.as_deref() != Some("cuda") {
        return Ok(());
    }
    const NVIDIA_PREFIXES: [&str; 8] = [
        "cudart", "cublas", "nvrtc", "cufft", "curand", "cusparse", "cusolver", "npp",
    ];
    const ATTACHMENT_A: [&str; 3] = ["cudart64_", "cublas64_", "cublaslt64_"];
    if NVIDIA_PREFIXES.iter().any(|p| name.starts_with(p)) {
        if !(name.ends_with(".dll") && ATTACHMENT_A.iter().any(|p| name.starts_with(p))) {
            return Err(invalid(
                "cuda-runtime",
                format!("{} is not a library ADR 0013 permits", file.path),
            ));
        }
        if file.licence != "NVIDIA CUDA EULA" {
            return Err(invalid(
                "licence",
                format!("{} must record NVIDIA's licence", file.path),
            ));
        }
    }
    Ok(())
}

fn check_path(path: &str) -> Result<(), ManifestError> {
    let bad = || {
        invalid(
            "path",
            format!("{path} is not models/<file>, bin/<file> or bin/<backend>/<file>"),
        )
    };
    let plain = |name: &str| {
        !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != ".."
    };
    let segments: Vec<&str> = path.split('/').collect();
    let ok = match segments.as_slice() {
        ["models", name] | ["bin", name] => plain(name),
        ["bin", backend, name] => plain(backend) && plain(name),
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(bad())
    }
}

fn check_model(file: &AssetFile, tiers: &ModelTiers) -> Result<(), ManifestError> {
    let id = file
        .model
        .as_deref()
        .ok_or_else(|| invalid("model", format!("{} names no model", file.path)))?;
    let model = tiers
        .models
        .iter()
        .find(|m| m.id == id)
        .ok_or_else(|| invalid("model", format!("{} is not in the tier file", id)))?;
    if file.path != format!("models/{}", model.file) {
        return Err(invalid(
            "model",
            format!("{} is not the file of {id}", file.path),
        ));
    }
    if file.sha256 != model.sha256 || file.size_bytes != model.size_bytes {
        return Err(invalid(
            "model",
            format!(
                "{} differs from the tier file's checksum or size",
                file.path
            ),
        ));
    }
    if file.licence != model.licence || !ALLOWED_LICENCES.contains(&file.licence.as_str()) {
        return Err(invalid(
            "licence",
            format!(
                "{} must record the tier file's Apache-2.0 or MIT licence",
                file.path
            ),
        ));
    }
    Ok(())
}

/// A licence text beside a model: it names a model in the tier file, records that model's licence, and sits
/// in the model folder (ADR 0013). It is not the model file, so its checksum is its own.
fn check_model_notice(file: &AssetFile, tiers: &ModelTiers) -> Result<(), ManifestError> {
    let id = file
        .model
        .as_deref()
        .ok_or_else(|| invalid("model", format!("{} names no model", file.path)))?;
    let model = tiers
        .models
        .iter()
        .find(|m| m.id == id)
        .ok_or_else(|| invalid("model", format!("{} is not in the tier file", id)))?;
    if file.licence != model.licence {
        return Err(invalid(
            "licence",
            format!(
                "{} must record {id}'s licence, {}",
                file.path, model.licence
            ),
        ));
    }
    Ok(())
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
