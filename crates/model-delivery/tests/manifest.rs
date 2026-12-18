//! The asset manifest built into the app: it agrees with the tier file, records a permitted licence for
//! every model (ADR 0013), and splits files under the 2 GiB release limit (ADR 0011).
mod support;

use model_delivery::{
    parse_asset_manifest, validate_asset_manifest, AssetFile, ManifestError, MAX_PART_BYTES,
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
    for tier in &tiers.backend("vulkan").unwrap().tiers {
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
    for bad in ["models/../x.gguf", "../x", "other/x", "models/", "C:/x"] {
        let mut manifest = f.manifest("");
        manifest.files[0].path = bad.into();
        assert_eq!(
            rule(validate_asset_manifest(&manifest, &f.tiers())),
            "path",
            "{bad}"
        );
    }
}

#[test]
fn an_engine_file_must_name_a_backend_the_tier_file_lists() {
    let f = Fixture::new();
    let mut manifest = f.manifest("");
    manifest.files[0].backend = Some("cuda".into());
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "backend"
    );
    manifest.files[0].backend = None;
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "backend"
    );
}

#[test]
fn a_model_file_must_not_name_a_backend() {
    let f = Fixture::new();
    let mut manifest = f.manifest("");
    manifest.files[1].backend = Some("vulkan".into());
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "backend"
    );
}

#[test]
fn every_backend_in_the_tier_file_needs_its_own_llama_server() {
    let f = Fixture::new();
    let mut tiers = f.tiers();
    let mut cuda = tiers.backends[0].clone();
    cuda.id = "cuda".into();
    tiers.backends.push(cuda);
    assert_eq!(
        rule(validate_asset_manifest(&f.manifest(""), &tiers)),
        "engine"
    );
}

#[test]
fn a_second_backend_with_its_own_engine_files_validates() {
    let f = Fixture::new();
    let mut tiers = f.tiers();
    let mut cuda = tiers.backends[0].clone();
    cuda.id = "cuda".into();
    tiers.backends.push(cuda);
    let mut manifest = f.manifest("");
    let mut engine = manifest.files[0].clone();
    engine.path = "bin/cuda/llama-server.exe".into();
    engine.backend = Some("cuda".into());
    engine.parts[0].name = "cuda-server.bin".into();
    manifest.files.push(engine);
    validate_asset_manifest(&manifest, &tiers).expect("both backends are deliverable");
}

#[test]
fn the_shipped_manifest_pins_the_cuda_engine_and_its_runtime_under_nvidias_exception() {
    let tiers = parse_model_tiers(TIER_FILE).unwrap();
    let manifest = parse_asset_manifest(MANIFEST_FILE, &tiers).unwrap();
    let cuda: Vec<&AssetFile> = manifest
        .files
        .iter()
        .filter(|f| f.backend.as_deref() == Some("cuda"))
        .collect();
    for name in [
        "llama-server.exe",
        "ggml-cuda.dll",
        "cudart64_13.dll",
        "cublas64_13.dll",
        "cublasLt64_13.dll",
        "LICENSE-NVIDIA-CUDA-EULA.txt",
        "LICENSE-NVIDIA-ATTACHMENT-B.txt",
    ] {
        assert!(
            cuda.iter().any(|f| f.path == format!("bin/cuda/{name}")),
            "{name} is not pinned for CUDA"
        );
    }
    // Ticket 20: nothing for the CUDA 12.4 build remains (its runtime names all end in _12).
    assert!(
        !cuda
            .iter()
            .any(|f| f.path.contains("_12.dll") || f.path.contains("-12.4")),
        "a CUDA 12 file is still pinned"
    );
    // The driver library always comes from the user's driver (ADR 0013), and so does NVML (ticket 25).
    assert!(!cuda
        .iter()
        .any(|f| f.path.to_ascii_lowercase().contains("nvcuda")));
    assert!(!cuda
        .iter()
        .any(|f| f.path.to_ascii_lowercase().contains("nvml")));
    for f in cuda.iter().filter(|f| {
        f.path.contains("cudart") || f.path.contains("cublas") || f.path.contains("LICENSE-NVIDIA")
    }) {
        assert_eq!(f.licence, "NVIDIA CUDA EULA", "{}", f.path);
    }
}

#[test]
fn nvidias_driver_library_is_refused_in_the_cuda_engine() {
    let f = Fixture::new();
    let mut tiers = f.tiers();
    let mut cuda = tiers.backends[0].clone();
    cuda.id = "cuda".into();
    tiers.backends.push(cuda);
    let mut manifest = f.manifest("");
    let mut server = manifest.files[0].clone();
    server.path = "bin/cuda/llama-server.exe".into();
    server.backend = Some("cuda".into());
    server.parts[0].name = "cuda-server.bin".into();
    manifest.files.push(server.clone());
    let mut driver = server;
    driver.path = "bin/cuda/nvcuda.dll".into();
    driver.parts[0].name = "cuda-nvcuda.dll".into();
    manifest.files.push(driver);
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &tiers)),
        "cuda-runtime"
    );
}

/// NVML ships with the user's NVIDIA driver, as nvcuda.dll does (ticket 25, ADR 0013), so it is refused in the
/// CUDA engine and in every other engine folder too.
#[test]
fn nvidias_management_library_is_refused_in_the_cuda_engine() {
    let f = Fixture::new();
    let mut tiers = f.tiers();
    let mut cuda = tiers.backends[0].clone();
    cuda.id = "cuda".into();
    tiers.backends.push(cuda);
    let mut manifest = f.manifest("");
    let mut server = manifest.files[0].clone();
    server.path = "bin/cuda/llama-server.exe".into();
    server.backend = Some("cuda".into());
    server.parts[0].name = "cuda-server.bin".into();
    manifest.files.push(server.clone());
    let mut nvml = server;
    nvml.path = "bin/cuda/nvml.dll".into();
    nvml.parts[0].name = "cuda-nvml.dll".into();
    manifest.files.push(nvml);
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &tiers)),
        "cuda-runtime"
    );
}

#[test]
fn nvidias_management_library_is_refused_in_the_vulkan_engine_too() {
    let f = Fixture::new();
    let tiers = f.tiers();
    let mut manifest = f.manifest("");
    let mut nvml = manifest.files[0].clone();
    nvml.path = "bin/nvml.dll".into();
    nvml.backend = Some("vulkan".into());
    nvml.parts[0].name = "vulkan-nvml.dll".into();
    manifest.files.push(nvml);
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &tiers)),
        "cuda-runtime"
    );
}

/// The release pins the Apache-2.0 licence text beside each Qwen generation model (ADR 0013). The embedding
/// model has its own test below.
#[test]
fn each_generation_model_has_its_licence_text_pinned_beside_it() {
    let tiers = parse_model_tiers(TIER_FILE).unwrap();
    let manifest = parse_asset_manifest(MANIFEST_FILE, &tiers).unwrap();
    for id in ["qwen3.5-2b-q4_k_m", "qwen3.5-4b-q4_k_m"] {
        let notices: Vec<&AssetFile> = manifest
            .files
            .iter()
            .filter(|f| f.model.as_deref() == Some(id) && f.path.starts_with("models/LICENSE"))
            .collect();
        assert_eq!(notices.len(), 1, "{id} has no licence text pinned");
        assert_eq!(notices[0].licence, "Apache-2.0", "{id}");
    }
}

/// The embedding model's licence text is the standard Apache-2.0 text from the Apache Software Foundation,
/// because its publisher states Apache-2.0 only as a metadata tag (ticket 23). It sits beside the model like
/// the generation models' texts.
#[test]
fn the_embedding_model_has_its_licence_text_pinned_beside_it() {
    let tiers = parse_model_tiers(TIER_FILE).unwrap();
    let manifest = parse_asset_manifest(MANIFEST_FILE, &tiers).unwrap();
    let id = "qwen3-embedding-0.6b-q5_k_m";
    let notices: Vec<&AssetFile> = manifest
        .files
        .iter()
        .filter(|f| f.model.as_deref() == Some(id) && f.path.starts_with("models/LICENSE"))
        .collect();
    assert_eq!(notices.len(), 1, "{id} has no licence text pinned");
    assert_eq!(notices[0].licence, "Apache-2.0", "{id}");
    assert_eq!(notices[0].path, "models/LICENSE-Qwen3-Embedding-0.6B.txt");
    assert_eq!(notices[0].size_bytes, 11358);
    assert_eq!(
        notices[0].sha256,
        "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"
    );
    assert!(notices[0]
        .provenance
        .as_deref()
        .is_some_and(|p| p.contains("metadata tag")));
    assert_eq!(
        notices[0].source.as_deref(),
        Some("https://www.apache.org/licenses/LICENSE-2.0.txt")
    );
}

#[test]
fn a_model_licence_text_must_record_the_models_licence() {
    let f = Fixture::new();
    let mut manifest = f.manifest_with_notices("");
    let notice = manifest
        .files
        .iter_mut()
        .find(|f| f.path == "models/LICENSE-gen-small.txt")
        .unwrap();
    notice.licence = "MIT".into();
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "licence"
    );
}

#[test]
fn a_licence_text_does_not_stand_in_for_the_model_it_covers() {
    let f = Fixture::new();
    let mut manifest = f.manifest_with_notices("");
    manifest
        .files
        .retain(|file| file.path != "models/gen-small.gguf");
    assert_eq!(
        rule(validate_asset_manifest(&manifest, &f.tiers())),
        "tier-model"
    );
}

/// Each licence text records the upstream repository and revision it was copied from, so a reviewer can check
/// the bytes against the source (ADR 0013).
#[test]
fn each_shipped_licence_text_records_its_upstream_source() {
    let tiers = parse_model_tiers(TIER_FILE).unwrap();
    let manifest = parse_asset_manifest(MANIFEST_FILE, &tiers).unwrap();
    let texts: Vec<&AssetFile> = manifest
        .files
        .iter()
        .filter(|f| f.is_notice() && f.model.is_some())
        .collect();
    assert!(
        texts.len() >= 3,
        "the Qwen and embedding licence texts are pinned"
    );
    for text in texts {
        let source = text.source.as_deref().unwrap_or_default();
        // The embedding model's publisher ships no licence text, so its text comes from the Apache Software
        // Foundation and records why (ticket 23).
        if text.model.as_deref() == Some("qwen3-embedding-0.6b-q5_k_m") {
            assert_eq!(source, "https://www.apache.org/licenses/LICENSE-2.0.txt");
            assert!(text.provenance.is_some(), "{} has no provenance", text.path);
            continue;
        }
        assert!(
            source.starts_with("https://huggingface.co/Qwen/") && source.ends_with("/LICENSE"),
            "{} has no upstream source: {source:?}",
            text.path
        );
        assert!(
            source.contains("/blob/"),
            "{source} is not pinned to a revision"
        );
    }
}
