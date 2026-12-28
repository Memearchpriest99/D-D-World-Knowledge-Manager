//! What the search and the assistant leave in the log about a secret Node (ADR 0021, ADR 0034): ids and counts, never its
//! title, its text or who knows it, with secrets on and off. One test: the log is process-wide.
use std::sync::Arc;

use diagnostics::{install_global, LogConfig, Logger};
use embeddings::{ask, save_chat, search, shared_embedding_model, ChatTurn, Conversation};
use inference::{Ai, Cancel, FakeBackend, Priority};
use world_engine::{
    create_edge, create_node, create_world, list_labels, parse_model_tiers, set_node_knowers,
    set_node_labels, stale_embeddings, store_embedding, update_node, NodeContent,
};

#[test]
fn a_secret_node_is_logged_by_id_and_count_only() {
    let dir = tempfile::tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path().join("logs"))).unwrap();
    install_global(logger.clone());
    let world = dir.path().join("campaign.world");
    create_world(&world, "Eldermarch").unwrap();
    let duke = create_node(&world, "Duke Perrin").unwrap().id;
    let cult = create_node(&world, "The Quiet Hand").unwrap().id;
    let knower = create_node(&world, "Zorvath Kreel").unwrap().id;
    let content = NodeContent {
        title: "The Quiet Hand".into(),
        hook: "A cabal of poisoners.".into(),
        ..Default::default()
    };
    update_node(&world, cult, content, None).unwrap();
    let labels = list_labels(&world).unwrap();
    let secret = labels.iter().find(|l| l.name == "Secret").unwrap().id;
    set_node_labels(&world, cult, &[secret]).unwrap();
    set_node_knowers(&world, cult, &[knower]).unwrap();
    create_edge(&world, duke, cult, "bankrolls", false).unwrap();

    let tiers = parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let model = shared_embedding_model(&tiers).unwrap();
    let mib = 1024 * 1024;
    let gpu = FakeBackend::gpu(1, "RTX", 7899 * mib, 7131 * mib, false);
    let ai = Ai::new(
        Arc::new(FakeBackend::new(vec![gpu])),
        tiers,
        dir.path().join("ai.json"),
    );
    ai.start();
    for include_secrets in [false, true] {
        let mut conversation = Conversation {
            include_secrets,
            ..Conversation::default()
        };
        // First by keyword, since nothing is indexed yet, then by meaning.
        for _ in 0..2 {
            for question in ["Who are the poisoners?", "Who is Duke Perrin?"] {
                search(&ai, &model, &world, question, include_secrets).unwrap();
                let answer = ask(
                    &ai,
                    &model,
                    &world,
                    &conversation,
                    question,
                    0.1,
                    &mut |_| {},
                    &Cancel::new(),
                )
                .unwrap();
                conversation.turns.push(ChatTurn {
                    question: question.into(),
                    answer,
                });
            }
            for job in stale_embeddings(&world, &model).unwrap() {
                let vector = ai.embed(&job.text, Priority::Background).unwrap();
                let hash = &job.content_hash;
                store_embedding(&world, job.node_id, job.index, &model, hash, &vector).unwrap();
            }
        }
        save_chat(&world, None, &conversation).unwrap();
    }

    let log = std::fs::read_to_string(logger.current_path()).unwrap();
    for event in ["lore_search", "assistant_answer", "conversation_saved"] {
        assert!(log.contains(event), "no {event} line: {log}");
    }
    for leak in ["Quiet", "poisoners", "bankrolls", "Zorvath", "Perrin"] {
        assert!(!log.contains(leak), "the log contains {leak:?}: {log}");
    }
}
