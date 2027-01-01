//! The background refresh and lore search over the fake backend: backfill with progress, the refresh delay
//! after an edit, yielding to foreground requests, model and GPU changes, and the keyword fallback.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use embeddings::{search, shared_embedding_model, FallbackReason, Progress, Refresher, SearchMode};
use inference::{Ai, AiState, Cancel, FakeBackend, GenerateRequest, Gpu, Message};
use tempfile::TempDir;
use world_engine::{
    create_node, create_world, embedding_progress, parse_model_tiers, save_card, stale_embeddings,
    CardContent, KnownByContent, KnownByScope, ModelTiers, SecretEntry,
};

const MIB: u64 = 1024 * 1024;
const DELAY: Duration = Duration::from_millis(400);

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

fn model() -> String {
    shared_embedding_model(&tiers()).unwrap()
}

fn rtx() -> Gpu {
    FakeBackend::gpu(
        1,
        "NVIDIA GeForce RTX 5060 Laptop GPU",
        7899 * MIB,
        7131 * MIB,
        false,
    )
}

fn second_gpu() -> Gpu {
    FakeBackend::gpu(2, "Second Discrete GPU", 8192 * MIB, 7600 * MIB, false)
}

fn tiny_gpu() -> Gpu {
    FakeBackend::gpu(0, "Intel(R) UHD Graphics", 4096 * MIB, 1800 * MIB, true)
}

struct Rig {
    dir: TempDir,
    fake: Arc<FakeBackend>,
    ai: Arc<Ai>,
    world: PathBuf,
}

fn rig(devices: Vec<Gpu>, titles: &[&str]) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(FakeBackend::new(devices));
    let ai = Arc::new(Ai::new(
        fake.clone(),
        tiers(),
        dir.path().join("ai-settings.json"),
    ));
    ai.start();
    let world = dir.path().join("campaign.world");
    create_world(&world, "Eldermarch").unwrap();
    for title in titles {
        let id = create_node(&world, title).unwrap().id;
        set_hook(&world, id, title, &format!("The hook of {title}"));
    }
    Rig {
        dir,
        fake,
        ai,
        world,
    }
}

fn set_hook(world: &Path, id: i64, title: &str, hook: &str) {
    save_card(
        world,
        id,
        CardContent {
            title: title.into(),
            hook: hook.into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
}

/// A refresher that records every progress it announces.
fn refresher(rig: &Rig, model: &str) -> (Refresher, Arc<Mutex<Vec<Progress>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let r = Refresher::new(rig.ai.clone(), model, DELAY, move |p| {
        log.lock().unwrap().push(p.clone())
    });
    (r, seen)
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn fully_embedded(r: &Refresher, nodes: usize) -> bool {
    r.progress()
        .is_some_and(|p| p.nodes == nodes && p.embedded == nodes && !p.backfilling)
}

fn embeds(fake: &FakeBackend) -> usize {
    fake.calls().iter().filter(|c| *c == "embed").count()
}

#[test]
fn opening_a_world_with_no_vectors_backfills_it_with_progress() {
    let rig = rig(vec![rtx()], &["Harasia", "Duke Arvel", "The Gilded Flagon"]);
    let (r, seen) = refresher(&rig, &model());
    let before = embeds(&rig.fake);

    r.open(&rig.world);
    wait_for("the backfill", || fully_embedded(&r, 3));

    assert_eq!(embeds(&rig.fake), before + 3, "one vector per Node");
    assert!(stale_embeddings(&rig.world, &model()).unwrap().is_empty());
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.iter().any(|p| p.backfilling && p.embedded < p.nodes),
        "the backfill was announced while it ran: {seen:?}"
    );
    let counts: Vec<usize> = seen
        .iter()
        .filter(|p| p.backfilling)
        .map(|p| p.embedded)
        .collect();
    assert!(
        counts.windows(2).all(|w| w[0] <= w[1]),
        "progress only goes up: {counts:?}"
    );
    for done in 0..3 {
        assert!(counts.contains(&done), "no step at {done}: {counts:?}");
    }
    assert!(seen.iter().all(|p| p.ai_ready && p.world == rig.world));
}

#[test]
fn an_edited_node_is_embedded_again_after_the_refresh_delay_not_before() {
    let rig = rig(vec![rtx()], &["Harasia", "Duke Arvel"]);
    let (r, _) = refresher(&rig, &model());
    r.open(&rig.world);
    wait_for("the backfill", || fully_embedded(&r, 2));
    let before = embeds(&rig.fake);

    let edited = Instant::now();
    set_hook(&rig.world, 1, "Harasia", "A walled city on the river");
    std::thread::sleep(DELAY / 2);
    assert_eq!(
        embeds(&rig.fake),
        before,
        "nothing is embedded while the edit is fresh"
    );
    assert_eq!(stale_embeddings(&rig.world, &model()).unwrap().len(), 1);

    wait_for("the refresh", || {
        stale_embeddings(&rig.world, &model()).unwrap().is_empty()
    });
    assert!(
        edited.elapsed() >= DELAY,
        "refreshed after {:?}",
        edited.elapsed()
    );
    assert_eq!(
        embeds(&rig.fake),
        before + 1,
        "only the edited Node's vector was made"
    );
    assert!(r
        .progress()
        .is_some_and(|p| p.embedded == 2 && !p.backfilling));
}

#[test]
fn background_embedding_yields_to_a_foreground_request() {
    let titles: Vec<String> = (0..20).map(|i| format!("Node {i}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let rig = rig(vec![rtx()], &titles);
    rig.fake.set_embed_delay(Duration::from_millis(15));
    let (r, _) = refresher(&rig, &model());

    r.open(&rig.world);
    wait_for("the backfill to start", || embeds(&rig.fake) >= 3);
    let request = GenerateRequest::chat("chat", vec![Message::user("Who rules Harasia?")], 16);
    rig.ai
        .generate(&request, &mut |_| {}, &Cancel::new())
        .unwrap();

    wait_for("the backfill", || fully_embedded(&r, 20));

    let calls = rig.fake.calls();
    let at = calls.iter().position(|c| c == "generate:chat").unwrap();
    let embeds_after = calls[at..].iter().filter(|c| *c == "embed").count();
    assert!(
        embeds_after > 0,
        "the reply did not wait for the whole backfill (20 vectors): {calls:?}"
    );
}

#[test]
fn changing_the_gpu_does_not_re_embed() {
    let rig = rig(vec![rtx(), second_gpu()], &["Harasia", "Duke Arvel"]);
    let (r, _) = refresher(&rig, &model());
    r.open(&rig.world);
    wait_for("the backfill", || fully_embedded(&r, 2));
    let before = embeds(&rig.fake);

    let status = rig.ai.choose_gpu(&second_gpu().key);
    assert_eq!(status.state, AiState::Ready);
    std::thread::sleep(DELAY * 2);

    // The new GPU's first-run self-test embeds one string; no Node is embedded again.
    assert!(
        embeds(&rig.fake) <= before + 1,
        "{} embeds after {before}",
        embeds(&rig.fake)
    );
    assert!(stale_embeddings(&rig.world, &model()).unwrap().is_empty());
}

#[test]
fn a_different_embedding_model_backfills_the_world_again() {
    let rig = rig(vec![rtx()], &["Harasia", "Duke Arvel"]);
    {
        let (r, _) = refresher(&rig, &model());
        r.open(&rig.world);
        wait_for("the backfill", || fully_embedded(&r, 2));
    }
    let before = embeds(&rig.fake);

    let (r, seen) = refresher(&rig, "another-embedding-model");
    r.open(&rig.world);
    wait_for("the second backfill", || fully_embedded(&r, 2));

    assert_eq!(embeds(&rig.fake), before + 2);
    assert!(seen.lock().unwrap().iter().any(|p| p.backfilling));
}

#[test]
fn nothing_is_embedded_while_ai_is_off() {
    let rig = rig(vec![tiny_gpu()], &["Harasia"]);
    assert_eq!(rig.ai.status().state, AiState::Unavailable);
    let (r, _) = refresher(&rig, &model());

    r.open(&rig.world);
    wait_for("the first look", || r.progress().is_some());
    std::thread::sleep(DELAY);

    let p = r.progress().unwrap();
    assert!(!p.ai_ready && !p.backfilling, "{p:?}");
    assert_eq!((p.nodes, p.embedded), (1, 0));
    assert_eq!(embeds(&rig.fake), 0);
}

#[test]
fn closing_the_world_stops_the_refresh() {
    let titles: Vec<String> = (0..30).map(|i| format!("Node {i}")).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let rig = rig(vec![rtx()], &titles);
    rig.fake.set_embed_delay(Duration::from_millis(10));
    let (r, _) = refresher(&rig, &model());
    r.open(&rig.world);
    wait_for("the backfill to start", || embeds(&rig.fake) >= 2);

    r.close();
    std::thread::sleep(Duration::from_millis(100));
    let after_close = embeds(&rig.fake);
    std::thread::sleep(Duration::from_millis(300));

    assert_eq!(embeds(&rig.fake), after_close, "no embedding after close");
    assert!(r.progress().is_none());
    assert!(embedding_progress(&rig.world, &model()).unwrap().embedded < 30);
}

#[test]
fn without_ai_search_falls_back_to_keywords_over_titles_and_hooks() {
    let rig = rig(vec![tiny_gpu()], &["Harasia", "The Gilded Flagon"]);

    let result = search(&rig.ai, &model(), &rig.world, "where is the flagon").unwrap();

    assert_eq!(result.mode, SearchMode::Keyword);
    assert_eq!(result.fallback, Some(FallbackReason::AiUnavailable));
    assert_eq!(
        result.hits.first().map(|h| h.title.as_str()),
        Some("The Gilded Flagon")
    );
    assert!(result.hits.iter().all(|h| h.score.is_none()));
}

#[test]
fn before_anything_is_indexed_search_falls_back_to_keywords() {
    let rig = rig(vec![rtx()], &["Harasia"]);

    let result = search(&rig.ai, &model(), &rig.world, "Harasia").unwrap();

    assert_eq!(result.mode, SearchMode::Keyword);
    assert_eq!(result.fallback, Some(FallbackReason::NotIndexed));
}

#[test]
fn with_ai_and_an_index_search_is_by_meaning_and_finds_a_node_by_its_secret_and_its_public_text() {
    let rig = rig(vec![rtx()], &["Harasia"]);
    let duke = create_node(&rig.world, "Duke Arvel").unwrap().id;
    let content = CardContent {
        title: "Duke Arvel".into(),
        hook: "Lord of the river lands.".into(),
        secrets: vec![SecretEntry {
            id: None,
            text: "He poisoned queen Ysolde.".into(),
            known_by: KnownByContent {
                scope: KnownByScope::Nobody,
                being_hidden: false,
                knower_ids: vec![],
            },
        }],
        ..Default::default()
    };
    save_card(&rig.world, duke, content, None).unwrap();
    let (r, _) = refresher(&rig, &model());
    r.open(&rig.world);
    wait_for("the backfill", || fully_embedded(&r, 2));

    for question in [
        "Who poisoned queen Ysolde?",
        "Who is lord of the river lands?",
    ] {
        let found = search(&rig.ai, &model(), &rig.world, question).unwrap();

        assert_eq!(found.mode, SearchMode::Semantic);
        assert_eq!(found.fallback, None);
        assert_eq!(found.hits.first().map(|h| h.id), Some(duke), "{question}");
        assert!(found.hits.iter().all(|h| h.score.is_some()));
    }
}

#[test]
fn a_search_result_tells_the_ui_its_mode_its_fallback_and_its_hits() {
    let rig = rig(vec![rtx()], &["Harasia"]);
    let result = search(&rig.ai, &model(), &rig.world, "Harasia").unwrap();

    let wire = serde_json::to_value(&result).unwrap();
    let keys: Vec<&str> = wire
        .as_object()
        .unwrap()
        .keys()
        .map(|k| k.as_str())
        .collect();

    assert_eq!(keys, ["fallback", "hits", "mode"]);
}

/// Khazan, the DM's test World, end to end. Local only: set DM_WORLD_KHAZAN to the World file (the test works
/// on a copy). It runs over the fake backend, or over the real sidecar and models with DM_AI_REAL=1 and
/// DM_WORLD_AI_DIR set (as for crates/inference/tests/real_sidecar.rs). CI and scripts/check.sh skip it.
#[test]
fn khazan_backfills_end_to_end() {
    let Some(source) = std::env::var_os("DM_WORLD_KHAZAN").map(PathBuf::from) else {
        eprintln!("skipped: set DM_WORLD_KHAZAN to a copy of Khazan.world to run");
        return;
    };
    let mut rig = rig(vec![rtx()], &[]);
    if std::env::var("DM_AI_REAL").is_ok_and(|v| v == "1") {
        let folder = inference::ModelFolder::resolve(
            rig.dir.path(),
            std::env::var_os(inference::MODEL_FOLDER_ENV),
        );
        let backend = Arc::new(
            inference::SidecarBackend::new(
                folder,
                rig.dir.path().join("checksums.json"),
                tiers().backend("vulkan").unwrap(),
            )
            .unwrap(),
        );
        let ai = Arc::new(Ai::new(
            backend,
            tiers(),
            rig.dir.path().join("real-ai.json"),
        ));
        let status = ai.start();
        assert_eq!(status.state, AiState::Ready, "{status:#?}");
        rig.ai = ai;
    }
    let world = rig.dir.path().join("Khazan.world");
    std::fs::copy(&source, &world).unwrap();
    // Opening upgrades an older copy, which takes a Checkpoint first.
    world_engine::set_checkpoint_dir(&rig.dir.path().join("checkpoints"));
    world_engine::open_world(&world).unwrap();
    let nodes = embedding_progress(&world, &model()).unwrap().nodes;
    let (r, seen) = refresher(&rig, &model());

    let started = Instant::now();
    r.open(&world);
    wait_for("the Khazan backfill", || fully_embedded(&r, nodes));

    eprintln!(
        "Khazan: {nodes} Nodes backfilled in {:?}",
        started.elapsed()
    );
    assert!(stale_embeddings(&world, &model()).unwrap().is_empty());
    assert!(seen.lock().unwrap().iter().any(|p| p.backfilling));
    for query in [
        "Who rules the dwarves?",
        "Where can the party rest and drink?",
    ] {
        let result = search(&rig.ai, &model(), &world, query).unwrap();
        assert_eq!(result.mode, SearchMode::Semantic);
        let top: Vec<String> = result
            .hits
            .iter()
            .take(3)
            .map(|h| format!("{} ({:.3})", h.title, h.score.unwrap_or_default()))
            .collect();
        eprintln!("{query} -> {top:?}");
    }
    drop(r);
    rig.ai.shutdown();
}
