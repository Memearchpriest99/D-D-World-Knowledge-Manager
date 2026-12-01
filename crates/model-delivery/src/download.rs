//! Fetching a plan's files: each part with resume, each part and whole file checked against its pinned
//! sha256, a damaged file deleted and fetched again once. Every step is logged (origin `engine`), so a
//! failed download can be read from a diagnostic bundle.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use diagnostics::{log, Level, Origin};
use inference::{file_sha256, Cancel, ModelFolder};
use reqwest::blocking::{Client, Response};
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::StatusCode;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::manifest::{AssetFile, Part};
use crate::plan::DeliveryPlan;

/// The folder under the model folder that holds parts while they download.
const STAGING: &str = "downloads";
const CHUNK: usize = 256 * 1024;

/// How far a delivery has got, over all its files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done_bytes: u64,
    pub total_bytes: u64,
    /// The file being fetched (its path in the model folder).
    pub file: String,
}

/// Why a delivery stopped. Parts already fetched are kept, so the next try continues where this one stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryError {
    /// No download address is configured.
    NotConfigured,
    /// The server could not be reached, or the connection kept dropping.
    Network {
        url: String,
        detail: String,
    },
    /// The server refused a part.
    Http {
        url: String,
        status: u16,
    },
    /// A file arrived damaged twice; it was deleted.
    ChecksumMismatch {
        file: String,
    },
    /// A file could not be written.
    Io {
        detail: String,
    },
    Cancelled,
}

impl DeliveryError {
    /// A code word for the log.
    pub fn kind(&self) -> &'static str {
        match self {
            DeliveryError::NotConfigured => "NotConfigured",
            DeliveryError::Network { .. } => "Network",
            DeliveryError::Http { .. } => "Http",
            DeliveryError::ChecksumMismatch { .. } => "ChecksumMismatch",
            DeliveryError::Io { .. } => "Io",
            DeliveryError::Cancelled => "Cancelled",
        }
    }
}

const CONTINUES: &str = "Press Download again to continue where it stopped.";

impl std::fmt::Display for DeliveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeliveryError::NotConfigured => {
                write!(f, "Model downloads are not set up in this build.")
            }
            DeliveryError::Network { url, .. } => write!(
                f,
                "The download stopped: {} could not be reached. Check the internet connection. {CONTINUES}",
                host(url)
            ),
            DeliveryError::Http { url, status } => write!(
                f,
                "The download server answered {status} for {}. Try again later; if it keeps happening, export a diagnostic bundle.",
                url.rsplit('/').next().unwrap_or(url)
            ),
            DeliveryError::ChecksumMismatch { file } => write!(
                f,
                "{} arrived damaged twice, so it was deleted. Press Download to try again.",
                file.rsplit('/').next().unwrap_or(file)
            ),
            DeliveryError::Io { detail } => write!(
                f,
                "The model could not be saved ({detail}). Check that the disk has free space. {CONTINUES}"
            ),
            DeliveryError::Cancelled => write!(f, "Download cancelled. {CONTINUES}"),
        }
    }
}

impl std::error::Error for DeliveryError {}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split('/').next().unwrap_or(rest)
}

fn io_error(e: io::Error) -> DeliveryError {
    DeliveryError::Io {
        detail: format!("{:?}", e.kind()),
    }
}

fn delivery_log(level: Level, event: &str, fields: Value) {
    log(level, Origin::Engine, event, fields);
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// Downloads into a model folder.
pub struct Downloader {
    base_url: String,
    folder: ModelFolder,
    checksum_cache: PathBuf,
    retry_wait: Duration,
    attempts: u32,
}

/// Bytes done over the whole plan, reported as they change.
struct Tracker<'a> {
    done: u64,
    total: u64,
    file: String,
    on_progress: &'a mut dyn FnMut(&Progress),
}

impl Tracker<'_> {
    fn report(&mut self) {
        (self.on_progress)(&Progress {
            done_bytes: self.done.min(self.total),
            total_bytes: self.total,
            file: self.file.clone(),
        });
    }
    fn add(&mut self, n: u64) {
        self.done += n;
        self.report();
    }
    fn sub(&mut self, n: u64) {
        self.done = self.done.saturating_sub(n);
    }
}

impl Downloader {
    /// `base_url` is where parts without their own URL are hosted; `checksum_cache` is the sidecar's.
    pub fn new(
        base_url: impl Into<String>,
        folder: ModelFolder,
        checksum_cache: PathBuf,
    ) -> Downloader {
        Downloader {
            base_url: base_url.into(),
            folder,
            checksum_cache,
            retry_wait: Duration::from_secs(3),
            attempts: 5,
        }
    }

    /// The wait before retrying a dropped connection (tests shorten it).
    pub fn retry_wait(mut self, wait: Duration) -> Downloader {
        self.retry_wait = wait;
        self
    }

    /// Tries per part before a connection that delivers nothing counts as failed.
    pub fn attempts(mut self, attempts: u32) -> Downloader {
        self.attempts = attempts.max(1);
        self
    }

    fn url(&self, part: &Part) -> Option<String> {
        if let Some(url) = part.url.as_deref().filter(|u| !u.is_empty()) {
            return Some(url.to_string());
        }
        let base = self.base_url.trim().trim_end_matches('/');
        (!base.is_empty()).then(|| format!("{base}/{}", part.name))
    }

    fn staging_path(&self, part: &Part) -> PathBuf {
        self.folder.root().join(STAGING).join(&part.name)
    }

    /// Fetches every file in `plan`, reporting progress as bytes arrive. Blocks; run it off the UI thread
    /// and outside an async runtime.
    pub fn fetch(
        &self,
        plan: &DeliveryPlan,
        on_progress: &mut dyn FnMut(&Progress),
        cancel: &Cancel,
    ) -> Result<(), DeliveryError> {
        let started = Instant::now();
        delivery_log(
            Level::Info,
            "model_download_start",
            json!({
                "tier": plan.tier_id,
                "device": plan.device,
                "files": plan.files.iter().map(|f| json!({ "path": f.path, "size_bytes": f.size_bytes, "parts": f.parts.len() })).collect::<Vec<_>>(),
                "total_bytes": plan.total_bytes,
                "folder": self.folder.root(),
            }),
        );
        let result = self.fetch_all(plan, on_progress, cancel);
        match &result {
            Ok(()) => delivery_log(
                Level::Info,
                "model_download_done",
                json!({ "tier": plan.tier_id, "total_bytes": plan.total_bytes, "ms": millis(started.elapsed()) }),
            ),
            Err(error) => delivery_log(
                if *error == DeliveryError::Cancelled {
                    Level::Info
                } else {
                    Level::Error
                },
                "model_download_failed",
                json!({
                    "tier": plan.tier_id,
                    "error": error.kind(),
                    "detail": format!("{error:?}"),
                    "ms": millis(started.elapsed()),
                }),
            ),
        }
        result
    }

    fn fetch_all(
        &self,
        plan: &DeliveryPlan,
        on_progress: &mut dyn FnMut(&Progress),
        cancel: &Cancel,
    ) -> Result<(), DeliveryError> {
        let urls_missing = plan
            .files
            .iter()
            .flat_map(|f| &f.parts)
            .any(|p| self.url(p).is_none());
        if urls_missing {
            return Err(DeliveryError::NotConfigured);
        }
        fs::create_dir_all(self.folder.root().join(STAGING)).map_err(io_error)?;
        let client = Client::builder()
            .user_agent("dm-world-app")
            .connect_timeout(Duration::from_secs(30))
            // The blocking client applies this to each read, so it is an idle timeout, not a limit on the
            // whole download.
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| DeliveryError::Network {
                url: String::new(),
                detail: e.to_string(),
            })?;

        // Parts already on disk count as done, so progress starts where the last try stopped.
        let resumed: u64 = plan
            .files
            .iter()
            .flat_map(|f| &f.parts)
            .map(|p| {
                fs::metadata(self.staging_path(p))
                    .map(|m| m.len().min(p.size_bytes))
                    .unwrap_or(0)
            })
            .sum();
        let mut tracker = Tracker {
            done: resumed,
            total: plan.total_bytes,
            file: plan
                .files
                .first()
                .map(|f| f.path.clone())
                .unwrap_or_default(),
            on_progress,
        };
        tracker.report();

        for file in &plan.files {
            tracker.file = file.path.clone();
            self.fetch_file(&client, file, &mut tracker, cancel)?;
        }
        Ok(())
    }

    /// Fetches the parts, joins them into the file and checks it. A damaged file is fetched again once.
    fn fetch_file(
        &self,
        client: &Client,
        file: &AssetFile,
        tracker: &mut Tracker<'_>,
        cancel: &Cancel,
    ) -> Result<(), DeliveryError> {
        for round in 1..=2 {
            let started = Instant::now();
            for part in &file.parts {
                self.fetch_part(client, file, part, tracker, cancel)?;
            }
            if self.install(file)? {
                delivery_log(
                    Level::Info,
                    "model_file_installed",
                    json!({ "path": file.path, "size_bytes": file.size_bytes, "sha256": file.sha256, "ms": millis(started.elapsed()) }),
                );
                return Ok(());
            }
            delivery_log(
                Level::Warn,
                "model_file_corrupt",
                json!({ "path": file.path, "round": round }),
            );
            tracker.sub(file.size_bytes);
            tracker.report();
        }
        Err(DeliveryError::ChecksumMismatch {
            file: file.path.clone(),
        })
    }

    /// Joins the parts into the destination and checks the whole file with the sidecar's `file_sha256`
    /// (which also records it in the checksum cache). Returns false, having deleted the file and its parts,
    /// when the checksum is wrong.
    fn install(&self, file: &AssetFile) -> Result<bool, DeliveryError> {
        let dest = self.folder.root().join(&file.path);
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(io_error)?;
        }
        let mut joining = dest.clone().into_os_string();
        joining.push(".download");
        let joining = PathBuf::from(joining);
        if let [only] = file.parts.as_slice() {
            fs::rename(self.staging_path(only), &joining).map_err(io_error)?;
        } else {
            let mut out = File::create(&joining).map_err(io_error)?;
            for part in &file.parts {
                let mut input = File::open(self.staging_path(part)).map_err(io_error)?;
                io::copy(&mut input, &mut out).map_err(io_error)?;
            }
            out.sync_all().map_err(io_error)?;
        }
        if dest.exists() {
            fs::remove_file(&dest).map_err(io_error)?;
        }
        fs::rename(&joining, &dest).map_err(io_error)?;
        for part in &file.parts {
            let _ = fs::remove_file(self.staging_path(part));
        }
        let sha = file_sha256(&dest, &self.checksum_cache).map_err(io_error)?;
        if sha == file.sha256 {
            return Ok(true);
        }
        let _ = fs::remove_file(&dest);
        Ok(false)
    }

    /// One part into the staging folder, resuming what is there. A part that arrives damaged is deleted and
    /// fetched again once.
    fn fetch_part(
        &self,
        client: &Client,
        file: &AssetFile,
        part: &Part,
        tracker: &mut Tracker<'_>,
        cancel: &Cancel,
    ) -> Result<(), DeliveryError> {
        let url = self.url(part).ok_or(DeliveryError::NotConfigured)?;
        let path = self.staging_path(part);
        let mut corrupt = 0;
        let mut failures = 0;
        loop {
            if cancel.is_cancelled() {
                return Err(DeliveryError::Cancelled);
            }
            let have = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if have > part.size_bytes {
                fs::remove_file(&path).map_err(io_error)?;
                tracker.sub(part.size_bytes);
                continue;
            }
            if have == part.size_bytes {
                if sha256_of(&path).map_err(io_error)? == part.sha256 {
                    return Ok(());
                }
                corrupt += 1;
                delivery_log(
                    Level::Warn,
                    "model_part_corrupt",
                    json!({ "file": file.path, "part": part.name, "times": corrupt }),
                );
                fs::remove_file(&path).map_err(io_error)?;
                tracker.sub(have);
                tracker.report();
                if corrupt >= 2 {
                    return Err(DeliveryError::ChecksumMismatch {
                        file: file.path.clone(),
                    });
                }
                continue;
            }

            let mut request = client.get(&url);
            if have > 0 {
                request = request.header(RANGE, format!("bytes={have}-"));
                delivery_log(
                    Level::Info,
                    "model_part_resume",
                    json!({ "part": part.name, "from_bytes": have }),
                );
            }
            let outcome = match request.send() {
                Ok(response) => self.receive(response, &path, have, part, tracker, cancel),
                Err(e) => Received::Retry(e.to_string()),
            };
            match outcome {
                Received::Done => {}
                Received::Progressed(detail) => {
                    // The part grew before the connection dropped: keep going without using up attempts.
                    failures = 0;
                    self.retry_note(part, &url, failures, &detail);
                    std::thread::sleep(self.retry_wait);
                }
                Received::Retry(detail) => {
                    failures += 1;
                    self.retry_note(part, &url, failures, &detail);
                    if failures >= self.attempts {
                        return Err(DeliveryError::Network { url, detail });
                    }
                    std::thread::sleep(self.retry_wait);
                }
                Received::Fail(error) => return Err(error),
            }
        }
    }

    fn retry_note(&self, part: &Part, url: &str, failures: u32, detail: &str) {
        delivery_log(
            Level::Warn,
            "model_part_retry",
            json!({ "part": part.name, "url": url, "failures": failures, "detail": detail }),
        );
    }

    /// Writes a response's body to the part file: appended after a 206 that starts where the file ends,
    /// from the start after a 200.
    fn receive(
        &self,
        mut response: Response,
        path: &Path,
        have: u64,
        part: &Part,
        tracker: &mut Tracker<'_>,
        cancel: &Cancel,
    ) -> Received {
        let status = response.status();
        let url = response.url().to_string();
        let resumes = status == StatusCode::PARTIAL_CONTENT
            && response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.starts_with(&format!("bytes {have}-")));
        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            let _ = fs::remove_file(path);
            tracker.sub(have);
            return Received::Retry("range not satisfiable".into());
        }
        if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
            return Received::Retry(format!("status {}", status.as_u16()));
        }
        if !status.is_success() {
            return Received::Fail(DeliveryError::Http {
                url,
                status: status.as_u16(),
            });
        }
        let opened = if resumes {
            OpenOptions::new().append(true).open(path)
        } else {
            // A full body: start the part again.
            tracker.sub(have);
            File::create(path)
        };
        let mut out = match opened {
            Ok(out) => out,
            Err(e) => return Received::Fail(io_error(e)),
        };
        let mut written = if resumes { have } else { 0 };
        let mut buf = vec![0u8; CHUNK];
        loop {
            if cancel.is_cancelled() {
                let _ = out.flush();
                return Received::Fail(DeliveryError::Cancelled);
            }
            let n = match response.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => {
                    let _ = out.flush();
                    let detail = e.to_string();
                    return if written > have {
                        Received::Progressed(detail)
                    } else {
                        Received::Retry(detail)
                    };
                }
            };
            // Never keep more than the part's size; the size check catches a server that sends too much.
            let keep = n.min(usize::try_from(part.size_bytes.saturating_sub(written)).unwrap_or(n));
            if let Err(e) = out.write_all(&buf[..keep]) {
                return Received::Fail(io_error(e));
            }
            written += keep as u64;
            tracker.add(keep as u64);
            if keep < n {
                break;
            }
        }
        if let Err(e) = out.flush() {
            return Received::Fail(io_error(e));
        }
        if written < part.size_bytes {
            // Only a file longer than before is progress. An empty body, or a restart that stops short of
            // what was already on disk, uses up an attempt like a connection that delivered nothing.
            let detail = "the connection closed early".to_string();
            return if written > have {
                Received::Progressed(detail)
            } else {
                Received::Retry(detail)
            };
        }
        Received::Done
    }
}

enum Received {
    /// The body arrived in full (its checksum is checked next).
    Done,
    /// The part file grew past what was on disk, then the connection dropped.
    Progressed(String),
    /// Nothing new arrived; worth another try, and it uses up an attempt.
    Retry(String),
    Fail(DeliveryError),
}

fn sha256_of(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
