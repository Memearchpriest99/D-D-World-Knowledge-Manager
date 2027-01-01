//! What the DM is told when an older World is opened (ADR 0034, amendment of 2026-12-30, known-by ticket 12), and one World
//! that holds every case of the version 19 upgrade at once. Each step on its own is in `schema_v17.rs`, `schema_v18.rs`,
//! `schema_v19.rs` and `secret_label_upgrade.rs`. The notes are pinned whole: the DM reads them together, so they must be
//! true together, and nothing may be counted twice.
mod support;

use std::path::{Path, PathBuf};

use rusqlite::params;
use support::links::{everyone, hidden_by, known_by, nobody, node_known_by, only, sent_back};
use support::{
    add_edge, add_label, add_node, add_secret, assert_sound, columns, content, frozen_world,
    label_id, label_node, meta, open, rows, stored_secrets, use_temp_checkpoints,
};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_world, get_edge, get_node, list_checkpoints, load_conversation, open_world,
    KnownByContent, CURRENT_SCHEMA_VERSION,
};

/// The last version with the built-in Secret Label, and the last one before it.
const WITH_THE_LABEL: u32 = 18;
const BEFORE_THE_LABEL: u32 = 16;

const LABEL_GONE: &str =
    "The Secret Label is gone. Who knows a Node is now set on its card, under Known by.";
const LABEL_KEPT: &str = "The Secret Label stays as an ordinary Label, because a Tier uses it. Who knows a Node is now set on its card, under Known by.";

fn old(version: u32) -> (TempDir, PathBuf) {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", version);
    (dir, path)
}

/// Opens the World, which upgrades it, and returns everything the DM is told.
fn told(path: &Path) -> Vec<String> {
    let info = open_world(path).unwrap();
    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    info.upgrade_notes
}

/// The file the Checkpoint of the upgrade was copied to. There is exactly one.
fn checkpoint(path: &Path) -> PathBuf {
    let all = list_checkpoints(path).unwrap();
    assert_eq!(all.len(), 1, "one Checkpoint, taken by the upgrade");
    use_temp_checkpoints()
        .join(meta(path, "world_id"))
        .join(format!("{}.world", all[0].id))
}

fn at(title: &str, id: i64) -> String {
    format!("@[{title}](node:{id})")
}

/// An Edge with these Audiences, as the older versions stored it.
fn limited(path: &Path, source: i64, target: i64, predicate: &str, audiences: &[i64]) -> i64 {
    let edge = add_edge(path, source, target, predicate, false);
    for node in audiences {
        open(path)
            .execute(
                "INSERT INTO edge_audiences (edge_id, node_id) VALUES (?1, ?2)",
                [edge, *node],
            )
            .unwrap();
    }
    edge
}

/// A secret link made by these secrets, as version 18 stored it. It had no Audiences of its own.
fn secret_link(path: &Path, source: i64, target: i64, predicate: &str, secrets: &[i64]) -> i64 {
    let edge = add_edge(path, source, target, predicate, false);
    let conn = open(path);
    conn.execute("UPDATE edges SET secret = 1 WHERE id = ?1", [edge])
        .unwrap();
    for secret in secrets {
        conn.execute(
            "INSERT INTO secret_edges (secret_id, edge_id) VALUES (?1, ?2)",
            [*secret, edge],
        )
        .unwrap();
    }
    edge
}

/// Puts the built-in Secret Label on a Node, known by these Nodes, as version 18 stored it.
fn secret_node(path: &Path, node: i64, knowers: &[i64]) {
    label_node(path, node, label_id(path, "Secret"));
    for knower in knowers {
        open(path)
            .execute(
                "INSERT INTO node_knowers (node_id, knower_id) VALUES (?1, ?2)",
                [node, *knower],
            )
            .unwrap();
    }
}

fn in_the_city_tier(path: &Path, label: i64) {
    open(path)
        .execute(
            "INSERT INTO tier_labels (label_id, tier_id) SELECT ?1, id FROM tiers WHERE name = 'City'",
            [label],
        )
        .unwrap();
}

// ---- the lines ---------------------------------------------------------------------------------

/// How many of each kind a World holds before the upgrade.
#[derive(Debug, Clone, Copy, Default)]
struct Holds {
    nodes_with_knowers: usize,
    nodes_without: usize,
    secrets_with_knowers: usize,
    secrets_without: usize,
    edges_with_audiences: usize,
}

/// A version 18 World that holds these, and two Nodes and an Edge that the upgrade leaves public.
fn holding(holds: Holds) -> (TempDir, PathBuf) {
    let (dir, path) = old(WITH_THE_LABEL);
    let duke = add_node(&path, "Duke Perrin");
    let silas = add_node(&path, "Silas Quint");
    add_edge(&path, duke, silas, "employs", false);
    let node = |knowers: &[i64]| secret_node(&path, add_node(&path, "The Cult"), knowers);
    (0..holds.nodes_with_knowers).for_each(|_| node(&[silas, duke]));
    (0..holds.nodes_without).for_each(|_| node(&[]));
    let knowers = (0..holds.secrets_with_knowers).map(|_| vec![silas, duke]);
    let lists = knowers.chain((0..holds.secrets_without).map(|_| vec![]));
    for (position, list) in lists.enumerate() {
        add_secret(&path, duke, position as i64, "He gambles.", &list);
    }
    for _ in 0..holds.edges_with_audiences {
        limited(&path, duke, silas, "fears", &[silas, duke]);
    }
    (dir, path)
}

#[test]
fn each_line_counts_what_changed_and_a_line_that_counts_nothing_is_left_out() {
    let none = Holds::default();
    let cases: [(Holds, &[&str]); 9] = [
        (none, &[]),
        (
            Holds { nodes_with_knowers: 1, ..none },
            &["1 Node is now Secret: those who know it are hiding it."],
        ),
        (
            Holds { nodes_with_knowers: 2, ..none },
            &["2 Nodes are now Secret: those who know them are hiding them."],
        ),
        (
            Holds { nodes_without: 1, ..none },
            &["1 Node is now Unknown: nobody in the World knows it, so View as leaves it out."],
        ),
        (
            Holds { secrets_with_knowers: 1, ..none },
            &["1 secret is now Secret: those who know it are hiding it."],
        ),
        (
            Holds { secrets_without: 3, ..none },
            &["3 secrets are now Unknown: nobody in the World knows them, so View as leaves them out."],
        ),
        (
            Holds { edges_with_audiences: 1, ..none },
            &["1 Edge is now Little known: only some know it, and nothing says that they hide it."],
        ),
        (
            Holds { edges_with_audiences: 2, ..none },
            &["2 Edges are now Little known: only some know them, and nothing says that they hide them."],
        ),
        (
            Holds {
                nodes_with_knowers: 1,
                nodes_without: 2,
                secrets_with_knowers: 1,
                secrets_without: 1,
                edges_with_audiences: 1,
            },
            &[
                "1 Node and 1 secret are now Secret: those who know them are hiding them.",
                "2 Nodes and 1 secret are now Unknown: nobody in the World knows them, so View as leaves them out.",
                "1 Edge is now Little known: only some know it, and nothing says that they hide it.",
            ],
        ),
    ];
    for (holds, lines) in cases {
        let (_dir, path) = holding(holds);
        let mut expected = lines.to_vec();
        expected.push(LABEL_GONE);
        assert_eq!(told(&path), expected, "{holds:?}");
    }
}

#[test]
fn the_dm_is_told_once_and_a_new_world_says_nothing() {
    let (dir, path) = holding(Holds {
        nodes_with_knowers: 1,
        nodes_without: 1,
        secrets_with_knowers: 1,
        secrets_without: 1,
        edges_with_audiences: 1,
    });
    assert_eq!(told(&path).len(), 4);
    let nothing: [&str; 0] = [];

    assert_eq!(told(&path), nothing, "opening again");

    // A step that runs again counts nothing: it changes nothing.
    open(&path)
        .execute(
            "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
            [WITH_THE_LABEL.to_string()],
        )
        .unwrap();
    assert_eq!(told(&path), nothing, "running the step again");

    let fresh = dir.path().join("fresh.world");
    assert_eq!(
        create_world(&fresh, "Eldermarch").unwrap().upgrade_notes,
        nothing
    );
    assert_eq!(told(&fresh), nothing, "a new World");
}

// ---- every case at once ------------------------------------------------------------------------

/// Every table that `content` reads, without the two that hold Labels, with the columns it had before the upgrade.
fn old_columns(path: &Path) -> Vec<(String, String)> {
    let all = columns(path);
    content(path)
        .into_iter()
        .map(|(table, _)| table)
        .filter(|table| !["labels", "node_labels"].contains(&table.as_str()))
        .map(|table| {
            let prefix = format!("{table}.");
            let names: Vec<&str> = all
                .iter()
                .filter_map(|c| c.strip_prefix(&prefix)?.split(' ').next())
                .collect();
            (table, names.join(", "))
        })
        .collect()
}

/// The rows of those columns.
fn read(path: &Path, shape: &[(String, String)]) -> Vec<(String, Vec<String>)> {
    let conn = open(path);
    shape
        .iter()
        .map(|(table, names)| {
            let found = rows(&conn, &format!("SELECT {names} FROM {table}"));
            (table.clone(), found)
        })
        .collect()
}

/// Which Labels each Node carries, by name.
fn labels(path: &Path, node: i64) -> Vec<String> {
    let labels = get_node(path, node).unwrap().labels;
    labels.into_iter().map(|l| l.name).collect()
}

/// Who knows each secret of a Node, in the DM's order, with its text.
fn secrets(path: &Path, node: i64) -> Vec<(String, KnownByContent)> {
    let secrets = get_node(path, node).unwrap().secrets;
    secrets
        .into_iter()
        .map(|s| (s.text, sent_back(&s.known_by.unwrap())))
        .collect()
}

#[test]
fn a_world_with_every_case_keeps_every_text_knower_link_and_id() {
    for in_a_tier in [false, true] {
        let (_dir, path) = old(WITH_THE_LABEL);
        let p = path.as_path();
        let [harasia, kazan, cult, crypt, merchants] =
            ["Harasia", "Kazan", "The Cult", "The Crypt", "Merchants"].map(|t| add_node(p, t));
        open(p)
            .execute(
                "UPDATE nodes SET hook = 'A river city.', traits = '[\"Two gates\"]' WHERE id = ?1",
                [harasia],
            )
            .unwrap();

        // Nodes: public with and without a Label, secret with knowers and another Label, secret with neither.
        label_node(p, harasia, label_id(p, "City"));
        label_node(p, cult, label_id(p, "Faction"));
        secret_node(p, cult, &[cult, merchants]);
        secret_node(p, crypt, &[]);
        if in_a_tier {
            in_the_city_tier(p, label_id(p, "Secret"));
        }

        // Secrets with one knower, two, and none. Two of Harasia's make one link, and the third makes another.
        let pays = format!("It pays {}.", at("Kazan", kazan));
        let fears = format!("It fears {}.", at("Kazan", kazan));
        let owes = format!("It owes the {}.", at("Merchants", merchants));
        let first = add_secret(p, harasia, 0, &pays, &[cult]);
        let second = add_secret(p, harasia, 1, &fears, &[]);
        let third = add_secret(p, harasia, 2, &owes, &[]);
        add_secret(p, kazan, 0, "Its well is dry.", &[cult, merchants]);
        add_secret(p, crypt, 0, "It is empty.", &[]);
        let known_link = secret_link(p, harasia, kazan, "is mentioned", &[first, second]);
        let unknown_link = secret_link(p, harasia, merchants, "is mentioned", &[third]);
        // The DM renamed this one, and then no secret named it any more.
        let left_over = secret_link(p, kazan, merchants, "secretly serves", &[]);

        // Edges with one Audience, two and none. One is containment, and one ends at a secret Node.
        let rules = limited(p, harasia, kazan, "rules", &[cult]);
        let lies_in = limited(p, kazan, harasia, "lies in", &[cult, merchants]);
        let open_to_all = limited(p, harasia, merchants, "trades with", &[]);
        let of_the_cult = limited(p, cult, harasia, "hides in", &[]);
        let conn = open(p);
        conn.execute("UPDATE edges SET containment = 1 WHERE id = ?1", [lies_in])
            .unwrap();

        conn.execute(
            "INSERT INTO conversations (id, created_ms, updated_ms, title, turns, read_secrets, body, kind)
             VALUES ('chat', 10, 20, 'Who rules?', 1, 1, 'The Duke rules.', 'assistant')",
            [],
        )
        .unwrap();
        for (kind, hash) in [("public", "a"), ("full", "b")] {
            conn.execute(
                "INSERT INTO node_vectors (node_id, kind, model, content_hash, vector)
                 VALUES (?1, ?2, 'model', ?3, x'0000803F')",
                params![harasia, kind, hash],
            )
            .unwrap();
        }
        drop(conn);
        let shape = old_columns(p);
        assert!(shape.len() > 5, "{shape:?}");
        let (before, whole) = (read(p, &shape), content(p));

        let notes = told(p);

        // Every row of every older table, as it was: the texts, the knowers, the links and the ids.
        assert_eq!(read(p, &shape), before);
        assert_sound(p);
        let copy = checkpoint(p);
        assert_eq!(meta(&copy, "schema_version"), WITH_THE_LABEL.to_string());
        assert_eq!(content(&copy), whole, "the Checkpoint is the World before");

        // Who knows each Node, secret and Edge, as the DM reads it.
        let node = |id: i64| sent_back(&node_known_by(p, id));
        assert_eq!(node(cult), hidden_by(&[cult, merchants]));
        assert_eq!(node(crypt), nobody());
        for id in [harasia, kazan, merchants] {
            assert_eq!(node(id), everyone());
        }
        assert_eq!(
            secrets(p, harasia),
            [
                (pays, hidden_by(&[cult])),
                (fears, nobody()),
                (owes, nobody())
            ]
        );
        let well = (
            "Its well is dry.".to_string(),
            hidden_by(&[cult, merchants]),
        );
        assert_eq!(secrets(p, kazan), [well]);
        assert_eq!(secrets(p, crypt), [("It is empty.".to_string(), nobody())]);
        for (edge, expected) in [
            (known_link, hidden_by(&[cult])),
            (unknown_link, nobody()),
            (left_over, nobody()),
            (rules, only(&[cult])),
            (lies_in, only(&[cult, merchants])),
            (open_to_all, everyone()),
            (of_the_cult, everyone()),
        ] {
            let predicate = get_edge(p, edge).unwrap().predicate;
            assert_eq!(sent_back(&known_by(p, edge)), expected, "{predicate}");
        }

        // The Label.
        let none: [&str; 0] = [];
        assert_eq!(labels(p, harasia), ["City"]);
        assert_eq!(labels(p, kazan), none);
        if in_a_tier {
            assert_eq!(labels(p, cult), ["Faction", "Secret"]);
            assert_eq!(labels(p, crypt), ["Secret"]);
        } else {
            assert_eq!(labels(p, cult), ["Faction"]);
            assert_eq!(labels(p, crypt), ["Unsorted"]);
        }

        // The chat and the full vector.
        assert_eq!(
            load_conversation(p, "chat").unwrap().body,
            "The Duke rules."
        );
        assert_eq!(
            rows(&open(p), "SELECT node_id, content_hash FROM node_vectors"),
            [format!(r#"Integer({harasia})|Text("b")"#)]
        );

        // A link is not counted: it follows its secrets, which are.
        assert_eq!(
            notes,
            [
                "1 Node and 2 secrets are now Secret: those who know them are hiding them.",
                "1 Node and 3 secrets are now Unknown: nobody in the World knows them, so View as leaves them out.",
                "2 Edges are now Little known: only some know them, and nothing says that they hide them.",
                if in_a_tier { LABEL_KEPT } else { LABEL_GONE },
            ]
        );
    }
}

// ---- from before version 17 --------------------------------------------------------------------

#[test]
fn a_world_from_before_the_secrets_had_knowers_goes_straight_up_and_its_notes_are_true_together() {
    let (_dir, path) = old(BEFORE_THE_LABEL);
    let p = path.as_path();
    let [duke, ysra, guard, mill, hand, cellar] = [
        "Duke Perrin",
        "Lady Ysra",
        "Boar Guard",
        "Old Mill",
        "The Drowned Hand",
        "The Cellar",
    ]
    .map(|t| add_node(p, t));
    let pays = format!(
        "He pays the {} and owns the {}.",
        at("Boar Guard", guard),
        at("Old Mill", mill)
    );
    let write = |sql: &str, values: &[&dyn rusqlite::ToSql]| {
        open(p).execute(sql, values).unwrap();
    };
    let set_secrets = "UPDATE nodes SET secrets = ?1 WHERE id = ?2";
    write(set_secrets, &[&pays, &duke]);
    write(set_secrets, &[&"It floods at night.", &cellar]);
    // The DM's own Label.
    let own = add_label(p, "secret");
    label_node(p, hand, own);
    label_node(p, cellar, own);
    label_node(p, cellar, label_id(p, "Dungeon/POI"));
    // The mention link has a list of its own, which version 18 drops, so version 19 has no such Edge left to count. The
    // renamed one is an ordinary Edge.
    let link = limited(p, duke, guard, "is mentioned", &[ysra]);
    write("UPDATE edges SET from_mention = 1 WHERE id = ?1", &[&link]);
    let renamed = limited(p, duke, mill, "secretly owns", &[]);
    let loves = limited(p, duke, ysra, "loves", &[ysra, duke]);
    let nodes = "SELECT id, title, hook, traits FROM nodes";
    let edges = "SELECT id, source, target, predicate FROM edges";
    let before = [nodes, edges].map(|sql| rows(&open(p), sql));
    let whole = content(p);

    let notes = told(p);

    assert_eq!(
        notes,
        [
            "1 link had its own Known by list. It comes from a secret, so it now follows its secret's Known by.",
            "2 Nodes and 2 secrets are now Unknown: nobody in the World knows them, so View as leaves them out.",
            "1 Edge is now Little known: only some know it, and nothing says that they hide it.",
            LABEL_GONE,
        ]
    );
    assert_eq!([nodes, edges].map(|sql| rows(&open(p), sql)), before);
    assert_sound(p);
    assert_eq!(secrets(p, duke), [(pays, nobody())]);
    let floods = "It floods at night.".to_string();
    assert_eq!(secrets(p, cellar), [(floods, nobody())]);
    for node in [hand, cellar] {
        assert_eq!(sent_back(&node_known_by(p, node)), nobody());
    }
    for node in [duke, ysra, guard, mill] {
        assert_eq!(sent_back(&node_known_by(p, node)), everyone());
    }
    assert_eq!(labels(p, hand), ["Unsorted"]);
    assert_eq!(labels(p, cellar), ["Dungeon/POI"]);
    assert_eq!(sent_back(&known_by(p, link)), nobody());
    assert_eq!(sent_back(&known_by(p, renamed)), everyone());
    assert_eq!(sent_back(&known_by(p, loves)), only(&[duke, ysra]));
    // One Checkpoint for all the steps, and it holds the World as it was, with the list that the link lost.
    let copy = checkpoint(p);
    assert_eq!(meta(&copy, "schema_version"), BEFORE_THE_LABEL.to_string());
    assert_eq!(content(&copy), whole);
}

#[test]
fn the_notes_of_a_very_old_world_come_in_the_order_of_their_steps() {
    // From before version 7: a copy beside the file, and a containment loop.
    let (_dir, path) = old(6);
    let p = path.as_path();
    let inn = add_node(p, "The Inn");
    let town = add_node(p, "Old Town");
    add_edge(p, inn, town, "located in", true);
    let second = add_edge(p, town, inn, "located in", true);
    open(p)
        .execute(
            "UPDATE nodes SET secrets = 'It burned.' WHERE id = ?1",
            [inn],
        )
        .unwrap();

    let notes = told(p);

    assert_eq!(notes.len(), 3, "{notes:?}");
    assert!(
        notes[0].starts_with("Saved a copy of the World"),
        "{notes:?}"
    );
    assert!(
        notes[1].starts_with(&format!("Edge {second}: ")),
        "{notes:?}"
    );
    assert_eq!(
        notes[2],
        "1 secret is now Unknown: nobody in the World knows it, so View as leaves it out."
    );
    // It never had a Secret Label, so nothing is said about one.
    assert_eq!(stored_secrets(p, inn)[0].text, "It burned.");
}
