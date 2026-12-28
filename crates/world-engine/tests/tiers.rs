//! Tiers (ADR 0017): Label assignment, a Node's Tier from its Labels, the band below its container, and mismatch flags.
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{
    assign_label_to_tier, create_edge, create_label, create_node, create_world, list_labels,
    list_tiers, open_world, resolve_tiers, set_edge_certainty, set_edge_time_state,
    set_node_labels, unassign_label_from_tier, Certainty, EngineError, NodeTier, Tier, TimeState,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

fn tier<'a>(tiers: &'a [Tier], name: &str) -> &'a Tier {
    tiers
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no tier {name}"))
}

fn label_names(tier: &Tier) -> Vec<String> {
    tier.labels.iter().map(|l| l.name.clone()).collect()
}

#[test]
fn a_custom_label_can_be_assigned_to_a_tier_and_is_listed_there() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let guild = create_label(&path, "Thieves Guild").unwrap();
    let city = tier(&list_tiers(&path).unwrap(), "City").id;

    let tiers =
        assign_label_to_tier(&path, guild.id, city).expect("a custom Label can join a Tier");

    assert!(label_names(tier(&tiers, "City")).contains(&"Thieves Guild".to_string()));
    assert!(label_names(tier(&list_tiers(&path).unwrap(), "City"))
        .contains(&"Thieves Guild".to_string()));
}

#[test]
fn assigning_a_label_that_is_already_tiered_moves_it_to_the_new_tier() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let guild = create_label(&path, "Thieves Guild").unwrap();
    let (city, planet) = {
        let tiers = list_tiers(&path).unwrap();
        (tier(&tiers, "City").id, tier(&tiers, "Planet").id)
    };
    assign_label_to_tier(&path, guild.id, city).unwrap();

    let tiers = assign_label_to_tier(&path, guild.id, planet).unwrap();

    assert!(!label_names(tier(&tiers, "City")).contains(&"Thieves Guild".to_string()));
    assert!(label_names(tier(&tiers, "Planet")).contains(&"Thieves Guild".to_string()));
    let holders = tiers
        .iter()
        .filter(|t| label_names(t).contains(&"Thieves Guild".to_string()))
        .count();
    assert_eq!(holders, 1, "a Label belongs to at most one Tier");
}

#[test]
fn unassigning_a_label_takes_it_out_of_every_tier_and_keeps_the_label() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let town = world_engine::list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Town/Village")
        .unwrap();

    let tiers = unassign_label_from_tier(&path, town.id).expect("unassigning should succeed");

    assert!(tiers
        .iter()
        .all(|t| !label_names(t).contains(&"Town/Village".to_string())));
    assert!(world_engine::list_labels(&path)
        .unwrap()
        .iter()
        .any(|l| l.name == "Town/Village"));
}

#[test]
fn tier_assignments_survive_reopening_the_world() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let guild = create_label(&path, "Thieves Guild").unwrap();
    let town = tier(&list_tiers(&path).unwrap(), "Town/Village").id;
    assign_label_to_tier(&path, guild.id, town).unwrap();

    open_world(&path).unwrap();

    assert!(
        label_names(tier(&list_tiers(&path).unwrap(), "Town/Village"))
            .contains(&"Thieves Guild".to_string())
    );
}

#[test]
fn assigning_to_an_unknown_tier_or_with_an_unknown_label_is_refused_and_changes_nothing() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let before = list_tiers(&path).unwrap();
    let city = tier(&before, "City").id;

    let bad_tier = assign_label_to_tier(&path, 1, 999).unwrap_err();
    let bad_label = assign_label_to_tier(&path, 9999, city).unwrap_err();

    assert!(
        matches!(bad_tier, EngineError::TierNotFound(999)),
        "got {bad_tier:?}"
    );
    assert!(
        matches!(bad_label, EngineError::LabelNotFound(9999)),
        "got {bad_label:?}"
    );
    assert_eq!(list_tiers(&path).unwrap(), before);
}

fn label_id_named(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no label {name}"))
        .id
}

/// A Node with the named Labels (Labels must already exist in the World). With no names it keeps the
/// default Label, which is in no Tier, so it is still a Node with no tiered Label.
fn node_labelled(path: &Path, title: &str, labels: &[&str]) -> i64 {
    let id = create_node(path, title).unwrap().id;
    if labels.is_empty() {
        // Unsorted is in no Tier, so this Node stays untiered.
        return id;
    }
    let ids: Vec<i64> = labels.iter().map(|n| label_id_named(path, n)).collect();
    set_node_labels(path, id, &ids).unwrap();
    id
}

fn resolved(path: &Path, id: i64) -> NodeTier {
    resolve_tiers(path, world_engine::EdgeFilter::default())
        .unwrap()
        .into_iter()
        .find(|t| t.node_id == id)
        .expect("the Node is resolved")
}

fn tier_name(t: &NodeTier) -> Option<&str> {
    t.tier.as_ref().map(|tier| tier.name.as_str())
}

/// A small World: Thornhold is a City in Eldermarch (World), Mara Vell is a Person in Thornhold.
fn tiered_world(path: &Path) -> (i64, i64, i64) {
    let eldermarch = node_labelled(path, "Eldermarch", &["World"]);
    let thornhold = node_labelled(path, "Thornhold", &["City"]);
    let mara = node_labelled(path, "Mara Vell", &["Person"]);
    create_edge(path, thornhold, eldermarch, "located in", true).unwrap();
    create_edge(path, mara, thornhold, "located in", true).unwrap();
    (eldermarch, thornhold, mara)
}

#[test]
fn a_node_takes_the_highest_tier_among_its_labels() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let brackwater = node_labelled(&path, "Brackwater", &["Town/Village", "City"]);
    let kingsfall = node_labelled(&path, "Kingsfall", &["Town/Village", "Country"]);

    assert_eq!(tier_name(&resolved(&path, brackwater)), Some("City"));
    assert_eq!(
        tier_name(&resolved(&path, kingsfall)),
        Some("Country/Kingdom")
    );
    assert!(!resolved(&path, brackwater).inferred);
}

#[test]
fn a_node_without_a_tiered_label_sits_one_band_below_its_container() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (_, thornhold, mara) = tiered_world(&path);

    let placed = resolved(&path, mara);

    assert_eq!(
        tier_name(&placed),
        Some("Town/Village"),
        "City is one band up from Town/Village"
    );
    assert!(placed.inferred);
    assert_eq!(placed.container_id, Some(thornhold));
    assert!(!placed.mismatch);
}

#[test]
fn a_node_with_no_tiered_label_and_no_container_is_unplaced() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let lonely = node_labelled(&path, "Lonely Relic", &[]);
    let ghost = node_labelled(&path, "Ghost", &[]);
    create_edge(&path, ghost, lonely, "haunts", true).unwrap();

    assert_eq!(tier_name(&resolved(&path, lonely)), None);
    assert_eq!(
        tier_name(&resolved(&path, ghost)),
        None,
        "a Node inside an unplaced container is unplaced too"
    );
}

#[test]
fn a_node_under_the_container_uses_its_first_containment_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (eldermarch, thornhold, _) = tiered_world(&path);
    let two_homes = node_labelled(&path, "Two Homes", &[]);
    create_edge(&path, two_homes, thornhold, "located in", true).unwrap();
    create_edge(&path, two_homes, eldermarch, "located in", true).unwrap();

    let found = resolved(&path, two_homes);

    assert_eq!(found.container_id, Some(thornhold));
    assert_eq!(tier_name(&found), Some("Town/Village"));
}

#[test]
fn a_node_below_the_bottom_tier_stays_on_the_bottom_tier() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let warren = node_labelled(&path, "Warren", &["Dungeon/POI"]);
    let rat = node_labelled(&path, "Giant Rat", &["Person"]);
    create_edge(&path, rat, warren, "located in", true).unwrap();

    assert_eq!(tier_name(&resolved(&path, rat)), Some("Dungeon/POI"));
}

#[test]
fn a_node_in_a_lower_tier_than_its_container_is_flagged_as_a_mismatch() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (eldermarch, thornhold, _) = tiered_world(&path);
    // A Continent inside a City: the child is higher than its container.
    let marsh = node_labelled(&path, "Marsh", &["Continent"]);
    create_edge(&path, marsh, thornhold, "located in", true).unwrap();
    // A City inside the World is the normal way round.
    let flagged = resolved(&path, marsh);
    let normal = resolved(&path, thornhold);

    assert!(
        flagged.mismatch,
        "the container is in a lower Tier than the Node"
    );
    assert_eq!(flagged.container_id, Some(thornhold));
    assert!(!normal.mismatch);
    assert_eq!(normal.container_id, Some(eldermarch));
}

#[test]
fn a_node_in_the_same_tier_as_its_container_is_flagged_as_a_mismatch() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    // Two Cities, one inside the other: the containment Edge reads backwards (ADR 0018), though
    // neither Node is in a higher or lower band than the other.
    let brackwater = node_labelled(&path, "Brackwater", &["City"]);
    let kingsfall = node_labelled(&path, "Kingsfall", &["City"]);
    create_edge(&path, kingsfall, brackwater, "located in", true).unwrap();

    let flagged = resolved(&path, kingsfall);

    assert_eq!(flagged.container_id, Some(brackwater));
    assert!(
        flagged.mismatch,
        "a Node in the same Tier as its container is flagged"
    );
    assert!(!resolved(&path, brackwater).mismatch);
}

#[test]
fn an_untiered_node_on_the_bottom_tier_under_a_bottom_tier_container_is_not_flagged() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    // The rat has no tiered Label, so its band is one below the Warren's, clamped to the bottom
    // Tier. Sharing the bottom band is the clamp, not a backwards Edge.
    let warren = node_labelled(&path, "Warren", &["Dungeon/POI"]);
    let rat = node_labelled(&path, "Giant Rat", &[]);
    create_edge(&path, rat, warren, "located in", true).unwrap();

    let placed = resolved(&path, rat);

    assert_eq!(tier_name(&placed), Some("Dungeon/POI"));
    assert!(placed.inferred);
    assert!(!placed.mismatch, "an inferred Node is never flagged");
}

#[test]
fn a_rumoured_containment_edge_places_a_node_under_no_filter_until_it_is_canon() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (_, thornhold, _) = tiered_world(&path);
    let rumoured = node_labelled(&path, "Rumoured Lodger", &[]);
    // The only containment Edge is a rumour.
    let rumour = create_edge(&path, rumoured, thornhold, "may live in", true).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE edges SET certainty = 'rumor' WHERE id = ?1",
            [rumour.id],
        )
        .unwrap();
    }

    // A rumored containment Edge is hearsay: it places the Node under no filter.
    for f in [
        world_engine::EdgeFilter::default(),
        world_engine::EdgeFilter {
            include_past: false,
            include_rumors: false,
            as_of: None,
            audience: None,
        },
    ] {
        let t = world_engine::resolve_tiers(&path, f)
            .unwrap()
            .into_iter()
            .find(|t| t.node_id == rumoured)
            .unwrap();
        assert_eq!(tier_name(&t), None, "{f:?}");
        assert_eq!(t.container_id, None, "{f:?}");
    }

    // Confirmed as canon, it places the Node.
    world_engine::set_edge_certainty(&path, rumour.id, world_engine::Certainty::Canon).unwrap();
    let placed = resolved(&path, rumoured);
    assert_eq!(placed.container_id, Some(thornhold));
    assert!(tier_name(&placed).is_some());
}

#[test]
fn a_past_containment_edge_does_not_place_a_node() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (_, thornhold, _) = tiered_world(&path);
    let wanderer = node_labelled(&path, "Old Wanderer", &[]);
    // The only containment Edge is past: it no longer places the Node.
    let past = create_edge(&path, wanderer, thornhold, "used to live in", true).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE edges SET time_state = 'past' WHERE id = ?1",
            [past.id],
        )
        .unwrap();
    }

    let placed = resolved(&path, wanderer);

    assert_eq!(tier_name(&placed), None);
    assert_eq!(placed.container_id, None);
}

#[test]
fn a_damaged_containment_loop_resolves_every_node_in_it_to_unplaced() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node_labelled(&path, "Loop A", &[]);
    let b = node_labelled(&path, "Loop B", &[]);
    {
        // Refused by the engine, so inserted directly to model a damaged file.
        let conn = rusqlite::Connection::open(&path).unwrap();
        for (source, target) in [(a, b), (b, a)] {
            conn.execute(
                "INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, 'located in', 1)",
                rusqlite::params![source, target],
            )
            .unwrap();
        }
    }

    for id in [a, b] {
        let placed = resolved(&path, id);
        assert_eq!(tier_name(&placed), None, "a loop has no band to take");
        assert!(!placed.inferred && !placed.mismatch);
    }
}

#[test]
fn a_backwards_second_containment_edge_is_flagged() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (eldermarch, thornhold, _) = tiered_world(&path);
    // Under the World (the right way round) first, then also inside a City, which is lower.
    let marsh = node_labelled(&path, "Marsh", &["Continent"]);
    create_edge(&path, marsh, eldermarch, "located in", true).unwrap();
    create_edge(&path, marsh, thornhold, "located in", true).unwrap();

    let placed = resolved(&path, marsh);

    assert!(placed.mismatch, "the second container is in a lower Tier");
    assert_eq!(
        placed.container_id,
        Some(eldermarch),
        "placement still follows the first container"
    );
}

#[test]
fn a_past_or_rumoured_backwards_second_containment_edge_is_not_flagged() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (eldermarch, thornhold, _) = tiered_world(&path);
    let marsh = node_labelled(&path, "Marsh", &["Continent"]);
    create_edge(&path, marsh, eldermarch, "located in", true).unwrap();
    let second = create_edge(&path, marsh, thornhold, "located in", true)
        .unwrap()
        .id;

    set_edge_time_state(&path, second, TimeState::Past).unwrap();
    assert!(!resolved(&path, marsh).mismatch, "past");

    set_edge_time_state(&path, second, TimeState::Current).unwrap();
    set_edge_certainty(&path, second, Certainty::Rumor).unwrap();
    assert!(!resolved(&path, marsh).mismatch, "rumoured");
}

#[test]
fn a_second_container_in_a_higher_tier_is_not_flagged() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (eldermarch, thornhold, _) = tiered_world(&path);
    let quarter = node_labelled(&path, "Old Quarter", &["Dungeon/POI"]);
    create_edge(&path, quarter, thornhold, "located in", true).unwrap();
    create_edge(&path, quarter, eldermarch, "located in", true).unwrap();

    assert!(!resolved(&path, quarter).mismatch);
}
