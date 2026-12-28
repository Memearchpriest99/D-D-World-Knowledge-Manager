//! A secret Node and search (ADR 0034, ADR 0012, secrets-and-knowers ticket 05). It has only the full vector, so the public
//! search never returns it. The Secret Label decides that in the write that changes it, undo and redo included, and again
//! when the search is asked, so a public vector left in the file by any route never matches. The DM's own title search
//! finds the Node as before. The lore sent to the model is in `crates/embeddings/tests/secret_nodes.rs`.
mod support;

use std::path::{Path, PathBuf};

use rusqlite::params;
use sha2::{Digest, Sha256};
use support::{
    add_label, add_node, frozen_world, label_id, label_node, open, use_temp_checkpoints,
};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_node, create_world, embedding_progress, get_node, keyword_search, open_world, redo,
    search_nodes, semantic_search, set_node_labels, stale_embeddings, store_embedding, undo,
    update_node, EmbeddingJob, NodeContent, SecretContent, VectorIndex, EMBEDDING_DIMENSIONS,
};

const MODEL: &str = "model";
const PUBLIC: VectorIndex = VectorIndex::Public;
const FULL: VectorIndex = VectorIndex::Full;

/// The vector every test stores for a Node, and the query that matches only it: an axis of its own.
fn axis(node: i64) -> Vec<f32> {
    let mut v = vec![0.0; EMBEDDING_DIMENSIONS];
    v[node as usize] = 1.0;
    v
}

fn node(path: &Path, title: &str, hook: &str, secrets: &[&str]) -> i64 {
    let id = create_node(path, title).unwrap().id;
    let content = NodeContent {
        title: title.into(),
        hook: hook.into(),
        secrets: secrets
            .iter()
            .map(|text| SecretContent {
                text: text.to_string(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    update_node(path, id, content, None).unwrap();
    id
}

/// The Quiet Hand is a public Faction to begin with. The Duke is public and holds a secret.
struct World {
    _dir: TempDir,
    path: PathBuf,
    cult: i64,
    duke: i64,
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let cult = node(&path, "The Quiet Hand", "A cabal of poisoners.", &[]);
    let duke = node(
        &path,
        "Duke Perrin",
        "Lord of the marches.",
        &["He is a changeling."],
    );
    let w = World {
        _dir: dir,
        path,
        cult,
        duke,
    };
    w.set_labels(cult, &["Faction"]);
    w.set_labels(duke, &["Person"]);
    w
}

impl World {
    fn set_labels(&self, node: i64, names: &[&str]) {
        let ids: Vec<i64> = names.iter().map(|n| label_id(&self.path, n)).collect();
        set_node_labels(&self.path, node, &ids).unwrap();
    }

    fn refresh(&self) {
        refresh(&self.path);
    }

    /// Whether a search with the Node's own vector returns it.
    fn found(&self, node: i64, index: VectorIndex) -> bool {
        found(&self.path, node, index)
    }

    fn stored(&self, node: i64, index: VectorIndex) -> bool {
        stored(&self.path, node, index)
    }
}

/// Stores every stale vector, as the background refresh does.
fn refresh(path: &Path) {
    for job in stale_embeddings(path, MODEL).unwrap() {
        assert!(store(path, &job));
    }
}

fn store(path: &Path, job: &EmbeddingJob) -> bool {
    let vector = axis(job.node_id);
    store_embedding(
        path,
        job.node_id,
        job.index,
        MODEL,
        &job.content_hash,
        &vector,
    )
    .unwrap()
}

fn found(path: &Path, node: i64, index: VectorIndex) -> bool {
    semantic_search(path, MODEL, &axis(node), index, 10)
        .unwrap()
        .iter()
        .any(|h| h.id == node)
}

/// Whether the World file holds this vector of the Node, fresh or stale.
fn stored(path: &Path, node: i64, index: VectorIndex) -> bool {
    let kind = if index == PUBLIC { "public" } else { "full" };
    open(path)
        .query_row(
            "SELECT COUNT(*) FROM node_vectors WHERE node_id = ?1 AND kind = ?2",
            params![node, kind],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
        > 0
}

fn hash_of(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Puts a public vector in the file by hand, tagged as made from `text`, whatever the engine would allow.
fn plant_public_vector(path: &Path, node: i64, text: &str) {
    let blob: Vec<u8> = axis(node).iter().flat_map(|x| x.to_le_bytes()).collect();
    open(path)
        .execute(
            "INSERT OR REPLACE INTO node_vectors (node_id, kind, model, content_hash, vector)
             VALUES (?1, 'public', ?2, ?3, ?4)",
            params![node, MODEL, hash_of(text), blob],
        )
        .unwrap();
}

fn stale_of(path: &Path, node: i64) -> Vec<VectorIndex> {
    stale_embeddings(path, MODEL)
        .unwrap()
        .iter()
        .filter(|j| j.node_id == node)
        .map(|j| j.index)
        .collect()
}

// ---- which vectors exist -------------------------------------------------------------------------

#[test]
fn a_secret_node_has_only_a_full_vector_and_counts_as_indexed_with_it() {
    let w = world();
    w.set_labels(w.cult, &["Faction", "Secret"]);

    assert_eq!(stale_of(&w.path, w.cult), [FULL], "no public text is made");
    assert_eq!(stale_of(&w.path, w.duke), [PUBLIC, FULL]);
    w.refresh();

    let progress = embedding_progress(&w.path, MODEL).unwrap();
    assert_eq!((progress.nodes, progress.embedded), (2, 2));
    assert!(stale_embeddings(&w.path, MODEL).unwrap().is_empty());
    assert!(!w.stored(w.cult, PUBLIC));
}

#[test]
fn a_secret_node_is_not_in_the_public_index_or_its_keyword_search() {
    let w = world();
    w.set_labels(w.cult, &["Faction", "Secret"]);
    w.refresh();

    assert!(!w.found(w.cult, PUBLIC));
    assert!(w.found(w.cult, FULL), "the full index still finds it");
    for query in ["Quiet", "poisoners"] {
        let hits = keyword_search(&w.path, query, 10).unwrap();
        assert!(hits.is_empty(), "{query}: {hits:?}");
    }
    assert_eq!(keyword_search(&w.path, "Perrin", 10).unwrap()[0].id, w.duke);
}

#[test]
fn secret_nodes_take_no_place_among_the_results() {
    let w = world();
    // The secret Nodes match best and come first, more of them than the limit.
    let mill = node(&w.path, "A mill by the brook in the vale", "", &[]);
    for i in 0..8 {
        let id = node(&w.path, &format!("Mill {i}"), "Mill mill.", &[]);
        w.set_labels(id, &["Secret"]);
    }
    w.refresh();

    let hits = keyword_search(&w.path, "mill", 3).unwrap();
    assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), [mill]);

    let mut query = axis(mill);
    for x in &mut query {
        *x += 1.0;
    }
    let near = semantic_search(&w.path, MODEL, &query, PUBLIC, 3).unwrap();
    let ids: Vec<i64> = near.iter().map(|h| h.id).collect();
    assert_eq!(ids, [mill, w.cult, w.duke], "every public Node is returned");
}

// ---- the Label takes effect in the write that changes it -----------------------------------------

#[test]
fn adding_the_label_removes_the_public_vector_in_the_same_write() {
    let w = world();
    w.refresh();
    assert!(w.found(w.cult, PUBLIC));

    w.set_labels(w.cult, &["Faction", "Secret"]);

    assert!(!w.stored(w.cult, PUBLIC), "nothing has refreshed yet");
    assert!(!w.found(w.cult, PUBLIC));
    assert!(keyword_search(&w.path, "Quiet", 10).unwrap().is_empty());
    assert!(w.found(w.duke, PUBLIC), "another Node keeps its vector");
}

#[test]
fn removing_the_label_brings_the_node_back_once_its_public_vector_exists() {
    let w = world();
    w.set_labels(w.cult, &["Faction", "Secret"]);
    w.refresh();

    w.set_labels(w.cult, &["Faction"]);

    assert_eq!(
        keyword_search(&w.path, "Quiet", 10).unwrap()[0].id,
        w.cult,
        "keywords need no vector"
    );
    assert!(!w.found(w.cult, PUBLIC));
    assert!(stale_of(&w.path, w.cult).contains(&PUBLIC));
    w.refresh();
    assert!(w.found(w.cult, PUBLIC));
}

#[test]
fn undo_and_redo_of_adding_the_label_act_on_search_as_the_change_itself_does() {
    let w = world();
    w.refresh();
    w.set_labels(w.cult, &["Faction", "Secret"]);
    w.refresh();

    undo(&w.path).unwrap();
    assert!(!get_node(&w.path, w.cult).unwrap().secret);
    assert_eq!(keyword_search(&w.path, "Quiet", 10).unwrap().len(), 1);
    w.refresh();
    assert!(w.found(w.cult, PUBLIC));

    redo(&w.path).unwrap();
    assert!(!w.stored(w.cult, PUBLIC), "gone in the redo's own write");
    assert!(!w.found(w.cult, PUBLIC));
    assert!(keyword_search(&w.path, "Quiet", 10).unwrap().is_empty());
}

#[test]
fn undoing_the_removal_of_the_label_removes_the_public_vector_again() {
    let w = world();
    w.set_labels(w.cult, &["Faction", "Secret"]);
    w.refresh();
    w.set_labels(w.cult, &["Faction"]);
    w.refresh();
    assert!(w.found(w.cult, PUBLIC));

    undo(&w.path).unwrap();
    assert!(get_node(&w.path, w.cult).unwrap().secret);
    assert!(!w.stored(w.cult, PUBLIC), "gone in the undo's own write");
    assert!(!w.found(w.cult, PUBLIC));
    assert!(keyword_search(&w.path, "Quiet", 10).unwrap().is_empty());

    redo(&w.path).unwrap();
    w.refresh();
    assert!(w.found(w.cult, PUBLIC));
}

// ---- a public vector that should not be there ----------------------------------------------------

#[test]
fn a_public_vector_left_in_the_file_never_matches_a_secret_node() {
    let w = world();
    // The planting works: on a public Node such a vector is fresh, and it matches.
    plant_public_vector(
        &w.path,
        w.duke,
        "Duke Perrin\nType: Person\nHook: Lord of the marches.",
    );
    assert!(w.found(w.duke, PUBLIC));
    w.set_labels(w.cult, &["Faction", "Secret"]);

    // Made while the Node was public, and as a build that ignores the rule would make it now.
    for labels in ["Faction", "Faction, Secret"] {
        let text = format!("The Quiet Hand\nType: {labels}\nHook: A cabal of poisoners.");
        plant_public_vector(&w.path, w.cult, &text);
        assert!(w.stored(w.cult, PUBLIC));
        assert!(!w.found(w.cult, PUBLIC), "Type: {labels}");
        assert!(
            !stale_of(&w.path, w.cult).contains(&PUBLIC),
            "no refresh is asked to replace it"
        );
    }
}

#[test]
fn a_public_vector_made_before_the_label_was_added_is_refused_when_it_arrives() {
    let w = world();
    let jobs = stale_embeddings(&w.path, MODEL).unwrap();
    let late = jobs
        .iter()
        .find(|j| j.node_id == w.cult && j.index == PUBLIC)
        .unwrap();
    w.set_labels(w.cult, &["Faction", "Secret"]);

    assert!(!store(&w.path, late));
    let labelled = EmbeddingJob {
        content_hash: hash_of("The Quiet Hand\nType: Faction, Secret\nHook: A cabal of poisoners."),
        ..late.clone()
    };
    assert!(!store(&w.path, &labelled), "nor with today's Labels");
    assert!(!w.stored(w.cult, PUBLIC));
}

#[test]
fn a_node_that_an_upgrade_made_secret_is_not_found_by_its_old_public_vector() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 16);
    let cult = add_node(&path, "The Quiet Hand");
    let own = add_label(&path, "Secret");
    label_node(&path, cult, own);
    // Version 16 embedded the Label as any other.
    plant_public_vector(&path, cult, "The Quiet Hand\nType: Secret");

    open_world(&path).unwrap();

    assert!(get_node(&path, cult).unwrap().secret);
    assert!(!found(&path, cult, PUBLIC));
    assert_eq!(stale_of(&path, cult), [FULL]);
}

// ---- what stays as it was ------------------------------------------------------------------------

#[test]
fn a_node_that_only_holds_a_secret_keeps_both_vectors_and_stays_in_public_search() {
    let w = world();
    assert_eq!(stale_of(&w.path, w.duke), [PUBLIC, FULL]);
    w.refresh();

    assert!(w.found(w.duke, PUBLIC));
    assert!(w.found(w.duke, FULL));
    assert_eq!(
        keyword_search(&w.path, "marches", 10).unwrap()[0].id,
        w.duke
    );
    assert!(keyword_search(&w.path, "changeling", 10)
        .unwrap()
        .is_empty());
}

#[test]
fn the_dms_title_search_and_so_the_mention_list_still_find_a_secret_node() {
    let w = world();
    w.set_labels(w.cult, &["Faction", "Secret"]);

    for label in [None, Some("Secret"), Some("Faction")] {
        let label = label.map(|name| label_id(&w.path, name));
        let hits = search_nodes(&w.path, "quiet", label).unwrap();
        assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), [w.cult]);
    }
}
