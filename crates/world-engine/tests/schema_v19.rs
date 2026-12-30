//! Schema version 19 (ADR 0034, amendment of 2026-12-30, known-by tickets 01 and 04): who knows an Edge or a secret is
//! stored as a scope with a being-hidden flag. An Edge with Audiences becomes Only these, not hidden, because the file
//! does not say that they hide it. One without becomes Everyone. A secret with knowers becomes Only these and hidden,
//! which is what a DM Secret meant until now. One without becomes Nobody. Known-by ticket 06 extends this version, and
//! this file, for Nodes.
mod support;

use std::path::{Path, PathBuf};

use support::links::{
    assert_known, assert_known_by, assert_public, entries, everyone, hidden_by, known_by, nobody,
    only, viewers,
};
use support::{
    add_edge, add_node, add_secret, assert_sound, columns, content, frozen_world, meta, open, rows,
    use_temp_checkpoints,
};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_world, get_node, list_checkpoints, open_world, restore_checkpoint, save_card,
    set_edge_known_by, CardContent, KnownByContent, KnownByLevel, KnownByScope, RestoreChats,
    CURRENT_SCHEMA_VERSION,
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

/// Each secret of a Node as stored: its text, its scope, whether it is being hidden, and its knowers.
fn stored_known_by(path: &Path, node: i64) -> Vec<(String, String, i64, Vec<i64>)> {
    let conn = open(path);
    let knowers = |secret: i64| -> Vec<i64> {
        conn.prepare("SELECT node_id FROM secret_knowers WHERE secret_id = ?1 ORDER BY node_id")
            .unwrap()
            .query_map([secret], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };
    let mut read = conn
        .prepare(
            "SELECT id, text, known_by_scope, being_hidden FROM secrets
             WHERE node_id = ?1 ORDER BY position",
        )
        .unwrap();
    let rows = read
        .query_map([node], |r| {
            Ok((r.get(1)?, r.get(2)?, r.get(3)?, knowers(r.get(0)?)))
        })
        .unwrap();
    rows.map(|r| r.unwrap()).collect()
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
        .filter(|c| c.contains(".known_by_scope ") || c.contains(".being_hidden "))
        .collect();
    assert_eq!(
        made,
        [
            "edges.known_by_scope TEXT not_null=1",
            "edges.being_hidden INTEGER not_null=1",
            "secrets.known_by_scope TEXT not_null=1",
            "secrets.being_hidden INTEGER not_null=1",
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
fn a_secret_with_knowers_becomes_hidden_by_them_and_one_without_becomes_known_to_nobody() {
    let w = old(18);
    add_secret(&w.path, w.harasia, 0, "It is built on bones.", &[w.cult]);
    add_secret(&w.path, w.harasia, 1, "Its well is dry.", &[]);
    let both = [w.cult, w.merchants];
    add_secret(&w.path, w.harasia, 2, "Its gate is never shut.", &both);

    assert_eq!(open_world(&w.path).unwrap().schema_version, 19);

    let row = |text: &str, scope: &str, hidden: i64, knowers: &[i64]| {
        (
            text.to_string(),
            scope.to_string(),
            hidden,
            knowers.to_vec(),
        )
    };
    assert_eq!(
        stored_known_by(&w.path, w.harasia),
        [
            row("It is built on bones.", "some", 1, &[w.cult]),
            row("Its well is dry.", "nobody", 0, &[]),
            row("Its gate is never shut.", "some", 1, &both),
        ]
    );
    let read: Vec<_> = get_node(&w.path, w.harasia)
        .unwrap()
        .secrets
        .into_iter()
        .map(|s| s.known_by.unwrap().level)
        .collect();
    assert_eq!(
        read,
        [
            KnownByLevel::Secret,
            KnownByLevel::Unknown,
            KnownByLevel::Secret
        ]
    );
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
            .filter(|(table, _)| table != "edges" && table != "secrets")
            .collect();
        let sql = "SELECT id, source, target, predicate, containment, from_mention, time_state, certainty, secret FROM edges";
        found.push(("edges".into(), rows(&open(path), sql)));
        let sql = "SELECT id, node_id, position, text FROM secrets";
        found.push(("secrets".into(), rows(&open(path), sql)));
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
fn running_the_step_twice_changes_no_secret_the_dm_set_since() {
    let w = old(18);
    let link = w.secret_link(&[w.merchants]);
    open_world(&w.path).unwrap();
    for sent in [everyone(), only(&[w.cult]), nobody(), hidden_by(&[w.cult])] {
        let mut secrets = entries(&w.path, w.harasia);
        secrets[0].known_by = sent.clone();
        let card = CardContent {
            title: "Harasia".into(),
            hook: String::new(),
            traits: vec![],
            secrets,
        };
        save_card(&w.path, w.harasia, card, None).unwrap();
        let since = content(&w.path);

        w.run_the_step_again();

        assert_eq!(content(&w.path), since, "{sent:?}");
        assert_known(&w.path, link, &sent);
    }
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
    // Version 17 is the first with knowers of a secret, and it had no secret links yet.
    let w = old(17);
    let text = format!("It pays @[Kazan](node:{}).", w.kazan);
    add_secret(&w.path, w.harasia, 0, &text, &[w.cult]);
    let link = w.edge("is mentioned", &[]);
    open(&w.path)
        .execute("UPDATE edges SET from_mention = 1 WHERE id = ?1", [link])
        .unwrap();
    assert_eq!(open_world(&w.path).unwrap().schema_version, 19);
    assert_known(&w.path, link, &hidden_by(&[w.cult]));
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

        let insert = "INSERT INTO secrets (node_id, position, text) VALUES (?1, 0, 'A secret.')";
        conn.execute(insert, [a]).unwrap();
        let start: (String, i64) = conn
            .query_row(
                "SELECT known_by_scope, being_hidden FROM secrets WHERE node_id = ?1",
                [a],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(start, ("nobody".to_string(), 0), "{}", path.display());
        for (sql, fits) in [
            ("UPDATE secrets SET known_by_scope = 'some'", true),
            ("UPDATE secrets SET known_by_scope = 'everyone'", true),
            ("UPDATE secrets SET known_by_scope = 'secret'", false),
            ("UPDATE secrets SET being_hidden = 1", true),
            ("UPDATE secrets SET being_hidden = 2", false),
        ] {
            assert_eq!(conn.execute(sql, []).is_ok(), fits, "{sql}");
        }
    }
}
