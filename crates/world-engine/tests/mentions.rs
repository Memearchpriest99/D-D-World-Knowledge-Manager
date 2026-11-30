use std::path::{Path, PathBuf};

use rusqlite::Connection;
use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, delete_edge, delete_node, edges_of_node, get_node,
    list_stubs, open_world, rename_edge, set_node_text, update_node, EdgeDirection, EngineError,
    NodeContent, TextField,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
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

    let change = set_node_text(&path, king, TextField::Hook, &format!("Funds {}", mention(hand, "The Red Hand")))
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

    set_node_text(&path, king, TextField::Hook, &format!("{token} and {token}")).unwrap();
    set_node_text(&path, king, TextField::Trait(0), &format!("Pays {token}")).unwrap();
    let change = set_node_text(&path, king, TextField::Secrets, &token).unwrap();

    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1);
    assert!(change.created.is_empty(), "a second mention must not create another Edge");
}

#[test]
fn removing_a_mention_removes_its_edge_while_the_predicate_is_still_the_default() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    set_node_text(&path, king, TextField::Hook, &mention(hand, "The Red Hand")).unwrap();

    let change = set_node_text(&path, king, TextField::Hook, "Funds nobody in particular").unwrap();

    assert_eq!(change.removed.len(), 1);
    assert!(edges_of_node(&path, king).unwrap().is_empty());
}

#[test]
fn a_renamed_predicate_survives_removal_of_the_mention_text() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    set_node_text(&path, king, TextField::Hook, &mention(hand, "The Red Hand")).unwrap();
    let edge = edges_of_node(&path, king).unwrap()[0].edge.id;
    rename_edge(&path, edge, "secretly funds").unwrap();

    let change = set_node_text(&path, king, TextField::Hook, "").unwrap();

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
    set_node_text(&path, king, TextField::Hook, &token).unwrap();
    set_node_text(&path, king, TextField::Secrets, &token).unwrap();

    set_node_text(&path, king, TextField::Hook, "").unwrap();

    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1);
}

#[test]
fn a_manually_made_edge_is_never_removed_when_a_mention_of_the_same_node_goes() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    create_edge(&path, king, hand, "is mentioned", false).unwrap();
    let change = set_node_text(&path, king, TextField::Hook, &mention(hand, "The Red Hand")).unwrap();
    assert!(change.created.is_empty(), "the existing Edge already represents the mention");

    set_node_text(&path, king, TextField::Hook, "").unwrap();

    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1);
}

#[test]
fn a_node_mentioning_itself_creates_no_edge_but_keeps_its_text() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;

    let change = set_node_text(&path, king, TextField::Hook, &format!("Heir of {}", mention(king, "King Aldric"))).unwrap();

    assert!(change.created.is_empty());
    assert!(edges_of_node(&path, king).unwrap().is_empty());
    assert_eq!(get_node(&path, king).unwrap().hook, format!("Heir of {}", mention(king, "King Aldric")));
}

#[test]
fn renaming_the_target_updates_every_mention_of_it_and_keeps_the_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    set_node_text(&path, king, TextField::Hook, &format!("Funds {}", mention(hand, "The Red Hand"))).unwrap();
    set_node_text(&path, king, TextField::Secrets, &mention(hand, "The Red Hand")).unwrap();

    update_node(
        &path,
        hand,
        NodeContent { title: "The Crimson Hand".into(), ..Default::default() },
    )
    .unwrap();

    let card = get_node(&path, king).unwrap();
    assert_eq!(card.hook, format!("Funds {}", mention(hand, "The Crimson Hand")));
    assert_eq!(card.secrets, mention(hand, "The Crimson Hand"));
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
    set_node_text(&path, king, TextField::Hook, &format!("Funds {}.", mention(hand, "The Red Hand"))).unwrap();
    set_node_text(&path, king, TextField::Trait(0), &mention(hand, "The Red Hand")).unwrap();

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

    let saved = set_node_text(&path, king, TextField::Hook, &token);

    assert!(saved.is_ok(), "a 190-character title shown as a mention fits the 200 limit");
    let too_long = set_node_text(&path, king, TextField::Hook, &"x".repeat(201));
    assert!(matches!(too_long, Err(EngineError::HookTooLong { length: 201, .. })));
}

#[test]
fn a_stub_created_for_a_mention_is_listed_until_it_gets_content() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let mill = create_node(&path, "The Old Mill").unwrap().id;
    set_node_text(&path, king, TextField::Hook, &mention(mill, "The Old Mill")).unwrap();

    let stubs = list_stubs(&path).unwrap();
    assert_eq!(stubs.iter().map(|n| n.id).collect::<Vec<_>>(), vec![mill]);

    set_node_text(&path, mill, TextField::Hook, "A watermill on the Brack.").unwrap();
    assert!(list_stubs(&path).unwrap().is_empty());
}

#[test]
fn a_mention_text_change_for_a_missing_node_says_so() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = set_node_text(&path, 99, TextField::Hook, "Anything").unwrap_err();

    assert!(matches!(err, EngineError::NodeNotFound(99)), "got {err:?}");
}

#[test]
fn a_mention_of_a_deleted_node_does_not_create_an_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;

    let change = set_node_text(&path, king, TextField::Hook, &mention(77, "Ghost")).unwrap();

    assert!(change.created.is_empty());
    assert!(edges_of_node(&path, king).unwrap().is_empty());
}

#[test]
fn a_world_from_schema_version_five_gets_the_mention_flag_and_keeps_its_edges() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (king, hand) = (
        create_node(&path, "King Aldric").unwrap().id,
        create_node(&path, "The Red Hand").unwrap().id,
    );
    let edge = create_edge(&path, king, hand, "secretly funds", false).unwrap().id;
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "ALTER TABLE edges DROP COLUMN from_mention;
             UPDATE meta SET value = '5' WHERE key = 'schema_version';",
        )
        .unwrap();
    }

    assert_eq!(open_world(&path).unwrap().schema_version, 6);
    assert_eq!(edges_of_node(&path, king).unwrap().len(), 1, "the hand-made Edge survives the upgrade");

    delete_edge(&path, edge).unwrap();
    let change = set_node_text(&path, king, TextField::Hook, &mention(hand, "The Red Hand")).unwrap();

    assert_eq!(change.created.len(), 1, "mentions work on an upgraded World");
    assert_eq!(edges_of_node(&path, king).unwrap()[0].edge.predicate, "is mentioned");
}
