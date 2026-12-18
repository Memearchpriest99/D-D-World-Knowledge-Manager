//! The benchmark's decision rule (ticket 11), without any backend: the median of runs, the combined speed, the
//! margin that keeps the rule's choice (CUDA) unless the other backend is clearly faster, the quiet-machine check,
//! and the cache key. Noisy runs are built in here: one spike must not flip the choice.
use inference::benchmark::{
    cache_key, combined_ratio, decide, engine_build, is_quiet, median, summarise, Load, RunTiming,
    Summary,
};
use inference::{FakeBackend, Gpu};

/// A run whose generation produces 127 tokens after the first, in `gen_ms`.
fn run(first_token_ms: f64, gen_ms: f64, embed_batch_ms: f64) -> RunTiming {
    RunTiming {
        first_token_ms,
        gen_tokens: 127,
        gen_ms,
        embed_batch_ms,
    }
}

/// A backend whose three runs all look the same.
fn steady(first: f64, gen_ms: f64, embed: f64) -> Vec<RunTiming> {
    vec![run(first, gen_ms, embed); 3]
}

fn summary(backend: &str, runs: &[RunTiming]) -> Summary {
    summarise(backend, backend, runs)
}

/// The rule's default is first, as the supervisor orders the backends.
fn pair(cuda: &[RunTiming], vulkan: &[RunTiming]) -> Vec<Summary> {
    vec![summary("cuda", cuda), summary("vulkan", vulkan)]
}

#[test]
fn the_median_is_the_middle_value_or_the_mean_of_the_middle_two() {
    assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
    assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
    assert_eq!(median(&[7.0]), 7.0);
}

#[test]
fn a_backend_result_is_the_median_of_its_runs_so_one_spike_is_ignored() {
    // Two normal runs and one run that is much faster on generation and embedding.
    let runs = [
        run(100.0, 1000.0, 180.0),
        run(40.0, 500.0, 60.0),
        run(100.0, 1000.0, 180.0),
    ];
    let result = summarise("vulkan", "Vulkan", &runs);
    assert_eq!(result.runs, 3);
    assert_eq!(result.first_token_ms, 100.0);
    assert_eq!(result.embed_batch_ms, 180.0);
    assert!(
        (result.gen_tps - 127.0).abs() < 1e-9,
        "gen tokens per second come from the median run"
    );
}

#[test]
fn a_backend_that_is_only_ten_percent_faster_does_not_replace_cuda() {
    // Vulkan is 10% faster on every measure: inside the 15% margin, so the rule's choice stands.
    let cuda = steady(100.0, 1000.0, 200.0);
    let vulkan = steady(100.0 / 1.10, 1000.0 / 1.10, 200.0 / 1.10);
    let verdict = decide(&pair(&cuda, &vulkan));
    assert_eq!(verdict.chosen, "cuda");
    assert!(!verdict.switched);
}

#[test]
fn a_backend_that_is_clearly_faster_on_the_combined_result_replaces_cuda() {
    // Vulkan is 25% faster on every measure, well above the margin.
    let cuda = steady(100.0, 1000.0, 200.0);
    let vulkan = steady(100.0 / 1.25, 1000.0 / 1.25, 200.0 / 1.25);
    let verdict = decide(&pair(&cuda, &vulkan));
    assert_eq!(verdict.chosen, "vulkan");
    assert!(verdict.switched);
    assert!((verdict.combined["vulkan"] - 1.25).abs() < 1e-9);
    assert!(
        (verdict.combined["cuda"] - 1.0).abs() < 1e-9,
        "the rule's default is the reference"
    );
}

#[test]
fn one_noisy_fast_run_of_the_other_backend_does_not_flip_the_choice() {
    // Vulkan's first run is 60% faster on every measure, the other two are level with CUDA. The median is level,
    // so CUDA stays: this is the noisy run that must not decide.
    let cuda = steady(100.0, 1000.0, 200.0);
    let vulkan = [
        run(100.0 / 1.6, 1000.0 / 1.6, 200.0 / 1.6),
        run(100.0, 1000.0, 200.0),
        run(100.0, 1000.0, 200.0),
    ];
    let verdict = decide(&pair(&cuda, &vulkan));
    assert_eq!(verdict.chosen, "cuda");
    assert!(!verdict.switched);
}

#[test]
fn one_noisy_slow_run_of_cuda_does_not_flip_the_choice_the_other_way() {
    // CUDA's first run is loaded (much slower); Vulkan is 20% faster on the two clean runs. The median is clean,
    // so the result is the clean one: Vulkan is clearly faster and wins. A loaded run cannot hide it either.
    let cuda = [
        run(300.0, 3000.0, 600.0),
        run(100.0, 1000.0, 200.0),
        run(100.0, 1000.0, 200.0),
    ];
    let vulkan = steady(100.0 / 1.2, 1000.0 / 1.2, 200.0 / 1.2);
    let verdict = decide(&pair(&cuda, &vulkan));
    assert_eq!(verdict.chosen, "vulkan");
}

#[test]
fn a_mixed_result_inside_the_margin_keeps_cuda() {
    // The ticket 10 pattern: generation 14% faster on Vulkan, embedding 40% slower on Vulkan, first token level.
    // The combined speed is about 0.88 of CUDA, below the default's 1.0 by more than the margin, so CUDA holds.
    let cuda = steady(100.0, 1000.0, 200.0);
    let vulkan = steady(100.0, 1000.0 / 1.14, 200.0 / 0.6);
    let verdict = decide(&pair(&cuda, &vulkan));
    assert_eq!(verdict.chosen, "cuda");
    assert!(verdict.combined["vulkan"] < 1.0);
}

#[test]
fn the_combined_ratio_is_the_geometric_mean_of_the_three_speed_ratios() {
    let cuda = summary("cuda", &steady(100.0, 1000.0, 200.0));
    let vulkan = summary("vulkan", &steady(100.0, 1000.0 / 1.2, 200.0 / 1.2));
    // Ratios are 1.0 (first token), 1.2 (generation), 1.2 (embedding): the cube root of 1.44.
    assert!((combined_ratio(&vulkan, &cuda) - 1.44f64.cbrt()).abs() < 1e-9);
}

#[test]
fn a_machine_is_quiet_only_when_both_readings_are_known_and_low() {
    assert!(is_quiet(Load {
        cpu_percent: Some(12.0),
        gpu_percent: Some(2.0)
    }));
    assert!(
        !is_quiet(Load {
            cpu_percent: Some(45.0),
            gpu_percent: Some(2.0)
        }),
        "a busy CPU is not quiet"
    );
    assert!(
        !is_quiet(Load {
            cpu_percent: Some(12.0),
            gpu_percent: Some(40.0)
        }),
        "a busy GPU is not quiet"
    );
    assert!(
        !is_quiet(Load {
            cpu_percent: None,
            gpu_percent: Some(2.0)
        }),
        "an unknown CPU reading is not quiet"
    );
    assert!(
        !is_quiet(Load {
            cpu_percent: Some(12.0),
            gpu_percent: None
        }),
        "an unknown GPU reading is not quiet"
    );
}

fn gpu(driver: &str) -> Gpu {
    let mut gpu = FakeBackend::gpu(
        1,
        "NVIDIA GeForce RTX 5060 Laptop GPU",
        7899 << 20,
        7131 << 20,
        false,
    );
    gpu.driver_version = driver.to_string();
    gpu
}

#[test]
fn the_cache_key_changes_with_the_driver_and_with_either_engine_build() {
    let tiers =
        world_engine::parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let cuda = engine_build(tiers.backend("cuda").unwrap());
    let vulkan = engine_build(tiers.backend("vulkan").unwrap());
    assert_ne!(
        cuda, vulkan,
        "the CUDA and Vulkan builds are different engines"
    );

    let pair = |cuda: &str| {
        vec![
            ("cuda".to_string(), cuda.to_string()),
            ("vulkan".to_string(), vulkan.clone()),
        ]
    };
    let key = cache_key(&gpu("621.24"), &pair(&cuda));
    assert_eq!(
        key,
        cache_key(&gpu("621.24"), &pair(&cuda)),
        "the same machine gives the same key"
    );
    assert_ne!(
        key,
        cache_key(&gpu("622.00"), &pair(&cuda)),
        "a driver change makes a new key"
    );
    assert_ne!(
        key,
        cache_key(&gpu("621.24"), &pair("llama-b13000-bin-win-cuda-13.5-x64")),
        "an engine change does too"
    );
}
