//! Mentions (ADR 0005): an @ mention creates, keeps and removes its default Edge, and follows renames and deletes.
mod support;

use std::path::{Path, PathBuf};

use support::as_list;
use world_engine::CURRENT_SCHEMA_VERSION;

use rusqlite::Connection;
use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, delete_edge, delete_node, edges_of_node, get_node,
    list_nodes, list_stubs, open_world, rename_edge, set_node_text, update_node,
    visible_hook_length, EdgeDirection, EngineError, NodeContent, SecretContent, TextField,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

/// Saves the Node's secrets as this list, with its title, hook and traits as they are.
fn save_secrets(path: &Path, id: i64, secrets: Vec<SecretContent>) {
    let card = get_node(path, id).unwrap();
    let content = NodeContent {
        title: card.title,
        hook: card.hook,
        traits: card.traits,
        secrets,
    };
    update_node(path, id, content, None).unwrap();
}

/// A secret that is new to the list.
fn secret(text: &str) -> SecretContent {
    SecretContent {
        text: text.into(),
        ..Default::default()
    }
}

/// The token the autocomplete writes into a field: a mention of Node `id`, shown as `title`.
fn mention(id: i64, title: &str) -> String {
    format!("@[{title}](node:{id})")
}

#[test]
fn a_mention_in_a_hook_creates_a_default_predicate_edge_to_the_mentioned_node() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;

    let change = set_node_text(
        &path,
        king,
        TextField::Hook,
        &format!("Funds {}", mention(hand, "The Red Hand")),
        None,
    )
    .expect("text change should succeed");

    assert_eq!(change.created.len(), 1);
    let edges = edges_of_node(&path, king).unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].edge.predicate, "is mentioned");
    assert_eq!(edges[0].direction, EdgeDirection::Outgoing);
    assert_eq!(edges[0].other_id, hand);
}

#[test]
fn repeated_mentions_of_one_node_create_only_one_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let token = mention(hand, "The Red Hand");

    set_node_text(
        &path,
        king,
        TextField::Hook,
        &format!("{token} and {token}"),
        None,
    )
    .unwrap();
    set_node_text(
        &path,
        king,
        TextField::Trait(0),
        &format!("Pays {token}"),
        None,
    )
    .unwrap();
    save_secrets(&path, king, vec![secret(&token)]);

    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1);
}

#[test]
fn removing_a_mention_removes_its_edge_while_the_predicate_is_still_the_default() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    set_node_text(
        &path,
        king,
        TextField::Hook,
        &mention(hand, "The Red Hand"),
        None,
    )
    .unwrap();

    let change = set_node_text(
        &path,
        king,
        TextField::Hook,
        "Funds nobody in particular",
        None,
    )
    .unwrap();

    assert_eq!(change.removed.len(), 1);
    assert!(edges_of_node(&path, king).unwrap().is_empty());
}

#[test]
fn a_renamed_predicate_survives_removal_of_the_mention_text() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    set_node_text(
        &path,
        king,
        TextField::Hook,
        &mention(hand, "The Red Hand"),
        None,
    )
    .unwrap();
    let edge = edges_of_node(&path, king).unwrap()[0].edge.id;
    rename_edge(&path, edge, "secretly funds").unwrap();

    let change = set_node_text(&path, king, TextField::Hook, "", None).unwrap();

    assert!(change.removed.is_empty());
    let edges = edges_of_node(&path, king).unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].edge.predicate, "secretly funds");
}

#[test]
fn a_mention_still_present_in_another_field_keeps_the_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let token = mention(hand, "The Red Hand");
    set_node_text(&path, king, TextField::Hook, &token, None).unwrap();
    save_secrets(&path, king, vec![secret(&token)]);

    set_node_text(&path, king, TextField::Hook, "", None).unwrap();

    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1);
}

#[test]
fn a_manually_made_edge_is_never_removed_when_a_mention_of_the_same_node_goes() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    create_edge(&path, king, hand, "is mentioned", false).unwrap();
    let change = set_node_text(
        &path,
        king,
        TextField::Hook,
        &mention(hand, "The Red Hand"),
        None,
    )
    .unwrap();
    assert!(
        change.created.is_empty(),
        "the existing Edge already represents the mention"
    );

    set_node_text(&path, king, TextField::Hook, "", None).unwrap();

    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1);
}

#[test]
fn a_node_mentioning_itself_creates_no_edge_but_keeps_its_text() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;

    let change = set_node_text(
        &path,
        king,
        TextField::Hook,
        &format!("Heir of {}", mention(king, "King Aldric")),
        None,
    )
    .unwrap();

    assert!(change.created.is_empty());
    assert!(edges_of_node(&path, king).unwrap().is_empty());
    assert_eq!(
        get_node(&path, king).unwrap().hook,
        format!("Heir of {}", mention(king, "King Aldric"))
    );
}

#[test]
fn renaming_the_target_updates_every_mention_of_it_and_keeps_the_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    set_node_text(
        &path,
        king,
        TextField::Hook,
        &format!("Funds {}", mention(hand, "The Red Hand")),
        None,
    )
    .unwrap();
    save_secrets(&path, king, vec![secret(&mention(hand, "The Red Hand"))]);

    update_node(
        &path,
        hand,
        NodeContent {
            title: "The Crimson Hand".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let card = get_node(&path, king).unwrap();
    assert_eq!(
        card.hook,
        format!("Funds {}", mention(hand, "The Crimson Hand"))
    );
    assert_eq!(card.secrets.len(), 1);
    assert_eq!(card.secrets[0].text, mention(hand, "The Crimson Hand"));
    let edges = edges_of_node(&path, king).unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].other_id, hand);
}

#[test]
fn deleting_the_target_turns_its_mentions_into_plain_text_and_removes_the_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    set_node_text(
        &path,
        king,
        TextField::Hook,
        &format!("Funds {}.", mention(hand, "The Red Hand")),
        None,
    )
    .unwrap();
    set_node_text(
        &path,
        king,
        TextField::Trait(0),
        &mention(hand, "The Red Hand"),
        None,
    )
    .unwrap();

    delete_node(&path, hand).unwrap();

    let card = get_node(&path, king).unwrap();
    assert_eq!(card.hook, "Funds The Red Hand.");
    assert_eq!(card.traits, vec!["The Red Hand".to_string()]);
    assert!(edges_of_node(&path, king).unwrap().is_empty());
}

#[test]
fn the_hook_limit_counts_what_the_mention_shows_not_its_stored_token() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let title = "T".repeat(190);
    let hand = create_node(&path, &title).unwrap().id;
    let token = mention(hand, &title);
    assert!(token.chars().count() > 200 && title.chars().count() <= 200);

    let saved = set_node_text(&path, king, TextField::Hook, &token, None);

    assert!(
        saved.is_ok(),
        "a 190-character title shown as a mention fits the 200 limit"
    );
    let too_long = set_node_text(&path, king, TextField::Hook, &"x".repeat(201), None);
    assert!(matches!(
        too_long,
        Err(EngineError::HookTooLong { length: 201, .. })
    ));
}

#[test]
fn a_stub_created_for_a_mention_is_listed_until_it_gets_content() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let mill = create_node(&path, "The Old Mill").unwrap().id;
    set_node_text(
        &path,
        king,
        TextField::Hook,
        &mention(mill, "The Old Mill"),
        None,
    )
    .unwrap();

    let stubs = list_stubs(&path).unwrap();
    assert_eq!(stubs.iter().map(|n| n.id).collect::<Vec<_>>(), vec![mill]);

    set_node_text(
        &path,
        mill,
        TextField::Hook,
        "A watermill on the Brack.",
        None,
    )
    .unwrap();
    assert!(list_stubs(&path).unwrap().is_empty());
}

#[test]
fn a_mention_text_change_for_a_missing_node_says_so() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = set_node_text(&path, 99, TextField::Hook, "Anything", None).unwrap_err();

    assert!(matches!(err, EngineError::NodeNotFound(99)), "got {err:?}");
}

#[test]
fn a_mention_of_a_deleted_node_does_not_create_an_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;

    let change = set_node_text(&path, king, TextField::Hook, &mention(77, "Ghost"), None).unwrap();

    assert!(change.created.is_empty());
    assert!(edges_of_node(&path, king).unwrap().is_empty());
}

#[test]
fn a_world_from_schema_version_five_gets_the_mention_flag_and_keeps_its_edges() {
    support::use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = support::frozen_world(dir.path(), "campaign", 5);
    let king = support::add_node(&path, "King Aldric");
    let hand = support::add_node(&path, "The Red Hand");
    let edge = support::add_edge(&path, king, hand, "secretly funds", false);

    assert_eq!(
        open_world(&path).unwrap().schema_version,
        CURRENT_SCHEMA_VERSION
    );
    assert_eq!(
        edges_of_node(&path, king).unwrap().len(),
        1,
        "the hand-made Edge survives the upgrade"
    );

    delete_edge(&path, edge).unwrap();
    let change = set_node_text(
        &path,
        king,
        TextField::Hook,
        &mention(hand, "The Red Hand"),
        None,
    )
    .unwrap();

    assert_eq!(
        change.created.len(),
        1,
        "mentions work on an upgraded World"
    );
    assert_eq!(
        edges_of_node(&path, king).unwrap()[0].edge.predicate,
        "is mentioned"
    );
}

#[test]
fn a_title_containing_the_mention_token_text_is_refused_and_nothing_is_saved() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let inn = create_node(&path, "The Old Inn").unwrap().id;

    let err = create_node(&path, "Mire](node:5)").expect_err("the token text cannot be in a title");
    assert!(matches!(err, EngineError::TitleContainsMentionToken));
    assert!(list_nodes(&path)
        .unwrap()
        .iter()
        .all(|n| n.title != "Mire](node:5)"));

    let renamed = NodeContent {
        title: "Old](node:9)".to_string(),
        ..Default::default()
    };
    let err = update_node(&path, inn, renamed, None)
        .expect_err("a rename cannot put the token text in a title");
    assert!(matches!(err, EngineError::TitleContainsMentionToken));
    assert_eq!(get_node(&path, inn).unwrap().title, "The Old Inn");
}

#[test]
fn a_damaged_trait_list_stops_a_rename_instead_of_wiping_the_bullets() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let inn = create_node(&path, "The Old Inn").unwrap().id;
    let king = create_node(&path, "King Aldric").unwrap().id;
    set_node_text(
        &path,
        king,
        TextField::Trait(0),
        &format!("Drinks at {}", mention(inn, "The Old Inn")),
        None,
    )
    .unwrap();
    // Damage the trait list on disk so it no longer parses as JSON, but still holds the mention.
    let damaged = format!(r#"["Drinks at @[The Old Inn](node:{inn})""#);
    Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE nodes SET traits = ?1 WHERE id = ?2",
            rusqlite::params![damaged, king],
        )
        .unwrap();

    let renamed = NodeContent {
        title: "The New Inn".to_string(),
        ..Default::default()
    };
    assert!(
        update_node(&path, inn, renamed, None).is_err(),
        "a damaged Node must stop the rename"
    );

    let raw: String = Connection::open(&path)
        .unwrap()
        .query_row(
            "SELECT traits FROM nodes WHERE id = ?1",
            rusqlite::params![king],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        raw, damaged,
        "the damaged bullets must be left exactly as they were"
    );
}

#[test]
fn the_hook_length_counts_what_a_mention_shows_not_its_stored_token() {
    let text = format!("Visit {} at dusk", mention(7, "The Far Isles"));
    assert_eq!(
        visible_hook_length(&text),
        "Visit The Far Isles at dusk".chars().count()
    );
}

#[test]
fn a_hand_deleted_mention_edge_stays_deleted_while_its_mention_is_unchanged() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let text = format!("Funds {}", mention(hand, "The Red Hand"));
    set_node_text(&path, king, TextField::Hook, &text, None).unwrap();
    let edge = edges_of_node(&path, king).unwrap()[0].edge.id;
    delete_edge(&path, edge).unwrap();

    let change = set_node_text(&path, king, TextField::Hook, &text, None).unwrap();
    assert!(change.created.is_empty());
    assert!(edges_of_node(&path, king).unwrap().is_empty());

    // A save of another field does not bring it back either.
    save_secrets(&path, king, vec![secret("plots")]);
    assert!(edges_of_node(&path, king).unwrap().is_empty());

    // update_node, the other text-saving path, does not either.
    let node = get_node(&path, king).unwrap();
    update_node(
        &path,
        king,
        NodeContent {
            title: node.title,
            hook: node.hook,
            traits: node.traits,
            secrets: as_list(&path, king),
        },
        None,
    )
    .unwrap();
    assert!(edges_of_node(&path, king).unwrap().is_empty());
}

#[test]
fn removing_then_re_adding_a_mention_recreates_its_edge_once() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let text = mention(hand, "The Red Hand");
    set_node_text(&path, king, TextField::Hook, &text, None).unwrap();
    let edge = edges_of_node(&path, king).unwrap()[0].edge.id;
    delete_edge(&path, edge).unwrap();

    set_node_text(&path, king, TextField::Hook, "", None).unwrap();
    let change = set_node_text(&path, king, TextField::Hook, &text, None).unwrap();

    assert_eq!(change.created.len(), 1);
    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1);
}

#[test]
fn undoing_a_hand_deletion_brings_the_edge_back_and_a_save_does_not_duplicate_it() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let text = mention(hand, "The Red Hand");
    set_node_text(&path, king, TextField::Hook, &text, None).unwrap();
    let edge = edges_of_node(&path, king).unwrap()[0].edge.id;
    delete_edge(&path, edge).unwrap();
    world_engine::undo(&path).unwrap();
    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1);

    set_node_text(&path, king, TextField::Hook, &text, None).unwrap();
    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1);
}

#[test]
fn the_hook_length_report_counts_a_mention_as_the_title_it_shows_and_carries_the_limit() {
    let report = world_engine::hook_length("The capital is @[Kessel](node:1).");
    assert_eq!(report.length, "The capital is Kessel.".chars().count());
    assert_eq!(report.limit, world_engine::HOOK_LIMIT);
    assert_eq!(
        serde_json::to_value(report).unwrap(),
        serde_json::json!({ "length": 22, "limit": 200 })
    );
}
