//! The sample World behind the golden fixtures in `tests/golden/*.json` (shell-dto-removal ticket 01).
//!
//! Both the engine's tests and the Tauri shell's tests include this file with `#[path]`, so the World
//! and the JSON they are compared with cannot drift apart. It uses only the engine's public functions,
//! and a new World numbers its rows from 1, so every run gives the same ids, titles and order.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use world_engine::{
    CardContent, Certainty, KnownByContent, KnownByScope, Label, SecretEntry, TextField, TimeState,
};

/// The World's name, as stored.
pub const NAME: &str = "Golden World";

/// Builds the sample World in `dir` and returns its path. Panics on any failure: this is test setup.
///
/// Ids in the World, in creation order: Kessel 1, Vell 2, Hollow Keep 3, Vell Gate 4, Ilse Varr 5,
/// Session 1 6, Nowhere Stub 7. Kessel carries the custom Label "Ruin", which is in use, so deleting it
/// is refused with that Node's id.
pub fn build(dir: &Path) -> PathBuf {
    let path = dir.join("golden.world");
    world_engine::create_world(&path, NAME).expect("create the sample World");

    let ruin = world_engine::create_label(&path, "Ruin")
        .expect("create a custom Label")
        .id;
    let country = label_id(&path, "Country");
    let city = label_id(&path, "City");
    let person = label_id(&path, "Person");
    let dungeon = label_id(&path, "Dungeon/POI");
    let session_log = label_id(&path, "Session Log");

    let kessel = node(&path, "Kessel", &[country, ruin]);
    set_content(
        &path,
        kessel,
        "A river kingdom of salt and grain.",
        &["Old border", "Salt trade"],
        "The king is ill.",
    );
    let vell = node(&path, "Vell", &[city]);
    let hollow = node(&path, "Hollow Keep", &[dungeon]);
    set_content(&path, hollow, "A ruined keep above the harbour.", &[], "");
    let gate = node(&path, "Vell Gate", &[city]);
    set_content(
        &path,
        gate,
        "The old gate of the port.",
        &[
            "Iron bars",
            "Toll post",
            "Night watch",
            "Sea wall",
            "Lantern",
            "Bell tower",
        ],
        "",
    );
    let ilse = node(&path, "Ilse Varr", &[person]);
    set_content(&path, ilse, "A courier between the two courts.", &[], "");
    let session = node(&path, "Session 1", &[session_log]);
    set_content(&path, session, "", &["Ilse Varr met the king"], "");
    world_engine::create_node(&path, "Nowhere Stub").expect("create a stub Node");

    // Vell's hook mentions Kessel, so Vell has a mention Edge to it.
    world_engine::set_node_text(
        &path,
        vell,
        TextField::Hook,
        &format!("A port city. Its king sits in @[Kessel](node:{kessel})."),
        None,
    )
    .expect("write Vell's hook");
    // The session's first bullet mentions Hollow Keep.
    world_engine::set_node_text(
        &path,
        session,
        TextField::Trait(0),
        &format!("Ilse Varr met the king at @[Hollow Keep](node:{hollow})."),
        None,
    )
    .expect("write the session bullet");

    // Containment runs child to container (ADR 0018). Vell Gate, a City, sits in Hollow Keep, a
    // Dungeon, which is a lower band: the mismatch the tree flags.
    edge(&path, vell, kessel, "within", true);
    edge(&path, hollow, vell, "within", true);
    edge(&path, gate, hollow, "within", true);
    edge(&path, ilse, vell, "lives in", true);

    // Non-structural Edges: one of each Time State and Certainty.
    edge(&path, kessel, vell, "trades with", false); // current, canon
    let serves = edge(&path, ilse, kessel, "serves", false);
    world_engine::set_edge_time_state(&path, serves, TimeState::Past).expect("make past");
    let spy = edge(&path, ilse, kessel, "is rumoured to be a spy", false);
    world_engine::set_edge_certainty(&path, spy, Certainty::Rumor).expect("make rumour");
    let fled = edge(&path, ilse, vell, "once fled", false);
    world_engine::set_edge_time_state(&path, fled, TimeState::Past).expect("make past");
    world_engine::set_edge_certainty(&path, fled, Certainty::Rumor).expect("make rumour");

    path
}

/// The id of a built-in Label by name. Panics when the World has no such Label.
pub fn label_id(path: &Path, name: &str) -> i64 {
    world_engine::list_labels(path)
        .expect("list Labels")
        .into_iter()
        .find(|l: &Label| l.name == name)
        .unwrap_or_else(|| panic!("the sample World has no Label {name}"))
        .id
}

/// A Node with the given title and Labels.
pub fn node(path: &Path, title: &str, labels: &[i64]) -> i64 {
    let id = world_engine::create_node(path, title)
        .expect("create a Node")
        .id;
    world_engine::set_node_labels(path, id, labels)
        .expect("set Labels")
        .id
}

/// Saves a Node's editable fields, keeping its title.
pub fn set_content(path: &Path, id: i64, hook: &str, traits: &[&str], secrets: &str) {
    let title = world_engine::get_node(path, id).expect("read a Node").title;
    let content = CardContent {
        title,
        hook: hook.to_string(),
        traits: traits.iter().map(|t| t.to_string()).collect(),
        // A Node is new when the fixture is built, so it has no secrets to keep: blank text means none.
        secrets: if secrets.trim().is_empty() {
            Vec::new()
        } else {
            vec![SecretEntry {
                id: None,
                text: secrets.to_string(),
                known_by: KnownByContent {
                    scope: KnownByScope::Nobody,
                    being_hidden: false,
                    knower_ids: vec![],
                },
            }]
        },
    };
    world_engine::save_card(path, id, content, None).expect("save a Node");
}

/// Adds a containment or other Edge from `source` to `target` and returns its id.
pub fn edge(path: &Path, source: i64, target: i64, predicate: &str, containment: bool) -> i64 {
    world_engine::create_edge(path, source, target, predicate, containment)
        .expect("create an Edge")
        .id
}

/// The JSON with every mention of the World's folder replaced by `<WORLD_DIR>`, so a fixture that holds
/// a path is the same on every machine. Both slash styles are replaced.
pub fn scrub(value: Value, dir: &Path) -> Value {
    let plain = dir.to_string_lossy().into_owned();
    let forward = plain.replace('\\', "/");
    scrub_value(value, &[plain, forward])
}

fn scrub_value(value: Value, folders: &[String]) -> Value {
    match value {
        Value::String(s) => {
            let mut s = s;
            for folder in folders {
                s = s.replace(folder.as_str(), "<WORLD_DIR>");
            }
            Value::String(s)
        }
        Value::Array(items) => {
            Value::Array(items.into_iter().map(|v| scrub_value(v, folders)).collect())
        }
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, scrub_value(v, folders)))
                .collect(),
        ),
        other => other,
    }
}

/// Compares `actual` with the fixture `<fixtures>/<name>.json`. With `GOLDEN_CAPTURE` set in the
/// environment, writes the fixture instead (used once, when a shape is first captured).
pub fn assert_golden(fixtures: &Path, name: &str, actual: Value, dir: &Path) {
    let actual = scrub(actual, dir);
    let file = fixtures.join(format!("{name}.json"));
    let pretty = serde_json::to_string_pretty(&actual).expect("serialise the actual JSON") + "\n";
    if std::env::var_os("GOLDEN_CAPTURE").is_some() {
        fs::write(&file, &pretty).expect("write the golden fixture");
        return;
    }
    let text = fs::read_to_string(&file).unwrap_or_else(|_| {
        panic!(
            "missing golden fixture {}; capture it with GOLDEN_CAPTURE=1",
            file.display()
        )
    });
    let expected: Value = serde_json::from_str(&text).expect("parse the golden fixture");
    assert!(
        actual == expected,
        "golden fixture {name} changed, which changes the UI contract.\nexpected:\n{text}\nactual:\n{pretty}"
    );
}
