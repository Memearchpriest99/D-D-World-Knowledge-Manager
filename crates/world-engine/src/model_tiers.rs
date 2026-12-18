//! The model tier data file (ADR 0010). It lists the local models the app may load, the inference backends
//! that run them (ticket 07), and what each model and tier costs on each backend's GPU. The file is data;
//! this module only parses and checks it. Choosing a tier for a given GPU is the supervisor's job.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

/// The only schema version this build reads.
pub const SUPPORTED_SCHEMA_VERSION: u32 = 2;
/// Licences a shipped model may carry (ADR 0013).
pub const ALLOWED_LICENCES: [&str; 2] = ["Apache-2.0", "MIT"];

/// The parsed tier data file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTiers {
    pub schema_version: u32,
    /// The share of free device-local VRAM a tier may use, as a percentage.
    pub budget_percent: u64,
    /// The hard ceiling on any tier's device-local footprint, in bytes.
    pub hard_cap_bytes: u64,
    /// The model files, shared by every backend: identity, licence and checksum.
    pub models: Vec<Model>,
    /// The inference backends, each with its own measured footprints and tiers.
    pub backends: Vec<BackendTiers>,
}

impl ModelTiers {
    /// The backend with this id, such as `vulkan`.
    pub fn backend(&self, id: &str) -> Option<&BackendTiers> {
        self.backends.iter().find(|b| b.id == id)
    }
}

/// One inference backend (ADR 0007): how to start its server and what its tiers cost on its GPUs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendTiers {
    pub id: String,
    pub label: String,
    /// The `--device` the server is given, as llama.cpp names the one visible GPU.
    pub server_device: String,
    /// The environment variable that restricts the server to the chosen GPU.
    pub visible_devices_env: String,
    /// The load parameters the footprints were measured with (information; the sidecar's own constants
    /// must match them).
    pub measured_with: serde_json::Value,
    /// Device-local bytes of each model at its measured context length, by model id.
    pub measured: BTreeMap<String, Measured>,
    /// The CUDA version the backend's build was made with, as `major.minor` (CUDA backend only). A driver
    /// must support at least this (ticket 09).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuda_version: Option<String>,
    /// Smallest first.
    pub tiers: Vec<ModelTier>,
}

/// One tier: a generation model plus the embedding model every tier shares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTier {
    pub id: String,
    pub label: String,
    pub generation: String,
    pub embedding: String,
    pub context_length: u32,
    /// The most tokens of World Rules pinned context (ADR 0027) this tier sends on each AI turn. Set per
    /// class: a smaller model loses more to a long prompt, and the reply and the rest of the prompt need
    /// the remainder of the context.
    pub pinned_rules_tokens: u32,
    pub footprint_bytes: u64,
    /// The free VRAM needed before this tier is offered: footprint divided by the budget share.
    pub min_free_vram_bytes: u64,
}

/// One model file. What it costs depends on the backend (see `BackendTiers::measured`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    /// `generation` or `embedding`.
    pub role: String,
    pub family: String,
    pub parameters: String,
    pub quantisation: String,
    pub file: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub licence: String,
    pub source: String,
    #[serde(default)]
    pub dimensions: Option<u32>,
    pub context_length: u32,
    #[serde(default)]
    pub evaluation: Option<serde_json::Value>,
    #[serde(default)]
    pub note: Option<String>,
}

/// Device-local bytes at the measured context length, plus host-side bytes for information.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measured {
    pub weights_bytes: u64,
    pub kv_bytes: u64,
    pub compute_bytes: u64,
    pub footprint_bytes: u64,
    pub host_bytes: u64,
}

/// Why a tier file was refused. `Invalid` names the rule that failed, so a test or a log can say which.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TierFileError {
    Json(String),
    Invalid { rule: &'static str, detail: String },
}

impl fmt::Display for TierFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TierFileError::Json(message) => write!(f, "tier file is not valid JSON: {message}"),
            TierFileError::Invalid { rule, detail } => {
                write!(f, "tier file rule `{rule}` failed: {detail}")
            }
        }
    }
}

impl std::error::Error for TierFileError {}

/// `12.4`: two numbers joined by a dot.
fn is_major_minor(text: &str) -> bool {
    let Some((major, minor)) = text.split_once('.') else {
        return false;
    };
    [major, minor]
        .iter()
        .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn invalid(rule: &'static str, detail: impl Into<String>) -> TierFileError {
    TierFileError::Invalid {
        rule,
        detail: detail.into(),
    }
}

/// Parses and validates the tier data file. Every rule in ADR 0010 and the ticket 02 and 07 checklists is
/// checked here.
pub fn parse_model_tiers(json: &str) -> Result<ModelTiers, TierFileError> {
    let file: ModelTiers =
        serde_json::from_str(json).map_err(|e| TierFileError::Json(e.to_string()))?;
    validate(&file)?;
    Ok(file)
}

fn validate(file: &ModelTiers) -> Result<(), TierFileError> {
    if file.schema_version != SUPPORTED_SCHEMA_VERSION {
        return Err(invalid(
            "schema-version",
            format!("version {} is not supported", file.schema_version),
        ));
    }
    if file.budget_percent == 0 || file.budget_percent > 100 {
        return Err(invalid("budget", "budgetPercent must be between 1 and 100"));
    }

    let mut model_ids = HashSet::new();
    for model in &file.models {
        if !model_ids.insert(model.id.as_str()) {
            return Err(invalid(
                "duplicate-model",
                format!("model {} appears twice", model.id),
            ));
        }
        if model.role != "generation" && model.role != "embedding" {
            return Err(invalid(
                "role",
                format!("model {} has role {}", model.id, model.role),
            ));
        }
        if !ALLOWED_LICENCES.contains(&model.licence.as_str()) {
            return Err(invalid(
                "licence",
                format!("model {} is licensed {}", model.id, model.licence),
            ));
        }
        if !is_sha256(&model.sha256) {
            return Err(invalid(
                "checksum",
                format!("model {} has no valid sha256", model.id),
            ));
        }
    }

    if file.backends.is_empty() {
        return Err(invalid("backends", "the file lists no backends"));
    }
    let mut backend_ids = HashSet::new();
    for backend in &file.backends {
        if !backend_ids.insert(backend.id.as_str()) {
            return Err(invalid(
                "duplicate-backend",
                format!("backend {} appears twice", backend.id),
            ));
        }
        if backend.id == "cuda" && !backend.cuda_version.as_deref().is_some_and(is_major_minor) {
            return Err(invalid(
                "cuda-version",
                "the cuda backend names no major.minor CUDA version",
            ));
        }
        if backend.tiers.is_empty() {
            return Err(invalid(
                "tiers",
                format!("backend {} lists no tiers", backend.id),
            ));
        }
        for (model, m) in &backend.measured {
            if !file.models.iter().any(|known| &known.id == model) {
                return Err(invalid(
                    "unknown-model",
                    format!("backend {} measures unknown model {model}", backend.id),
                ));
            }
            if m.weights_bytes + m.kv_bytes + m.compute_bytes != m.footprint_bytes {
                return Err(invalid(
                    "measured-footprint",
                    format!(
                        "model {model} on backend {} parts do not sum to its footprint",
                        backend.id
                    ),
                ));
            }
        }
        let mut tier_ids = HashSet::new();
        for tier in &backend.tiers {
            if !tier_ids.insert(tier.id.as_str()) {
                return Err(invalid(
                    "duplicate-tier",
                    format!("tier {} of backend {} appears twice", tier.id, backend.id),
                ));
            }
            let generation = find_model(file, &tier.generation, "generation", &tier.id)?;
            find_model(file, &tier.embedding, "embedding", &tier.id)?;
            if tier.context_length != generation.context_length {
                return Err(invalid(
                    "context",
                    format!("tier {} context differs from its generation model", tier.id),
                ));
            }
            if tier.pinned_rules_tokens == 0 || tier.pinned_rules_tokens >= tier.context_length {
                return Err(invalid(
                    "pinned-rules",
                    format!(
                        "tier {} pinned rules budget must be above 0 and below its context length",
                        tier.id
                    ),
                ));
            }
        }
    }

    // Every tier of every backend shares one embedding model, so vectors are the same whichever backend runs.
    let mut tiers_in_order = file.backends.iter().flat_map(|b| b.tiers.iter());
    if let Some(first) = tiers_in_order.next() {
        if let Some(other) = tiers_in_order.find(|t| t.embedding != first.embedding) {
            return Err(invalid(
                "one-embedding-model",
                format!(
                    "tier {} uses {} but tier {} uses {}",
                    first.id, first.embedding, other.id, other.embedding
                ),
            ));
        }
    }

    for backend in &file.backends {
        for tier in &backend.tiers {
            let generation = find_model(file, &tier.generation, "generation", &tier.id)?;
            let embedding = find_model(file, &tier.embedding, "embedding", &tier.id)?;
            let measured = |model: &Model| {
                backend.measured.get(&model.id).ok_or_else(|| {
                    invalid(
                        "unmeasured-model",
                        format!(
                            "tier {} of backend {} uses {}, which the backend does not measure",
                            tier.id, backend.id, model.id
                        ),
                    )
                })
            };
            let expected =
                measured(generation)?.footprint_bytes + measured(embedding)?.footprint_bytes;
            if tier.footprint_bytes != expected {
                return Err(invalid(
                    "footprint-sum",
                    format!(
                        "tier {} of backend {} footprint is not generation plus embedding",
                        tier.id, backend.id
                    ),
                ));
            }
            if tier.footprint_bytes > file.hard_cap_bytes {
                return Err(invalid(
                    "hard-cap",
                    format!(
                        "tier {} of backend {} exceeds the hard cap",
                        tier.id, backend.id
                    ),
                ));
            }
            // minFree * budgetPercent must cover footprint * 100, so the tier fits within its share of free VRAM.
            if u128::from(tier.min_free_vram_bytes) * u128::from(file.budget_percent)
                < u128::from(tier.footprint_bytes) * 100
            {
                return Err(invalid(
                    "budget",
                    format!(
                        "tier {} of backend {} minimum free VRAM does not cover its footprint",
                        tier.id, backend.id
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn find_model<'a>(
    file: &'a ModelTiers,
    id: &str,
    role: &str,
    tier: &str,
) -> Result<&'a Model, TierFileError> {
    let model = file.models.iter().find(|m| m.id == id).ok_or_else(|| {
        invalid(
            "unknown-model",
            format!("tier {tier} names unknown model {id}"),
        )
    })?;
    if model.role != role {
        return Err(invalid(
            "role",
            format!(
                "tier {tier} uses {id} as a {role} model but it is a {}",
                model.role
            ),
        ));
    }
    Ok(model)
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
