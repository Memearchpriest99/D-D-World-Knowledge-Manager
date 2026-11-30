//! Custom hop buttons: numbers 1 to 20, saved in the World file, listed in order, and removable.
use std::path::PathBuf;

use tempfile::tempdir;
use world_engine::{
    add_hop_button, create_world, list_hop_buttons, open_world, remove_hop_button, EngineError,
};

fn new_world(dir: &std::path::Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

#[test]
fn a_new_world_starts_with_no_custom_hop_buttons() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    assert!(list_hop_buttons(&path).unwrap().is_empty());
}

#[test]
fn custom_hop_buttons_are_added_listed_in_order_and_survive_reopening() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    add_hop_button(&path, 3).unwrap();
    add_hop_button(&path, 1).unwrap();
    let listed = add_hop_button(&path, 20).unwrap();

    assert_eq!(listed, vec![1, 3, 20]);
    open_world(&path).unwrap();
    assert_eq!(list_hop_buttons(&path).unwrap(), vec![1, 3, 20]);
}

#[test]
fn a_hop_button_outside_one_to_twenty_is_refused() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    for bad in [0, 21, -1] {
        let err = add_hop_button(&path, bad).unwrap_err();
        assert!(
            matches!(err, EngineError::HopButtonOutOfRange(n) if n == bad),
            "got {err:?}"
        );
    }
    assert!(list_hop_buttons(&path).unwrap().is_empty());
}

#[test]
fn a_hop_button_number_can_only_be_saved_once() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    add_hop_button(&path, 4).unwrap();

    let err = add_hop_button(&path, 4).unwrap_err();

    assert!(
        matches!(err, EngineError::DuplicateHopButton(4)),
        "got {err:?}"
    );
    assert_eq!(list_hop_buttons(&path).unwrap(), vec![4]);
}

#[test]
fn a_custom_hop_button_can_be_removed_and_removing_it_twice_is_refused() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    add_hop_button(&path, 1).unwrap();
    add_hop_button(&path, 20).unwrap();

    let listed = remove_hop_button(&path, 1).unwrap();

    assert_eq!(listed, vec![20]);
    let err = remove_hop_button(&path, 1).unwrap_err();
    assert!(
        matches!(err, EngineError::HopButtonNotFound(1)),
        "got {err:?}"
    );
}
