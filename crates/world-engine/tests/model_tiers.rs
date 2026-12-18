//! The model tier data file (ADR 0010, ticket 02, ticket 07). The shipped file must validate, and each rule
//! the file promises must reject a broken copy with the rule's name. Tiers and measured footprints are per
//! backend; the models, their licences and checksums are shared.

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

fn backend_mut<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    value["backends"]
        .as_array_mut()
        .expect("backends array")
        .iter_mut()
        .find(|b| b["id"] == id)
        .expect("backend present")
}

/// A tier of the Vulkan backend.
fn tier_mut<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    value["backends"][0]["tiers"]
        .as_array_mut()
        .expect("tiers array")
        .iter_mut()
        .find(|t| t["id"] == id)
        .expect("tier present")
}

/// A model's measurement under the Vulkan backend.
fn measured_mut<'a>(value: &'a mut Value, model: &str) -> &'a mut Value {
    &mut value["backends"][0]["measured"][model]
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
    let vulkan = tiers
        .backend("vulkan")
        .expect("the Vulkan backend is listed");
    let ids: Vec<&str> = vulkan.tiers.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["small", "large"]);
    assert!(vulkan.tiers[0].footprint_bytes < vulkan.tiers[1].footprint_bytes);
}

#[test]
fn the_vulkan_backend_keeps_its_measured_footprints_and_device_argument() {
    // The numbers ADR 0007 and docs/ai/model-tier-spike.md record: moving them under a backend changes none.
    let tiers = parse_model_tiers(&shipped()).unwrap();
    let vulkan = tiers.backend("vulkan").unwrap();
    assert_eq!(vulkan.server_device, "Vulkan0");
    assert_eq!(vulkan.visible_devices_env, "GGML_VK_VISIBLE_DEVICES");
    let small = &vulkan.tiers[0];
    let large = &vulkan.tiers[1];
    assert_eq!(small.footprint_bytes, 1_943_158_129);
    assert_eq!(small.min_free_vram_bytes, 3_886_316_258);
    assert_eq!(large.footprint_bytes, 3_622_274_335);
    assert_eq!(large.min_free_vram_bytes, 7_244_548_670);
    assert_eq!(
        vulkan.measured["qwen3.5-2b-q4_k_m"].footprint_bytes,
        1_422_582_088
    );
}

#[test]
fn the_cuda_backend_carries_footprints_measured_on_cuda_not_copies_of_vulkan() {
    // Ticket 10: measured on the RTX 5060 with llama.cpp b12900 (CUDA 12.4 build) and checked with nvidia-smi.
    let tiers = parse_model_tiers(&shipped()).unwrap();
    let cuda = tiers.backend("cuda").expect("the CUDA backend is listed");
    assert_eq!(cuda.server_device, "CUDA0");
    assert_eq!(cuda.visible_devices_env, "CUDA_VISIBLE_DEVICES");
    assert_eq!(
        cuda.measured["qwen3.5-2b-q4_k_m"].footprint_bytes,
        1_420_484_936
    );
    assert_eq!(
        cuda.measured["qwen3.5-4b-q4_k_m"].footprint_bytes,
        3_101_698_294
    );
    assert_eq!(
        cuda.measured["qwen3-embedding-0.6b-q5_k_m"].footprint_bytes,
        524_770_345
    );
    let small = &cuda.tiers[0];
    let large = &cuda.tiers[1];
    assert_eq!(small.footprint_bytes, 1_945_255_281);
    assert_eq!(small.min_free_vram_bytes, 3_890_510_562);
    assert_eq!(large.footprint_bytes, 3_626_468_639);
    assert_eq!(large.min_free_vram_bytes, 7_252_937_278);
}

#[test]
fn a_second_backend_with_its_own_footprints_is_kept_apart_from_vulkan() {
    // Adding a backend is adding data: this copy of Vulkan has the 2B model 1 MiB heavier.
    let json = edited(|v| {
        v["backends"].as_array_mut().unwrap().truncate(1);
        let mut cuda = v["backends"][0].clone();
        cuda["id"] = Value::from("cuda");
        cuda["label"] = Value::from("CUDA");
        cuda["cudaVersion"] = Value::from("12.4");
        let m = &mut cuda["measured"]["qwen3.5-2b-q4_k_m"];
        m["weightsBytes"] = Value::from(1_320_576_614u64 + 1_048_576);
        m["footprintBytes"] = Value::from(1_422_582_088u64 + 1_048_576);
        cuda["tiers"][0]["footprintBytes"] = Value::from(1_943_158_129u64 + 1_048_576);
        cuda["tiers"][0]["minFreeVramBytes"] = Value::from(2 * (1_943_158_129u64 + 1_048_576));
        v["backends"].as_array_mut().unwrap().push(cuda);
    });
    let tiers = parse_model_tiers(&json).expect("two backends validate");
    let cuda = tiers.backend("cuda").unwrap();
    let vulkan = tiers.backend("vulkan").unwrap();
    assert_eq!(
        cuda.tiers[0].footprint_bytes,
        vulkan.tiers[0].footprint_bytes + 1_048_576
    );
    assert_eq!(vulkan.tiers[0].footprint_bytes, 1_943_158_129);
    assert!(tiers.backend("metal").is_none());
}

#[test]
fn every_tier_of_every_backend_uses_the_same_embedding_model() {
    let json = edited(|v| {
        tier_mut(v, "large")["embedding"] = Value::from("qwen3-embedding-0.6b-q8_0");
    });
    assert_eq!(rejected_by(&json), "one-embedding-model");
    let json = edited(|v| {
        v["backends"].as_array_mut().unwrap().truncate(1);
        let mut cuda = v["backends"][0].clone();
        cuda["id"] = Value::from("cuda");
        cuda["cudaVersion"] = Value::from("12.4");
        cuda["tiers"][0]["embedding"] = Value::from("qwen3-embedding-0.6b-q8_0");
        v["backends"].as_array_mut().unwrap().push(cuda);
    });
    assert_eq!(rejected_by(&json), "one-embedding-model");
}

#[test]
fn backend_ids_must_be_unique() {
    let json = edited(|v| {
        let copy = v["backends"][0].clone();
        v["backends"].as_array_mut().unwrap().push(copy);
    });
    assert_eq!(rejected_by(&json), "duplicate-backend");
}

#[test]
fn the_file_must_name_at_least_one_backend() {
    let json = edited(|v| {
        v["backends"] = Value::Array(vec![]);
    });
    assert_eq!(rejected_by(&json), "backends");
}

#[test]
fn a_backend_must_measure_every_model_its_tiers_use() {
    let json = edited(|v| {
        backend_mut(v, "vulkan")["measured"]
            .as_object_mut()
            .unwrap()
            .remove("qwen3-embedding-0.6b-q5_k_m");
    });
    assert_eq!(rejected_by(&json), "unmeasured-model");
}

#[test]
fn a_measurement_of_an_unknown_model_is_rejected() {
    let json = edited(|v| {
        let copy = v["backends"][0]["measured"]["qwen3.5-2b-q4_k_m"].clone();
        v["backends"][0]["measured"]["qwen9-imaginary"] = copy;
    });
    assert_eq!(rejected_by(&json), "unknown-model");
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
        let w = measured_mut(v, "qwen3.5-4b-q4_k_m")["weightsBytes"]
            .as_u64()
            .unwrap();
        measured_mut(v, "qwen3.5-4b-q4_k_m")["weightsBytes"] = Value::from(w + 4096);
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
fn a_tier_pinned_rules_budget_must_fit_inside_its_context() {
    let json = edited(|v| {
        tier_mut(v, "small")["pinnedRulesTokens"] = Value::from(4096);
    });
    assert_eq!(rejected_by(&json), "pinned-rules");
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
        v["schemaVersion"] = Value::from(3);
    });
    assert_eq!(rejected_by(&json), "schema-version");
}

#[test]
fn the_cuda_backend_records_the_cuda_version_its_build_was_made_with() {
    let tiers = parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let cuda = tiers
        .backend("cuda")
        .expect("the shipped tier file has a CUDA backend");
    assert_eq!(cuda.cuda_version.as_deref(), Some("13.5"));
    assert!(!cuda.tiers.is_empty());
}

#[test]
fn a_cuda_backend_without_a_cuda_version_is_refused() {
    let mut json: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let cuda = json["backends"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|b| b["id"] == "cuda")
        .unwrap();
    cuda.as_object_mut().unwrap().remove("cudaVersion");
    match parse_model_tiers(&json.to_string()) {
        Err(TierFileError::Invalid { rule, .. }) => assert_eq!(rule, "cuda-version"),
        other => panic!("expected a refused cuda-version rule, got {other:?}"),
    }
}
