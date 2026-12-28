//! A Node's DM Secrets saved as a list, each with the Nodes that know it (ADR 0034, secrets-and-knowers ticket 02).
//! `NodeContent.secret_list` is the whole truth when it is given: an entry with an id changes that secret in place, an
//! entry without one is new, a stored secret missing from the list goes, and the order is the list's.
mod support;

use std::path::PathBuf;

use support::{open, stored_secrets, use_temp_checkpoints, StoredSecret};
use tempfile::{tempdir, TempDir};
use world_engine::{
    checkpoint_on_open, create_edge, create_node, create_world, delete_node, edges_of_node,
    get_node, history_labels, list_checkpoints, list_labels, list_nodes, list_nodes_with_label,
    list_stubs, node_deletion_impact, node_known_by_count, restore_checkpoint, set_edge_audiences,
    set_node_labels, stale_embeddings, store_embedding, update_node, world_revision, EngineError,
    Node, NodeContent, RestoreChats, SecretContent, VectorIndex, EMBEDDING_DIMENSIONS,
};

const MODEL: &str = "model";

fn new(text: &str, knower_ids: &[i64]) -> SecretContent {
    SecretContent {
        id: None,
        text: text.into(),
        knower_ids: knower_ids.to_vec(),
    }
}

fn kept(id: i64, text: &str, knower_ids: &[i64]) -> SecretContent {
    SecretContent {
        id: Some(id),
        ..new(text, knower_ids)
    }
}

fn stored(id: i64, position: i64, text: &str, knowers: &[i64]) -> StoredSecret {
    StoredSecret {
        id,
        position,
        text: text.into(),
        knowers: knowers.to_vec(),
    }
}

/// The secrets a Node carries, in the shape the World stores them.
fn carried(node: &Node) -> Vec<StoredSecret> {
    node.secret_list
        .iter()
        .map(|s| {
            assert_eq!(s.node_id, node.id);
            let knowers: Vec<i64> = s.knowers.iter().map(|k| k.id).collect();
            stored(s.id, s.position, &s.text, &knowers)
        })
        .collect()
}

/// Duke Perrin with two secrets: Silas Quint and Lady Ysra know the first, Lady Ysra the second.
struct World {
    _dir: TempDir,
    path: PathBuf,
    silas: i64,
    ysra: i64,
    duke: i64,
    first: i64,
    second: i64,
}

const FIRST: &str = "He is a changeling.";
const SECOND: &str = "He gambles.";

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let node = |title: &str| create_node(&path, title).unwrap().id;
    let (silas, ysra, duke) = (node("Silas Quint"), node("Lady Ysra"), node("Duke Perrin"));
    let mut w = World {
        _dir: dir,
        path,
        silas,
        ysra,
        duke,
        first: 0,
        second: 0,
    };
    let saved = w.save(duke, vec![new(FIRST, &[ysra, silas]), new(SECOND, &[ysra])]);
    (w.first, w.second) = (saved[0].id, saved[1].id);
    w
}

impl World {
    fn try_save(&self, id: i64, hook: &str, list: Vec<SecretContent>) -> Result<Node, EngineError> {
        let content = NodeContent {
            title: get_node(&self.path, id).unwrap().title,
            hook: hook.into(),
            // The old field is ignored whenever the list is given.
            secrets: "The old field.".into(),
            secret_list: Some(list),
            ..Default::default()
        };
        update_node(&self.path, id, content, None)
    }

    /// Saves the list and returns what is stored, which the saved Node and a fresh read must both carry.
    fn save(&self, id: i64, list: Vec<SecretContent>) -> Vec<StoredSecret> {
        let saved = self.try_save(id, "", list).unwrap();
        let stored = stored_secrets(&self.path, id);
        assert_eq!(carried(&saved), stored, "the Node the save returns");
        assert_eq!(get_node(&self.path, id).unwrap(), saved);
        stored
    }

    fn duke_secrets(&self) -> Vec<StoredSecret> {
        stored_secrets(&self.path, self.duke)
    }

    fn linked(&self, id: i64) -> Vec<i64> {
        let mut ids: Vec<i64> = edges_of_node(&self.path, id)
            .unwrap()
            .iter()
            .map(|e| e.other_id)
            .collect();
        ids.sort();
        ids
    }

    fn embed_all(&self) {
        for job in stale_embeddings(&self.path, MODEL).unwrap() {
            let vector = [0.5; EMBEDDING_DIMENSIONS];
            let hash = &job.content_hash;
            assert!(
                store_embedding(&self.path, job.node_id, job.index, MODEL, hash, &vector).unwrap()
            );
        }
    }

    fn stale(&self) -> Vec<(i64, VectorIndex)> {
        stale_embeddings(&self.path, MODEL)
            .unwrap()
            .iter()
            .map(|j| (j.node_id, j.index))
            .collect()
    }
}

// ---- saving and reading ------------------------------------------------------------------------

#[test]
fn a_new_list_is_stored_in_its_order_with_who_knows_each_secret() {
    let w = world();

    assert_ne!(w.first, w.second);
    assert_eq!(
        w.duke_secrets(),
        [
            stored(w.first, 0, FIRST, &[w.silas, w.ysra]),
            stored(w.second, 1, SECOND, &[w.ysra]),
        ]
    );
    let duke = get_node(&w.path, w.duke).unwrap();
    let known_by: Vec<&str> = duke.secret_list[0]
        .knowers
        .iter()
        .map(|k| k.title.as_str())
        .collect();
    assert_eq!(known_by, ["Silas Quint", "Lady Ysra"]);
    assert_eq!(duke.secrets, FIRST, "the old field still reads the first");
}

#[test]
fn every_read_of_a_node_carries_its_list() {
    let w = world();
    let label = list_labels(&w.path).unwrap()[0].id;
    set_node_labels(&w.path, w.duke, &[label]).unwrap();
    let duke = |nodes: Vec<Node>| nodes.into_iter().find(|n| n.id == w.duke).unwrap();

    for (name, node) in [
        ("list_nodes", duke(list_nodes(&w.path).unwrap())),
        (
            "list_nodes_with_label",
            duke(list_nodes_with_label(&w.path, label).unwrap()),
        ),
    ] {
        assert_eq!(carried(&node), w.duke_secrets(), "{name}");
    }
    assert_eq!(get_node(&w.path, w.silas).unwrap().secret_list, []);
}

#[test]
fn an_entry_with_an_id_changes_that_secret_and_no_other() {
    let w = world();

    let saved = w.save(
        w.duke,
        vec![
            kept(w.first, FIRST, &[w.ysra, w.silas]),
            kept(w.second, "  He owes the guard. ", &[w.silas]),
        ],
    );

    assert_eq!(
        saved,
        [
            stored(w.first, 0, FIRST, &[w.silas, w.ysra]),
            stored(w.second, 1, "He owes the guard.", &[w.silas]),
        ]
    );
}

#[test]
fn a_reordered_list_moves_the_secrets_and_keeps_their_ids_and_knowers() {
    let w = world();

    let saved = w.save(
        w.duke,
        vec![
            kept(w.second, SECOND, &[w.ysra]),
            new("He is cursed.", &[]),
            kept(w.first, FIRST, &[w.silas, w.ysra]),
        ],
    );

    let added = saved[1].id;
    assert!(added != w.first && added != w.second);
    assert_eq!(
        saved,
        [
            stored(w.second, 0, SECOND, &[w.ysra]),
            stored(added, 1, "He is cursed.", &[]),
            stored(w.first, 2, FIRST, &[w.silas, w.ysra]),
        ]
    );
}

#[test]
fn a_secret_missing_from_the_list_is_deleted_with_who_knew_it() {
    let w = world();

    let saved = w.save(w.duke, vec![kept(w.second, SECOND, &[w.ysra])]);
    assert_eq!(saved, [stored(w.second, 0, SECOND, &[w.ysra])]);

    assert_eq!(w.save(w.duke, vec![]), []);
    let knowers: i64 = open(&w.path)
        .query_row("SELECT COUNT(*) FROM secret_knowers", [], |r| r.get(0))
        .unwrap();
    assert_eq!(knowers, 0);
}

#[test]
fn a_blank_entry_is_dropped_and_deletes_its_secret_when_it_has_an_id() {
    let w = world();

    let saved = w.save(
        w.duke,
        vec![
            new("", &[w.silas]),
            kept(w.first, " \n\t", &[w.silas]),
            new("   ", &[]),
            kept(w.second, SECOND, &[w.ysra]),
        ],
    );

    assert_eq!(saved, [stored(w.second, 0, SECOND, &[w.ysra])]);
}

#[test]
fn an_unchanged_secret_keeps_its_exact_text_and_a_changed_one_is_trimmed() {
    let w = world();
    // Spaces an upgraded World can hold.
    let spaced = "  He is a changeling. \n";
    open(&w.path)
        .execute(
            "UPDATE secrets SET text = ?1 WHERE id = ?2",
            rusqlite::params![spaced, w.first],
        )
        .unwrap();

    let saved = w.save(
        w.duke,
        vec![
            kept(w.first, spaced, &[]),
            kept(w.second, "  He pays. \n", &[]),
        ],
    );

    assert_eq!(
        saved,
        [
            stored(w.first, 0, spaced, &[]),
            stored(w.second, 1, "He pays.", &[]),
        ]
    );
}

#[test]
fn a_node_may_know_its_own_secret_and_a_repeated_knower_is_stored_once() {
    let w = world();

    let saved = w.save(
        w.duke,
        vec![kept(w.first, FIRST, &[w.duke, w.silas, w.duke, w.silas])],
    );

    assert_eq!(saved, [stored(w.first, 0, FIRST, &[w.silas, w.duke])]);
}

// ---- refusals ----------------------------------------------------------------------------------

/// Tries to save a new hook with this list, which must be refused with nothing written.
fn refusal(w: &World, list: Vec<SecretContent>) -> EngineError {
    let state = || {
        (
            support::content(&w.path),
            world_revision(&w.path).unwrap(),
            history_labels(&w.path).unwrap().undo_label,
        )
    };
    let before = state();
    let error = w.try_save(w.duke, "A new hook.", list).unwrap_err();
    assert_eq!(state(), before, "a refused save writes nothing");
    let message = error.to_string();
    assert!(
        !message.contains("lies"),
        "the message has secret text: {message}"
    );
    error
}

#[test]
fn an_id_that_is_not_a_secret_of_this_node_is_refused_and_nothing_is_saved() {
    let w = world();
    let other = w.save(w.ysra, vec![new("She pays the guard.", &[w.silas])])[0].id;

    for id in [other, 9999] {
        let error = refusal(
            &w,
            vec![
                kept(w.first, "He lies.", &[]),
                new("He lies again.", &[]),
                kept(id, "She lies.", &[]),
            ],
        );
        assert!(
            matches!(error, EngineError::SecretNotFound(found) if found == id),
            "{error:?}"
        );
    }
    // A blank entry is no way around it: another Node's secret is not deleted.
    let error = refusal(&w, vec![kept(other, "", &[])]);
    assert!(matches!(error, EngineError::SecretNotFound(_)), "{error:?}");
}

#[test]
fn a_knower_that_does_not_exist_is_refused_and_nothing_is_saved() {
    let w = world();

    for last in [
        kept(w.second, SECOND, &[w.silas, 9999]),
        new("He lies again.", &[9999]),
    ] {
        let error = refusal(&w, vec![kept(w.first, "He lies.", &[w.duke]), last]);
        assert!(
            matches!(error, EngineError::NodeNotFound(9999)),
            "{error:?}"
        );
    }
}

// ---- the Stub rule and mentions ----------------------------------------------------------------

#[test]
fn a_node_is_a_stub_only_while_its_list_is_empty() {
    let w = world();
    let is_stub = || {
        let listed = list_stubs(&w.path).unwrap().iter().any(|n| n.id == w.duke);
        assert_eq!(get_node(&w.path, w.duke).unwrap().stub, listed);
        listed
    };
    assert!(!is_stub());

    w.save(w.duke, vec![kept(w.second, SECOND, &[])]);
    assert!(!is_stub());

    w.save(w.duke, vec![kept(w.second, " ", &[])]);
    assert!(is_stub());
}

#[test]
fn a_mention_in_any_secret_makes_an_edge_that_goes_with_the_last_mention() {
    let w = world();
    let guard = create_node(&w.path, "Boar Guard").unwrap().id;
    let mint = create_node(&w.path, "The Mint").unwrap().id;
    let to_guard = format!("He pays @[Boar Guard](node:{guard}).");
    let to_both = format!("@[Boar Guard](node:{guard}) robbed @[The Mint](node:{mint}).");

    w.save(
        w.duke,
        vec![
            kept(w.first, &to_guard, &[w.silas]),
            kept(w.second, &to_both, &[w.ysra]),
        ],
    );
    // Knowing a secret makes no Edge.
    assert_eq!(w.linked(w.duke), [guard, mint]);

    w.save(w.duke, vec![kept(w.first, &to_guard, &[w.silas])]);
    assert_eq!(w.linked(w.duke), [guard], "the first still mentions it");

    w.save(w.duke, vec![kept(w.first, "He pays no one.", &[w.silas])]);
    assert!(w.linked(w.duke).is_empty());
}

// ---- vectors -----------------------------------------------------------------------------------

#[test]
fn a_changed_added_or_removed_secret_makes_only_the_full_vector_stale() {
    let w = world();
    let first = || kept(w.first, FIRST, &[]);
    for (change, list) in [
        ("changed", vec![first(), kept(w.second, "He owes.", &[])]),
        (
            "added",
            vec![
                first(),
                kept(w.second, "He owes.", &[]),
                new("Cursed.", &[]),
            ],
        ),
        ("removed", vec![first()]),
    ] {
        w.embed_all();
        assert_eq!(w.stale(), []);
        w.save(w.duke, list);
        assert_eq!(w.stale(), [(w.duke, VectorIndex::Full)], "{change}");
    }
}

#[test]
fn a_change_of_who_knows_a_secret_makes_no_vector_stale() {
    let w = world();
    w.embed_all();

    w.save(
        w.duke,
        vec![kept(w.first, FIRST, &[w.duke]), kept(w.second, SECOND, &[])],
    );

    assert_eq!(w.stale(), []);
}

// ---- deleting a Node that knows secrets --------------------------------------------------------

#[test]
fn the_only_knower_can_be_deleted_and_the_secret_falls_back_to_nobody() {
    let w = world();

    delete_node(&w.path, w.ysra).unwrap();

    let duke = get_node(&w.path, w.duke).unwrap();
    assert_eq!(
        carried(&duke),
        [
            stored(w.first, 0, FIRST, &[w.silas]),
            stored(w.second, 1, SECOND, &[]),
        ]
    );
}

#[test]
fn the_known_by_count_is_the_secrets_that_name_the_node() {
    let w = world();
    w.save(w.silas, vec![new("He forges.", &[w.silas, w.duke])]);
    let relic = create_node(&w.path, "Relic").unwrap().id;
    let edge = create_edge(&w.path, w.duke, relic, "hides", false).unwrap();
    // An Edge's Audience is not a secret's knower, and does not count.
    set_edge_audiences(&w.path, edge.id, &[w.silas, w.ysra]).unwrap();
    let count = |id| node_known_by_count(&w.path, id).unwrap();

    assert_eq!(count(w.ysra), 2);
    assert_eq!(count(w.silas), 2, "its own secret and one of the Duke's");
    assert_eq!(count(w.duke), 1, "who knows his own secrets does not count");
    assert_eq!(count(relic), 0);
    assert_eq!(node_deletion_impact(&w.path, w.ysra).unwrap(), 0);
    assert!(matches!(
        node_known_by_count(&w.path, 9999),
        Err(EngineError::NodeNotFound(9999))
    ));
}

// ---- Checkpoints -------------------------------------------------------------------------------

#[test]
fn a_checkpoint_restore_brings_the_secrets_and_their_knowers_back() {
    use_temp_checkpoints();
    let w = world();
    let before = w.duke_secrets();
    checkpoint_on_open(&w.path);
    let checkpoint = list_checkpoints(&w.path).unwrap()[0].id.clone();
    w.save(w.duke, vec![kept(w.second, "He owes.", &[w.silas])]);

    restore_checkpoint(&w.path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(w.duke_secrets(), before);
    assert_eq!(carried(&get_node(&w.path, w.duke).unwrap()), before);
}
