//! Where the models and the inference engine live on disk, and checking a model file against its sha256.
//!
//! Development builds read a local folder (DM_WORLD_AI_DIR, for example the folder ticket 02 filled); the
//! installer (ticket 08) fills `<data folder>/ai` with the same layout and only adds "download if
//! missing". Layout: `models/<file>.gguf` and `bin/llama-server.exe` (or `bin/<release folder>/llama-server.exe`).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The folder that holds the models and the inference engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFolder {
    root: PathBuf,
}

/// The environment variable that points the app at a local model folder.
pub const MODEL_FOLDER_ENV: &str = "DM_WORLD_AI_DIR";

#[cfg(windows)]
const SERVER_EXE: &str = "llama-server.exe";
#[cfg(not(windows))]
const SERVER_EXE: &str = "llama-server";

impl ModelFolder {
    pub fn new(root: impl Into<PathBuf>) -> ModelFolder {
        ModelFolder { root: root.into() }
    }

    /// DM_WORLD_AI_DIR when set and not empty, else `<data folder>/ai`.
    pub fn resolve(data_dir: &Path, override_dir: Option<std::ffi::OsString>) -> ModelFolder {
        match override_dir {
            Some(dir) if !dir.is_empty() => ModelFolder::new(dir),
            _ => ModelFolder::new(data_dir.join("ai")),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where a model file is (or would be).
    pub fn model_path(&self, file: &str) -> PathBuf {
        self.root.join("models").join(file)
    }

    /// The engine a backend runs: Vulkan's is `bin/llama-server.exe` (or a release folder under `bin`), and
    /// CUDA's is `bin/cuda/llama-server.exe` (ticket 09). Each backend has its own files, so the two never
    /// stand in for each other.
    pub fn llama_server_for(&self, backend: &str) -> Option<PathBuf> {
        if backend == "vulkan" {
            return self.llama_server();
        }
        let exe = self.root.join("bin").join(backend).join(SERVER_EXE);
        exe.is_file().then_some(exe)
    }

    /// The Vulkan engine: `bin/llama-server.exe`, or the first `bin/<folder>/llama-server.exe` by name, never
    /// the CUDA engine's folder.
    pub fn llama_server(&self) -> Option<PathBuf> {
        let bin = self.root.join("bin");
        let direct = bin.join(SERVER_EXE);
        if direct.is_file() {
            return Some(direct);
        }
        let mut folders: Vec<PathBuf> = fs::read_dir(&bin)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .filter(|p| p.file_name().is_none_or(|name| name != "cuda"))
            .collect();
        folders.sort();
        folders
            .into_iter()
            .map(|f| f.join(SERVER_EXE))
            .find(|p| p.is_file())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Checked {
    size_bytes: u64,
    modified_ms: u128,
    sha256: String,
}

fn stamp(path: &Path) -> io::Result<(u64, u128)> {
    let meta = fs::metadata(path)?;
    let modified = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    Ok((meta.len(), modified))
}

/// The file's sha256 (lowercase hex). Hashing a multi-gigabyte model takes seconds, so the result is
/// remembered in `cache_file` against the file's size and modification time and reused until either
/// changes.
pub fn file_sha256(path: &Path, cache_file: &Path) -> io::Result<String> {
    let (size, modified) = stamp(path)?;
    let key = path.to_string_lossy().into_owned();
    let mut cache: BTreeMap<String, Checked> = fs::read_to_string(cache_file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if let Some(hit) = cache.get(&key) {
        if hit.size_bytes == size && hit.modified_ms == modified {
            return Ok(hit.sha256.clone());
        }
    }
    let mut hasher = Sha256::new();
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    cache.insert(
        key,
        Checked {
            size_bytes: size,
            modified_ms: modified,
            sha256: digest.clone(),
        },
    );
    if let Some(dir) = cache_file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(
        cache_file,
        serde_json::to_string_pretty(&cache).unwrap_or_default(),
    );
    Ok(digest)
}
