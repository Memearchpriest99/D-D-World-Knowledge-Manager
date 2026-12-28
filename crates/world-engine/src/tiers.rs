//! Tiers: the height bands of tree mode (ADR 0017). Each Label belongs to at most one Tier, and a
//! Node's Tier comes from its Labels, or from its container when none of its Labels is tiered.
//! Assigning or taking out a Label is an undoable World write through the shared write path.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::graph::{self, EdgeFilter};
use crate::undo::write_world;
use crate::{classify, connect, label_from_row, name_of, require_label, EngineError, Label};

/// A height band in tree mode (ADR 0017). Each Label belongs to at most one Tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier {
    pub id: i64,
    pub name: String,
    /// 0 is the top band (World); higher numbers sit lower.
    pub position: u8,
    /// Which of the eight band colours this Tier uses (0 to 7).
    pub colour_slot: u8,
    /// The Labels in this Tier, by name.
    pub labels: Vec<Label>,
}

/// Puts a Label into a Tier. A Label that is already in another Tier moves, so it is never in two.
/// Returns every Tier after the change.
pub fn assign_label_to_tier(
    path: &Path,
    label_id: i64,
    tier_id: i64,
) -> Result<Vec<Tier>, EngineError> {
    write_world(path, None, |tx| {
        require_label(tx, path, label_id)?;
        require_tier(tx, path, tier_id)?;
        let label = name_of(tx, path, "labels", label_id)?;
        let tier = name_of(tx, path, "tiers", tier_id)?;
        tx.execute(
            "INSERT INTO tier_labels (label_id, tier_id) VALUES (?1, ?2)
             ON CONFLICT (label_id) DO UPDATE SET tier_id = excluded.tier_id",
            params![label_id, tier_id],
        )
        .map_err(|e| classify(path, e))?;
        Ok((
            list_tiers_on(tx, path)?,
            format!("Move Label {label} to Tier {tier}"),
        ))
    })
}

/// Takes a Label out of whichever Tier holds it. The Label itself is kept.
/// Returns every Tier after the change.
pub fn unassign_label_from_tier(path: &Path, label_id: i64) -> Result<Vec<Tier>, EngineError> {
    write_world(path, None, |tx| {
        require_label(tx, path, label_id)?;
        let label = name_of(tx, path, "labels", label_id)?;
        tx.execute(
            "DELETE FROM tier_labels WHERE label_id = ?1",
            params![label_id],
        )
        .map_err(|e| classify(path, e))?;
        Ok((
            list_tiers_on(tx, path)?,
            format!("Take Label {label} out of its Tier"),
        ))
    })
}

fn require_tier(conn: &Connection, path: &Path, id: i64) -> Result<(), EngineError> {
    let found: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM tiers WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    if found == 0 {
        Err(EngineError::TierNotFound(id))
    } else {
        Ok(())
    }
}

/// A Tier as a Node sees it: enough to name its band and pick its colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierRef {
    pub id: i64,
    pub name: String,
    pub position: u8,
    pub colour_slot: u8,
}

/// Where one Node sits in the height bands (ADR 0017).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeTier {
    pub node_id: i64,
    /// The Node's Tier, or None when it is unplaced.
    pub tier: Option<TierRef>,
    /// True when the Tier comes from the container because no Label of the Node is tiered.
    pub inferred: bool,
    /// The first container: the target of the earliest containment Edge that starts at this Node.
    pub container_id: Option<i64>,
    /// True when any container of the Node, not only the first, sits in the same or a lower Tier:
    /// a backwards containment Edge (allowed, but flagged; ADR 0018). Only a Node with a tiered
    /// Label of its own is flagged: an inferred Node shares its container's band only at the
    /// bottom Tier.
    pub mismatch: bool,
}

/// The Tier of every Node, by Node id. A Node takes the highest-ranked Tier among its Labels;
/// with none, it sits one band below its container (clamped to the bottom Tier), and with no
/// tiered Label and no container it is unplaced.
pub fn resolve_tiers(path: &Path, filter: EdgeFilter) -> Result<Vec<NodeTier>, EngineError> {
    let (containers, ids) = graph::containment_for_tiers(path, filter)?;
    let conn = connect(path)?;
    place_nodes(&conn, path, &containers, &ids)
}

/// Places each Node in `ids`: its Tier, whether that is inferred, its first container, and whether
/// any of its containers sits in the same or a lower Tier. The one placement sequence, shared by the Tier command and
/// the tree view. It loads the Tiers and each Node's own Tier, then resolves; it reads no Node rows.
pub(crate) fn place_nodes(
    conn: &Connection,
    path: &Path,
    containers: &HashMap<i64, Vec<i64>>,
    ids: &[i64],
) -> Result<Vec<NodeTier>, EngineError> {
    let bands = load_bands(conn, path)?;
    let own = own_bands(conn, path, &bands)?;
    Ok(resolve_bands(&bands, &own, containers, ids))
}

/// Every Tier in height order (the top Tier first), as the resolver sees them.
fn load_bands(conn: &Connection, path: &Path) -> Result<Vec<TierRef>, EngineError> {
    let mut stmt = conn
        .prepare("SELECT id, name, position, colour_slot FROM tiers ORDER BY position")
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(TierRef {
                id: row.get(0)?,
                name: row.get(1)?,
                position: row.get::<_, i64>(2)? as u8,
                colour_slot: row.get::<_, i64>(3)? as u8,
            })
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    Ok(rows)
}

/// The band index (0 is the top Tier) of every Node with a tiered Label of its own: the
/// highest-ranked of its Labels' Tiers.
fn own_bands(
    conn: &Connection,
    path: &Path,
    bands: &[TierRef],
) -> Result<HashMap<i64, usize>, EngineError> {
    let band_of_tier: HashMap<i64, usize> =
        bands.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
    let mut band_of_label: HashMap<i64, usize> = HashMap::new();
    {
        let mut stmt = conn
            .prepare("SELECT label_id, tier_id FROM tier_labels")
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
            .map_err(|e| classify(path, e))?;
        for row in rows {
            let (label_id, tier_id) = row.map_err(|e| classify(path, e))?;
            if let Some(&band) = band_of_tier.get(&tier_id) {
                band_of_label.insert(label_id, band);
            }
        }
    }
    let mut own: HashMap<i64, usize> = HashMap::new();
    {
        let mut stmt = conn
            .prepare("SELECT node_id, label_id FROM node_labels")
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
            .map_err(|e| classify(path, e))?;
        for row in rows {
            let (node_id, label_id) = row.map_err(|e| classify(path, e))?;
            if let Some(&band) = band_of_label.get(&label_id) {
                own.entry(node_id)
                    .and_modify(|current| *current = (*current).min(band))
                    .or_insert(band);
            }
        }
    }
    Ok(own)
}

/// The Tier of each Node in `ids`, following first containers upwards. `containers` holds every
/// container of each Node, oldest Edge first; any of them in the same or a lower band is a mismatch.
fn resolve_bands(
    bands: &[TierRef],
    own: &HashMap<i64, usize>,
    containers: &HashMap<i64, Vec<i64>>,
    ids: &[i64],
) -> Vec<NodeTier> {
    let mut resolver = BandResolver {
        own,
        containers,
        bottom: bands.len().checked_sub(1),
        memo: HashMap::new(),
    };
    ids.iter()
        .map(|&id| {
            let band = resolver.band(id);
            let all = containers.get(&id).map_or(&[][..], Vec::as_slice);
            // A container in the same band or a lower one reads backwards (ADR 0018). An inferred
            // Node is set one band below its container, so it can only match it by clamping at the
            // bottom Tier; that is not a backwards Edge, so only a Node with its own Tier is checked.
            let mismatch = own.contains_key(&id)
                && band.is_some_and(|b| {
                    all.iter()
                        .any(|&c| resolver.band(c).is_some_and(|c| c >= b))
                });
            NodeTier {
                node_id: id,
                tier: band.map(|b| bands[b].clone()),
                inferred: band.is_some() && !own.contains_key(&id),
                container_id: all.first().copied(),
                mismatch,
            }
        })
        .collect()
}

/// Works out each Node's band index (0 is the top Tier), following containers upwards. It walks
/// the chain iteratively, so a long containment chain cannot overflow the stack, and a containment
/// cycle in damaged data resolves to unplaced instead of looping.
struct BandResolver<'a> {
    own: &'a HashMap<i64, usize>,
    containers: &'a HashMap<i64, Vec<i64>>,
    bottom: Option<usize>,
    memo: HashMap<i64, Option<usize>>,
}

impl BandResolver<'_> {
    fn band(&mut self, id: i64) -> Option<usize> {
        let mut chain: Vec<i64> = Vec::new();
        let mut on_chain: HashSet<i64> = HashSet::new();
        let mut cur = id;
        // The band of the node just above the chain: the container of its last member.
        let base: Option<usize> = loop {
            if let Some(&band) = self.own.get(&cur) {
                break Some(band);
            }
            if let Some(&known) = self.memo.get(&cur) {
                break known;
            }
            if !on_chain.insert(cur) {
                break None;
            }
            chain.push(cur);
            match self.containers.get(&cur).and_then(|cs| cs.first()) {
                Some(&parent) => cur = parent,
                None => break None,
            }
        };
        let mut value = base;
        for &node in chain.iter().rev() {
            value = match (value, self.bottom) {
                (Some(above), Some(bottom)) => Some((above + 1).min(bottom)),
                _ => None,
            };
            self.memo.insert(node, value);
        }
        value
    }
}

/// Every Tier in height order, each with its Labels.
pub fn list_tiers(path: &Path) -> Result<Vec<Tier>, EngineError> {
    let conn = connect(path)?;
    list_tiers_on(&conn, path)
}

fn list_tiers_on(conn: &Connection, path: &Path) -> Result<Vec<Tier>, EngineError> {
    let mut stmt = conn
        .prepare("SELECT id, name, position, colour_slot FROM tiers ORDER BY position")
        .map_err(|e| classify(path, e))?;
    let heads = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    let mut tiers = Vec::with_capacity(heads.len());
    for (id, name, position, colour_slot) in heads {
        let mut label_stmt = conn
            .prepare(
                "SELECT l.id, l.name, l.builtin FROM tier_labels tl
                 JOIN labels l ON l.id = tl.label_id
                 WHERE tl.tier_id = ?1 ORDER BY l.name",
            )
            .map_err(|e| classify(path, e))?;
        let labels = label_stmt
            .query_map(params![id], label_from_row)
            .map_err(|e| classify(path, e))?
            .collect::<rusqlite::Result<Vec<Label>>>()
            .map_err(|e| classify(path, e))?;
        tiers.push(Tier {
            id,
            name,
            position: position as u8,
            colour_slot: colour_slot as u8,
            labels,
        });
    }
    Ok(tiers)
}
