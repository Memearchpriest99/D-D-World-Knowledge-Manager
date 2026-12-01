//! The real backend: llama.cpp's `llama-server` with the Vulkan backend, run as two supervised child
//! processes (one per model) on 127.0.0.1 (ADR 0022). A crash in either ends only that process; the app and
//! the open World carry on.

mod http;
mod process;

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use diagnostics::{vulkan_devices, GpuDevice};
use serde_json::{json, Value};
use world_engine::Model;

use crate::backend::{
    Backend, BackendError, Cancel, GenerateRequest, Gpu, LoadPlan, Loaded, LoadedModel, Reply,
};
use crate::models::{file_sha256, ModelFolder};
use process::Server;

/// How long a model may take to become ready.
const READY_LIMIT: Duration = Duration::from_secs(180);
/// How long to wait for the next streamed token, or for an embedding.
const REPLY_TIMEOUT: Duration = Duration::from_secs(120);

/// The load parameters the tier footprints were measured with (data/ai/model-tiers.json
/// `measuredWith`). The compute buffer depends on the batch sizes, so the app must load with these for
/// the budget to hold; a test pins them to the data file.
pub fn generation_args(model: &str, context: u32) -> Vec<String> {
    let mut args = common_args(model, context);
    args.extend(
        ["-b", "512", "-ub", "256", "--reasoning", "off"]
            .iter()
            .map(|s| s.to_string()),
    );
    args
}

/// See `generation_args`.
pub fn embedding_args(model: &str, context: u32) -> Vec<String> {
    let mut args = common_args(model, context);
    args.extend(
        [
            "--embeddings",
            "--pooling",
            "last",
            "-b",
            "2048",
            "-ub",
            "512",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    args
}

fn common_args(model: &str, context: u32) -> Vec<String> {
    [
        "-m",
        model,
        "-c",
        &context.to_string(),
        "-np",
        "1",
        "--fit",
        "off",
        "-ngl",
        "99",
        "--device",
        "Vulkan0",
        "--no-webui",
        "--log-colors",
        "off",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// A Vulkan device as the picker and budget see it: its largest device-local heap.
pub fn gpu_from_device(device: &GpuDevice) -> Option<Gpu> {
    if device.device_type == "cpu" {
        return None;
    }
    let heap = device
        .heaps
        .iter()
        .filter(|h| h.device_local)
        .max_by_key(|h| h.size_bytes)?;
    let free = device.free_device_local_bytes();
    Some(Gpu {
        key: format!(
            "{:04x}:{:04x}:{}",
            device.vendor_id, device.device_id, device.name
        ),
        index: device.index,
        name: device.name.clone(),
        integrated: device.integrated,
        device_local_bytes: heap.size_bytes,
        free_bytes: free.unwrap_or(heap.size_bytes),
        free_measured: free.is_some(),
    })
}

fn free_now(index: u32) -> Option<u64> {
    vulkan_devices()
        .iter()
        .find(|d| d.index == index)
        .and_then(gpu_from_device)
        .filter(|g| g.free_measured)
        .map(|g| g.free_bytes)
}

struct Running {
    generation: Server,
    embedding: Server,
}

pub struct SidecarBackend {
    folder: ModelFolder,
    checksum_cache: PathBuf,
    running: Mutex<Option<Running>>,
}

impl SidecarBackend {
    /// `checksum_cache` remembers verified model checksums between launches.
    pub fn new(folder: ModelFolder, checksum_cache: PathBuf) -> SidecarBackend {
        SidecarBackend {
            folder,
            checksum_cache,
            running: Mutex::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The model file, present and matching its checksum.
    fn checked_model(&self, model: &Model) -> Result<(PathBuf, String), BackendError> {
        let path = self.folder.model_path(&model.file);
        if !path.is_file() {
            return Err(BackendError::ModelMissing {
                file: model.file.clone(),
            });
        }
        let sha =
            file_sha256(&path, &self.checksum_cache).map_err(|e| BackendError::LoadFailed {
                detail: format!("could not read {}: {}", model.file, e.kind()),
            })?;
        if !sha.eq_ignore_ascii_case(&model.sha256) {
            return Err(BackendError::ChecksumMismatch {
                file: model.file.clone(),
            });
        }
        Ok((path, sha))
    }

    /// The port of a running server, or why there is none. A server that has died is reported as a crash
    /// and everything is unloaded.
    fn port(&self, role: &str) -> Result<u16, BackendError> {
        let mut running = self.lock();
        if let Some(exit) = crashed(&mut running) {
            return Err(BackendError::Crashed { exit });
        }
        let r = running.as_ref().ok_or(BackendError::NotLoaded)?;
        Ok(if role == "embedding" {
            r.embedding.port
        } else {
            r.generation.port
        })
    }

    /// An I/O failure talking to a server: a crash when the process has gone, else a protocol error.
    fn failed(&self, detail: String) -> BackendError {
        match crashed(&mut self.lock()) {
            Some(exit) => BackendError::Crashed { exit },
            None => BackendError::Protocol { detail },
        }
    }
}

/// The exit code of a server that has died, unloading everything; None while both run or none is loaded.
fn crashed(running: &mut Option<Running>) -> Option<Option<i32>> {
    let r = running.as_mut()?;
    let exit = r.generation.exited().or_else(|| r.embedding.exited())?;
    *running = None;
    Some(exit)
}

fn load_one(
    role: &'static str,
    exe: &std::path::Path,
    args: Vec<String>,
    plan: &LoadPlan,
    model: &Model,
    path: &std::path::Path,
    sha: String,
) -> Result<(Server, LoadedModel), BackendError> {
    let started = Instant::now();
    let mut server = Server::spawn(role, exe, &args, plan.gpu.index)?;
    server.wait_ready(READY_LIMIT)?;
    Ok((
        server,
        LoadedModel {
            role: role.to_string(),
            path: path.to_string_lossy().into_owned(),
            size_bytes: model.size_bytes,
            sha256: sha,
            load_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        },
    ))
}

impl Backend for SidecarBackend {
    fn devices(&self) -> Vec<Gpu> {
        vulkan_devices()
            .iter()
            .filter_map(gpu_from_device)
            .collect()
    }

    fn load(&self, plan: &LoadPlan) -> Result<Loaded, BackendError> {
        self.unload();
        let exe = self
            .folder
            .llama_server()
            .ok_or(BackendError::EngineMissing)?;
        let (gen_path, gen_sha) = self.checked_model(&plan.generation)?;
        let (emb_path, emb_sha) = self.checked_model(&plan.embedding)?;
        let before = free_now(plan.gpu.index);
        let embedding_context = plan.embedding.context_length;
        let (embedding, emb_model) = load_one(
            "embedding",
            &exe,
            embedding_args(&emb_path.to_string_lossy(), embedding_context),
            plan,
            &plan.embedding,
            &emb_path,
            emb_sha,
        )?;
        let (generation, gen_model) = load_one(
            "generation",
            &exe,
            generation_args(&gen_path.to_string_lossy(), plan.tier.context_length),
            plan,
            &plan.generation,
            &gen_path,
            gen_sha,
        )?;
        // The budget extension's free figure already counts other processes' use, so what the sidecar took
        // is the drop in free memory across the load.
        let after = free_now(plan.gpu.index);
        let used = before.zip(after).map(|(b, a)| b.saturating_sub(a));
        *self.lock() = Some(Running {
            generation,
            embedding,
        });
        Ok(Loaded {
            device_bytes_used: used,
            models: vec![gen_model, emb_model],
        })
    }

    fn unload(&self) {
        let running = self.lock().take();
        drop(running);
    }

    fn embed(&self, text: &str) -> Result<Vec<f32>, BackendError> {
        let port = self.port("embedding")?;
        let body = json!({ "input": text }).to_string();
        let (status, bytes) = http::request(
            port,
            "POST",
            "/v1/embeddings",
            Some(body.as_bytes()),
            REPLY_TIMEOUT,
        )
        .map_err(|e| self.failed(format!("embedding request: {}", e.kind())))?;
        if status != 200 {
            return Err(BackendError::Protocol {
                detail: format!("embedding status {status}"),
            });
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| BackendError::Protocol {
            detail: "embedding reply is not JSON".into(),
        })?;
        value["data"][0]["embedding"]
            .as_array()
            .map(|v| {
                v.iter()
                    .filter_map(|x| x.as_f64())
                    .map(|x| x as f32)
                    .collect()
            })
            .ok_or_else(|| BackendError::Protocol {
                detail: "embedding reply has no vector".into(),
            })
    }

    fn generate(
        &self,
        request: &GenerateRequest,
        on_token: &mut dyn FnMut(&str),
        cancel: &Cancel,
    ) -> Result<Reply, BackendError> {
        let port = self.port("generation")?;
        let mut body = json!({
            "messages": request.messages,
            "max_tokens": request.max_tokens,
            "stream": true,
            // Constrained output is deterministic; conversation gets a little variety.
            "temperature": if request.json_schema.is_some() { 0.0 } else { 0.6 },
            "chat_template_kwargs": { "enable_thinking": false },
        });
        if let Some(schema) = &request.json_schema {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": { "name": request.kind, "schema": schema },
            });
        }
        let started = Instant::now();
        let mut reply = Reply::default();
        let mut counted: Option<u32> = None;
        let mut error: Option<String> = None;
        let mut on_line = |line: &str| {
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                return;
            };
            if data == "[DONE]" {
                return;
            }
            let Ok(event) = serde_json::from_str::<Value>(data) else {
                return;
            };
            if event.get("error").is_some() {
                error = Some("the engine reported an error".into());
                return;
            }
            if let Some(piece) = event["choices"][0]["delta"]["content"].as_str() {
                if !piece.is_empty() {
                    if reply.first_token.is_none() {
                        reply.first_token = Some(started.elapsed());
                    }
                    on_token(piece);
                    reply.text.push_str(piece);
                    reply.tokens += 1;
                }
            }
            if let Some(n) = event["timings"]["predicted_n"].as_u64() {
                counted = u32::try_from(n).ok();
            }
        };
        let (status, end) = http::stream_lines(
            port,
            "/v1/chat/completions",
            body.to_string().as_bytes(),
            REPLY_TIMEOUT,
            cancel,
            &mut on_line,
        )
        .map_err(|e| self.failed(format!("generation request: {}", e.kind())))?;
        if status != 200 {
            return Err(BackendError::Protocol {
                detail: format!("generation status {status}"),
            });
        }
        if let Some(detail) = error {
            return Err(BackendError::Protocol { detail });
        }
        reply.cancelled = matches!(end, http::StreamEnd::Cancelled);
        if let Some(n) = counted {
            reply.tokens = n;
        }
        reply.total = started.elapsed();
        Ok(reply)
    }
}

impl Drop for SidecarBackend {
    fn drop(&mut self) {
        self.unload();
    }
}
