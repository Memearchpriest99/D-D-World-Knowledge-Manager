//! Session proposals (ADR 0009): derived from a Session Log's mentions, suppressed by existing Edges, and dismissible.
//! The tests read the view the engine returns: the rows, the groups, the count and the plain text.

use std::path::{Path, PathBuf};

use tempfile::{tempdir, TempDir};
use world_engine::{
    create_edge, create_node, create_world, delete_node, dismiss_proposal, dismiss_proposals,
    get_node, list_labels, list_nodes, session_proposals, set_edge_certainty, set_edges_time_state,
    set_node_labels, set_node_text, undo, Certainty, EndEdgeProposal, EngineError, NewEdgeProposal,
    SessionProposals, TextField, TimeState,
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
    p.new_edges
        .iter()
        .map(|e| (e.source_id, e.target_id))
        .collect()
}

fn pair_fingerprint(p: &SessionProposals, source: i64, target: i64) -> String {
    p.new_edges
        .iter()
        .find(|e| e.source_id == source && e.target_id == target)
        .unwrap_or_else(|| panic!("no proposal from {source} to {target}"))
        .fingerprint
        .clone()
}

fn end_rows(p: &SessionProposals) -> Vec<&EndEdgeProposal> {
    p.end_edge_groups
        .iter()
        .flat_map(|g| g.rows.iter())
        .collect()
}

fn evidence_bullets(e: &NewEdgeProposal) -> Vec<usize> {
    e.evidence.iter().map(|ev| ev.bullet_index).collect()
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

    assert_eq!(p.new_edges.len(), 1);
    let edge = &p.new_edges[0];
    assert_eq!(
        (edge.source_id, edge.target_id),
        (w.b, w.a),
        "order of appearance decides the direction"
    );
    assert_eq!(edge.source_title, "The Sapphire Empire");
    assert_eq!(edge.target_title, "Harasia");
    assert_eq!(evidence_bullets(edge), vec![0]);
    assert_eq!(
        edge.evidence[0].bullet_text, "Met The Sapphire Empire and then Harasia",
        "evidence is the bullet as plain text, with no mention markup"
    );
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
    assert_eq!(evidence_bullets(&p.new_edges[0]), vec![1]);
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
        p.new_edges.is_empty() && p.end_edge_groups.is_empty(),
        "a single Node and the Session Log's own Edges give no proposal, got {p:?}"
    );
    // The conversion is offered for any one mentioned Node, as it always was.
    assert_eq!(p.count, 1);
    assert!(!p.has_edge_candidates);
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

    assert_eq!(p.end_edge_groups.len(), 1);
    let group = &p.end_edge_groups[0];
    assert_eq!(group.node_id, w.a);
    assert_eq!(group.node_title, "Harasia");
    let mut found = group.edge_ids.clone();
    found.sort();
    let mut expected = vec![located, rivals, rumor];
    expected.sort();
    assert_eq!(found, expected, "current, non-mention Edges only; the past one, the mention and the Session Log's are absent");
    let lines: Vec<&str> = group.rows.iter().map(|r| r.line.as_str()).collect();
    assert_eq!(
        lines,
        vec![
            "Harasia · located in The Sapphire Empire",
            "Harasia · rivals Kazan",
            "Kazan · says she knows Harasia",
        ],
        "each line reads in its Edge's own direction"
    );
    let rumored = group.rows.iter().find(|r| r.edge_id == rumor).unwrap();
    assert_eq!(rumored.certainty, Certainty::Rumor);
    assert_eq!(p.count, 4, "three end-Edges and the conversion");
}

#[test]
fn ending_an_edge_through_the_state_command_removes_its_end_proposal() {
    let w = world();
    let located = create_edge(&w.path, w.a, w.b, "located in", false)
        .unwrap()
        .id;
    bullet(&w, 0, &mention(w.a, "Harasia"));
    assert_eq!(end_rows(&proposals(&w)).len(), 1);

    set_edges_time_state(&w.path, &[located], TimeState::Past).unwrap();

    let p = proposals(&w);
    assert!(end_rows(&p).is_empty());
    assert!(p.end_edge_groups.is_empty());
    assert!(!p.has_edge_candidates);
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
        p.new_edges[0].suggested_predicates,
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

    assert_eq!(p.new_edges[0].suggested_predicates.len(), 8);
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

    let suggestions = proposals(&w).new_edges[0].suggested_predicates.clone();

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

    assert!(p.new_edges.is_empty() && p.end_edge_groups.is_empty());
    assert!(p.convert.is_none());
    assert_eq!(p.count, 0);
    assert!(!p.has_edge_candidates);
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

    let p = proposals(&w);
    let convert = p.convert.expect("two other Nodes are mentioned");
    assert_eq!(convert.mentioned_count, 2);
    assert_eq!(convert.title, "Session 1");
    assert_eq!(p.count, 2, "the new Edge and the conversion");
    assert!(p.has_edge_candidates);
}

#[test]
fn the_conversion_alone_is_not_an_edge_candidate() {
    let w = world();
    // Two Nodes mentioned, linked only by a past Edge: no pair and no current Edge to end, but the conversion is offered.
    let past = create_edge(&w.path, w.a, w.b, "allied with", false)
        .unwrap()
        .id;
    set_edges_time_state(&w.path, &[past], TimeState::Past).unwrap();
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

    assert!(p.convert.is_some());
    assert!(p.new_edges.is_empty() && p.end_edge_groups.is_empty());
    assert!(!p.has_edge_candidates);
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

    let p = proposals(&w);
    assert!(p.new_edges.is_empty() && p.end_edge_groups.is_empty());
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
    let row_fingerprints = |p: &SessionProposals| -> Vec<String> {
        end_rows(p)
            .into_iter()
            .filter(|r| r.edge_id == edge.id)
            .flat_map(|r| r.fingerprints.clone())
            .collect()
    };
    let fingerprints = row_fingerprints(&proposals(&w));
    assert_eq!(fingerprints.len(), 2, "both bullets raise the same Edge");

    dismiss_proposals(&w.path, w.session, &fingerprints).unwrap();
    assert!(row_fingerprints(&proposals(&w)).is_empty());

    // One undo brings back both proposals, so the dismissal was a single step.
    undo(&w.path).unwrap();
    assert_eq!(row_fingerprints(&proposals(&w)).len(), 2);
}

#[test]
fn end_edge_groups_come_in_order_of_first_mention_and_name_each_edge_once() {
    let w = world();
    let to_b = create_edge(&w.path, w.b, w.c, "rules", false).unwrap().id;
    let to_a = create_edge(&w.path, w.a, w.c, "rivals", false).unwrap().id;
    bullet(
        &w,
        0,
        &format!("{} again", mention(w.b, "The Sapphire Empire")),
    );
    bullet(
        &w,
        1,
        &format!(
            "{} and {} twice {}",
            mention(w.a, "Harasia"),
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );

    let p = proposals(&w);

    let groups: Vec<(i64, Vec<i64>)> = p
        .end_edge_groups
        .iter()
        .map(|g| (g.node_id, g.edge_ids.clone()))
        .collect();
    assert_eq!(groups, vec![(w.b, vec![to_b]), (w.a, vec![to_a])]);
    for group in &p.end_edge_groups {
        assert_eq!(group.edge_ids.len(), group.rows.len());
    }
}

// --- H03: one proposal per unordered Node pair ---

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

    assert_eq!(p.new_edges.len(), 1, "one proposal for the pair");
    let edge = &p.new_edges[0];
    assert_eq!(evidence_bullets(edge), vec![0, 1]);
    assert_eq!(
        edge.evidence[1].bullet_text,
        "The Sapphire Empire fought Harasia"
    );
    assert_eq!(
        (edge.source_id, edge.target_id),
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

    assert!(proposals(&w).new_edges.is_empty());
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

    assert!(proposals(&w).new_edges.is_empty());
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
    assert_eq!(p.new_edges.len(), 1, "the pair is proposed once more");

    let fingerprint = pair_fingerprint(&p, w.a, w.b);
    assert_ne!(fingerprint, old);
    dismiss_proposal(&w.path, w.session, &fingerprint).unwrap();
    assert!(proposals(&w).new_edges.is_empty());
}

#[test]
fn a_pair_linked_by_any_edge_gets_no_proposal_even_when_two_bullets_mention_it() {
    let w = world();
    two_bullets_for_a_and_b(&w);
    create_edge(&w.path, w.b, w.a, "rivals", false).unwrap();

    assert!(proposals(&w).new_edges.is_empty());
}

#[test]
fn the_count_is_the_new_rows_plus_the_distinct_end_edges_plus_the_conversion() {
    let w = world();
    let located = create_edge(&w.path, w.a, w.b, "located in", false)
        .unwrap()
        .id;
    let rivals = create_edge(&w.path, w.a, w.c, "rivals", false).unwrap().id;
    bullet(
        &w,
        0,
        &format!("{} and {}", mention(w.a, "Harasia"), mention(w.c, "Kazan")),
    );
    bullet(&w, 1, &format!("{} again", mention(w.a, "Harasia")));
    let _ = (located, rivals);

    let p = proposals(&w);

    let distinct_edges: std::collections::HashSet<i64> =
        end_rows(&p).iter().map(|r| r.edge_id).collect();
    assert_eq!(
        p.count,
        p.new_edges.len() + distinct_edges.len() + usize::from(p.convert.is_some()),
    );
    assert_eq!(p.count, 2 + 1);
}

// --- Ticket 02: the Node payload carries the Session Log flag ---

#[test]
fn the_node_payload_flags_a_session_log_and_follows_the_label_being_added_and_removed() {
    let w = world();
    let flag = |id: i64| -> bool {
        let node = get_node(&w.path, id).unwrap();
        let listed = list_nodes(&w.path)
            .unwrap()
            .into_iter()
            .find(|n| n.id == id)
            .unwrap();
        assert_eq!(
            node.is_session_log, listed.is_session_log,
            "every read agrees"
        );
        node.is_session_log
    };
    assert!(
        flag(w.session),
        "a Node with the Session Log Label is flagged"
    );
    assert!(!flag(w.a), "a Node without the Label is not flagged");

    // A Node must keep one Label, so the Session Log Label is swapped for another.
    set_node_labels(&w.path, w.session, &[label_id(&w.path, "Person")]).unwrap();
    assert!(!flag(w.session), "removing the Label clears the flag");

    set_node_labels(&w.path, w.session, &[label_id(&w.path, "Session Log")]).unwrap();
    assert!(flag(w.session), "adding the Label sets the flag again");
}

// --- Ticket 04: the view's field names, pinned on the engine side ---

/// The keys of a JSON object, sorted, and checked to be exactly `expected` (camelCase, no more, no fewer).
fn assert_keys(value: &serde_json::Value, expected: &[&str], what: &str) {
    let object = value
        .as_object()
        .unwrap_or_else(|| panic!("{what} is not an object: {value}"));
    let mut got: Vec<&str> = object.keys().map(String::as_str).collect();
    got.sort();
    let mut want = expected.to_vec();
    want.sort();
    assert_eq!(got, want, "field names of {what}");
}

#[test]
fn the_view_serialises_with_the_field_names_the_panel_reads() {
    let w = world();
    let located = create_edge(&w.path, w.a, w.c, "rivals", false).unwrap().id;
    bullet(
        &w,
        0,
        &format!(
            "{} and {}",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
    );
    let value = serde_json::to_value(proposals(&w)).unwrap();

    assert_keys(
        &value,
        &[
            "sessionNodeId",
            "count",
            "hasEdgeCandidates",
            "newEdges",
            "endEdgeGroups",
            "convert",
        ],
        "the view",
    );
    let pair = &value["newEdges"][0];
    assert_keys(
        pair,
        &[
            "fingerprint",
            "sourceId",
            "sourceTitle",
            "targetId",
            "targetTitle",
            "suggestedPredicates",
            "knownBy",
            "evidence",
        ],
        "a new-Edge row",
    );
    assert_keys(
        &pair["evidence"][0],
        &["bulletIndex", "bulletText"],
        "an evidence bullet",
    );
    let group = &value["endEdgeGroups"][0];
    assert_keys(
        group,
        &["nodeId", "nodeTitle", "edgeIds", "rows"],
        "an end-Edge group",
    );
    let row = &group["rows"][0];
    assert_keys(
        row,
        &["edgeId", "line", "certainty", "fingerprints"],
        "an end-Edge row",
    );
    assert_eq!(row["edgeId"], located);
    assert_eq!(row["certainty"], "canon", "certainty is lower-case words");
    assert_keys(
        &value["convert"],
        &["fingerprint", "title", "mentionedCount"],
        "the conversion offer",
    );
}

// --- Ticket 05: one row per end-Edge, so the count matches what is shown ---

#[test]
fn an_edge_raised_under_two_mentioned_nodes_is_listed_once_under_the_first_and_counted_once() {
    let w = world();
    // The Edge runs from Harasia to Kazan. Bullet 0 mentions Harasia, bullet 1 mentions Kazan.
    let edge = create_edge(&w.path, w.a, w.c, "rivals", false).unwrap().id;
    bullet(&w, 0, &mention(w.a, "Harasia"));
    bullet(&w, 1, &mention(w.c, "Kazan"));

    let p = proposals(&w);

    let listed_under: Vec<i64> = p
        .end_edge_groups
        .iter()
        .filter(|g| g.edge_ids.contains(&edge))
        .map(|g| g.node_id)
        .collect();
    assert_eq!(
        listed_under,
        vec![w.a],
        "listed under the first mentioned Node only"
    );
    let rows: Vec<&EndEdgeProposal> = end_rows(&p);
    assert_eq!(rows.len(), 1, "one row for the Edge");
    assert_eq!(
        rows[0].fingerprints.len(),
        2,
        "the row keeps every fingerprint that raised the Edge"
    );
    // The count is the rows shown plus the conversion (two Nodes are mentioned).
    assert_eq!(p.count, rows.len() + usize::from(p.convert.is_some()));
    assert_eq!(p.count, 2);

    // Dismissing the row hides every fingerprint, so the other Node's bullet no longer raises it either.
    dismiss_proposals(&w.path, w.session, &rows[0].fingerprints.clone()).unwrap();
    assert!(end_rows(&proposals(&w)).is_empty());
}
