use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{
    create_node, create_world, get_node, list_nodes, open_world, update_node, EngineError,
    NodeContent, HOOK_LIMIT, TRAIT_NUDGE_THRESHOLD,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

#[test]
fn a_node_created_with_only_a_title_persists_after_reopening_the_world() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let created = create_node(&path, "The Old Inn").expect("create should succeed");
    open_world(&path).expect("the World should re-open");
    let reopened = get_node(&path, created.id).expect("the Node should still be there");

    assert_eq!(reopened.title, "The Old Inn");
    assert_eq!(reopened.hook, "");
    assert!(reopened.traits.is_empty());
    assert_eq!(reopened.secrets, "");
}

#[test]
fn a_new_world_has_no_nodes() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    assert!(list_nodes(&path).unwrap().is_empty());
}

#[test]
fn a_blank_title_is_rejected_when_creating_a_node() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = create_node(&path, "   ").unwrap_err();

    assert!(matches!(err, EngineError::InvalidTitle), "got {err:?}");
    assert!(list_nodes(&path).unwrap().is_empty());
}

fn traits(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn every_field_of_a_node_can_be_edited_and_the_edit_persists_after_reopening() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "The Old Inn").unwrap().id;

    let saved = update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn at Brackwater".into(),
            hook: "A smuggler's haunt with a cellar that floods at high tide.".into(),
            traits: traits(&["smells of tar", "creaking sign"]),
            secrets: "The innkeeper is the smugglers' paymaster.".into(),
        },
        None,
    )
    .expect("update should succeed");
    open_world(&path).unwrap();
    let reopened = get_node(&path, id).unwrap();

    assert_eq!(saved.title, "The Old Inn at Brackwater");
    assert_eq!(reopened, saved);
    assert_eq!(reopened.traits, traits(&["smells of tar", "creaking sign"]));
    assert_eq!(
        reopened.secrets,
        "The innkeeper is the smugglers' paymaster."
    );
    assert!(!reopened.stub);
}

#[test]
fn a_hook_of_exactly_the_limit_is_saved_and_counted_in_characters_not_bytes() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "Café").unwrap().id;
    let hook = "é".repeat(HOOK_LIMIT); // 200 characters, 400 bytes

    update_node(
        &path,
        id,
        NodeContent {
            title: "Café".into(),
            hook: hook.clone(),
            ..Default::default()
        },
        None,
    )
    .expect("a 200-character hook is within the limit");

    assert_eq!(get_node(&path, id).unwrap().hook, hook);
}

#[test]
fn a_hook_over_200_characters_is_rejected_and_the_node_keeps_its_previous_content() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "The Old Inn").unwrap().id;
    update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn".into(),
            hook: "Keep me".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let err = update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn".into(),
            hook: "x".repeat(HOOK_LIMIT + 1),
            ..Default::default()
        },
        None,
    )
    .unwrap_err();

    match err {
        EngineError::HookTooLong { length, limit } => {
            assert_eq!(length, HOOK_LIMIT + 1);
            assert_eq!(limit, HOOK_LIMIT);
        }
        other => panic!("expected HookTooLong, got {other:?}"),
    }
    assert_eq!(get_node(&path, id).unwrap().hook, "Keep me");
}

#[test]
fn more_than_five_traits_saves_and_raises_the_nudge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "The Old Inn").unwrap().id;
    let six = traits(&["a", "b", "c", "d", "e", "f"]);
    assert_eq!(six.len(), TRAIT_NUDGE_THRESHOLD + 1);

    let saved = update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn".into(),
            traits: six.clone(),
            ..Default::default()
        },
        None,
    )
    .expect("too many traits is a nudge, never an error");

    assert!(saved.over_trait_nudge);
    let reopened = get_node(&path, id).unwrap();
    assert_eq!(reopened.traits, six);
    assert!(reopened.over_trait_nudge);
}

#[test]
fn exactly_five_traits_does_not_raise_the_nudge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "The Old Inn").unwrap().id;

    let saved = update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn".into(),
            traits: traits(&["a", "b", "c", "d", "e"]),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    assert!(!saved.over_trait_nudge);
}

#[test]
fn blank_traits_are_dropped_and_titles_and_hooks_are_trimmed() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "The Old Inn").unwrap().id;

    let saved = update_node(
        &path,
        id,
        NodeContent {
            title: "  The Old Inn  ".into(),
            hook: "  Smoky.  ".into(),
            traits: traits(&["  ", "Brave", ""]),
            secrets: "   ".into(),
        },
        None,
    )
    .unwrap();

    assert_eq!(saved.title, "The Old Inn");
    assert_eq!(saved.hook, "Smoky.");
    assert_eq!(saved.traits, traits(&["Brave"]));
    assert_eq!(saved.secrets, "");
}

#[test]
fn a_blank_title_is_rejected_on_update_and_the_node_is_unchanged() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "The Old Inn").unwrap().id;

    let err = update_node(
        &path,
        id,
        NodeContent {
            title: " ".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap_err();

    assert!(matches!(err, EngineError::InvalidTitle), "got {err:?}");
    assert_eq!(get_node(&path, id).unwrap().title, "The Old Inn");
}

#[test]
fn two_nodes_with_the_same_title_coexist_as_separate_nodes() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let first = create_node(&path, "The Old Inn").unwrap();
    let second = create_node(&path, "The Old Inn").unwrap();

    assert_ne!(first.id, second.id);
    let all = list_nodes(&path).unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|n| n.title == "The Old Inn"));
}

#[test]
fn a_node_with_only_a_title_is_a_stub_until_any_content_is_added() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "The Old Inn").unwrap().id;
    assert!(get_node(&path, id).unwrap().stub);

    let with_hook = update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn".into(),
            hook: "Smoky.".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(!with_hook.stub);

    let with_traits = update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn".into(),
            traits: traits(&["Brave"]),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(!with_traits.stub);

    let with_secrets = update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn".into(),
            secrets: "Hidden.".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(!with_secrets.stub);
}

#[test]
fn a_node_goes_back_to_stub_when_its_content_is_cleared_and_whitespace_is_not_content() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "The Old Inn").unwrap().id;
    update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn".into(),
            hook: "Smoky.".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let cleared = update_node(
        &path,
        id,
        NodeContent {
            title: "The Old Inn".into(),
            hook: "   ".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    assert!(cleared.stub);
}

#[test]
fn updating_or_reading_a_missing_node_says_it_is_not_found() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let read = get_node(&path, 999).unwrap_err();
    let write = update_node(&path, 999, content("Ghost"), None).unwrap_err();

    assert!(
        matches!(read, EngineError::NodeNotFound(999)),
        "got {read:?}"
    );
    assert!(
        matches!(write, EngineError::NodeNotFound(999)),
        "got {write:?}"
    );
}

#[test]
fn a_world_from_schema_version_two_gets_nodes_after_it_is_opened() {
    checkpoints_configured();
    let dir = tempdir().unwrap();
    let path = dir.path().join("Ticket Two.world");
    {
        // Exactly what ticket 02 wrote: a meta table at schema version 2, no Nodes.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta (key, value) VALUES ('schema_version', '2'), ('name', 'Ticket Two');",
        )
        .unwrap();
    }

    let id = create_node(&path, "The Old Inn")
        .expect("a version 2 World should migrate and accept Nodes")
        .id;

    assert_eq!(open_world(&path).unwrap().schema_version, 8);
    assert_eq!(get_node(&path, id).unwrap().title, "The Old Inn");
}

fn content(title: &str) -> NodeContent {
    NodeContent {
        title: title.to_string(),
        ..Default::default()
    }
}

/// Upgrades take a Checkpoint first, and refuse without a Checkpoint folder: point this test at a temp one.
fn checkpoints_configured() {
    static ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| tempfile::tempdir().unwrap());
    world_engine::set_checkpoint_dir(&root.path().join("checkpoints"));
}
