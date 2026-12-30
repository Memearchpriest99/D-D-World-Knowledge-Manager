//! Schema version 19 (ADR 0034, amendment of 2026-12-30, known-by ticket 01): who knows an Edge is stored as a scope with
//! a being-hidden flag. An Edge with Audiences becomes Only these, not hidden, because the file does not say that they
//! hide it. One without becomes Everyone. The later known-by tickets extend this version, and this file, for secrets
//! and Nodes.
mod support;

use std::path::{Path, PathBuf};

use support::links::{assert_known_by, assert_public, known_by, viewers};
use support::{
    add_edge, add_node, add_secret, assert_sound, columns, content, frozen_world, meta, open, rows,
    use_temp_checkpoints,
};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_world, list_checkpoints, open_world, restore_checkpoint, set_edge_known_by,
    KnownByContent, KnownByLevel, KnownByScope, RestoreChats, CURRENT_SCHEMA_VERSION,
};

/// A frozen World of four Nodes. Harasia and Kazan are the ends of every Edge. The Cult and the Merchants may know them.
struct Old {
    _dir: TempDir,
    path: PathBuf,
    harasia: i64,
    kazan: i64,
    cult: i64,
    merchants: i64,
}

fn old(version: u32) -> Old {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", version);
    let node = |title: &str| add_node(&path, title);
    let (harasia, kazan, cult, merchants) = (
        node("Harasia"),
        node("Kazan"),
        node("The Cult"),
        node("Merchants"),
    );
    Old {
        _dir: dir,
        path,
        harasia,
        kazan,
        cult,
        merchants,
    }
}

impl Old {
    /// An Edge from Harasia to Kazan with these Audiences, as the older version stored it.
    fn edge(&self, predicate: &str, audiences: &[i64]) -> i64 {
        let edge = add_edge(&self.path, self.harasia, self.kazan, predicate, false);
        for node in audiences {
            open(&self.path)
                .execute(
                    "INSERT INTO edge_audiences (edge_id, node_id) VALUES (?1, ?2)",
                    [edge, *node],
                )
                .unwrap();
        }
        edge
    }

    /// A secret link from Harasia to Kazan, as version 18 stored it.
    fn secret_link(&self, knowers: &[i64]) -> i64 {
        let text = format!("It pays @[Kazan](node:{}).", self.kazan);
        let secret = add_secret(&self.path, self.harasia, 0, &text, knowers);
        let edge = self.edge("is mentioned", &[]);
        let conn = open(&self.path);
        conn.execute(
            "UPDATE edges SET secret = 1, from_mention = 1 WHERE id = ?1",
            [edge],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO secret_edges (secret_id, edge_id) VALUES (?1, ?2)",
            [secret, edge],
        )
        .unwrap();
        edge
    }

    fn run_the_step_again(&self) {
        open(&self.path)
            .execute(
                "UPDATE meta SET value = '18' WHERE key = 'schema_version'",
                [],
            )
            .unwrap();
        assert_eq!(open_world(&self.path).unwrap().schema_version, 19);
    }
}

/// An Edge that is Only these, not hidden, and known by exactly these Nodes.
#[track_caller]
fn assert_little_known(path: &Path, edge: i64, knowers: &[i64]) {
    let known = known_by(path, edge);
    assert_eq!(known.scope, KnownByScope::Some);
    assert!(!known.being_hidden, "the file does not say they hide it");
    assert_eq!(known.level, KnownByLevel::LittleKnown);
    let ids: Vec<i64> = known.knowers.iter().map(|k| k.id).collect();
    assert_eq!(ids, knowers);
    assert_eq!(viewers(path, edge), knowers);
}

#[test]
fn a_new_world_is_written_at_version_nineteen_with_the_known_by_columns() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(CURRENT_SCHEMA_VERSION, 19);
    assert_eq!(info.schema_version, 19);
    assert_eq!(meta(&path, "schema_version"), "19");
    let made: Vec<String> = columns(&path)
        .into_iter()
        .filter(|c| c.starts_with("edges.known_by_scope ") || c.starts_with("edges.being_hidden "))
        .collect();
    assert_eq!(
        made,
        [
            "edges.known_by_scope TEXT not_null=1",
            "edges.being_hidden INTEGER not_null=1",
        ]
    );
}

#[test]
fn an_edge_with_audiences_becomes_only_these_and_one_without_becomes_everyone() {
    let w = old(18);
    let one = w.edge("rules", &[w.cult]);
    let two = w.edge("robs", &[w.cult, w.merchants]);
    let open_to_all = w.edge("trades with", &[]);

    let info = open_world(&w.path).unwrap();

    assert_eq!(info.schema_version, 19);
    assert_eq!(meta(&w.path, "schema_version"), "19");
    assert_little_known(&w.path, one, &[w.cult]);
    assert_little_known(&w.path, two, &[w.cult, w.merchants]);
    assert_public(&w.path, open_to_all);
}

#[test]
fn a_secret_link_still_follows_its_secret() {
    for knows in [true, false] {
        let w = old(18);
        let knowers = if knows { vec![w.cult] } else { vec![] };
        let link = w.secret_link(&knowers);

        open_world(&w.path).unwrap();

        assert_known_by(&w.path, link, &knowers);
    }
}

#[test]
fn the_step_changes_nothing_but_the_new_columns() {
    let w = old(18);
    w.edge("rules", &[w.cult]);
    w.edge("trades with", &[]);
    w.secret_link(&[w.merchants]);
    let rest = |path: &Path| {
        let mut found: Vec<_> = content(path)
            .into_iter()
            .filter(|(table, _)| table != "edges")
            .collect();
        let sql = "SELECT id, source, target, predicate, containment, from_mention, time_state, certainty, secret FROM edges";
        found.push(("edges".into(), rows(&open(path), sql)));
        found
    };
    let before = rest(&w.path);

    open_world(&w.path).unwrap();

    assert_eq!(rest(&w.path), before);
    assert_sound(&w.path);
}

#[test]
fn running_the_step_twice_changes_nothing_the_dm_did_since() {
    let w = old(18);
    let edges = ["rules", "robs", "fears", "owes"].map(|p| w.edge(p, &[w.cult]));
    let link = w.secret_link(&[w.merchants]);
    open_world(&w.path).unwrap();
    let upgraded = content(&w.path);
    open_world(&w.path).unwrap();
    assert_eq!(content(&w.path), upgraded, "opening again");
    w.run_the_step_again();
    assert_eq!(content(&w.path), upgraded, "running the step again");

    let set = |edge: i64, scope: KnownByScope, being_hidden: bool, knower_ids: Vec<i64>| {
        let sent = KnownByContent {
            scope,
            being_hidden,
            knower_ids,
        };
        set_edge_known_by(&w.path, edge, sent).unwrap()
    };
    let known = [
        set(edges[0], KnownByScope::Some, true, vec![w.merchants]),
        set(edges[1], KnownByScope::Nobody, false, vec![]),
        set(edges[2], KnownByScope::Everyone, false, vec![]),
    ];
    let since = content(&w.path);

    w.run_the_step_again();

    assert_eq!(content(&w.path), since);
    for (edge, expected) in edges.iter().zip(known) {
        assert_eq!(known_by(&w.path, *edge), expected);
    }
    assert_little_known(&w.path, edges[3], &[w.cult]);
    assert_known_by(&w.path, link, &[w.merchants]);
}

#[test]
fn a_checkpoint_is_taken_first_and_restoring_it_upgrades_it_again() {
    let w = old(18);
    let edge = w.edge("rules", &[w.cult]);
    open_world(&w.path).unwrap();
    let checkpoint = list_checkpoints(&w.path).unwrap()[0].id.clone();
    let copy = use_temp_checkpoints()
        .join(meta(&w.path, "world_id"))
        .join(format!("{checkpoint}.world"));
    assert_eq!(meta(&copy, "schema_version"), "18", "taken before the step");
    let nobody = KnownByContent {
        scope: KnownByScope::Nobody,
        being_hidden: false,
        knower_ids: vec![],
    };
    set_edge_known_by(&w.path, edge, nobody).unwrap();

    restore_checkpoint(&w.path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(meta(&w.path, "schema_version"), "19");
    assert_little_known(&w.path, edge, &[w.cult]);
}

#[test]
fn older_worlds_go_all_the_way_up() {
    // Version 16 is the first with Audiences.
    for version in [16, 17] {
        let w = old(version);
        let limited = w.edge("rules", &[w.cult]);
        let open_to_all = w.edge("trades with", &[]);

        assert_eq!(open_world(&w.path).unwrap().schema_version, 19, "{version}");

        assert_little_known(&w.path, limited, &[w.cult]);
        assert_public(&w.path, open_to_all);
        assert_sound(&w.path);
    }
}

#[test]
fn new_upgraded_and_frozen_worlds_have_the_same_shape() {
    let w = old(18);
    open_world(&w.path).unwrap();
    let dir = tempdir().unwrap();
    let fresh = dir.path().join("fresh.world");
    create_world(&fresh, "Eldermarch").unwrap();
    let frozen = frozen_world(dir.path(), "frozen", 19);

    for path in [&w.path, &frozen] {
        assert_eq!(columns(path), columns(&fresh), "{}", path.display());
    }
    for path in [&w.path, &frozen, &fresh] {
        let (a, b) = (add_node(path, "A"), add_node(path, "B"));
        let edge = add_edge(path, a, b, "knows", false);
        let conn = open(path);
        let start: (String, i64) = conn
            .query_row(
                "SELECT known_by_scope, being_hidden FROM edges WHERE id = ?1",
                [edge],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(start, ("everyone".to_string(), 0), "{}", path.display());
        for (sql, fits) in [
            ("UPDATE edges SET known_by_scope = 'some'", true),
            ("UPDATE edges SET known_by_scope = 'nobody'", true),
            ("UPDATE edges SET known_by_scope = 'secret'", false),
            ("UPDATE edges SET being_hidden = 2", false),
        ] {
            assert_eq!(conn.execute(sql, []).is_ok(), fits, "{sql}");
        }
    }
}
