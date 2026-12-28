//! Who knows a secret never reaches the model (ADR 0034, decision 1), nor the log (ADR 0021): with secrets on the
//! assistant gets the text of every secret and no Known by list. One test: the log is process-wide.
use std::sync::Arc;

use diagnostics::{install_global, LogConfig, Logger};
use embeddings::{ask, lore_context, shared_embedding_model, AnswerKind, Conversation};
use inference::{Ai, Cancel, FakeBackend, Priority};
use world_engine::{
    create_node, create_world, list_labels, parse_model_tiers, set_node_labels, stale_embeddings,
    store_embedding, update_node, NodeContent, SecretContent, WORLD_RULES_LABEL,
};

/// A name and an id that can only come from a Known by list. The question shares no word with the name.
const KNOWER: &str = "Zorvath Kreel";
const KNOWER_ID: i64 = 987_654;
const QUESTION: &str = "Is Duke Perrin of the marches a changeling?";

fn assert_names_no_knower(text: &str, what: &str) {
    for leak in ["Zorvath", "Kreel", "987654"] {
        assert!(!text.contains(leak), "{what} contains {leak:?}: {text}");
    }
}

#[test]
fn no_known_by_list_reaches_the_lore_context_in_any_mode() {
    let dir = tempfile::tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path().join("logs"))).unwrap();
    install_global(logger.clone());
    let world = dir.path().join("campaign.world");
    create_world(&world, "Eldermarch").unwrap();
    let duke = create_node(&world, "Duke Perrin").unwrap().id;
    let rule = create_node(&world, "No spellcasting").unwrap().id;
    rusqlite::Connection::open(&world)
        .unwrap()
        .execute(
            "INSERT INTO nodes (id, title) VALUES (?1, ?2)",
            rusqlite::params![KNOWER_ID, KNOWER],
        )
        .unwrap();
    let labels = list_labels(&world).unwrap();
    let rules = labels.iter().find(|l| l.name == WORLD_RULES_LABEL).unwrap();
    set_node_labels(&world, rule, &[rules.id]).unwrap();
    for (id, title, hook, secrets) in [
        (
            duke,
            "Duke Perrin",
            "Lord of the marches.",
            ["He is a changeling.", "He gambles at night."],
        ),
        (
            rule,
            "No spellcasting",
            "Magic is not cast.",
            ["Relics are bones.", "The gods sleep."],
        ),
    ] {
        let secret = |text: &str| SecretContent {
            id: None,
            text: text.into(),
            knower_ids: vec![KNOWER_ID],
        };
        let content = NodeContent {
            title: title.into(),
            hook: hook.into(),
            secret_list: Some(secrets.map(secret).to_vec()),
            ..Default::default()
        };
        let saved = update_node(&world, id, content, None).unwrap();
        assert_eq!(saved.secret_list[1].knowers[0].title, KNOWER);
    }

    let tiers = parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let model = shared_embedding_model(&tiers).unwrap();
    let mib = 1024 * 1024;
    let gpu = FakeBackend::gpu(1, "RTX", 7899 * mib, 7131 * mib, false);
    let fake = Arc::new(FakeBackend::new(vec![gpu]));
    let ai = Ai::new(fake.clone(), tiers, dir.path().join("ai.json"));
    ai.start();
    for job in stale_embeddings(&world, &model).unwrap() {
        let vector = ai.embed(&job.text, Priority::Background).unwrap();
        let hash = &job.content_hash;
        store_embedding(&world, job.node_id, job.index, &model, hash, &vector).unwrap();
    }

    for include_secrets in [false, true] {
        let context = lore_context(&world, &[duke], include_secrets).unwrap();
        // The whole value, so a list in any field shows, and the Nodes an answer may cite.
        let whole = format!("{context:?} {:?}", context.citable());
        assert_names_no_knower(&whole, "the lore context");

        let conversation = Conversation {
            include_secrets,
            ..Conversation::default()
        };
        let answer = ask(
            &ai,
            &model,
            &world,
            &conversation,
            QUESTION,
            0.1,
            &mut |_| {},
            &Cancel::new(),
        )
        .unwrap();
        assert_ne!(answer.kind, AnswerKind::Keyword);
        assert_names_no_knower(&format!("{answer:?}"), "the answer");

        let request = fake.requests().pop().expect("the model was asked");
        let sent: String = request.messages.iter().map(|m| m.content.clone()).collect();
        assert_names_no_knower(&sent, "the prompt");
        for secret in [
            "He is a changeling.",
            "He gambles at night.",
            "Relics are bones.",
            "The gods sleep.",
        ] {
            assert_eq!(sent.contains(secret), include_secrets, "{secret}: {sent}");
        }
    }

    let log = std::fs::read_to_string(logger.current_path()).unwrap();
    assert!(log.contains("assistant_answer"), "{log}");
    assert_names_no_knower(&log, "the log");
    for secret in ["changeling", "gambles", "Relics", "gods sleep"] {
        assert!(!log.contains(secret), "the log contains {secret:?}: {log}");
    }
}
