//! Tier writes are undoable steps whose Undo history names stay as the DM sees them (ADR 0017, ADR 0020).
use tempfile::tempdir;
use world_engine::{
    assign_label_to_tier, create_label, create_world, history_labels, list_tiers, redo,
    unassign_label_from_tier, undo,
};

#[test]
fn assigning_and_taking_out_a_label_are_undo_steps_with_their_names() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let guild = create_label(&path, "Thieves Guild").unwrap();
    let city = list_tiers(&path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == "City")
        .unwrap()
        .id;

    assign_label_to_tier(&path, guild.id, city).unwrap();
    let after_assign = history_labels(&path).unwrap();
    assert_eq!(
        after_assign.undo_label.as_deref(),
        Some("Move Label Thieves Guild to Tier City")
    );

    unassign_label_from_tier(&path, guild.id).unwrap();
    let after_take = history_labels(&path).unwrap();
    assert_eq!(
        after_take.undo_label.as_deref(),
        Some("Take Label Thieves Guild out of its Tier")
    );

    let after_undo = undo(&path).unwrap();
    assert_eq!(
        after_undo.undo_label.as_deref(),
        Some("Move Label Thieves Guild to Tier City")
    );
    assert_eq!(
        after_undo.redo_label.as_deref(),
        Some("Take Label Thieves Guild out of its Tier")
    );
    let city_labels: Vec<String> = list_tiers(&path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == "City")
        .unwrap()
        .labels
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert!(
        city_labels.contains(&"Thieves Guild".to_string()),
        "undoing the take puts the Label back in its Tier"
    );

    redo(&path).unwrap();
    assert!(list_tiers(&path)
        .unwrap()
        .iter()
        .all(|t| t.labels.iter().all(|l| l.name != "Thieves Guild")));
}
