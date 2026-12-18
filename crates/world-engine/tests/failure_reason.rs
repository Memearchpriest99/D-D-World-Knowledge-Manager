//! Failure reason codes (ADR 0021): each code is reached from a real error of its kind, never from text.
use std::fs;
use std::io::{self, ErrorKind};

use rusqlite::{Connection, OpenFlags};
use tempfile::tempdir;
use world_engine::{EngineError, FailureReason};

#[test]
fn the_codes_are_the_closed_list_the_log_writes() {
    let codes = [
        FailureReason::ReadOnly,
        FailureReason::DiskFull,
        FailureReason::Locked,
        FailureReason::NotFound,
        FailureReason::Other,
    ];
    let names: Vec<&str> = codes.iter().map(|c| c.as_str()).collect();
    assert_eq!(
        names,
        ["read_only", "disk_full", "locked", "not_found", "other"]
    );
}

#[test]
fn a_write_to_a_read_only_file_is_read_only() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("owner");
    fs::write(&path, b"x").unwrap();
    let original = fs::metadata(&path).unwrap().permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&path, read_only).unwrap();

    let err = fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect_err("a read-only file refuses a write");

    fs::set_permissions(&path, original).unwrap();
    assert_eq!(
        FailureReason::for_error(&EngineError::Io(err)),
        FailureReason::ReadOnly
    );
}

#[test]
fn a_missing_file_is_not_found() {
    let dir = tempdir().unwrap();
    let err = fs::File::open(dir.path().join("gone.world")).expect_err("the file is not there");
    assert_eq!(err.kind(), ErrorKind::NotFound);
    assert_eq!(
        FailureReason::for_error(&EngineError::Io(err)),
        FailureReason::NotFound
    );
}

#[test]
fn a_write_to_a_read_only_database_is_read_only() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("lore.world");
    Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE t (x INTEGER);")
        .unwrap();
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let err = conn
        .execute("INSERT INTO t (x) VALUES (1)", [])
        .expect_err("a read-only connection refuses a write");
    assert_eq!(
        FailureReason::for_error(&EngineError::Sqlite(err)),
        FailureReason::ReadOnly
    );
}

#[test]
fn a_database_held_exclusively_by_another_connection_is_locked() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("lore.world");
    let holder = Connection::open(&path).unwrap();
    holder
        .execute_batch("CREATE TABLE t (x INTEGER); BEGIN EXCLUSIVE;")
        .unwrap();
    let other = Connection::open(&path).unwrap();
    let err = other
        .execute("INSERT INTO t (x) VALUES (1)", [])
        .expect_err("the database is held");
    holder.execute_batch("ROLLBACK;").unwrap();
    assert_eq!(
        FailureReason::for_error(&EngineError::Sqlite(err)),
        FailureReason::Locked
    );
}

#[test]
fn a_full_disk_is_disk_full() {
    // A real full disk is not portable to create in a test, so this uses the error kind the OS reports.
    let err = io::Error::from(ErrorKind::StorageFull);
    assert_eq!(
        FailureReason::for_error(&EngineError::Io(err)),
        FailureReason::DiskFull
    );
}

#[test]
fn an_unknown_error_is_other() {
    assert_eq!(
        FailureReason::for_error(&EngineError::Io(io::Error::other("anything"))),
        FailureReason::Other
    );
    assert_eq!(
        FailureReason::for_error(&EngineError::InvalidName),
        FailureReason::Other
    );
    let dir = tempdir().unwrap();
    let path = dir.path().join("lore.world");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch("CREATE TABLE t (x INTEGER NOT NULL);")
        .unwrap();
    let err = conn
        .execute("INSERT INTO t (x) VALUES (NULL)", [])
        .expect_err("NOT NULL refuses the row");
    assert_eq!(
        FailureReason::for_error(&EngineError::Sqlite(err)),
        FailureReason::Other
    );
}

#[cfg(windows)]
#[test]
fn a_sharing_or_lock_violation_is_locked_whatever_its_kind() {
    // ERROR_SHARING_VIOLATION (32) and ERROR_LOCK_VIOLATION (33): another process holds the file (ticket 34).
    for code in [32, 33] {
        let err = io::Error::from_raw_os_error(code);
        assert_eq!(
            FailureReason::for_error(&EngineError::Io(err)),
            FailureReason::Locked,
            "os error {code}"
        );
    }
}

#[cfg(windows)]
#[test]
fn an_access_denied_that_is_not_a_lock_is_still_read_only() {
    // ERROR_ACCESS_DENIED (5): what a read-only file gives, so it stays read_only.
    let err = io::Error::from_raw_os_error(5);
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
    assert_eq!(
        FailureReason::for_error(&EngineError::Io(err)),
        FailureReason::ReadOnly
    );
}
