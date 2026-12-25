//! The real backend: llama.cpp's `llama-server`, run as two supervised child processes (one per model) on
//! 127.0.0.1 (ADR 0022). Which backend it is (Vulkan today) and how it is started, and the GPU probe that
//! reads its free memory, come from the tier file and `probe` (ticket 07). A crash in either ends only that
//! process; the app and the open World carry on.

mod cuda;
mod http;
mod probe;
mod process;
mod vulkan;

pub use cuda::{
    CudaDevice, CudaDriver, CudaProbe, CudaVersion, DeviceMemory, FakeCudaDriver, FakeNvml, Nvml,
};

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use world_engine::{BackendTiers, Model};

use crate::backend::{
    Backend, BackendError, Cancel, GenerateRequest, Gpu, LoadPlan, Loaded, LoadedModel,
    MemorySource, Placement, Reply, Unusable,
};
use crate::models::{file_sha256, ModelFolder};
use probe::{probe_for, GpuProbe};
use process::{Launch, Server};

pub use vulkan::gpu_from_device;

/// How long a model may take to become ready.
const READY_LIMIT: Duration = Duration::from_secs(180);
/// How long to wait for the next streamed token, or for an embedding.
const REPLY_TIMEOUT: Duration = Duration::from_secs(120);

/// How often an engine that could not get its port is started again, on a new one.
const PORT_RETRIES: u32 = 3;
/// What llama-server (b12900) prints, before it loads the model, when it cannot bind its port; it then exits
/// with code 1.
const BIND_FAILURE: &str = "couldn't bind HTTP server socket";

/// The load parameters the tier footprints were measured with (data/ai/model-tiers.json
/// `measuredWith`). The compute buffer depends on the batch sizes, so the app must load with these for
/// the budget to hold; a test pins them to the data file. `device` is the backend's server device argument.
pub fn generation_args(model: &str, context: u32, device: &str) -> Vec<String> {
    let mut args = common_args(model, context, device);
    args.extend(["-b", "512", "-ub", "256"].iter().map(|s| s.to_string()));
    match think_budget() {
        None => args.extend(["--reasoning", "off"].iter().map(|s| s.to_string())),
        Some(budget) => args.extend(
            [
                "--reasoning",
                "on",
                "--reasoning-format",
                "deepseek",
                "--reasoning-budget",
                &budget.to_string(),
            ]
            .iter()
            .map(|s| s.to_string()),
        ),
    }
    args
}

/// The reasoning budget of an experiment, in tokens: the environment variable `DM_AI_THINK_BUDGET`. Unset in the app,
/// where reasoning stays off, so nothing changes; an experiment (the benchmark's `DM_AI_THINK_BUDGET=256`) turns it
/// on with that budget. Read at launch (`generation_args`) and per request (`generate`).
pub fn think_budget() -> Option<u32> {
    std::env::var("DM_AI_THINK_BUDGET")
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// See `generation_args`.
pub fn embedding_args(model: &str, context: u32, device: &str) -> Vec<String> {
    let mut args = common_args(model, context, device);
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

fn common_args(model: &str, context: u32, device: &str) -> Vec<String> {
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
        device,
        "--no-webui",
        "--log-colors",
        "off",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

struct Running {
    generation: Server,
    embedding: Server,
}

pub struct SidecarBackend {
    folder: ModelFolder,
    checksum_cache: PathBuf,
    running: Mutex<Option<Running>>,
    /// How this backend's server is started and named in the log.
    launch: Launch,
    /// This backend's GPU inventory and free-memory reading.
    probe: Box<dyn GpuProbe>,
    /// How long a server may take to become ready. READY_LIMIT in the app; tests shorten it.
    ready_limit: Duration,
}

impl SidecarBackend {
    /// The sidecar for one backend's tier-file entry. `checksum_cache` remembers verified model checksums
    /// between launches. Fails when no probe is built for the backend's id.
    pub fn new(
        folder: ModelFolder,
        checksum_cache: PathBuf,
        spec: &BackendTiers,
    ) -> Result<SidecarBackend, String> {
        let probe = probe_for(spec)
            .ok_or_else(|| format!("no GPU probe is built for the {} backend", spec.id))?;
        Ok(SidecarBackend::with_probe(
            folder,
            checksum_cache,
            spec,
            probe,
        ))
    }

    /// The CUDA sidecar over a driver library (ticket 08). The app uses the real `nvcuda.dll` driver; tests
    /// pass a `FakeCudaDriver`. The required CUDA version is the tier file's `cudaVersion` (ticket 09).
    pub fn with_cuda_driver(
        folder: ModelFolder,
        checksum_cache: PathBuf,
        spec: &BackendTiers,
        driver: Box<dyn CudaDriver>,
    ) -> Result<SidecarBackend, String> {
        let required = spec
            .cuda_version
            .as_deref()
            .and_then(CudaVersion::parse)
            .ok_or_else(|| "the cuda backend names no CUDA version".to_string())?;
        let probe = Box::new(cuda::CudaProbe::new(driver, required));
        Ok(SidecarBackend::with_probe(
            folder,
            checksum_cache,
            spec,
            probe,
        ))
    }

    /// The CUDA sidecar over a driver library and NVML (ticket 25). `nvml` is None where NVML is not available.
    pub fn with_cuda_memory(
        folder: ModelFolder,
        checksum_cache: PathBuf,
        spec: &BackendTiers,
        driver: Box<dyn CudaDriver>,
        nvml: Option<Box<dyn Nvml>>,
    ) -> Result<SidecarBackend, String> {
        let required = spec
            .cuda_version
            .as_deref()
            .and_then(CudaVersion::parse)
            .ok_or_else(|| "the cuda backend names no CUDA version".to_string())?;
        let probe = Box::new(cuda::CudaProbe::with_nvml(driver, required, nvml));
        Ok(SidecarBackend::with_probe(
            folder,
            checksum_cache,
            spec,
            probe,
        ))
    }

    /// A Vulkan sidecar that lists these GPUs instead of Vulkan's own devices (ticket 30). The GPU and its
    /// free memory are then the same on every machine, so the end-to-end tests can run anywhere.
    pub fn with_listed_gpus(
        folder: ModelFolder,
        checksum_cache: PathBuf,
        spec: &BackendTiers,
        gpus: Vec<Gpu>,
    ) -> SidecarBackend {
        SidecarBackend::with_probe(
            folder,
            checksum_cache,
            spec,
            Box::new(vulkan::ListedGpus(gpus)),
        )
    }

    /// The same sidecar, with a shorter limit for a server to become ready (ticket 30). The app keeps READY_LIMIT.
    pub fn with_ready_limit(mut self, limit: Duration) -> SidecarBackend {
        self.ready_limit = limit;
        self
    }

    fn with_probe(
        folder: ModelFolder,
        checksum_cache: PathBuf,
        spec: &BackendTiers,
        probe: Box<dyn GpuProbe>,
    ) -> SidecarBackend {
        SidecarBackend {
            folder,
            checksum_cache,
            running: Mutex::new(None),
            launch: Launch {
                backend: spec.id.clone(),
                server_device: spec.server_device.clone(),
                visible_env: spec.visible_devices_env.clone(),
            },
            probe,
            ready_limit: READY_LIMIT,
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
        if let Some(dead) = take_dead(&mut running) {
            // The lock is released before the crash is read, since reading it waits on the engine's output.
            drop(running);
            return Err(crash_error(dead));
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
        match take_dead(&mut self.lock()) {
            Some(dead) => crash_error(dead),
            None => BackendError::Protocol { detail },
        }
    }
}

/// Under the lock and without waiting: takes the running servers out when one of them has died, so that they
/// are unloaded. None while both run or none is loaded.
fn take_dead(running: &mut Option<Running>) -> Option<Running> {
    let r = running.as_mut()?;
    if r.generation.exited().is_some() || r.embedding.exited().is_some() {
        running.take()
    } else {
        None
    }
}

/// The crash error for servers taken out by `take_dead`. Runs without the backend lock: it waits, at most
/// READER_WAIT, for the dead server's output. Dropping the servers stops the other one.
fn crash_error(mut dead: Running) -> BackendError {
    let (exit, output) = match dead.generation.exited() {
        Some(exit) => {
            dead.generation.settle();
            (exit, dead.generation.output())
        }
        None => {
            dead.embedding.settle();
            (dead.embedding.exited().flatten(), dead.embedding.output())
        }
    };
    BackendError::Crashed { exit, output }
}

impl SidecarBackend {
    /// One embedding, stopping with `Cancelled` when `cancel` fires (ticket 34). Nothing waits longer than the
    /// reply limit, and a request or the benchmark's limit ends the wait at once.
    fn embed_within(&self, text: &str, cancel: &Cancel) -> Result<Vec<f32>, BackendError> {
        let port = self.port("embedding")?;
        let body = json!({ "input": text }).to_string();
        let reply = http::request_cancellable(
            port,
            "POST",
            "/v1/embeddings",
            Some(body.as_bytes()),
            REPLY_TIMEOUT,
            cancel,
        )
        .map_err(|e| self.failed(format!("embedding request: {}", e.kind())))?;
        let Some((status, bytes)) = reply else {
            return Err(BackendError::Cancelled);
        };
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
}

impl SidecarBackend {
    /// Starts one model's server on the plan's GPU and waits until it answers, or until `cancel` fires. The port
    /// is picked before the engine binds it, so another program can take it in between: an engine that exits
    /// saying it could not bind is started again, at most PORT_RETRIES times. Any other exit is a crash.
    #[allow(clippy::too_many_arguments)]
    fn load_one(
        &self,
        role: &'static str,
        exe: &std::path::Path,
        args: Vec<String>,
        plan: &LoadPlan,
        model: &Model,
        checked: (&std::path::Path, String),
        cancel: &Cancel,
    ) -> Result<(Server, LoadedModel), BackendError> {
        let (path, sha) = checked;
        let started = Instant::now();
        let mut retries = 0;
        let server = loop {
            let mut server = Server::spawn(role, exe, &args, &self.launch, plan.device_index)?;
            match server.wait_ready(self.ready_limit, cancel) {
                Ok(()) => break server,
                Err(BackendError::Crashed { output, .. })
                    if retries < PORT_RETRIES && output.contains(BIND_FAILURE) =>
                {
                    retries += 1;
                }
                Err(e) => return Err(e),
            }
        };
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
}

impl Backend for SidecarBackend {
    fn id(&self) -> &str {
        &self.launch.backend
    }

    fn devices(&self) -> Vec<Gpu> {
        self.probe.devices()
    }

    fn usable(&self, gpu: &Gpu) -> Result<Placement, Unusable> {
        self.probe.usable(gpu)
    }

    fn memory_source(&self, gpu: &Gpu) -> Option<MemorySource> {
        self.probe.memory_source(gpu)
    }

    fn memory_use(&self, gpu: &Gpu) -> Option<crate::backend::MemoryUse> {
        self.probe.memory_use(gpu)
    }

    fn load(&self, plan: &LoadPlan, cancel: &Cancel) -> Result<Loaded, BackendError> {
        self.unload();
        let exe = self
            .folder
            .llama_server_for(&self.launch.backend)
            .ok_or(BackendError::EngineMissing)?;
        let (gen_path, gen_sha) = self.checked_model(&plan.generation)?;
        let (emb_path, emb_sha) = self.checked_model(&plan.embedding)?;
        let before = self.probe.free_now(plan.device_index);
        let device = self.launch.server_device.as_str();
        let embedding_context = plan.embedding.context_length;
        let (embedding, emb_model) = self.load_one(
            "embedding",
            &exe,
            embedding_args(&emb_path.to_string_lossy(), embedding_context, device),
            plan,
            &plan.embedding,
            (&emb_path, emb_sha),
            cancel,
        )?;
        let (generation, gen_model) = self.load_one(
            "generation",
            &exe,
            generation_args(
                &gen_path.to_string_lossy(),
                plan.tier.context_length,
                device,
            ),
            plan,
            &plan.generation,
            (&gen_path, gen_sha),
            cancel,
        )?;
        // The budget extension's free figure already counts other processes' use, so what the sidecar took
        // is the drop in free memory across the load.
        let after = self.probe.free_now(plan.device_index);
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

    fn prepare(&self, plan: &LoadPlan) {
        // A missing or altered file is reported by the load itself; this only fills the checksum cache.
        let _ = self.checked_model(&plan.generation);
        let _ = self.checked_model(&plan.embedding);
    }

    fn installed(&self, plan: &LoadPlan) -> bool {
        self.folder.llama_server_for(&self.launch.backend).is_some()
            && self.folder.model_path(&plan.generation.file).is_file()
            && self.folder.model_path(&plan.embedding.file).is_file()
    }

    fn embed(&self, text: &str) -> Result<Vec<f32>, BackendError> {
        self.embed_within(text, &Cancel::new())
    }

    fn embed_cancellable(&self, text: &str, cancel: &Cancel) -> Result<Vec<f32>, BackendError> {
        self.embed_within(text, cancel)
    }

    fn generate(
        &self,
        request: &GenerateRequest,
        on_token: &mut dyn FnMut(&str),
        cancel: &Cancel,
    ) -> Result<Reply, BackendError> {
        let port = self.port("generation")?;
        let think = think_budget();
        let mut body = json!({
            // The thinking budget is spent before the reply, so the reply keeps its own tokens.
            "messages": request.messages,
            "max_tokens": request.max_tokens + think.unwrap_or(0),
            "stream": true,
            // Constrained output is deterministic; conversation gets a little variety.
            "temperature": request.temperature.unwrap_or(if request.json_schema.is_some() { 0.0 } else { 0.6 }),
            "chat_template_kwargs": { "enable_thinking": think.is_some() },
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
        // A stream cancelled before its status line came has no status; it is a cancelled reply, not a failure.
        let cancelled = matches!(end, http::StreamEnd::Cancelled);
        if !cancelled && status != 200 {
            return Err(BackendError::Protocol {
                detail: format!("generation status {status}"),
            });
        }
        if let Some(detail) = error {
            return Err(BackendError::Protocol { detail });
        }
        reply.cancelled = cancelled;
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
