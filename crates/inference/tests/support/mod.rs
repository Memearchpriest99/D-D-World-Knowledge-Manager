//! Shared helpers for the inference tests: the real tier file, synthetic GPUs and a supervisor over the fake.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;

pub mod engine;

use inference::{Ai, FakeBackend, Gpu};
use world_engine::{parse_model_tiers, ModelTiers};

pub const MIB: u64 = 1024 * 1024;
pub const GIB: u64 = 1024 * MIB;

pub fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../../data/ai/model-tiers.json")).expect("tier file")
}

/// A GPU with a measured free amount, in MiB.
pub fn gpu(index: u32, name: &str, total_mib: u64, free_mib: u64, integrated: bool) -> Gpu {
    FakeBackend::gpu(index, name, total_mib * MIB, free_mib * MIB, integrated)
}

pub fn rtx(free_mib: u64) -> Gpu {
    gpu(
        1,
        "NVIDIA GeForce RTX 5060 Laptop GPU",
        7899,
        free_mib,
        false,
    )
}

pub fn intel(free_mib: u64) -> Gpu {
    gpu(0, "Intel(R) Arc(TM) 140T GPU", 8988, free_mib, true)
}

pub struct Rig {
    pub dir: tempfile::TempDir,
    pub fake: Arc<FakeBackend>,
}

impl Rig {
    pub fn new(devices: Vec<Gpu>) -> Rig {
        Rig {
            dir: tempfile::tempdir().unwrap(),
            fake: Arc::new(FakeBackend::new(devices)),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.dir.path().join("ai-settings.json")
    }

    /// A supervisor as the app makes one at launch. A second call is the next launch on the same machine.
    pub fn ai(&self) -> Ai {
        Ai::new(self.fake.clone(), tiers(), self.settings_file())
    }
}
