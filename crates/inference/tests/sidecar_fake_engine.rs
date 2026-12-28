//! The real sidecar, end to end, against the fake llama-server (ticket 30): an over-budget load is refused and a
//! smaller tier loads, a crash at load is counted under the backend that crashed, a load that never answers
//! times out, and a CUDA engine that fails at load hands the GPU to Vulkan. No GPU is needed. The tier file's
//! footprints are the real ones; each model's checksum is that of a small file the test writes under the
//! model's name, so the sidecar's own checksum check runs. CUDA's driver is a fake and its memory comes from an
//! NVML that reads what the running fake servers report. Vulkan lists the one GPU the test gives it.
mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use inference::{
    file_sha256, Ai, AiState, Backend, BackendError, Cancel, CudaDevice, FakeBackend,
    FakeCudaDriver, GenerateRequest, Gpu, LoadPlan, Message, ModelFolder, Notice, SidecarBackend,
    Unavailable, Unusable,
};
use support::engine;
use support::MIB;
use tempfile::TempDir;
use world_engine::ModelTiers;

const NVIDIA: u32 = 0x10DE;
const RTX_LUID: &str = "0x00000000_0x00013676";
const RTX_UUID: &str = "GPU-7c0e0b7e-6c1d-4a3e-9b4f-2d5a8e1f0c11";
const RTX_TOTAL_MIB: u64 = 7899;
/// What other programs hold on the GPU, so the free memory at the start is 7199 MiB and the budget is half of it.
const OTHER_PROGRAMS_MIB: u64 = 700;
const LARGE_GENERATION: &str = "Qwen_Qwen3.5-4B-Q4_K_M.gguf";
const SMALL_GENERATION: &str = "Qwen_Qwen3.5-2B-Q4_K_M.gguf";

/// One machine for a test: a model folder whose models match the tier file, with the RTX 5060 in it.
struct Machine {
    root: TempDir,
    tiers: ModelTiers,
}

impl Machine {
    fn new() -> Machine {
        let root = TempDir::new().unwrap();
        let mut tiers = support::tiers();
        let models = root.path().join("models");
        fs::create_dir_all(&models).unwrap();
        for model in tiers.models.iter_mut() {
            let path = models.join(&model.file);
            fs::write(&path, format!("fake model {}", model.file)).unwrap();
            model.sha256 = file_sha256(&path, &root.path().join("scratch.json")).unwrap();
        }
        let machine = Machine { root, tiers };
        fs::write(machine.settings(), r#"{"benchmark": "off"}"#).unwrap();
        machine
    }

    fn folder(&self) -> ModelFolder {
        ModelFolder::new(self.root.path())
    }

    fn cache(&self) -> PathBuf {
        self.root.path().join("checksums.json")
    }

    fn settings(&self) -> PathBuf {
        self.root.path().join("ai-settings.json")
    }

    /// The engine folder of a backend: `bin` for Vulkan, `bin/cuda` for CUDA (ticket 09).
    fn engine_dir(&self, backend: &str) -> PathBuf {
        if backend == "vulkan" {
            self.root.path().join("bin")
        } else {
            self.root.path().join("bin").join(backend)
        }
    }

    fn rtx(&self) -> Gpu {
        let mut gpu = FakeBackend::gpu(
            0,
            "NVIDIA GeForce RTX 5060 Laptop GPU",
            RTX_TOTAL_MIB * MIB,
            (RTX_TOTAL_MIB - OTHER_PROGRAMS_MIB) * MIB,
            false,
        );
        gpu.vendor_id = NVIDIA;
        gpu.luid = Some(RTX_LUID.to_string());
        gpu.driver_version = "581.42".to_string();
        gpu
    }

    /// The CUDA sidecar: the real one over a fake driver (CUDA 13.5, the tier file's build) and an NVML that
    /// reads the fake servers' memory.
    fn cuda(&self) -> Arc<dyn Backend> {
        let spec = self.tiers.backend("cuda").unwrap().clone();
        let driver = FakeCudaDriver::new(
            Some("13.5"),
            vec![CudaDevice {
                ordinal: 0,
                name: "NVIDIA GeForce RTX 5060 Laptop GPU".into(),
                luid: Some(RTX_LUID.into()),
                uuid: Some(RTX_UUID.into()),
            }],
        );
        let nvml = engine::EngineNvml {
            engine_dir: self.engine_dir("cuda"),
            uuid: RTX_UUID.into(),
            total: RTX_TOTAL_MIB * MIB,
            base_used: OTHER_PROGRAMS_MIB * MIB,
        };
        Arc::new(
            SidecarBackend::with_cuda_memory(
                self.folder(),
                self.cache(),
                &spec,
                Box::new(driver),
                Some(Box::new(nvml)),
            )
            .unwrap(),
        )
    }

    /// The Vulkan sidecar over the one GPU this machine has.
    fn vulkan(&self) -> Arc<dyn Backend> {
        let spec = self.tiers.backend("vulkan").unwrap().clone();
        Arc::new(SidecarBackend::with_listed_gpus(
            self.folder(),
            self.cache(),
            &spec,
            vec![self.rtx()],
        ))
    }

    /// A supervisor over these backends, in the order given, on this machine's settings file.
    fn ai(&self, backends: Vec<Arc<dyn Backend>>) -> Ai {
        Ai::with_backends(backends, self.tiers.clone(), self.settings())
    }

    /// The load plan of a tier on the RTX, for a backend called directly.
    fn plan(&self, backend: &str, tier_id: &str) -> LoadPlan {
        let spec = self.tiers.backend(backend).unwrap();
        let tier = spec.tiers.iter().find(|t| t.id == tier_id).unwrap().clone();
        let model = |id: &str| {
            self.tiers
                .models
                .iter()
                .find(|m| m.id == id)
                .unwrap()
                .clone()
        };
        LoadPlan {
            gpu: self.rtx(),
            device_index: 0,
            generation: model(&tier.generation),
            embedding: model(&tier.embedding),
            tier,
            budget_bytes: 3599 * MIB,
        }
    }
}

/// The load attempts the settings file records, by `backend/gpu` key.
fn load_attempts(settings: &Path) -> std::collections::BTreeMap<String, u64> {
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(settings).unwrap()).unwrap();
    value["loadAttempts"]
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(key, n)| (key.clone(), n.as_u64().unwrap()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn an_over_budget_load_is_refused_and_the_smaller_tier_loads() {
    let machine = Machine::new();
    // The large tier's generation model uses 3900 MiB, more than the 3599 MiB budget; the small one uses 1500.
    engine::install(
        &machine.engine_dir("cuda"),
        &format!("memory {LARGE_GENERATION} 3900\nmemory {SMALL_GENERATION} 1500\n"),
    );
    engine::install(&machine.engine_dir("vulkan"), "");
    let ai = machine.ai(vec![machine.cuda(), machine.vulkan()]);

    let status = ai.start();

    assert_eq!(status.state, AiState::Ready, "{status:?}");
    assert_eq!(status.backend.as_deref(), Some("cuda"), "{status:?}");
    assert_eq!(
        status.tier.as_ref().map(|t| t.id.as_str()),
        Some("small"),
        "{status:?}"
    );
    assert!(
        matches!(status.notices.as_slice(), [Notice::SmallerTier { .. }]),
        "the panel names the smaller tier: {:?}",
        status.notices
    );
}

#[test]
fn a_crash_at_load_is_counted_under_the_backend_that_crashed() {
    // CUDA crashes while loading and Vulkan takes the GPU. CUDA's count is its own; Vulkan's load succeeded.
    let machine = Machine::new();
    engine::install(&machine.engine_dir("cuda"), "crash_after_ms 300\n");
    engine::install(&machine.engine_dir("vulkan"), "");
    let ai = machine.ai(vec![machine.cuda(), machine.vulkan()]);
    let status = ai.start();
    assert_eq!(status.backend.as_deref(), Some("vulkan"), "{status:?}");
    let gpu_key = machine.rtx().key;
    let attempts = load_attempts(&machine.settings());
    assert_eq!(
        attempts.get(&format!("cuda/{gpu_key}")),
        Some(&1),
        "the crash is counted for CUDA: {attempts:?}"
    );
    assert_eq!(
        attempts.get(&format!("vulkan/{gpu_key}")),
        None,
        "Vulkan's successful load clears its own count: {attempts:?}"
    );
    assert!(
        !ai.picker()[0].failed,
        "CUDA's crash does not mark the GPU failed"
    );

    // Vulkan alone crashes at load on every start: its count goes up per start until the GPU is marked failed.
    let alone = Machine::new();
    engine::install(&alone.engine_dir("vulkan"), "crash_after_ms 300\n");
    let ai = alone.ai(vec![alone.vulkan()]);
    let first = ai.start();
    assert!(
        matches!(first.unavailable, Some(Unavailable::LoadCrashed { .. })),
        "{first:?}"
    );
    assert_eq!(
        load_attempts(&alone.settings()).get(&format!("vulkan/{gpu_key}")),
        Some(&1)
    );
    let second = ai.recheck();
    assert!(
        matches!(second.unavailable, Some(Unavailable::DeviceFailed { .. })),
        "{second:?}"
    );
}

#[test]
fn a_load_that_never_answers_times_out_and_its_engine_is_stopped() {
    let machine = Machine::new();
    engine::install(&machine.engine_dir("vulkan"), "hang\n");
    let backend = SidecarBackend::with_listed_gpus(
        machine.folder(),
        machine.cache(),
        machine.tiers.backend("vulkan").unwrap(),
        vec![machine.rtx()],
    )
    .with_ready_limit(Duration::from_secs(1));
    let plan = machine.plan("vulkan", "large");

    let started = Instant::now();
    let result = backend.load(&plan, &Cancel::new());

    assert!(
        matches!(&result, Err(BackendError::LoadFailed { detail }) if detail.contains("did not become ready")),
        "{result:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "the load gave up after its limit, took {:?}",
        started.elapsed()
    );
    assert_eq!(backend.embed("x"), Err(BackendError::NotLoaded));
    assert!(
        engine::running(&machine.engine_dir("vulkan")).is_empty(),
        "the engine that never answered is stopped"
    );
}

#[test]
fn a_cuda_engine_that_fails_at_load_falls_back_to_the_vulkan_sidecar() {
    let machine = Machine::new();
    engine::install(&machine.engine_dir("cuda"), "crash_after_ms 300\n");
    engine::install(&machine.engine_dir("vulkan"), "");
    let ai = machine.ai(vec![machine.cuda(), machine.vulkan()]);

    let status = ai.start();

    assert_eq!(status.state, AiState::Ready, "{status:?}");
    assert_eq!(status.backend.as_deref(), Some("vulkan"), "{status:?}");
    assert_eq!(status.tier.as_ref().map(|t| t.id.as_str()), Some("large"));
    let cuda = status.backends.iter().find(|b| b.id == "cuda").unwrap();
    assert!(
        matches!(&cuda.unusable, Some(Unusable::LoadFailed { detail }) if detail.contains("stopped")),
        "the panel says why CUDA was skipped: {:?}",
        cuda.unusable
    );
}

#[test]
fn the_fake_reports_a_taken_port_as_llama_server_does() {
    // Ticket 11: the sidecar picks a port by binding port 0 and releasing it, so another socket can take it
    // before the engine binds it. llama-server b12900 then exits with code 1 and prints that it couldn't bind.
    // Here the port is held first, so the race is forced.
    let machine = Machine::new();
    let dir = machine.engine_dir("vulkan");
    engine::install(&dir, "");
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();

    let output = std::process::Command::new(dir.join("llama-server.exe"))
        .args(["-m", "model.gguf", "--port", &port.to_string()])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!(
            "couldn't bind HTTP server socket, hostname: 127.0.0.1, port: {port}"
        )),
        "{stderr}"
    );
}

/// Loads the large tier on Vulkan from an engine with this config, and counts the engine starts it took.
fn load_counting_starts(config: &str) -> (Result<(), BackendError>, usize) {
    let machine = Machine::new();
    let dir = machine.engine_dir("vulkan");
    engine::install(&dir, config);
    let backend = machine.vulkan();
    let plan = machine.plan("vulkan", "large");
    let result = backend.load(&plan, &Cancel::new()).map(|_| ());
    (result, engine::starts(&dir))
}

#[test]
fn an_engine_that_finds_its_port_taken_is_started_again_up_to_three_times() {
    // Ticket 11. The embedding engine loses its port three times and gets one on the fourth start; the
    // generation engine is the fifth start.
    let (result, starts) = load_counting_starts("port_taken 3\n");
    assert_eq!(result, Ok(()));
    assert_eq!(starts, 5);
}

#[test]
fn an_engine_whose_port_is_always_taken_is_reported_after_three_retries() {
    let (result, starts) = load_counting_starts("port_taken 100\n");
    assert!(
        matches!(&result, Err(BackendError::Crashed { exit: Some(1), output }) if output.contains("couldn't bind")),
        "{result:?}"
    );
    assert_eq!(starts, 4);
}

#[test]
fn an_engine_that_fails_for_another_reason_is_not_started_again() {
    let (result, starts) = load_counting_starts("crash_after_ms 300\n");
    assert!(
        matches!(&result, Err(BackendError::Crashed { exit: Some(3), .. })),
        "{result:?}"
    );
    assert_eq!(starts, 1);
}

#[test]
fn a_crash_during_a_health_probe_does_not_wait_for_the_probe() {
    // The first probe goes out before the engine has its port, and Windows keeps such a connect waiting for its
    // whole 2 s limit. The engine dies 0.3 s after its start, so the crash must be seen while that probe waits.
    // Measured from the engine's own start: how long Windows takes to start a process varies with the load.
    let machine = Machine::new();
    let engine_dir = machine.engine_dir("vulkan");
    engine::install(&engine_dir, "crash_after_ms 300\n");
    let ai = machine.ai(vec![machine.vulkan()]);

    let status = ai.start();
    let took = engine::since_start(&engine_dir);

    assert!(
        matches!(status.unavailable, Some(Unavailable::LoadCrashed { .. })),
        "{status:?}"
    );
    assert!(
        took < Duration::from_millis(1500),
        "the crash was reported {took:?} after the engine started; it must not wait for the probe"
    );
}

#[test]
fn a_crash_at_load_is_reported_promptly_when_a_helper_holds_the_output_open() {
    // The engine starts a helper that inherits its output pipes and outlives it, then exits at load. The pipes
    // never reach end of file, so the crash must not wait for them: it is reported well within a couple of seconds,
    // and the backend is not blocked meanwhile (ticket 12). The start runs on its own thread so that a hang
    // fails the test instead of stalling it.
    let machine = Machine::new();
    engine::install(
        &machine.engine_dir("vulkan"),
        "crash_after_ms 300\ncrash_holds_output\n",
    );
    let ai = machine.ai(vec![machine.vulkan()]);
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let started = Instant::now();
        let status = ai.start();
        let _ = sent.send((status, started.elapsed()));
    });
    let (status, took) = received
        .recv_timeout(Duration::from_secs(10))
        .expect("the start did not return: the crash waited for the helper's output");
    assert!(
        matches!(status.unavailable, Some(Unavailable::LoadCrashed { .. })),
        "{status:?}"
    );
    // The engine dies 0.3 s after it starts and the helper adds READER_WAIT (1 s). The rest is Windows starting
    // the process, which took up to 2 s with this file's tests running side by side.
    assert!(
        took < Duration::from_secs(5),
        "the crash took {took:?}; it must not wait for the helper"
    );
}

#[test]
fn a_crash_at_load_carries_the_engine_output_in_its_error() {
    // Ticket 11: the failure says what the engine printed, so the next flake explains itself.
    let machine = Machine::new();
    engine::install(&machine.engine_dir("vulkan"), "crash_after_ms 300\n");
    let backend = SidecarBackend::with_listed_gpus(
        machine.folder(),
        machine.cache(),
        machine.tiers.backend("vulkan").unwrap(),
        vec![machine.rtx()],
    );
    let plan = machine.plan("vulkan", "large");

    let result = backend.load(&plan, &Cancel::new());

    let text = format!("{result:?}");
    assert!(
        text.contains("crashing at load"),
        "the engine's output is in the error: {text}"
    );
}

#[test]
fn a_timed_run_whose_embedding_never_answers_stops_promptly_when_cancelled() {
    // Ticket 34, finding 2: a benchmark step waits no longer than a request needs. The embedding never answers, so
    // without a cancel check this waits for the 120 s reply limit.
    let machine = Machine::new();
    engine::install(&machine.engine_dir("vulkan"), "embed_hang\n");
    let vulkan = machine.vulkan();
    let plan = machine.plan("vulkan", "small");
    vulkan
        .load(&plan, &Cancel::new())
        .expect("the models load; only the embeddings hang");

    let run = Cancel::new();
    let stopper = run.clone();
    let asker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        stopper.cancel();
    });
    let started = Instant::now();
    let result = vulkan.time_run(&run);
    asker.join().unwrap();

    assert_eq!(result, Err(BackendError::Cancelled));
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "a cancelled run stops at once, not after the reply limit: {:?}",
        started.elapsed()
    );
    vulkan.unload();
}

#[test]
fn a_timed_run_whose_reply_never_comes_stops_promptly_when_cancelled() {
    // Ticket 34, finding 2: the generation half of a timed step is stopped by a request as promptly as the embedding.
    let machine = Machine::new();
    engine::install(&machine.engine_dir("vulkan"), "chat_hang\n");
    let vulkan = machine.vulkan();
    let plan = machine.plan("vulkan", "small");
    vulkan
        .load(&plan, &Cancel::new())
        .expect("the models load; only the chat reply hangs");

    let run = Cancel::new();
    let stopper = run.clone();
    let asker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        stopper.cancel();
    });
    let started = Instant::now();
    let result = vulkan.time_run(&run);
    asker.join().unwrap();

    assert_eq!(result, Err(BackendError::Cancelled));
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "a cancelled reply stops at once, not after the reply limit: {:?}",
        started.elapsed()
    );
    vulkan.unload();
}

#[test]
fn preparing_a_plan_checks_its_model_files_before_a_load_needs_them() {
    // Ticket 34, finding 2: a cold checksum is the one blocking part of a load that nothing can cancel, so the
    // benchmark does it before its timed steps, through `prepare`.
    let machine = Machine::new();
    engine::install(&machine.engine_dir("vulkan"), "");
    let vulkan = machine.vulkan();
    let plan = machine.plan("vulkan", "small");
    assert!(!machine.cache().exists(), "nothing is checked yet");

    vulkan.prepare(&plan);

    let cache = fs::read_to_string(machine.cache()).expect("the checksums are cached");
    assert!(cache.contains(&plan.generation.file), "{cache}");
    assert!(cache.contains(&plan.embedding.file), "{cache}");
}

/// The chat body the engine receives when the real sidecar is given this request.
fn sent_body(request: &GenerateRequest) -> serde_json::Value {
    let machine = Machine::new();
    let dir = machine.engine_dir("vulkan");
    engine::install(&dir, "");
    let vulkan = machine.vulkan();
    vulkan
        .load(&machine.plan("vulkan", "small"), &Cancel::new())
        .unwrap();
    vulkan
        .generate(request, &mut |_| {}, &Cancel::new())
        .unwrap();
    vulkan.unload();
    let mut bodies = engine::chat_bodies(&dir);
    assert_eq!(bodies.len(), 1, "one request, one body: {bodies:?}");
    bodies.remove(0)
}

fn plain_request(temperature: Option<f64>) -> GenerateRequest {
    GenerateRequest {
        temperature,
        ..GenerateRequest::chat("chat", vec![Message::user("Who rules Khazan?")], 64)
    }
}

fn constrained_request(temperature: Option<f64>) -> GenerateRequest {
    GenerateRequest {
        kind: "proposal.predicate".into(),
        json_schema: Some(serde_json::json!({ "type": "object" })),
        ..plain_request(temperature)
    }
}

#[test]
fn a_temperature_on_a_plain_request_reaches_the_engine() {
    assert_eq!(sent_body(&plain_request(Some(0.3)))["temperature"], 0.3);
}

#[test]
fn a_temperature_of_zero_on_a_plain_request_reaches_the_engine() {
    // Zero is a value of its own, not "unset": the benchmark's sweep starts at 0.
    assert_eq!(sent_body(&plain_request(Some(0.0)))["temperature"], 0.0);
}

#[test]
fn a_temperature_on_a_constrained_request_reaches_the_engine() {
    let body = sent_body(&constrained_request(Some(0.3)));
    assert_eq!(body["temperature"], 0.3);
    assert_eq!(
        body["response_format"]["type"], "json_schema",
        "the reply is still constrained: {body}"
    );
}

#[test]
fn a_plain_request_without_a_temperature_sends_the_body_it_always_did() {
    assert_eq!(
        sent_body(&plain_request(None)),
        serde_json::json!({
            "messages": [{ "role": "user", "content": "Who rules Khazan?" }],
            "max_tokens": 64,
            "stream": true,
            "temperature": 0.6,
            "chat_template_kwargs": { "enable_thinking": false },
        })
    );
}

#[test]
fn a_constrained_request_without_a_temperature_sends_the_body_it_always_did() {
    assert_eq!(
        sent_body(&constrained_request(None)),
        serde_json::json!({
            "messages": [{ "role": "user", "content": "Who rules Khazan?" }],
            "max_tokens": 64,
            "stream": true,
            "temperature": 0.0,
            "chat_template_kwargs": { "enable_thinking": false },
            "response_format": {
                "type": "json_schema",
                "json_schema": {
                    "name": "proposal.predicate",
                    "schema": { "type": "object" },
                },
            },
        })
    );
}
