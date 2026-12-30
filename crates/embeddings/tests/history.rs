//! Saved assistant conversations (ticket 10, ADR 0023): a conversation saved after an answer reopens as the
//! same value, its title is its first question, and one saved with the old secrets switch on or off opens like any other
//! (ADR 0034, amendment of 2026-12-30).
use embeddings::{
    delete_saved_conversation, list_saved_conversations, open_saved_conversation, save_chat,
    Answer, AnswerKind, ChatTurn, Citation, Conversation, TITLE_CHARS,
};
use serde_json::json;
use tempfile::TempDir;
use world_engine::{
    create_world, save_conversation, ConversationKind, ConversationRecord, EngineError,
};

fn world() -> (TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    (dir, path)
}

fn turn(question: &str, text: &str) -> ChatTurn {
    ChatTurn {
        question: question.into(),
        answer: Answer {
            kind: AnswerKind::Answer,
            text: text.into(),
            citations: vec![Citation {
                id: 1,
                title: "Eldermarch".into(),
            }],
            ..Answer::default()
        },
    }
}

#[test]
fn a_saved_conversation_reopens_as_the_same_value() {
    let (_dir, w) = world();
    let conversation = Conversation {
        turns: vec![
            turn("Who rules Eldermarch?", "The Duke [1]."),
            turn("And before him?", "His mother [1]."),
        ],
        ..Conversation::default()
    };

    let saved = save_chat(&w, None, &conversation).unwrap();

    assert_eq!(saved.title, "Who rules Eldermarch?");
    assert_eq!(saved.turns, 2);
    let opened = open_saved_conversation(&w, &saved.id).unwrap();
    assert_eq!(opened.summary, saved);
    assert_eq!(opened.conversation, conversation);
    assert_eq!(list_saved_conversations(&w).unwrap(), vec![saved]);
}

#[test]
fn a_long_first_question_is_cut_for_the_title() {
    let (_dir, w) = world();
    let question = format!("  Tell me   about {}", "the salt roads ".repeat(20));
    let conversation = Conversation {
        turns: vec![turn(&question, "Nothing.")],
        ..Conversation::default()
    };

    let saved = save_chat(&w, None, &conversation).unwrap();

    assert!(saved
        .title
        .starts_with("Tell me about the salt roads the salt roads"));
    assert!(saved.title.ends_with('…'));
    assert_eq!(saved.title.chars().count(), TITLE_CHARS + 1);
}

/// Stores a chat as an older version saved it: with its switch, and with whether each answer read secrets.
fn save_old_chat(world: &std::path::Path, switch: bool) -> String {
    let old_turn = |question: &str, text: &str, read: bool| {
        json!({
            "question": question,
            "answer": {
                "kind": "answer",
                "text": text,
                "citations": [{ "id": 1, "title": "Eldermarch" }],
                "sources": [],
                "hits": [],
                "fallback": null,
                "includeSecrets": read,
                "provisional": [],
                "cancelled": false,
            },
        })
    };
    let body = json!({
        "includeSecrets": switch,
        "turns": [
            old_turn("Where is the crown?", "Under Stonemere [1].", true),
            old_turn("Who guards it?", "Nobody [1].", false),
        ],
    });
    let record = ConversationRecord {
        kind: ConversationKind::Assistant,
        title: "Where is the crown?".into(),
        turns: 2,
        read_secrets: true,
        body: body.to_string(),
    };
    save_conversation(world, None, &record).unwrap().id
}

#[test]
fn a_chat_saved_with_the_switch_on_or_off_opens_whole_and_reads_secrets_from_then_on() {
    for switch in [true, false] {
        let (_dir, w) = world();
        let id = save_old_chat(&w, switch);

        let mut chat = open_saved_conversation(&w, &id).unwrap().conversation;

        assert_eq!(
            chat.turns,
            [
                turn("Where is the crown?", "Under Stonemere [1]."),
                turn("Who guards it?", "Nobody [1]."),
            ],
            "saved with the switch {switch}"
        );
        assert!(chat.include_secrets, "saved with the switch {switch}");

        // It continues under the same id, and nothing of the switch is saved again.
        chat.turns.push(turn("Since when?", "For a century [1]."));
        let saved = save_chat(&w, Some(&id), &chat).unwrap();
        assert_eq!((saved.id.as_str(), saved.turns), (id.as_str(), 3));
        assert_eq!(open_saved_conversation(&w, &id).unwrap().conversation, chat);
        let body = serde_json::to_string(&chat).unwrap();
        assert!(!body.to_lowercase().contains("secret"), "{body}");
    }
}

#[test]
fn a_deleted_conversation_cannot_be_opened() {
    let (_dir, w) = world();
    let conversation = Conversation {
        turns: vec![turn("Q", "A")],
        ..Conversation::default()
    };
    let saved = save_chat(&w, None, &conversation).unwrap();

    delete_saved_conversation(&w, &saved.id).unwrap();

    assert!(list_saved_conversations(&w).unwrap().is_empty());
    assert!(matches!(
        open_saved_conversation(&w, &saved.id),
        Err(EngineError::ConversationNotFound(_))
    ));
}

#[test]
fn an_onboarding_summary_is_not_an_assistant_chat() {
    let (_dir, w) = world();
    let summary = save_conversation(
        &w,
        None,
        &ConversationRecord {
            kind: ConversationKind::OnboardingSummary,
            title: "Conversational onboarding".into(),
            turns: 0,
            read_secrets: false,
            body: "{}".into(),
        },
    )
    .unwrap();

    assert!(list_saved_conversations(&w).unwrap().is_empty());
    assert!(matches!(
        open_saved_conversation(&w, &summary.id),
        Err(EngineError::ConversationNotFound(_))
    ));
}
