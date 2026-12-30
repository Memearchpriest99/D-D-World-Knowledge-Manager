//! What the Lore Assistant's retrieval finds for a question, for Search only and Full. The retrieval itself is
//! `embeddings::retrieve`, so the benchmark measures what the app does. The retrieval experiments (`Retrieval`) change
//! only what is done with its hits, and only when asked to; without them this is the app's retrieval.

use std::collections::HashSet;
use std::path::Path;

use embeddings::{retrieve, SearchMode, CONTEXT_NODES, MIN_SCORE};
use inference::{Ai, AiError, Priority};
use world_engine::{stale_embeddings, store_embedding};

use crate::world::{Question, SizeClass, WorldFolder};
use crate::BenchError;

/// The most hits asked from the index when a token budget replaces the Node limit (`Retrieval::budget`).
pub const BUDGET_HITS: usize = 40;

/// How a hit is kept by its score.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cutoff {
    /// A hit is kept when its score is at least this (the app's cutoff is `MIN_SCORE`).
    Fixed(f32),
    /// Every hit is kept, however low its score.
    Off,
    /// A hit is kept when its score is at least the best hit's score minus this margin.
    Relative(f32),
}

/// What retrieval does with its hits, for the retrieval experiments (ADR 0033). `Retrieval::current` is the app's, and
/// what a run does without `--retrieval`. Every other part is opt-in; the app is not changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Retrieval {
    /// The name the records and the report give it: the parts it was parsed from, such as `cutoff-none+titles`.
    pub name: String,
    pub cutoff: Cutoff,
    /// Whether the Nodes whose title the question names are always in the context, first.
    pub titles: bool,
    /// Whether the Nodes two Edges out from the hits follow them in the context, after the hits.
    pub edges: bool,
    /// The most tokens the request may take (`Prompt::tokens`), in place of the context length, and the most hits
    /// asked from the index is `BUDGET_HITS` instead of the Node limit. None: the Node limit as the app has it.
    pub budget: Option<usize>,
    /// How many Edges out from the hits the follow goes: 2 (`edges`), or 1 (`edges1`).
    pub edge_steps: usize,
    /// Whether the follow starts from the Nodes the question names as well as from the hits, named first (ADR 0035).
    pub from_named: bool,
    /// Whether the Nodes one Edge from those the question names come before the hits instead of after them.
    pub near: bool,
}

impl Retrieval {
    /// The app's retrieval: a cutoff at `MIN_SCORE`, the Node limit, no titles, no edges, no budget.
    pub fn current() -> Retrieval {
        Retrieval {
            name: "current".to_string(),
            cutoff: Cutoff::Fixed(MIN_SCORE),
            titles: false,
            edges: false,
            budget: None,
            edge_steps: 2,
            from_named: false,
            near: false,
        }
    }

    /// Reads a name made of parts joined by `+`, each one of: `current` (nothing), `cutoff-none`, `cutoff-<score>`,
    /// `relative-<margin>`, `titles`, `edges`, `edges1`, `edges-named`, `near`, `budget-<tokens>`. Fails with a line that names the part that is not one
    /// of these, or a number out of range (a score or margin from 0 to 1, a budget of more than zero).
    pub fn parse(name: &str) -> Result<Retrieval, String> {
        let mut retrieval = Retrieval {
            name: name.to_string(),
            ..Retrieval::current()
        };
        for part in name.split('+') {
            match part {
                "current" => {}
                "cutoff-none" => retrieval.cutoff = Cutoff::Off,
                "titles" => retrieval.titles = true,
                "edges" => retrieval.edges = true,
                "edges1" => {
                    retrieval.edges = true;
                    retrieval.edge_steps = 1;
                }
                "edges-named" => {
                    retrieval.edges = true;
                    retrieval.from_named = true;
                }
                "near" => retrieval.near = true,
                _ => {
                    if let Some(text) = part.strip_prefix("cutoff-") {
                        retrieval.cutoff = Cutoff::Fixed(unit(part, text)?);
                    } else if let Some(text) = part.strip_prefix("relative-") {
                        retrieval.cutoff = Cutoff::Relative(unit(part, text)?);
                    } else if let Some(text) = part.strip_prefix("budget-") {
                        let tokens: usize = text.parse().map_err(|_| {
                            format!(
                                "{part}: the budget is a number of tokens, and {text} is not one"
                            )
                        })?;
                        if tokens == 0 {
                            return Err(format!("{part}: the budget must be more than zero"));
                        }
                        retrieval.budget = Some(tokens);
                    } else {
                        return Err(format!(
                            "unknown retrieval part {part}: say current, cutoff-none, cutoff-<score>, \
relative-<margin>, titles, edges, edges1, edges-named, near or budget-<tokens>, joined by +"
                        ));
                    }
                }
            }
        }
        Ok(retrieval)
    }
}

/// A score or margin: a number from 0 to 1.
fn unit(part: &str, text: &str) -> Result<f32, String> {
    let value: f32 = text
        .parse()
        .map_err(|_| format!("{part}: {text} is not a number"))?;
    if (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(format!("{part}: {text} is not from 0 to 1"))
    }
}

/// Embeds every Node of the generated World with `model`, so that it can be searched by meaning. The app's
/// background worker does this over time; a run does it once, before the first question.
///
/// For each `world_engine::stale_embeddings` job: `Ai::embed` at `Priority::Background`, then
/// `world_engine::store_embedding`. A failed embedding stops the run (BenchError::Ai).
pub(crate) fn index(ai: &Ai, model: &str, world_file: &Path) -> Result<(), BenchError> {
    for job in stale_embeddings(world_file, model)? {
        let vector = ai
            .embed(&job.text, Priority::Background)
            .map_err(BenchError::Ai)?;
        store_embedding(
            world_file,
            job.node_id,
            job.index,
            model,
            &job.content_hash,
            &vector,
        )?;
    }
    Ok(())
}

/// What retrieval found for a question: every hit the index gave with its score, and the ids that pass the cutoff.
pub(crate) struct Found {
    /// Every hit, best first, with its score (`LoreHit::score`).
    pub hits: Vec<(i64, f32)>,
    /// The hits that pass `Retrieval::cutoff`, best first. Empty is a weak match. Pinned World Rules are among them.
    pub passed: Vec<i64>,
}

/// The hits for the question, best match first, and which of them pass the cutoff of `retrieval`.
///
/// `embeddings::retrieve` over the index of the question's secrets setting. The most hits asked for is `BUDGET_HITS`
/// with a token budget; otherwise `embeddings::CONTEXT_NODES` for any retrieval but `current`, and for `current` that
/// limit when the World's `size_class` is `SizeClass::Nodes300`, else the World's number of Nodes (so no limit). With the app's `Retrieval::current` the passing hits are those
/// of `LoreSearch::relevant` with `embeddings::MIN_SCORE`. `Facts::control` changes nothing here: the control has 1,500
/// Nodes.
///
/// A result in `SearchMode::Keyword` means the embedding model failed. That is not what is measured, so it fails
/// with BenchError::Ai(AiError::Unavailable(None)), and the question is recorded as failed.
pub(crate) fn relevant(
    ai: &Ai,
    model: &str,
    world: &WorldFolder,
    world_file: &Path,
    question: &Question,
    retrieval: &Retrieval,
) -> Result<Found, BenchError> {
    let limit = match world.facts.size_class {
        _ if retrieval.budget.is_some() => BUDGET_HITS,
        _ if retrieval.name != "current" => CONTEXT_NODES,
        Some(SizeClass::Nodes300) => CONTEXT_NODES,
        _ => world.facts.nodes.len(),
    };
    let found = retrieve(
        ai,
        model,
        world_file,
        &question.text,
        question.secrets,
        limit,
    )?;
    if found.mode == SearchMode::Keyword {
        return Err(BenchError::Ai(AiError::Unavailable(None)));
    }
    let hits: Vec<(i64, f32)> = found
        .hits
        .iter()
        .filter_map(|hit| hit.score.map(|score| (hit.id, score)))
        .collect();
    let passed = match retrieval.cutoff {
        Cutoff::Off => hits.iter().map(|hit| hit.0).collect(),
        Cutoff::Fixed(min) => hits
            .iter()
            .filter(|hit| hit.1 >= min)
            .map(|hit| hit.0)
            .collect(),
        Cutoff::Relative(margin) => {
            let best = hits.first().map_or(f32::MIN, |hit| hit.1);
            hits.iter()
                .filter(|hit| hit.1 >= best - margin)
                .map(|hit| hit.0)
                .collect()
        }
    };
    Ok(Found { hits, passed })
}

/// The keys of the Nodes whose title the question names, in the World's order. A title is named when it appears in the
/// question, ignoring case, as whole words.
pub(crate) fn titled_keys(world: &WorldFolder, question: &Question) -> Vec<String> {
    let text = question.text.to_lowercase();
    world
        .facts
        .nodes
        .iter()
        .filter(|node| named(&text, &node.title.to_lowercase()))
        .map(|node| node.key.clone())
        .collect()
}

/// The keys of the candidates for the context, best first, each once: the Nodes `named` in the question
/// (`Retrieval::titles`), with those one Edge from them next (`Retrieval::near`), then the `hits` that pass the cutoff,
/// then those the Edges lead to (`Retrieval::edges`) from the hits, or from the named Nodes and the hits
/// (`Retrieval::from_named`).
pub(crate) fn candidates(
    world: &WorldFolder,
    retrieval: &Retrieval,
    named: &[String],
    hits: &[String],
) -> Vec<String> {
    let mut ranked: Vec<String> = Vec::new();
    if retrieval.titles {
        ranked.extend(named.iter().cloned());
    }
    if retrieval.near {
        ranked.extend(two_steps(world, named, 1));
    }
    ranked.extend(hits.iter().cloned());
    if retrieval.edges {
        let from: Vec<String> = if retrieval.from_named {
            named.iter().chain(hits).cloned().collect()
        } else {
            hits.to_vec()
        };
        ranked.extend(two_steps(world, &from, retrieval.edge_steps));
    }
    let mut seen = HashSet::new();
    ranked.retain(|key| seen.insert(key.clone()));
    ranked
}

/// Whether `title` (lower case, not empty) appears in `text` (lower case) as whole words.
fn named(text: &str, title: &str) -> bool {
    !title.is_empty()
        && text.match_indices(title).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + title.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
}

/// The keys of the Nodes two Edges out from `from`: first those one Edge out, in the order of the World's Edges, then
/// those two out, from the first step's Nodes in the same order. An Edge is followed both ways. `from` and repeats are
/// left out.
pub(crate) fn two_steps(world: &WorldFolder, from: &[String], steps: usize) -> Vec<String> {
    let mut seen: HashSet<String> = from.iter().cloned().collect();
    let mut out = Vec::new();
    let mut frontier: Vec<String> = from.to_vec();
    for _ in 0..steps {
        let mut next = Vec::new();
        for key in &frontier {
            for edge in &world.facts.edges {
                let other = if edge.source == *key {
                    &edge.target
                } else if edge.target == *key {
                    &edge.source
                } else {
                    continue;
                };
                if seen.insert(other.clone()) {
                    out.push(other.clone());
                    next.push(other.clone());
                }
            }
        }
        frontier = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A named Node `inn`, its keeper, the keeper's sister, and a hit `road` that leads to `mill`.
    fn world() -> WorldFolder {
        let nodes: Vec<_> = ["inn", "keeper", "sister", "road", "mill"]
            .iter()
            .map(|key| json!({ "key": key, "title": key, "labels": ["Person"], "hook": key }))
            .collect();
        let edge =
            |from: &str, to: &str| json!({ "source": from, "target": to, "predicate": "knows" });
        WorldFolder {
            facts: serde_json::from_value(json!({
                "name": "Case",
                "nodes": nodes,
                "edges": [edge("keeper", "inn"), edge("sister", "keeper"), edge("road", "mill")],
            }))
            .unwrap(),
            questions: Vec::new(),
            name: "case".into(),
            facts_hash: String::new(),
            unknown_knowers: Vec::new(),
        }
    }

    fn ranked(parts: &str) -> Vec<String> {
        let retrieval = Retrieval::parse(parts).unwrap();
        candidates(&world(), &retrieval, &["inn".into()], &["road".into()])
    }

    #[test]
    fn edges_alone_are_followed_from_the_hits_only() {
        assert_eq!(ranked("titles+edges"), ["inn", "road", "mill"]);
    }

    #[test]
    fn edges_named_follows_from_named_nodes_too_one_step_before_two() {
        assert_eq!(
            ranked("titles+edges-named"),
            ["inn", "road", "keeper", "mill", "sister"]
        );
    }

    #[test]
    fn near_puts_the_neighbours_of_named_nodes_before_the_hits() {
        assert_eq!(
            ranked("titles+near+edges-named"),
            ["inn", "keeper", "road", "mill", "sister"]
        );
    }
}
