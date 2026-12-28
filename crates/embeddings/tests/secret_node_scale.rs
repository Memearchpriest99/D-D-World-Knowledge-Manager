//! The lore context of a hub whose Edges mostly touch secret Nodes (secrets-and-knowers ticket 05). The filter reads the
//! Labels of all the ends together: a query per Node, each on its own connection, takes far longer than this budget.
use embeddings::{lore_context, CONTEXT_EDGES_PER_NODE};
use rusqlite::{params, Connection};
use world_engine::{create_node, create_world};

#[path = "../../world-engine/tests/support/timing.rs"]
mod timing;
use timing::{best_of, budget};

const SECRET_SPOKES: usize = 5_000;
/// Release and debug milliseconds, those of a warm query in `crates/world-engine/tests/phase2_scale.rs`.
const CONTEXT_BUDGET: (u64, u64) = (100, 500);

#[test]
fn the_context_of_a_hub_with_thousands_of_secret_neighbours_stays_within_budget() {
    let dir = tempfile::tempdir().unwrap();
    let world = dir.path().join("hub.world");
    create_world(&world, "Hub").unwrap();
    let hub = create_node(&world, "The Hub").unwrap().id;
    let mut conn = Connection::open(&world).unwrap();
    let tx = conn.transaction().unwrap();
    let mut public = Vec::new();
    for i in 0..SECRET_SPOKES + CONTEXT_EDGES_PER_NODE {
        let secret = i < SECRET_SPOKES;
        tx.execute(
            "INSERT INTO nodes (title) VALUES (?1)",
            params![format!("Spoke {i}")],
        )
        .unwrap();
        let spoke = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO node_labels (node_id, label_id) SELECT ?1, id FROM labels WHERE name = ?2",
            params![spoke, if secret { "Secret" } else { "Person" }],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO edges (source, target, predicate) VALUES (?1, ?2, 'knows')",
            params![hub, spoke],
        )
        .unwrap();
        if !secret {
            public.push(spoke);
        }
    }
    tx.commit().unwrap();
    drop(conn);

    let (context, elapsed) = best_of(3, || lore_context(&world, &[hub], false).unwrap());

    let shown: Vec<i64> = context.nodes[0].edges.iter().map(|e| e.other_id).collect();
    assert_eq!(shown, public);
    let allowed = budget(CONTEXT_BUDGET);
    assert!(elapsed <= allowed, "{elapsed:?}, budget {allowed:?}");
}
