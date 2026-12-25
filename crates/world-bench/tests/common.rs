//! What the suites share: the fixture World, the real model tiers and a fake GPU.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use inference::FakeBackend;
use serde_json::{json, Value};
use world_engine::{parse_model_tiers, ModelTiers};

pub const MIB: u64 = 1024 * 1024;
pub const REFUSAL: &str = "I don't have that in your world.";
pub const REPLY_TOKENS: usize = 512;

/// The fixture World's folder.
pub fn tiny() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny")
}

pub fn tiny_facts() -> Value {
    serde_json::from_str(&fs::read_to_string(tiny().join("facts.json")).unwrap()).unwrap()
}

/// The tiers the app ships with.
pub fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

/// A fake backend with one GPU.
pub fn backend() -> Arc<FakeBackend> {
    let gpu = FakeBackend::gpu(1, "Test GPU", 7899 * MIB, 7131 * MIB, false);
    Arc::new(FakeBackend::new(vec![gpu]))
}

pub fn who_rules() -> Value {
    json!({ "id": "c1", "type": "relationship", "question": "Who rules Vare?",
            "facts": [["Queen Ilse", "Ilse"]], "cite": ["ilse"] })
}

/// `who_rules` with one field changed.
pub fn who_rules_with(field: &str, value: Value) -> Value {
    let mut question = who_rules();
    question[field] = value;
    question
}

pub fn salt_question() -> Value {
    json!({ "id": "c1", "type": "direct", "question": "Salt?", "facts": [["salt"]], "cite": ["r9"] })
}
