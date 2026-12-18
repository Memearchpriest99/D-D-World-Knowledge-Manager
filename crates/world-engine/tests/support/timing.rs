//! Wall-clock budgets for the scale tests (`tests/*scale*.rs`).
//!
//! A budget is a product threshold, written as (release ms, debug ms): `cargo test` runs debug
//! builds, and the release figure is the one the product must meet.
//!
//! A timed comparison takes the fastest of several runs with `best_of`. Other work on the machine
//! can only add time to a run, so the fastest run is the cost of the code. A real slowdown raises
//! every run, so the best run still fails the budget. A single slow run does not.
//!
//! Use from a test file with `mod support;` and then `use support::timing::{best_of, budget};`.

use std::time::{Duration, Instant};

/// The budget for this build: the debug figure under `cargo test`, the release figure otherwise.
pub fn budget((release_ms, debug_ms): (u64, u64)) -> Duration {
    Duration::from_millis(if cfg!(debug_assertions) {
        debug_ms
    } else {
        release_ms
    })
}

/// Runs `f` `runs` times and returns the last answer with the fastest elapsed time.
///
/// Use it only for work that can be repeated without changing the World: warm reads, or one
/// rebuild per round when each round makes its own write first.
pub fn best_of<T>(runs: usize, mut f: impl FnMut() -> T) -> (T, Duration) {
    assert!(runs > 0, "best_of needs at least one run");
    let mut fastest = Duration::MAX;
    let mut last = None;
    for _ in 0..runs {
        let start = Instant::now();
        let value = f();
        fastest = fastest.min(start.elapsed());
        last = Some(value);
    }
    (last.unwrap(), fastest)
}
