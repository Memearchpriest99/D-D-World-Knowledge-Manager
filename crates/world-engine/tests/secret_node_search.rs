//! A Node that not everyone knows, and search (ADR 0034, amendment of 2026-12-30): it is indexed and found like any other,
//! by meaning, by keyword and by title. Who knows it is no part of its text, so a change of that makes no vector stale. The lore sent to the model is in `crates/embeddings/tests/secret_nodes.rs`.
mod support;

use std::path::{Path, PathBuf};

use support::label_id;
use support::links::{hidden_by, nobody, only};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_node, create_world, embedding_progress, keyword_search, redo, search_nodes,
    semantic_search, set_node_known_by, set_node_labels, stale_embeddings, store_embedding, undo,
    update_node, NodeContent, SecretContent, EMBEDDING_DIMENSIONS,
};

const MODEL: &str = "model";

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

    /// Stores every stale vector, as the background refresh does.
    fn refresh(&self) {
        for job in stale_embeddings(&self.path, MODEL).unwrap() {
            let (id, hash) = (job.node_id, &job.content_hash);
            assert!(store_embedding(&self.path, id, MODEL, hash, &axis(id)).unwrap());
        }
    }

    fn stale(&self) -> Vec<i64> {
        let jobs = stale_embeddings(&self.path, MODEL).unwrap();
        jobs.iter().map(|j| j.node_id).collect()
    }

    /// Whether a search with the Node's own vector returns it.
    fn found(&self, node: i64) -> bool {
        semantic_search(&self.path, MODEL, &axis(node), 10)
            .unwrap()
            .iter()
            .any(|h| h.id == node)
    }

    fn by_keyword(&self, query: &str, limit: usize) -> Vec<i64> {
        let hits = keyword_search(&self.path, query, limit).unwrap();
        hits.iter().map(|h| h.id).collect()
    }
}

#[test]
fn a_secret_node_has_one_vector_and_is_found_like_any_other() {
    let w = world();
    set_node_known_by(&w.path, w.cult, nobody()).unwrap();

    assert_eq!(w.stale(), [w.cult, w.duke]);
    w.refresh();

    let progress = embedding_progress(&w.path, MODEL).unwrap();
    assert_eq!((progress.nodes, progress.embedded), (2, 2));
    assert!(w.found(w.cult));
    assert!(w.found(w.duke));
    assert_eq!(w.by_keyword("Quiet", 10), [w.cult], "by its title");
    assert_eq!(w.by_keyword("poisoners", 10), [w.cult], "by its hook");
}

#[test]
fn a_secret_node_takes_the_place_its_match_gives_it() {
    let w = world();
    let mill = node(&w.path, "A mill by the brook in the vale", "", &[]);
    let hidden = node(&w.path, "Mill", "Mill mill.", &[]);
    set_node_known_by(&w.path, hidden, nobody()).unwrap();
    w.refresh();

    assert_eq!(w.by_keyword("mill", 10), [hidden, mill], "best match first");
    assert_eq!(w.by_keyword("mill", 1), [hidden], "it counts to the limit");
    let mut query = axis(mill);
    query[hidden as usize] = 2.0;
    let near = semantic_search(&w.path, MODEL, &query, 1).unwrap();
    assert_eq!(near.iter().map(|h| h.id).collect::<Vec<_>>(), [hidden]);
}

#[test]
fn who_knows_a_node_is_no_part_of_its_vector() {
    let w = world();
    w.refresh();

    for sent in [only(&[w.duke]), hidden_by(&[w.duke]), nobody()] {
        set_node_known_by(&w.path, w.cult, sent).unwrap();
        assert!(w.stale().is_empty(), "its text did not change");
        assert!(w.found(w.cult));
    }
}

#[test]
fn a_label_change_makes_the_vector_stale_and_undo_makes_it_right_again() {
    let w = world();
    w.refresh();

    w.set_labels(w.cult, &["Faction", "Family"]);
    assert_eq!(w.stale(), [w.cult], "the Label is part of the text");
    assert_eq!(w.by_keyword("Quiet", 10), [w.cult]);

    // The vector is still in the file, so it is used again without another embedding.
    undo(&w.path).unwrap();
    assert!(w.stale().is_empty());
    assert!(w.found(w.cult));

    redo(&w.path).unwrap();
    assert_eq!(w.stale(), [w.cult]);
    assert_eq!(w.by_keyword("Quiet", 10), [w.cult]);
    w.refresh();
    assert!(w.found(w.cult));
}

#[test]
fn a_word_that_is_only_in_a_secret_text_is_no_keyword() {
    let w = world();
    assert_eq!(w.by_keyword("marches", 10), [w.duke]);
    assert!(w.by_keyword("changeling", 10).is_empty());
}

#[test]
fn the_dms_title_search_and_so_the_mention_list_still_find_a_secret_node() {
    let w = world();
    w.set_labels(w.cult, &["Faction"]);
    set_node_known_by(&w.path, w.cult, nobody()).unwrap();

    for label in [None, Some("Faction")] {
        let label = label.map(|name| label_id(&w.path, name));
        let hits = search_nodes(&w.path, "quiet", label).unwrap();
        assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), [w.cult]);
    }
}
