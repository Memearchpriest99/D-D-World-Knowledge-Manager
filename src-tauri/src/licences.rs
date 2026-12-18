//! The licence screen (ticket 32, ADR 0013 condition 4): what the app ships, under which licence, and each notice text.
//! The installer's own notices (the app's licence, the font licences) are read from the app's resource folder, which
//! `tauri.conf.json` fills from `licences/` and `LICENSE`. The engines' and models' notices come from the model folder
//! through the model-delivery crate. The DM's end-user terms are one text file in the app data folder. Reads only.

use std::path::{Path, PathBuf};

use model_delivery::{
    licence_components, read_notice, LicenceComponent, LicenceNotice, NoticeOrigin, NoticeStatus,
};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::ai::TIER_FILE;
use crate::delivery::DeliveryShell;

/// The file the DM writes the end-user terms into, in the app data folder. The screen shows it when it is present.
pub const TERMS_FILE: &str = "end-user-terms.txt";

/// One notice the installer ships. `key` is what the screen passes back to read it, so a read never names a path.
struct AppNotice {
    key: &'static str,
    /// Relative to the resource folder.
    file: &'static str,
    licence: &'static str,
    source: Option<&'static str>,
}

/// One component the installer ships, with its notices.
struct AppComponent {
    name: &'static str,
    licences: &'static [&'static str],
    source: &'static str,
    notices: &'static [AppNotice],
}

/// The installer's own components. Each file here is listed in `tauri.conf.json`'s resources, so the installer carries it
/// (tickets 12 and 32).
const APP_COMPONENTS: &[AppComponent] = &[
    AppComponent {
        name: "DM World Knowledge Graph (this app)",
        licences: &["Apache-2.0"],
        source: "The app's own code, under its LICENSE file",
        notices: &[AppNotice {
            key: "app-licence",
            file: "LICENSE",
            licence: "Apache-2.0",
            source: None,
        }],
    },
    AppComponent {
        name: "Fonts: Nodesto Caps Condensed (titles), Alegreya (body text)",
        licences: &["CC BY-SA 4.0", "SIL OFL 1.1"],
        source: "Nodesto Caps Condensed by Solbera; Alegreya by The Alegreya Project Authors",
        notices: &[
            AppNotice {
                key: "third-party-notices",
                file: "licences/THIRD-PARTY-NOTICES.txt",
                licence: "CC BY-SA 4.0, SIL OFL 1.1",
                source: None,
            },
            AppNotice {
                key: "cc-by-sa-4.0",
                file: "licences/CC-BY-SA-4.0-legalcode.txt",
                licence: "CC BY-SA 4.0",
                source: Some("https://creativecommons.org/licenses/by-sa/4.0/legalcode.txt"),
            },
            AppNotice {
                key: "ofl-1.1",
                file: "licences/OFL-1.1.txt",
                licence: "SIL OFL 1.1",
                source: Some("http://scripts.sil.org/OFL"),
            },
        ],
    },
];

/// The screen's data: where the folders are, and every component with its notices.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceScreen {
    /// The model folder, where the engines' and models' notice texts are.
    pub model_folder: String,
    /// The app's resource folder, where the installer's notice texts are.
    pub app_folder: String,
    pub components: Vec<LicenceComponent>,
}

/// The end-user terms the DM wrote, or none yet.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndUserTerms {
    /// Where the file is, or goes: the app data folder's `end-user-terms.txt`.
    pub path: String,
    /// The file's text when it is present and not blank.
    pub text: Option<String>,
}

/// The app's resource folder. Installed, the resource folder is the executable's folder, which holds `licences/` and
/// `LICENSE`. In a `target/` build Tauri's build step copies the same resources there, so a dev build reads the same files.
fn app_folder(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .resource_dir()
        .map_err(|e| format!("The app's resource folder cannot be found: {e}"))
}

fn app_notice_status(dir: &Path, notice: &AppNotice) -> NoticeStatus {
    if dir.join(notice.file).is_file() {
        NoticeStatus::Present
    } else {
        NoticeStatus::Missing
    }
}

fn app_components(dir: &Path) -> Vec<LicenceComponent> {
    APP_COMPONENTS
        .iter()
        .map(|component| LicenceComponent {
            name: component.name.to_string(),
            licences: component.licences.iter().map(|l| l.to_string()).collect(),
            source: Some(component.source.to_string()),
            notices: component
                .notices
                .iter()
                .map(|notice| LicenceNotice {
                    origin: NoticeOrigin::App,
                    path: notice.key.to_string(),
                    name: notice
                        .file
                        .rsplit('/')
                        .next()
                        .unwrap_or(notice.file)
                        .to_string(),
                    licence: notice.licence.to_string(),
                    source: notice.source.map(str::to_string),
                    provenance: None,
                    status: app_notice_status(dir, notice),
                })
                .collect(),
        })
        .collect()
}

/// Every component the app ships, with its notices and whether each text is on disk. Works with no model installed: the
/// installer's components are always listed, and a model's notices show as missing until the model is downloaded.
#[tauri::command]
pub fn licence_screen(app: AppHandle) -> Result<LicenceScreen, String> {
    let dir = app_folder(&app)?;
    let shell = app.state::<DeliveryShell>();
    let (manifest, folder, cache) = shell.licence_facts();
    let mut components = app_components(&dir);
    if let (Some(manifest), Ok(tiers)) = (manifest, world_engine::parse_model_tiers(TIER_FILE)) {
        components.extend(licence_components(manifest, &tiers, folder, cache));
    }
    Ok(LicenceScreen {
        model_folder: folder.root().display().to_string(),
        app_folder: dir.display().to_string(),
        components,
    })
}

/// The text of one notice, read only from a key the installer lists or a notice the manifest lists in the model folder.
#[tauri::command]
pub fn licence_text(app: AppHandle, source: String, path: String) -> Result<String, String> {
    match source.as_str() {
        "app" => {
            let notice = APP_COMPONENTS
                .iter()
                .flat_map(|c| c.notices.iter())
                .find(|n| n.key == path)
                .ok_or_else(|| format!("{path} is not a licence text the app ships"))?;
            let dir = app_folder(&app)?;
            let bytes = std::fs::read(dir.join(notice.file)).map_err(|_| {
                format!(
                    "The licence text {} is missing from the app's installation.",
                    notice.file
                )
            })?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        }
        "folder" => {
            let shell = app.state::<DeliveryShell>();
            let (manifest, folder, cache) = shell.licence_facts();
            let manifest = manifest.ok_or("The asset manifest is not valid in this build.")?;
            read_notice(manifest, folder, cache, &path).map_err(|e| e.to_string())
        }
        other => Err(format!("{other} is not a licence source")),
    }
}

/// The DM's end-user terms: the text of `end-user-terms.txt` in the app data folder when it is present and not blank.
#[tauri::command]
pub fn end_user_terms(app: AppHandle) -> Result<EndUserTerms, String> {
    let path = crate::data_dir(&app)?.join(TERMS_FILE);
    let text = std::fs::read(&path)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .filter(|text| !text.trim().is_empty());
    Ok(EndUserTerms {
        path: path.display().to_string(),
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_installer_notice_key_is_unique_so_a_read_names_one_file() {
        let keys: Vec<&str> = APP_COMPONENTS
            .iter()
            .flat_map(|c| c.notices.iter().map(|n| n.key))
            .collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len());
        assert_eq!(keys.len(), 4);
    }

    #[test]
    fn an_installer_notice_missing_from_the_resource_folder_shows_as_missing() {
        let dir = std::env::temp_dir().join("p32-licence-none");
        let notice = &APP_COMPONENTS[0].notices[0];
        assert_eq!(app_notice_status(&dir, notice), NoticeStatus::Missing);
    }
}
