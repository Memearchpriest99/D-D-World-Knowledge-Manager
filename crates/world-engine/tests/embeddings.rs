//! Embeddings (ADR 0012, ADR 0034 amendment of 2026-12-30): one vector per Node over its full text in a derived table,
//! staleness by model and content hash, search by meaning, keyword fallback, undo exclusion and Checkpoints. The
//! vectors here come from a bag-of-words stand-in, so the tests need no model.
mod support;

use std::path::{Path, PathBuf};

use support::use_temp_checkpoints;
use tempfile::{tempdir, TempDir};
use world_engine::{
    checkpoint_on_open, create_label, create_node, create_world, delete_node, embedding_progress,
    history_labels, keyword_search, list_checkpoints, restore_checkpoint, semantic_search,
    set_node_labels, stale_embeddings, store_embedding, undo, update_node, world_revision,
    EmbeddingJob, EngineError, NodeContent, RestoreChats, SecretContent, EMBEDDING_DIMENSIONS,
};

const MODEL: &str = "qwen3-embedding-0.6b-q5_k_m";

/// A stand-in embedding: each word lands in a bucket, so texts sharing words point the same way.
fn bag_of_words(text: &str) -> Vec<f32> {
    let mut v = vec![0.0f32; EMBEDDING_DIMENSIONS];
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2)
    {
        let word = word.to_lowercase();
        let bucket = word
            .bytes()
            .fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64))
            % EMBEDDING_DIMENSIONS as u64;
        v[bucket as usize] += 1.0;
    }
    v
}

struct World {
    _dir: TempDir,
    path: PathBuf,
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    World { _dir: dir, path }
}

fn node(path: &Path, title: &str, hook: &str, traits: &[&str], secrets: &str) -> i64 {
    let id = create_node(path, title).unwrap().id;
    update_node(
        path,
        id,
        NodeContent {
            title: title.into(),
            hook: hook.into(),
            traits: traits.iter().map(|t| t.to_string()).collect(),
            // A Node is new when the helper runs, so it has no secrets to keep: blank text means none.
            secrets: if secrets.trim().is_empty() {
                Vec::new()
            } else {
                vec![SecretContent {
                    text: secrets.into(),
                    ..Default::default()
                }]
            },
        },
        None,
    )
    .unwrap();
    id
}

/// Embeds every stale vector with the stand-in, as the background refresh does with the model.
fn embed_all(path: &Path, model: &str) -> usize {
    let jobs = stale_embeddings(path, model).unwrap();
    for job in &jobs {
        store(path, model, job);
    }
    jobs.len()
}

fn store(path: &Path, model: &str, job: &EmbeddingJob) -> bool {
    store_embedding(
        path,
        job.node_id,
        model,
        &job.content_hash,
        &bag_of_words(&job.text),
    )
    .unwrap()
}

fn job_for(path: &Path, id: i64) -> EmbeddingJob {
    stale_embeddings(path, MODEL)
        .unwrap()
        .into_iter()
        .find(|j| j.node_id == id)
        .unwrap_or_else(|| panic!("node {id} has no stale vector"))
}

fn ids(hits: &[world_engine::SemanticHit]) -> Vec<i64> {
    hits.iter().map(|h| h.id).collect()
}

/// The Nodes whose vector is missing or stale, one entry per vector.
fn stale(path: &Path) -> Vec<i64> {
    stale_embeddings(path, MODEL)
        .unwrap()
        .iter()
        .map(|j| j.node_id)
        .collect()
}

#[test]
fn every_node_needs_one_vector_oldest_first() {
    let w = world();
    let first = node(&w.path, "Harasia", "A city", &[], "");
    let second = node(&w.path, "Duke Arvel", "Ruler", &[], "He is a lich");

    assert_eq!(stale(&w.path), [first, second]);
}

// The order matters: a Node whose text did not change must not be indexed again after the upgrade to version 19.
#[test]
fn the_text_is_the_title_labels_hook_secrets_then_traits() {
    let w = world();
    let id = node(
        &w.path,
        "Duke Arvel",
        "Ruler of the river city",
        &["Collects old maps", "Sleeps by day"],
        "He is secretly a lich",
    );
    let person = world_engine::list_labels(&w.path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Person")
        .unwrap()
        .id;
    set_node_labels(&w.path, id, &[person]).unwrap();

    assert_eq!(
        job_for(&w.path, id).text,
        "Duke Arvel\nType: Person\nHook: Ruler of the river city\nDM Secrets: He is secretly a lich\n\
         Traits:\n- Collects old maps\n- Sleeps by day"
    );
}

#[test]
fn mentions_are_embedded_as_the_title_they_show() {
    let w = world();
    let city = node(&w.path, "Harasia", "", &[], "");
    let id = node(
        &w.path,
        "Duke Arvel",
        &format!("Rules @[Harasia](node:{city})"),
        &[],
        "",
    );

    let text = job_for(&w.path, id).text;

    assert!(text.contains("Rules Harasia"), "{text}");
    assert!(!text.contains("node:"), "{text}");
}

#[test]
fn stored_vectors_are_fresh_until_the_node_changes() {
    let w = world();
    let id = node(&w.path, "The Gilded Flagon", "A tavern", &[], "");
    assert_eq!(embed_all(&w.path, MODEL), 1);
    assert!(stale_embeddings(&w.path, MODEL).unwrap().is_empty());

    update_node(
        &w.path,
        id,
        NodeContent {
            title: "The Gilded Flagon".into(),
            hook: "A tavern by the docks".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    assert_eq!(stale(&w.path), [id], "after a hook edit");
}

#[test]
fn a_secrets_edit_makes_the_vector_stale() {
    let w = world();
    let id = node(&w.path, "Duke Arvel", "Ruler", &[], "");
    embed_all(&w.path, MODEL);

    update_node(
        &w.path,
        id,
        NodeContent {
            title: "Duke Arvel".into(),
            hook: "Ruler".into(),
            secrets: vec![SecretContent {
                text: "A lich".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
        None,
    )
    .unwrap();

    assert_eq!(stale(&w.path), [id]);
}

#[test]
fn a_different_embedding_model_makes_every_vector_stale() {
    let w = world();
    node(&w.path, "Harasia", "A city", &[], "");
    node(&w.path, "Duke Arvel", "Ruler", &[], "");
    embed_all(&w.path, MODEL);

    assert_eq!(stale_embeddings(&w.path, MODEL).unwrap().len(), 0);
    assert_eq!(
        stale_embeddings(&w.path, "another-embedding-model")
            .unwrap()
            .len(),
        2,
        "vectors from another model are stale"
    );
}

#[test]
fn a_vector_for_content_that_changed_meanwhile_is_not_stored() {
    let w = world();
    let id = node(&w.path, "Harasia", "A city", &[], "");
    let job = job_for(&w.path, id);
    update_node(
        &w.path,
        id,
        NodeContent {
            title: "Harasia".into(),
            hook: "A walled city".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    assert!(
        !store(&w.path, MODEL, &job),
        "the out-of-date vector is refused"
    );
    assert_eq!(stale(&w.path), [id], "still stale");
}

#[test]
fn a_vector_for_a_deleted_node_is_not_stored() {
    let w = world();
    let id = node(&w.path, "Harasia", "A city", &[], "");
    let job = job_for(&w.path, id);
    delete_node(&w.path, id).unwrap();

    assert!(!store(&w.path, MODEL, &job));
}

#[test]
fn a_vector_of_the_wrong_length_is_refused() {
    let w = world();
    let id = node(&w.path, "Harasia", "A city", &[], "");
    let job = job_for(&w.path, id);

    let err = store_embedding(&w.path, id, MODEL, &job.content_hash, &[1.0; 3]).unwrap_err();

    assert!(
        matches!(err, EngineError::InvalidVector { length: 3, .. }),
        "got {err:?}"
    );
}

#[test]
fn progress_counts_one_vector_per_node() {
    let w = world();
    let a = node(&w.path, "Harasia", "A city", &[], "");
    let b = node(&w.path, "Duke Arvel", "Ruler", &[], "He is a lich");
    let counts = || {
        let progress = embedding_progress(&w.path, MODEL).unwrap();
        (progress.nodes, progress.embedded)
    };

    assert_eq!(counts(), (2, 0));
    store(&w.path, MODEL, &job_for(&w.path, a));
    assert_eq!(counts(), (2, 1));
    store(&w.path, MODEL, &job_for(&w.path, b));
    assert_eq!(counts(), (2, 2));
}

#[test]
fn semantic_search_ranks_nodes_by_cosine_similarity() {
    let w = world();
    let tavern = node(
        &w.path,
        "The Gilded Flagon",
        "A tavern by the docks serving ale",
        &[],
        "",
    );
    let temple = node(
        &w.path,
        "Temple of Dawn",
        "Priests pray at sunrise",
        &[],
        "",
    );
    embed_all(&w.path, MODEL);

    let hits = semantic_search(&w.path, MODEL, &bag_of_words("where can I drink ale"), 5).unwrap();

    assert_eq!(hits[0].id, tavern);
    assert!(
        !ids(&hits).contains(&temple),
        "an unrelated Node scores zero and is left out: {hits:?}"
    );
    assert!(hits[0].score > 0.0 && hits[0].score <= 1.0001);
    assert_eq!(hits[0].title, "The Gilded Flagon");
}

#[test]
fn a_node_is_found_by_its_secret_text_and_by_its_public_text() {
    let w = world();
    let duke = node(
        &w.path,
        "Duke Arvel",
        "Ruler of the river city",
        &[],
        "He is secretly a lich who drinks souls",
    );
    node(&w.path, "Harasia", "A walled town", &[], "");
    embed_all(&w.path, MODEL);

    for query in ["lich souls", "river ruler"] {
        let hits = semantic_search(&w.path, MODEL, &bag_of_words(query), 10).unwrap();
        assert_eq!(ids(&hits), [duke], "{query}: once, by its one vector");
    }
}

#[test]
fn semantic_search_ignores_vectors_from_another_model() {
    let w = world();
    node(
        &w.path,
        "The Gilded Flagon",
        "A tavern serving ale",
        &[],
        "",
    );
    embed_all(&w.path, "old-model");

    let hits = semantic_search(&w.path, MODEL, &bag_of_words("ale tavern"), 5).unwrap();

    assert!(hits.is_empty(), "{hits:?}");
}

#[test]
fn keyword_search_matches_titles_and_hooks_but_not_traits_or_secrets() {
    let w = world();
    let by_title = node(&w.path, "The Gilded Flagon", "", &[], "");
    let by_hook = node(&w.path, "Old Mill", "A flagon-shaped ruin", &[], "");
    node(&w.path, "Harasia", "A city", &["Famous flagon makers"], "");
    node(&w.path, "Duke Arvel", "Ruler", &[], "Hides a golden flagon");

    let hits: Vec<i64> = keyword_search(&w.path, "flagon", 10)
        .unwrap()
        .iter()
        .map(|h| h.id)
        .collect();

    assert_eq!(hits.len(), 2, "{hits:?}");
    assert!(hits.contains(&by_title) && hits.contains(&by_hook));
    assert_eq!(hits[0], by_title, "a title match ranks first");
}

#[test]
fn keyword_search_takes_any_word_of_a_question() {
    let w = world();
    let tavern = node(
        &w.path,
        "The Gilded Flagon",
        "A tavern by the docks",
        &[],
        "",
    );

    let hits = keyword_search(&w.path, "where is the tavern?", 10).unwrap();

    assert_eq!(hits.first().map(|h| h.id), Some(tavern));
    assert!(keyword_search(&w.path, "  ?! ", 10).unwrap().is_empty());
}

#[test]
fn storing_vectors_records_no_undo_step_and_keeps_the_revision() {
    let w = world();
    let id = node(&w.path, "Harasia", "A city", &[], "");
    let revision = world_revision(&w.path).unwrap();
    let label = history_labels(&w.path).unwrap();

    embed_all(&w.path, MODEL);

    assert_eq!(world_revision(&w.path).unwrap(), revision);
    assert_eq!(history_labels(&w.path).unwrap(), label);
    undo(&w.path).unwrap();
    assert!(
        world_engine::get_node(&w.path, id).unwrap().hook.is_empty(),
        "undo took back the Node edit, not a vector write"
    );
}

#[test]
fn undoing_an_edit_leaves_the_vector_stale_rather_than_restoring_it() {
    let w = world();
    let id = node(&w.path, "Harasia", "A city", &[], "");
    embed_all(&w.path, MODEL);
    update_node(
        &w.path,
        id,
        NodeContent {
            title: "Harasia".into(),
            hook: "A walled city".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    embed_all(&w.path, MODEL);

    undo(&w.path).unwrap();

    assert_eq!(stale(&w.path), [id], "the hook went back");
}

#[test]
fn a_changed_node_is_not_found_by_its_old_text_before_the_refresh_runs() {
    let w = world();
    let duke = node(
        &w.path,
        "Duke Arvel",
        "Ruler of the river city",
        &[],
        "He drinks souls",
    );
    let harasia = node(&w.path, "Harasia", "A walled city", &[], "");
    embed_all(&w.path, MODEL);

    // The DM deletes the secret. The re-embed has not run yet.
    update_node(
        &w.path,
        duke,
        NodeContent {
            title: "Duke Arvel".into(),
            hook: "Ruler of the river city".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let found = |query: &str| {
        let hits = semantic_search(&w.path, MODEL, &bag_of_words(query), 10).unwrap();
        ids(&hits)
    };
    assert!(found("drinks souls").is_empty(), "by its old text");
    // A stale Node is skipped, and the fresh Nodes still come back.
    assert_eq!(found("walled city"), [harasia]);

    embed_all(&w.path, MODEL);
    assert_eq!(found("river ruler"), [duke]);
}

#[test]
fn deleting_a_node_removes_its_vectors() {
    let w = world();
    let id = node(
        &w.path,
        "The Gilded Flagon",
        "A tavern serving ale",
        &[],
        "",
    );
    embed_all(&w.path, MODEL);

    delete_node(&w.path, id).unwrap();

    let hits = semantic_search(&w.path, MODEL, &bag_of_words("tavern ale"), 5).unwrap();
    assert!(hits.is_empty());
    assert_eq!(embedding_progress(&w.path, MODEL).unwrap().nodes, 0);
}

#[test]
fn a_restore_marks_every_vector_stale_until_refreshed() {
    use_temp_checkpoints();
    let w = world();
    let tavern = node(
        &w.path,
        "The Gilded Flagon",
        "A tavern serving ale",
        &[],
        "",
    );
    embed_all(&w.path, MODEL);
    checkpoint_on_open(&w.path);
    let id = list_checkpoints(&w.path).unwrap()[0].id.clone();
    delete_node(&w.path, tavern).unwrap();

    restore_checkpoint(&w.path, &id, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(stale(&w.path), [tavern]);
    let before = semantic_search(&w.path, MODEL, &bag_of_words("tavern ale"), 5).unwrap();
    assert!(
        before.is_empty(),
        "stale vectors stay out of search: {before:?}"
    );

    embed_all(&w.path, MODEL);

    let hits = semantic_search(&w.path, MODEL, &bag_of_words("tavern ale"), 5).unwrap();
    assert_eq!(ids(&hits), vec![tavern]);
}

#[test]
fn a_label_change_makes_the_vector_stale() {
    let w = world();
    let id = node(&w.path, "Harasia", "A city", &[], "");
    embed_all(&w.path, MODEL);
    let ruin = create_label(&w.path, "Ruin").unwrap().id;

    set_node_labels(&w.path, id, &[ruin]).unwrap();

    assert_eq!(stale(&w.path), [id]);
}
