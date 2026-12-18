//! What a delivery fetches: the chosen tier only, never a file already installed with the right checksum,
//! and the engine only when the folder has none.
mod support;

use inference::ModelFolder;
use model_delivery::plan_delivery;
use support::{server_exe, Fixture};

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
