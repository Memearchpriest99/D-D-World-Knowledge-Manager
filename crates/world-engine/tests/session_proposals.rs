//! Session proposals (ADR 0009): derived from a Session Log's mentions, suppressed by existing Edges, and dismissible.

use std::path::{Path, PathBuf};

use tempfile::{tempdir, TempDir};
use world_engine::{
    create_edge, create_node, create_world, delete_node, dismiss_proposal, dismiss_proposals,
    list_labels, session_proposals, set_edge_certainty, set_edges_time_state, set_node_labels,
    set_node_text, undo, Certainty, EdgeDirection, EngineError, SessionProposals, TextField,
    TimeState,
};

struct World {
    _dir: TempDir,
    path: PathBuf,
    a: i64,
    b: i64,
    c: i64,
    session: i64,
}

fn label_id(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap()
        .id
}

fn mention(id: i64, title: &str) -> String {
    format!("@[{title}](node:{id})")
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Sapphire Empire").unwrap().id;
    let c = create_node(&path, "Kazan").unwrap().id;
    let session = create_node(&path, "Session 1").unwrap().id;
    set_node_labels(&path, session, &[label_id(&path, "Session Log")]).unwrap();
    World {
        _dir: dir,
        path,
        a,
        b,
        c,
        session,
    }
}

fn bullet(w: &World, index: usize, text: &str) {
    set_node_text(&w.path, w.session, TextField::Trait(index), text, None).unwrap();
}

fn proposals(w: &World) -> SessionProposals {
    session_proposals(&w.path, w.session).unwrap()
}

fn new_edge_pairs(p: &SessionProposals) -> Vec<(i64, i64)> {
    p.bullets
        .iter()
        .flat_map(|g| g.new_edges.iter().map(|e| (e.source_id, e.target_id)))
        .collect()
}

fn pair_fingerprint(p: &SessionProposals, source: i64, target: i64) -> String {
    p.bullets
        .iter()
        .flat_map(|g| g.new_edges.iter())
        .find(|e| e.source_id == source && e.target_id == target)
        .unwrap_or_else(|| panic!("no proposal from {source} to {target}"))
        .fingerprint
        .clone()
}

#[test]
fn a_bullet_mentioning_two_unlinked_nodes_proposes_an_edge_from_the_first_to_the_second() {
    let w = world();
    bullet(
        &w,
        0,
        &format!(
            "Met {} and then {}",
            mention(w.b, "The Sapphire Empire"),
            mention(w.a, "Harasia")
        ),
    );

    let p = proposals(&w);

    assert_eq!(p.bullets.len(), 1);
    assert_eq!(p.bullets[0].bullet_index, 0);
    let edges = &p.bullets[0].new_edges;
    assert_eq!(edges.len(), 1);
    assert_eq!(
        (edges[0].source_id, edges[0].target_id),
        (w.b, w.a),
        "order of appearance decides the direction"
    );
    assert_eq!(edges[0].source_title, "The Sapphire Empire");
    assert_eq!(edges[0].target_title, "Harasia");
}

#[test]
fn a_pair_already_linked_in_either_direction_or_through_a_past_or_rumor_edge_is_not_proposed() {
    type Setup = fn(&World);
    let cases: [(&str, Setup); 4] = [
        ("current, forward", |w| {
            create_edge(&w.path, w.a, w.b, "located in", false).unwrap();
        }),
        ("current, reverse", |w| {
            create_edge(&w.path, w.b, w.a, "rivals", false).unwrap();
        }),
        ("past", |w| {
            let e = create_edge(&w.path, w.a, w.b, "member of", false).unwrap();
            set_edges_time_state(&w.path, &[e.id], TimeState::Past).unwrap();
        }),
        ("rumor", |w| {
            let e = create_edge(&w.path, w.b, w.a, "secretly funds", false).unwrap();
            set_edge_certainty(&w.path, e.id, Certainty::Rumor).unwrap();
        }),
    ];
    for (name, link) in cases {
        let w = world();
        link(&w);
        bullet(
            &w,
            0,
            &format!(
                "{} and {}",
                mention(w.a, "Harasia"),
                mention(w.b, "The Sapphire Empire")
            ),
        );

        let p = proposals(&w);

        assert!(
            new_edge_pairs(&p).is_empty(),
            "a {name} Edge links the pair, so no new-Edge proposal"
        );
    }
}

#[test]
fn pairs_are_proposed_only_within_one_bullet() {
    let w = world();
    bullet(&w, 0, &mention(w.a, "Harasia"));
    bullet(
        &w,
        1,
        &format!(
            "{} and {}",
            mention(w.b, "The Sapphire Empire"),
            mention(w.c, "Kazan")
        ),
    );

    let p = proposals(&w);

    assert_eq!(
        new_edge_pairs(&p),
        vec![(w.b, w.c)],
        "Harasia and Kazan were never in one bullet"
    );
    assert_eq!(p.bullets.len(), 1);
    assert_eq!(p.bullets[0].bullet_index, 1);
}

#[test]
fn a_node_mentioned_twice_in_one_bullet_is_not_paired_with_itself_and_the_log_is_not_a_proposal() {
    let w = world();
    bullet(
        &w,
        0,
        &format!(
            "{} and again {}",
            mention(w.a, "Harasia"),
            mention(w.a, "Harasia")
        ),
    );

    let p = proposals(&w);

    assert!(
        p.bullets.is_empty(),
        "a single Node and the Session Log's own Edges give no proposal, got {p:?}"
    );
}

#[test]
fn end_edge_proposals_list_only_current_plain_edges_of_mentioned_nodes_with_their_direction() {
    let w = world();
    let d = create_node(&w.path, "Ashford").unwrap().id;
    let located = create_edge(&w.path, w.a, w.b, "located in", false)
        .unwrap()
        .id;
    let rivals = create_edge(&w.path, w.a, w.c, "rivals", false).unwrap().id;
    let past = create_edge(&w.path, w.a, d, "old enemy", false).unwrap().id;
    set_edges_time_state(&w.path, &[past], TimeState::Past).unwrap();
    let rumor = create_edge(&w.path, w.c, w.a, "says she knows", false)
        .unwrap()
        .id;
    set_edge_certainty(&w.path, rumor, Certainty::Rumor).unwrap();
    // A mention of Ashford in Harasia's hook creates a mention Edge, which must not be offered.
    set_node_text(&w.path, w.a, TextField::Hook, &mention(d, "Ashford"), None).unwrap();
    bullet(&w, 0, &mention(w.a, "Harasia"));

    let p = proposals(&w);

    let ends = &p.bullets[0].end_edges;
    let mut found: Vec<(i64, EdgeDirection, i64)> = ends
        .iter()
        .map(|e| (e.edge_id, e.direction, e.other_id))
        .collect();
    found.sort_by_key(|f| f.0);
    let mut expected = vec![
        (located, EdgeDirection::Outgoing, w.b),
        (rivals, EdgeDirection::Outgoing, w.c),
        (rumor, EdgeDirection::Incoming, w.c),
    ];
    expected.sort_by_key(|f| f.0);
    assert_eq!(found, expected, "current, non-mention Edges only; the past one, the mention and the Session Log's are absent");
    let rumored = ends.iter().find(|e| e.edge_id == rumor).unwrap();
    assert_eq!(rumored.certainty, Certainty::Rumor);
    assert_eq!(rumored.other_title, "Kazan");
    assert_eq!(rumored.node_title, "Harasia");
    assert_eq!(rumored.predicate, "says she knows");
}

#[test]
fn ending_an_edge_through_the_state_command_removes_its_end_proposal() {
    let w = world();
    let located = create_edge(&w.path, w.a, w.b, "located in", false)
        .unwrap()
        .id;
    bullet(&w, 0, &mention(w.a, "Harasia"));
    assert_eq!(proposals(&w).bullets[0].end_edges.len(), 1);

    set_edges_time_state(&w.path, &[located], TimeState::Past).unwrap();

    assert!(proposals(&w).bullets.is_empty());
}

#[test]
fn predicate_suggestions_are_the_world_most_used_non_default_predicates_in_order() {
    let w = world();
    let nodes: Vec<i64> = (0..8)
        .map(|i| create_node(&w.path, &format!("Extra {i}")).unwrap().id)
        .collect();
    for i in 0..3 {
        create_edge(&w.path, nodes[i], nodes[i + 1], "rivals", false).unwrap();
    }
    for i in 3..5 {
        create_edge(&w.path, nodes[i], nodes[i + 1], "member of", false).unwrap();
    }
    create_edge(&w.path, nodes[6], nodes[7], "allied with", false).unwrap();
    // Four mention Edges, which must never be suggested even though they are the most used.
    for i in 0..4 {
        set_node_text(
            &w.path,
            nodes[i],
            TextField::Hook,
            &mention(nodes[i + 1], "Extra"),
            None,
        )
        .unwrap();
    }
    bullet(
        &w,
        0,
        &format!(
            "{} and {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );

    let p = proposals(&w);

    assert_eq!(
        p.bullets[0].new_edges[0].suggested_predicates,
        vec!["rivals", "member of", "allied with"]
    );
}

#[test]
fn predicate_suggestions_are_capped_at_eight() {
    let w = world();
    let nodes: Vec<i64> = (0..18)
        .map(|i| create_node(&w.path, &format!("Pair {i}")).unwrap().id)
        .collect();
    for i in 0..9 {
        create_edge(
            &w.path,
            nodes[2 * i],
            nodes[2 * i + 1],
            &format!("predicate {i}"),
            false,
        )
        .unwrap();
    }
    bullet(
        &w,
        0,
        &format!(
            "{} and {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );

    let p = proposals(&w);

    assert_eq!(p.bullets[0].new_edges[0].suggested_predicates.len(), 8);
}

#[test]
fn a_world_with_no_custom_predicates_falls_back_to_a_short_built_in_list() {
    let w = world();
    bullet(
        &w,
        0,
        &format!(
            "{} and {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );

    let suggestions = proposals(&w).bullets[0].new_edges[0]
        .suggested_predicates
        .clone();

    assert!(!suggestions.is_empty() && suggestions.len() <= 8);
    assert!(!suggestions.iter().any(|p| p == "is mentioned"));
}

#[test]
fn a_node_that_is_not_a_session_log_has_no_proposals() {
    let w = world();
    set_node_text(
        &w.path,
        w.a,
        TextField::Trait(0),
        &mention(w.b, "The Sapphire Empire"),
        None,
    )
    .unwrap();

    let p = session_proposals(&w.path, w.a).unwrap();

    assert!(p.bullets.is_empty());
    assert!(p.convert.is_none());
    let missing = session_proposals(&w.path, 9_999).unwrap_err();
    assert!(
        matches!(missing, EngineError::NodeNotFound(9_999)),
        "got {missing:?}"
    );
}

#[test]
fn editing_a_bullet_leaves_pair_fingerprints_and_other_dismissals_alone() {
    let w = world();
    bullet(
        &w,
        0,
        &format!(
            "{} and {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );
    bullet(
        &w,
        1,
        &format!(
            "{} and {}",
            mention(w.b, "The Sapphire Empire"),
            mention(w.c, "Kazan")
        ),
    );
    let first = pair_fingerprint(&proposals(&w), w.b, w.c);
    dismiss_proposal(&w.path, w.session, &first).unwrap();
    assert!(!new_edge_pairs(&proposals(&w)).contains(&(w.b, w.c)));
    let old = pair_fingerprint(&proposals(&w), w.a, w.b);

    bullet(
        &w,
        0,
        &format!(
            "{} and {}, edited",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );

    let p = proposals(&w);
    assert_eq!(
        pair_fingerprint(&p, w.a, w.b),
        old,
        "a pair's fingerprint does not depend on the bullet text"
    );
    assert!(
        !new_edge_pairs(&p).contains(&(w.b, w.c)),
        "the other bullet's dismissal still applies"
    );
}

#[test]
fn the_convert_proposal_needs_at_least_one_other_mentioned_node() {
    let w = world();
    set_node_text(
        &w.path,
        w.session,
        TextField::Trait(0),
        &mention(w.session, "Session 1"),
        None,
    )
    .unwrap();
    assert!(
        proposals(&w).convert.is_none(),
        "mentioning only itself is not a conversion"
    );

    bullet(
        &w,
        1,
        &format!(
            "{} and {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );

    let convert = proposals(&w)
        .convert
        .expect("two other Nodes are mentioned");
    assert_eq!(convert.mentioned_count, 2);
    assert_eq!(convert.title, "Session 1");
}

#[test]
fn a_deleted_node_mentioned_in_a_bullet_simply_vanishes_from_the_proposals() {
    let w = world();
    bullet(
        &w,
        0,
        &format!(
            "{} and {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );

    delete_node(&w.path, w.b).unwrap();

    assert!(proposals(&w).bullets.is_empty());
}

#[test]
fn accepting_a_new_edge_removes_its_pair_proposal() {
    let w = world();
    bullet(
        &w,
        0,
        &format!(
            "{} and {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );
    assert_eq!(new_edge_pairs(&proposals(&w)), vec![(w.a, w.b)]);

    create_edge(&w.path, w.a, w.b, "allied with", false).unwrap();

    assert!(new_edge_pairs(&proposals(&w)).is_empty());
}

#[test]
fn dismissing_an_edge_proposal_raised_by_several_bullets_is_one_undo_step() {
    let w = world();
    let edge = create_edge(&w.path, w.a, w.b, "allied with", false).unwrap();
    bullet(&w, 0, &format!("Wary of {}", mention(w.a, "Harasia")));
    bullet(&w, 1, &format!("{} again", mention(w.a, "Harasia")));
    let end_fingerprints = |p: &SessionProposals| -> Vec<String> {
        p.bullets
            .iter()
            .flat_map(|b| {
                b.end_edges
                    .iter()
                    .filter(|e| e.edge_id == edge.id)
                    .map(|e| e.fingerprint.clone())
            })
            .collect()
    };
    let fingerprints = end_fingerprints(&proposals(&w));
    assert_eq!(fingerprints.len(), 2, "both bullets raise the same Edge");

    dismiss_proposals(&w.path, w.session, &fingerprints).unwrap();
    assert!(end_fingerprints(&proposals(&w)).is_empty());

    // One undo brings back both proposals, so the dismissal was a single step.
    undo(&w.path).unwrap();
    assert_eq!(end_fingerprints(&proposals(&w)).len(), 2);
}

// --- H03: one proposal per unordered Node pair ---

fn all_new_edges(p: &SessionProposals) -> Vec<&world_engine::NewEdgeProposal> {
    p.bullets.iter().flat_map(|g| g.new_edges.iter()).collect()
}

fn two_bullets_for_a_and_b(w: &World) {
    bullet(
        w,
        0,
        &format!(
            "{} met {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );
    // The same pair in the other order.
    bullet(
        w,
        1,
        &format!(
            "{} fought {}",
            mention(w.b, "The Sapphire Empire"),
            mention(w.a, "Harasia")
        ),
    );
}

#[test]
fn two_bullets_mentioning_the_same_pair_give_one_proposal_listing_both_bullets() {
    let w = world();
    two_bullets_for_a_and_b(&w);

    let p = proposals(&w);
    let edges = all_new_edges(&p);

    assert_eq!(edges.len(), 1, "one proposal for the pair");
    let indexes: Vec<usize> = edges[0].evidence.iter().map(|e| e.bullet_index).collect();
    assert_eq!(indexes, vec![0, 1]);
    assert!(edges[0].evidence[1].bullet_text.contains("fought"));
    assert_eq!(
        (edges[0].source_id, edges[0].target_id),
        (w.a, w.b),
        "direction follows the first bullet's order; the DM can swap it"
    );
}

#[test]
fn the_fingerprint_is_the_unordered_pair_and_one_dismissal_covers_every_bullet() {
    let w = world();
    two_bullets_for_a_and_b(&w);
    let fingerprint = pair_fingerprint(&proposals(&w), w.a, w.b);
    let (lo, hi) = (w.a.min(w.b), w.a.max(w.b));
    assert_eq!(fingerprint, format!("new:{lo}:{hi}"));

    dismiss_proposal(&w.path, w.session, &fingerprint).unwrap();

    assert!(all_new_edges(&proposals(&w)).is_empty());
}

#[test]
fn the_same_pair_in_the_other_order_has_the_same_fingerprint() {
    let w = world();
    bullet(
        &w,
        0,
        &format!(
            "{} {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );
    let first = pair_fingerprint(&proposals(&w), w.a, w.b);
    bullet(
        &w,
        0,
        &format!(
            "{} {}",
            mention(w.b, "The Sapphire Empire"),
            mention(w.a, "Harasia")
        ),
    );
    assert_eq!(pair_fingerprint(&proposals(&w), w.b, w.a), first);
}

#[test]
fn editing_a_bullet_keeps_a_pair_dismissal_in_place() {
    let w = world();
    bullet(
        &w,
        0,
        &format!(
            "{} {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );
    let fingerprint = pair_fingerprint(&proposals(&w), w.a, w.b);
    dismiss_proposal(&w.path, w.session, &fingerprint).unwrap();

    bullet(
        &w,
        0,
        &format!(
            "{} {}, edited",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );

    assert!(all_new_edges(&proposals(&w)).is_empty());
}

#[test]
fn a_dismissal_under_the_old_per_bullet_fingerprint_is_not_migrated() {
    let w = world();
    bullet(
        &w,
        0,
        &format!(
            "{} {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );
    // What an older World holds: new:<bullet hash>:<source>:<target>.
    let old = format!("new:0123456789abcdef:{}:{}", w.a, w.b);
    dismiss_proposal(&w.path, w.session, &old).unwrap();

    let p = proposals(&w);
    assert_eq!(all_new_edges(&p).len(), 1, "the pair is proposed once more");

    let fingerprint = pair_fingerprint(&p, w.a, w.b);
    assert_ne!(fingerprint, old);
    dismiss_proposal(&w.path, w.session, &fingerprint).unwrap();
    assert!(all_new_edges(&proposals(&w)).is_empty());
}

#[test]
fn a_pair_linked_by_any_edge_gets_no_proposal_even_when_two_bullets_mention_it() {
    let w = world();
    two_bullets_for_a_and_b(&w);
    create_edge(&w.path, w.b, w.a, "rivals", false).unwrap();

    assert!(all_new_edges(&proposals(&w)).is_empty());
}
