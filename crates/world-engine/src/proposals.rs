//! Session proposals (ticket 26; spec "Session proposals"). A read derives reviewable proposals from the
//! mentions in a Session Log's trait bullets: new Edges between Nodes mentioned in one bullet, ending a
//! mentioned Node's current Edges, and converting the log into a Historical Event. Only dismissals and
//! the conversion write; accepting a proposal uses the ordinary Edge commands.
//!
//! Fingerprints. Each proposal has a string that stays the same while nothing relevant changes:
//! - a new-Edge proposal is `new:<low id>:<high id>`, the unordered Node pair (one proposal per pair, however
//!   many bullets mention it);
//! - an end-Edge proposal is `end:<hash>:<edge id>`;
//! - the conversion is `convert:<Session Log id>`.
//!
//! The end-Edge hash is FNV-1a (64-bit, hex) of the bullet's text with each mention reduced to its Node id,
//! so a rename does not change it but an edit does. Editing a bullet therefore makes its end-Edge proposals
//! new and leaves the dismissals of other bullets in place. A new-Edge proposal does not depend on bullet
//! text: it sits under the first bullet that mentions the pair and lists every such bullet as evidence.
//! Dismissals made under the older `new:<hash>:<source>:<target>` fingerprint are not migrated, so such a
//! pair is proposed once more.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};

use super::mentions::{self, MENTION_PREDICATE};
use super::known_by::{shared_known_by, KnownBy};
use super::secrets;
use super::undo::write_world;
use super::{
    classify, connect, load_edge, load_node, require_node, title_of, validate_title, Certainty,
    Edge, EdgeDirection, EngineError, Node,
};

/// The built-in Label that marks a Session Log.
pub const SESSION_LOG_LABEL: &str = "Session Log";
/// The built-in Label of a Historical Event made from a Session Log.
pub const HISTORICAL_EVENT_LABEL: &str = "Historical Event/War";
const INVOLVED_IN: &str = "involved in";
/// The Edge from a Historical Event to the Session Log it was made from.
const RECORDED_IN: &str = "recorded in";
const CONVERT_ACTION: &str = "Convert session to Historical Event";
const SUGGESTION_LIMIT: usize = 8;
const FALLBACK_PREDICATES: [&str; 6] = [
    "allied with",
    "rivals",
    "located in",
    "member of",
    "rules",
    "knows",
];

/// The proposals of a Session Log, display-ready: the panel shows this and derives nothing from it. A Node
/// that is not a Session Log has an empty view; an unknown id is an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionProposals {
    pub session_node_id: i64,
    /// What the Proposals heading shows: the new-Edge rows, the distinct end-Edges and the conversion.
    pub count: usize,
    /// True when there is a new-Edge or end-Edge row (the conversion alone does not count). The AI gating reads it.
    pub has_edge_candidates: bool,
    /// One row per Node pair, in order of first mention.
    pub new_edges: Vec<NewEdgeProposal>,
    /// One group per mentioned Node, in order of first mention.
    pub end_edge_groups: Vec<EndEdgeGroup>,
    /// The conversion to a Historical Event, when it is offered.
    pub convert: Option<ConvertProposal>,
}

/// A suggested Edge between two Nodes mentioned together in a bullet. The first mentioned is the source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewEdgeProposal {
    pub fingerprint: String,
    pub source_id: i64,
    pub source_title: String,
    pub target_id: i64,
    pub target_title: String,
    /// The World's most used non-default Predicates, most used first (up to 8), or a built-in list.
    pub suggested_predicates: Vec<String>,
    /// Who the Edge starts as known by: what both ends share (ADR 0034, amendment of 2026-12-30).
    pub known_by: KnownBy,
    /// Every bullet that mentions the pair, in bullet order, as plain text.
    pub evidence: Vec<ProposalEvidence>,
}

/// A bullet that raised a proposal, shown as plain text (no mention markup).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalEvidence {
    pub bullet_index: usize,
    pub bullet_text: String,
}

/// The current, plain Edges of one mentioned Node that the log's bullets offer to end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndEdgeGroup {
    pub node_id: i64,
    pub node_title: String,
    /// The Edge ids of `rows`, each once: what Mark All Past ends.
    pub edge_ids: Vec<i64>,
    pub rows: Vec<EndEdgeProposal>,
}

/// One Edge to end, read in its own direction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndEdgeProposal {
    pub edge_id: i64,
    /// For example "Lord Mire · rules The Far Isles" or "King Aldric · rules Lord Mire".
    pub line: String,
    pub certainty: Certainty,
    /// Every fingerprint that raised this Edge, across bullets. Dismissing the row hides all of them.
    pub fingerprints: Vec<String>,
}

/// Turning the Session Log into a Historical Event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertProposal {
    pub fingerprint: String,
    pub title: String,
    /// How many other Nodes the log's bullets mention.
    pub mentioned_count: usize,
}

/// The candidates of a Session Log, accumulated by key as the bullets are read. Internal: `session_proposals`
/// projects them and the AI module reads them, so both see the same candidates.
#[derive(Debug, Clone)]
pub(crate) struct Candidates {
    pub(crate) session_node_id: i64,
    /// The bullets that raised a candidate of their own, in bullet order, as stored.
    pub(crate) notes: Vec<String>,
    /// One per unordered Node pair, in order of first mention.
    pub(crate) pairs: Vec<PairCandidate>,
    /// One per Edge, in order of first emission.
    pub(crate) edges: Vec<EdgeCandidate>,
    /// One per mentioned Node that emitted an Edge, in order of first emission.
    pub(crate) groups: Vec<GroupCandidate>,
    pub(crate) convert: Option<ConvertProposal>,
}

#[derive(Debug, Clone)]
pub(crate) struct PairCandidate {
    pub(crate) fingerprint: String,
    pub(crate) source_id: i64,
    pub(crate) source_title: String,
    pub(crate) target_id: i64,
    pub(crate) target_title: String,
    pub(crate) suggested_predicates: Vec<String>,
    pub(crate) known_by: KnownBy,
    /// Every bullet that mentions the pair, in bullet order, as stored.
    pub(crate) evidence: Vec<(usize, String)>,
}

#[derive(Debug, Clone)]
pub(crate) struct EdgeCandidate {
    pub(crate) edge_id: i64,
    pub(crate) source_id: i64,
    pub(crate) source_title: String,
    pub(crate) target_title: String,
    pub(crate) predicate: String,
    pub(crate) certainty: Certainty,
    /// Every fingerprint that raised this Edge, across bullets and mentioned Nodes, in the order raised.
    pub(crate) fingerprints: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct GroupCandidate {
    pub(crate) node_id: i64,
    pub(crate) node_title: String,
    /// The Edges this Node's group lists, each once, in order of first emission.
    pub(crate) edge_ids: Vec<i64>,
}

/// The Historical Event made by `create_historical_event` and the Edges that were created with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoricalEvent {
    pub node: Node,
    pub edges: Vec<Edge>,
}

/// The proposals of a Session Log. A Node that is not a Session Log has none (an empty result).
/// An unknown id is an error.
pub fn session_proposals(
    path: &Path,
    session_node_id: i64,
) -> Result<SessionProposals, EngineError> {
    Ok(project(derive(path, session_node_id)?))
}

/// The candidates of a Session Log, accumulated by key. A Node that is not a Session Log has none.
pub(crate) fn derive(path: &Path, session_node_id: i64) -> Result<Candidates, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, session_node_id)?;
    if !is_session_log(&conn, path, session_node_id)? {
        return Ok(Candidates {
            session_node_id,
            notes: Vec::new(),
            pairs: Vec::new(),
            edges: Vec::new(),
            groups: Vec::new(),
            convert: None,
        });
    }
    let dismissed = dismissed_fingerprints(&conn, path, session_node_id)?;
    let mut suggestions: Option<Vec<String>> = None;
    // Pairs and Edges are keyed; the order lists keep first-mention order.
    let mut pair_order: Vec<(i64, i64)> = Vec::new();
    let mut pairs: HashMap<(i64, i64), PairCandidate> = HashMap::new();
    let mut edge_order: Vec<i64> = Vec::new();
    let mut edges: HashMap<i64, EdgeCandidate> = HashMap::new();
    let mut group_order: Vec<i64> = Vec::new();
    let mut groups: HashMap<i64, GroupCandidate> = HashMap::new();
    // An end-Edge fingerprint is emitted at most once: the first Node of the first bullet that raises it.
    let mut emitted: HashSet<String> = HashSet::new();
    let mut notes: Vec<String> = Vec::new();
    for (bullet_index, text) in bullets_of(&conn, path, session_node_id)?.iter().enumerate() {
        let targets = mention_targets(&conn, path, session_node_id, text)?;
        if targets.is_empty() {
            continue;
        }
        let hash = fnv_hex(&mentions::id_only_text(text));
        let mut raised_here = false;
        let ids: Vec<i64> = targets.iter().map(|(id, _)| *id).collect();
        let known = secrets::known_by_of_nodes(&conn, path, &ids)?;
        for (i, (a, a_title)) in targets.iter().enumerate() {
            for (b, b_title) in &targets[i + 1..] {
                let key = (*a.min(b), *a.max(b));
                if let Some(pair) = pairs.get_mut(&key) {
                    pair.evidence.push((bullet_index, text.clone()));
                    continue;
                }
                if linked(&conn, path, *a, *b)? {
                    continue;
                }
                let fingerprint = format!("new:{}:{}", key.0, key.1);
                if dismissed.contains(&fingerprint) {
                    continue;
                }
                if suggestions.is_none() {
                    suggestions = Some(predicate_suggestions(&conn, path)?);
                }
                pair_order.push(key);
                pairs.insert(
                    key,
                    PairCandidate {
                        fingerprint,
                        source_id: *a,
                        source_title: a_title.clone(),
                        target_id: *b,
                        target_title: b_title.clone(),
                        suggested_predicates: suggestions.clone().unwrap_or_default(),
                        known_by: shared_known_by([&known[a], &known[b]]),
                        evidence: vec![(bullet_index, text.clone())],
                    },
                );
                raised_here = true;
            }
        }
        for (node, node_title) in &targets {
            for edge in current_plain_edges(&conn, path, *node, session_node_id)? {
                let fingerprint = format!("end:{hash}:{}", edge.edge_id);
                if dismissed.contains(&fingerprint) || !emitted.insert(fingerprint.clone()) {
                    continue;
                }
                raised_here = true;
                match edges.get_mut(&edge.edge_id) {
                    Some(known) => known.fingerprints.push(fingerprint),
                    None => {
                        // An Edge is listed once, under the first mentioned Node that raised it.
                        edge_order.push(edge.edge_id);
                        edges.insert(
                            edge.edge_id,
                            EdgeCandidate {
                                edge_id: edge.edge_id,
                                source_id: edge.source_id,
                                source_title: edge.source_title,
                                target_title: edge.target_title,
                                predicate: edge.predicate,
                                certainty: edge.certainty,
                                fingerprints: vec![fingerprint],
                            },
                        );
                        match groups.get_mut(node) {
                            Some(group) => group.edge_ids.push(edge.edge_id),
                            None => {
                                group_order.push(*node);
                                groups.insert(
                                    *node,
                                    GroupCandidate {
                                        node_id: *node,
                                        node_title: node_title.clone(),
                                        edge_ids: vec![edge.edge_id],
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
        // Bullets that only repeated a pair already proposed carry nothing of their own.
        if raised_here {
            notes.push(text.clone());
        }
    }
    let convert = {
        let fingerprint = format!("convert:{session_node_id}");
        let mentioned = log_mentions(&conn, path, session_node_id)?;
        if mentioned.is_empty()
            || has_event(&conn, path, session_node_id)?
            || dismissed.contains(&fingerprint)
        {
            None
        } else {
            Some(ConvertProposal {
                fingerprint,
                title: title_of(&conn, path, session_node_id)?,
                mentioned_count: mentioned.len(),
            })
        }
    };
    Ok(Candidates {
        session_node_id,
        notes,
        pairs: pair_order
            .iter()
            .filter_map(|key| pairs.remove(key))
            .collect(),
        edges: edge_order
            .iter()
            .filter_map(|id| edges.remove(id))
            .collect(),
        groups: group_order
            .iter()
            .filter_map(|id| groups.remove(id))
            .collect(),
        convert,
    })
}

/// The view of a Session Log's candidates: the rows, the groups, the count and the plain text.
pub(crate) fn project(candidates: Candidates) -> SessionProposals {
    let new_edges: Vec<NewEdgeProposal> = candidates
        .pairs
        .iter()
        .map(|pair| NewEdgeProposal {
            fingerprint: pair.fingerprint.clone(),
            source_id: pair.source_id,
            source_title: pair.source_title.clone(),
            target_id: pair.target_id,
            target_title: pair.target_title.clone(),
            suggested_predicates: pair.suggested_predicates.clone(),
            known_by: pair.known_by.clone(),
            evidence: pair
                .evidence
                .iter()
                .map(|(bullet_index, text)| ProposalEvidence {
                    bullet_index: *bullet_index,
                    bullet_text: mentions::visible_text(text),
                })
                .collect(),
        })
        .collect();
    let edges: HashMap<i64, &EdgeCandidate> =
        candidates.edges.iter().map(|e| (e.edge_id, e)).collect();
    let end_edge_groups: Vec<EndEdgeGroup> = candidates
        .groups
        .iter()
        .map(|group| EndEdgeGroup {
            node_id: group.node_id,
            node_title: group.node_title.clone(),
            edge_ids: group.edge_ids.clone(),
            rows: group
                .edge_ids
                .iter()
                .filter_map(|id| edges.get(id).copied())
                .map(|edge| {
                    let outgoing = edge.source_id == group.node_id;
                    let (direction, other_title) = if outgoing {
                        (EdgeDirection::Outgoing, &edge.target_title)
                    } else {
                        (EdgeDirection::Incoming, &edge.source_title)
                    };
                    EndEdgeProposal {
                        edge_id: edge.edge_id,
                        line: edge_line(direction, &group.node_title, other_title, &edge.predicate),
                        certainty: edge.certainty,
                        fingerprints: edge.fingerprints.clone(),
                    }
                })
                .collect(),
        })
        .collect();
    let count =
        new_edges.len() + candidates.edges.len() + usize::from(candidates.convert.is_some());
    SessionProposals {
        session_node_id: candidates.session_node_id,
        count,
        has_edge_candidates: !new_edges.is_empty() || !candidates.edges.is_empty(),
        new_edges,
        end_edge_groups,
        convert: candidates.convert,
    }
}

/// An Edge's line in its own direction: "Node · Predicate Other" when it leaves the Node, and
/// "Other · Predicate Node" when it comes in. The one place that wording lives.
pub(crate) fn edge_line(
    direction: EdgeDirection,
    node_title: &str,
    other_title: &str,
    predicate: &str,
) -> String {
    match direction {
        EdgeDirection::Outgoing => format!("{node_title} · {predicate} {other_title}"),
        EdgeDirection::Incoming => format!("{other_title} · {predicate} {node_title}"),
    }
}

/// Hides one proposal of a Session Log for good, until undone. Dismissing an already dismissed
/// proposal changes nothing.
pub fn dismiss_proposal(
    path: &Path,
    session_node_id: i64,
    fingerprint: &str,
) -> Result<(), EngineError> {
    dismiss_proposals(path, session_node_id, &[fingerprint.to_string()])
}

/// Hides several proposals of a Session Log in one step, so one undo takes all of them back. Used when
/// one row stands for several fingerprints (an Edge that several bullets raised). Fingerprints already
/// dismissed are left as they are; an empty list changes nothing.
pub fn dismiss_proposals(
    path: &Path,
    session_node_id: i64,
    fingerprints: &[String],
) -> Result<(), EngineError> {
    let mut wanted: Vec<String> = Vec::new();
    for fingerprint in fingerprints {
        let trimmed = fingerprint.trim();
        if trimmed.is_empty() {
            return Err(EngineError::InvalidFingerprint);
        }
        if !wanted.iter().any(|f| f == trimmed) {
            wanted.push(trimmed.to_string());
        }
    }
    if wanted.is_empty() {
        return Ok(());
    }
    {
        let conn = connect(path)?;
        require_session_log(&conn, path, session_node_id)?;
        let dismissed = dismissed_fingerprints(&conn, path, session_node_id)?;
        if wanted.iter().all(|f| dismissed.contains(f)) {
            return Ok(());
        }
    }
    let label = if wanted.len() == 1 {
        "Dismiss proposal"
    } else {
        "Dismiss proposals"
    };
    write_world(path, None, |tx| {
        require_session_log(tx, path, session_node_id)?;
        for fingerprint in &wanted {
            tx.execute(
                "INSERT OR IGNORE INTO dismissed_proposals (session_node_id, fingerprint) VALUES (?1, ?2)",
                params![session_node_id, fingerprint],
            )
            .map_err(|e| classify(path, e))?;
        }
        Ok(((), label.to_string()))
    })
}

/// Makes a Historical Event from a Session Log, in one step: a Node with the log's title (or `title`)
/// and hook, labelled Historical Event/War, with an "involved in" Edge from every Node the log's bullets
/// mention, and a "recorded in" Edge to the log. A log can be converted once.
/// When `keep_known_by` is set, the Event gets the log's Known by, in the same write (ADR 0034, amendment of 2026-12-30).
/// Without it the Event is known to everyone. The log's own secrets are not copied, and the Edges stay ordinary.
pub fn create_historical_event(
    path: &Path,
    session_node_id: i64,
    title: Option<&str>,
    keep_known_by: bool,
) -> Result<HistoricalEvent, EngineError> {
    write_world(path, None, |tx| {
        require_session_log(tx, path, session_node_id)?;
        if has_event(tx, path, session_node_id)? {
            return Err(EngineError::AlreadyConverted(session_node_id));
        }
        let session = load_node(tx, path, session_node_id)?;
        let title = validate_title(title.unwrap_or(&session.title))?;
        tx.execute(
            "INSERT INTO nodes (title, hook) VALUES (?1, ?2)",
            params![title, session.hook],
        )
        .map_err(|e| classify(path, e))?;
        let event_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO node_labels (node_id, label_id)
             SELECT ?1, id FROM labels WHERE name = ?2 COLLATE NOCASE",
            params![event_id, HISTORICAL_EVENT_LABEL],
        )
        .map_err(|e| classify(path, e))?;
        if keep_known_by {
            let log = secrets::known_by_of_node(tx, path, session_node_id)?;
            let knowers: Vec<i64> = log.knowers.iter().map(|k| k.id).collect();
            secrets::store_node_known_by(
                tx,
                path,
                event_id,
                (log.scope, log.being_hidden, &knowers),
            )?;
        }
        // The event's hook may hold mentions, which create Edges the same way they do on any Node.
        let (created, _removed) =
            mentions::reconcile(tx, path, event_id, &mentions::Mentions::default())?;
        let mut edges = created;
        for (node, _) in log_mentions(tx, path, session_node_id)? {
            edges.push(insert_edge(tx, path, node, event_id, INVOLVED_IN)?);
        }
        edges.push(insert_edge(
            tx,
            path,
            event_id,
            session_node_id,
            RECORDED_IN,
        )?);
        let node = load_node(tx, path, event_id)?;
        Ok((HistoricalEvent { node, edges }, CONVERT_ACTION.to_string()))
    })
}

fn insert_edge(
    tx: &Transaction,
    path: &Path,
    source: i64,
    target: i64,
    predicate: &str,
) -> Result<Edge, EngineError> {
    tx.execute(
        "INSERT INTO edges (source, target, predicate, time_state, certainty, containment)
         VALUES (?1, ?2, ?3, 'current', 'canon', 0)",
        params![source, target, predicate],
    )
    .map_err(|e| classify(path, e))?;
    load_edge(tx, path, tx.last_insert_rowid())
}

fn require_session_log(conn: &Connection, path: &Path, id: i64) -> Result<(), EngineError> {
    require_node(conn, path, id)?;
    if is_session_log(conn, path, id)? {
        Ok(())
    } else {
        Err(EngineError::NotSessionLog(id))
    }
}

fn is_session_log(conn: &Connection, path: &Path, id: i64) -> Result<bool, EngineError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM node_labels nl JOIN labels l ON l.id = nl.label_id
             WHERE nl.node_id = ?1 AND l.name = ?2 COLLATE NOCASE",
            params![id, SESSION_LOG_LABEL],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    Ok(count > 0)
}

/// True when a Historical Event made from this log exists (it has a "recorded in" Edge to the log).
fn has_event(conn: &Connection, path: &Path, session: i64) -> Result<bool, EngineError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM edges e
             JOIN node_labels nl ON nl.node_id = e.source
             JOIN labels l ON l.id = nl.label_id
             WHERE e.target = ?1 AND e.predicate = ?2 COLLATE NOCASE AND e.from_mention = 0
               AND l.name = ?3 COLLATE NOCASE",
            params![session, RECORDED_IN, HISTORICAL_EVENT_LABEL],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    Ok(count > 0)
}

fn dismissed_fingerprints(
    conn: &Connection,
    path: &Path,
    session: i64,
) -> Result<HashSet<String>, EngineError> {
    let mut stmt = conn
        .prepare("SELECT fingerprint FROM dismissed_proposals WHERE session_node_id = ?1")
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![session], |row| row.get::<_, String>(0))
        .map_err(|e| classify(path, e))?;
    rows.collect::<rusqlite::Result<HashSet<_>>>()
        .map_err(|e| classify(path, e))
}

fn bullets_of(conn: &Connection, path: &Path, id: i64) -> Result<Vec<String>, EngineError> {
    let json: String = conn
        .query_row(
            "SELECT traits FROM nodes WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    mentions::parse_traits(&json, path)
}

/// The Nodes a text mentions that still exist and are not the Session Log, in order of first mention.
fn mention_targets(
    conn: &Connection,
    path: &Path,
    session: i64,
    text: &str,
) -> Result<Vec<(i64, String)>, EngineError> {
    let mut found = Vec::new();
    for id in mentions::mentioned_ids(text) {
        if id == session {
            continue;
        }
        match conn.query_row(
            "SELECT title FROM nodes WHERE id = ?1",
            params![id],
            |row| row.get::<_, String>(0),
        ) {
            Ok(title) => found.push((id, title)),
            Err(rusqlite::Error::QueryReturnedNoRows) => {}
            Err(e) => return Err(classify(path, e)),
        }
    }
    Ok(found)
}

/// The Nodes mentioned anywhere in the log's bullets, once each, in order of first mention.
fn log_mentions(
    conn: &Connection,
    path: &Path,
    session: i64,
) -> Result<Vec<(i64, String)>, EngineError> {
    let mut all: Vec<(i64, String)> = Vec::new();
    for text in bullets_of(conn, path, session)? {
        for (id, title) in mention_targets(conn, path, session, &text)? {
            if !all.iter().any(|(known, _)| *known == id) {
                all.push((id, title));
            }
        }
    }
    Ok(all)
}

fn linked(conn: &Connection, path: &Path, a: i64, b: i64) -> Result<bool, EngineError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM edges WHERE (source = ?1 AND target = ?2) OR (source = ?2 AND target = ?1)",
            params![a, b],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    Ok(count > 0)
}

/// One current, non-mention Edge between a mentioned Node and another Node.
struct PlainEdge {
    edge_id: i64,
    source_id: i64,
    source_title: String,
    target_title: String,
    predicate: String,
    certainty: Certainty,
}

/// The current, plain Edges of a Node that do not run to the Session Log, in Edge order.
fn current_plain_edges(
    conn: &Connection,
    path: &Path,
    node: i64,
    session: i64,
) -> Result<Vec<PlainEdge>, EngineError> {
    let mut stmt = conn
        .prepare(
            "SELECT e.id, e.source, e.predicate, e.certainty, s.title, t.title
             FROM edges e
             JOIN nodes s ON s.id = e.source
             JOIN nodes t ON t.id = e.target
             WHERE (e.source = ?1 OR e.target = ?1) AND e.time_state = 'current'
               AND e.from_mention = 0 AND e.source <> ?2 AND e.target <> ?2
             ORDER BY e.id",
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![node, session], |row| {
            let certainty: String = row.get(3)?;
            Ok(PlainEdge {
                edge_id: row.get(0)?,
                source_id: row.get(1)?,
                predicate: row.get(2)?,
                certainty: if certainty == "rumor" {
                    Certainty::Rumor
                } else {
                    Certainty::Canon
                },
                source_title: row.get(4)?,
                target_title: row.get(5)?,
            })
        })
        .map_err(|e| classify(path, e))?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))
}

/// The World's most used Predicates other than the mention default, most used first; the built-in list
/// when there are none.
fn predicate_suggestions(conn: &Connection, path: &Path) -> Result<Vec<String>, EngineError> {
    let mut stmt = conn
        .prepare(
            "SELECT predicate FROM edges WHERE predicate <> ?1
             GROUP BY predicate ORDER BY COUNT(*) DESC, predicate ASC LIMIT ?2",
        )
        .map_err(|e| classify(path, e))?;
    let names = stmt
        .query_map(params![MENTION_PREDICATE, SUGGESTION_LIMIT as i64], |row| {
            row.get::<_, String>(0)
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    if names.is_empty() {
        Ok(FALLBACK_PREDICATES.iter().map(|p| p.to_string()).collect())
    } else {
        Ok(names)
    }
}

/// FNV-1a, 64-bit, as 16 hex digits. Chosen over the std hasher because its output is stable across builds.
fn fnv_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}
