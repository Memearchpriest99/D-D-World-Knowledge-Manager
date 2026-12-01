//! Unclean-exit detection: the next launch knows the last one did not end cleanly.
use diagnostics::{begin_session, end_session};
use tempfile::tempdir;

#[test]
fn a_first_launch_is_clean() {
    let dir = tempdir().unwrap();
    assert!(!begin_session(dir.path()).unwrap().unclean);
}

#[test]
fn a_launch_after_a_clean_exit_is_clean() {
    let dir = tempdir().unwrap();
    begin_session(dir.path()).unwrap();
    end_session(dir.path());
    assert!(!begin_session(dir.path()).unwrap().unclean);
}

#[test]
fn a_launch_after_an_exit_that_never_ended_the_session_is_unclean() {
    let dir = tempdir().unwrap();
    begin_session(dir.path()).unwrap();
    // The process was killed: end_session never ran.
    let previous = begin_session(dir.path()).unwrap();
    assert!(previous.unclean);
    assert!(!previous.panicked);
    // The flag is reported once.
    end_session(dir.path());
    assert!(!begin_session(dir.path()).unwrap().unclean);
}
