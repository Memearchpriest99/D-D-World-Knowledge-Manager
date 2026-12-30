//! Who knows a secret stays out of the vectors, the keyword search and the Session Log prompt (ADR 0034, amendment of
//! 2026-12-30). The pinned World Rules of the Lore Assistant do say it. The lore context's own tests are
//! `crates/embeddings/tests/knowledge_levels.rs`.
mod support;

use std::path::{Path, PathBuf};

use support::links::hidden_by;
use support::open;
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_node, create_world, edges_of_node, get_node, keyword_search, list_labels,
    pinned_context, pinned_context_without_secret_texts, rename_edge, session_ai_request,
    set_node_known_by, set_node_labels, stale_embeddings, update_node, NodeContent, SecretContent,
    SESSION_LOG_LABEL, WORLD_RULES_LABEL,
};

/// A name and an id that can only come from a Known by list.
const KNOWER: &str = "Zorvath Kreel";
const KNOWER_ID: i64 = 987_654;
const SECRET: &str = "Magic is a changeling's lie.";

/// "No spellcasting" is a World Rule with a hook and two secrets, both known by the knower. No text names him.
struct World {
    _dir: TempDir,
    path: PathBuf,
    rule: i64,
}

fn set_label(path: &Path, id: i64, name: &str) {
    let labels = list_labels(path).unwrap();
    let label = labels.iter().find(|l| l.name == name).unwrap().id;
    set_node_labels(path, id, &[label]).unwrap();
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let rule = create_node(&path, "No spellcasting").unwrap().id;
    open(&path)
        .execute(
            "INSERT INTO nodes (id, title) VALUES (?1, ?2)",
            rusqlite::params![KNOWER_ID, KNOWER],
        )
        .unwrap();
    set_label(&path, rule, WORLD_RULES_LABEL);
    let secret = |text: &str| SecretContent {
        id: None,
        text: text.into(),
        knower_ids: vec![KNOWER_ID],
    };
    let content = NodeContent {
        title: "No spellcasting".into(),
        hook: "Magic is not cast.".into(),
        secrets: vec![secret(SECRET), secret("Relics are bones.")],
        ..Default::default()
    };
    let saved = update_node(&path, rule, content, None).unwrap();
    let known_by = saved.secrets[1].known_by.as_ref().unwrap();
    assert_eq!(known_by.knowers[0].title, KNOWER);
    World {
        _dir: dir,
        path,
        rule,
    }
}

fn assert_names_no_knower(text: &str, what: &str) {
    for leak in ["Zorvath", "Kreel", "987654"] {
        assert!(!text.contains(leak), "{what} contains {leak:?}: {text}");
    }
}

#[test]
fn no_vector_text_names_who_knows_a_secret() {
    let w = world();
    let jobs = stale_embeddings(&w.path, "model").unwrap();

    let of_rule: Vec<_> = jobs.iter().filter(|j| j.node_id == w.rule).collect();
    assert_eq!(of_rule.len(), 1);
    let text = &of_rule[0].text;
    assert_names_no_knower(text, "the vector text");
    for secret in [SECRET, "Relics are bones."] {
        assert!(text.contains(secret), "{text}");
    }
}

#[test]
fn only_the_pinned_rules_with_secret_texts_name_who_knows_them() {
    let w = world();

    let text = pinned_context(&w.path, 10_000).unwrap().text;
    let known = format!("DM Secrets (secret, hidden by {KNOWER} [{KNOWER_ID}]): {SECRET}");
    assert!(text.contains(&known), "{text}");

    let short = pinned_context_without_secret_texts(&w.path, 10_000).unwrap();
    assert_names_no_knower(
        &format!("{short:?}"),
        "the pinned rules without secret texts",
    );
    assert!(!short.text.contains(SECRET), "{}", short.text);
}

#[test]
fn keyword_search_finds_no_node_by_its_secrets_or_by_who_knows_them() {
    let w = world();
    let found = |query: &str| -> Vec<i64> {
        keyword_search(&w.path, query, 10)
            .unwrap()
            .iter()
            .map(|h| h.id)
            .collect()
    };

    assert_eq!(found("Zorvath"), [KNOWER_ID], "only the Node itself");
    assert!(found("changeling").is_empty());
}

#[test]
fn a_session_prompt_has_no_secret_text_and_no_known_by_list() {
    let w = world();
    let relic = create_node(&w.path, "Relic").unwrap().id;
    let session = create_node(&w.path, "Session 1").unwrap().id;
    set_label(&w.path, session, SESSION_LOG_LABEL);
    let content = NodeContent {
        title: "Session 1".into(),
        traits: vec![format!(
            "@[No spellcasting](node:{}) broke @[Relic](node:{relic}).",
            w.rule
        )],
        ..Default::default()
    };
    update_node(&w.path, session, content, None).unwrap();

    let prompt = session_ai_request(&w.path, session)
        .unwrap()
        .expect("a pair to ask about")
        .prompt;

    assert!(prompt.contains("No spellcasting"), "{prompt}");
    assert_names_no_knower(&prompt, "the session prompt");
    for secret in [SECRET, "changeling", "bones"] {
        assert!(!prompt.contains(secret), "{prompt}");
    }
    assert_eq!(get_node(&w.path, w.rule).unwrap().secrets.len(), 2);
}

/// The kinds the test above leaves out: a secret on the log itself, who knows a Secret Node, and who knows a secret link.
/// The titles of the Secret Node and of the link's other end may be there (spec, Decision 7).
#[test]
fn session_ai_request_never_sends_secret_text_or_a_known_by_list() {
    let w = world();
    let known = |text: String| SecretContent {
        id: None,
        text,
        knower_ids: vec![KNOWER_ID],
    };
    let relic = create_node(&w.path, "Relic").unwrap().id;
    let cult = create_node(&w.path, "The Cult").unwrap().id;
    set_node_known_by(&w.path, cult, hidden_by(&[KNOWER_ID])).unwrap();
    let content = NodeContent {
        title: "The Cult".into(),
        secrets: vec![known(format!(
            "It feeds the @[Relic](node:{relic}) with blood."
        ))],
        ..Default::default()
    };
    update_node(&w.path, cult, content, None).unwrap();
    // A renamed secret link is one of the Cult's current Edges, so the prompt lists it.
    let link = edges_of_node(&w.path, cult).unwrap()[0].edge.id;
    assert!(rename_edge(&w.path, link, "secretly tends").unwrap().secret);
    let session = create_node(&w.path, "Session 1").unwrap().id;
    set_label(&w.path, session, SESSION_LOG_LABEL);
    let content = NodeContent {
        title: "Session 1".into(),
        traits: vec![format!(
            "@[The Cult](node:{cult}) broke @[No spellcasting](node:{}).",
            w.rule
        )],
        secrets: vec![known(format!("The @[Relic](node:{relic}) was a forgery."))],
        ..Default::default()
    };
    update_node(&w.path, session, content, None).unwrap();

    let request = session_ai_request(&w.path, session)
        .unwrap()
        .expect("a pair to ask about");

    assert!(request.prompt.contains("The Cult secretly tends Relic"));
    let sent = format!("{}\n{}", request.prompt, request.schema);
    assert_names_no_knower(&sent, "the session request");
    for secret in ["blood", "forgery", SECRET, "bones"] {
        assert!(!sent.contains(secret), "{secret:?} is in {sent}");
    }
}
