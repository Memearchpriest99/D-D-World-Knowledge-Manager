//! Schema version 8 (ticket 26): the dismissed-proposal table and the v7 to v8 upgrade.
use rusqlite::Connection;
use tempfile::tempdir;
use world_engine::{create_world, open_world};

#[test]
fn a_new_world_is_written_at_schema_version_eight_with_a_dismissal_table() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    let info = create_world(&path, "Eldermarch").unwrap();
    assert_eq!(info.schema_version, 8);
    let conn = Connection::open(&path).unwrap();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'dismissed_proposals'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
    let _ = open_world(&path).unwrap();
}

#[test]
fn a_version_seven_world_is_checkpointed_before_it_becomes_version_eight() {
    static ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| tempdir().unwrap());
    world_engine::set_checkpoint_dir(&root.path().join("checkpoints"));
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TABLE dismissed_proposals; UPDATE meta SET value = '7' WHERE key = 'schema_version';")
        .unwrap();

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, 8);
    let list = world_engine::list_checkpoints(&path).unwrap();
    assert_eq!(list.len(), 1, "one Checkpoint is taken before the upgrade");
    let world_id: String = Connection::open(&path)
        .unwrap()
        .query_row("SELECT value FROM meta WHERE key = 'world_id'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let copy = root
        .path()
        .join("checkpoints")
        .join(world_id)
        .join(format!("{}.world", list[0].id));
    let version: String = Connection::open(&copy)
        .unwrap()
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        version, "7",
        "the Checkpoint holds the file as it was before the upgrade"
    );
}
