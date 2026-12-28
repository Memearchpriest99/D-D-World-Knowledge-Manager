//! Schema version 16 (Audiences, ADR 0028, ticket 01): the Edge-to-Audience relation. A World upgraded from 15 gains
//! the empty relation, the upgrade is idempotent, and a frozen version 16 fixture upgrades to the shape of a new World.
mod support;

use support::{columns, frozen_world, meta, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{create_world, open_world, CURRENT_SCHEMA_VERSION};

#[test]
fn a_new_world_is_written_at_the_current_schema_with_the_audience_relation() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert!(columns(&path)
        .iter()
        .any(|c| c.starts_with("edge_audiences.node_id")));
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
}

#[test]
fn a_frozen_version_fifteen_world_upgrades_with_no_audiences_and_keeps_working() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 15);

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    assert!(columns(&path)
        .iter()
        .any(|c| c.starts_with("edge_audiences.edge_id")));
    // Opening again is a no-op: the upgrade is idempotent.
    assert_eq!(
        open_world(&path).unwrap().schema_version,
        CURRENT_SCHEMA_VERSION
    );
}

#[test]
fn a_frozen_version_sixteen_world_upgrades_to_the_same_tables_and_columns_as_a_new_world() {
    let dir = tempdir().unwrap();
    let new_path = dir.path().join("new.world");
    create_world(&new_path, "Eldermarch").unwrap();
    let frozen = frozen_world(dir.path(), "frozen", 16);
    // The fixture is the version 16 file as it was left on disk. Upgrading it must reach the same shape as a new World.
    use_temp_checkpoints();
    open_world(&frozen).unwrap();

    assert_eq!(
        columns(&frozen),
        columns(&new_path),
        "the frozen fixture drifted from what the engine creates"
    );
}
