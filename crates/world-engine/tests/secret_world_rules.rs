//! A World Rule that is a secret Node (ADR 0027, ADR 0034, secrets-and-knowers ticket 05): pinned only with secrets on. With
//! secrets off it is not in the text, takes none of the budget, and is not named as left out.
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
fn the_pinned_rule_that_is_a_secret_node_is_absent_with_secrets_off() {
    let w = world();

    let off = pinned_context(&w.path, false, 10_000).unwrap();

    assert_eq!(off.ids(), [w.public]);
    assert!(off.left_out.is_empty(), "{:?}", off.left_out);
    let whole = format!("{off:?}");
    for leak in ["Gods", "prayer", "Archon"] {
        assert!(!whole.contains(leak), "{leak}: {whole}");
    }
}

#[test]
fn a_secret_rule_takes_none_of_the_budget_with_secrets_off() {
    let w = world();
    let alone = pinned_context(&w.path, false, 10_000).unwrap().tokens;

    // Room for the public rule alone. The secret one comes first, and would end the text if it were counted.
    let off = pinned_context(&w.path, false, alone).unwrap();
    assert_eq!(off.ids(), [w.public]);
    assert!(off.left_out.is_empty(), "{:?}", off.left_out);

    let on = pinned_context(&w.path, true, alone).unwrap();
    let left_out: Vec<i64> = on.left_out.iter().map(|r| r.id).collect();
    assert_eq!(left_out, [w.hidden, w.public]);
}

#[test]
fn a_secret_rule_is_pinned_with_secrets_on_and_never_with_who_knows_it() {
    let w = world();

    let on = pinned_context(&w.path, true, 10_000).unwrap();

    assert_eq!(on.ids(), [w.hidden, w.public]);
    for sent in ["The Gods are dead", "No prayer", "The Archon killed them."] {
        assert!(on.text.contains(sent), "{sent}: {}", on.text);
    }
    assert!(!format!("{on:?}").contains("Zorvath"), "{on:?}");
}

#[test]
fn a_rule_that_only_holds_a_secret_is_still_pinned_without_it() {
    let w = world();
    let relic = rule(
        &w.path,
        "One attuner per relic",
        "A relic has one attuner.",
        Some("Relics are bones."),
        &["World Rules"],
    );

    let off = pinned_context(&w.path, false, 10_000).unwrap();

    assert_eq!(off.ids(), [w.public, relic]);
    assert!(off.text.contains("A relic has one attuner."));
    assert!(!off.text.contains("bones"), "{}", off.text);
}
