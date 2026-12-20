//! The benchmark's verdict (ticket 11, ADR 0007), as a pure decision on injected timings: no engine, no clock, no
//! machine. CUDA (the rule's default) stays unless the other backend is more than `MARGIN` faster on the combined
//! result. The cases are the ones ticket 08 names: the margin, ties, one-sided failures, a missing second engine,
//! mixed prompt and embedding results, and a busy abort. The orchestration (loads, timeouts, the cache) is tested in
//! `benchmark.rs` with fakes; this file pins the decision the orchestration acts on.
use inference::benchmark::{
    decide, is_cached_outcome, is_quiet, summarise, BenchOutcome, Load, RunTiming, Summary, MARGIN,
};

/// A run whose generation produces 127 tokens after the first, in `gen_ms`.
fn run(first_token_ms: f64, gen_ms: f64, embed_batch_ms: f64) -> RunTiming {
    RunTiming {
        first_token_ms,
        gen_tokens: 127,
        gen_ms,
        embed_batch_ms,
    }
}

/// Three identical runs: a backend that is steady across the whole benchmark.
fn steady(first: f64, gen_ms: f64, embed: f64) -> Vec<RunTiming> {
    vec![run(first, gen_ms, embed); 3]
}

/// A backend that is `factor` times as fast as CUDA's 100 ms first token, 1000 ms generation and 200 ms embedding
/// batch on every measure.
fn uniformly(factor: f64) -> Vec<RunTiming> {
    steady(100.0 / factor, 1000.0 / factor, 200.0 / factor)
}

fn summary(backend: &str, runs: &[RunTiming]) -> Summary {
    summarise(backend, backend, runs)
}

/// The rule's default is first, as the supervisor orders the backends.
fn pair(cuda: &[RunTiming], vulkan: &[RunTiming]) -> Vec<Summary> {
    vec![summary("cuda", cuda), summary("vulkan", vulkan)]
}

#[test]
fn cuda_stays_when_vulkan_is_fourteen_percent_faster_on_every_measure() {
    // Inside the 15% margin: the rule's choice stands.
    let verdict = decide(&pair(&uniformly(1.0), &uniformly(1.14)));
    assert_eq!(verdict.chosen, "cuda");
    assert!(!verdict.switched);
}

#[test]
fn vulkan_replaces_cuda_when_it_is_sixteen_percent_faster_on_every_measure() {
    // Just above the 15% margin on the combined result: the other backend wins.
    let verdict = decide(&pair(&uniformly(1.0), &uniformly(1.16)));
    assert_eq!(verdict.chosen, "vulkan");
    assert!(verdict.switched);
}

#[test]
fn an_exact_tie_keeps_cuda() {
    // Identical timings: the combined result is exactly 1.0, which is not more than the margin above the default.
    let verdict = decide(&pair(&uniformly(1.0), &uniformly(1.0)));
    assert_eq!(verdict.chosen, "cuda");
    assert!(!verdict.switched);
    assert!((verdict.combined["vulkan"] - 1.0).abs() < 1e-9);
}

#[test]
fn a_tie_across_measures_keeps_cuda() {
    // Vulkan is 25% faster on the first token and 20% slower on the embedding batch, generation level. The product of
    // the ratios is 1.0, so the combined result is a tie and CUDA stays.
    let cuda = steady(100.0, 1000.0, 200.0);
    let vulkan = steady(80.0, 1000.0, 250.0);
    let verdict = decide(&pair(&cuda, &vulkan));
    assert_eq!(verdict.chosen, "cuda");
    assert!(!verdict.switched);
    assert!((verdict.combined["vulkan"] - 1.0).abs() < 1e-9);
}

#[test]
fn a_large_win_on_the_prompt_alone_does_not_carry_the_choice_past_the_margin() {
    // Prompt processing 50% faster on Vulkan, but generation 30% slower: the combined ratio is about 1.05, inside the
    // margin, so CUDA stays. One measure cannot decide on its own.
    let cuda = steady(100.0, 1000.0, 200.0);
    let vulkan = steady(100.0 / 1.5, 1000.0 * 1.3, 200.0);
    let verdict = decide(&pair(&cuda, &vulkan));
    assert_eq!(verdict.chosen, "cuda");
    assert!(!verdict.switched);
}

#[test]
fn a_faster_prompt_and_a_slower_embedding_batch_net_out_inside_the_margin() {
    // Prompt 30% faster and embedding 30% slower on Vulkan, generation level: the combined ratio is about 0.97.
    let cuda = steady(100.0, 1000.0, 200.0);
    let vulkan = steady(100.0 / 1.3, 1000.0, 200.0 / 0.7);
    let verdict = decide(&pair(&cuda, &vulkan));
    assert_eq!(verdict.chosen, "cuda");
    assert!(verdict.combined["vulkan"] < 1.0);
}

#[test]
fn a_missing_second_engine_leaves_only_cuda_and_it_stays() {
    // No Vulkan summary at all: the rule's default is the only result, and it is the choice.
    let verdict = decide(&[summary("cuda", &uniformly(1.0))]);
    assert_eq!(verdict.chosen, "cuda");
    assert!(!verdict.switched);
    assert_eq!(verdict.combined.len(), 1);
    assert!((verdict.combined["cuda"] - 1.0).abs() < 1e-9);
}

#[test]
fn with_no_results_at_all_nothing_is_chosen_and_nothing_switches() {
    let verdict = decide(&[]);
    assert_eq!(verdict.chosen, "");
    assert!(!verdict.switched);
    assert!(verdict.combined.is_empty());
}

#[test]
fn a_one_sided_failure_of_vulkan_leaves_cuda_even_if_cuda_is_slow() {
    // Vulkan produced no timed runs (its load or reply failed), so its summary is absent. With no Vulkan result to
    // compare, CUDA stays, even when its own timings are slow.
    let verdict = decide(&[summary("cuda", &uniformly(0.5))]);
    assert_eq!(verdict.chosen, "cuda");
    assert!(!verdict.switched);
}

#[test]
fn a_busy_machine_is_not_quiet_at_just_above_either_threshold() {
    // The thresholds are inclusive: at 30% CPU and 15% GPU the machine is still quiet. Above either, it is not, so a
    // busy abort keeps the rule's choice rather than trusting a verdict made under load.
    assert!(is_quiet(Load {
        cpu_percent: Some(30.0),
        gpu_percent: Some(15.0),
    }));
    assert!(!is_quiet(Load {
        cpu_percent: Some(30.1),
        gpu_percent: Some(0.0),
    }));
    assert!(!is_quiet(Load {
        cpu_percent: Some(0.0),
        gpu_percent: Some(15.1),
    }));
}

#[test]
fn a_busy_abort_is_kept_in_the_cache_but_a_busy_skip_is_not() {
    // A busy abort loaded models, so it is kept for a day. A skip before any load displaced nothing and is not kept.
    let load = Load {
        cpu_percent: Some(55.0),
        gpu_percent: Some(2.0),
    };
    assert!(is_cached_outcome(&BenchOutcome::AbortedBusy { load }));
    assert!(!is_cached_outcome(&BenchOutcome::SkippedBusy { load }));
}

#[test]
fn the_margin_is_fifteen_percent() {
    // The constant the verdict compares against. Pinned so a change to it is a deliberate, reviewed change.
    assert!((MARGIN - 0.15).abs() < 1e-12);
}
