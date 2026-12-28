//! World Rules as pinned context (ADR 0027): the built-in `World Rules` Label, its upgrade from a custom Label of
//! that name, the protection of the Label, and the pinned text the AI sees (public text, creation order, the
//! token budget with the rest named as left out).
mod support;

use support::{frozen_world, meta, open, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{
    create_label, create_node, create_world, delete_label, estimate_tokens, list_labels,
    open_world, pinned_context, rename_label, update_node, EngineError, NodeContent, SecretContent,
    CURRENT_SCHEMA_VERSION, WORLD_RULES_LABEL,
};

/// A World with one rule (hook and trait, plus DM Secrets), a second rule made later, and an ordinary Node.
fn world_with_rules(stem: &str) -> (tempfile::TempDir, std::path::PathBuf, i64, i64) {
    let dir = tempdir().unwrap();
    let path = dir.path().join(format!("{stem}.world"));
    create_world(&path, "Eldermarch").unwrap();
    let rules = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == WORLD_RULES_LABEL)
        .expect("the built-in World Rules Label")
        .id;
    let first = create_node(&path, "No spellcasting").unwrap().id;
    let second = create_node(&path, "One attuner per relic").unwrap().id;
    create_node(&path, "Harasia").unwrap();
    for (id, hook, traits, secrets) in [
        (
            first,
            "Magic is not cast.",
            vec!["Clerics use relics"],
            "The Gods fear magic.",
        ),
        (second, "A relic has one attuner.", vec![], ""),
    ] {
        update_node(
            &path,
            id,
            NodeContent {
                title: list_title(&path, id),
                hook: hook.into(),
                traits: traits.into_iter().map(String::from).collect(),
                // The Node is new when the rule is made, so it has no secrets to keep: blank text means none.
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
        world_engine::set_node_labels(&path, id, &[rules]).unwrap();
    }
    (dir, path, first, second)
}

fn list_title(path: &std::path::Path, id: i64) -> String {
    world_engine::get_node(path, id).unwrap().title
}

#[test]
fn a_new_world_has_the_built_in_world_rules_label() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    create_world(&path, "Eldermarch").unwrap();

    let label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == WORLD_RULES_LABEL)
        .expect("World Rules Label");

    assert!(label.builtin, "World Rules is a built-in Label");
}

#[test]
fn the_built_in_world_rules_label_cannot_be_renamed_deleted_or_duplicated() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    create_world(&path, "Eldermarch").unwrap();
    let id = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == WORLD_RULES_LABEL)
        .unwrap()
        .id;

    assert!(matches!(
        rename_label(&path, id, "Laws"),
        Err(EngineError::BuiltInLabel(_))
    ));
    assert!(matches!(
        delete_label(&path, id),
        Err(EngineError::BuiltInLabel(_))
    ));
    assert!(matches!(
        create_label(&path, "world rules"),
        Err(EngineError::DuplicateLabel(_))
    ));
}

#[test]
fn a_version_twelve_world_with_a_custom_world_rules_label_adopts_it_and_keeps_its_nodes() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 12);
    open(&path)
        .execute_batch(
            "INSERT INTO labels (name, builtin) VALUES ('world rules', 0);
             INSERT INTO nodes (title) VALUES ('No magic');
             INSERT INTO node_labels (node_id, label_id)
               SELECT nodes.id, labels.id FROM nodes, labels WHERE labels.name = 'world rules';",
        )
        .unwrap();
    let custom_id = open(&path)
        .query_row(
            "SELECT id FROM labels WHERE name = 'world rules'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap();

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    let label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.id == custom_id)
        .expect("the adopted Label keeps its id");
    assert_eq!(label.name, WORLD_RULES_LABEL);
    assert!(label.builtin, "the custom Label is now the built-in one");
    let node_count: i64 = open(&path)
        .query_row(
            "SELECT COUNT(*) FROM node_labels WHERE label_id = ?1",
            [custom_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(node_count, 1, "its Nodes are kept");
    assert_eq!(
        list_labels(&path)
            .unwrap()
            .iter()
            .filter(|l| l.name.eq_ignore_ascii_case(WORLD_RULES_LABEL))
            .count(),
        1,
        "there is still one World Rules Label"
    );
}

#[test]
fn a_version_twelve_world_without_the_label_gets_the_built_in_one_on_upgrade() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 12);

    open_world(&path).unwrap();

    let label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == WORLD_RULES_LABEL)
        .expect("World Rules Label after upgrade");
    assert!(label.builtin);
}

#[test]
fn the_pinned_text_holds_the_public_text_of_each_rule_in_creation_order_and_no_ordinary_node() {
    let (_dir, path, first, second) = world_with_rules("public");

    let pinned = pinned_context(&path, false, 10_000).unwrap();

    assert_eq!(pinned.ids(), vec![first, second]);
    assert!(pinned.text.contains("No spellcasting"));
    assert!(pinned.text.contains("Magic is not cast."));
    assert!(pinned.text.contains("Clerics use relics"));
    assert!(pinned.text.contains("One attuner per relic"));
    assert!(
        !pinned.text.contains("Harasia"),
        "ordinary Nodes are not pinned"
    );
    assert!(
        !pinned.text.contains("The Gods fear magic."),
        "DM Secrets stay out without the Secrets tickbox"
    );
    assert!(pinned.left_out.is_empty());
    assert!(pinned.tokens <= pinned.budget_tokens);
}

#[test]
fn the_pinned_text_includes_dm_secrets_only_when_asked() {
    let (_dir, path, _, _) = world_with_rules("secrets");

    let with = pinned_context(&path, true, 10_000).unwrap();

    assert!(with.text.contains("The Gods fear magic."));
}

#[test]
fn the_pinned_text_is_identical_on_every_call() {
    let (_dir, path, _, _) = world_with_rules("stable");

    let first = pinned_context(&path, false, 10_000).unwrap();
    let second = pinned_context(&path, false, 10_000).unwrap();

    assert_eq!(first.text, second.text);
}

#[test]
fn rules_past_the_budget_are_left_out_in_order_and_named() {
    let (_dir, path, _, _) = world_with_rules("budget");
    let full = pinned_context(&path, false, 10_000).unwrap();
    // A budget that holds the first rule's line but not the second.
    let first_line_budget = {
        let first_only = full.text.lines().take(2).collect::<Vec<_>>().join("\n");
        estimate_tokens(&first_only)
    };

    let cut = pinned_context(&path, false, first_line_budget).unwrap();

    assert_eq!(cut.rules_included(), 1, "the first rule fits");
    let left: Vec<&str> = cut.left_out.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(left, vec!["One attuner per relic"], "the rest are named");
    assert!(cut.tokens <= first_line_budget);
    assert!(!cut.text.contains("One attuner per relic"));
}

#[test]
fn no_rules_means_empty_text_and_nothing_left_out() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("bare.world");
    create_world(&path, "Eldermarch").unwrap();

    let pinned = pinned_context(&path, false, 384).unwrap();

    assert!(pinned.text.is_empty());
    assert!(pinned.ids().is_empty());
    assert!(pinned.left_out.is_empty());
}

#[test]
fn estimate_tokens_is_a_conservative_count_of_characters() {
    assert_eq!(estimate_tokens(""), 0);
    assert_eq!(estimate_tokens("abc"), 1);
    assert_eq!(estimate_tokens("abcd"), 2);
}

#[test]
fn estimate_tokens_counts_non_ascii_text_at_a_higher_weight() {
    // CJK and other non-English text takes about one token per character, far more than a third of one (ticket 34).
    assert_eq!(estimate_tokens("世界"), 4);
    assert_eq!(estimate_tokens("é"), 2);
    assert!(estimate_tokens("王国の首都は大きい") >= 9);
}
