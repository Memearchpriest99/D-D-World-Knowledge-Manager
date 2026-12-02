//! The model tier data file (ADR 0010, ticket 02). The shipped file must validate, and each rule
//! the file promises must reject a broken copy with the rule's name.

use serde_json::Value;
use world_engine::{parse_model_tiers, TierFileError};

fn shipped() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/ai/model-tiers.json"
    ))
    .expect("data/ai/model-tiers.json is read")
}

/// The shipped file with one edit applied to its JSON.
fn edited(change: impl FnOnce(&mut Value)) -> String {
    let mut value: Value = serde_json::from_str(&shipped()).expect("shipped file is JSON");
    change(&mut value);
    value.to_string()
}

fn model_mut<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    value["models"]
        .as_array_mut()
        .expect("models array")
        .iter_mut()
        .find(|m| m["id"] == id)
        .expect("model present")
}

fn tier_mut<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    value["tiers"]
        .as_array_mut()
        .expect("tiers array")
        .iter_mut()
        .find(|t| t["id"] == id)
        .expect("tier present")
}

fn rejected_by(json: &str) -> &'static str {
    match parse_model_tiers(json) {
        Err(TierFileError::Invalid { rule, .. }) => rule,
        Err(other) => panic!("expected a rule rejection, got {other}"),
        Ok(_) => panic!("expected the file to be rejected"),
    }
}

#[test]
fn the_shipped_tier_file_validates_and_lists_two_tiers_smallest_first() {
    let tiers = parse_model_tiers(&shipped()).expect("shipped file validates");
    let ids: Vec<&str> = tiers.tiers.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["small", "large"]);
    assert!(tiers.tiers[0].footprint_bytes < tiers.tiers[1].footprint_bytes);
}

#[test]
fn every_tier_uses_the_same_embedding_model() {
    let json = edited(|v| {
        tier_mut(v, "large")["embedding"] = Value::from("qwen3-embedding-0.6b-q8_0");
    });
    assert_eq!(rejected_by(&json), "one-embedding-model");
}

#[test]
fn a_licence_other_than_apache_or_mit_is_rejected() {
    let json = edited(|v| {
        model_mut(v, "qwen3.5-2b-q4_k_m")["licence"] = Value::from("Qwen-Research");
    });
    assert_eq!(rejected_by(&json), "licence");
}

#[test]
fn an_mit_licence_is_accepted() {
    let json = edited(|v| {
        model_mut(v, "qwen3.5-2b-q4_k_m")["licence"] = Value::from("MIT");
    });
    parse_model_tiers(&json).expect("MIT is an allowed licence");
}

#[test]
fn a_tier_over_the_hard_cap_is_rejected() {
    let json = edited(|v| {
        v["hardCapBytes"] = Value::from(1_000_000_000u64);
    });
    assert_eq!(rejected_by(&json), "hard-cap");
}

#[test]
fn a_tier_footprint_that_does_not_add_up_is_rejected() {
    let json = edited(|v| {
        let f = tier_mut(v, "small")["footprintBytes"].as_u64().unwrap();
        tier_mut(v, "small")["footprintBytes"] = Value::from(f + 1);
    });
    assert_eq!(rejected_by(&json), "footprint-sum");
}

#[test]
fn a_model_whose_measured_parts_do_not_sum_is_rejected() {
    let json = edited(|v| {
        let w = model_mut(v, "qwen3.5-4b-q4_k_m")["measured"]["weightsBytes"]
            .as_u64()
            .unwrap();
        model_mut(v, "qwen3.5-4b-q4_k_m")["measured"]["weightsBytes"] = Value::from(w + 4096);
    });
    assert_eq!(rejected_by(&json), "measured-footprint");
}

#[test]
fn a_minimum_free_vram_below_twice_the_footprint_is_rejected() {
    let json = edited(|v| {
        let f = tier_mut(v, "large")["footprintBytes"].as_u64().unwrap();
        tier_mut(v, "large")["minFreeVramBytes"] = Value::from(f + 1);
    });
    assert_eq!(rejected_by(&json), "budget");
}

#[test]
fn a_tier_naming_an_unknown_model_is_rejected() {
    let json = edited(|v| {
        tier_mut(v, "small")["generation"] = Value::from("qwen9-imaginary");
    });
    assert_eq!(rejected_by(&json), "unknown-model");
}

#[test]
fn a_tier_using_an_embedding_model_as_its_generation_model_is_rejected() {
    let json = edited(|v| {
        tier_mut(v, "small")["generation"] = Value::from("qwen3-embedding-0.6b-q5_k_m");
    });
    assert_eq!(rejected_by(&json), "role");
}

#[test]
fn a_tier_context_length_must_match_its_generation_model() {
    let json = edited(|v| {
        tier_mut(v, "small")["contextLength"] = Value::from(8192);
    });
    assert_eq!(rejected_by(&json), "context");
}

#[test]
fn a_checksum_that_is_not_a_sha256_is_rejected() {
    let json = edited(|v| {
        model_mut(v, "qwen3.5-2b-q4_k_m")["sha256"] = Value::from("abc");
    });
    assert_eq!(rejected_by(&json), "checksum");
}

#[test]
fn an_unknown_schema_version_is_rejected() {
    let json = edited(|v| {
        v["schemaVersion"] = Value::from(2);
    });
    assert_eq!(rejected_by(&json), "schema-version");
}
