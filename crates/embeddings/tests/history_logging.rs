//! What saving, opening and deleting conversations leave in the log (ADR 0021, 0023): counts, flags and
//! lengths, never a question, an answer or a title. One test: the log is process-wide.
use diagnostics::{install_global, LogConfig, Logger};
use embeddings::{
    delete_saved_conversation, list_saved_conversations, open_saved_conversation, save_chat,
    Answer, AnswerKind, ChatTurn, Conversation,
};
use serde_json::Value;
use world_engine::create_world;

#[test]
fn conversation_history_is_logged_without_its_text() {
    let logs = tempfile::tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(logs.path())).unwrap();
    install_global(logger.clone());
    let dir = tempfile::tempdir().unwrap();
    let world = dir.path().join("w.world");
    create_world(&world, "W").unwrap();
    let conversation = Conversation {
        include_secrets: true,
        turns: vec![ChatTurn {
            question: "Where is the Velvet Crown buried?".into(),
            answer: Answer {
                kind: AnswerKind::Answer,
                text: "Beneath Stonemere Abbey [1].".into(),
                include_secrets: true,
                ..Answer::default()
            },
        }],
    };

    let saved = save_chat(&world, None, &conversation).unwrap();
    save_chat(&world, Some(&saved.id), &conversation).unwrap();
    list_saved_conversations(&world).unwrap();
    open_saved_conversation(&world, &saved.id).unwrap();
    delete_saved_conversation(&world, &saved.id).unwrap();

    let text = std::fs::read_to_string(logger.current_path()).unwrap();
    let lines: Vec<Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    let saves: Vec<&Value> = lines
        .iter()
        .filter(|l| l["event"] == "conversation_saved")
        .collect();
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[0]["new"], true);
    assert_eq!(saves[1]["new"], false);
    assert_eq!(saves[0]["turns"], 1);
    assert_eq!(saves[0]["read_secrets"], true);
    assert!(saves[0]["body_chars"].is_u64());
    assert!(lines.iter().any(|l| l["event"] == "conversation_opened"));
    assert!(lines.iter().any(|l| l["event"] == "conversation_deleted"));
    for lore in ["Velvet Crown", "Stonemere", "buried"] {
        assert!(!text.contains(lore), "the log holds {lore:?}");
    }
}
