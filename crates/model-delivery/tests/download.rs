//! Downloads against a local fake release server: parts, progress, resume after a dropped connection or a
//! cancel, checksum rejection and re-fetch, and clear failures.
mod support;

use std::time::Duration;

use inference::{Cancel, ModelFolder};
use model_delivery::{plan_delivery, DeliveryError, DeliveryPlan, Downloader, Progress};
use support::{Fault, Fixture, Server};

struct Run {
    dir: tempfile::TempDir,
    fixture: Fixture,
    server: Server,
}

impl Run {
    fn new() -> Run {
        let fixture = Fixture::new();
        let server = fixture.server();
        Run {
            dir: tempfile::tempdir().unwrap(),
            fixture,
            server,
        }
    }

    fn folder(&self) -> ModelFolder {
        ModelFolder::new(self.dir.path().join("ai"))
    }

    fn cache(&self) -> std::path::PathBuf {
        self.dir.path().join("ai-checksums.json")
    }

    fn downloader(&self) -> Downloader {
        Downloader::new(self.server.base_url.clone(), self.folder(), self.cache())
            .retry_wait(Duration::from_millis(10))
    }

    /// The plan for the small tier.
    fn plan(&self) -> DeliveryPlan {
        let manifest = self.fixture.manifest(&self.server.base_url);
        let tiers = self.fixture.tiers();
        plan_delivery(
            &manifest,
            &tiers.backend("vulkan").unwrap().tiers[0],
            "vulkan",
            &self.folder(),
            &self.cache(),
        )
    }

    fn fetch(&self, plan: &DeliveryPlan) -> (Result<(), DeliveryError>, Vec<Progress>) {
        let mut seen = Vec::new();
        let result = self
            .downloader()
            .fetch(plan, &mut |p| seen.push(p.clone()), &Cancel::new());
        (result, seen)
    }

    fn installed(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.folder().root().join(path)).ok()
    }
}

#[test]
fn a_tier_downloads_part_by_part_and_lands_in_the_model_folder() {
    let run = Run::new();
    let plan = run.plan();
    let (result, progress) = run.fetch(&plan);
    result.unwrap();

    let f = &run.fixture;
    assert_eq!(
        run.installed("models/gen-small.gguf").unwrap(),
        f.small.bytes
    );
    assert_eq!(
        run.installed("models/embed.gguf").unwrap(),
        f.embedding.bytes
    );
    assert_eq!(
        run.installed(&f.engine.path).unwrap(),
        f.engine_bytes,
        "the engine comes too when the folder has none"
    );
    assert!(
        run.installed("models/gen-large.gguf").is_none(),
        "only the chosen tier"
    );
    assert_eq!(run.server.requests_for("gen-small.gguf.part1").len(), 1);
    assert_eq!(run.server.requests_for("gen-small.gguf.part3").len(), 1);
    assert!(run.server.requests_for("gen-large.gguf.part1").is_empty());

    // Progress only grows and ends at the total.
    assert!(!progress.is_empty());
    assert!(progress
        .windows(2)
        .all(|w| w[0].done_bytes <= w[1].done_bytes));
    let last = progress.last().unwrap();
    assert_eq!(last.done_bytes, plan.total_bytes);
    assert_eq!(last.total_bytes, plan.total_bytes);

    // Nothing is left half-way, and the sidecar's checksum cache already knows the new files.
    let staging = run.folder().root().join("downloads");
    let left: Vec<_> = std::fs::read_dir(&staging)
        .map(|d| d.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "staging is cleaned up: {left:?}");
    let cache = std::fs::read_to_string(run.cache()).unwrap();
    assert!(cache.contains(&f.small.model.sha256));

    // Downloading again fetches nothing.
    assert!(run.plan().is_empty());
}

#[test]
fn a_dropped_connection_resumes_where_it_stopped() {
    let run = Run::new();
    run.server
        .fault("gen-small.gguf.part2", Fault::DropAfter(40_000));
    let (result, _) = run.fetch(&run.plan());
    result.unwrap();
    assert_eq!(
        run.installed("models/gen-small.gguf").unwrap(),
        run.fixture.small.bytes
    );
    let requests = run.server.requests_for("gen-small.gguf.part2");
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].range_start, None);
    assert_eq!(
        requests[1].range_start,
        Some(40_000),
        "the second request resumes"
    );
}

#[test]
fn a_cancelled_download_continues_next_time_without_fetching_again() {
    let run = Run::new();
    let plan = run.plan();
    let cancel = Cancel::new();
    let mut seen = 0u64;
    let result = run.downloader().fetch(
        &plan,
        &mut |p| {
            seen = p.done_bytes;
            if p.file == "models/gen-small.gguf" && p.done_bytes > 150_000 {
                cancel.cancel();
            }
        },
        &cancel,
    );
    assert_eq!(result, Err(DeliveryError::Cancelled));
    assert!(run.installed("models/gen-small.gguf").is_none());

    let (result, progress) = run.fetch(&run.plan());
    result.unwrap();
    assert_eq!(
        run.installed("models/gen-small.gguf").unwrap(),
        run.fixture.small.bytes
    );
    // Part 1 was complete, so it was not fetched again; the next starts from what was already on disk.
    assert_eq!(run.server.requests_for("gen-small.gguf.part1").len(), 1);
    assert!(progress.first().unwrap().done_bytes >= 100_000);
    assert!(seen > 0);
}

#[test]
fn a_server_that_ignores_range_restarts_the_part_cleanly() {
    let run = Run::new();
    run.server
        .fault("gen-small.gguf.part1", Fault::DropAfter(30_000));
    run.server.fault("gen-small.gguf.part1", Fault::IgnoreRange);
    let (result, progress) = run.fetch(&run.plan());
    result.unwrap();
    assert_eq!(
        run.installed("models/gen-small.gguf").unwrap(),
        run.fixture.small.bytes
    );
    assert_eq!(progress.last().unwrap().done_bytes, run.plan_total());
}

impl Run {
    fn plan_total(&self) -> u64 {
        let f = &self.fixture;
        f.small.bytes.len() as u64 + f.embedding.bytes.len() as u64 + f.engine_bytes.len() as u64
    }
}

#[test]
fn a_corrupt_part_is_rejected_and_fetched_again() {
    let run = Run::new();
    run.server.fault("gen-small.gguf.part2", Fault::Corrupt);
    let (result, _) = run.fetch(&run.plan());
    result.unwrap();
    assert_eq!(
        run.installed("models/gen-small.gguf").unwrap(),
        run.fixture.small.bytes
    );
    assert_eq!(run.server.requests_for("gen-small.gguf.part2").len(), 2);
}

#[test]
fn a_part_that_keeps_arriving_corrupt_fails_with_a_clear_message_and_installs_nothing() {
    let run = Run::new();
    for _ in 0..4 {
        run.server.fault("embed.gguf.part1", Fault::Corrupt);
    }
    let (result, _) = run.fetch(&run.plan());
    let error = result.unwrap_err();
    assert_eq!(
        error,
        DeliveryError::ChecksumMismatch {
            file: "models/embed.gguf".into()
        }
    );
    assert!(error.to_string().contains("damaged"), "{error}");
    assert!(run.installed("models/embed.gguf").is_none());
}

#[test]
fn a_damaged_installed_file_is_replaced() {
    let run = Run::new();
    let path = run.folder().model_path("gen-small.gguf");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"not the model").unwrap();
    let plan = run.plan();
    assert!(plan.files.iter().any(|f| f.path == "models/gen-small.gguf"));
    let (result, _) = run.fetch(&plan);
    result.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), run.fixture.small.bytes);
}

#[test]
fn a_missing_asset_fails_with_the_status_and_a_readable_message() {
    let run = Run::new();
    run.server.fault("embed.gguf.part1", Fault::Status(404));
    let (result, _) = run.fetch(&run.plan());
    let error = result.unwrap_err();
    match &error {
        DeliveryError::Http { url, status } => {
            assert_eq!(*status, 404);
            assert!(url.ends_with("/releases/embed.gguf.part1"));
        }
        other => panic!("expected an HTTP error, got {other:?}"),
    }
    assert!(error.to_string().contains("404"), "{error}");
}

#[test]
fn an_empty_body_uses_up_attempts_instead_of_retrying_forever() {
    let run = Run::new();
    for _ in 0..10 {
        run.server.fault("gen-small.gguf.part1", Fault::EmptyBody);
    }
    let error = run
        .downloader()
        .attempts(3)
        .fetch(&run.plan(), &mut |_| {}, &Cancel::new())
        .unwrap_err();
    assert!(matches!(error, DeliveryError::Network { .. }), "{error:?}");
    assert_eq!(run.server.requests_for("gen-small.gguf.part1").len(), 3);
    assert!(run.installed("models/gen-small.gguf").is_none());
}

#[test]
fn a_restart_that_never_gets_past_what_is_on_disk_uses_up_attempts() {
    let run = Run::new();
    run.server
        .fault("gen-small.gguf.part1", Fault::DropAfter(30_000));
    for _ in 0..10 {
        run.server
            .fault("gen-small.gguf.part1", Fault::RestartDropAfter(30_000));
    }
    let error = run
        .downloader()
        .attempts(3)
        .fetch(&run.plan(), &mut |_| {}, &Cancel::new())
        .unwrap_err();
    assert!(matches!(error, DeliveryError::Network { .. }), "{error:?}");
    assert_eq!(
        run.server.requests_for("gen-small.gguf.part1").len(),
        4,
        "the first drop was progress; the three restarts to the same point were not"
    );
}

#[test]
fn an_unreachable_server_fails_after_retrying() {
    let run = Run::new();
    // Nothing listens on port 9 (discard) on the loopback interface.
    let downloader = Downloader::new("http://127.0.0.1:9/releases", run.folder(), run.cache())
        .retry_wait(Duration::from_millis(5))
        .attempts(2);
    let error = downloader
        .fetch(&run.plan(), &mut |_| {}, &Cancel::new())
        .unwrap_err();
    assert!(matches!(error, DeliveryError::Network { .. }), "{error:?}");
    assert!(error.to_string().contains("internet"), "{error}");
}

#[test]
fn without_a_download_address_nothing_is_fetched() {
    let run = Run::new();
    let downloader = Downloader::new("", run.folder(), run.cache());
    let error = downloader
        .fetch(&run.plan(), &mut |_| {}, &Cancel::new())
        .unwrap_err();
    assert_eq!(error, DeliveryError::NotConfigured);
    assert!(run.server.requests().is_empty());
}

#[test]
fn a_part_with_its_own_url_is_fetched_from_there() {
    let run = Run::new();
    let elsewhere = Server::start();
    elsewhere.put("mirror-embed", run.fixture.embedding.bytes.clone());
    let mut plan = run.plan();
    for file in &mut plan.files {
        if file.path == "models/embed.gguf" {
            file.parts[0].url = Some(format!("{}/mirror-embed", elsewhere.base_url));
        }
    }
    let (result, _) = run.fetch(&plan);
    result.unwrap();
    assert_eq!(elsewhere.requests_for("mirror-embed").len(), 1);
    assert!(run.server.requests_for("embed.gguf.part1").is_empty());
}
