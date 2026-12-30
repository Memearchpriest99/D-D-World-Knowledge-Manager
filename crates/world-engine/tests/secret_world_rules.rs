//! A World Rule that is a secret Node (ADR 0027, ADR 0034 amendment of 2026-12-30): pinned like any other rule, with its
//! secrets, in its place in the order and at its cost in the budget. For a prompt with little space the rules are pinned without their secret texts, and
//! still none of them is left out for being secret. That text says nothing about who knows a rule; the full one does.
mod support;

use std::path::{Path, PathBuf};

use support::label_id;
use support::links::hidden_by;
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_node, create_world, pinned_context, pinned_context_without_secret_texts,
    set_node_known_by, set_node_labels, update_node, NodeContent, SecretContent,
};

const KNOWER: &str = "Zorvath Kreel";

/// Two rules in this order: "The Gods are dead" is a secret Node with a long hook, a secret and a knower. The other is
/// public.
struct World {
    _dir: TempDir,
    path: PathBuf,
    hidden: i64,
    public: i64,
    knower: i64,
}

fn rule(path: &Path, title: &str, hook: &str, secret: Option<&str>, labels: &[&str]) -> i64 {
    let id = create_node(path, title).unwrap().id;
    let content = NodeContent {
        title: title.into(),
        hook: hook.into(),
        secrets: secret
            .map(|text| SecretContent {
                text: text.into(),
                ..Default::default()
            })
            .into_iter()
            .collect(),
        ..Default::default()
    };
    update_node(path, id, content, None).unwrap();
    let ids: Vec<i64> = labels.iter().map(|n| label_id(path, n)).collect();
    set_node_labels(path, id, &ids).unwrap();
    id
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let hidden = rule(
        &path,
        "The Gods are dead",
        "No prayer has been answered since the Sundering, and no priest admits it.",
        Some("The Archon killed them."),
        &["World Rules"],
    );
    let public = rule(
        &path,
        "No spellcasting",
        "Magic is not cast.",
        None,
        &["World Rules"],
    );
    let knower = create_node(&path, KNOWER).unwrap().id;
    set_node_known_by(&path, hidden, hidden_by(&[knower])).unwrap();
    World {
        _dir: dir,
        path,
        hidden,
        public,
        knower,
    }
}

#[test]
fn a_secret_rule_counts_in_the_budget_and_is_named_when_it_does_not_fit() {
    let w = world();
    let whole = pinned_context(&w.path, 10_000).unwrap();

    let cut = pinned_context(&w.path, whole.tokens - 1).unwrap();
    assert_eq!(cut.ids(), [w.hidden], "the first rule made comes first");
    let left_out = |tokens: usize| -> Vec<i64> {
        let pinned = pinned_context(&w.path, tokens).unwrap();
        pinned.left_out.iter().map(|r| r.id).collect()
    };
    assert_eq!(left_out(whole.tokens - 1), [w.public]);
    assert_eq!(left_out(cut.tokens - 1), [w.hidden, w.public]);
}

#[test]
fn a_secret_rule_is_pinned_with_its_secret_and_who_knows_each() {
    let w = world();

    let pinned = pinned_context(&w.path, 10_000).unwrap();

    assert_eq!(pinned.ids(), [w.hidden, w.public]);
    assert!(pinned.left_out.is_empty(), "{:?}", pinned.left_out);
    // The rule is hidden by one Node and its secret is known to nobody. The other rule is Public.
    assert_eq!(
        pinned.text.lines().skip(1).collect::<Vec<_>>(),
        [
            format!(
                "- [{}] The Gods are dead (secret, hidden by {KNOWER} [{}]): No prayer has been answered since the \
                 Sundering, and no priest admits it. DM Secrets (known to nobody in the World): The Archon killed them.",
                w.hidden, w.knower
            ),
            format!("- [{}] No spellcasting: Magic is not cast.", w.public),
        ]
    );
    let named: Vec<(i64, &str)> = pinned
        .knowers
        .iter()
        .map(|k| (k.id, k.title.as_str()))
        .collect();
    assert_eq!(named, [(w.knower, KNOWER)]);
}

#[test]
fn without_secret_texts_every_rule_is_still_pinned_with_its_title_hook_and_traits() {
    let w = world();
    let content = NodeContent {
        title: "No spellcasting".into(),
        hook: "Magic is not cast.".into(),
        traits: vec!["Relics still work".into()],
        secrets: vec![SecretContent {
            text: "Relics are bones.".into(),
            ..Default::default()
        }],
    };
    update_node(&w.path, w.public, content, None).unwrap();

    let short = pinned_context_without_secret_texts(&w.path, 10_000).unwrap();

    assert!(short.left_out.is_empty(), "{:?}", short.left_out);
    assert_eq!(short.ids(), [w.hidden, w.public]);
    assert!(short.knowers.is_empty(), "{:?}", short.knowers);
    // Whole lines, so no part of a secret and no knower can be in them.
    assert_eq!(
        short.text.lines().skip(1).collect::<Vec<_>>(),
        [
            format!(
                "- [{}] The Gods are dead: No prayer has been answered since the Sundering, and no priest admits it.",
                w.hidden
            ),
            format!(
                "- [{}] No spellcasting: Magic is not cast. Traits: Relics still work.",
                w.public
            ),
        ]
    );
}

#[test]
fn without_secret_texts_the_rules_take_less_of_the_budget() {
    let w = world();
    // Long enough to leave room for the first rule's secret and for who knows it.
    let content = NodeContent {
        title: "No spellcasting".into(),
        hook: "Magic is not cast, by anyone, for any price. ".repeat(4),
        ..Default::default()
    };
    update_node(&w.path, w.public, content, None).unwrap();
    let short = pinned_context_without_secret_texts(&w.path, 10_000).unwrap();

    let fits = pinned_context_without_secret_texts(&w.path, short.tokens).unwrap();
    assert_eq!(fits.ids(), [w.hidden, w.public]);
    let whole = pinned_context(&w.path, short.tokens).unwrap();
    assert_eq!(
        whole.ids(),
        [w.hidden],
        "its secret takes the second rule's place"
    );
    let cut = pinned_context_without_secret_texts(&w.path, short.tokens - 1).unwrap();
    assert_eq!(cut.ids(), [w.hidden]);
    assert_eq!(
        cut.left_out.len(),
        1,
        "named like any rule that does not fit"
    );
}
