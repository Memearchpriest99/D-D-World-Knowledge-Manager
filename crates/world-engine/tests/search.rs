//! Fuzzy title search: typos match, exact and prefix matches rank first, a Label filter applies, and only titles are searched.
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{
    create_node, create_world, list_labels, save_card, search_nodes, set_node_labels, CardContent,
    EngineError, KnownByContent, KnownByScope, SecretEntry,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

fn titles(hits: &[world_engine::SearchHit]) -> Vec<String> {
    hits.iter().map(|h| h.title.clone()).collect()
}

#[test]
fn a_fuzzy_title_query_finds_the_matching_node() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    create_node(&path, "The Red Tavern").unwrap();
    create_node(&path, "Stonebridge").unwrap();

    let hits = search_nodes(&path, "tavern", None).unwrap();

    assert_eq!(titles(&hits), vec!["The Red Tavern"]);
}

#[test]
fn a_typo_still_finds_the_node_and_exact_and_prefix_matches_rank_first() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    create_node(&path, "Tavern Cellar").unwrap();
    create_node(&path, "The Red Tavern").unwrap();
    create_node(&path, "Tavern").unwrap();
    create_node(&path, "Stonebridge").unwrap();

    let typo = search_nodes(&path, "tavrn", None).unwrap();
    assert_eq!(
        titles(&typo),
        vec!["Tavern", "Tavern Cellar", "The Red Tavern"]
    );

    let exact = search_nodes(&path, "Tavern", None).unwrap();
    assert_eq!(
        titles(&exact),
        vec!["Tavern", "Tavern Cellar", "The Red Tavern"]
    );
}

#[test]
fn a_label_filter_keeps_only_nodes_carrying_that_label() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let town_inn = create_node(&path, "The Old Inn").unwrap().id;
    let dungeon_inn = create_node(&path, "The Old Inn Cellar").unwrap().id;
    create_node(&path, "Inn Keeper's Daughter").unwrap();
    let town = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Town/Village")
        .unwrap()
        .id;
    let dungeon = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Dungeon/POI")
        .unwrap()
        .id;
    set_node_labels(&path, town_inn, &[town]).unwrap();
    set_node_labels(&path, dungeon_inn, &[dungeon]).unwrap();

    let all = search_nodes(&path, "inn", None).unwrap();
    assert_eq!(all.len(), 3);

    let towns = search_nodes(&path, "inn", Some(town)).unwrap();
    assert_eq!(titles(&towns), vec!["The Old Inn"]);
    assert_eq!(towns[0].id, town_inn);
}

#[test]
fn duplicate_titles_come_back_with_their_labels_and_hooks() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let in_town = create_node(&path, "The Old Inn").unwrap().id;
    let in_hills = create_node(&path, "The Old Inn").unwrap().id;
    let town = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Town/Village")
        .unwrap()
        .id;
    let poi = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Dungeon/POI")
        .unwrap()
        .id;
    set_node_labels(&path, in_town, &[town]).unwrap();
    set_node_labels(&path, in_hills, &[poi]).unwrap();
    save_card(
        &path,
        in_town,
        CardContent {
            title: "The Old Inn".into(),
            hook: "Ale and gossip in Millbrook".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    save_card(
        &path,
        in_hills,
        CardContent {
            title: "The Old Inn".into(),
            hook: "Ruined waystation on the pass".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let hits = search_nodes(&path, "old inn", None).unwrap();

    assert_eq!(hits.len(), 2);
    let town_hit = hits
        .iter()
        .find(|h| h.id == in_town)
        .expect("town inn listed");
    assert_eq!(town_hit.hook, "Ale and gossip in Millbrook");
    assert_eq!(
        town_hit
            .labels
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Town/Village"]
    );
    let hills_hit = hits
        .iter()
        .find(|h| h.id == in_hills)
        .expect("hills inn listed");
    assert_eq!(hills_hit.hook, "Ruined waystation on the pass");
    assert_eq!(
        hills_hit
            .labels
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Dungeon/POI"]
    );
}

#[test]
fn only_titles_are_searched_so_dm_secrets_and_hooks_stay_out_of_results() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "Brother Hollis").unwrap().id;
    save_card(
        &path,
        id,
        CardContent {
            title: "Brother Hollis".into(),
            hook: "Keeps the chapel bell".into(),
            traits: vec![],
            secrets: vec![SecretEntry {
                id: None,
                text: "Secretly a dragon in disguise".into(),
                known_by: KnownByContent {
                    scope: KnownByScope::Nobody,
                    being_hidden: false,
                    knower_ids: vec![],
                },
            }],
        },
        None,
    )
    .unwrap();

    assert!(search_nodes(&path, "dragon", None).unwrap().is_empty());
    assert!(search_nodes(&path, "chapel", None).unwrap().is_empty());
    assert_eq!(
        titles(&search_nodes(&path, "hollis", None).unwrap()),
        vec!["Brother Hollis"]
    );
}

#[test]
fn an_empty_query_matches_nothing_and_an_unknown_label_is_refused() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    create_node(&path, "The Old Inn").unwrap();

    assert!(search_nodes(&path, "   ", None).unwrap().is_empty());
    assert!(matches!(
        search_nodes(&path, "inn", Some(9999)),
        Err(EngineError::LabelNotFound(9999))
    ));
}

#[test]
fn a_large_world_returns_at_most_the_limit_quickly() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    {
        let mut conn = rusqlite::Connection::open(&path).unwrap();
        let tx = conn.transaction().unwrap();
        for i in 0..5000 {
            tx.execute(
                "INSERT INTO nodes (title) VALUES (?1)",
                rusqlite::params![format!("Hamlet {i} of the Marsh")],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }

    let started = std::time::Instant::now();
    let hits = search_nodes(&path, "marsh hamlet", None).unwrap();
    let elapsed = started.elapsed();

    assert_eq!(hits.len(), world_engine::SEARCH_LIMIT);
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "search took {elapsed:?}"
    );
}
