//! The backend benchmark through the supervisor (ticket 11), with fake CUDA and Vulkan backends that return the
//! timings each test chooses and a scripted machine load. No GPU, no engine, no model.
mod support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use inference::benchmark::{BenchOutcome, Load, LoadMonitor, RunTiming, BENCH_LIMIT};
use inference::{Ai, AiState, Backend, BackendError, FakeBackend, Gpu, Unusable};
use support::{intel, rtx, tiers};
use tempfile::TempDir;

/// The timing of an ordinary run: close to the neutral timing a fake reports when nothing is scripted.
const NORMAL: RunTiming = RunTiming {
    first_token_ms: 100.0,
    gen_tokens: 127,
    gen_ms: 1000.0,
    embed_batch_ms: 200.0,
};

/// A run 25% faster than NORMAL on every measure: above the 15% margin.
const FASTER: RunTiming = RunTiming {
    first_token_ms: 80.0,
    gen_tokens: 127,
    gen_ms: 800.0,
    embed_batch_ms: 160.0,
};

/// A noisy run: much faster on generation and embedding, the kind one loaded or lucky run can produce.
const SPIKE: RunTiming = RunTiming {
    first_token_ms: 50.0,
    gen_tokens: 127,
    gen_ms: 500.0,
    embed_batch_ms: 100.0,
};

const QUIET: Load = Load {
    cpu_percent: Some(5.0),
    gpu_percent: Some(0.0),
};
const BUSY: Load = Load {
    cpu_percent: Some(70.0),
    gpu_percent: Some(3.0),
};

/// A monitor whose first `quiet` samples read quiet and every later one busy.
struct Script {
    quiet: usize,
    samples: AtomicUsize,
}

struct Monitor(Arc<Script>);

impl LoadMonitor for Monitor {
    fn sample(&self) -> Load {
        let index = self.0.samples.fetch_add(1, Ordering::SeqCst);
        if index < self.0.quiet {
            QUIET
        } else {
            BUSY
        }
    }
}

fn script(quiet: usize) -> Arc<Script> {
    Arc::new(Script {
        quiet,
        samples: AtomicUsize::new(0),
    })
}

fn rtx_with_driver(driver: &str) -> Gpu {
    let mut gpu = rtx(7131);
    gpu.driver_version = driver.to_string();
    gpu
}

fn settings_path(dir: &TempDir) -> PathBuf {
    dir.path().join("ai-settings.json")
}

fn read_settings(dir: &TempDir) -> serde_json::Value {
    let text = std::fs::read_to_string(settings_path(dir)).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// A CUDA and a Vulkan fake, both listing the GPU with this driver.
fn pair(driver: &str) -> (Arc<FakeBackend>, Arc<FakeBackend>) {
    let gpu = rtx_with_driver(driver);
    (
        Arc::new(FakeBackend::with_id("cuda", vec![gpu.clone()])),
        Arc::new(FakeBackend::with_id("vulkan", vec![gpu])),
    )
}

/// The supervisor over both fakes, as the app builds it, with a scripted monitor and a limit.
fn ai_with(
    dir: &TempDir,
    cuda: &Arc<FakeBackend>,
    vulkan: &Arc<FakeBackend>,
    monitor: &Arc<Script>,
    limit: Duration,
) -> Ai {
    let backends: Vec<Arc<dyn Backend>> = vec![cuda.clone(), vulkan.clone()];
    Ai::with_backends(backends, tiers(), settings_path(dir))
        .with_benchmark(Box::new(Monitor(monitor.clone())), limit)
}

fn time_runs(fake: &FakeBackend) -> usize {
    fake.calls().iter().filter(|c| *c == "time_run").count()
}

#[test]
fn a_gpu_with_one_usable_backend_never_benchmarks() {
    let dir = TempDir::new().unwrap();
    let vulkan = Arc::new(FakeBackend::new(vec![rtx_with_driver("581.42")]));
    let monitor = script(usize::MAX);
    let ai = Ai::new(vulkan.clone(), tiers(), settings_path(&dir))
        .with_benchmark(Box::new(Monitor(monitor.clone())), BENCH_LIMIT);
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready);
    assert!(
        status.benchmark.is_none(),
        "one backend has nothing to compare"
    );
    assert_eq!(
        monitor.samples.load(Ordering::SeqCst),
        0,
        "the machine is not even read"
    );
    assert_eq!(time_runs(&vulkan), 0);
}

#[test]
fn an_intel_gpu_never_benchmarks_even_with_a_cuda_backend_present() {
    let dir = TempDir::new().unwrap();
    let igpu = intel(8283);
    let cuda = Arc::new(FakeBackend::with_id("cuda", vec![igpu.clone()]));
    cuda.set_unusable(&igpu.key, Unusable::NotNvidia);
    let vulkan = Arc::new(FakeBackend::new(vec![igpu]));
    let monitor = script(usize::MAX);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT);
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready);
    assert!(status.benchmark.is_none());
    assert_eq!(time_runs(&cuda) + time_runs(&vulkan), 0);
}

#[test]
fn both_backends_are_timed_three_times_on_the_smallest_model_and_a_tie_keeps_cuda() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    let monitor = script(usize::MAX);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT);
    let status = ai.start();

    assert_eq!(status.state, AiState::Ready);
    assert_eq!(
        status.backend.as_deref(),
        Some("cuda"),
        "the rule's choice stands on a tie"
    );
    let report = status
        .benchmark
        .expect("two usable backends are benchmarked");
    assert_eq!(report.outcome, BenchOutcome::Ran);
    assert_eq!(report.rule_choice, "cuda");
    assert_eq!(report.chosen, "cuda");
    assert_eq!(time_runs(&cuda), 3);
    assert_eq!(time_runs(&vulkan), 3);

    // Each run loads the smallest tier's models; the DM's own tier is loaded last.
    let cuda_loads = cuda.loads();
    assert_eq!(cuda_loads, vec!["small", "small", "small", "large"]);
    assert_eq!(vulkan.loads(), vec!["small", "small", "small"]);

    // The numbers the panel shows are the medians of each backend's runs.
    let cuda_result = report.results.iter().find(|r| r.backend == "cuda").unwrap();
    assert_eq!(cuda_result.runs, 3);
    assert!((cuda_result.gen_tps - 127.0).abs() < 1e-9);
    assert!((cuda_result.embed_batch_ms - 200.0).abs() < 1e-9);
}

#[test]
fn one_noisy_fast_run_does_not_flip_the_choice_to_vulkan() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    vulkan.push_timing(Ok(SPIKE));
    vulkan.push_timing(Ok(NORMAL));
    vulkan.push_timing(Ok(NORMAL));
    let monitor = script(usize::MAX);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT);
    let status = ai.start();
    assert_eq!(status.backend.as_deref(), Some("cuda"));
    let report = status.benchmark.unwrap();
    assert!(
        report.chosen == "cuda",
        "the spike is the minority run and the median is level"
    );
}

#[test]
fn a_backend_clearly_faster_on_every_run_is_chosen_and_loaded_for_the_dm() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    for _ in 0..3 {
        vulkan.push_timing(Ok(FASTER));
    }
    let monitor = script(usize::MAX);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT);
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.backend.as_deref(), Some("vulkan"));
    let report = status.benchmark.unwrap();
    assert_eq!(report.chosen, "vulkan");
    assert_eq!(
        vulkan.loads().last().map(String::as_str),
        Some("large"),
        "the DM's tier loads on the chosen backend"
    );
}

#[test]
fn a_machine_that_is_busy_before_the_benchmark_skips_it_and_keeps_the_rule() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    let busy = script(0);
    let ai = ai_with(&dir, &cuda, &vulkan, &busy, BENCH_LIMIT);
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.backend.as_deref(), Some("cuda"));
    assert_eq!(
        time_runs(&cuda) + time_runs(&vulkan),
        0,
        "a busy machine is not timed"
    );
    assert!(matches!(
        status.benchmark.as_ref().map(|r| &r.outcome),
        Some(BenchOutcome::SkippedBusy { .. })
    ));

    // A skipped benchmark is not cached: the next start, on a quiet machine, times both backends.
    let quiet = script(usize::MAX);
    let again = ai_with(&dir, &cuda, &vulkan, &quiet, BENCH_LIMIT).start();
    assert_eq!(again.benchmark.unwrap().outcome, BenchOutcome::Ran);
}

#[test]
fn a_machine_that_becomes_busy_during_the_benchmark_aborts_and_keeps_the_rule() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    // Quiet at the start and after the first CUDA run, busy from the next check on.
    let monitor = script(2);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT);
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.backend.as_deref(), Some("cuda"));
    assert!(matches!(
        status.benchmark.as_ref().map(|r| &r.outcome),
        Some(BenchOutcome::AbortedBusy { .. })
    ));
    assert!(
        read_settings(&dir).get("benchmarks").is_none(),
        "an aborted run is not cached"
    );
}

#[test]
fn a_benchmark_past_its_limit_times_out_and_keeps_the_rule() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    cuda.set_run_delay(Duration::from_millis(120));
    vulkan.set_run_delay(Duration::from_millis(120));
    let monitor = script(usize::MAX);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, Duration::from_millis(50));
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready, "a timeout never stops AI");
    assert_eq!(status.backend.as_deref(), Some("cuda"));
    assert_eq!(status.benchmark.unwrap().outcome, BenchOutcome::TimedOut);
    assert!(time_runs(&vulkan) < 3, "the benchmark stopped early");
}

#[test]
fn a_crashing_benchmark_keeps_the_rule_and_the_app_ready() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    vulkan.push_timing(Err(BackendError::Crashed { exit: Some(-1) }));
    let monitor = script(usize::MAX);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT);
    let status = ai.start();
    assert_eq!(
        status.state,
        AiState::Ready,
        "the rule's backend still serves AI"
    );
    assert_eq!(status.backend.as_deref(), Some("cuda"));
    assert!(matches!(
        status.benchmark.as_ref().map(|r| &r.outcome),
        Some(BenchOutcome::Failed { .. })
    ));
}

#[test]
fn the_result_is_cached_and_runs_again_only_when_the_driver_or_an_engine_build_changes() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    let monitor = script(usize::MAX);
    ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT).start();
    assert_eq!(time_runs(&cuda), 3);

    // The next start with the same GPU, driver and builds reads the cache.
    let cached = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT).start();
    assert_eq!(
        cached.benchmark.as_ref().unwrap().outcome,
        BenchOutcome::Cached
    );
    assert_eq!(cached.backend.as_deref(), Some("cuda"));
    assert_eq!(time_runs(&cuda), 3, "no new timed runs");

    // A driver update runs it again.
    let (cuda2, vulkan2) = pair("582.00");
    let updated = ai_with(&dir, &cuda2, &vulkan2, &monitor, BENCH_LIMIT).start();
    assert_eq!(updated.benchmark.unwrap().outcome, BenchOutcome::Ran);
    assert_eq!(time_runs(&cuda2), 3);

    // An engine build change (the tier file's CUDA build) runs it again too.
    let mut json: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let cuda_spec = json["backends"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|b| b["id"] == "cuda")
        .unwrap();
    cuda_spec["measuredWith"]["cudaBuild"] = "llama-b13000-bin-win-cuda-13.5-x64.zip".into();
    let backends: Vec<Arc<dyn Backend>> = vec![cuda2.clone(), vulkan2.clone()];
    let new_tiers = world_engine::parse_model_tiers(&json.to_string()).unwrap();
    let rebuilt = Ai::with_backends(backends, new_tiers, settings_path(&dir))
        .with_benchmark(Box::new(Monitor(monitor.clone())), BENCH_LIMIT)
        .start();
    assert_eq!(rebuilt.benchmark.unwrap().outcome, BenchOutcome::Ran);
}

#[test]
fn the_hidden_setting_off_never_times_the_backends() {
    let dir = TempDir::new().unwrap();
    std::fs::write(settings_path(&dir), r#"{"benchmark":"off"}"#).unwrap();
    let (cuda, vulkan) = pair("581.42");
    let monitor = script(usize::MAX);
    let status = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT).start();
    assert_eq!(status.benchmark.unwrap().outcome, BenchOutcome::Off);
    assert_eq!(time_runs(&cuda) + time_runs(&vulkan), 0);
    assert_eq!(monitor.samples.load(Ordering::SeqCst), 0);
}

#[test]
fn the_hidden_setting_rerun_times_a_cached_result_once_and_then_clears() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    let monitor = script(usize::MAX);
    ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT).start();
    assert_eq!(time_runs(&cuda), 3);

    let mut settings = read_settings(&dir);
    settings["benchmark"] = "rerun".into();
    std::fs::write(settings_path(&dir), settings.to_string()).unwrap();

    let rerun = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT).start();
    assert_eq!(rerun.benchmark.unwrap().outcome, BenchOutcome::Ran);
    assert_eq!(time_runs(&cuda), 6);
    assert!(
        read_settings(&dir).get("benchmark").is_none(),
        "the rerun clears itself"
    );
}

#[test]
fn a_backend_whose_engine_is_missing_is_reported_and_nothing_is_timed() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    vulkan.set_installed(false);
    let monitor = script(usize::MAX);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT);
    let status = ai.start();
    assert_eq!(
        status.state,
        AiState::Ready,
        "the rule's backend serves AI meanwhile"
    );
    assert_eq!(status.backend.as_deref(), Some("cuda"));
    assert_eq!(
        status.benchmark.unwrap().outcome,
        BenchOutcome::NeedsDownload {
            backends: vec!["vulkan".into()]
        }
    );
    assert_eq!(time_runs(&cuda) + time_runs(&vulkan), 0);
    assert_eq!(ai.benchmark_downloads(), vec!["vulkan".to_string()]);
}

#[test]
fn a_recheck_after_the_download_runs_the_benchmark() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    vulkan.set_installed(false);
    let monitor = script(usize::MAX);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT);
    ai.start();
    vulkan.set_installed(true);
    let status = ai.recheck();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.benchmark.unwrap().outcome, BenchOutcome::Ran);
    assert_eq!(time_runs(&vulkan), 3);
}

#[test]
fn nothing_is_pending_for_the_download_once_the_result_is_cached() {
    let dir = TempDir::new().unwrap();
    let (cuda, vulkan) = pair("581.42");
    let monitor = script(usize::MAX);
    let ai = ai_with(&dir, &cuda, &vulkan, &monitor, BENCH_LIMIT);
    ai.start();
    assert!(ai.benchmark_downloads().is_empty());
}
