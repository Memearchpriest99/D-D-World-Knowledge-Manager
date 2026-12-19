//! The per-machine backend benchmark (ticket 11, ADR 0007): when a GPU has two usable backends (NVIDIA with CUDA
//! and Vulkan), each one is timed on the smallest generation model, interleaved, and the rule's choice (CUDA)
//! stays unless the other is faster by more than the margin on the combined result. The rule, the median and the
//! load check are pure and tested here; the orchestration (loads, timeouts, cache) is in `ai.rs`.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use world_engine::BackendTiers;

use crate::backend::Gpu;

/// Timed runs per backend. The median of these is the backend's result, so one noisy run cannot decide.
pub const RUNS: usize = 3;
/// The other backend must be this much faster on the combined result before the rule's choice changes.
/// Generation differed by up to 14% between backends and the embedding batch by about 20% (ticket 10).
pub const MARGIN: f64 = 0.15;
/// Longest the whole benchmark may take. It is checked between steps; a single load or reply has its own limit.
pub const BENCH_LIMIT: Duration = Duration::from_secs(300);
/// The machine counts as quiet when its CPU and GPU are at or below these, in percent.
pub const CPU_QUIET_PERCENT: f64 = 30.0;
pub const GPU_QUIET_PERCENT: f64 = 15.0;
/// Tokens generated per timed run.
pub const GENERATION_TOKENS: u32 = 128;
/// Texts embedded one after another in each timed run (the "embedding batch").
pub const EMBEDDING_TEXTS: usize = 24;
/// The fixed prompt for each timed run.
pub const PROMPT: &str = "Describe a small market town in a fantasy kingdom, in three sentences, for a DM preparing a session.";

/// One timed run on a loaded backend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunTiming {
    /// From the request to the first generated token: prompt processing, as a latency.
    pub first_token_ms: f64,
    /// Tokens generated after the first.
    pub gen_tokens: u32,
    /// From the first token to the end of the reply.
    pub gen_ms: f64,
    /// The whole embedding batch, end to end.
    pub embed_batch_ms: f64,
}

/// One backend's result: the median of its runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub backend: String,
    pub label: String,
    pub runs: u32,
    pub first_token_ms: f64,
    pub gen_tps: f64,
    pub embed_batch_ms: f64,
}

/// The rule's answer: which backend to use, whether it differs from the rule's default, and each backend's
/// combined speed relative to the default (the default is 1.0).
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub chosen: String,
    pub switched: bool,
    pub combined: BTreeMap<String, f64>,
}

/// CPU and GPU use in percent, when they could be read.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Load {
    pub cpu_percent: Option<f64>,
    pub gpu_percent: Option<f64>,
}

/// Reads how busy the machine is. A fake returns scripted values in tests.
pub trait LoadMonitor: Send + Sync {
    fn sample(&self) -> Load;
}

/// Why the benchmark did not decide, or what it decided. The AI panel names it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BenchOutcome {
    /// Timed now; the result is cached.
    Ran,
    /// The cached result for this GPU, driver and engine builds was used.
    Cached,
    /// The developer setting turned it off.
    Off,
    /// The machine was busy before the benchmark started; it runs again on the next start.
    SkippedBusy { load: Load },
    /// The machine became busy during the benchmark; the rule's choice stands.
    AbortedBusy { load: Load },
    /// The benchmark ran past its limit; the rule's choice stands.
    TimedOut,
    /// The timed run is going on now (ticket 28).
    Running,
    /// A request came while the benchmark was running, so it stopped; the rule's choice stands and the next quiet
    /// start times again (ticket 28).
    StoppedAiInUse,
    /// A load, reply or embedding failed; the rule's choice stands.
    Failed { detail: String },
    /// The other backend's engine or model files are not installed yet; the download offer fetches them.
    NeedsDownload { backends: Vec<String> },
}

/// The benchmark's result for the GPU in use, as the AI panel shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkReport {
    pub outcome: BenchOutcome,
    /// The backend the rules choose first (CUDA when usable).
    pub rule_choice: String,
    /// The backend in use after the benchmark.
    pub chosen: String,
    /// Each backend's median result; empty when nothing was timed.
    pub results: Vec<Summary>,
    /// Each backend's combined speed relative to the rule's choice.
    pub combined: BTreeMap<String, f64>,
    /// When the timed runs finished, in seconds since the Unix epoch.
    pub measured_at: Option<u64>,
}

/// How long a failed, timed-out or aborted benchmark is kept before it runs again (ticket 34). A new driver or engine
/// build changes the cache key, so the benchmark runs at once then.
pub const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// How long a benchmark aborted because the machine became busy is kept: it may retry sooner (ticket 34). A skip
/// before any load is not kept at all, so it retries at the next start.
pub const RETRY_AFTER_BUSY: Duration = Duration::from_secs(24 * 60 * 60);

/// Whether the outcome is kept in the cache (ticket 34): a finished run, a failure, a timeout, or a run aborted
/// because the machine became busy (it loaded the models, so it displaced the DM's). Not kept: a skip before any
/// load, which displaces nothing and retries at the next start, and a run stopped by a request, so the next quiet
/// start times again.
pub fn is_cached_outcome(outcome: &BenchOutcome) -> bool {
    matches!(
        outcome,
        BenchOutcome::Ran
            | BenchOutcome::Failed { .. }
            | BenchOutcome::TimedOut
            | BenchOutcome::AbortedBusy { .. }
    )
}

/// Whether a cached report still answers for the benchmark at `now` (seconds since the Unix epoch). A result that ran
/// never expires. A failure or timeout expires after `RETRY_AFTER_FAILURE`, a busy abort after `RETRY_AFTER_BUSY`.
pub fn cache_is_fresh(report: &BenchmarkReport, now: u64) -> bool {
    let window = match report.outcome {
        BenchOutcome::Ran | BenchOutcome::Cached => return true,
        BenchOutcome::AbortedBusy { .. } => RETRY_AFTER_BUSY,
        BenchOutcome::Failed { .. } | BenchOutcome::TimedOut => RETRY_AFTER_FAILURE,
        _ => return false,
    };
    report
        .measured_at
        .is_some_and(|at| now.saturating_sub(at) < window.as_secs())
}

/// The current time, in seconds since the Unix epoch, for a report's `measured_at` (ticket 34).
pub fn unix_seconds_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The texts each timed run embeds, one after another: `EMBEDDING_TEXTS` of them, all different.
pub fn benchmark_texts() -> Vec<String> {
    (0..EMBEDDING_TEXTS)
        .map(|i| format!("Benchmark text {i}: a fictional kingdom, its rulers and a river town."))
        .collect()
}

/// The median of the values. The value of the middle one, or the mean of the two middle ones.
pub fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

/// One backend's median result over its runs.
pub fn summarise(backend: &str, label: &str, runs: &[RunTiming]) -> Summary {
    let column =
        |f: fn(&RunTiming) -> f64| -> f64 { median(&runs.iter().map(f).collect::<Vec<_>>()) };
    let gen_tps = median(
        &runs
            .iter()
            .map(|r| f64::from(r.gen_tokens) / (r.gen_ms / 1000.0))
            .collect::<Vec<_>>(),
    );
    Summary {
        backend: backend.to_string(),
        label: label.to_string(),
        runs: runs.len() as u32,
        first_token_ms: column(|r| r.first_token_ms),
        gen_tps,
        embed_batch_ms: column(|r| r.embed_batch_ms),
    }
}

/// The combined speed of `candidate` relative to `rule`: the geometric mean of its first-token, generation and
/// embedding-batch speed ratios. Above 1.0 the candidate is faster.
pub fn combined_ratio(candidate: &Summary, rule: &Summary) -> f64 {
    let first = rule.first_token_ms / candidate.first_token_ms;
    let gen = candidate.gen_tps / rule.gen_tps;
    let embed = rule.embed_batch_ms / candidate.embed_batch_ms;
    (first * gen * embed).cbrt()
}

/// The rule. `summaries[0]` is the rule's default; another backend replaces it only when its combined speed is
/// more than `MARGIN` above the default's.
pub fn decide(summaries: &[Summary]) -> Verdict {
    let Some(rule) = summaries.first() else {
        return Verdict {
            chosen: String::new(),
            switched: false,
            combined: BTreeMap::new(),
        };
    };
    let combined: BTreeMap<String, f64> = summaries
        .iter()
        .map(|s| (s.backend.clone(), combined_ratio(s, rule)))
        .collect();
    let best = summaries
        .iter()
        .skip(1)
        .max_by(|a, b| combined[&a.backend].total_cmp(&combined[&b.backend]));
    match best {
        Some(other) if combined[&other.backend] > 1.0 + MARGIN => Verdict {
            chosen: other.backend.clone(),
            switched: true,
            combined,
        },
        _ => Verdict {
            chosen: rule.backend.clone(),
            switched: false,
            combined,
        },
    }
}

/// Whether the machine is quiet enough to time. An unknown reading is not quiet: a benchmark never runs blind.
pub fn is_quiet(load: Load) -> bool {
    matches!(
        (load.cpu_percent, load.gpu_percent),
        (Some(cpu), Some(gpu)) if cpu <= CPU_QUIET_PERCENT && gpu <= GPU_QUIET_PERCENT
    )
}

/// What identifies an engine build for the cache: the llama.cpp build and its CUDA build names from the tier
/// file. A change of either (ticket 20's CUDA 13.5 pin) makes the cached result stale.
pub fn engine_build(spec: &BackendTiers) -> String {
    let text = |key: &str| {
        spec.measured_with
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    [
        text("llamaCpp"),
        text("commit"),
        text("cudaBuild"),
        text("cudaRuntime"),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" ")
}

/// The cache key: the GPU, its driver and each usable backend's engine build.
pub fn cache_key(gpu: &Gpu, backends: &[(String, String)]) -> String {
    let builds = backends
        .iter()
        .map(|(id, build)| format!("{id}={build}"))
        .collect::<Vec<_>>()
        .join("+");
    format!("{}|{}|{}", gpu.key, gpu.driver_version, builds)
}

/// How long the CPU is sampled for.
const CPU_WINDOW: std::time::Duration = std::time::Duration::from_millis(500);

/// The real monitor: CPU from the system's idle and busy times over half a second, GPU from `nvidia-smi`
/// (the busiest GPU it lists). Either reads as None when it cannot be read.
pub struct SystemMonitor;

impl LoadMonitor for SystemMonitor {
    fn sample(&self) -> Load {
        let before = cpu_times();
        std::thread::sleep(CPU_WINDOW);
        let after = cpu_times();
        Load {
            cpu_percent: before.zip(after).and_then(|(b, a)| busy_percent(b, a)),
            gpu_percent: gpu_percent(),
        }
    }
}

/// (idle, kernel, user) busy-time counters of the whole machine, in 100 ns units.
#[cfg(windows)]
fn cpu_times() -> Option<(u64, u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    // SAFETY: each pointer is to a FILETIME that lives for the duration of the call.
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    if ok == 0 {
        return None;
    }
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Some((ticks(idle), ticks(kernel), ticks(user)))
}

#[cfg(not(windows))]
fn cpu_times() -> Option<(u64, u64, u64)> {
    None
}

/// Busy percentage between two readings. The kernel counter includes idle time, so busy is total minus idle.
fn busy_percent(before: (u64, u64, u64), after: (u64, u64, u64)) -> Option<f64> {
    let idle = after.0.checked_sub(before.0)? as f64;
    let kernel = after.1.checked_sub(before.1)? as f64;
    let user = after.2.checked_sub(before.2)? as f64;
    let total = kernel + user;
    (total > 0.0).then(|| ((total - idle) / total * 100.0).clamp(0.0, 100.0))
}

/// The busiest NVIDIA GPU's utilisation, from `nvidia-smi`. None when the tool cannot be run.
fn gpu_percent() -> Option<f64> {
    let tools = ["nvidia-smi", r"C:\Windows\System32\nvidia-smi.exe"];
    for tool in tools {
        let mut command = std::process::Command::new(tool);
        command.args([
            "--query-gpu=utilization.gpu",
            "--format=csv,noheader,nounits",
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: the tool must not flash a console on the DM's screen.
            command.creation_flags(0x0800_0000);
        }
        let Ok(output) = command.output() else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        return String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.trim().parse::<f64>().ok())
            .reduce(f64::max);
    }
    None
}
