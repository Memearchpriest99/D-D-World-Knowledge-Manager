//! The background refresh worker.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use diagnostics::{log, Level, Origin};
use inference::{Ai, AiState, Priority};
use serde::Serialize;
use serde_json::json;
use world_engine::{
    embedding_progress, stale_embeddings, store_embedding, world_revision, EmbeddingJob,
    VectorIndex,
};

/// How long a Node's text must stay unchanged before it is embedded again.
pub const REFRESH_DELAY: Duration = Duration::from_secs(5);
/// How often the worker looks for edits when nothing wakes it.
const POLL: Duration = Duration::from_millis(500);

/// The open World's search index, as the UI shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// The World these counts are for.
    pub world: PathBuf,
    pub nodes: usize,
    /// Nodes whose two vectors are fresh.
    pub embedded: usize,
    /// True while the vectors that were stale when the World opened (or when AI came on) are being made.
    pub backfilling: bool,
    /// False while AI is off: nothing is embedded, and search falls back to keywords.
    pub ai_ready: bool,
}

struct Control {
    world: Option<PathBuf>,
    /// Goes up on every open and close, so the worker drops what it was doing for the old World.
    generation: u64,
    stop: bool,
    progress: Option<Progress>,
}

struct Shared {
    ai: Arc<Ai>,
    model: String,
    delay: Duration,
    control: Mutex<Control>,
    wake: Condvar,
    on_progress: Box<dyn Fn(&Progress) + Send + Sync>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn current(&self, generation: u64) -> bool {
        let control = self.lock();
        !control.stop && control.generation == generation
    }

    /// Records and announces the progress when it changed and still belongs to the open World.
    fn publish(&self, generation: u64, progress: Progress) {
        {
            let mut control = self.lock();
            if control.stop || control.generation != generation {
                return;
            }
            if control.progress.as_ref() == Some(&progress) {
                return;
            }
            control.progress = Some(progress.clone());
        }
        (self.on_progress)(&progress);
    }
}

/// Keeps the open World's vectors fresh on a worker thread. Dropping it stops the worker.
pub struct Refresher {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Refresher {
    /// A worker embedding with `model` through `ai`. `delay` is how long a Node's text must stay unchanged
    /// before it is embedded again (REFRESH_DELAY in the app). `on_progress` hears every change of the
    /// counts, from the worker thread.
    pub fn new(
        ai: Arc<Ai>,
        model: impl Into<String>,
        delay: Duration,
        on_progress: impl Fn(&Progress) + Send + Sync + 'static,
    ) -> Refresher {
        let shared = Arc::new(Shared {
            ai,
            model: model.into(),
            delay,
            control: Mutex::new(Control {
                world: None,
                generation: 0,
                stop: false,
                progress: None,
            }),
            wake: Condvar::new(),
            on_progress: Box::new(on_progress),
        });
        let worker = {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("embedding-refresh".into())
                .spawn(move || run(&shared))
                .ok()
        };
        Refresher { shared, worker }
    }

    /// Starts keeping this World fresh: vectors stale now are embedded at once (a backfill), later edits
    /// after the refresh delay. Replaces any World opened before. Call it again after a Checkpoint restore.
    pub fn open(&self, world: &Path) {
        let mut control = self.shared.lock();
        control.world = Some(world.to_path_buf());
        control.generation += 1;
        control.progress = None;
        self.shared.wake.notify_all();
    }

    /// Stops working on the open World.
    pub fn close(&self) {
        let mut control = self.shared.lock();
        control.world = None;
        control.generation += 1;
        control.progress = None;
        self.shared.wake.notify_all();
    }

    /// The open World's counts, once the worker has looked at it.
    pub fn progress(&self) -> Option<Progress> {
        self.shared.lock().progress.clone()
    }
}

impl Drop for Refresher {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// What the worker knows about the World it is refreshing.
struct Watch {
    world: PathBuf,
    generation: u64,
    /// The next pass embeds everything stale at once.
    backfill: bool,
    last_revision: Option<u64>,
    /// Stale vectors waiting for their text to settle: the hash seen and since when.
    pending: HashMap<(i64, VectorIndex), (String, Instant)>,
    was_ready: bool,
}

fn run(shared: &Shared) {
    let mut watch: Option<Watch> = None;
    loop {
        let (world, generation) = {
            let mut control = shared.lock();
            if control.stop {
                return;
            }
            // A World just opened is looked at straight away; otherwise wait for a wake-up or the poll.
            let just_opened = control.world.is_some()
                && watch.as_ref().map(|w| w.generation) != Some(control.generation);
            if !just_opened {
                control = shared
                    .wake
                    .wait_timeout(control, POLL.min(shared.delay))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            if control.stop {
                return;
            }
            (control.world.clone(), control.generation)
        };
        let Some(world) = world else {
            watch = None;
            continue;
        };
        if watch.as_ref().map(|w| w.generation) != Some(generation) {
            watch = Some(Watch {
                world,
                generation,
                backfill: true,
                last_revision: None,
                pending: HashMap::new(),
                was_ready: false,
            });
        }
        if let Some(w) = watch.as_mut() {
            pass(shared, w);
        }
    }
}

fn ai_ready(shared: &Shared) -> bool {
    shared.ai.status().state == AiState::Ready
}

fn counts(shared: &Shared, w: &Watch, backfilling: bool, ai_ready: bool) -> Option<Progress> {
    let counts = embedding_progress(&w.world, &shared.model).ok()?;
    Some(Progress {
        world: w.world.clone(),
        nodes: counts.nodes,
        embedded: counts.embedded,
        backfilling,
        ai_ready,
    })
}

/// One look at the World: finds stale vectors and embeds those that are due.
fn pass(shared: &Shared, w: &mut Watch) {
    let revision = world_revision(&w.world).ok();
    let ready = ai_ready(shared);
    if !ready {
        if w.was_ready || w.last_revision != revision || w.last_revision.is_none() {
            if let Some(p) = counts(shared, w, false, false) {
                shared.publish(w.generation, p);
            }
        }
        w.was_ready = false;
        w.last_revision = revision;
        // When AI comes on, whatever is stale then is a backfill.
        w.backfill = true;
        w.pending.clear();
        return;
    }
    let first_look = !w.was_ready;
    w.was_ready = true;
    if !w.backfill && !first_look && revision == w.last_revision && w.pending.is_empty() {
        return;
    }
    w.last_revision = revision;
    let jobs = match stale_embeddings(&w.world, &shared.model) {
        Ok(jobs) => jobs,
        Err(e) => {
            log(
                Level::Warn,
                Origin::Engine,
                "embedding_scan_failed",
                json!({ "error": e.kind() }),
            );
            return;
        }
    };
    let now = Instant::now();
    let mut pending = HashMap::new();
    let mut due: Vec<EmbeddingJob> = Vec::new();
    for job in jobs {
        let key = (job.node_id, job.index);
        let since = match w.pending.get(&key) {
            Some((hash, since)) if *hash == job.content_hash => *since,
            _ => now,
        };
        if w.backfill || now.duration_since(since) >= shared.delay {
            due.push(job);
        } else {
            pending.insert(key, (job.content_hash, since));
        }
    }
    w.pending = pending;
    let backfill = std::mem::take(&mut w.backfill);
    if due.is_empty() {
        if let Some(p) = counts(shared, w, false, true) {
            shared.publish(w.generation, p);
        }
        return;
    }
    embed_due(shared, w, due, backfill);
}

/// Embeds the due vectors one at a time at background priority, reporting progress by Node.
fn embed_due(shared: &Shared, w: &mut Watch, due: Vec<EmbeddingJob>, backfill: bool) {
    let started = Instant::now();
    let Some(mut progress) = counts(shared, w, backfill, true) else {
        return;
    };
    shared.publish(w.generation, progress.clone());
    let mut left_by_node: HashMap<i64, usize> = HashMap::new();
    for job in &due {
        *left_by_node.entry(job.node_id).or_default() += 1;
    }
    let (mut stored, mut refused, mut failed) = (0usize, 0usize, false);
    for job in &due {
        if !shared.current(w.generation) {
            return;
        }
        let vector = match shared.ai.embed(&job.text, Priority::Background) {
            Ok(vector) => vector,
            Err(e) => {
                log(
                    Level::Warn,
                    Origin::Engine,
                    "embedding_failed",
                    json!({ "node": job.node_id, "error": e.to_string() }),
                );
                failed = true;
                break;
            }
        };
        match store_embedding(
            &w.world,
            job.node_id,
            job.index,
            &shared.model,
            &job.content_hash,
            &vector,
        ) {
            Ok(true) => stored += 1,
            Ok(false) => refused += 1,
            Err(e) => {
                log(
                    Level::Warn,
                    Origin::Engine,
                    "embedding_store_failed",
                    json!({ "node": job.node_id, "error": e.kind() }),
                );
                refused += 1;
            }
        }
        if let Some(left) = left_by_node.get_mut(&job.node_id) {
            *left -= 1;
            if *left == 0 && progress.embedded < progress.nodes {
                progress.embedded += 1;
                shared.publish(w.generation, progress.clone());
            }
        }
    }
    log(
        Level::Info,
        Origin::Engine,
        "embedding_refresh",
        json!({
            "backfill": backfill,
            "due": due.len(),
            "stored": stored,
            "refused": refused,
            "failed": failed,
            "ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        }),
    );
    // Refused vectors (text changed meanwhile) and a failure are picked up by the next pass.
    if refused > 0 || failed {
        w.last_revision = None;
    }
    if let Some(p) = counts(shared, w, false, ai_ready(shared)) {
        shared.publish(w.generation, p);
    }
}
