//! The sidecar backend without a GPU: what a load reports when the engine or a model is missing, when a
//! checksum does not match, and when the process dies while loading. A real-model run is opt-in
//! (DM_AI_REAL=1, see real_sidecar.rs).
mod support;

use std::fs;
use std::path::Path;

use inference::{
    file_sha256, Backend, BackendError, Cancel, FakeBackend, LoadPlan, ModelFolder, SidecarBackend,
};
use support::tiers;
use world_engine::Model;

struct Folder {
    dir: tempfile::TempDir,
}

impl Folder {
    fn new() -> Folder {
        Folder {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn root(&self) -> &Path {
        self.dir.path()
    }
    fn backend(&self) -> SidecarBackend {
        SidecarBackend::new(
            ModelFolder::new(self.root()),
            self.root().join("checksums.json"),
            tiers().backend("vulkan").unwrap(),
        )
        .unwrap()
    }
    fn add_engine(&self, from: &Path) {
        let bin = self.root().join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::copy(from, bin.join("llama-server.exe")).unwrap();
    }
    /// Writes a small model file and returns the model entry with its real checksum.
    fn add_model(&self, mut model: Model, bytes: &[u8]) -> Model {
        let models = self.root().join("models");
        fs::create_dir_all(&models).unwrap();
        let path = models.join(&model.file);
        fs::write(&path, bytes).unwrap();
        model.sha256 = file_sha256(&path, &self.root().join("scratch.json")).unwrap();
        model
    }
}

fn plan() -> LoadPlan {
    let t = tiers();
    let tier = t.backend("vulkan").unwrap().tiers[0].clone();
    let model = |id: &str| t.models.iter().find(|m| m.id == id).unwrap().clone();
    LoadPlan {
        gpu: FakeBackend::gpu(0, "Test GPU", 8 << 30, 7 << 30, false),
        device_index: 0,
        generation: model(&tier.generation),
        embedding: model(&tier.embedding),
        tier,
        budget_bytes: 3 << 30,
    }
}

fn system_exe(name: &str) -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:/Windows".into());
    Path::new(&root).join("System32").join(name)
}

#[test]
fn without_the_engine_a_load_reports_engine_missing() {
    let folder = Folder::new();
    assert_eq!(
        folder.backend().load(&plan(), &Cancel::new()),
        Err(BackendError::EngineMissing)
    );
}

#[test]
fn without_a_model_file_a_load_names_the_file() {
    let folder = Folder::new();
    folder.add_engine(&system_exe("cmd.exe"));
    let plan = plan();
    assert_eq!(
        folder.backend().load(&plan, &Cancel::new()),
        Err(BackendError::ModelMissing {
            file: plan.generation.file.clone()
        })
    );
}

#[test]
fn a_model_that_does_not_match_its_checksum_is_refused() {
    let folder = Folder::new();
    folder.add_engine(&system_exe("cmd.exe"));
    let plan = plan();
    // The tier file's checksum is the real model's; this file is not that model.
    folder.add_model(plan.generation.clone(), b"not the model");
    assert_eq!(
        folder.backend().load(&plan, &Cancel::new()),
        Err(BackendError::ChecksumMismatch {
            file: plan.generation.file.clone()
        })
    );
}

#[test]
fn an_engine_that_dies_while_loading_is_reported_as_a_crash() {
    let folder = Folder::new();
    // cmd.exe with no input exits at once: a stand-in for a driver crash during load.
    folder.add_engine(&system_exe("cmd.exe"));
    let mut plan = plan();
    plan.generation = folder.add_model(plan.generation.clone(), b"generation");
    plan.embedding = folder.add_model(plan.embedding.clone(), b"embedding");
    let backend = folder.backend();
    assert!(matches!(
        backend.load(&plan, &Cancel::new()),
        Err(BackendError::Crashed { .. })
    ));
    assert_eq!(backend.embed("x"), Err(BackendError::NotLoaded));
}
