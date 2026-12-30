//! Schema version 19 (ADR 0034, amendment of 2026-12-30, known-by tickets 01, 04, 05 and 06): who knows an Edge, a secret or
//! a Node is stored as a scope with a being-hidden flag. An Edge with Audiences becomes Only these, not hidden, because the file
//! does not say that they hide it. One without becomes Everyone. A secret with knowers becomes Only these and hidden,
//! which is what a DM Secret meant until now. One without becomes Nobody. Of a Node's two vectors the full one is kept
//! and the public one deleted, and a chat loses its "read secrets" mark. A Node with the built-in Secret Label becomes
//! Only these and hidden, or Nobody when its list is empty, and every other Node Everyone. Then the Label goes, unless a
//! Tier uses it. A Label the DM made before version 17 is in `secret_label_upgrade.rs`.
mod support;

use std::path::{Path, PathBuf};

use rusqlite::params;
use sha2::{Digest, Sha256};
use support::links::{
    assert_known, assert_known_by, assert_public, entries, everyone, hidden_by, known_by, nobody,
    node_known_by, only, viewers,
};
use support::{
    add_edge, add_node, add_secret, assert_sound, columns, content, frozen_world, label_id,
    label_node, meta, open, rows, stored_node_known_by, use_temp_checkpoints,
};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_label, create_world, delete_conversation, embedding_progress, get_node,
    list_checkpoints, list_conversations, list_labels, load_conversation, open_world, rename_label,
    restore_checkpoint, save_card, save_conversation, semantic_search, set_edge_known_by,
    set_node_known_by, set_node_labels, stale_embeddings, CardContent, ConversationKind,
    ConversationRecord, ConversationSummary, KnownByContent, KnownByLevel, KnownByScope,
    RestoreChats, CURRENT_SCHEMA_VERSION, EMBEDDING_DIMENSIONS,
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

    /// Puts the built-in Secret Label on a Node beside these Labels, known by these Nodes, as version 18 stored it.
    fn secret_node(&self, node: i64, labels: &[&str], knowers: &[i64]) {
        for name in labels.iter().chain(&["Secret"]) {
            label_node(&self.path, node, label_id(&self.path, name));
        }
        for knower in knowers {
            open(&self.path)
                .execute(
                    "INSERT INTO node_knowers (node_id, knower_id) VALUES (?1, ?2)",
                    [node, *knower],
                )
                .unwrap();
        }
    }

    /// Puts the built-in Secret Label in the City Tier.
    fn secret_label_in_a_tier(&self) {
        open(&self.path)
            .execute(
                "INSERT INTO tier_labels (label_id, tier_id)
                 SELECT l.id, t.id FROM labels l, tiers t WHERE l.name = 'Secret' AND t.name = 'City'",
                [],
            )
            .unwrap();
    }

    /// The names of the Labels on a Node, in the order the card shows them.
    fn labels(&self, node: i64) -> Vec<String> {
        let labels = get_node(&self.path, node).unwrap().labels;
        labels.into_iter().map(|l| l.name).collect()
    }

    /// Stores a vector as version 18 did, made from `text`. It points along `axis`, so only a query along it finds it.
    fn vector(&self, node: i64, kind: &str, text: &str, axis: usize) {
        let hash: String = Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let blob: Vec<u8> = along(axis).iter().flat_map(|x| x.to_le_bytes()).collect();
        open(&self.path)
            .execute(
                "INSERT INTO node_vectors (node_id, kind, model, content_hash, vector)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![node, kind, MODEL, hash, blob],
            )
            .unwrap();
    }

    /// Stores a chat as version 18 did, with its mark. `at` is when it was made and last saved.
    fn chat(&self, id: &str, kind: &str, at: i64, read_secrets: bool, body: &str) {
        open(&self.path)
            .execute(
                "INSERT INTO conversations (id, created_ms, updated_ms, title, turns, read_secrets, body, kind)
                 VALUES (?1, ?2, ?2, 'Who rules?', 2, ?3, ?4, ?5)",
                params![id, at, read_secrets, body, kind],
            )
            .unwrap();
    }

    /// The path of the Checkpoint the upgrade took, and its id.
    fn checkpoint(&self) -> (PathBuf, String) {
        let id = list_checkpoints(&self.path).unwrap()[0].id.clone();
        let copy = use_temp_checkpoints()
            .join(meta(&self.path, "world_id"))
            .join(format!("{id}.world"));
        assert_eq!(meta(&copy, "schema_version"), "18", "taken before the step");
        (copy, id)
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

const MODEL: &str = "model";

fn along(axis: usize) -> Vec<f32> {
    let mut v = vec![0.0; EMBEDDING_DIMENSIONS];
    v[axis] = 1.0;
    v
}

/// The Nodes that need a vector, one entry per vector.
fn stale(path: &Path) -> Vec<i64> {
    let jobs = stale_embeddings(path, MODEL).unwrap();
    jobs.iter().map(|j| j.node_id).collect()
}

/// The Nodes whose vector points along `axis`.
fn found(path: &Path, axis: usize) -> Vec<i64> {
    let hits = semantic_search(path, MODEL, &along(axis), 10).unwrap();
    hits.iter().map(|h| h.id).collect()
}

fn chats(path: &Path) -> Vec<ConversationSummary> {
    list_conversations(path, ConversationKind::Assistant).unwrap()
}

/// Every row of the two tables that `content` leaves out.
fn vectors_and_chats(path: &Path) -> [Vec<String>; 2] {
    ["node_vectors", "conversations"]
        .map(|table| rows(&open(path), &format!("SELECT * FROM {table}")))
}

/// The Labels named Secret, whatever the letter case: the id, and whether it is built in.
fn secret_label(path: &Path) -> Vec<(i64, bool)> {
    list_labels(path)
        .unwrap()
        .into_iter()
        .filter(|l| l.name.eq_ignore_ascii_case("secret"))
        .map(|l| (l.id, l.builtin))
        .collect()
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
            "nodes.known_by_scope TEXT not_null=1",
            "nodes.being_hidden INTEGER not_null=1",
            "secrets.known_by_scope TEXT not_null=1",
            "secrets.being_hidden INTEGER not_null=1",
        ]
    );
}

#[test]
fn a_world_stores_one_vector_per_node_and_no_mark_on_a_chat() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    create_world(&path, "Eldermarch").unwrap();

    let made: Vec<String> = columns(&path)
        .into_iter()
        .filter(|c| c.starts_with("node_vectors") || c.starts_with("conversations"))
        .collect();

    assert_eq!(
        made,
        [
            "conversations.id TEXT not_null=0",
            "conversations.created_ms INTEGER not_null=1",
            "conversations.updated_ms INTEGER not_null=1",
            "conversations.title TEXT not_null=1",
            "conversations.turns INTEGER not_null=1",
            "conversations.body TEXT not_null=1",
            "conversations.kind TEXT not_null=1",
            "node_vectors.node_id INTEGER not_null=0",
            "node_vectors.model TEXT not_null=1",
            "node_vectors.content_hash TEXT not_null=1",
            "node_vectors.vector BLOB not_null=1",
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
            .filter(|(table, _)| !["edges", "secrets", "nodes", "labels"].contains(&table.as_str()))
            .collect();
        let sql = "SELECT id, source, target, predicate, containment, from_mention, time_state, certainty, secret FROM edges";
        found.push(("edges".into(), rows(&open(path), sql)));
        let sql = "SELECT id, node_id, position, text FROM secrets";
        found.push(("secrets".into(), rows(&open(path), sql)));
        let sql = "SELECT id, title, hook, traits FROM nodes";
        found.push(("nodes".into(), rows(&open(path), sql)));
        // The one row that goes. No Node carries it here.
        let sql = "SELECT id, name, builtin FROM labels WHERE name <> 'Secret'";
        found.push(("labels".into(), rows(&open(path), sql)));
        found
    };
    let before = rest(&w.path);

    open_world(&w.path).unwrap();

    assert_eq!(rest(&w.path), before);
    assert_sound(&w.path);
}

#[test]
fn public_vectors_go_and_full_ones_stay_so_only_what_was_stale_is_indexed_again() {
    let w = old(18);
    add_secret(&w.path, w.harasia, 0, "It is built on bones.", &[w.cult]);
    let full = "Harasia\nDM Secrets: It is built on bones.";
    w.vector(w.harasia, "public", "Harasia", 1);
    w.vector(w.harasia, "full", full, 2);
    // Only the full one, as a secret Node had.
    w.vector(w.kazan, "full", "Kazan", 3);
    // Its public vector was made again after an edit, and its full one not yet.
    w.vector(w.cult, "public", "The Cult", 4);
    w.vector(w.cult, "full", "The Old Cult", 5);
    // The Merchants were not indexed to the end.
    w.vector(w.merchants, "public", "Merchants", 6);

    open_world(&w.path).unwrap();

    assert_eq!(stale(&w.path), [w.cult, w.merchants]);
    let progress = embedding_progress(&w.path, MODEL).unwrap();
    assert_eq!((progress.nodes, progress.embedded), (4, 2));
    assert_eq!(found(&w.path, 2), [w.harasia], "by the vector it had");
    assert_eq!(found(&w.path, 3), [w.kazan]);
    for axis in [1, 4, 5, 6] {
        assert!(found(&w.path, axis).is_empty(), "axis {axis}");
    }
    let kept = "SELECT node_id FROM node_vectors";
    assert_eq!(rows(&open(&w.path), kept).len(), 3, "the full ones");
}

#[test]
fn every_chat_keeps_its_text_and_times_and_loses_only_its_mark() {
    let w = old(18);
    let body = r#"{"includeSecrets":true,"turns":[]}"#;
    w.chat("read", "assistant", 20, true, body);
    w.chat("plain", "assistant", 10, false, "{}");
    w.chat("summary", "onboarding_summary", 30, false, "{}");
    let rest = "SELECT id, created_ms, updated_ms, title, turns, body, kind FROM conversations";
    let before = rows(&open(&w.path), rest);

    open_world(&w.path).unwrap();

    assert_eq!(rows(&open(&w.path), rest), before);
    let ids: Vec<String> = chats(&w.path).into_iter().map(|c| c.id).collect();
    assert_eq!(ids, ["read", "plain"]);
    assert_eq!(load_conversation(&w.path, "read").unwrap().body, body);
    let more = ConversationRecord {
        kind: ConversationKind::Assistant,
        title: "Who rules?".into(),
        turns: 3,
        body: "longer".into(),
    };
    let saved = save_conversation(&w.path, Some("read"), &more).unwrap();
    assert_eq!((saved.created_ms, saved.turns), (20, 3));
}

// The upgrade writes each chat's row again. Its old text must not stay behind in a freed page of the file (ADR 0023).
#[test]
fn a_chat_deleted_after_the_upgrade_leaves_no_text_in_the_world_or_the_checkpoint() {
    let holds = |path: &Path| {
        let bytes = std::fs::read(path).unwrap();
        bytes.windows(13).any(|w| w == b"Stonemere-QX7")
    };
    let w = old(18);
    // Long enough to spill onto overflow pages.
    let body = "The crown lies under Stonemere-QX7. ".repeat(400);
    w.chat("gone", "assistant", 10, true, &body);
    open_world(&w.path).unwrap();
    let (copy, _) = w.checkpoint();
    assert!(holds(&w.path) && holds(&copy));

    delete_conversation(&w.path, "gone").unwrap();

    assert!(!holds(&w.path), "in the World file");
    assert!(!holds(&copy), "in the Checkpoint");
}

#[test]
fn restoring_the_checkpoint_from_before_the_upgrade_keeps_or_brings_back_the_chats() {
    let w = old(18);
    w.chat("old", "assistant", 10, true, "as it was");
    w.vector(w.harasia, "public", "Harasia", 1);
    w.vector(w.harasia, "full", "Harasia", 2);
    open_world(&w.path).unwrap();
    let as_it_was = chats(&w.path);
    let (_, checkpoint) = w.checkpoint();
    let record = |body: &str| ConversationRecord {
        kind: ConversationKind::Assistant,
        title: "Who rules?".into(),
        turns: 3,
        body: body.into(),
    };
    save_conversation(&w.path, Some("old"), &record("since")).unwrap();
    let newer = save_conversation(&w.path, None, &record("newer")).unwrap();
    let now = chats(&w.path);

    restore_checkpoint(&w.path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(meta(&w.path, "schema_version"), "19");
    assert_eq!(chats(&w.path), now);
    let body = |id: &str| load_conversation(&w.path, id).unwrap().body;
    assert_eq!(
        (body("old"), body(&newer.id)),
        ("since".into(), "newer".into())
    );
    // A restore marks every vector stale, and each Node needs just one.
    assert_eq!(stale(&w.path), [w.harasia, w.kazan, w.cult, w.merchants]);

    restore_checkpoint(&w.path, &checkpoint, RestoreChats::AsTheyWere).unwrap();

    assert_eq!(chats(&w.path), as_it_was);
    assert_eq!(body("old"), "as it was");
}

#[test]
fn running_the_step_twice_changes_no_vector_and_no_chat() {
    let w = old(18);
    w.vector(w.harasia, "public", "Harasia", 1);
    w.vector(w.harasia, "full", "Harasia", 2);
    w.chat("old", "assistant", 10, true, "{}");
    open_world(&w.path).unwrap();
    let upgraded = vectors_and_chats(&w.path);
    assert_eq!(upgraded.each_ref().map(Vec::len), [1, 1]);

    w.run_the_step_again();

    assert_eq!(vectors_and_chats(&w.path), upgraded);
    assert_eq!(found(&w.path, 2), [w.harasia]);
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
    let (_, checkpoint) = w.checkpoint();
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

// ---- Nodes, and the Secret Label ---------------------------------------------------------------

#[test]
fn a_secret_node_becomes_hidden_by_its_knowers_or_known_to_nobody_and_every_other_everyone() {
    let w = old(18);
    // It may know itself.
    w.secret_node(w.cult, &["Faction"], &[w.cult, w.merchants]);
    w.secret_node(w.harasia, &["City"], &[]);

    open_world(&w.path).unwrap();

    let known = |node: i64| stored_node_known_by(&w.path, node);
    let both = vec![w.cult, w.merchants];
    assert_eq!(known(w.cult), ("some".into(), 1, both));
    assert_eq!(known(w.harasia), ("nobody".into(), 0, vec![]));
    for node in [w.kazan, w.merchants] {
        assert_eq!(known(node), ("everyone".into(), 0, vec![]));
    }
    let level = |node: i64| node_known_by(&w.path, node).level;
    assert_eq!(level(w.cult), KnownByLevel::Secret);
    assert_eq!(level(w.harasia), KnownByLevel::Unknown);
    assert_eq!(level(w.kazan), KnownByLevel::Public);
}

#[test]
fn the_secret_label_goes_and_a_node_left_with_no_label_gets_unsorted() {
    let w = old(18);
    w.secret_node(w.cult, &["Faction", "Family"], &[w.merchants]);
    w.secret_node(w.harasia, &[], &[]);
    label_node(&w.path, w.kazan, label_id(&w.path, "City"));

    open_world(&w.path).unwrap();

    assert!(secret_label(&w.path).is_empty(), "no such Label is left");
    assert_eq!(w.labels(w.cult), ["Faction", "Family"]);
    assert_eq!(w.labels(w.harasia), ["Unsorted"]);
    assert_eq!(w.labels(w.kazan), ["City"]);
    assert_sound(&w.path);
    // The name is free, and a Label that takes it says nothing about who knows a Node.
    let made = create_label(&w.path, "Secret").unwrap();
    assert!(!made.builtin);
    set_node_labels(&w.path, w.kazan, &[made.id]).unwrap();
    let public = ("everyone".to_string(), 0, vec![]);
    assert_eq!(stored_node_known_by(&w.path, w.kazan), public);
}

#[test]
fn a_secret_label_that_a_tier_uses_stays_on_its_nodes_as_an_ordinary_one() {
    let w = old(18);
    w.secret_node(w.cult, &["Faction"], &[w.merchants]);
    w.secret_node(w.harasia, &[], &[]);
    w.secret_label_in_a_tier();
    let id = label_id(&w.path, "Secret");
    // The colour and the order of a Label are those of its Tier.
    let kept = || {
        [
            "SELECT id, name, position, colour_slot FROM tiers",
            "SELECT label_id, tier_id FROM tier_labels",
            "SELECT node_id, label_id FROM node_labels",
        ]
        .map(|sql| rows(&open(&w.path), sql))
    };
    let before = kept();

    open_world(&w.path).unwrap();

    assert_eq!(kept(), before);
    assert_eq!(secret_label(&w.path), [(id, false)]);
    assert_eq!(w.labels(w.cult), ["Faction", "Secret"]);
    assert_eq!(w.labels(w.harasia), ["Secret"]);
    // Who knows the Nodes is taken over all the same.
    let known = |node: i64| stored_node_known_by(&w.path, node);
    assert_eq!(known(w.cult), ("some".into(), 1, vec![w.merchants]));
    assert_eq!(known(w.harasia), ("nobody".into(), 0, vec![]));
    assert_sound(&w.path);
    // The DM can do with it what they can do with any Label of their own.
    assert_eq!(rename_label(&w.path, id, "Hush").unwrap().name, "Hush");
    assert_eq!(known(w.harasia), ("nobody".into(), 0, vec![]));
}

#[test]
fn an_unused_secret_label_goes_and_stays_only_for_a_tier() {
    for in_tier in [false, true] {
        let w = old(18);
        if in_tier {
            w.secret_label_in_a_tier();
        }

        open_world(&w.path).unwrap();

        let left = secret_label(&w.path);
        assert_eq!(left.len(), usize::from(in_tier));
        assert!(left.iter().all(|(_, builtin)| !builtin));
    }
}

#[test]
fn only_a_node_that_lost_the_label_is_indexed_again() {
    let w = old(18);
    w.secret_node(w.cult, &["Faction"], &[]);
    label_node(&w.path, w.kazan, label_id(&w.path, "City"));
    w.vector(w.cult, "full", "The Cult\nType: Faction, Secret", 1);
    w.vector(w.kazan, "full", "Kazan\nType: City", 2);
    for (node, title, axis) in [(w.harasia, "Harasia", 3), (w.merchants, "Merchants", 4)] {
        w.vector(node, "full", title, axis);
    }

    open_world(&w.path).unwrap();

    assert_eq!(stale(&w.path), [w.cult], "its text names its Labels");
}

#[test]
fn running_the_step_twice_changes_no_node_and_no_label_the_dm_made_since() {
    let w = old(18);
    w.secret_node(w.cult, &["Faction"], &[w.merchants]);
    w.secret_node(w.harasia, &[], &[]);
    open_world(&w.path).unwrap();
    let upgraded = content(&w.path);
    w.run_the_step_again();
    assert_eq!(content(&w.path), upgraded);

    // An ordinary Label of that name, on a public Node, on one with knowers, and on one that lost its own.
    set_node_known_by(&w.path, w.cult, only(&[w.kazan])).unwrap();
    set_node_known_by(&w.path, w.harasia, everyone()).unwrap();
    let made = create_label(&w.path, "Secret").unwrap().id;
    for node in [w.cult, w.harasia, w.kazan] {
        set_node_labels(&w.path, node, &[made]).unwrap();
    }
    let since = content(&w.path);

    w.run_the_step_again();

    assert_eq!(content(&w.path), since);
}

#[test]
fn running_the_step_twice_keeps_a_label_that_stayed_for_its_tier() {
    let w = old(18);
    w.secret_node(w.cult, &[], &[w.merchants]);
    w.secret_label_in_a_tier();
    open_world(&w.path).unwrap();
    set_node_known_by(&w.path, w.cult, everyone()).unwrap();
    open(&w.path)
        .execute("DELETE FROM tier_labels", [])
        .unwrap();
    let since = content(&w.path);

    w.run_the_step_again();

    assert_eq!(content(&w.path), since);
}

#[test]
fn restoring_the_checkpoint_from_before_the_upgrade_upgrades_its_nodes_again() {
    let w = old(18);
    w.secret_node(w.cult, &["Faction"], &[w.merchants]);
    open_world(&w.path).unwrap();
    let upgraded = content(&w.path);
    let (_, checkpoint) = w.checkpoint();
    set_node_known_by(&w.path, w.cult, everyone()).unwrap();
    create_label(&w.path, "Secret").unwrap();

    restore_checkpoint(&w.path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    let nodes_and_labels = |all: Vec<(String, Vec<String>)>| -> Vec<_> {
        let kept = ["nodes", "labels", "node_labels", "node_knowers"];
        all.into_iter()
            .filter(|(table, _)| kept.contains(&table.as_str()))
            .collect()
    };
    let now = nodes_and_labels(content(&w.path));
    assert_eq!(now, nodes_and_labels(upgraded));
    assert_eq!(now.len(), 4);
}

#[test]
fn a_secret_node_of_version_seventeen_keeps_who_knows_it_all_the_way_up() {
    let w = old(17);
    w.secret_node(w.cult, &["Faction"], &[w.merchants]);
    w.secret_node(w.harasia, &[], &[]);

    assert_eq!(open_world(&w.path).unwrap().schema_version, 19);

    let known = |node: i64| stored_node_known_by(&w.path, node);
    assert_eq!(known(w.cult), ("some".into(), 1, vec![w.merchants]));
    assert_eq!(known(w.harasia), ("nobody".into(), 0, vec![]));
    assert_eq!(w.labels(w.cult), ["Faction"]);
    assert_eq!(w.labels(w.harasia), ["Unsorted"]);
}

#[test]
fn worlds_from_before_the_label_end_without_it_and_with_every_node_public() {
    // Version 3 has no Labels yet, version 6 no Tiers, and version 16 no built-in Secret Label.
    for version in [3, 6, 12, 16] {
        let w = old(version);

        open_world(&w.path).unwrap();

        assert!(secret_label(&w.path).is_empty(), "from {version}");
        for node in [w.harasia, w.kazan, w.cult, w.merchants] {
            let public = ("everyone".to_string(), 0, vec![]);
            assert_eq!(stored_node_known_by(&w.path, node), public);
        }
        assert_sound(&w.path);
    }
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
        let labels = |path: &Path| rows(&open(path), "SELECT name, builtin FROM labels");
        assert_eq!(labels(path), labels(&fresh), "{}", path.display());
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

        let public = ("everyone".to_string(), 0, vec![]);
        assert_eq!(stored_node_known_by(path, a), public);
        for (sql, fits) in [
            ("UPDATE nodes SET known_by_scope = 'some'", true),
            ("UPDATE nodes SET known_by_scope = 'nobody'", true),
            ("UPDATE nodes SET known_by_scope = 'secret'", false),
            ("UPDATE nodes SET being_hidden = 1", true),
            ("UPDATE nodes SET being_hidden = 2", false),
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

        let c = add_node(path, "C");
        let insert = "INSERT INTO node_vectors (node_id, model, content_hash, vector) VALUES (?1, 'm', 'h', x'00')";
        conn.execute(insert, [c]).unwrap();
        assert!(conn.execute(insert, [c]).is_err(), "one vector per Node");
        conn.execute("DELETE FROM nodes WHERE id = ?1", [c])
            .unwrap();
        let left = rows(&conn, "SELECT node_id FROM node_vectors");
        assert!(left.is_empty(), "a Node's vector goes with it");
    }
}
