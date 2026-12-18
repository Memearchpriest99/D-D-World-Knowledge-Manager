//! The model folder (dev builds read a local folder; the installer fills the same layout), checksums, and
//! the sidecar's load parameters.
mod support;

use std::ffi::OsString;
use std::fs;

use inference::{embedding_args, file_sha256, generation_args, ModelFolder};

#[test]
fn the_folder_is_the_override_when_set_else_ai_in_the_data_folder() {
    let data = std::path::Path::new("C:/data");
    assert_eq!(
        ModelFolder::resolve(data, Some(OsString::from("D:/dm-world-ai"))).root(),
        std::path::Path::new("D:/dm-world-ai")
    );
    assert_eq!(ModelFolder::resolve(data, None).root(), data.join("ai"));
    assert_eq!(
        ModelFolder::resolve(data, Some(OsString::new())).root(),
        data.join("ai")
    );
}

#[test]
fn the_engine_is_found_in_bin_or_in_a_release_folder_under_it() {
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path());
    assert_eq!(folder.llama_server(), None);
    let release = dir.path().join("bin").join("llama-b12900-win-vulkan-x64");
    fs::create_dir_all(&release).unwrap();
    fs::write(release.join("llama-server.exe"), b"").unwrap();
    assert_eq!(
        folder.llama_server(),
        Some(release.join("llama-server.exe"))
    );
    fs::write(dir.path().join("bin").join("llama-server.exe"), b"").unwrap();
    assert_eq!(
        folder.llama_server(),
        Some(dir.path().join("bin").join("llama-server.exe"))
    );
    assert_eq!(
        folder.model_path("a.gguf"),
        dir.path().join("models").join("a.gguf")
    );
}

#[test]
fn a_checksum_is_computed_once_and_recomputed_when_the_file_changes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("m.gguf");
    let cache = dir.path().join("checksums.json");
    fs::write(&file, b"abc").unwrap();
    let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(file_sha256(&file, &cache).unwrap(), abc);
    assert!(fs::read_to_string(&cache).unwrap().contains(abc));
    assert_eq!(file_sha256(&file, &cache).unwrap(), abc);
    fs::write(&file, b"abcd").unwrap();
    assert_ne!(file_sha256(&file, &cache).unwrap(), abc);
}

#[test]
fn the_sidecar_loads_with_the_parameters_the_footprints_were_measured_with() {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let measured = &data["backends"][0]["measuredWith"];
    let value_after = |args: &[String], flag: &str| -> String {
        let i = args
            .iter()
            .position(|a| a == flag)
            .unwrap_or_else(|| panic!("{flag} missing"));
        args[i + 1].clone()
    };
    let generation = generation_args("gen.gguf", 4096, "Vulkan0");
    assert_eq!(value_after(&generation, "--device"), "Vulkan0");
    let g = &measured["generationLoad"];
    assert_eq!(value_after(&generation, "-b"), g["batchSize"].to_string());
    assert_eq!(value_after(&generation, "-ub"), g["ubatchSize"].to_string());
    assert_eq!(
        value_after(&generation, "-np"),
        g["parallelSlots"].to_string()
    );
    assert_eq!(value_after(&generation, "--fit"), "off");
    assert_eq!(value_after(&generation, "-c"), "4096");
    assert_eq!(value_after(&generation, "-ngl"), "99");

    let embedding = embedding_args("emb.gguf", 512, "Vulkan0");
    let e = &measured["embeddingLoad"];
    assert_eq!(value_after(&embedding, "-b"), e["batchSize"].to_string());
    assert_eq!(value_after(&embedding, "-ub"), e["ubatchSize"].to_string());
    assert_eq!(
        value_after(&embedding, "-np"),
        e["parallelSlots"].to_string()
    );
    assert_eq!(
        value_after(&embedding, "--pooling"),
        e["pooling"].as_str().unwrap()
    );
    assert!(embedding.contains(&"--embeddings".to_string()));
    assert_eq!(data["backends"][0]["id"], "vulkan");
    assert_eq!(data["backends"][0]["serverDevice"], "Vulkan0");
}

#[test]
fn a_backend_without_a_gpu_probe_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let data: world_engine::ModelTiers =
        world_engine::parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    // `cuda` has a probe now (ticket 08), so the example is an id no probe exists for.
    let mut spec = data.backend("vulkan").unwrap().clone();
    spec.id = "metal".into();
    let refused = inference::SidecarBackend::new(
        ModelFolder::new(dir.path()),
        dir.path().join("checksums.json"),
        &spec,
    );
    assert!(refused.is_err(), "a backend with no probe must not start");
}

#[test]
fn a_cuda_engine_lives_in_bin_cuda_and_never_stands_in_for_vulkan() {
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path());
    let cuda = dir.path().join("bin").join("cuda");
    fs::create_dir_all(&cuda).unwrap();
    fs::write(cuda.join("llama-server.exe"), b"").unwrap();
    assert_eq!(
        folder.llama_server_for("cuda"),
        Some(cuda.join("llama-server.exe"))
    );
    // The Vulkan engine is never read from bin/cuda, and the CUDA engine is never read for Vulkan.
    assert_eq!(folder.llama_server(), None);
    assert_eq!(folder.llama_server_for("vulkan"), None);
}
