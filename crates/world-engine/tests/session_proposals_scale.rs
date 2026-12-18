//! Session proposals at scale: a 50-bullet Session Log on 5,000 Nodes returns complete proposals within budget.

use std::time::{Duration, Instant};

use rusqlite::{params, Connection};
use tempfile::tempdir;
use world_engine::{create_world, session_proposals};

const NODE_COUNT: usize = 5_000;
const BULLETS: usize = 50;
const MENTIONS_PER_BULLET: usize = 3;
const FILLER_EDGES: usize = 15_000;
/// Warm queries get the budgets of tests/scale.rs (release, then debug, in milliseconds).
const WARM_BUDGET: (u64, u64) = (100, 500);

fn budget((release_ms, debug_ms): (u64, u64)) -> Duration {
    Duration::from_millis(if cfg!(debug_assertions) {
        debug_ms
    } else {
        release_ms
    })
}

/// Deterministic xorshift, so every run sees the same World.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn a_fifty_bullet_session_log_on_a_five_thousand_node_world_is_complete_and_within_budget() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("big.world");
    create_world(&path, "Big").unwrap();
    let mut conn = Connection::open(&path).unwrap();
    let tx = conn.transaction().unwrap();
    let mut base = 0;
    for i in 0..NODE_COUNT {
        tx.execute(
            "INSERT INTO nodes (title) VALUES (?1)",
            params![format!("Node {i}")],
        )
        .unwrap();
        if i == 0 {
            base = tx.last_insert_rowid();
        }
    }
    // Filler Edges only among the first 4,800 Nodes, so the 150 mentioned Nodes below have no Edges at all.
    let filler = NODE_COUNT - BULLETS * MENTIONS_PER_BULLET;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for k in 0..FILLER_EDGES {
        let s = rng.below(filler);
        let t = (s + 1 + rng.below(filler - 1)) % filler;
        tx.execute(
            "INSERT INTO edges (source, target, predicate) VALUES (?1, ?2, ?3)",
            params![base + s as i64, base + t as i64, format!("rel {}", k % 5)],
        )
        .unwrap();
    }
    tx.execute("INSERT INTO nodes (title) VALUES ('Session 1')", [])
        .unwrap();
    let session = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO node_labels (node_id, label_id) SELECT ?1, id FROM labels WHERE name = 'Session Log'",
        params![session],
    )
    .unwrap();
    let mut bullets = Vec::new();
    for i in 0..BULLETS {
        let first = base + (filler + i * MENTIONS_PER_BULLET) as i64;
        let mention = |k: i64| format!("@[Node {}](node:{})", first + k - base, first + k);
        bullets.push(format!(
            "Bullet {i}: {} met {} and {}",
            mention(0),
            mention(1),
            mention(2)
        ));
    }
    tx.execute(
        "UPDATE nodes SET traits = ?1 WHERE id = ?2",
        params![serde_json::to_string(&bullets).unwrap(), session],
    )
    .unwrap();
    tx.commit().unwrap();

    session_proposals(&path, session).unwrap();
    let started = Instant::now();
    let p = session_proposals(&path, session).unwrap();
    let elapsed = started.elapsed();

    let bullets_with_proposals: std::collections::HashSet<usize> = p
        .new_edges
        .iter()
        .flat_map(|e| e.evidence.iter().map(|ev| ev.bullet_index))
        .collect();
    assert_eq!(
        bullets_with_proposals.len(),
        BULLETS,
        "every bullet has proposals"
    );
    assert_eq!(
        p.new_edges.len(),
        BULLETS * 3,
        "three pairs per bullet, none linked"
    );
    assert!(p.end_edge_groups.is_empty());
    assert!(p.convert.is_some());
    eprintln!("warm proposals: {elapsed:?}");
    assert!(
        elapsed <= budget(WARM_BUDGET),
        "warm proposals took {elapsed:?}, budget {:?}",
        budget(WARM_BUDGET)
    );
}
