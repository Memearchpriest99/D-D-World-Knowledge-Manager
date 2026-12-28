//! The fake llama-server (ticket 30) as a test sees it: installed as a backend's engine with a config, the
//! device memory its running servers report, and an NVML that reads that memory.

use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use inference::{DeviceMemory, Nvml};

/// The fake engine as this test build made it (`fake-llama-server`, a binary of the inference package).
pub fn fake_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_fake-llama-server"))
}

/// Installs the fake as the engine of one backend folder (`bin` for Vulkan, `bin/cuda` for CUDA), with this
/// config (see fake_llama_server.rs for the directives).
pub fn install(engine_dir: &Path, config: &str) {
    fs::create_dir_all(engine_dir).unwrap();
    fs::copy(fake_binary(), engine_dir.join("llama-server.exe")).unwrap();
    fs::write(engine_dir.join("fake-engine.conf"), config).unwrap();
}

/// How many times the fake in this folder has been started.
pub fn starts(engine_dir: &Path) -> usize {
    fs::read_to_string(engine_dir.join("starts.log")).map_or(0, |text| text.lines().count())
}

/// How long ago the fake in this folder last started, by its own record of the start.
pub fn since_start(engine_dir: &Path) -> Duration {
    let started = fs::metadata(engine_dir.join("starts.log")).and_then(|m| m.modified());
    started.unwrap().elapsed().unwrap_or_default()
}

/// The body of every chat request the fake in this folder has answered, in order.
pub fn chat_bodies(engine_dir: &Path) -> Vec<serde_json::Value> {
    fs::read_to_string(engine_dir.join("chats.log"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The ports and reported bytes of the fake servers in this folder that still answer on their port. A server
/// that was stopped stops answering, so its report no longer counts.
pub fn running(engine_dir: &Path) -> Vec<(u16, u64)> {
    let Ok(entries) = fs::read_dir(engine_dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let port: u16 = name
                .strip_prefix("engine-")?
                .strip_suffix(".mem")?
                .parse()
                .ok()?;
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            TcpStream::connect_timeout(&addr, Duration::from_millis(200)).ok()?;
            let bytes = fs::read_to_string(e.path()).ok()?.trim().parse().ok()?;
            Some((port, bytes))
        })
        .collect()
}

/// NVML as a test gives it: the GPU's total, less what other programs hold (`base_used`), less what the fake
/// servers still running in `engine_dir` report.
pub struct EngineNvml {
    pub engine_dir: PathBuf,
    pub uuid: String,
    pub total: u64,
    pub base_used: u64,
}

impl Nvml for EngineNvml {
    fn memory(&self, uuid: &str) -> Option<DeviceMemory> {
        if uuid != self.uuid {
            return None;
        }
        let engines: u64 = running(&self.engine_dir).iter().map(|(_, b)| b).sum();
        let used = self.base_used + engines;
        Some(DeviceMemory {
            total: self.total,
            free: self.total.saturating_sub(used),
            used,
        })
    }
}
