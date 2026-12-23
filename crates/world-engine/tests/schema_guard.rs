//! Guard: no test or UI file hard-codes the World schema version. Raising `CURRENT_SCHEMA_VERSION`
//! (crates/world-engine/src/lib.rs) must not need edits to tests, only the new migration test.
//! This is the Rust half; `tests/ui/schemaGuard.test.ts` applies the same rules to `tests/` and `src/`.
//!
//! A line may name an old version on purpose (a frozen World, a Checkpoint copy taken before an upgrade)
//! when it carries the marker `schema-guard: frozen`, or when the file is named `schema_vN.rs`.
use std::fs;
use std::path::{Path, PathBuf};

const MARKER: &str = "schema-guard: frozen";
/// The files this file is, which quote the forms they look for.
const SELF_NAMES: &[&str] = &["schema_guard.rs", "schemaGuard.test.ts"];

/// The 1-based lines of `text` that hard-code a schema number. Three forms count: "schema 14" in prose,
/// and a schema read (`schema_version` or `schemaVersion`) that expects a literal, on its line or on the
/// next line when the call continues there.
fn find_hard_coded_schema(file_name: &str, text: &str) -> Vec<usize> {
    if is_frozen_file(file_name) {
        return Vec::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.contains(MARKER) {
            continue;
        }
        if names_schema_number(line) {
            found.push(i + 1);
        } else if let Some(literal) = schema_read_literal(&lines, i) {
            found.push(literal + 1);
        }
    }
    found
}

/// `schema_vN.rs`: a test file that is frozen to one old version by its name.
fn is_frozen_file(name: &str) -> bool {
    name.strip_prefix("schema_v")
        .and_then(|rest| rest.strip_suffix(".rs"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// "schema 14" or "Schema 6" in prose or a message.
fn names_schema_number(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.match_indices("schema ").any(|(at, _)| {
        lower
            .as_bytes()
            .get(at + "schema ".len())
            .is_some_and(u8::is_ascii_digit)
    })
}

/// The 0-based index of the line holding a literal expected from a schema read at line `i`, if any.
fn schema_read_literal(lines: &[&str], i: usize) -> Option<usize> {
    let line = lines[i];
    let lower = line.to_ascii_lowercase();
    if !(lower.contains("schema_version") || lower.contains("schemaversion")) {
        return None;
    }
    if has_literal(line) {
        return Some(i);
    }
    let continues = line.trim_end().ends_with([',', '(', '=']);
    let next = *lines.get(i + 1)?;
    if continues && !next.contains(MARKER) && has_literal(next) {
        return Some(i + 1);
    }
    None
}

fn has_literal(line: &str) -> bool {
    has_quoted_digits(line) || has_bare_digit_after_separator(line)
}

/// `"7"` or `'7'`.
fn has_quoted_digits(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.iter().enumerate().any(|(i, &quote)| {
        if quote != b'"' && quote != b'\'' {
            return false;
        }
        let digits = bytes[i + 1..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        digits > 0 && bytes.get(i + 1 + digits) == Some(&quote)
    })
}

/// A bare number after `,`, `=`, `toBe(` or `toEqual(`, as in `assert_eq!(x.schema_version, 14)`.
fn has_bare_digit_after_separator(line: &str) -> bool {
    let bytes = line.as_bytes();
    (0..bytes.len()).any(|i| {
        let after = if bytes[i..].starts_with(b"toBe(") {
            i + "toBe(".len()
        } else if bytes[i..].starts_with(b"toEqual(") {
            i + "toEqual(".len()
        } else if bytes[i] == b',' || bytes[i] == b'=' {
            i + 1
        } else {
            return false;
        };
        let rest = bytes[after..]
            .iter()
            .skip_while(|b| **b == b' ')
            .copied()
            .collect::<Vec<u8>>();
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        digits > 0
            && !rest
                .get(digits)
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
    })
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("repository root should exist")
}

fn collect_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "node_modules" && name != "target" && name != "dist" {
                collect_sources(&path, out);
            }
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rs" | "ts" | "tsx" | "mjs")
        ) && !SELF_NAMES.contains(&name.as_str())
        {
            out.push(path);
        }
    }
}

#[test]
fn the_detector_flags_a_schema_number_in_prose_or_in_an_expectation() {
    assert_eq!(
        find_hard_coded_schema("e2e.ts", "toContainText(\"upgrading it to schema 14\")"),
        vec![1]
    );
    assert_eq!(
        find_hard_coded_schema(
            "e2e.ts",
            "expect(schemaVersion(app.worldPath)).toBe(\"14\");"
        ),
        vec![1]
    );
    assert_eq!(
        find_hard_coded_schema("x.rs", "assert_eq!(info.schema_version, 14);"),
        vec![1]
    );
}

#[test]
fn the_detector_flags_a_literal_on_the_line_after_a_schema_read_that_continues() {
    let text = "assert_eq!(\n    support::meta(&copy, \"schema_version\"),\n    \"7\",\n);";
    assert_eq!(find_hard_coded_schema("x.rs", text), vec![3]);
}

#[test]
fn the_detector_passes_the_constant_and_unrelated_numbers() {
    assert!(find_hard_coded_schema(
        "x.rs",
        "assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);"
    )
    .is_empty());
    assert!(
        find_hard_coded_schema("x.rs", "let info = open(&p);\nassert_eq!(list.len(), 1);")
            .is_empty()
    );
}

#[test]
fn the_detector_lets_a_frozen_line_or_a_frozen_file_name_an_old_version() {
    assert!(find_hard_coded_schema(
        "x.rs",
        "    support::meta(&copy, \"schema_version\"), // schema-guard: frozen\n    \"7\","
    )
    .is_empty());
    assert!(find_hard_coded_schema("schema_v7.rs", "assert_eq!(x, \"schema 7\");").is_empty());
}

#[test]
fn no_test_or_ui_file_hard_codes_the_schema_version() {
    let root = repo_root();
    let mut files = Vec::new();
    collect_sources(&root.join("tests"), &mut files);
    collect_sources(&root.join("src"), &mut files);
    collect_sources(&root.join("crates/world-engine/tests"), &mut files);
    files.sort();

    let mut failures = Vec::new();
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let relative = file
            .strip_prefix(&root)
            .unwrap_or(&file)
            .display()
            .to_string();
        for line in find_hard_coded_schema(&name, &text) {
            failures.push(format!("{relative}:{line}"));
        }
    }
    assert!(
        failures.is_empty(),
        "hard-coded schema numbers; use CURRENT_SCHEMA_VERSION instead (the engine's pub const; \
         the e2e suite reads it with tests/e2e/lib/schemaVersion.ts), or mark a frozen World with \
         `schema-guard: frozen`:\n  {}",
        failures.join("\n  ")
    );
}
