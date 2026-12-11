//! The diagnostic switches, kept in the app's settings file (settings.json in the data folder).
//! Other keys in that file belong to other features and are kept as they are.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticSettings {
    /// Write Debug lines too.
    #[serde(default)]
    pub debug_logging: bool,
    /// Write AI prompts and replies whole. Off by default: they may contain the World's secrets.
    #[serde(default)]
    pub verbose_ai_logging: bool,
}

fn read_object(path: &Path) -> Map<String, Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| match v {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default()
}

/// The switches; both off when the file is missing or unreadable.
pub fn load_settings(path: &Path) -> DiagnosticSettings {
    serde_json::from_value(Value::Object(read_object(path))).unwrap_or_default()
}

/// Saves the switches, keeping the file's other keys.
pub fn save_settings(path: &Path, settings: &DiagnosticSettings) -> io::Result<()> {
    let mut map = read_object(path);
    map.insert("debug_logging".into(), Value::Bool(settings.debug_logging));
    map.insert(
        "verbose_ai_logging".into(),
        Value::Bool(settings.verbose_ai_logging),
    );
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(
        path,
        serde_json::to_string_pretty(&Value::Object(map))? + "\n",
    )
}

/// The whole settings file as it is, for the diagnostic bundle.
pub fn settings_snapshot(path: &Path) -> Value {
    Value::Object(read_object(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_keeps_other_keys_and_loading_reads_the_switches() {
        let dir = std::env::temp_dir().join(format!("diag-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, r#"{"gpu":"RTX"}"#).unwrap();
        assert_eq!(load_settings(&path), DiagnosticSettings::default());
        let on = DiagnosticSettings {
            debug_logging: true,
            verbose_ai_logging: false,
        };
        save_settings(&path, &on).unwrap();
        assert_eq!(load_settings(&path), on);
        assert_eq!(settings_snapshot(&path)["gpu"], "RTX");
        let _ = fs::remove_dir_all(&dir);
    }
}
