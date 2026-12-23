//! The real sidecar on this machine's GPU. Opt-in and local only: it needs a GPU, the llama.cpp build and
//! the models, so CI and scripts/check.sh skip it. Run it with
//!   DM_AI_REAL=1 DM_WORLD_AI_DIR=<model folder> cargo test -p inference --test real_sidecar -- --nocapture
//! The backends are the tier file's, as the app builds them, so the rules choose (CUDA, then Vulkan).
//! DM_AI_BACKEND_OVERRIDE=<id> writes the hidden developer override into the test's settings file, and
//! DM_AI_EXPECT_BACKEND=<id> asserts the backend the status names (ticket 09).
mod support;

use std::sync::Arc;
use std::time::Duration;

use inference::{
    Ai, AiState, Backend, Cancel, GenerateRequest, Message, ModelFolder, Priority, SidecarBackend,
    MODEL_FOLDER_ENV,
};

fn enabled() -> bool {
    std::env::var("DM_AI_REAL").is_ok_and(|v| v == "1")
}

#[test]
fn the_real_sidecar_loads_answers_streams_cancels_and_embeds() {
    if !enabled() {
        eprintln!("skipped: set DM_AI_REAL=1 to run against the real GPU");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let logger =
        diagnostics::Logger::open(diagnostics::LogConfig::new(dir.path().join("logs"))).unwrap();
    diagnostics::install_global(logger.clone());
    let folder = ModelFolder::resolve(dir.path(), std::env::var_os(MODEL_FOLDER_ENV));
    let tiers = support::tiers();
    let backends: Vec<Arc<dyn Backend>> = tiers
        .backends
        .iter()
        .map(|spec| {
            Arc::new(
                SidecarBackend::new(folder.clone(), dir.path().join("checksums.json"), spec)
                    .unwrap(),
            ) as Arc<dyn Backend>
        })
        .collect();
    let settings_file = dir.path().join("ai-settings.json");
    if let Ok(id) = std::env::var("DM_AI_BACKEND_OVERRIDE") {
        std::fs::write(&settings_file, format!("{{\"backendOverride\": \"{id}\"}}")).unwrap();
    }
    let ai = Ai::with_backends(backends, tiers, settings_file);
    for gpu in ai.picker() {
        eprintln!(
            "gpu {} index {} free {} MiB of {} MiB (measured {}) fits {:?}",
            gpu.gpu.name,
            gpu.gpu.index,
            gpu.gpu.free_bytes >> 20,
            gpu.gpu.device_local_bytes >> 20,
            gpu.gpu.free_measured,
            gpu.fits.as_ref().map(|t| &t.id)
        );
    }
    let started = std::time::Instant::now();
    let status = ai.start();
    eprintln!("start took {:?}: {status:#?}", started.elapsed());
    assert_eq!(status.state, AiState::Ready);
    if let Ok(expected) = std::env::var("DM_AI_EXPECT_BACKEND") {
        assert_eq!(status.backend.as_deref(), Some(expected.as_str()));
    }

    let request = GenerateRequest::chat(
        "chat",
        vec![
            Message::system("You are a terse assistant."),
            Message::user("Name three colours, one per line."),
        ],
        40,
    );
    let mut pieces = 0;
    let reply = ai
        .generate(&request, &mut |_| pieces += 1, &Cancel::new())
        .unwrap();
    eprintln!(
        "reply ({} tokens, first token {:?}, total {:?}): {:?}",
        reply.tokens, reply.first_token, reply.total, reply.text
    );
    assert!(pieces > 1);
    assert!(!reply.text.trim().is_empty());

    let cancel = Cancel::new();
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        c.cancel();
    });
    let long = GenerateRequest::chat(
        "chat",
        vec![Message::user("Write a long story about a dragon.")],
        2000,
    );
    let cancelled = ai.generate(&long, &mut |_| {}, &cancel).unwrap();
    eprintln!(
        "cancelled after {} tokens in {:?}",
        cancelled.tokens, cancelled.total
    );
    assert!(cancelled.cancelled);
    assert!(cancelled.total < Duration::from_secs(5));

    let schema = serde_json::json!({
        "type": "object",
        "properties": { "predicate": { "type": "string" } },
        "required": ["predicate"]
    });
    let proposal_request = GenerateRequest {
        kind: "proposal.predicate".into(),
        messages: vec![Message::user("King Aldric rules Khazan. Give a short predicate for the edge from King Aldric to Khazan.")],
        max_tokens: 40,
        json_schema: Some(schema),
        temperature: None,
    };
    #[derive(serde::Deserialize, Debug)]
    struct P {
        predicate: String,
    }
    let p: P = ai
        .propose(&proposal_request, |p: &P| {
            if p.predicate.trim().is_empty() {
                Err("empty".into())
            } else {
                Ok(())
            }
        })
        .unwrap();
    eprintln!("proposal: {p:?}");

    let vector = ai.embed("The Iron Hall", Priority::Background).unwrap();
    assert_eq!(vector.len(), 1024);

    // Every other GPU too, so each one's load is measured.
    for other in ai.picker().into_iter().filter(|d| !d.selected) {
        let status = ai.choose_gpu(&other.gpu.key);
        eprintln!(
            "on {}: {:?} {:?}",
            other.gpu.name, status.state, status.tier
        );
    }
    ai.shutdown();
    let log = std::fs::read_to_string(logger.current_path()).unwrap();
    for line in log.lines().filter(|l| {
        [
            "\"ai_loaded\"",
            "\"model_load\"",
            "\"ai_generation\"",
            "\"ai_self_test\"",
            "\"ai_backend\"",
            "\"ai_plan\"",
        ]
        .iter()
        .any(|e| l.contains(e))
    }) {
        eprintln!("{line}");
    }
}
