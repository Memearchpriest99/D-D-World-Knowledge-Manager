//! Model delivery (ADR 0011). The app fetches only the chosen tier's model files (and the inference engine,
//! when it is not installed) from the project's pinned release assets: files are split into parts under
//! GitHub Releases' 2 GiB limit, every part and every whole file is checked against a pinned sha256, and a
//! download that stops continues where it stopped.
//!
//! The asset manifest (`data/ai/model-assets.json`) is built into the app, so checksums are pinned. Its
//! `baseUrl` (or a part's own `url`) says where the parts are hosted; `DM_WORLD_MODEL_BASE_URL` overrides
//! it. Files land in the same `ModelFolder` the sidecar reads, so the installer only adds "download if
//! missing" to the resolver development builds use.

mod download;
mod licences;
mod manifest;
mod plan;

pub use download::{DeliveryError, Downloader, Progress};
pub use licences::{
    bundled_notice_status, licence_components, read_notice, LicenceComponent, LicenceError,
    LicenceNotice, NoticeOrigin, NoticeStatus,
};
pub use manifest::{
    parse_asset_manifest, validate_asset_manifest, AssetFile, AssetManifest, ManifestError, Part,
    MAX_PART_BYTES,
};
pub use plan::{components, plan_delivery, Component, DeliveryPlan};

/// Overrides the manifest's `baseUrl` when set and not empty.
pub const BASE_URL_ENV: &str = "DM_WORLD_MODEL_BASE_URL";
