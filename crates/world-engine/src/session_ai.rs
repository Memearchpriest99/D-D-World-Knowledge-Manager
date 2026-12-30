//! Model-assisted Session Log Proposals (Phase 3 ticket 09, ADR 0009). With AI on, the model looks at a
//! Session Log's mention-based candidates (see `proposals`) and may suggest a Predicate for a new-Edge
//! candidate and a Time State flip (to past) for a current Edge of a mentioned Node. It annotates candidates;
//! it never invents Nodes or Edges, and it never writes. Accepting a suggestion is the ordinary Edge command
//! on the shared write path, so it is undoable (ADR 0020).
//!
//! The engine owns everything about the call except running the model: the prompt, the JSON schema that
//! constrains the answer (built from the candidates, so the model can only name candidate pairs and Edges),
//! the check that rejects anything else, and the mapping back to the candidates' fingerprints. The inference
//! crate runs it (`Ai::propose`) with one retry. Without AI none of this runs and the candidates are as before.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::known_by::{level_of, shared_known_by, KnownBy, KnownByScope};
use super::mentions::visible_text;
use super::proposals::{derive, project, Candidates, SessionProposals};
use super::secrets::{self, AudienceNode};
use super::{classify, connect, get_node, EngineError};

/// The longest Predicate the model may suggest, in characters.
pub const AI_PREDICATE_MAX_CHARS: usize = 40;

/// The longest Audience title the model may name, in characters.
pub const AI_AUDIENCE_MAX_CHARS: usize = 80;

/// The system message of the call.
pub const SESSION_AI_SYSTEM: &str = "You help a Dungeon Master turn session notes into changes to their world's \
knowledge graph. You only suggest; the Dungeon Master decides. Suggest only what the notes clearly support, and \
leave everything else out.";

/// One model call about a Session Log: the candidates it may annotate, the prompt and the answer's schema.
#[derive(Debug, Clone)]
pub struct SessionAiRequest {
    /// The view `session_proposals` returns for this Session Log (the same candidates as `candidates`).
    pub proposals: SessionProposals,
    /// The candidates the prompt, the schema and the answer check are built from.
    candidates: Candidates,
    /// The user message: the bullets, the candidates and what to answer.
    pub prompt: String,
    /// Constrains the reply (constrained decoding); see `session_ai_schema`.
    pub schema: Value,
}

/// The model's answer, as the schema shapes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiSessionReply {
    pub edges: Vec<AiEdgeChoice>,
    pub flips: Vec<AiFlipChoice>,
}

/// A Predicate for a new-Edge candidate, in the direction the model chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiEdgeChoice {
    pub source: i64,
    pub target: i64,
    pub predicate: String,
    /// The title of the Node the notes explicitly say knows this Edge, or None (the default: known to everyone).
    #[serde(default)]
    pub audience: Option<String>,
}

/// A current Edge the model thinks the session ended (to be marked past).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiFlipChoice {
    pub edge: i64,
}

/// The model's suggestions, tied to the candidates they annotate. Every item is AI-suggested.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSessionSuggestions {
    pub session_node_id: i64,
    pub predicates: Vec<AiPredicateSuggestion>,
    pub flips: Vec<AiFlipSuggestion>,
}

impl AiSessionSuggestions {
    /// No suggestions (nothing to ask about).
    pub fn none(session_node_id: i64) -> Self {
        AiSessionSuggestions {
            session_node_id,
            predicates: Vec::new(),
            flips: Vec::new(),
        }
    }
}

/// A suggested new Edge: a candidate pair, the direction and a Predicate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPredicateSuggestion {
    /// The fingerprints of every new-Edge candidate for this pair (one per bullet that raised it).
    pub fingerprints: Vec<String>,
    pub source_id: i64,
    pub source_title: String,
    pub target_id: i64,
    pub target_title: String,
    pub predicate: String,
    /// The Known by the notes narrow the start to, when they name an Audience (ADR 0034). None when they name none.
    pub named_known_by: Option<NamedKnownBy>,
}

/// An Audience the notes name, applied to the start (ADR 0034, amendment of 2026-12-30). It never widens the start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedKnownBy {
    /// The start it was narrowed from.
    pub from: KnownBy,
    /// Always scope `some`. Its knowers are empty when `new_knower` is set.
    pub known_by: KnownBy,
    /// The title (trimmed) when no Node has it: a knower the DM's Accept will make as a Stub.
    pub new_knower: Option<String>,
}

/// A suggested flip of a current Edge to past.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiFlipSuggestion {
    /// The fingerprints of every end-Edge candidate for this Edge.
    pub fingerprints: Vec<String>,
    pub edge_id: i64,
}

/// A candidate pair with its titles and fingerprints, in first-seen order.
struct Pair {
    a: (i64, String),
    b: (i64, String),
    fingerprints: Vec<String>,
}

fn same_pair(pair: &Pair, x: i64, y: i64) -> bool {
    (pair.a.0 == x && pair.b.0 == y) || (pair.a.0 == y && pair.b.0 == x)
}

fn pairs(candidates: &Candidates) -> Vec<Pair> {
    candidates
        .pairs
        .iter()
        .map(|p| Pair {
            a: (p.source_id, p.source_title.clone()),
            b: (p.target_id, p.target_title.clone()),
            fingerprints: vec![p.fingerprint.clone()],
        })
        .collect()
}

/// The end-Edge candidates: (edge id, sentence for the prompt, fingerprints), in first-emitted order.
fn end_edges(candidates: &Candidates) -> Vec<(i64, String, Vec<String>)> {
    candidates
        .edges
        .iter()
        .map(|e| {
            let line = format!("{} {} {}", e.source_title, e.predicate, e.target_title);
            (e.edge_id, line, e.fingerprints.clone())
        })
        .collect()
}

/// The JSON schema of the model's answer, built from the candidates: each new Edge must be a candidate pair
/// (either direction) with a short Predicate, and each flip must name a candidate Edge. An empty list of
/// candidates allows only an empty list.
fn session_ai_schema(proposals: &Candidates) -> Value {
    let pairs = pairs(proposals);
    let edges = end_edges(proposals);
    let predicate =
        json!({ "type": "string", "minLength": 1, "maxLength": AI_PREDICATE_MAX_CHARS });
    let audience = json!({
        "type": ["string", "null"],
        "minLength": 1,
        "maxLength": AI_AUDIENCE_MAX_CHARS,
    });
    let edge_items: Vec<Value> = pairs
        .iter()
        .flat_map(|p| [(p.a.0, p.b.0), (p.b.0, p.a.0)])
        .map(|(source, target)| {
            json!({
                "type": "object",
                "properties": {
                    "source": { "const": source },
                    "target": { "const": target },
                    "predicate": predicate,
                    "audience": audience,
                },
                "required": ["source", "target", "predicate", "audience"],
                "additionalProperties": false,
            })
        })
        .collect();
    let edges_schema = if edge_items.is_empty() {
        json!({ "type": "array", "maxItems": 0 })
    } else {
        json!({ "type": "array", "maxItems": pairs.len(), "items": { "anyOf": edge_items } })
    };
    let ids: Vec<i64> = edges.iter().map(|e| e.0).collect();
    let flips_schema = if ids.is_empty() {
        json!({ "type": "array", "maxItems": 0 })
    } else {
        json!({
            "type": "array",
            "maxItems": ids.len(),
            "items": {
                "type": "object",
                "properties": { "edge": { "type": "integer", "enum": ids } },
                "required": ["edge"],
                "additionalProperties": false,
            },
        })
    };
    json!({
        "type": "object",
        "properties": { "edges": edges_schema, "flips": flips_schema },
        "required": ["edges", "flips"],
        "additionalProperties": false,
    })
}

/// The Predicates the new-Edge candidates suggest, gathered across every candidate in order, each once.
fn predicates_in_use(candidates: &Candidates) -> Vec<String> {
    let mut seen = HashSet::new();
    candidates
        .pairs
        .iter()
        .flat_map(|p| &p.suggested_predicates)
        .filter(|p| seen.insert(p.as_str()))
        .cloned()
        .collect()
}

/// What to ask the model about a Session Log, or None when it has no candidates (nothing to ask). Reads only.
pub fn session_ai_request(
    path: &Path,
    session_node_id: i64,
) -> Result<Option<SessionAiRequest>, EngineError> {
    let candidates = derive(path, session_node_id)?;
    let pairs = pairs(&candidates);
    let edges = end_edges(&candidates);
    if pairs.is_empty() && edges.is_empty() {
        return Ok(None);
    }
    let title = get_node(path, session_node_id)?.title;
    let mut prompt = format!("Session Log: {title}\nNotes:\n");
    for note in &candidates.notes {
        prompt.push_str(&format!("- {}\n", visible_text(note)));
    }
    if !pairs.is_empty() {
        prompt.push_str("\nPairs mentioned together that are not linked yet:\n");
        for p in &pairs {
            prompt.push_str(&format!(
                "- {} (id {}) and {} (id {})\n",
                p.a.1, p.a.0, p.b.1, p.b.0
            ));
        }
        let used = predicates_in_use(&candidates).join(", ");
        prompt.push_str(&format!("Predicates this world already uses: {used}\n"));
    }
    if !edges.is_empty() {
        prompt.push_str("\nCurrent relationships of the mentioned Nodes:\n");
        for (id, line, _) in &edges {
            prompt.push_str(&format!("- edge {id}: {line}\n"));
        }
    }
    prompt.push_str(
        "\nAnswer in JSON. Under \"edges\", for each pair the notes say how they relate, give source, target and \
         a short Predicate so that \"source Predicate target\" reads as a sentence; prefer a Predicate the world \
         already uses. Give audience only when the notes explicitly say who knows that relationship (for example \
         \"only the cult knows this\"), as the exact title of the Node named; otherwise null. Never guess who knows \
         from tone. Under \"flips\", give each edge the notes show has ended. Leave out anything the notes do \
         not support; empty lists are fine.\n",
    );
    let schema = session_ai_schema(&candidates);
    Ok(Some(SessionAiRequest {
        proposals: project(candidates.clone()),
        candidates,
        prompt,
        schema,
    }))
}

impl SessionAiRequest {
    /// Rejects an answer that names a Node or Edge that is not one of the candidates (including ids that do
    /// not exist), or gives a blank or over-long Predicate. `Ai::propose` retries once on a rejection.
    pub fn check(&self, reply: &AiSessionReply) -> Result<(), String> {
        let pairs = pairs(&self.candidates);
        let edges = end_edges(&self.candidates);
        // An Audience must be named in the Session Log's own words, never inferred.
        let notes = self
            .candidates
            .notes
            .iter()
            .map(|n| visible_text(n).to_lowercase())
            .collect::<Vec<_>>()
            .join("\n");
        for choice in &reply.edges {
            if !pairs
                .iter()
                .any(|p| same_pair(p, choice.source, choice.target))
            {
                return Err(format!(
                    "Nodes {} and {} are not a candidate pair",
                    choice.source, choice.target
                ));
            }
            let predicate = choice.predicate.trim();
            if predicate.is_empty() || predicate.chars().count() > AI_PREDICATE_MAX_CHARS {
                return Err("the Predicate is blank or too long".to_string());
            }
            if let Some(audience) = &choice.audience {
                let title = audience.trim();
                if title.is_empty() || title.chars().count() > AI_AUDIENCE_MAX_CHARS {
                    return Err("the Audience is blank or too long".to_string());
                }
                if !notes.contains(&title.to_lowercase()) {
                    return Err(format!("the notes do not name {title} as knowing the Edge"));
                }
            }
        }
        for flip in &reply.flips {
            if !edges.iter().any(|e| e.0 == flip.edge) {
                return Err(format!("Edge {} is not a candidate", flip.edge));
            }
        }
        Ok(())
    }

    /// The suggestions of a checked answer: one per candidate pair and one per Edge (the first wins). The ends are read
    /// now, not when the candidates were made, because the model takes seconds to answer.
    pub fn suggestions(
        &self,
        path: &Path,
        reply: &AiSessionReply,
    ) -> Result<AiSessionSuggestions, EngineError> {
        let conn = connect(path)?;
        let pairs = pairs(&self.candidates);
        let edges = end_edges(&self.candidates);
        let mut predicates: Vec<AiPredicateSuggestion> = Vec::new();
        for choice in &reply.edges {
            let Some(pair) = pairs
                .iter()
                .find(|p| same_pair(p, choice.source, choice.target))
            else {
                continue;
            };
            if predicates
                .iter()
                .any(|s| same_pair(pair, s.source_id, s.target_id))
            {
                continue;
            }
            let ((source_id, source_title), (target_id, target_title)) =
                if pair.a.0 == choice.source {
                    (pair.a.clone(), pair.b.clone())
                } else {
                    (pair.b.clone(), pair.a.clone())
                };
            let named_known_by = match choice.audience.as_deref().map(str::trim) {
                Some(title) if !title.is_empty() => {
                    narrowed(&conn, path, source_id, target_id, title)?
                }
                _ => None,
            };
            predicates.push(AiPredicateSuggestion {
                fingerprints: pair.fingerprints.clone(),
                source_id,
                source_title,
                target_id,
                target_title,
                predicate: choice.predicate.trim().to_string(),
                named_known_by,
            });
        }
        let mut seen: HashSet<i64> = HashSet::new();
        let flips = reply
            .flips
            .iter()
            .filter(|f| seen.insert(f.edge))
            .filter_map(|f| edges.iter().find(|e| e.0 == f.edge))
            .map(|(edge_id, _, fingerprints)| AiFlipSuggestion {
                fingerprints: fingerprints.clone(),
                edge_id: *edge_id,
            })
            .collect();
        Ok(AiSessionSuggestions {
            session_node_id: self.candidates.session_node_id,
            predicates,
            flips,
        })
    }
}

/// The start of an Edge between these two Nodes, narrowed to the Audience the notes name (ADR 0034). A Node with the
/// title (ignoring case) is a knower the start allows; with none, a new knower where the start is Everyone. None when
/// neither applies, or when an end is gone.
fn narrowed(
    conn: &Connection,
    path: &Path,
    source: i64,
    target: i64,
    title: &str,
) -> Result<Option<NamedKnownBy>, EngineError> {
    let ends = secrets::known_by_of_nodes(conn, path, &[source, target])?;
    let (Some(a), Some(b)) = (ends.get(&source), ends.get(&target)) else {
        return Ok(None);
    };
    let from = shared_known_by([a, b]);
    let titled: Vec<AudienceNode> = {
        let mut stmt = conn
            .prepare("SELECT id, title FROM nodes WHERE title = ?1 COLLATE NOCASE ORDER BY id")
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![title], |row| {
                Ok(AudienceNode {
                    id: row.get(0)?,
                    title: row.get(1)?,
                })
            })
            .map_err(|e| classify(path, e))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| classify(path, e))?
    };
    let public = from.scope == KnownByScope::Everyone;
    let new_knower = (public && titled.is_empty()).then(|| title.to_string());
    let knowers: Vec<AudienceNode> = titled
        .into_iter()
        .filter(|n| public || from.knowers.iter().any(|k| k.id == n.id))
        .collect();
    if knowers.is_empty() && new_knower.is_none() {
        return Ok(None);
    }
    // Not `effective_known_by`: with a new knower the list is empty, and that function would make the Edge Nobody.
    let known_by = KnownBy {
        scope: KnownByScope::Some,
        being_hidden: from.being_hidden,
        level: level_of(KnownByScope::Some, from.being_hidden),
        knowers,
    };
    Ok(Some(NamedKnownBy {
        from,
        known_by,
        new_knower,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proposals::{derive, session_proposals, PairCandidate};
    use crate::{
        create_edge, create_node, create_world, list_labels, set_node_labels, set_node_text,
        TextField,
    };

    fn candidate(source_id: i64, target_id: i64, predicates: &[&str]) -> PairCandidate {
        PairCandidate {
            fingerprint: format!("new:test:{source_id}:{target_id}"),
            source_id,
            source_title: format!("Node {source_id}"),
            target_id,
            target_title: format!("Node {target_id}"),
            suggested_predicates: predicates.iter().map(|p| p.to_string()).collect(),
            known_by: crate::KnownBy {
                scope: crate::KnownByScope::Everyone,
                being_hidden: false,
                knowers: Vec::new(),
                level: crate::KnownByLevel::Public,
            },
            evidence: Vec::new(),
        }
    }

    fn candidates(pairs: Vec<PairCandidate>) -> Candidates {
        Candidates {
            session_node_id: 1,
            notes: Vec::new(),
            pairs,
            edges: Vec::new(),
            groups: Vec::new(),
            convert: None,
        }
    }

    #[test]
    fn predicates_in_use_are_gathered_from_every_candidate_each_once() {
        let proposals = candidates(vec![
            candidate(2, 3, &["rules", "allied with"]),
            candidate(3, 4, &["allied with", "rivals"]),
            candidate(4, 5, &["knows", "rules"]),
        ]);
        assert_eq!(
            predicates_in_use(&proposals),
            vec!["rules", "allied with", "rivals", "knows"]
        );
    }

    #[test]
    fn without_new_edge_candidates_no_predicates_are_listed() {
        assert!(predicates_in_use(&candidates(Vec::new())).is_empty());
    }

    #[test]
    fn the_ai_module_sees_the_same_pairs_and_end_edges_as_the_view() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("campaign.world");
        create_world(&path, "Eldermarch").unwrap();
        let a = create_node(&path, "Harasia").unwrap().id;
        let b = create_node(&path, "The Sapphire Empire").unwrap().id;
        let c = create_node(&path, "Kazan").unwrap().id;
        let session = create_node(&path, "Session 1").unwrap().id;
        let log = list_labels(&path)
            .unwrap()
            .into_iter()
            .find(|l| l.name == "Session Log")
            .unwrap()
            .id;
        set_node_labels(&path, session, &[log]).unwrap();
        create_edge(&path, a, c, "rivals", false).unwrap();
        set_node_text(
            &path,
            session,
            TextField::Trait(0),
            &format!("@[Harasia](node:{a}) and @[The Sapphire Empire](node:{b})"),
            None,
        )
        .unwrap();
        set_node_text(
            &path,
            session,
            TextField::Trait(1),
            &format!("@[Kazan](node:{c}) met @[Harasia](node:{a})"),
            None,
        )
        .unwrap();

        let view = session_proposals(&path, session).unwrap();
        let found = derive(&path, session).unwrap();

        let ai_pairs: Vec<(i64, i64, Vec<String>)> = pairs(&found)
            .into_iter()
            .map(|p| (p.a.0, p.b.0, p.fingerprints))
            .collect();
        let view_pairs: Vec<(i64, i64, Vec<String>)> = view
            .new_edges
            .iter()
            .map(|e| (e.source_id, e.target_id, vec![e.fingerprint.clone()]))
            .collect();
        assert_eq!(ai_pairs, view_pairs);

        let ai_edges = end_edges(&found);
        let mut view_edges: Vec<(i64, Vec<String>)> = Vec::new();
        for row in view.end_edge_groups.iter().flat_map(|g| g.rows.iter()) {
            if !view_edges.iter().any(|(id, _)| *id == row.edge_id) {
                view_edges.push((row.edge_id, row.fingerprints.clone()));
            }
        }
        let ai_edges: Vec<(i64, Vec<String>)> =
            ai_edges.into_iter().map(|(id, _, fps)| (id, fps)).collect();
        assert_eq!(ai_edges, view_edges);
        assert!(
            !ai_edges.is_empty(),
            "the scenario has an end-Edge to annotate"
        );
    }
}
