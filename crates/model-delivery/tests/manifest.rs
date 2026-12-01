//! The asset manifest built into the app: it agrees with the tier file, records a permitted licence for
//! every model (ADR 0013), and splits files under the 2 GiB release limit (ADR 0011).
mod support;

use model_delivery::{
    parse_asset_manifest, validate_asset_manifest, ManifestError, MAX_PART_BYTES,
};
use support::Fixture;
use world_engine::parse_model_tiers;

const TIER_FILE: &str = include_str!("../../../data/ai/model-tiers.json");
const MANIFEST_FILE: &str = include_str!("../../../data/ai/model-assets.json");

fn rule(result: Result<(), ManifestError>) -> &'static str {
    match result {
        Err(ManifestError::Invalid { rule, .. }) => rule,
        other => panic!("expected a broken rule, got {other:?}"),
    }
}

#[test]
fn the_shipped_manifest_delivers_every_tier_model_with_its_pinned_checksum_and_licence() {
    let tiers = parse_model_tiers(TIER_FILE).unwrap();
    let manifest = parse_asset_manifest(MANIFEST_FILE, &tiers).unwrap();
    for tier in &tiers.tiers {
        for id in [&tier.generation, &tier.embedding] {
            let model = tiers.models.iter().find(|m| &m.id == id).unwrap();
            let file = manifest
                .files
                .iter()
                .find(|f| f.model.as_deref() == Some(id.as_str()))
                .unwrap();
            assert_eq!(file.sha256, model.sha256);
            assert!(["Apache-2.0", "MIT"].contains(&file.licence.as_str()));
        }
    }
    assert!(manifest
        .files
        .iter()
        .flat_map(|f| &f.parts)
        .all(|p| p.size_bytes <= MAX_PART_BYTES));
    // The 4B model is larger than one release asset may be.
    let large = manifest
        .files
        .iter()
        .find(|f| f.model.as_deref() == Some("qwen3.5-4b-q4_k_m"))
        .unwrap();
    assert!(large.parts.len() > 1);
    // The engine comes with the models, so an installed app needs nothing else.
    assert!(manifest
        .files
        .iter()
        .any(|f| f.path.starts_with("bin/llama-server")));
}

#[test]
fn a_part_of_2_gib_or_more_is_refused() {
    let f = Fixture::new();
    let mut manifest = f.manifest("");
    let file = &mut manifest.files[1];
    file.parts[0].size_bytes = MAX_PART_BYTES + 1;
    file.size_bytes = file.parts.iter().map(|p| p.size_bytes).sum();
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "part-size"
    );
}

#[test]
fn parts_must_add_up_to_the_file() {
    let f = Fixture::new();
    let mut manifest = f.manifest("");
    manifest.files[1].parts.pop();
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "part-sum"
    );
}

#[test]
fn a_model_must_carry_the_tier_files_permitted_licence() {
    let f = Fixture::new();
    let mut manifest = f.manifest("");
    manifest.files[1].licence = "Llama-Community".into();
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "licence"
    );
}

#[test]
fn a_model_checksum_must_match_the_tier_file() {
    let f = Fixture::new();
    let mut manifest = f.manifest("");
    manifest.files[1].sha256 = "0".repeat(64);
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "model"
    );
}

#[test]
fn every_tier_model_must_be_delivered() {
    let f = Fixture::new();
    let mut manifest = f.manifest("");
    manifest
        .files
        .retain(|file| file.model.as_deref() != Some("embed"));
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "tier-model"
    );
}

#[test]
fn paths_stay_inside_the_model_folder() {
    let f = Fixture::new();
    for bad in [
        "models/../x.gguf",
        "../x",
        "bin/a/b.dll",
        "other/x",
        "models/",
        "C:/x",
    ] {
        let mut manifest = f.manifest("");
        manifest.files[0].path = bad.into();
        assert_eq!(
            rule(validate_asset_manifest(&manifest, &f.tiers())),
            "path",
            "{bad}"
        );
    }
}
