//! Frozen old-schema Worlds for the upgrade tests and for tests that need data written by an older build.
//!
//! Each step below is the DDL and seed rows one schema version added. They were copied from the upgrade
//! functions in `crates/world-engine/src/lib.rs` and are NOT derived from them, so a later change to a
//! migration cannot silently change what an old fixture looks like. Never edit an existing step; when a new
//! schema version ships, add its step here. The builders never call the engine.
//!
//! Use from a test file with `mod support;` and then `support::frozen_world(dir, "campaign", 6)`.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rusqlite::{params, Connection};
use tempfile::TempDir;
use world_engine::SecretContent;

/// Wall-clock budgets and `best_of` for the scale tests (`tests/*scale*.rs`).
pub mod timing;

/// One-transaction seeding of the large graphs the query tests read.
pub mod bulk;

/// The World of the secret link tests, and who knows an Edge.
pub mod links;

/// The name a frozen World is given (versions 2 and later store a name in `meta`).
pub const FROZEN_NAME: &str = "Eldermarch";

/// The Labels schema version 4 seeded (ticket 04). Frozen here; the engine's list may grow later.
pub const CORE_LABELS_AT_V4: [&str; 15] = [
    "Planet",
    "Continent",
    "Country",
    "Kingdom",
    "City",
    "Town/Village",
    "Dungeon/POI",
    "Person",
    "Family",
    "Faction",
    "Pantheon/God",
    "Magic System",
    "Artifact/Object",
    "Historical Event/War",
    "Session Log",
];

/// The Tiers schema version 7 seeded, highest first, with the Labels that start in each (ADR 0017).
pub const DEFAULT_TIERS_AT_V7: [(&str, &[&str]); 7] = [
    ("World", &["World"]),
    ("Planet", &["Planet"]),
    ("Continent", &["Continent"]),
    ("Country/Kingdom", &["Country", "Kingdom"]),
    ("City", &["City"]),
    ("Town/Village", &["Town/Village"]),
    ("Dungeon/POI", &["Dungeon/POI"]),
];

/// Schema version 1 (ticket 01): a meta table with a schema version and no name.
const STEP_1_BASE: &str = "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);";

/// Schema version 2 (ticket 02): the name is stored in meta, which v1 did not have.
/// Only the meta rows are written by the builder, so there is no DDL for this step.
const STEP_2_NAME: &str = "";

/// Schema version 3 (ticket 03): Nodes and the full-text index over title, hook and traits.
const STEP_3_NODES: &str = "CREATE TABLE nodes (
         id INTEGER PRIMARY KEY,
         title TEXT NOT NULL,
         hook TEXT NOT NULL DEFAULT '',
         traits TEXT NOT NULL DEFAULT '[]',
         secrets TEXT NOT NULL DEFAULT ''
     );
     CREATE VIRTUAL TABLE node_fts USING fts5(
         title, hook, traits, content='nodes', content_rowid='id'
     );
     CREATE TRIGGER nodes_ai AFTER INSERT ON nodes BEGIN
         INSERT INTO node_fts (rowid, title, hook, traits)
         VALUES (new.id, new.title, new.hook, new.traits);
     END;
     CREATE TRIGGER nodes_ad AFTER DELETE ON nodes BEGIN
         INSERT INTO node_fts (node_fts, rowid, title, hook, traits)
         VALUES ('delete', old.id, old.title, old.hook, old.traits);
     END;
     CREATE TRIGGER nodes_au AFTER UPDATE ON nodes BEGIN
         INSERT INTO node_fts (node_fts, rowid, title, hook, traits)
         VALUES ('delete', old.id, old.title, old.hook, old.traits);
         INSERT INTO node_fts (rowid, title, hook, traits)
         VALUES (new.id, new.title, new.hook, new.traits);
     END;";

/// Schema version 4 (ticket 04): the Label catalogue and the Node-to-Label join table. The core
/// Labels are seeded by the builder, one row each, built in.
const STEP_4_LABELS: &str = "CREATE TABLE labels (
         id INTEGER PRIMARY KEY,
         name TEXT NOT NULL UNIQUE COLLATE NOCASE,
         builtin INTEGER NOT NULL DEFAULT 0
     );
     CREATE TABLE node_labels (
         node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
         label_id INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
         PRIMARY KEY (node_id, label_id)
     );
     CREATE INDEX node_labels_by_label ON node_labels (label_id);";

/// Schema version 5 (ticket 05): Edges.
const STEP_5_EDGES: &str = "CREATE TABLE edges (
         id INTEGER PRIMARY KEY,
         source INTEGER NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
         target INTEGER NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
         predicate TEXT NOT NULL,
         time_state TEXT NOT NULL DEFAULT 'current' CHECK (time_state IN ('current', 'past')),
         certainty TEXT NOT NULL DEFAULT 'canon' CHECK (certainty IN ('canon', 'rumor')),
         containment INTEGER NOT NULL DEFAULT 0 CHECK (containment IN (0, 1)),
         CHECK (source <> target)
     );
     CREATE INDEX edges_source ON edges (source);
     CREATE INDEX edges_target ON edges (target);";

/// Schema version 6 (ticket 06, ADR 0005): the flag that marks Edges made by a mention.
const STEP_6_FROM_MENTION: &str = "ALTER TABLE edges ADD COLUMN from_mention INTEGER NOT NULL DEFAULT 0 CHECK (from_mention IN (0, 1));";

/// Schema version 7 (ADR 0017, hop buttons): the built-in World Label (a custom 'world' Label is adopted
/// with its id), the Tier tables, the saved hop buttons. The Tier rows are seeded by `seed_tiers_v7`.
/// The containment repair of the real upgrade is engine logic and is not repeated here.
const STEP_7_TIERS: &str =
    "UPDATE labels SET name = 'World', builtin = 1 WHERE name = 'World' COLLATE NOCASE;
     INSERT INTO labels (name, builtin)
     SELECT 'World', 1 WHERE NOT EXISTS (SELECT 1 FROM labels WHERE name = 'World' COLLATE NOCASE);
     CREATE TABLE tiers (
         id INTEGER PRIMARY KEY,
         name TEXT NOT NULL UNIQUE,
         position INTEGER NOT NULL UNIQUE CHECK (position >= 0),
         colour_slot INTEGER NOT NULL UNIQUE CHECK (colour_slot BETWEEN 0 AND 7)
     );
     CREATE TABLE tier_labels (
         label_id INTEGER PRIMARY KEY REFERENCES labels (id) ON DELETE CASCADE,
         tier_id INTEGER NOT NULL REFERENCES tiers (id) ON DELETE CASCADE
     );
     CREATE INDEX tier_labels_by_tier ON tier_labels (tier_id);
     CREATE TABLE hop_buttons (
         number INTEGER PRIMARY KEY CHECK (number BETWEEN 1 AND 20)
     );";

/// Schema version 8 (ticket 26): the dismissed session proposals.
const STEP_8_DISMISSALS: &str = "CREATE TABLE dismissed_proposals (
         session_node_id INTEGER NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
         fingerprint TEXT NOT NULL,
         PRIMARY KEY (session_node_id, fingerprint)
     );";

/// Schema version 10 (Phase 3 ticket 04): the derived vector table, two vectors per Node (ADR 0012).
const STEP_10_VECTORS: &str = "CREATE TABLE node_vectors (
         node_id INTEGER NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
         kind TEXT NOT NULL CHECK (kind IN ('public', 'full')),
         model TEXT NOT NULL,
         content_hash TEXT NOT NULL,
         vector BLOB NOT NULL,
         PRIMARY KEY (node_id, kind)
     );";

/// Schema version 11 (Phase 3 ticket 10, ADR 0023): the Lore Assistant's saved conversations.
const STEP_11_CONVERSATIONS: &str = "CREATE TABLE conversations (
         id TEXT PRIMARY KEY,
         created_ms INTEGER NOT NULL,
         updated_ms INTEGER NOT NULL,
         title TEXT NOT NULL,
         turns INTEGER NOT NULL CHECK (turns >= 0),
         read_secrets INTEGER NOT NULL CHECK (read_secrets IN (0, 1)),
         body TEXT NOT NULL
     );";

/// Schema version 12 (onboarding summaries, ADR 0023): a conversation's kind, assistant chat or onboarding
/// summary.
const STEP_12_CONVERSATION_KIND: &str = "ALTER TABLE conversations ADD COLUMN kind TEXT NOT NULL
         DEFAULT 'assistant' CHECK (kind IN ('assistant', 'onboarding_summary'));";

/// Schema version 13 (World Rules, ADR 0027): the built-in World Rules Label, given as rows only.
fn seed_world_rules_v13(conn: &Connection) {
    conn.execute(
        "INSERT INTO labels (name, builtin) VALUES ('World Rules', 1)",
        [],
    )
    .unwrap();
}

/// Schema version 14 (Needs detail, ADR 0030): the built-in Label, given as rows only. No DDL.
fn seed_needs_detail_v14(conn: &Connection) {
    conn.execute(
        "INSERT INTO labels (name, builtin) VALUES ('Needs detail', 1)",
        [],
    )
    .unwrap();
}

/// Schema version 15 (in-world calendar, ADR 0026): the built-in date Labels, given as rows only.
fn seed_date_labels_v15(conn: &Connection) {
    for name in ["Event", "Period"] {
        conn.execute(
            "INSERT INTO labels (name, builtin) VALUES (?1, 1)",
            params![name],
        )
        .unwrap();
    }
}

/// Schema version 15 (in-world calendar, ADR 0026): the calendar (one row when on), its months and its
/// weekday names. A World with no calendar has no rows here.
const STEP_15_CALENDAR: &str = "CREATE TABLE calendar (
         id INTEGER PRIMARY KEY CHECK (id = 1),
         days_per_week INTEGER NOT NULL CHECK (days_per_week >= 1),
         leap_every INTEGER,
         leap_month INTEGER,
         leap_days INTEGER,
         present_year INTEGER NOT NULL,
         present_month INTEGER NOT NULL,
         present_day INTEGER NOT NULL,
         enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1))
     );
     CREATE TABLE calendar_months (
         number INTEGER PRIMARY KEY CHECK (number >= 1),
         name TEXT NOT NULL,
         days INTEGER NOT NULL CHECK (days >= 1),
         outside_week INTEGER NOT NULL DEFAULT 0 CHECK (outside_week IN (0, 1))
     );
     CREATE TABLE calendar_weekdays (
         position INTEGER PRIMARY KEY CHECK (position >= 1),
         name TEXT NOT NULL
     );
     CREATE TABLE IF NOT EXISTS calendar_renames (
         id INTEGER PRIMARY KEY,
         kind TEXT NOT NULL CHECK (kind IN ('month', 'weekday')),
         number INTEGER NOT NULL CHECK (number >= 1),
         name TEXT NOT NULL,
         effective_year INTEGER NOT NULL,
         effective_month INTEGER NOT NULL CHECK (effective_month >= 1),
         effective_day INTEGER NOT NULL CHECK (effective_day >= 1),
         note TEXT
     );
     CREATE TABLE IF NOT EXISTS node_dates (
         node_id INTEGER PRIMARY KEY REFERENCES nodes(id) ON DELETE CASCADE,
         start_year INTEGER,
         start_month INTEGER,
         start_day INTEGER,
         start_precision TEXT CHECK (start_precision IN ('day', 'month', 'year')),
         start_about INTEGER NOT NULL DEFAULT 0 CHECK (start_about IN (0, 1)),
         end_year INTEGER,
         end_month INTEGER,
         end_day INTEGER,
         end_precision TEXT CHECK (end_precision IN ('day', 'month', 'year')),
         end_about INTEGER NOT NULL DEFAULT 0 CHECK (end_about IN (0, 1)),
         repeat_every INTEGER CHECK (repeat_every IS NULL OR repeat_every >= 1),
         repeat_until_year INTEGER,
         repeat_until_month INTEGER,
         repeat_until_day INTEGER
     );
     CREATE TABLE IF NOT EXISTS eras (
         position INTEGER PRIMARY KEY CHECK (position >= 1),
         name TEXT NOT NULL,
         start_year INTEGER,
         start_month INTEGER,
         start_day INTEGER,
         epoch INTEGER NOT NULL DEFAULT 0 CHECK (epoch IN (0, 1)),
         before_label TEXT,
         after_label TEXT,
         year_zero INTEGER NOT NULL DEFAULT 0 CHECK (year_zero IN (0, 1)),
         primary_kind TEXT NOT NULL DEFAULT 'after' CHECK (primary_kind IN ('after', 'before')),
         hook TEXT,
         secret INTEGER NOT NULL DEFAULT 0 CHECK (secret IN (0, 1)),
         dm_secret TEXT
     );
     ALTER TABLE edges ADD COLUMN since_year INTEGER;
     ALTER TABLE edges ADD COLUMN since_month INTEGER;
     ALTER TABLE edges ADD COLUMN since_day INTEGER;
     ALTER TABLE edges ADD COLUMN since_precision TEXT CHECK (since_precision IN ('day', 'month', 'year'));
     ALTER TABLE edges ADD COLUMN since_about INTEGER NOT NULL DEFAULT 0 CHECK (since_about IN (0, 1));
     ALTER TABLE edges ADD COLUMN until_year INTEGER;
     ALTER TABLE edges ADD COLUMN until_month INTEGER;
     ALTER TABLE edges ADD COLUMN until_day INTEGER;
     ALTER TABLE edges ADD COLUMN until_precision TEXT CHECK (until_precision IN ('day', 'month', 'year'));
     ALTER TABLE edges ADD COLUMN until_about INTEGER NOT NULL DEFAULT 0 CHECK (until_about IN (0, 1));";

/// Schema version 16 (Audiences, ADR 0028, ticket 01): the Edge-to-Audience relation. No rows are seeded.
const STEP_16_EDGE_AUDIENCES: &str = "CREATE TABLE edge_audiences (
         edge_id INTEGER NOT NULL REFERENCES edges(id) ON DELETE CASCADE,
         node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
         PRIMARY KEY (edge_id, node_id)
     );";

/// Schema version 17 (ADR 0034, secrets-and-knowers): each secret in a row of its own, who knows it, and who knows a
/// secret Node (ticket 04).
/// The rows are moved by `move_secrets_v17`, which then drops the old text column.
const STEP_17_SECRETS: &str = "CREATE TABLE secrets (
         id INTEGER PRIMARY KEY,
         node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
         position INTEGER NOT NULL,
         text TEXT NOT NULL
     );
     CREATE TABLE secret_knowers (
         secret_id INTEGER NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
         node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
         PRIMARY KEY (secret_id, node_id)
     );
     CREATE INDEX secrets_node_id ON secrets(node_id);
     CREATE TABLE node_knowers (
         node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
         knower_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
         PRIMARY KEY (node_id, knower_id)
     );";

/// Schema version 17 (ticket 04): the built-in Secret Label, given as rows only. A custom Label of that name is not
/// seeded here (the upgrade test covers it).
fn seed_secret_label_v17(conn: &Connection) {
    conn.execute(
        "INSERT INTO labels (name, builtin) VALUES ('Secret', 1)",
        [],
    )
    .unwrap();
}

/// Schema version 17: a Node's secrets text that is not blank becomes its first secret, as stored.
fn move_secrets_v17(conn: &Connection) {
    let texts: Vec<(i64, String)> = conn
        .prepare("SELECT id, secrets FROM nodes ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    for (node_id, text) in texts.iter().filter(|(_, text)| !text.trim().is_empty()) {
        conn.execute(
            "INSERT INTO secrets (node_id, position, text) VALUES (?1, 0, ?2)",
            params![node_id, text],
        )
        .unwrap();
    }
    conn.execute_batch("ALTER TABLE nodes DROP COLUMN secrets;")
        .unwrap();
}

/// Schema version 18 (ADR 0034, secrets-and-knowers ticket 06): the flag that marks a secret link, and which secrets make
/// it. No rows are written: a frozen World gets its mention Edges after it is built.
const STEP_18_SECRET_EDGES: &str =
    "ALTER TABLE edges ADD COLUMN secret INTEGER NOT NULL DEFAULT 0 CHECK (secret IN (0, 1));
     CREATE TABLE secret_edges (
         secret_id INTEGER NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
         edge_id INTEGER NOT NULL REFERENCES edges(id) ON DELETE CASCADE,
         PRIMARY KEY (secret_id, edge_id)
     );
     CREATE INDEX secret_edges_edge_id ON secret_edges(edge_id);";

/// Schema version 19 (ADR 0034, amendment of 2026-12-30, known-by tickets 01, 04, 05 and 06): who knows an Edge, a secret
/// or a Node and whether they are hiding it, as stored values; one vector per Node; no "read secrets" mark on a chat; and
/// no Secret Label. No rows are written: a frozen World gets its content after it is built, so no Node carries the Label.
const STEP_19_KNOWN_BY: &str = "ALTER TABLE edges ADD COLUMN known_by_scope TEXT NOT NULL DEFAULT 'everyone'
         CHECK (known_by_scope IN ('everyone', 'some', 'nobody'));
     ALTER TABLE edges ADD COLUMN being_hidden INTEGER NOT NULL DEFAULT 0 CHECK (being_hidden IN (0, 1));
     ALTER TABLE secrets ADD COLUMN known_by_scope TEXT NOT NULL DEFAULT 'nobody'
         CHECK (known_by_scope IN ('everyone', 'some', 'nobody'));
     ALTER TABLE secrets ADD COLUMN being_hidden INTEGER NOT NULL DEFAULT 0 CHECK (being_hidden IN (0, 1));
     DROP TABLE node_vectors;
     CREATE TABLE node_vectors (
         node_id INTEGER PRIMARY KEY REFERENCES nodes (id) ON DELETE CASCADE,
         model TEXT NOT NULL,
         content_hash TEXT NOT NULL,
         vector BLOB NOT NULL
     );
     ALTER TABLE conversations DROP COLUMN read_secrets;
     ALTER TABLE nodes ADD COLUMN known_by_scope TEXT NOT NULL DEFAULT 'everyone'
         CHECK (known_by_scope IN ('everyone', 'some', 'nobody'));
     ALTER TABLE nodes ADD COLUMN being_hidden INTEGER NOT NULL DEFAULT 0 CHECK (being_hidden IN (0, 1));
     DELETE FROM labels WHERE name = 'Secret' AND builtin = 1;";

/// The schema versions a frozen World can be built at.
pub const FROZEN_VERSIONS: std::ops::RangeInclusive<u32> = 1..=19;

/// Builds a World file at `version` (1 to 19) in `dir`, named `<stem>.world`, and returns its path.
/// The file is what that version of the app left on disk: no engine call is made, so it does not
/// upgrade on the way. Open it with `open_world` to test the upgrade.
pub fn frozen_world(dir: &Path, stem: &str, version: u32) -> PathBuf {
    assert!(
        FROZEN_VERSIONS.contains(&version),
        "no frozen World at schema version {version}"
    );
    let path = dir.join(format!("{stem}.world"));
    let conn = Connection::open(&path).expect("frozen World should be created");
    conn.execute_batch(STEP_1_BASE).unwrap();
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)", // schema-guard: frozen (version 1)
        params!["1"],
    )
    .unwrap();
    if version >= 2 {
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('name', ?1)",
            params![FROZEN_NAME],
        )
        .unwrap();
    }
    for next in 2..=version {
        apply_step(&conn, next);
        conn.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
            params![next.to_string()],
        )
        .unwrap();
    }
    path
}

fn apply_step(conn: &Connection, to: u32) {
    match to {
        2 => {} // STEP_2_NAME: the name row is written above
        3 => conn.execute_batch(STEP_3_NODES).unwrap(),
        4 => {
            conn.execute_batch(STEP_4_LABELS).unwrap();
            for name in CORE_LABELS_AT_V4 {
                conn.execute(
                    "INSERT INTO labels (name, builtin) VALUES (?1, 1)",
                    params![name],
                )
                .unwrap();
            }
        }
        5 => conn.execute_batch(STEP_5_EDGES).unwrap(),
        6 => conn.execute_batch(STEP_6_FROM_MENTION).unwrap(),
        7 => {
            conn.execute_batch(STEP_7_TIERS).unwrap();
            seed_tiers_v7(conn);
        }
        8 => conn.execute_batch(STEP_8_DISMISSALS).unwrap(),
        9 => seed_default_label_v9(conn),
        10 => conn.execute_batch(STEP_10_VECTORS).unwrap(),
        11 => conn.execute_batch(STEP_11_CONVERSATIONS).unwrap(),
        12 => conn.execute_batch(STEP_12_CONVERSATION_KIND).unwrap(),
        13 => seed_world_rules_v13(conn),
        14 => seed_needs_detail_v14(conn),
        15 => {
            conn.execute_batch(STEP_15_CALENDAR).unwrap();
            seed_date_labels_v15(conn);
        }
        16 => conn.execute_batch(STEP_16_EDGE_AUDIENCES).unwrap(),
        17 => {
            conn.execute_batch(STEP_17_SECRETS).unwrap();
            move_secrets_v17(conn);
            seed_secret_label_v17(conn);
        }
        18 => conn.execute_batch(STEP_18_SECRET_EDGES).unwrap(),
        19 => conn.execute_batch(STEP_19_KNOWN_BY).unwrap(),
        _ => unreachable!("step {to} is checked by frozen_world"),
    }
}

/// Schema version 9 (ticket 03): the built-in default Label, given to every Node that has no Label.
/// No DDL; the rows only. A custom Label of that name is not seeded here (the upgrade test covers it).
fn seed_default_label_v9(conn: &Connection) {
    conn.execute(
        "INSERT INTO labels (name, builtin) VALUES ('Unsorted', 1)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO node_labels (node_id, label_id)
         SELECT nodes.id, labels.id FROM nodes, labels
         WHERE labels.name = 'Unsorted'
           AND NOT EXISTS (SELECT 1 FROM node_labels WHERE node_labels.node_id = nodes.id)",
        [],
    )
    .unwrap();
}

fn seed_tiers_v7(conn: &Connection) {
    for (position, (name, labels)) in DEFAULT_TIERS_AT_V7.iter().enumerate() {
        conn.execute(
            "INSERT INTO tiers (name, position, colour_slot) VALUES (?1, ?2, ?2)",
            params![*name, position as i64],
        )
        .unwrap();
        let tier_id = conn.last_insert_rowid();
        for label in labels.iter() {
            conn.execute(
                "INSERT INTO tier_labels (label_id, tier_id)
                 SELECT id, ?1 FROM labels WHERE name = ?2 COLLATE NOCASE",
                params![tier_id, *label],
            )
            .unwrap();
        }
    }
}

/// Adds a custom Label (not built in) and returns its id. Names are unique without regard to case.
pub fn add_label(path: &Path, name: &str) -> i64 {
    let conn = open(path);
    conn.execute(
        "INSERT INTO labels (name, builtin) VALUES (?1, 0)",
        params![name],
    )
    .unwrap();
    conn.last_insert_rowid()
}

/// Adds a Node with only a title and returns its id. Needs a World at version 3 or later.
pub fn add_node(path: &Path, title: &str) -> i64 {
    let conn = open(path);
    conn.execute("INSERT INTO nodes (title) VALUES (?1)", params![title])
        .unwrap();
    conn.last_insert_rowid()
}

/// Puts a Node under a Label. Needs a World at version 4 or later.
pub fn label_node(path: &Path, node_id: i64, label_id: i64) {
    open(path)
        .execute(
            "INSERT INTO node_labels (node_id, label_id) VALUES (?1, ?2)",
            params![node_id, label_id],
        )
        .unwrap();
}

/// Adds an Edge as the engine stores it (source to target). Needs a World at version 5 or later.
pub fn add_edge(path: &Path, source: i64, target: i64, predicate: &str, containment: bool) -> i64 {
    let conn = open(path);
    conn.execute(
        "INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, ?3, ?4)",
        params![source, target, predicate, containment as i64],
    )
    .unwrap();
    conn.last_insert_rowid()
}

/// Adds a containment Edge in the direction Tab child creation used before ADR 0018: the container is
/// the source and the child is the target. ADR 0018 says existing Edges are not rewritten, so such Edges
/// survive in Worlds from that era and the tier warning flags them.
pub fn add_tab_era_containment(path: &Path, container: i64, child: i64) -> i64 {
    add_edge(path, container, child, "located in", true)
}

/// The id of the Label with this name, read straight from the file (the engine would upgrade it first).
pub fn label_id(path: &Path, name: &str) -> i64 {
    open(path)
        .query_row(
            "SELECT id FROM labels WHERE name = ?1 COLLATE NOCASE",
            params![name],
            |r| r.get(0),
        )
        .unwrap()
}

/// The value stored under a meta key.
pub fn meta(path: &Path, key: &str) -> String {
    open(path)
        .query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
            r.get(0)
        })
        .unwrap()
}

/// True when the file has a table (or virtual table) with this name.
pub fn has_table(path: &Path, name: &str) -> bool {
    let count: i64 = open(path)
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![name],
            |r| r.get(0),
        )
        .unwrap();
    count == 1
}

/// Opens a World file for direct inspection or a raw fixture change. Tests must not write a World this
/// way except to build a fixture the engine cannot make.
pub fn open(path: &Path) -> Connection {
    Connection::open(path).expect("World file should open")
}

/// Points Checkpoints at a temporary folder and returns that folder. Upgrades take a Checkpoint first and
/// need a folder to put it in. The folder is process-wide, so every test in a binary shares it.
pub fn use_temp_checkpoints() -> &'static Path {
    static ROOT: OnceLock<TempDir> = OnceLock::new();
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    let folder = FOLDER.get_or_init(|| {
        ROOT.get_or_init(|| tempfile::tempdir().unwrap())
            .path()
            .join("checkpoints")
    });
    world_engine::set_checkpoint_dir(folder);
    folder
}

/// One stored secret of a Node, with the ids of the Nodes that know it, lowest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSecret {
    pub id: i64,
    pub position: i64,
    pub text: String,
    pub knowers: Vec<i64>,
}

/// Stores a secret on a Node and returns its id. For the states the text-field commands cannot make: a second
/// secret, and knowers. From version 19 on, a secret with knowers is one they are hiding, as the upgrade makes it.
/// Moves the revision on, as a write does, so no cached graph outlives it.
pub fn add_secret(path: &Path, node_id: i64, position: i64, text: &str, knowers: &[i64]) -> i64 {
    let conn = open(path);
    conn.execute(
        "INSERT INTO secrets (node_id, position, text) VALUES (?1, ?2, ?3)",
        params![node_id, position, text],
    )
    .expect("the World stores secrets in rows");
    let id = conn.last_insert_rowid();
    for knower in knowers {
        conn.execute(
            "INSERT INTO secret_knowers (secret_id, node_id) VALUES (?1, ?2)",
            params![id, knower],
        )
        .unwrap();
    }
    let stores_a_scope: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('secrets') WHERE name = 'known_by_scope'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    if stores_a_scope == 1 && !knowers.is_empty() {
        conn.execute(
            "UPDATE secrets SET known_by_scope = 'some', being_hidden = 1 WHERE id = ?1",
            params![id],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('revision', '1')
         ON CONFLICT(key) DO UPDATE SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)",
        [],
    )
    .unwrap();
    id
}

/// The secrets a Node holds, as the card sends them back: each with its id, text and knowers. Saving this list
/// unchanged keeps every secret, and a secret left out of it is deleted.
pub fn as_list(path: &Path, node_id: i64) -> Vec<SecretContent> {
    stored_secrets(path, node_id)
        .into_iter()
        .map(|s| SecretContent {
            id: Some(s.id),
            text: s.text,
            knower_ids: s.knowers,
        })
        .collect()
}

/// The secrets stored on a Node, in the DM's order.
pub fn stored_secrets(path: &Path, node_id: i64) -> Vec<StoredSecret> {
    let conn = open(path);
    let mut secrets: Vec<StoredSecret> = conn
        .prepare("SELECT id, position, text FROM secrets WHERE node_id = ?1 ORDER BY position, id")
        .expect("the World stores secrets in rows")
        .query_map(params![node_id], |r| {
            Ok(StoredSecret {
                id: r.get(0)?,
                position: r.get(1)?,
                text: r.get(2)?,
                knowers: Vec::new(),
            })
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    for secret in &mut secrets {
        secret.knowers = conn
            .prepare("SELECT node_id FROM secret_knowers WHERE secret_id = ?1 ORDER BY node_id")
            .unwrap()
            .query_map(params![secret.id], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
    }
    secrets
}

/// Who knows a Node as version 19 stores it: its scope, whether it is being hidden, and its knowers, lowest id first.
pub fn stored_node_known_by(path: &Path, node_id: i64) -> (String, i64, Vec<i64>) {
    let (scope, hidden) = open(path)
        .query_row(
            "SELECT known_by_scope, being_hidden FROM nodes WHERE id = ?1",
            params![node_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("the World stores who knows a Node");
    (scope, hidden, stored_node_knowers(path, node_id))
}

/// The ids stored as knowing a Node, lowest first.
pub fn stored_node_knowers(path: &Path, node_id: i64) -> Vec<i64> {
    open(path)
        .prepare("SELECT knower_id FROM node_knowers WHERE node_id = ?1 ORDER BY knower_id")
        .expect("the World stores the knowers of a Node")
        .query_map(params![node_id], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

/// Every row a query returns, each as one line of text, sorted.
pub fn rows(conn: &Connection, sql: &str) -> Vec<String> {
    let mut stmt = conn.prepare(sql).unwrap();
    let columns = stmt.column_count();
    let mut rows: Vec<String> = stmt
        .query_map([], |row| {
            let cells: Vec<String> = (0..columns)
                .map(|i| format!("{:?}", row.get::<_, rusqlite::types::Value>(i).unwrap()))
                .collect();
            Ok(cells.join("|"))
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    rows.sort();
    rows
}

/// Every row of every table that holds World content, whatever tables the World has. Left out: the meta table, the
/// full-text index, and what undo does not cover (vectors, conversations, hop buttons).
pub fn content(path: &Path) -> Vec<(String, Vec<String>)> {
    let conn = open(path);
    let tables: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table'
               AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'node_fts%'
               AND name NOT IN ('meta', 'node_vectors', 'conversations', 'hop_buttons')
             ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    tables
        .into_iter()
        .map(|table| {
            let rows = rows(&conn, &format!("SELECT * FROM {table}"));
            (table, rows)
        })
        .collect()
}

/// Fails when the file is damaged, a row points at a row that is gone, or the full-text index is out of step.
pub fn assert_sound(path: &Path) {
    let conn = open(path);
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    assert!(
        rows(&conn, "PRAGMA foreign_key_check").is_empty(),
        "a row points at a row that is gone"
    );
    conn.execute(
        "INSERT INTO node_fts (node_fts, rank) VALUES ('integrity-check', 1)",
        [],
    )
    .expect("the full-text index matches the Nodes");
}

/// Every table and its columns, in name order, read from the file's own schema.
pub fn columns(path: &Path) -> Vec<String> {
    let conn = open(path);
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap();
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let mut out = Vec::new();
    for table in tables {
        let mut info = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .unwrap();
        let rows = info
            .query_map([], |r| {
                let column: String = r.get(1)?;
                let kind: String = r.get(2)?;
                let not_null: i64 = r.get(3)?;
                Ok(format!("{table}.{column} {kind} not_null={not_null}"))
            })
            .unwrap();
        for row in rows {
            out.push(row.unwrap());
        }
    }
    out
}
