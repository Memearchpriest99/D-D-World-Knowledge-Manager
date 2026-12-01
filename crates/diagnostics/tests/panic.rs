//! A panic is written to the log before the process goes on to exit, and the next launch sees it.
use std::fs;

use diagnostics::{
    begin_session, end_session, install_global, install_panic_hook, LogConfig, Logger,
};
use tempfile::tempdir;

#[test]
fn a_panic_is_logged_and_flags_the_next_launch() {
    let dir = tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path())).unwrap();
    install_global(logger.clone());
    install_panic_hook(dir.path().to_path_buf());
    begin_session(dir.path()).unwrap();

    let joined = std::thread::Builder::new()
        .name("worker".into())
        .spawn(|| panic!("boom at the forge"))
        .unwrap()
        .join();
    assert!(joined.is_err());

    let text = fs::read_to_string(logger.current_path()).unwrap();
    let line: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(line["event"], "panic");
    assert_eq!(line["level"], "error");
    assert_eq!(line["message"], "boom at the forge");
    assert_eq!(line["thread"], "worker");
    assert!(line["location"].as_str().unwrap().contains("panic.rs"));

    // Even if the app then closed cleanly, the panic is offered at the next launch.
    end_session(dir.path());
    let previous = begin_session(dir.path()).unwrap();
    assert!(previous.unclean && previous.panicked);
}
