//! The licence screen's facts (ADR 0013 condition 4): every engine and model in the manifest with its licence names,
//! its source and its notice texts, and whether each notice is on disk with its pinned checksum. Reads the manifest
//! and the model folder only; the installer's own notices are added by the shell, which owns the install folder.

use std::fmt;
use std::path::Path;

use inference::{file_sha256, ModelFolder};
use serde::Serialize;
use world_engine::ModelTiers;

use crate::manifest::{AssetFile, AssetManifest};
use crate::plan::installed;

/// Where a notice text lives: beside the installed model files, or in the installer's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NoticeOrigin {
    App,
    Folder,
}

/// A notice text on disk. Present means the file is there with its pinned size and checksum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NoticeStatus {
    Present,
    Missing,
    Damaged,
}

/// One licence or notice text as the screen lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceNotice {
    pub origin: NoticeOrigin,
    /// The path the text is read by: relative to the model folder, or the installer's key for an app text.
    pub path: String,
    /// The file's name, as the screen shows it.
    pub name: String,
    pub licence: String,
    /// Where the text was copied from (ADR 0013), when the manifest records it.
    pub source: Option<String>,
    /// How the text was obtained when its publisher ships none (ADR 0013), when recorded.
    pub provenance: Option<String>,
    pub status: NoticeStatus,
}

/// One thing the app ships: an engine, a model, or the installer's own parts, with the licence names of its files and
/// its notice texts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceComponent {
    pub name: String,
    /// The distinct licences of its files, in the order the manifest lists them.
    pub licences: Vec<String>,
    /// Where the component comes from, when the tier file records it.
    pub source: Option<String>,
    pub notices: Vec<LicenceNotice>,
}

/// Why a notice text cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LicenceError {
    /// The path is not a licence or notice text in the manifest.
    NotANotice(String),
    /// The text is not in the model folder with its pinned checksum.
    NotPresent(String, NoticeStatus),
}

impl fmt::Display for LicenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LicenceError::NotANotice(path) => write!(f, "{path} is not a licence text the app ships"),
            LicenceError::NotPresent(path, NoticeStatus::Missing) => {
                write!(f, "The licence text {path} is missing from the model folder.")
            }
            LicenceError::NotPresent(path, _) => write!(
                f,
                "The licence text {path} in the model folder does not match the copy the release pins."
            ),
        }
    }
}

impl std::error::Error for LicenceError {}

/// What a file belongs to: a model (by its tier id), an engine (by its backend), or neither (by its path).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Owner {
    Model(String),
    Engine(String),
    Other(String),
}

fn owner_of(file: &AssetFile) -> Owner {
    match (&file.model, &file.backend) {
        (Some(id), _) => Owner::Model(id.clone()),
        (None, Some(backend)) => Owner::Engine(backend.clone()),
        (None, None) => Owner::Other(file.path.clone()),
    }
}

/// Engines first, in the tier file's backend order, then models in its model order, then anything else.
fn rank(owner: &Owner, tiers: &ModelTiers) -> (u8, usize) {
    match owner {
        Owner::Engine(id) => (
            0,
            tiers
                .backends
                .iter()
                .position(|b| &b.id == id)
                .unwrap_or(usize::MAX),
        ),
        Owner::Model(id) => (
            1,
            tiers
                .models
                .iter()
                .position(|m| &m.id == id)
                .unwrap_or(usize::MAX),
        ),
        Owner::Other(_) => (2, 0),
    }
}

fn name_of(owner: &Owner, tiers: &ModelTiers) -> String {
    match owner {
        Owner::Engine(id) => match tiers.backend(id) {
            Some(spec) => format!("llama.cpp engine ({})", spec.label),
            None => format!("llama.cpp engine ({id})"),
        },
        Owner::Model(id) => match tiers.models.iter().find(|m| &m.id == id) {
            Some(m) => format!("{} {} ({})", m.family, m.parameters, m.quantisation),
            None => id.clone(),
        },
        Owner::Other(path) => path.clone(),
    }
}

fn source_of(owner: &Owner, tiers: &ModelTiers) -> Option<String> {
    match owner {
        Owner::Engine(id) => {
            let measured = &tiers.backend(id)?.measured_with;
            let build = measured.get("llamaCpp")?.as_str()?;
            let commit = measured.get("commit").and_then(|c| c.as_str());
            Some(match commit {
                Some(commit) => format!("llama.cpp {build} (commit {commit})"),
                None => format!("llama.cpp {build}"),
            })
        }
        Owner::Model(id) => tiers
            .models
            .iter()
            .find(|m| &m.id == id)
            .map(|m| m.source.clone()),
        Owner::Other(_) => None,
    }
}

/// Present when the file is in the folder with its pinned size and checksum, damaged when it is there but differs, and
/// missing when it is not there.
pub fn notice_status(
    file: &AssetFile,
    folder: &ModelFolder,
    checksum_cache: &Path,
) -> NoticeStatus {
    if installed(file, folder, checksum_cache) {
        NoticeStatus::Present
    } else if folder.root().join(&file.path).is_file() {
        NoticeStatus::Damaged
    } else {
        NoticeStatus::Missing
    }
}

/// The status of a notice text the installer ships, against the checksum built into the app (ticket 34). It is checked
/// the way a model's notice is: present with its checksum, damaged when it is there but differs, missing when it is not.
pub fn bundled_notice_status(path: &Path, sha256: &str, checksum_cache: &Path) -> NoticeStatus {
    if !path.is_file() {
        return NoticeStatus::Missing;
    }
    match file_sha256(path, checksum_cache) {
        Ok(actual) if actual.eq_ignore_ascii_case(sha256) => NoticeStatus::Present,
        _ => NoticeStatus::Damaged,
    }
}

/// The components the manifest ships, with the notice texts each one carries and whether each text is on disk. An
/// empty model folder gives every notice as missing, so the screen works before any model is downloaded.
pub fn licence_components(
    manifest: &AssetManifest,
    tiers: &ModelTiers,
    folder: &ModelFolder,
    checksum_cache: &Path,
) -> Vec<LicenceComponent> {
    // Group the files by owner, in the manifest's order of first appearance.
    let mut groups: Vec<(Owner, Vec<&AssetFile>)> = Vec::new();
    for file in &manifest.files {
        let owner = owner_of(file);
        match groups.iter_mut().find(|(o, _)| *o == owner) {
            Some((_, files)) => files.push(file),
            None => groups.push((owner, vec![file])),
        }
    }
    // A stable sort keeps the manifest order within each rank.
    groups.sort_by_key(|(owner, _)| rank(owner, tiers));

    groups
        .into_iter()
        .map(|(owner, files)| {
            let mut licences: Vec<String> = Vec::new();
            for file in &files {
                if !licences.contains(&file.licence) {
                    licences.push(file.licence.clone());
                }
            }
            let notices = files
                .iter()
                .filter(|f| f.is_notice())
                .map(|file| LicenceNotice {
                    origin: NoticeOrigin::Folder,
                    path: file.path.clone(),
                    name: file
                        .path
                        .rsplit('/')
                        .next()
                        .unwrap_or(&file.path)
                        .to_string(),
                    licence: file.licence.clone(),
                    source: file.source.clone(),
                    provenance: file.provenance.clone(),
                    status: notice_status(file, folder, checksum_cache),
                })
                .collect();
            LicenceComponent {
                name: name_of(&owner, tiers),
                licences,
                source: source_of(&owner, tiers),
                notices,
            }
        })
        .collect()
}

/// The text of one notice in the model folder, read only when the manifest lists it as a notice and it is present
/// with its pinned checksum. Any other path is refused, so the screen cannot read arbitrary files.
pub fn read_notice(
    manifest: &AssetManifest,
    folder: &ModelFolder,
    checksum_cache: &Path,
    path: &str,
) -> Result<String, LicenceError> {
    let file = manifest
        .files
        .iter()
        .find(|f| f.path == path && f.is_notice())
        .ok_or_else(|| LicenceError::NotANotice(path.to_string()))?;
    match notice_status(file, folder, checksum_cache) {
        NoticeStatus::Present => {
            let bytes = std::fs::read(folder.root().join(&file.path))
                .map_err(|_| LicenceError::NotPresent(path.to_string(), NoticeStatus::Missing))?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        }
        status => Err(LicenceError::NotPresent(path.to_string(), status)),
    }
}
