//! What the assistant leaves in the log (ADR 0021): ids, lengths and timings, never the question, the
//! context or the answer while verbose AI logging is off. One test: the log is process-wide.
use std::sync::Arc;

use diagnostics::{install_global, LogConfig, Logger};
use embeddings::{ask, shared_embedding_model, Conversation, ASSISTANT_KIND};
use inference::{Ai, Cancel, FakeBackend, Priority};
use serde_json::Value;
use world_engine::{
    create_node, create_world, parse_model_tiers, stale_embeddings, store_embedding, update_node,
    NodeContent, SecretContent,
};

#[test]
fn an_answer_is_logged_as_ids_lengths_and_timings_only() {
    let logs = tempfile::tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(logs.path())).unwrap();
    install_global(logger.clone());
    let dir = tempfile::tempdir().unwrap();
    let tiers = parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let model = shared_embedding_model(&tiers).unwrap();
    let mib = 1024 * 1024;
    let fake = Arc::new(FakeBackend::new(vec![FakeBackend::gpu(
        1,
        "RTX",
        7899 * mib,
        7131 * mib,
        false,
    )]));
    fake.set_reply(ASSISTANT_KIND, "Duke Arvel hides the crown [1].");
    let ai = Ai::new(fake.clone(), tiers, dir.path().join("ai.json"));
    ai.start();
    let world = dir.path().join("w.world");
    create_world(&world, "W").unwrap();
    let id = create_node(&world, "Duke Arvel").unwrap().id;
    let content = NodeContent {
        title: "Duke Arvel".into(),
        hook: "Keeper of the crown.".into(),
        secrets: vec![SecretContent {
            text: "Buried beneath Stonemere.".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    update_node(&world, id, content, None).unwrap();
    for job in stale_embeddings(&world, &model).unwrap() {
        let v = ai.embed(&job.text, Priority::Background).unwrap();
        store_embedding(
            &world,
            job.node_id,
            job.index,
            &model,
            &job.content_hash,
            &v,
        )
        .unwrap();
    }
    let conversation = Conversation {
        include_secrets: true,
        ..Conversation::default()
    };

    ask(
        &ai,
        &model,
        &world,
        &conversation,
        "Where is the crown buried?",
        0.1,
        &mut |_| {},
        &Cancel::new(),
    )
    .unwrap();

    let text = std::fs::read_to_string(logger.current_path()).unwrap();
    let line: Value = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|l| l["event"] == "assistant_answer")
        .expect("an assistant_answer line");
    assert_eq!(line["kind"], "answer");
    assert_eq!(line["include_secrets"], true);
    assert_eq!(line["question_chars"], 26);
    assert_eq!(line["sources"], serde_json::json!([id]));
    assert_eq!(line["cited"], serde_json::json!([id]));
    assert!(line["ms"].is_u64() && line["answer_chars"].is_u64());
    for lore in ["crown buried", "hides the crown", "Stonemere", "Duke Arvel"] {
        assert!(!text.contains(lore), "the log holds {lore:?}");
    }
}
