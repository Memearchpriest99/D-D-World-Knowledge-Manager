use std::fs;

use tempfile::tempdir;
use world_engine::init_world;

const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";

#[test]
fn init_world_creates_a_sqlite_world_file_at_schema_version_one() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");

    let info = init_world(&path).expect("init should succeed on a new path");

    assert_eq!(info.schema_version, 1);
    let bytes = fs::read(&path).expect("world file should exist");
    assert!(bytes.starts_with(SQLITE_MAGIC), "world file must be a SQLite database");
}

#[test]
fn init_world_on_an_existing_world_reports_it_without_changing_the_version() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    init_world(&path).unwrap();

    let again = init_world(&path).expect("re-init should succeed");

    assert_eq!(again.schema_version, 1);
}
