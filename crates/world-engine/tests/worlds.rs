use std::fs;
use std::path::Path;

use tempfile::tempdir;
use world_engine::{
    create_world, default_world_path, open_world, recent_worlds, record_recent_world, EngineError,
};

const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";

fn bytes(path: &Path) -> Vec<u8> {
    fs::read(path).expect("file should be readable")
}

/// Builds a file exactly as schema version 1 (the ticket 01 format) wrote it.
fn write_v1_world(path: &Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         INSERT INTO meta (key, value) VALUES ('schema_version', '1');",
    )
    .unwrap();
}

fn write_meta_world(path: &Path, schema_version: &str) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(&format!(
        "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         INSERT INTO meta (key, value) VALUES ('schema_version', '{schema_version}');
         INSERT INTO meta (key, value) VALUES ('name', 'Broken');"
    ))
    .unwrap();
}

#[test]
fn create_world_writes_a_sqlite_file_at_schema_version_two_with_its_name() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");

    let info = create_world(&path, "Eldermarch").expect("create should succeed on a new path");

    assert_eq!(info.name, "Eldermarch");
    assert_eq!(info.schema_version, 8);
    assert!(
        bytes(&path).starts_with(SQLITE_MAGIC),
        "world file must be a SQLite database"
    );
}

#[test]
fn created_world_reopens_with_the_same_name_and_version() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    let created = create_world(&path, "Eldermarch").unwrap();

    let reopened = open_world(&path).expect("open should succeed");

    assert_eq!(reopened.name, created.name);
    assert_eq!(reopened.schema_version, 8);
    assert_eq!(reopened.path, path);
}

#[test]
fn create_world_refuses_an_existing_file_and_leaves_it_untouched() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    fs::write(&path, b"keep me").unwrap();

    let err = create_world(&path, "Eldermarch").unwrap_err();

    assert!(matches!(err, EngineError::AlreadyExists(_)), "got {err:?}");
    assert_eq!(bytes(&path), b"keep me");
}

#[test]
fn create_world_rejects_a_blank_name() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("blank.world");

    let err = create_world(&path, "   ").unwrap_err();

    assert!(matches!(err, EngineError::InvalidName), "got {err:?}");
    assert!(!path.exists());
}

#[test]
fn create_world_creates_missing_parent_folders() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a").join("b").join("campaign.world");

    create_world(&path, "Deep").expect("parent folders should be created");

    assert!(path.is_file());
}

#[test]
fn default_world_path_is_a_world_file_in_the_worlds_folder_of_the_data_dir() {
    let data = tempdir().unwrap();

    let path = default_world_path(data.path(), "The Dark Forest").unwrap();

    assert_eq!(
        path,
        data.path().join("worlds").join("The Dark Forest.world")
    );
}

#[test]
fn default_world_path_replaces_characters_that_are_not_valid_in_file_names() {
    let data = tempdir().unwrap();

    let path = default_world_path(data.path(), "Kings/Queens: a?b").unwrap();

    assert_eq!(path.parent().unwrap(), data.path().join("worlds"));
    let file = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(!file.contains(['/', ':', '?']), "file name was {file}");
}

#[test]
fn open_world_on_a_missing_file_says_not_found() {
    let dir = tempdir().unwrap();

    let err = open_world(&dir.path().join("nope.world")).unwrap_err();

    assert!(matches!(err, EngineError::NotFound(_)), "got {err:?}");
}

#[test]
fn opening_a_text_file_is_rejected_and_left_byte_for_byte_unchanged() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("notes.world");
    fs::write(&path, b"this is not a world, just my notes").unwrap();
    let before = bytes(&path);

    let err = open_world(&path).unwrap_err();

    assert!(matches!(err, EngineError::NotAWorld(_)), "got {err:?}");
    assert_eq!(bytes(&path), before);
}

#[test]
fn opening_another_sqlite_database_is_rejected_as_not_a_world_and_left_unchanged() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("recipes.world");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE recipes (name TEXT); INSERT INTO recipes VALUES ('soup');",
        )
        .unwrap();
    }
    let before = bytes(&path);

    let err = open_world(&path).unwrap_err();

    assert!(matches!(err, EngineError::NotAWorld(_)), "got {err:?}");
    assert_eq!(bytes(&path), before);
}

#[test]
fn opening_a_world_with_an_unreadable_schema_version_is_rejected_as_corrupt() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("damaged.world");
    write_meta_world(&path, "banana");
    let before = bytes(&path);

    let err = open_world(&path).unwrap_err();

    assert!(matches!(err, EngineError::CorruptWorld(_)), "got {err:?}");
    assert_eq!(bytes(&path), before);
}

#[test]
fn opening_a_world_from_a_newer_app_version_is_refused_and_left_unchanged() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("future.world");
    write_meta_world(&path, "99");
    let before = bytes(&path);

    let err = open_world(&path).unwrap_err();

    match err {
        EngineError::SchemaTooNew {
            found, supported, ..
        } => {
            assert_eq!(found, 99);
            assert_eq!(supported, 8);
        }
        other => panic!("expected SchemaTooNew, got {other:?}"),
    }
    assert_eq!(bytes(&path), before);
}

#[test]
fn opening_an_older_schema_version_migrates_it_to_the_current_one() {
    checkpoints_configured();
    let dir = tempdir().unwrap();
    let path = dir.path().join("Old Campaign.world");
    write_v1_world(&path);

    let info = open_world(&path).expect("a version 1 world should migrate on open");

    assert_eq!(info.schema_version, 8);
    assert_eq!(
        info.name, "Old Campaign",
        "unnamed v1 worlds take their file name"
    );
    let again = open_world(&path).unwrap();
    assert_eq!(again.schema_version, 8);
    assert_eq!(again.name, "Old Campaign");
}

#[test]
fn recent_worlds_is_empty_before_anything_is_opened() {
    let dir = tempdir().unwrap();

    let recent = recent_worlds(&dir.path().join("recent.json")).unwrap();

    assert!(recent.is_empty());
}

#[test]
fn recent_worlds_lists_opened_worlds_most_recent_first_without_duplicates() {
    let dir = tempdir().unwrap();
    let list = dir.path().join("recent.json");
    let a = create_world(&dir.path().join("a.world"), "A").unwrap();
    let b = create_world(&dir.path().join("b.world"), "B").unwrap();

    record_recent_world(&list, &a).unwrap();
    record_recent_world(&list, &b).unwrap();
    record_recent_world(&list, &a).unwrap();

    let names: Vec<String> = recent_worlds(&list)
        .unwrap()
        .into_iter()
        .map(|w| w.name)
        .collect();
    assert_eq!(names, vec!["A".to_string(), "B".to_string()]);
}

#[test]
fn recent_worlds_drops_worlds_whose_file_has_gone() {
    let dir = tempdir().unwrap();
    let list = dir.path().join("recent.json");
    let a = create_world(&dir.path().join("a.world"), "A").unwrap();
    let b = create_world(&dir.path().join("b.world"), "B").unwrap();
    record_recent_world(&list, &a).unwrap();
    record_recent_world(&list, &b).unwrap();
    fs::remove_file(&a.path).unwrap();

    let names: Vec<String> = recent_worlds(&list)
        .unwrap()
        .into_iter()
        .map(|w| w.name)
        .collect();

    assert_eq!(names, vec!["B".to_string()]);
}

#[test]
fn recent_worlds_keeps_at_most_ten_entries_newest_first() {
    let dir = tempdir().unwrap();
    let list = dir.path().join("recent.json");
    for i in 0..12 {
        let info = create_world(&dir.path().join(format!("w{i}.world")), &format!("W{i}")).unwrap();
        record_recent_world(&list, &info).unwrap();
    }

    let names: Vec<String> = recent_worlds(&list)
        .unwrap()
        .into_iter()
        .map(|w| w.name)
        .collect();

    assert_eq!(names.len(), 10);
    assert_eq!(names[0], "W11");
    assert_eq!(names[9], "W2");
}

#[test]
fn a_damaged_recent_list_is_treated_as_empty() {
    let dir = tempdir().unwrap();
    let list = dir.path().join("recent.json");
    fs::write(&list, b"{ not json").unwrap();

    let recent = recent_worlds(&list).expect("a damaged list must not stop the app starting");

    assert!(recent.is_empty());
}

/// Upgrades take a Checkpoint first, and refuse without a Checkpoint folder: point this test at a temp one.
fn checkpoints_configured() {
    static ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| tempfile::tempdir().unwrap());
    world_engine::set_checkpoint_dir(&root.path().join("checkpoints"));
}
