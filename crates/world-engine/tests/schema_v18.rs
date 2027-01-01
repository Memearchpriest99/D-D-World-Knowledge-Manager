//! Schema version 18 (ADR 0034, secrets-and-knowers ticket 06): a mention Edge that came only from a secret becomes a
//! secret link, known by whoever knows a secret that makes it. One the DM renamed, and one that public text mentions too,
//! stay as they were. Nothing else in the World changes.
mod support;

use std::path::{Path, PathBuf};

use rusqlite::params;
use support::links::{assert_known_by, assert_public, entries, hidden_by, secret};
use support::{
    add_edge, add_node, add_secret, assert_sound, columns, content, frozen_world, meta, open, rows,
    use_temp_checkpoints,
};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_world, get_edge, get_node, list_checkpoints, open_world, rename_edge,
    restore_checkpoint, save_card, CardContent, RestoreChats, SecretEntry, WorldInfo,
    CURRENT_SCHEMA_VERSION,
};

/// A frozen World with the people of the other link tests. Silas Quint and Lady Ysra may know the Duke's secrets.
struct Old {
    _dir: TempDir,
    path: PathBuf,
    silas: i64,
    ysra: i64,
    guard: i64,
    mill: i64,
    duke: i64,
}

fn old(version: u32) -> Old {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", version);
    let node = |title: &str| add_node(&path, title);
    let (silas, ysra, guard, mill, duke) = (
        node("Silas Quint"),
        node("Lady Ysra"),
        node("Boar Guard"),
        node("Old Mill"),
        node("Duke Perrin"),
    );
    Old {
        _dir: dir,
        path,
        silas,
        ysra,
        guard,
        mill,
        duke,
    }
}

impl Old {
    /// A mention Edge from the Duke as the older version stored it: public, and flagged as made by a mention.
    fn mention_edge(&self, target: i64) -> i64 {
        let edge = add_edge(&self.path, self.duke, target, "is mentioned", false);
        open(&self.path)
            .execute("UPDATE edges SET from_mention = 1 WHERE id = ?1", [edge])
            .unwrap();
        edge
    }

    fn audience(&self, edge: i64, node: i64) {
        open(&self.path)
            .execute(
                "INSERT INTO edge_audiences (edge_id, node_id) VALUES (?1, ?2)",
                [edge, node],
            )
            .unwrap();
    }

    /// Sets a text column of the Duke.
    fn set(&self, column: &str, text: &str) {
        open(&self.path)
            .execute(
                &format!("UPDATE nodes SET {column} = ?1 WHERE id = ?2"),
                params![text, self.duke],
            )
            .unwrap();
    }

    fn save(&self, secrets: Vec<SecretEntry>) {
        let content = CardContent {
            title: "Duke Perrin".into(),
            secrets,
            ..Default::default()
        };
        save_card(&self.path, self.duke, content, None).unwrap();
    }

    /// Returns the notes about Known by lists.
    fn run_the_step_again(&self) -> Vec<String> {
        open(&self.path)
            .execute(
                "UPDATE meta SET value = '17' WHERE key = 'schema_version'",
                [],
            )
            .unwrap();
        let info = open_world(&self.path).unwrap();
        assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
        notes(info)
    }
}

/// The upgrade notes about links. What version 19 says of the same World is in `upgrade_notice.rs`.
fn notes(info: WorldInfo) -> Vec<String> {
    let all = info.upgrade_notes.into_iter();
    all.filter(|n| n.contains(" link")).collect()
}

fn at(id: i64) -> String {
    format!("@[A title](node:{id})")
}

/// The secrets that make each secret link, and the Edges marked secret, as stored.
fn stored_links(path: &Path) -> (Vec<String>, Vec<String>) {
    let conn = open(path);
    (
        rows(&conn, "SELECT secret_id, edge_id FROM secret_edges"),
        rows(&conn, "SELECT id FROM edges WHERE secret = 1"),
    )
}

#[test]
fn a_new_world_has_the_secret_link_tables() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    let made: Vec<String> = columns(&path)
        .into_iter()
        .filter(|c| c.starts_with("secret_edges.") || c.starts_with("edges.secret "))
        .collect();
    assert_eq!(
        made,
        [
            "edges.secret INTEGER not_null=1",
            "secret_edges.secret_id INTEGER not_null=1",
            "secret_edges.edge_id INTEGER not_null=1",
        ]
    );
}

#[test]
fn a_mention_edge_from_a_secret_alone_becomes_a_link_known_by_who_knows_the_secret() {
    let w = old(17);
    let text = format!("{} guards {}.", at(w.guard), at(w.mill));
    let known = add_secret(&w.path, w.duke, 0, &text, &[w.silas]);
    let nobodys = add_secret(&w.path, w.duke, 1, &format!("He is {}.", at(w.ysra)), &[]);
    let edges = [w.guard, w.mill, w.ysra].map(|n| w.mention_edge(n));

    let info = open_world(&w.path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&w.path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    assert_known_by(&w.path, edges[0], &[w.silas]);
    assert_known_by(&w.path, edges[1], &[w.silas]);
    assert_known_by(&w.path, edges[2], &[]);
    let conn = open(&w.path);
    let pairs: Vec<(i64, i64)> = conn
        .prepare("SELECT secret_id, edge_id FROM secret_edges ORDER BY edge_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(
        pairs,
        [(known, edges[0]), (known, edges[1]), (nobodys, edges[2])]
    );
}

#[test]
fn a_link_that_several_secrets_mention_takes_the_knowers_of_them_all() {
    let w = old(17);
    for (position, knowers) in [vec![w.silas], vec![w.silas, w.ysra], vec![]]
        .iter()
        .enumerate()
    {
        let text = format!("Fact {position} about {}.", at(w.guard));
        add_secret(&w.path, w.duke, position as i64, &text, knowers);
    }
    add_secret(&w.path, w.duke, 3, "He gambles.", &[w.mill]);
    let edge = w.mention_edge(w.guard);

    open_world(&w.path).unwrap();

    assert_known_by(&w.path, edge, &[w.silas, w.ysra]);
    assert_eq!(stored_links(&w.path).0.len(), 3);
}

#[test]
fn an_edge_that_public_text_mentions_too_stays_public_with_its_audiences() {
    for (column, wrap) in [("hook", false), ("traits", true)] {
        let w = old(17);
        let text = format!("Seen with {}.", at(w.guard));
        let public = if wrap {
            format!("[\"Rides\",\"{text}\"]")
        } else {
            text.clone()
        };
        w.set(column, &public);
        add_secret(&w.path, w.duke, 0, &text, &[w.silas]);
        add_secret(&w.path, w.duke, 1, &format!("Owns {}.", at(w.mill)), &[]);
        let edge = w.mention_edge(w.guard);
        let link = w.mention_edge(w.mill);

        open_world(&w.path).unwrap();

        assert_public(&w.path, edge);
        assert_known_by(&w.path, link, &[]);
    }
}

#[test]
fn an_edge_the_dm_renamed_or_made_by_hand_stays_as_it_was() {
    let w = old(17);
    let text = format!("{}, {}, {}.", at(w.guard), at(w.mill), at(w.ysra));
    add_secret(&w.path, w.duke, 0, &text, &[w.silas]);
    // A rename clears the mention flag, so in the file a renamed Edge is one without it.
    let renamed = add_edge(&w.path, w.duke, w.guard, "secretly serves", false);
    let by_hand = add_edge(&w.path, w.duke, w.mill, "is mentioned", false);
    let limited = add_edge(&w.path, w.duke, w.ysra, "loves", false);
    w.audience(limited, w.ysra);

    open_world(&w.path).unwrap();

    assert_public(&w.path, renamed);
    assert_public(&w.path, by_hand);
    assert_eq!(stored_links(&w.path), (vec![], vec![]));
    let kept = rows(
        &open(&w.path),
        "SELECT edge_id, node_id FROM edge_audiences",
    );
    assert_eq!(kept, [format!("Integer({limited})|Integer({})", w.ysra)]);

    // The next save of the card leaves them public as well.
    w.save(entries(&w.path, w.duke));
    assert_public(&w.path, renamed);
    assert_public(&w.path, by_hand);
}

#[test]
fn an_edge_that_becomes_a_link_loses_the_audiences_the_dm_had_given_it() {
    let w = old(17);
    add_secret(
        &w.path,
        w.duke,
        0,
        &format!("Serves {}.", at(w.guard)),
        &[w.silas],
    );
    let edge = w.mention_edge(w.guard);
    w.audience(edge, w.ysra);

    open_world(&w.path).unwrap();

    assert_known_by(&w.path, edge, &[w.silas]);
    let own = rows(&open(&w.path), "SELECT edge_id FROM edge_audiences");
    assert!(own.is_empty(), "{own:?}");
}

#[test]
fn the_upgrade_tells_the_dm_how_many_links_lost_a_known_by_list_of_their_own() {
    const ONE: &str = "1 link had its own Known by list. It comes from a secret, so it now follows its secret's Known by.";
    const TWO: &str = "2 links had their own Known by lists. They come from secrets, so they now follow their secrets' Known by.";
    for (limited, expected) in [(0, vec![]), (1, vec![ONE]), (2, vec![TWO])] {
        let w = old(17);
        let text = format!("{} guards {}.", at(w.guard), at(w.mill));
        add_secret(&w.path, w.duke, 0, &text, &[w.silas]);
        let links = [w.guard, w.mill].map(|n| w.mention_edge(n));
        for &link in &links[..limited] {
            // Two Audiences on one link are still one list.
            w.audience(link, w.ysra);
            w.audience(link, w.silas);
        }
        // An Edge that keeps its list is not counted.
        let kept = add_edge(&w.path, w.duke, w.ysra, "loves", false);
        w.audience(kept, w.ysra);

        assert_eq!(notes(open_world(&w.path).unwrap()), expected);

        let none: Vec<String> = Vec::new();
        assert_eq!(notes(open_world(&w.path).unwrap()), none, "opening again");
        assert_eq!(w.run_the_step_again(), none, "running the step again");
    }
}

#[test]
fn the_step_changes_nothing_but_the_links_and_an_upgraded_link_works_as_a_new_one() {
    let w = old(17);
    add_secret(
        &w.path,
        w.duke,
        0,
        &format!("Serves {}.", at(w.guard)),
        &[w.silas],
    );
    let edge = w.mention_edge(w.guard);
    add_edge(&w.path, w.mill, w.guard, "feeds", false);
    let rest = |path: &Path| {
        let conn = open(path);
        let mut found: Vec<_> = content(path)
            .into_iter()
            .filter(|(table, _)| {
                !["edges", "secret_edges", "secrets", "nodes", "labels"].contains(&table.as_str())
            })
            .collect();
        let sql = "SELECT id, source, target, predicate, containment, from_mention, time_state, certainty FROM edges";
        found.push(("edges".into(), rows(&conn, sql)));
        // Version 19 adds columns to a secret; what version 17 stored of it stays.
        let sql = "SELECT id, node_id, position, text FROM secrets";
        found.push(("secrets".into(), rows(&conn, sql)));
        // It adds columns to a Node too, and deletes the Secret Label, which no Node carries here.
        let sql = "SELECT id, title, hook, traits FROM nodes";
        found.push(("nodes".into(), rows(&conn, sql)));
        let sql = "SELECT id, name, builtin FROM labels WHERE name <> 'Secret'";
        found.push(("labels".into(), rows(&conn, sql)));
        found
    };
    let before = rest(&w.path);

    open_world(&w.path).unwrap();

    assert_eq!(rest(&w.path), before);
    assert_sound(&w.path);

    let mut list = entries(&w.path, w.duke);
    list[0].known_by = hidden_by(&[w.ysra]);
    w.save(list);
    assert_known_by(&w.path, edge, &[w.ysra]);
    w.save(vec![]);
    assert!(get_edge(&w.path, edge).is_err(), "it goes with its secret");
}

#[test]
fn running_the_step_twice_changes_nothing_the_dm_did_since() {
    let w = old(17);
    let text = format!("{} guards {}.", at(w.guard), at(w.mill));
    add_secret(&w.path, w.duke, 0, &text, &[w.silas]);
    let (kept, renamed) = (w.mention_edge(w.guard), w.mention_edge(w.mill));
    open_world(&w.path).unwrap();
    let upgraded = content(&w.path);
    open_world(&w.path).unwrap();
    assert_eq!(content(&w.path), upgraded, "opening again");
    w.run_the_step_again();
    assert_eq!(content(&w.path), upgraded, "running the step again");

    // A link the DM renamed later is still secret, and so is one left without its secret.
    rename_edge(&w.path, renamed, "owns").unwrap();
    let since = content(&w.path);
    w.run_the_step_again();
    assert_eq!(content(&w.path), since);
    assert_known_by(&w.path, renamed, &[w.silas]);
    w.save(vec![secret(format!("Serves {}.", at(w.guard)), &[w.ysra])]);
    w.run_the_step_again();
    assert_known_by(&w.path, renamed, &[]);
    assert_known_by(&w.path, kept, &[w.ysra]);
}

#[test]
fn restoring_a_version_seventeen_checkpoint_makes_its_links_secret_again() {
    let w = old(17);
    let text = format!("Serves {}.", at(w.guard));
    add_secret(&w.path, w.duke, 0, &text, &[w.silas]);
    let edge = w.mention_edge(w.guard);
    open_world(&w.path).unwrap();
    let checkpoint = list_checkpoints(&w.path).unwrap()[0].id.clone();
    let copy = use_temp_checkpoints()
        .join(meta(&w.path, "world_id"))
        .join(format!("{checkpoint}.world"));
    assert_eq!(meta(&copy, "schema_version"), "17", "taken before the step");
    w.save(vec![]);

    restore_checkpoint(&w.path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(
        meta(&w.path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    assert_eq!(get_node(&w.path, w.duke).unwrap().secrets[0].text, text);
    assert_known_by(&w.path, edge, &[w.silas]);
}

#[test]
fn older_worlds_go_all_the_way_up_to_links_nobody_knows() {
    // Version 6 is the first that marks an Edge as made by a mention.
    for version in [6, 12, 16] {
        let w = old(version);
        w.set("hook", &format!("Seen at {}.", at(w.mill)));
        w.set(
            "secrets",
            &format!("{} guards {}.", at(w.guard), at(w.mill)),
        );
        let (link, public) = (w.mention_edge(w.guard), w.mention_edge(w.mill));

        assert_eq!(
            open_world(&w.path).unwrap().schema_version,
            CURRENT_SCHEMA_VERSION,
            "{version}"
        );

        assert_known_by(&w.path, link, &[]);
        assert_public(&w.path, public);
        assert_sound(&w.path);
    }
}

#[test]
fn new_upgraded_and_frozen_worlds_have_the_same_shape() {
    let w = old(17);
    open_world(&w.path).unwrap();
    let dir = tempdir().unwrap();
    let fresh = dir.path().join("fresh.world");
    create_world(&fresh, "Eldermarch").unwrap();
    // The version 18 file as it was left on disk: later steps must bring it to the shape of a new World.
    let frozen = frozen_world(dir.path(), "frozen", 18);
    open_world(&frozen).unwrap();

    for path in [&w.path, &frozen] {
        assert_eq!(columns(path), columns(&fresh), "{}", path.display());
    }
    for path in [&w.path, &frozen, &fresh] {
        let conn = open(path);
        assert_eq!(
            rows(
                &conn,
                "SELECT \"from\", \"table\", on_delete FROM pragma_foreign_key_list('secret_edges')"
            ),
            [
                r#"Text("edge_id")|Text("edges")|Text("CASCADE")"#,
                r#"Text("secret_id")|Text("secrets")|Text("CASCADE")"#,
            ]
        );
        assert_eq!(
            rows(
                &conn,
                "SELECT pk, name FROM pragma_table_info('secret_edges') WHERE pk > 0"
            ),
            [
                r#"Integer(1)|Text("secret_id")"#,
                r#"Integer(2)|Text("edge_id")"#
            ]
        );
        assert_eq!(
            rows(
                &conn,
                "SELECT name FROM pragma_index_info('secret_edges_edge_id')"
            ),
            [r#"Text("edge_id")"#],
            "the index by Edge, {}",
            path.display()
        );
        let (a, b) = (add_node(path, "A"), add_node(path, "B"));
        let edge = add_edge(path, a, b, "knows", false);
        let set =
            |value: i64| conn.execute("UPDATE edges SET secret = ?1 WHERE id = ?2", [value, edge]);
        let start: i64 = conn
            .query_row("SELECT secret FROM edges WHERE id = ?1", [edge], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(start, 0);
        assert!(set(1).is_ok());
        assert!(set(2).is_err(), "only 0 and 1 are flags");
    }
}
