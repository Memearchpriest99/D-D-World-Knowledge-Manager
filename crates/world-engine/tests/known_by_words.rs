//! Who knows a fact, in the words a prompt gives it (ADR 0034, amendment of 2026-12-30). One function writes them for the
//! pinned World Rules, the Lore Assistant and the benchmark, so the wording cannot drift apart.
mod support;

use support::label_id;
use support::links::{hidden_by, only};
use tempfile::tempdir;
use world_engine::{
    create_node, create_world, estimate_tokens, known_by_words, pinned_context, set_node_known_by,
    set_node_labels, AudienceNode, KnownBy, KnownByLevel, KnownByScope, WORLD_RULES_LABEL,
};

fn known_by(level: KnownByLevel, knowers: usize) -> KnownBy {
    KnownBy {
        scope: match level {
            KnownByLevel::Public => KnownByScope::Everyone,
            KnownByLevel::Unknown => KnownByScope::Nobody,
            KnownByLevel::LittleKnown | KnownByLevel::Secret => KnownByScope::Some,
        },
        being_hidden: level == KnownByLevel::Secret,
        knowers: (1..=knowers)
            .map(|n| AudienceNode {
                id: 40 + n as i64,
                title: format!("Hand {n}"),
            })
            .collect(),
        level,
    }
}

#[test]
fn each_level_has_its_words_and_public_has_none() {
    use KnownByLevel::{LittleKnown, Public, Secret, Unknown};
    for (level, knowers, words) in [
        (Public, 0, ""),
        (LittleKnown, 1, " (known only to Hand 1 [41])"),
        (LittleKnown, 2, " (known only to Hand 1 [41], Hand 2 [42])"),
        (Secret, 1, " (secret, hidden by Hand 1 [41])"),
        (Secret, 2, " (secret, hidden by Hand 1 [41], Hand 2 [42])"),
        (Unknown, 0, " (known to nobody in the World)"),
    ] {
        assert_eq!(known_by_words(&known_by(level, knowers)), words);
    }
}

#[test]
fn only_these_with_no_one_left_is_known_to_nobody() {
    // An Edge whose last knower is gone can still be stored so.
    for level in [KnownByLevel::LittleKnown, KnownByLevel::Secret] {
        assert_eq!(
            known_by_words(&known_by(level, 0)),
            " (known to nobody in the World)"
        );
    }
}

#[test]
fn ten_knowers_are_named_and_the_rest_are_counted() {
    let ten = "Hand 1 [41], Hand 2 [42], Hand 3 [43], Hand 4 [44], Hand 5 [45], Hand 6 [46], Hand 7 [47], Hand 8 [48], Hand 9 [49], Hand 10 [50]";
    for (level, knowers, words) in [
        (
            KnownByLevel::LittleKnown,
            10,
            format!(" (known only to {ten})"),
        ),
        (
            KnownByLevel::LittleKnown,
            11,
            format!(" (known only to {ten} and 1 more)"),
        ),
        (
            KnownByLevel::Secret,
            40,
            format!(" (secret, hidden by {ten} and 30 more)"),
        ),
    ] {
        assert_eq!(known_by_words(&known_by(level, knowers)), words);
    }
}

#[test]
fn a_rule_that_many_know_still_fits_the_smallest_budget() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let rule = create_node(&path, "No spellcasting").unwrap().id;
    set_node_labels(&path, rule, &[label_id(&path, WORLD_RULES_LABEL)]).unwrap();
    let knowers: Vec<i64> = (0..60)
        .map(|n| {
            create_node(&path, &format!("Archivist of the tower {n}"))
                .unwrap()
                .id
        })
        .collect();
    set_node_known_by(&path, rule, only(&knowers)).unwrap();

    let pinned = pinned_context(&path, 384).unwrap();

    assert_eq!(pinned.ids(), [rule]);
    assert!(
        pinned.text.ends_with(" and 50 more)"),
        "a rule with no text ends with who knows it: {}",
        pinned.text
    );
    let named: Vec<i64> = pinned.knowers.iter().map(|k| k.id).collect();
    assert_eq!(named, knowers[..10], "only the Nodes the text names");
}

#[test]
fn the_words_of_a_rule_count_in_the_budget_like_the_rest_of_its_line() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let rule = create_node(&path, "No spellcasting").unwrap().id;
    let knower = create_node(&path, "Zorvath Kreel").unwrap().id;
    set_node_labels(&path, rule, &[label_id(&path, WORLD_RULES_LABEL)]).unwrap();
    let public = pinned_context(&path, 10_000).unwrap();

    set_node_known_by(&path, rule, hidden_by(&[knower])).unwrap();

    let whole = pinned_context(&path, 10_000).unwrap();
    assert_eq!(whole.tokens, estimate_tokens(&whole.text));
    assert!(whole.tokens > public.tokens);
    // What held the rule while it was Public is too little now, and the rule is left out and named, as any other.
    let cut = pinned_context(&path, public.tokens).unwrap();
    assert!(cut.text.is_empty() && cut.knowers.is_empty(), "{cut:?}");
    assert_eq!(cut.left_out.len(), 1);
    assert_eq!(cut.left_out[0].id, rule);
    let fits = pinned_context(&path, whole.tokens).unwrap();
    assert_eq!(fits.ids(), [rule]);
}
