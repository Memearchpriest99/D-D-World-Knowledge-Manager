//! Saved assistant conversations (ticket 10, ADR 0023): a conversation saved after an answer reopens as the
//! same value, its title is its first question, and it is marked once any answer read DM Secrets.
use embeddings::{
    delete_saved_conversation, list_saved_conversations, open_saved_conversation, save_chat,
    Answer, AnswerKind, ChatTurn, Citation, Conversation, TITLE_CHARS,
};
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

fn turn(question: &str, text: &str, include_secrets: bool) -> ChatTurn {
    ChatTurn {
        question: question.into(),
        answer: Answer {
            kind: AnswerKind::Answer,
            text: text.into(),
            citations: vec![Citation {
                id: 1,
                title: "Eldermarch".into(),
            }],
            include_secrets,
            ..Answer::default()
        },
    }
}

#[test]
fn a_saved_conversation_reopens_as_the_same_value() {
    let (_dir, w) = world();
    let conversation = Conversation {
        include_secrets: false,
        turns: vec![
            turn("Who rules Eldermarch?", "The Duke [1].", false),
            turn("And before him?", "His mother [1].", false),
        ],
    };

    let saved = save_chat(&w, None, &conversation).unwrap();

    assert_eq!(saved.title, "Who rules Eldermarch?");
    assert_eq!(saved.turns, 2);
    assert!(!saved.read_secrets);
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
        include_secrets: false,
        turns: vec![turn(&question, "Nothing.", false)],
    };

    let saved = save_chat(&w, None, &conversation).unwrap();

    assert!(saved
        .title
        .starts_with("Tell me about the salt roads the salt roads"));
    assert!(saved.title.ends_with('…'));
    assert_eq!(saved.title.chars().count(), TITLE_CHARS + 1);
}

#[test]
fn a_conversation_is_marked_once_an_answer_read_secrets_even_after_the_toggle_is_off() {
    let (_dir, w) = world();
    let mut conversation = Conversation {
        include_secrets: true,
        turns: vec![turn("Where is the crown?", "Under Stonemere [1].", true)],
    };
    let saved = save_chat(&w, None, &conversation).unwrap();
    assert!(saved.read_secrets);

    conversation.include_secrets = false;
    conversation
        .turns
        .push(turn("Who guards it?", "Nobody [1].", false));
    let later = save_chat(&w, Some(&saved.id), &conversation).unwrap();

    assert!(later.read_secrets);
    let opened = open_saved_conversation(&w, &saved.id).unwrap();
    assert!(
        !opened.conversation.include_secrets,
        "the toggle reopens as it was left"
    );
}

#[test]
fn the_toggle_alone_does_not_mark_a_conversation() {
    let (_dir, w) = world();
    let conversation = Conversation {
        include_secrets: true,
        turns: vec![turn("Who rules?", "The Duke [1].", false)],
    };

    assert!(!save_chat(&w, None, &conversation).unwrap().read_secrets);
}

#[test]
fn a_deleted_conversation_cannot_be_opened() {
    let (_dir, w) = world();
    let conversation = Conversation {
        include_secrets: false,
        turns: vec![turn("Q", "A", false)],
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
