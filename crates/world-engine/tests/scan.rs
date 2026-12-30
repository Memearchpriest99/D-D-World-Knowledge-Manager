//! Mechanical source rules: SQL writes stay on the shared write path, the Tauri layer holds no SQL, and every Tauri command is registered.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// SQL keywords that change the schema or the rows of a World. `UPDATE ... SET` is matched separately.
const WRITE_KEYWORDS: [&str; 11] = [
    "INSERT INTO",
    "INSERT OR ",
    "DELETE FROM",
    "CREATE TABLE",
    "CREATE INDEX",
    "CREATE TRIGGER",
    "CREATE VIRTUAL TABLE",
    "DROP TABLE",
    "DROP INDEX",
    "DROP TRIGGER",
    "ALTER TABLE",
];

/// Writes allowed outside the shared write path and the migrations: (file, enclosing function, reason).
const ALLOWED_WRITES: [(&str, &str, &str); 10] = [
    (
        "embeddings.rs",
        "mark_vectors_stale",
        "a restored copy's vectors are marked stale before the copy replaces the World, so search skips them until refreshed (ticket 14, ADR 0012, ADR 0019); derived data, so not undone",
    ),
    (
        "embeddings.rs",
        "store_embedding",
        "embedding vectors are derived data, rebuilt from the Nodes, so they are not undone (ticket 04, ADR 0012)",
    ),
    (
        "checkpoint.rs",
        "set_world_id",
        "writes the World identity row in meta (first identity, or a new one for a copy), so Checkpoints are found after the file moves",
    ),
    (
        "checkpoint.rs",
        "restore_checkpoint",
        "gives a restored copy the identity row of the World it replaces",
    ),
    (
        "hop_buttons.rs",
        "add_hop_button",
        "saved hop buttons are view preferences, not World content (ADR 0020 clarification)",
    ),
    (
        "hop_buttons.rs",
        "remove_hop_button",
        "saved hop buttons are view preferences, not World content (ADR 0020 clarification)",
    ),
    (
        "conversations.rs",
        "save_conversation",
        "assistant conversations are not World content, so they are not undone (ADR 0023)",
    ),
    (
        "conversations.rs",
        "delete_conversation",
        "deleting a conversation is final, never undone (ADR 0023)",
    ),
    (
        "conversations.rs",
        "scrub_checkpoint",
        "deleting a conversation also deletes it from each Checkpoint copy (ADR 0023)",
    ),
    (
        "conversations.rs",
        "replace_all",
        "a restore keeps the World's current conversations (ADR 0023)",
    ),
];

/// SQL keywords that mean SQL is present in a line of Tauri code.
const SQL_KEYWORDS: [&str; 9] = [
    "SELECT ",
    "INSERT INTO",
    "UPDATE ",
    " SET ",
    "DELETE FROM",
    "CREATE TABLE",
    "DROP TABLE",
    "PRAGMA ",
    "ALTER TABLE",
];

/// Tauri commands with no entry in the undo harness table (tests/revision.rs), each with why it is not a
/// World write. A new Tauri command must be added to the table or here, so the scans see it.
const TAURI_ONLY: [(&str, &str); 30] = [
    (
        "world_rules_status",
        "returns the pinned World Rules text and its budget for the Label catalogue (world_rules.rs); reads the World only, through the AI supervisor's budget",
    ),
    (
        "embedding_status",
        "reports the open World's search index counts (lore.rs); reads no World data itself",
    ),
    (
        "search_lore",
        "searches through embeddings::search, which calls semantic_search or keyword_search (both Reads)",
    ),
    (
        "ask_lore",
        "answers through embeddings::ask: semantic_search or keyword_search, get_node and edges_of_node (all Reads); the reply is not written anywhere",
    ),
    (
        "cancel_lore_answer",
        "cancels an assistant answer (lore.rs)",
    ),
    (
        "log_ui",
        "writes a front-end line to the diagnostic log (diag.rs); touches no World data",
    ),
    (
        "diagnostic_settings",
        "reads the log switches from the app settings file (diag.rs)",
    ),
    (
        "set_diagnostic_settings",
        "saves the log switches to the app settings file (diag.rs)",
    ),
    ("previous_exit", "reports how the last run ended (diag.rs)"),
    (
        "export_diagnostic_bundle",
        "writes a zip of logs and system info, never a World (diag.rs)",
    ),
    (
        "ai_status",
        "reports the AI supervisor's state (ai.rs); AI never writes a World",
    ),
    ("gpu_picker", "lists GPUs for the AI picker (ai.rs)"),
    (
        "choose_gpu",
        "saves the AI GPU choice to the machine's AI settings and loads a model (ai.rs)",
    ),
    ("recheck_ai", "re-checks VRAM and may load a model (ai.rs)"),
    (
        "ai_generate",
        "streams a model reply to the UI (ai.rs); the reply is not written anywhere",
    ),
    ("ai_cancel", "cancels a model reply (ai.rs)"),
    (
        "model_download_plan",
        "lists the model files the chosen tier still needs (delivery.rs)",
    ),
    (
        "download_models",
        "downloads model files into the model folder (delivery.rs); never a World",
    ),
    (
        "cancel_model_download",
        "stops a model download (delivery.rs)",
    ),
    (
        "list_onboarding_summaries",
        "lists onboarding summaries through list_conversations (NoWorldData)",
    ),
    (
        "load_onboarding_summary",
        "reopens an onboarding summary through load_conversation (NoWorldData)",
    ),
    (
        "delete_onboarding_summary",
        "deletes an onboarding summary through delete_conversation (NoWorldData, final, scrubbed from Checkpoints)",
    ),
    (
        "ai_session_proposals",
        "asks the model about a Session Log's proposals (ai.rs); reads the World, writes nothing",
    ),
    (
        "close_flush_done",
        "reports that the close flush finished; touches no World data",
    ),
    (
        "node_edges",
        "reads the Edges of a Node; the Tauri name of edges_of_node",
    ),
    (
        "hook_length",
        "measures hook text for the editor; touches no World data",
    ),
    (
        "licence_screen",
        "lists the installer's and the model folder's licence texts and their checks (licences.rs, model-delivery); reads files only, no World",
    ),
    (
        "licence_text",
        "returns one licence text, read only from an installer key or a manifest notice (licences.rs); reads files only, no World",
    ),
    (
        "calendar_preset",
        "returns the starting months, week and leap rule for a calendar preset (calendar.rs); a pure function of the preset, so it reads and writes no World",
    ),
    (
        "end_user_terms",
        "reads the DM's end-user terms file from the app data folder (licences.rs); reads only, no World",
    ),
];

/// Tauri-only commands that DO write World data through the write path. Empty today: a wrapper that
/// writes without a table entry is listed here so the UI write check still covers it.
const TAURI_ONLY_WRITES: [&str; 0] = [];

fn engine_src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn tauri_src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/src")
}

/// Every Rust file of the Tauri layer: (file name, text).
fn tauri_sources() -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = fs::read_dir(tauri_src())
        .expect("src-tauri/src should be readable")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, fs::read_to_string(&p).unwrap())
        })
        .collect();
    files.sort();
    files
}

/// Splits text into lines the way the byte offsets count them: on \n, with a trailing \r dropped.
fn lines_of(text: &str) -> Vec<&str> {
    text.split('\n').map(|l| l.trim_end_matches('\r')).collect()
}

/// The name a line defines, when it starts a function.
fn defined_fn(line: &str) -> Option<String> {
    let t = line.trim_start();
    // Drop a visibility such as `pub`, `pub(crate)` or `pub(super)`.
    let rest = match t.strip_prefix("pub") {
        Some(after) if after.starts_with('(') => after.split_once(") ").map_or(t, |(_, r)| r),
        Some(after) => after.strip_prefix(' ').unwrap_or(t),
        None => t,
    };
    let rest = rest.strip_prefix("async ").unwrap_or(rest);
    let rest = rest.strip_prefix("fn ")?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Byte ranges of every `write_world(...)` call: the closures passed to it are the shared write path.
fn write_world_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find("write_world(") {
        let open = from + i + "write_world".len();
        spans.push((open, call_end(text, open)));
        from = open + 1;
    }
    spans
}

/// The byte just after the parenthesis that closes the one at `open`. Skips string literals, character
/// literals and line comments, so parentheses inside them do not count.
fn call_end(text: &str, open: usize) -> usize {
    let b = text.as_bytes();
    let mut depth = 0i32;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'\'' if i + 2 < b.len() && b[i + 2] == b'\'' => i += 2,
            b'\'' if i + 1 < b.len() && b[i + 1] == b'\\' => {
                i += 2;
                while i < b.len() && b[i] != b'\'' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    b.len()
}

fn is_migration(name: &str) -> bool {
    matches!(name, "migrate" | "create_world")
        || (name.starts_with("upgrade_") && name.contains("_to_"))
}

fn is_write_statement(line: &str) -> bool {
    WRITE_KEYWORDS.iter().any(|k| line.contains(k))
        || (line.contains("UPDATE ") && line.contains(" SET "))
}

/// Every SQL write in one engine source that is not on the write path, a migration or the allow-list.
fn write_violations(file: &str, text: &str) -> Vec<String> {
    let spans = write_world_spans(text);
    let lines = lines_of(text);
    let mut violations = Vec::new();
    let mut offset = 0;
    // (function name, whether its signature takes a Transaction)
    let mut current: Option<(String, bool)> = None;
    for (index, line) in lines.iter().enumerate() {
        if let Some(name) = defined_fn(line) {
            let signature: String = lines[index..]
                .iter()
                .take_while(|l| !l.contains('{'))
                .chain(lines[index..].iter().find(|l| l.contains('{')))
                .copied()
                .collect::<Vec<_>>()
                .join(" ");
            current = Some((name, signature.contains("Transaction")));
        }
        let trimmed = line.trim();
        if !trimmed.starts_with("//") && is_write_statement(trimmed) {
            let (name, takes_tx) = current
                .clone()
                .unwrap_or_else(|| ("<top level>".into(), false));
            let inside_write_path = spans.iter().any(|(s, e)| *s <= offset && offset < *e);
            // undo.rs is the write path itself: its journal and its replay of recorded changes.
            let allowed = inside_write_path
                || file == "undo.rs"
                || takes_tx
                || is_migration(&name)
                || ALLOWED_WRITES
                    .iter()
                    .any(|(f, n, _)| *f == file && *n == name);
            if !allowed {
                violations.push(format!(
                    "{file}:{}: `{trimmed}` is in {name}(), outside the shared write path",
                    index + 1
                ));
            }
        }
        offset +=
            line.len() + 1 + usize::from(text.as_bytes().get(offset + line.len()) == Some(&b'\r'));
    }
    violations
}

/// SQL and rusqlite in the Tauri layer's source.
fn tauri_violations(text: &str) -> Vec<String> {
    let mut violations = Vec::new();
    for (index, line) in lines_of(text).iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if trimmed.contains("rusqlite") {
            violations.push(format!("line {}: `{trimmed}` uses rusqlite", index + 1));
        } else if SQL_KEYWORDS.iter().any(|k| trimmed.contains(k)) {
            violations.push(format!("line {}: `{trimmed}` looks like SQL", index + 1));
        }
    }
    violations
}

/// The names of the Tauri commands in a source file (every function marked #[tauri::command]).
fn tauri_command_names(text: &str) -> BTreeSet<String> {
    let lines = lines_of(text);
    let mut names = BTreeSet::new();
    for (i, line) in lines.iter().enumerate() {
        if line.trim() == "#[tauri::command]" {
            if let Some(next) = lines[i + 1..].iter().find(|l| defined_fn(l).is_some()) {
                names.insert(defined_fn(next).unwrap());
            }
        }
    }
    names
}

fn engine_source_files() -> Vec<(String, String)> {
    let mut files: Vec<PathBuf> = fs::read_dir(engine_src())
        .expect("engine source folder should be readable")
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, fs::read_to_string(&p).unwrap())
        })
        .collect()
}

#[test]
fn sql_writes_stay_on_the_shared_write_path_migrations_or_the_allow_list() {
    let violations: Vec<String> = engine_source_files()
        .iter()
        .flat_map(|(file, text)| write_violations(file, text))
        .collect();
    assert!(
        violations.is_empty(),
        "rule: SQL writes belong in the shared write path (undo.rs write_world), a migration, or ALLOWED_WRITES in tests/scan.rs with a reason. Violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn the_scan_for_sql_writes_flags_a_write_planted_outside_the_write_path() {
    let planted = "fn sneaky(conn: &Connection) {\n    conn.execute(\"DELETE FROM nodes WHERE id = 1\", []).unwrap();\n}\n";
    let found = write_violations("planted.rs", planted);
    assert_eq!(
        found.len(),
        1,
        "one planted write is one violation, got {found:?}"
    );
    assert!(
        found[0].starts_with("planted.rs:2:"),
        "the message names the file and line: {}",
        found[0]
    );
    assert!(
        found[0].contains("sneaky()"),
        "and the function: {}",
        found[0]
    );
}

#[test]
fn the_scan_for_sql_writes_accepts_writes_inside_the_write_path_and_helpers_that_take_its_transaction(
) {
    let fine = "fn create(path: &Path) {\n    write_world(path, None, |tx| {\n        tx.execute(\"INSERT INTO nodes (title) VALUES (?1)\", [])\n    });\n}\nfn helper(tx: &Transaction) {\n    tx.execute(\"UPDATE nodes SET title = 'x'\", []).unwrap();\n}\n";
    assert!(
        write_violations("planted.rs", fine).is_empty(),
        "{:?}",
        write_violations("planted.rs", fine)
    );
}

/// Each ALLOWED_WRITES entry that no longer matches the code: its file is not among `files`, or its
/// function is missing from that file or has no write statement in its body.
fn stale_allow_list_entries(
    allowed: &[(&str, &str, &str)],
    files: &[(String, String)],
) -> Vec<String> {
    allowed
        .iter()
        .filter(|(file, function, _)| !entry_names_a_write(file, function, files))
        .map(|(file, function, _)| {
            format!(
                "ALLOWED_WRITES names {function}() in {file}, but {file} is not an engine source file \
                 or {function}() has no write statement. Re-key the entry to the file that holds the \
                 write, or remove it from ALLOWED_WRITES in tests/scan.rs."
            )
        })
        .collect()
}

/// True when `function` exists in the engine source file `file` and its body holds a write statement.
fn entry_names_a_write(file: &str, function: &str, files: &[(String, String)]) -> bool {
    files
        .iter()
        .filter(|(name, _)| name == file)
        .any(|(_, text)| function_has_write(text, function))
}

/// True when the body of `function` in `text` holds a write statement.
fn function_has_write(text: &str, function: &str) -> bool {
    let lines = lines_of(text);
    let Some(start) = lines
        .iter()
        .position(|l| defined_fn(l).as_deref() == Some(function))
    else {
        return false;
    };
    let mut depth = 0i32;
    let mut opened = false;
    for line in &lines[start..] {
        let trimmed = line.trim();
        if !trimmed.starts_with("//") && is_write_statement(trimmed) {
            return true;
        }
        for c in code_without_strings(line).chars() {
            match c {
                '{' => {
                    depth += 1;
                    opened = true;
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        if opened && depth == 0 {
            break;
        }
    }
    false
}

/// A line with the text of its string literals removed, so braces inside them do not count.
fn code_without_strings(line: &str) -> String {
    let mut out = String::new();
    let mut in_string = false;
    let mut escaped = false;
    for c in line.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn the_allow_list_check_flags_an_entry_whose_file_is_missing() {
    let files = vec![(
        "planted.rs".to_string(),
        "fn add(conn: &Connection) {\n    conn.execute(\"INSERT INTO hop_buttons (number) VALUES (1)\", []).unwrap();\n}\n".to_string(),
    )];
    let stale = stale_allow_list_entries(&[("gone.rs", "add", "reason")], &files);
    assert_eq!(
        stale.len(),
        1,
        "one stale entry is one report, got {stale:?}"
    );
    assert!(
        stale[0].contains("gone.rs"),
        "the report names the file: {}",
        stale[0]
    );
}

#[test]
fn the_allow_list_check_flags_an_entry_whose_function_has_no_write() {
    let files = vec![(
        "planted.rs".to_string(),
        "fn reads(conn: &Connection) {\n    conn.query_row(\"SELECT 1\", [], |_| Ok(())).unwrap();\n}\n".to_string(),
    )];
    let stale = stale_allow_list_entries(&[("planted.rs", "reads", "reason")], &files);
    assert_eq!(
        stale.len(),
        1,
        "one stale entry is one report, got {stale:?}"
    );
    assert!(
        stale[0].contains("reads()"),
        "the report names the function: {}",
        stale[0]
    );
}

#[test]
fn the_allow_list_check_accepts_an_entry_whose_function_writes() {
    let files = vec![(
        "planted.rs".to_string(),
        "fn drop_it(conn: &Connection) {\n    conn.execute(\"DELETE FROM hop_buttons WHERE number = 1\", []).unwrap();\n}\n".to_string(),
    )];
    assert!(stale_allow_list_entries(&[("planted.rs", "drop_it", "reason")], &files).is_empty());
}

#[test]
fn every_allow_list_entry_still_names_a_real_write() {
    let stale = stale_allow_list_entries(&ALLOWED_WRITES, &engine_source_files());
    assert!(
        stale.is_empty(),
        "stale ALLOWED_WRITES entries in tests/scan.rs: fix or remove each.\n{}",
        stale.join("\n")
    );
}

#[test]
fn the_tauri_layer_holds_no_sql_and_does_not_import_rusqlite() {
    let sources = tauri_sources();
    assert!(sources.iter().any(|(name, _)| name == "main.rs"));
    let violations: Vec<String> = sources
        .iter()
        .flat_map(|(name, text)| {
            tauri_violations(text)
                .into_iter()
                .map(move |v| format!("{name} {v}"))
        })
        .collect();
    assert!(
        violations.is_empty(),
        "rule: the Tauri layer converts types and errors only; SQL and rusqlite live in crates/world-engine. Violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn the_tauri_layer_scan_flags_sql_and_rusqlite_when_they_appear() {
    assert_eq!(
        tauri_violations("let n = conn.execute(\"INSERT INTO nodes VALUES (1)\", []);").len(),
        1
    );
    assert_eq!(tauri_violations("use rusqlite::Connection;").len(), 1);
    assert!(tauri_violations("// INSERT INTO nodes is discussed in a comment").is_empty());
}

#[test]
fn every_tauri_command_is_in_the_undo_harness_table_or_on_the_tauri_only_list() {
    let text: String = tauri_sources()
        .into_iter()
        .map(|(_, text)| text + "\n")
        .collect();
    let registered: BTreeSet<String> = include_str!("revision.rs")
        .split("name: \"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next().map(str::to_string))
        .collect();
    let tauri_only: BTreeSet<&str> = TAURI_ONLY.iter().map(|(n, _)| *n).collect();
    let unlisted: Vec<String> = tauri_command_names(&text)
        .into_iter()
        .filter(|n| !registered.contains(n) && !tauri_only.contains(n.as_str()))
        .collect();
    assert!(
        unlisted.is_empty(),
        "Tauri commands with no undo harness entry and no TAURI_ONLY entry: {unlisted:?}. Add each to commands() in tests/revision.rs, or to TAURI_ONLY here with a reason."
    );
    let commands_found = tauri_command_names(&text);
    assert!(
        commands_found.len() > 40,
        "the command scan should find the Tauri commands"
    );
    for name in TAURI_ONLY_WRITES {
        assert!(
            commands_found.contains(name),
            "{name} is listed as a Tauri-only write but is not a Tauri command"
        );
    }
}

/// The onboarding commands that stay (ADR 0037): saved summaries can be listed, opened and deleted.
const KEPT_ONBOARDING_COMMANDS: [&str; 3] = [
    "list_onboarding_summaries",
    "load_onboarding_summary",
    "delete_onboarding_summary",
];

/// The command names in the shell's `generate_handler![...]` list, without their module paths.
fn handler_names(text: &str) -> BTreeSet<String> {
    let (_, rest) = text
        .split_once("generate_handler![")
        .expect("main.rs should hold the Tauri handler list");
    let (list, _) = rest
        .split_once(']')
        .expect("the Tauri handler list should be closed");
    lines_of(list)
        .into_iter()
        .map(|line| line.split("//").next().unwrap_or(""))
        .flat_map(|line| line.split(','))
        .map(|entry| entry.rsplit("::").next().unwrap_or("").trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

/// The handler names that belong to the removed onboarding.
fn removed_onboarding_commands(names: &BTreeSet<String>) -> Vec<&str> {
    names
        .iter()
        .map(String::as_str)
        .filter(|n| {
            *n == "accept_node_proposal"
                || (n.contains("onboarding") && !KEPT_ONBOARDING_COMMANDS.contains(n))
        })
        .collect()
}

#[test]
fn the_app_offers_no_onboarding_command_except_the_three_for_saved_summaries() {
    let main = fs::read_to_string(tauri_src().join("main.rs")).unwrap();
    let names = handler_names(&main);
    assert!(
        names.len() > 40,
        "the handler scan should find the Tauri commands"
    );
    for kept in KEPT_ONBOARDING_COMMANDS {
        assert!(
            names.contains(kept),
            "{kept} is missing from the handler list"
        );
    }
    let removed = removed_onboarding_commands(&names);
    assert!(
        removed.is_empty(),
        "onboarding was removed (ADR 0037), but the Tauri handler list still has: {removed:?}"
    );
}

#[test]
fn the_onboarding_command_scan_flags_a_planted_command_and_accepts_the_kept_ones() {
    let names = handler_names(
        "x.invoke_handler(diag::logged(tauri::generate_handler![
            onboarding::onboarding_turn,
            onboarding::save_onboarding_summary, // a comment
            accept_node_proposal,
            onboarding::list_onboarding_summaries,
            onboarding::load_onboarding_summary,
            onboarding::delete_onboarding_summary,
            create_world
        ]))",
    );
    assert_eq!(names.len(), 7);
    assert_eq!(
        removed_onboarding_commands(&names),
        vec![
            "accept_node_proposal",
            "onboarding_turn",
            "save_onboarding_summary"
        ]
    );
}

/// This file: the only one the scan below skips, because it holds the banned names.
const SCAN_FILE: &str = "crates/world-engine/tests/scan.rs";

/// Names only the removed onboarding used (ADR 0037): its commands, its harness and proposal types, its request
/// kinds and its data file. A Guide or the World Agent that brings one back on purpose (ADR 0032) takes it off here.
///
/// `onboarding_summary` alone is not listed: it is also the stored kind and the module of the saved summaries. The
/// removed command of that name is matched as it is defined, registered or called.
const REMOVED_ONBOARDING_NAMES: [&str; 25] = [
    "accept_node_proposal",
    "onboarding_modes",
    "onboarding_turn",
    "onboarding_redo",
    "onboarding_created_nodes",
    "save_onboarding_summary",
    "fn onboarding_summary",
    "onboarding::onboarding_summary",
    "(\"onboarding_summary\"",
    "parse_onboarding",
    "struct Onboarding",
    "impl Onboarding",
    "OnboardingMode",
    "OnboardingStage",
    "OnboardingError",
    "OnboardingPanel",
    "graph_summary",
    "GraphSummary",
    "NodeProposal",
    "ProposedLink",
    "AcceptedProposal",
    "onboarding.turn",
    "onboarding.redo",
    "onboarding.summary",
    "onboarding/modes.json",
];

/// Whether the text holds the name as a whole word: not as part of a longer identifier.
fn holds_word(text: &str, name: &str) -> bool {
    let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices(name).any(|(at, _)| {
        let end = at + name.len();
        !(part(name.chars().next()) && part(text[..at].chars().next_back()))
            && !(part(name.chars().next_back()) && part(text[end..].chars().next()))
    })
}

/// Every file under a folder, subfolders included.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(files_under(&path));
        } else {
            files.push(path);
        }
    }
    files.sort();
    files
}

/// The files of the app, the shell and the crates that hold a removed onboarding name, as "path: names", and how
/// many files were read. Paths are relative to the root, with forward slashes.
fn onboarding_leftovers(root: &Path) -> (Vec<String>, usize) {
    let mut found = Vec::new();
    let mut read = 0;
    for folder in ["src", "src-tauri/src", "crates"] {
        let files = files_under(&root.join(folder));
        assert!(!files.is_empty(), "{folder} should hold files to scan");
        for file in files {
            let name = file
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if name == SCAN_FILE {
                continue;
            }
            read += 1;
            let bytes = fs::read(&file).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            let names: Vec<&str> = REMOVED_ONBOARDING_NAMES
                .into_iter()
                .filter(|n| holds_word(&text, n))
                .collect();
            if !names.is_empty() {
                found.push(format!("{name}: {}", names.join(", ")));
            }
        }
    }
    (found, read)
}

#[test]
fn no_removed_onboarding_name_is_left_in_the_app_the_shell_or_the_crates() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (found, read) = onboarding_leftovers(&root);
    assert!(read > 200, "the scan read only {read} files");
    assert!(
        found.is_empty(),
        "onboarding was removed (ADR 0037), but these files still name it:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_onboarding_scan_walks_subfolders_matches_whole_words_and_skips_only_itself() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "src/deep/er/Panel.tsx",
        "invoke<string>(\"onboarding_summary\", {});",
    );
    write("src-tauri/src/shell.rs", "pub fn onboarding_turn() {}");
    write("crates/a/src/lib.rs", "/// See `onboarding.turn`.");
    write(SCAN_FILE, "onboarding_turn");
    write("crates/b/tests/scan.rs", "graph_summary(&path)");
    // What stays: the saved summaries, their stored kind and longer names that only contain a removed one.
    write(
        "crates/c/src/kept.rs",
        "mod onboarding_summary; use onboarding_summary::{list_onboarding_summaries}; \"onboarding_summary\" => 1, \
         struct OnboardingSummary; paragraph_summary; onboarding_turned; my_onboarding_turn",
    );

    let (found, read) = onboarding_leftovers(dir.path());

    assert_eq!(read, 5);
    assert_eq!(
        found,
        vec![
            "src/deep/er/Panel.tsx: (\"onboarding_summary\"",
            "src-tauri/src/shell.rs: onboarding_turn",
            "crates/a/src/lib.rs: onboarding.turn",
            "crates/b/tests/scan.rs: graph_summary",
        ]
    );
}

/// Wire types in the Tauri layer that mirror an engine type, each with why it stays. The layer passes
/// engine types through, so this is short. Only the delete-Label refusal payload is listed.
const WIRE_MIRROR_ALLOW: [(&str, &str); 1] = [(
    "DeleteLabelError",
    "the delete-Label refusal the UI reads as a tagged union: label_in_use with the blocking Node ids, or a message. It is built from the engine's EngineError in the shell; moving it into the engine is undecided.",
)];

/// The identifier words in a piece of Rust text.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
}

/// The public type names the engine defines: `pub struct`, `pub enum` and `pub type`.
fn engine_type_names() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for (_, text) in engine_source_files() {
        for line in lines_of(&text) {
            let t = line.trim_start();
            for keyword in ["pub struct ", "pub enum ", "pub type "] {
                if let Some(rest) = t.strip_prefix(keyword) {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    if !name.is_empty() {
                        names.insert(name);
                    }
                }
            }
        }
    }
    names
}

/// The name a line declares, when it starts a struct or an enum.
fn declared_type(line: &str) -> Option<String> {
    let t = line.trim_start();
    let rest = t.strip_prefix("pub ").unwrap_or(t);
    let rest = rest
        .strip_prefix("struct ")
        .or_else(|| rest.strip_prefix("enum "))?;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Every struct or enum in a file that derives Serialize or Deserialize: (name, declaration text).
fn serde_types(text: &str) -> Vec<(String, String)> {
    let lines = lines_of(text);
    let mut found = Vec::new();
    for i in 0..lines.len() {
        let t = lines[i].trim();
        if !(t.starts_with("#[derive(") && (t.contains("Serialize") || t.contains("Deserialize"))) {
            continue;
        }
        let mut j = i + 1;
        while j < lines.len() && lines[j].trim_start().starts_with("#[") {
            j += 1;
        }
        if j >= lines.len() {
            continue;
        }
        if let Some(name) = declared_type(lines[j]) {
            let end = (j..lines.len())
                .find(|&k| lines[k].trim_end() == "}" || lines[k].trim_end().ends_with(';'))
                .unwrap_or(lines.len() - 1);
            found.push((name, lines[j..=end].join("\n")));
        }
    }
    found
}

/// The wire mirror rules, on one file. Each violation is (the wire type it is about, what breaks the rule):
/// a serde type whose name (without a trailing Dto) or fields name an engine type; a From impl from an
/// engine type; and a function that takes an engine type and returns a serde type.
fn wire_mirror_violations(
    text: &str,
    engine: &BTreeSet<String>,
    wire: &BTreeSet<String>,
) -> Vec<(String, String)> {
    let mentions = |s: &str| words(s).any(|w| engine.contains(w));
    let mut out = Vec::new();
    for (name, decl) in serde_types(text) {
        let base = name.strip_suffix("Dto").unwrap_or(&name);
        if engine.contains(base) || mentions(&decl) {
            out.push((
                name,
                "a serde type that mirrors or holds an engine type".to_string(),
            ));
        }
    }
    let lines = lines_of(text);
    for line in &lines {
        let t = line.trim_start();
        if t.starts_with("impl") {
            if let Some(source) = t.split("From<").nth(1) {
                let source = source.split('>').next().unwrap_or("");
                if mentions(source) {
                    out.push((
                        t.to_string(),
                        "a conversion from an engine type into the shell".to_string(),
                    ));
                }
            }
        }
    }
    for (i, line) in lines.iter().enumerate() {
        if defined_fn(line).is_none() {
            continue;
        }
        let mut signature = String::new();
        for l in &lines[i..] {
            signature.push_str(l);
            signature.push(' ');
            if l.contains('{') || l.trim_end().ends_with(';') {
                break;
            }
        }
        let head = signature.split('{').next().unwrap_or("");
        let (params, ret) = head.split_once("->").unwrap_or((head, ""));
        if !mentions(params) {
            continue;
        }
        for w in words(ret) {
            if wire.contains(w) {
                out.push((
                    w.to_string(),
                    "a function that takes an engine type and returns a serde type".to_string(),
                ));
            }
        }
    }
    out
}

/// Every serde type name in the Tauri layer's sources.
fn all_wire_names(sources: &[(String, String)]) -> BTreeSet<String> {
    sources
        .iter()
        .flat_map(|(_, text)| serde_types(text).into_iter().map(|(name, _)| name))
        .collect()
}

#[test]
fn the_tauri_layer_declares_no_wire_mirror_of_an_engine_type() {
    let engine = engine_type_names();
    assert!(
        engine.contains("Node") && engine.contains("Edge"),
        "the engine's public types should be found"
    );
    let sources = tauri_sources();
    let wire = all_wire_names(&sources);
    for (name, _) in WIRE_MIRROR_ALLOW {
        assert!(
            wire.contains(name),
            "{name} is on the wire mirror allow-list but is no longer a serde type in the Tauri layer"
        );
    }
    let violations: Vec<String> = sources
        .iter()
        .flat_map(|(file, text)| {
            wire_mirror_violations(text, &engine, &wire)
                .into_iter()
                .filter(|(name, _)| !WIRE_MIRROR_ALLOW.iter().any(|(allowed, _)| allowed == name))
                .map(move |(name, what)| format!("{file}: {name}: {what}"))
        })
        .collect();
    assert!(
        violations.is_empty(),
        "rule: the Tauri layer passes engine types through and declares no wire mirror of one. Violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn the_wire_mirror_scan_flags_a_planted_mirror_a_planted_field_and_a_planted_conversion() {
    let engine: BTreeSet<String> = ["Node", "EngineError"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mirror = "#[derive(Serialize)]\nstruct NodeDto {\n    id: i64,\n}\n\nimpl From<Node> for NodeDto {\n    fn from(n: Node) -> Self {\n        NodeDto { id: n.id }\n    }\n}\n";
    let wire = all_wire_names(&[("planted.rs".to_string(), mirror.to_string())]);
    let found = wire_mirror_violations(mirror, &engine, &wire);
    assert!(
        found.iter().any(|(name, _)| name == "NodeDto"),
        "a planted mirror: {found:?}"
    );
    assert!(
        found
            .iter()
            .any(|(name, _)| name == "impl From<Node> for NodeDto {"),
        "a planted conversion: {found:?}"
    );

    let holder = "#[derive(Serialize)]\nstruct Holder {\n    node: Node,\n}\n";
    let found = wire_mirror_violations(holder, &engine, &BTreeSet::new());
    assert!(
        found.iter().any(|(name, _)| name == "Holder"),
        "a planted field: {found:?}"
    );

    let refusal = "#[derive(Serialize)]\nenum Refusal {\n    Message { message: String },\n}\n\nfn refuse(e: world_engine::EngineError) -> Refusal {\n    Refusal::Message { message: e.to_string() }\n}\n";
    let wire = all_wire_names(&[("planted.rs".to_string(), refusal.to_string())]);
    let found = wire_mirror_violations(refusal, &engine, &wire);
    assert!(
        found.iter().any(|(name, _)| name == "Refusal"),
        "a planted refusal: {found:?}"
    );
}

#[test]
fn the_wire_mirror_allow_list_is_short_and_each_entry_has_a_reason() {
    assert_eq!(
        WIRE_MIRROR_ALLOW.len(),
        1,
        "only the delete-Label payload is allowed"
    );
    assert_eq!(WIRE_MIRROR_ALLOW[0].0, "DeleteLabelError");
    for (name, reason) in WIRE_MIRROR_ALLOW {
        assert!(!reason.trim().is_empty(), "{name} needs a reason");
    }
}

/// Names of the option to leave secrets out, and of the second vector and the second keyword search that it needed. The
/// amendment of ADR 0034 (2026-12-30) removed all of it: the model is always given the secrets.
const SECRETS_OPTION: [&str; 10] = [
    "include_secrets",
    "includeSecrets",
    "read_secrets",
    "readSecrets",
    "VectorIndex",
    "keyword_search_with_secrets",
    "drop_secret_public_vectors",
    "secret_node_ids",
    "secrets-on",
    "secrets-included",
];

/// The files of the schema steps that made the chats' mark and drop it. They have to name the column.
const NAME_THE_OLD_COLUMN: [&str; 2] = ["lib.rs", "known_by.rs"];

/// Every line of `text` that holds one of SECRETS_OPTION as a whole word.
fn secrets_option_lines(file: &str, text: &str) -> Vec<String> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let mut found = Vec::new();
    for (index, line) in lines_of(text).iter().enumerate() {
        for word in line.split(|c| !is_word(c)) {
            let old_column = word == "read_secrets" && NAME_THE_OLD_COLUMN.contains(&file);
            if SECRETS_OPTION.contains(&word) && !old_column {
                found.push(format!("{file}:{}: {word}", index + 1));
            }
        }
    }
    found
}

/// Every source file under `dir`, its folders included: (file name, text).
fn sources_under(dir: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(sources_under(&path));
        } else if path
            .extension()
            .is_some_and(|x| ["rs", "ts", "tsx", "css"].iter().any(|kind| x == *kind))
        {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            files.push((name, fs::read_to_string(&path).unwrap()));
        }
    }
    files
}

#[test]
fn no_source_has_the_option_to_leave_secrets_out() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in [
        "crates/world-engine/src",
        "crates/world-engine/examples",
        "crates/embeddings/src",
        "crates/inference/src",
        "crates/world-bench/src",
        "src-tauri/src",
        "src",
    ] {
        files.extend(sources_under(&root.join(dir)));
    }
    for read in [
        "embeddings.rs",
        "assistant.rs",
        "loreIndex.ts",
        "styles.css",
    ] {
        assert!(files.iter().any(|(name, _)| name == read), "{read}");
    }

    let found: Vec<String> = files
        .iter()
        .flat_map(|(name, text)| secrets_option_lines(name, text))
        .collect();

    assert!(found.is_empty(), "left over:\n{}", found.join("\n"));
}

#[test]
fn the_scan_for_the_secrets_option_reads_whole_words() {
    let planted =
        "let include_secrets = true;\nlet include_secrets_too = 1;\n.lore .secrets-on {\n";
    assert_eq!(
        secrets_option_lines("planted.rs", planted),
        ["planted.rs:1: include_secrets", "planted.rs:3: secrets-on"]
    );
    let column = "read_secrets INTEGER NOT NULL";
    assert!(secrets_option_lines("lib.rs", column).is_empty());
    assert_eq!(secrets_option_lines("history.rs", column).len(), 1);
}
