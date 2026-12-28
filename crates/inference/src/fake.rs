//! The fake backend: deterministic canned replies keyed by request kind, a scripted device list, and
//! scripted failures (malformed output, a crash, a slow reply, a crashing or oversized load). Engine
//! tests, the e2e build and CI use it; none of them has a GPU or a model.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::backend::{
    wait_cancellable, Backend, BackendError, Cancel, GenerateRequest, Gpu, LoadPlan, Loaded,
    LoadedModel, MemoryUse, Placement, Reply, Unusable,
};
use crate::benchmark::RunTiming;
use crate::models::ModelFolder;

/// The reply when no canned reply was set for a request's kind.
pub const DEFAULT_FAKE_REPLY: &str = "This is the fake model's reply.";
/// The text the fake puts in a free-text field of a schema-constrained reply (for example a Predicate).
pub const DEFAULT_FAKE_PROPOSAL_TEXT: &str = "fake predicate";
/// Exit code the fake reports for a crash (an access violation on Windows).
const CRASH_EXIT: i32 = -1_073_741_819;

/// What the next generation does.
#[derive(Clone, Debug, PartialEq)]
pub enum Scripted {
    /// Streams this text.
    Reply(String),
    /// Streams text that is not valid JSON.
    Malformed,
    /// The process dies mid-request.
    Crash,
    /// Streams the text one word at a time, waiting between words.
    Slow { text: String, per_token: Duration },
}

/// What the next load does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeLoad {
    /// Loads, using the tier's footprint.
    Ok,
    /// Loads, and the measurement after the load says it used this many bytes.
    UsesBytes(u64),
    /// The process dies while loading.
    Crash,
    /// The load fails without a crash.
    Fail(String),
    /// A model file is not installed.
    Missing(String),
}

struct State {
    devices: Vec<Gpu>,
    replies: HashMap<String, String>,
    script: VecDeque<Scripted>,
    loads_script: VecDeque<FakeLoad>,
    /// Every load attempt's tier id, in order.
    loads: Vec<String>,
    loaded: Option<LoadPlan>,
    calls: Vec<String>,
    requests: Vec<GenerateRequest>,
    /// The wait between words of every reply (the e2e build sets it so Cancel can be pressed).
    reply_delay: Duration,
    /// The wait before every embedding (the e2e build sets it so a backfill can be watched).
    embed_delay: Duration,
    /// GPUs this fake refuses, with the reason (ticket 08).
    unusable: HashMap<String, Unusable>,
    /// The timed runs the benchmark gets, in order (ticket 11). When none is queued a run takes the neutral
    /// timing, so an unscripted backend ties with the rule's default.
    timings: VecDeque<Result<RunTiming, BackendError>>,
    /// The wait before each timed run (ticket 11), so a limit can be tested.
    run_delay: Duration,
    /// The wait before each model load (ticket 28), so a load that outlasts the benchmark's limit can be tested.
    load_delay: Duration,
    /// Whether the engine and model files are installed (ticket 11).
    installed: bool,
    /// The memory in use by device key, as NVML would report it (ticket 31). None for a device not listed.
    memory_use: HashMap<String, MemoryUse>,
}

/// The timing a fake reports when none was scripted: 127 tokens in a second, a 100 ms first token and a
/// 200 ms embedding batch.
pub const NEUTRAL_TIMING: RunTiming = RunTiming {
    first_token_ms: 100.0,
    gen_tokens: 127,
    gen_ms: 1000.0,
    embed_batch_ms: 200.0,
};

/// The fake backend. All methods take `&self`, so a test can script it while the supervisor holds it.
pub struct FakeBackend {
    id: String,
    state: Mutex<State>,
    /// Decides whether the backend counts as installed, instead of the `installed` flag (ticket 35).
    installed_check: Option<Box<dyn Fn() -> bool + Send + Sync>>,
}

/// The fake as the e2e harness describes it in a JSON file (DM_WORLD_FAKE_AI).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FakeConfig {
    #[serde(default)]
    devices: Vec<FakeDevice>,
    #[serde(default)]
    reply: Option<String>,
    #[serde(default)]
    reply_delay_ms: u64,
    /// Loads that crash before the first one that works.
    #[serde(default)]
    load_crashes: u32,
    #[serde(default)]
    embed_delay_ms: u64,
    /// Loads that report a missing model file, as on a fresh install (after any crashes).
    #[serde(default)]
    missing_loads: u32,
    /// Canned replies by request kind (for example `proposal.session`).
    #[serde(default)]
    replies: HashMap<String, String>,
    /// A second backend id beside the primary (ticket 35). With it the primary is CUDA, which the rule prefers, and
    /// the second is installed only once its engine file is in the model folder.
    #[serde(default)]
    second_backend: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FakeDevice {
    name: String,
    total_mib: u64,
    free_mib: u64,
    #[serde(default)]
    integrated: bool,
}

const MIB: u64 = 1024 * 1024;

impl FakeBackend {
    pub fn new(devices: Vec<Gpu>) -> FakeBackend {
        FakeBackend::with_id("vulkan", devices)
    }

    /// A fake standing for the backend with this id in the tier file (for example `cuda`).
    pub fn with_id(id: &str, devices: Vec<Gpu>) -> FakeBackend {
        FakeBackend {
            id: id.to_string(),
            installed_check: None,
            state: Mutex::new(State {
                devices,
                replies: HashMap::new(),
                script: VecDeque::new(),
                loads_script: VecDeque::new(),
                loads: Vec::new(),
                loaded: None,
                calls: Vec::new(),
                requests: Vec::new(),
                reply_delay: Duration::ZERO,
                embed_delay: Duration::ZERO,
                unusable: HashMap::new(),
                timings: VecDeque::new(),
                run_delay: Duration::ZERO,
                load_delay: Duration::ZERO,
                installed: true,
                memory_use: HashMap::new(),
            }),
        }
    }

    /// Sets how this backend decides it is installed (the e2e build checks the model folder, ticket 35).
    pub fn with_installed_check(
        mut self,
        check: impl Fn() -> bool + Send + Sync + 'static,
    ) -> FakeBackend {
        self.installed_check = Some(Box::new(check));
        self
    }

    /// Builds the fakes from the e2e harness's JSON description: the primary backend, and the second one when the
    /// description names it. The second is installed when its engine is in `folder` (ticket 35).
    pub fn from_config(json: &str, folder: &ModelFolder) -> Result<Vec<FakeBackend>, String> {
        let config: FakeConfig = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let devices: Vec<Gpu> = config
            .devices
            .iter()
            .enumerate()
            .map(|(i, d)| {
                FakeBackend::gpu(
                    i as u32,
                    &d.name,
                    d.total_mib * MIB,
                    d.free_mib * MIB,
                    d.integrated,
                )
            })
            .collect();
        let primary = if config.second_backend.is_some() {
            "cuda"
        } else {
            "vulkan"
        };
        let fake = FakeBackend::with_id(primary, devices.clone());
        if let Some(reply) = config.reply {
            fake.set_reply("chat", &reply);
        }
        for (kind, reply) in &config.replies {
            fake.set_reply(kind, reply);
        }
        fake.lock().reply_delay = Duration::from_millis(config.reply_delay_ms);
        fake.set_embed_delay(Duration::from_millis(config.embed_delay_ms));
        for _ in 0..config.load_crashes {
            fake.push_load(FakeLoad::Crash);
        }
        for _ in 0..config.missing_loads {
            fake.push_load(FakeLoad::Missing("fake-model.gguf".into()));
        }
        let mut backends = vec![fake];
        if let Some(second) = config.second_backend {
            let folder = folder.clone();
            let check_id = second.clone();
            backends.push(
                FakeBackend::with_id(&second, devices)
                    .with_installed_check(move || folder.llama_server_for(&check_id).is_some()),
            );
        }
        Ok(backends)
    }

    /// A synthetic GPU whose free memory counts as measured.
    pub fn gpu(index: u32, name: &str, total_bytes: u64, free_bytes: u64, integrated: bool) -> Gpu {
        Gpu {
            key: format!("fake:{name}"),
            index,
            name: name.to_string(),
            integrated,
            device_local_bytes: total_bytes,
            vendor_id: 0,
            luid: None,
            uuid: None,
            driver_version: String::new(),
            free_bytes,
            free_measured: true,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The canned reply for a request kind.
    pub fn set_reply(&self, kind: &str, text: &str) {
        self.lock()
            .replies
            .insert(kind.to_string(), text.to_string());
    }

    /// What the next generation does; queued in order, ahead of the canned replies.
    pub fn push_reply(&self, scripted: Scripted) {
        self.lock().script.push_back(scripted);
    }

    /// What the next load does; queued in order. Loads succeed when nothing is queued.
    pub fn push_load(&self, outcome: FakeLoad) {
        self.lock().loads_script.push_back(outcome);
    }

    /// Every embedding takes this long, as a real model's would.
    pub fn set_embed_delay(&self, delay: Duration) {
        self.lock().embed_delay = delay;
    }

    /// This backend refuses the GPU with this key, for the given reason.
    pub fn set_unusable(&self, key: &str, reason: Unusable) {
        self.lock().unusable.insert(key.to_string(), reason);
    }

    /// The next timed run reports this timing, or this failure (ticket 11). Queued in order.
    pub fn push_timing(&self, result: Result<RunTiming, BackendError>) {
        self.lock().timings.push_back(result);
    }

    /// Every timed run waits this long first (ticket 11), as a real run takes time.
    pub fn set_run_delay(&self, delay: Duration) {
        self.lock().run_delay = delay;
    }

    /// Every model load waits this long first (ticket 28), and stops early when its `Cancel` fires.
    pub fn set_load_delay(&self, delay: Duration) {
        self.lock().load_delay = delay;
    }

    /// Whether the engine and model files are installed (ticket 11). Installed by default.
    pub fn set_installed(&self, installed: bool) {
        self.lock().installed = installed;
    }

    /// The memory in use on the device with this key, as NVML would report it (ticket 31).
    pub fn set_memory_use(&self, key: &str, memory: MemoryUse) {
        self.lock().memory_use.insert(key.to_string(), memory);
    }

    pub fn set_devices(&self, devices: Vec<Gpu>) {
        self.lock().devices = devices;
    }

    /// Another program took or freed memory on a device.
    pub fn set_free(&self, key: &str, free_bytes: u64) {
        for gpu in self.lock().devices.iter_mut().filter(|g| g.key == key) {
            gpu.free_bytes = free_bytes;
        }
    }

    /// The tier id of every load attempt, in order.
    pub fn loads(&self) -> Vec<String> {
        self.lock().loads.clone()
    }

    /// The tier loaded now.
    pub fn loaded(&self) -> Option<String> {
        self.lock().loaded.as_ref().map(|p| p.tier.id.clone())
    }

    /// Every embed and generate call in the order they started: `embed` or `generate:<kind>`.
    pub fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }

    /// Every generation request received, in order.
    pub fn requests(&self) -> Vec<GenerateRequest> {
        self.lock().requests.clone()
    }
}

fn loaded_models(plan: &LoadPlan) -> Vec<LoadedModel> {
    [
        ("generation", &plan.generation),
        ("embedding", &plan.embedding),
    ]
    .into_iter()
    .map(|(role, model)| LoadedModel {
        role: role.to_string(),
        path: format!("fake-models/{}", model.file),
        size_bytes: model.size_bytes,
        sha256: model.sha256.clone(),
        load_ms: 0,
    })
    .collect()
}

/// The first value a JSON schema allows, as constrained decoding would produce it: a `const` or the first
/// `enum` value, the first `anyOf`/`oneOf` branch, every property of an object, one item of an array (none
/// when `maxItems` is 0), and a fixed text for a free string. Covers the keywords the engine's schemas use.
fn sample(schema: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    if let Some(value) = schema.get("const") {
        return value.clone();
    }
    if let Some(first) = schema.get("enum").and_then(|e| e.get(0)) {
        return first.clone();
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(first) = schema.get(key).and_then(|e| e.get(0)) {
            return sample(first);
        }
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("object") => Value::Object(
            schema
                .get("properties")
                .and_then(Value::as_object)
                .map(|props| props.iter().map(|(k, v)| (k.clone(), sample(v))).collect())
                .unwrap_or_default(),
        ),
        Some("array") => {
            let none = schema.get("maxItems").and_then(Value::as_u64) == Some(0);
            match schema.get("items") {
                Some(items) if !none => Value::Array(vec![sample(items)]),
                _ => Value::Array(Vec::new()),
            }
        }
        Some("string") => Value::String(DEFAULT_FAKE_PROPOSAL_TEXT.to_string()),
        Some("integer") | Some("number") => Value::from(0),
        Some("boolean") => Value::Bool(false),
        _ => Value::Null,
    }
}

/// A deterministic stand-in for an embedding: the sum of one pseudo-random unit vector per word, made unit
/// length. Texts that share words are close and texts that share none are nearly orthogonal, so retrieval
/// ranking and weak retrieval can be tested without a model. The instruction before `Query:` (the query
/// format Qwen3-Embedding expects) is not content, so it is left out. A text with no words gets a vector
/// of its own.
fn fake_vector(text: &str, dimensions: usize) -> Vec<f32> {
    let content = text.rsplit_once("Query:").map_or(text, |(_, query)| query);
    let words: Vec<String> = content
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        return seeded_unit_vector(text, dimensions);
    }
    let mut sum = vec![0.0f32; dimensions];
    for word in &words {
        for (total, x) in sum.iter_mut().zip(seeded_unit_vector(word, dimensions)) {
            *total += x;
        }
    }
    let norm = sum
        .iter()
        .map(|x| x * x)
        .sum::<f32>()
        .sqrt()
        .max(f32::EPSILON);
    sum.iter_mut().for_each(|x| *x /= norm);
    sum
}

/// A pseudo-random unit vector seeded by the text: the same text always gives the same vector.
fn seeded_unit_vector(text: &str, dimensions: usize) -> Vec<f32> {
    let mut state = diagnostics::hash_text(text).chars().fold(0u64, |acc, c| {
        acc.wrapping_mul(16)
            .wrapping_add(c.to_digit(16).unwrap_or(0) as u64)
    }) | 1;
    let mut v: Vec<f32> = (0..dimensions)
        .map(|_| {
            // xorshift64
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % 2000) as f32 / 1000.0 - 1.0
        })
        .collect();
    let norm = v
        .iter()
        .map(|x| x * x)
        .sum::<f32>()
        .sqrt()
        .max(f32::EPSILON);
    v.iter_mut().for_each(|x| *x /= norm);
    v
}

impl Backend for FakeBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn devices(&self) -> Vec<Gpu> {
        self.lock().devices.clone()
    }

    fn usable(&self, gpu: &Gpu) -> Result<Placement, Unusable> {
        if let Some(reason) = self.lock().unusable.get(&gpu.key).cloned() {
            return Err(reason);
        }
        self.devices()
            .into_iter()
            .find(|g| g.key == gpu.key)
            .map(|g| Placement {
                device_index: g.index,
                gpu: g,
            })
            .ok_or(Unusable::NotListed)
    }

    fn memory_use(&self, gpu: &Gpu) -> Option<MemoryUse> {
        self.lock().memory_use.get(&gpu.key).copied()
    }

    fn load(&self, plan: &LoadPlan, cancel: &Cancel) -> Result<Loaded, BackendError> {
        let delay = {
            let mut state = self.lock();
            state.loads.push(plan.tier.id.clone());
            state.loaded = None;
            state.load_delay
        };
        if !delay.is_zero() && !wait_cancellable(delay, cancel) {
            return Err(BackendError::Cancelled);
        }
        let mut state = self.lock();
        let outcome = state.loads_script.pop_front().unwrap_or(FakeLoad::Ok);
        let used = match outcome {
            FakeLoad::Ok => plan.tier.footprint_bytes,
            FakeLoad::UsesBytes(bytes) => bytes,
            FakeLoad::Crash => {
                return Err(BackendError::Crashed {
                    exit: Some(CRASH_EXIT),
                    output: String::new(),
                })
            }
            FakeLoad::Fail(detail) => return Err(BackendError::LoadFailed { detail }),
            FakeLoad::Missing(file) => return Err(BackendError::ModelMissing { file }),
        };
        state.loaded = Some(plan.clone());
        Ok(Loaded {
            device_bytes_used: Some(used),
            models: loaded_models(plan),
        })
    }

    fn unload(&self) {
        self.lock().loaded = None;
    }

    fn installed(&self, _plan: &LoadPlan) -> bool {
        match &self.installed_check {
            Some(check) => check(),
            None => self.lock().installed,
        }
    }

    fn time_run(&self, cancel: &Cancel) -> Result<RunTiming, BackendError> {
        let delay = {
            let mut state = self.lock();
            state.calls.push("time_run".to_string());
            if state.loaded.is_none() {
                return Err(BackendError::NotLoaded);
            }
            state.run_delay
        };
        if !delay.is_zero() && !wait_cancellable(delay, cancel) {
            return Err(BackendError::Cancelled);
        }
        self.lock()
            .timings
            .pop_front()
            .unwrap_or(Ok(NEUTRAL_TIMING))
    }

    fn embed(&self, text: &str) -> Result<Vec<f32>, BackendError> {
        let delay = self.lock().embed_delay;
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        let mut state = self.lock();
        state.calls.push("embed".to_string());
        let plan = state.loaded.as_ref().ok_or(BackendError::NotLoaded)?;
        let dimensions = plan.embedding.dimensions.unwrap_or(1024) as usize;
        Ok(fake_vector(text, dimensions))
    }

    fn generate(
        &self,
        request: &GenerateRequest,
        on_token: &mut dyn FnMut(&str),
        cancel: &Cancel,
    ) -> Result<Reply, BackendError> {
        let started = Instant::now();
        let (scripted, delay) = {
            let mut state = self.lock();
            state.calls.push(format!("generate:{}", request.kind));
            state.requests.push(request.clone());
            if state.loaded.is_none() {
                return Err(BackendError::NotLoaded);
            }
            let scripted = state.script.pop_front().unwrap_or_else(|| {
                Scripted::Reply(
                    state
                        .replies
                        .get(&request.kind)
                        .cloned()
                        .or_else(|| request.json_schema.as_ref().map(|s| sample(s).to_string()))
                        .unwrap_or_else(|| DEFAULT_FAKE_REPLY.to_string()),
                )
            });
            (scripted, state.reply_delay)
        };
        let (text, per_token) = match scripted {
            Scripted::Reply(text) => (text, delay),
            Scripted::Malformed => ("{\"source\": 1, \"predicate\": ".to_string(), delay),
            Scripted::Slow { text, per_token } => (text, per_token),
            Scripted::Crash => {
                self.lock().loaded = None;
                return Err(BackendError::Crashed {
                    exit: Some(CRASH_EXIT),
                    output: String::new(),
                });
            }
        };
        let mut reply = Reply::default();
        for piece in text.split_inclusive(' ') {
            if !per_token.is_zero() {
                std::thread::sleep(per_token);
            }
            if cancel.is_cancelled() {
                reply.cancelled = true;
                break;
            }
            if reply.first_token.is_none() {
                reply.first_token = Some(started.elapsed());
            }
            on_token(piece);
            reply.text.push_str(piece);
            reply.tokens += 1;
        }
        reply.total = started.elapsed();
        Ok(reply)
    }
}
