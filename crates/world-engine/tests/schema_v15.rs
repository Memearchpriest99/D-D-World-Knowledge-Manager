//! Schema version 15 (in-world calendar, ADR 0026): the calendar, its months and its weekday names. A World
//! with no calendar keeps no rows in them; a frozen version 15 fixture matches a new World.
mod support;

use support::{columns, frozen_world, meta};
use tempfile::tempdir;
use world_engine::{create_world, CURRENT_SCHEMA_VERSION};

#[test]
fn a_new_world_is_written_at_the_current_schema_with_the_calendar_tables() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(CURRENT_SCHEMA_VERSION, 15);
    assert!(columns(&path)
        .iter()
        .any(|c| c.starts_with("calendar_months.days")));
    assert_eq!(meta(&path, "schema_version"), "15");
}

#[test]
fn a_frozen_version_fifteen_world_has_the_same_tables_and_columns_as_a_new_world() {
    let dir = tempdir().unwrap();
    let new_path = dir.path().join("new.world");
    create_world(&new_path, "Eldermarch").unwrap();
    let frozen = frozen_world(dir.path(), "frozen", 15);

    assert_eq!(
        columns(&frozen),
        columns(&new_path),
        "the frozen fixture drifted from what the engine creates"
    );
}
