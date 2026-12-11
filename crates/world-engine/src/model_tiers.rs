//! The model tier data file (ADR 0010). It lists the local models the app may load and what each
//! costs on the GPU. The file is data; this module only parses and checks it. Choosing a tier for
//! a given GPU is ticket 03's job.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

/// The only schema version this build reads.
pub const SUPPORTED_SCHEMA_VERSION: u32 = 1;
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
    /// Smallest first.
    pub tiers: Vec<ModelTier>,
    pub models: Vec<Model>,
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
    pub footprint_bytes: u64,
    /// The free VRAM needed before this tier is offered: footprint divided by the budget share.
    pub min_free_vram_bytes: u64,
}

/// One model file and what it costs when loaded at its measured context length.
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
    pub measured: Measured,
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

fn invalid(rule: &'static str, detail: impl Into<String>) -> TierFileError {
    TierFileError::Invalid {
        rule,
        detail: detail.into(),
    }
}

/// Parses and validates the tier data file. Every rule in ADR 0010 and the ticket 02 checklist is checked here.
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
        let m = &model.measured;
        if m.weights_bytes + m.kv_bytes + m.compute_bytes != m.footprint_bytes {
            return Err(invalid(
                "measured-footprint",
                format!("model {} parts do not sum to its footprint", model.id),
            ));
        }
    }

    if file.tiers.is_empty() {
        return Err(invalid("tiers", "the file lists no tiers"));
    }
    let mut tier_ids = HashSet::new();
    for tier in &file.tiers {
        if !tier_ids.insert(tier.id.as_str()) {
            return Err(invalid(
                "duplicate-tier",
                format!("tier {} appears twice", tier.id),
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
    }

    let first_embedding = &file.tiers[0].embedding;
    if let Some(other) = file.tiers.iter().find(|t| &t.embedding != first_embedding) {
        return Err(invalid(
            "one-embedding-model",
            format!(
                "tier {} uses {} but tier {} uses {}",
                file.tiers[0].id, first_embedding, other.id, other.embedding
            ),
        ));
    }

    for tier in &file.tiers {
        let generation = find_model(file, &tier.generation, "generation", &tier.id)?;
        let embedding = find_model(file, &tier.embedding, "embedding", &tier.id)?;
        let expected = generation.measured.footprint_bytes + embedding.measured.footprint_bytes;
        if tier.footprint_bytes != expected {
            return Err(invalid(
                "footprint-sum",
                format!(
                    "tier {} footprint is not generation plus embedding",
                    tier.id
                ),
            ));
        }
        if tier.footprint_bytes > file.hard_cap_bytes {
            return Err(invalid(
                "hard-cap",
                format!("tier {} exceeds the hard cap", tier.id),
            ));
        }
        // minFree * budgetPercent must cover footprint * 100, so the tier fits within its share of free VRAM.
        if u128::from(tier.min_free_vram_bytes) * u128::from(file.budget_percent)
            < u128::from(tier.footprint_bytes) * 100
        {
            return Err(invalid(
                "budget",
                format!(
                    "tier {} minimum free VRAM does not cover its footprint",
                    tier.id
                ),
            ));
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
