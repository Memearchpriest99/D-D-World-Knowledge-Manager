//! What a delivery fetches: the chosen tier only, never a file already installed with the right checksum,
//! and the engine only when the folder has none.
mod support;

use inference::ModelFolder;
use model_delivery::plan_delivery;
use support::{server_exe, Fixture, ENGINE_NOTICE, MODEL_NOTICE};

fn paths(plan: &model_delivery::DeliveryPlan) -> Vec<String> {
    plan.files.iter().map(|f| f.path.clone()).collect()
}

#[test]
fn an_empty_folder_needs_the_engine_and_the_tiers_two_models() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path());
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest(""),
        &tiers.backend("vulkan").unwrap().tiers[1],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    assert_eq!(plan.tier_id, "large");
    assert_eq!(plan.tier_label, "Large");
    assert_eq!(
        paths(&plan),
        [
            format!("bin/{}", server_exe()),
            "models/gen-large.gguf".to_string(),
            "models/embed.gguf".to_string()
        ]
    );
    assert_eq!(
        plan.total_bytes,
        f.engine_bytes.len() as u64 + 500_000 + 120_000
    );
}

#[test]
fn installed_files_with_the_right_checksum_are_left_alone() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path());
    std::fs::create_dir_all(dir.path().join("models")).unwrap();
    std::fs::write(folder.model_path("embed.gguf"), &f.embedding.bytes).unwrap();
    // A file with the wrong bytes counts as missing.
    std::fs::write(folder.model_path("gen-small.gguf"), b"wrong").unwrap();
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    assert_eq!(
        paths(&plan),
        [
            format!("bin/{}", server_exe()),
            "models/gen-small.gguf".to_string()
        ]
    );
}

#[test]
fn a_development_folder_with_its_own_engine_release_folder_needs_no_engine() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let release = dir.path().join("bin").join("llama-b12900-win-vulkan-x64");
    std::fs::create_dir_all(&release).unwrap();
    std::fs::write(release.join(server_exe()), b"engine").unwrap();
    let folder = ModelFolder::new(dir.path());
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    assert!(plan.files.iter().all(|file| !file.is_engine()));
}

#[test]
fn a_plan_fetches_only_the_engine_of_its_own_backend() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path());
    let tiers = f.tiers();
    // The Vulkan engine is tagged vulkan, so a plan for another backend leaves it out.
    let plan = plan_delivery(
        &f.manifest(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "cuda",
        &folder,
        &dir.path().join("c.json"),
    );
    assert_eq!(plan.backend, "cuda");
    assert!(plan.files.iter().all(|file| !file.is_engine()));
    assert_eq!(
        paths(&plan),
        [
            "models/gen-small.gguf".to_string(),
            "models/embed.gguf".to_string()
        ]
    );
}

#[test]
fn a_cuda_plan_fetches_the_cuda_engine_even_when_the_vulkan_engine_is_installed() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("bin")).unwrap();
    std::fs::write(dir.path().join("bin").join(server_exe()), b"vulkan").unwrap();
    let folder = ModelFolder::new(dir.path());
    let mut manifest = f.manifest("");
    let mut cuda_engine = manifest
        .files
        .iter()
        .find(|f| f.path.starts_with("bin/"))
        .unwrap()
        .clone();
    cuda_engine.path = format!("bin/cuda/{}", server_exe());
    cuda_engine.backend = Some("cuda".into());
    cuda_engine.parts[0].name = format!("cuda-{}", server_exe());
    manifest.files.push(cuda_engine);
    let tiers = f.tiers();
    let plan = plan_delivery(
        &manifest,
        &tiers.backend("vulkan").unwrap().tiers[0],
        "cuda",
        &folder,
        &dir.path().join("c.json"),
    );
    assert_eq!(
        paths(&plan),
        [
            format!("bin/cuda/{}", server_exe()),
            "models/gen-small.gguf".to_string(),
            "models/embed.gguf".to_string()
        ]
    );
}

#[test]
fn the_cuda_plan_for_the_shipped_manifest_shows_the_whole_cuda_set_before_anything_is_fetched() {
    const TIER_FILE: &str = include_str!("../../../data/ai/model-tiers.json");
    const ASSETS: &str = include_str!("../../../data/ai/model-assets.json");
    let tiers = world_engine::parse_model_tiers(TIER_FILE).unwrap();
    let manifest = model_delivery::parse_asset_manifest(ASSETS, &tiers).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path());
    let tier = &tiers.backend("cuda").unwrap().tiers[0];
    let plan = plan_delivery(&manifest, tier, "cuda", &folder, &dir.path().join("c.json"));
    let cuda_set: u64 = manifest
        .files
        .iter()
        .filter(|f| f.backend.as_deref() == Some("cuda"))
        .map(|f| f.size_bytes)
        .sum();
    let models: u64 = plan
        .files
        .iter()
        .filter(|f| f.model.is_some())
        .map(|f| f.size_bytes)
        .sum();
    assert_eq!(plan.total_bytes, cuda_set + models);
    assert!(plan
        .files
        .iter()
        .all(|f| f.backend.as_deref() != Some("vulkan")));
}

/// A folder holding the small tier's two models, the engine and whatever licence texts the test lists.
fn folder_with(f: &Fixture, dir: &std::path::Path, texts: &[&str]) -> ModelFolder {
    std::fs::create_dir_all(dir.join("models")).unwrap();
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let folder = ModelFolder::new(dir);
    std::fs::write(folder.model_path("gen-small.gguf"), &f.small.bytes).unwrap();
    std::fs::write(folder.model_path("embed.gguf"), &f.embedding.bytes).unwrap();
    std::fs::write(dir.join("bin").join(server_exe()), &f.engine_bytes).unwrap();
    for text in texts {
        match *text {
            "model" => {
                std::fs::write(folder.model_path("LICENSE-gen-small.txt"), MODEL_NOTICE).unwrap()
            }
            "engine" => std::fs::write(dir.join("bin/LICENSE"), ENGINE_NOTICE).unwrap(),
            other => panic!("unknown text {other}"),
        }
    }
    folder
}

#[test]
fn a_missing_model_licence_text_makes_the_tier_damaged_and_only_the_text_is_fetched() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_with(&f, dir.path(), &["engine"]);
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    assert_eq!(paths(&plan), ["models/LICENSE-gen-small.txt"]);
    assert!(
        plan.licences_only,
        "only a licence text is missing, so AI keeps working"
    );
}

#[test]
fn a_missing_model_file_is_not_a_licence_only_plan() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_with(&f, dir.path(), &["engine"]);
    std::fs::remove_file(folder.model_path("gen-small.gguf")).unwrap();
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    assert!(!plan.is_empty());
    assert!(!plan.licences_only);
}

#[test]
fn a_missing_engine_licence_text_is_fetched_when_the_installed_engine_is_the_release_one() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_with(&f, dir.path(), &["model"]);
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    assert_eq!(paths(&plan), ["bin/LICENSE"]);
}

#[test]
fn a_development_folder_with_its_own_engine_gets_no_licence_text_offer() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    // Every model file is in place, but the model's licence text is not, and the engine is another build's.
    let folder = folder_with(&f, dir.path(), &[]);
    std::fs::write(dir.path().join("bin").join(server_exe()), b"dev engine").unwrap();
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    assert!(
        plan.is_empty(),
        "a development folder is not damaged: {:?}",
        paths(&plan)
    );
}

#[test]
fn a_development_engine_is_given_no_licence_texts() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_with(&f, dir.path(), &["model"]);
    // Another build's llama-server: not the pinned one, so the folder keeps its own engine and no texts.
    std::fs::write(dir.path().join("bin").join(server_exe()), b"dev engine").unwrap();
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    assert!(plan.files.iter().all(|file| !file.is_engine()));
}

/// The shipped manifest's small tier, from empty: the embedding model's Apache-2.0 notice is fetched with the
/// model, and the offer names the embedding model with its licence (ticket 23).
#[test]
fn a_fresh_install_fetches_the_embedding_licence_text_and_names_the_model_with_it() {
    let tiers =
        world_engine::parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let manifest = model_delivery::parse_asset_manifest(
        include_str!("../../../data/ai/model-assets.json"),
        &tiers,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path());
    // Every tier of every backend uses the embedding model, so every tier fetches its notice.
    for backend in &tiers.backends {
        for tier in &backend.tiers {
            let plan = plan_delivery(
                &manifest,
                tier,
                &backend.id,
                &folder,
                &dir.path().join("c.json"),
            );
            assert!(
                paths(&plan).contains(&"models/LICENSE-Qwen3-Embedding-0.6B.txt".to_string()),
                "{}/{} does not fetch the embedding licence text",
                backend.id,
                tier.id
            );
            let embedding = plan
                .components
                .iter()
                .find(|c| c.name == "Qwen3-Embedding-0.6B-Q5_K_M.gguf")
                .expect("the offer names the embedding model");
            assert_eq!(embedding.licences, ["Apache-2.0"]);
        }
    }
}

#[test]
fn the_plan_names_each_model_and_the_engine_with_its_licence() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path());
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    let lines: Vec<(String, Vec<String>)> = plan
        .components
        .iter()
        .map(|c| (c.name.clone(), c.licences.clone()))
        .collect();
    assert_eq!(
        lines,
        [
            (
                "llama.cpp engine (vulkan)".to_string(),
                vec!["MIT".to_string()]
            ),
            ("gen-small.gguf".to_string(), vec!["Apache-2.0".to_string()]),
            ("embed.gguf".to_string(), vec!["Apache-2.0".to_string()]),
        ]
    );
}

#[test]
fn an_altered_licence_text_makes_the_tier_damaged_too() {
    let f = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    let folder = folder_with(&f, dir.path(), &["engine"]);
    std::fs::write(folder.model_path("LICENSE-gen-small.txt"), b"edited text").unwrap();
    let tiers = f.tiers();
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &dir.path().join("c.json"),
    );
    assert_eq!(paths(&plan), ["models/LICENSE-gen-small.txt"]);
}

#[test]
fn a_plan_fetches_models_only_when_it_has_a_file_that_is_not_a_licence_text() {
    // The download uses this to decide whether AI must be checked again (ticket 34, finding 1).
    let f = Fixture::new();
    let tiers = f.tiers();
    let tier = &tiers.backend("vulkan").unwrap().tiers[0];

    let licence_only = tempfile::tempdir().unwrap();
    let folder = folder_with(&f, licence_only.path(), &["engine"]);
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        tier,
        "vulkan",
        &folder,
        &licence_only.path().join("c.json"),
    );
    assert!(plan.licences_only);
    assert!(
        !plan.fetches_models(),
        "a licence text alone fetches no model"
    );

    let missing_model = tempfile::tempdir().unwrap();
    let folder = folder_with(&f, missing_model.path(), &["engine"]);
    std::fs::remove_file(folder.model_path("gen-small.gguf")).unwrap();
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        tier,
        "vulkan",
        &folder,
        &missing_model.path().join("c.json"),
    );
    assert!(plan.fetches_models());

    let installed = tempfile::tempdir().unwrap();
    let folder = folder_with(&f, installed.path(), &["model", "engine"]);
    let plan = plan_delivery(
        &f.manifest_with_notices(""),
        tier,
        "vulkan",
        &folder,
        &installed.path().join("c.json"),
    );
    assert!(plan.is_empty());
    assert!(!plan.fetches_models());
}
