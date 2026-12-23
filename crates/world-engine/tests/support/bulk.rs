//! Large graphs for tests of queries, written in one transaction. Seeding them through `create_node` and
//! `create_edge` commits once per row, which took most of the Rust test time in CI. The rows are the ones
//! those commands write (`a_bulk_seeded_world_holds_the_rows_the_engine_would_write`, neighbourhood.rs).
//! Use it only when the writes themselves are not under test: it records no undo step and runs no loop check.
#![allow(dead_code)]

use std::path::Path;

use rusqlite::{params, Connection, Transaction};

pub struct Seed<'a> {
    tx: Transaction<'a>,
}

impl Seed<'_> {
    /// A Node with only a title and the default Label, as `create_node` writes it.
    pub fn node(&self, title: &str) -> i64 {
        self.tx
            .prepare_cached("INSERT INTO nodes (title) VALUES (?1)")
            .unwrap()
            .execute(params![title])
            .unwrap();
        let id = self.tx.last_insert_rowid();
        let labelled = self
            .tx
            .prepare_cached(
                "INSERT INTO node_labels (node_id, label_id)
                 SELECT ?1, id FROM labels WHERE name = ?2 COLLATE NOCASE",
            )
            .unwrap()
            .execute(params![id, world_engine::DEFAULT_LABEL])
            .unwrap();
        assert_eq!(labelled, 1, "the default Label exists");
        id
    }

    /// A current, canon Edge, as `create_edge` writes it.
    pub fn edge(&self, source: i64, target: i64, predicate: &str, containment: bool) -> i64 {
        self.tx
            .prepare_cached(
                "INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, ?3, ?4)",
            )
            .unwrap()
            .execute(params![source, target, predicate, containment])
            .unwrap();
        self.tx.last_insert_rowid()
    }
}

/// Runs `build` in one transaction on the World at `path`, then moves the revision so no cached graph is reused.
pub fn seed<T>(path: &Path, build: impl FnOnce(&Seed) -> T) -> T {
    let mut conn = Connection::open(path).unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    let seed = Seed {
        tx: conn.transaction().unwrap(),
    };
    let built = build(&seed);
    seed.tx
        .execute(
            "INSERT INTO meta (key, value) VALUES ('revision', '1')
             ON CONFLICT(key) DO UPDATE SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)",
            [],
        )
        .unwrap();
    seed.tx.commit().unwrap();
    built
}
