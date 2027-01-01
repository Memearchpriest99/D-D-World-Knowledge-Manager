//! Who knows a fact reaches the model and never the log (ADR 0034, amendment of 2026-12-30, and ADR 0021): no level, no
//! knower and no secret text is logged. One test: the log is process-wide.
use std::sync::Arc;

use diagnostics::{install_global, LogConfig, Logger};
use embeddings::{ask, shared_embedding_model, AnswerKind, Conversation};
use inference::{Ai, Cancel, FakeBackend, Priority};
use world_engine::{
    create_edge, create_node, create_world, list_labels, parse_model_tiers, save_card,
    set_edge_known_by, set_node_known_by, set_node_labels, stale_embeddings, store_embedding,
    CardContent, KnownByContent, KnownByScope, SecretEntry, WORLD_RULES_LABEL,
};

/// A name and an id that can only come from a Known by list. The question shares no word with the name.
const KNOWER: &str = "Zorvath Kreel";
const KNOWER_ID: i64 = 987_654;
const QUESTION: &str = "Is Duke Perrin of the marches a changeling?";

#[test]
fn who_knows_a_fact_reaches_the_model_and_never_the_log() {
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
        let secret = |text: &str| SecretEntry {
            id: None,
            text: text.into(),
            known_by: KnownByContent {
                scope: KnownByScope::Some,
                being_hidden: true,
                knower_ids: vec![KNOWER_ID],
            },
        };
        let content = CardContent {
            title: title.into(),
            hook: hook.into(),
            secrets: secrets.map(secret).to_vec(),
            ..Default::default()
        };
        let saved = save_card(&world, id, content, None).unwrap();
        let known_by = saved.secrets[1].known_by.as_ref().unwrap();
        assert_eq!(known_by.knowers[0].title, KNOWER);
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
        store_embedding(&world, job.node_id, &model, hash, &vector).unwrap();
    }

    // The Duke is Little known, the rule Unknown, and an Edge and every secret are Secret.
    let choice = |scope, being_hidden, knower_ids: &[i64]| KnownByContent {
        scope,
        being_hidden,
        knower_ids: knower_ids.to_vec(),
    };
    let little_known = choice(KnownByScope::Some, false, &[KNOWER_ID]);
    set_node_known_by(&world, duke, little_known).unwrap();
    set_node_known_by(&world, rule, choice(KnownByScope::Nobody, false, &[])).unwrap();
    let edge = create_edge(&world, duke, rule, "breaks", false).unwrap().id;
    let secret = choice(KnownByScope::Some, true, &[KNOWER_ID]);
    set_edge_known_by(&world, edge, secret).unwrap();

    let answer = ask(
        &ai,
        &model,
        &world,
        &Conversation::default(),
        QUESTION,
        0.1,
        &mut |_| {},
        &Cancel::new(),
    )
    .unwrap();
    assert_ne!(answer.kind, AnswerKind::Keyword);

    let request = fake.requests().pop().expect("the model was asked");
    let sent: String = request.messages.iter().map(|m| m.content.clone()).collect();
    let knower = format!("{KNOWER} [{KNOWER_ID}]");
    assert_eq!(
        sent.matches(&format!("(secret, hidden by {knower})"))
            .count(),
        5,
        "four secrets and an Edge: {sent}"
    );
    assert!(sent.contains(&format!("(known only to {knower})")));
    assert!(sent.contains("No spellcasting (known to nobody in the World)"));
    for secret in [
        "He is a changeling.",
        "He gambles at night.",
        "Relics are bones.",
        "The gods sleep.",
    ] {
        assert!(sent.contains(secret), "{secret}: {sent}");
    }

    let log = std::fs::read_to_string(logger.current_path()).unwrap();
    assert!(log.contains("assistant_answer"), "{log}");
    for leak in [
        "Zorvath",
        "Kreel",
        "987654",
        "changeling",
        "gambles",
        "Relics",
    ] {
        assert!(!log.contains(leak), "the log contains {leak:?}: {log}");
    }
    for level in [
        "known only to",
        "hidden by",
        "known to nobody",
        "littleKnown",
        "knownBy",
        "known_by",
        "knowers",
    ] {
        assert!(!log.contains(level), "the log contains {level:?}: {log}");
    }
}
