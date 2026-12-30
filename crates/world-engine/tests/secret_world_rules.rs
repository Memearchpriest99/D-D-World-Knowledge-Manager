//! A World Rule that is a secret Node (ADR 0027, ADR 0034 amendment of 2026-12-30): pinned like any other rule, with its
//! secrets, in its place in the order and at its cost in the budget. Nobody is told who knows it.
mod support;

use std::path::{Path, PathBuf};

use support::label_id;
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_node, create_world, pinned_context, set_node_knowers, set_node_labels, update_node,
    NodeContent, SecretContent,
};

const KNOWER: &str = "Zorvath Kreel";

/// Two rules in this order: "The Gods are dead" is a secret Node with a long hook, a secret and a knower. The other is
/// public.
struct World {
    _dir: TempDir,
    path: PathBuf,
    hidden: i64,
    public: i64,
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
        &["World Rules", "Secret"],
    );
    let public = rule(
        &path,
        "No spellcasting",
        "Magic is not cast.",
        None,
        &["World Rules"],
    );
    let knower = create_node(&path, KNOWER).unwrap().id;
    set_node_knowers(&path, hidden, &[knower]).unwrap();
    World {
        _dir: dir,
        path,
        hidden,
        public,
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
fn a_secret_rule_is_pinned_with_its_secret_and_never_with_who_knows_it() {
    let w = world();

    let pinned = pinned_context(&w.path, 10_000).unwrap();

    assert_eq!(pinned.ids(), [w.hidden, w.public]);
    assert!(pinned.left_out.is_empty(), "{:?}", pinned.left_out);
    for sent in ["The Gods are dead", "No prayer", "The Archon killed them."] {
        assert!(pinned.text.contains(sent), "{sent}: {}", pinned.text);
    }
    assert!(!format!("{pinned:?}").contains("Zorvath"), "{pinned:?}");
}
