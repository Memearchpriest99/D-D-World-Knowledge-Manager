//! Checks a World folder against the writing rules of ADR 0033 before a run is spent on it. Needs no AI and no GPU.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

use world_engine::{pinned_context, ModelTiers};

use crate::lore::lore_entries;
use crate::prompt::{self, Prompt};
use crate::world::{self, Question, SizeClass};
use crate::BenchError;

/// The question types and how many of each a World of 300, 700 and 1,500 Nodes has (ADR 0033).
const TYPE_COUNTS: [(&str, [usize; 3]); 9] = [
    ("direct", [3, 7, 15]),
    ("relationship", [4, 9, 20]),
    ("chain", [6, 14, 30]),
    ("time", [5, 12, 25]),
    ("list", [3, 7, 15]),
    ("rumor", [2, 5, 10]),
    ("secret", [3, 7, 15]),
    ("unanswerable", [4, 9, 20]),
    ("membership", [4, 9, 20]),
];

/// One mistake in a World folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The question's id. None when the problem is the World's: its count of a question type.
    pub question: Option<String>,
    pub reason: String,
}

/// A Node a question needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NeededNode {
    pub key: String,
    /// Its lore entry as the model gets it, under the question's secrets setting.
    pub entry: String,
}

/// A question as a reviewing agent sees it: with its required facts and wrong values, and the Nodes it needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    pub question: Question,
    /// In the order of `Question::needed`, each once. A key no Node has is left out: it is a Problem.
    pub needed: Vec<NeededNode>,
}

/// What `check` found.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// The World folder's name.
    pub world: String,
    /// The World's own problems first, then each question's in file order. Empty when the World is ready to run.
    pub problems: Vec<Problem>,
    /// Every question, in file order, with or without problems.
    pub questions: Vec<Review>,
}

/// Checks the World `folder` for a run on any of `tiers`, and reports every problem at once.
///
/// The rules are the functions below. Those about the prompt hold for every tier in the file, as tiers differ in
/// context length and in how many World Rules they pin; a problem on several tiers is reported once.
///
/// Fails, as `run` does, when no World can be made from the folder: a file that cannot be read, two Nodes with one
/// key, an Edge to an unknown key, a date the engine refuses. Writes nothing to `folder`: the World file is
/// generated in a temporary folder that is gone afterwards.
pub fn check(folder: &Path, tiers: &ModelTiers) -> Result<Check, BenchError> {
    let world = world::read(folder)?;
    let temp_error = |e| BenchError::Io(std::env::temp_dir(), e);
    let dir = tempfile::tempdir().map_err(temp_error)?;
    let world_file = dir.path().join("check.world");
    let ids = world::generate(&world.facts, &world_file)?;
    // What the prompt depends on in a tier: the context length and the World Rules budget.
    let limits: BTreeSet<(usize, usize)> = tiers
        .backends
        .iter()
        .flat_map(|b| &b.tiers)
        .map(|t| (t.context_length as usize, t.pinned_rules_tokens as usize))
        .collect();
    let rules_size = match (world.facts.size_class, world.facts.control) {
        (Some(_), true) => Some(SizeClass::Nodes300),
        (size, _) => size,
    };
    // Everything the World holds, to tell a wrong fact from one the question's Nodes do not give.
    let everything = {
        let keys: Vec<String> = world.facts.nodes.iter().map(|n| n.key.clone()).collect();
        let pinned = pinned_context(&world_file, true, usize::MAX)?;
        let question = Question {
            id: String::new(),
            kind: String::new(),
            secrets: true,
            text: String::new(),
            facts: Vec::new(),
            cite: Vec::new(),
            needs: None,
            forbidden: Vec::new(),
            answerable: true,
        };
        prompt::build(&world_file, &ids, &pinned, &keys, &question)?.given
    };

    let mut problems: Vec<Problem> = Vec::new();
    if let Some(size) = rules_size {
        for reason in type_counts(size, &world.questions) {
            problems.push(Problem {
                question: None,
                reason,
            });
        }
    }
    let mut questions = Vec::new();
    for question in &world.questions {
        let mut reasons = Vec::new();
        reasons.extend(unknown_type(question));
        reasons.extend(gives_itself_away(question));
        reasons.extend(yes_or_no(question));
        reasons.extend(too_many_nodes(question, rules_size));
        let unknown = world.unknown_keys(question);
        for key in &unknown {
            reasons.push(format!("it names {key}, and no Node has that key"));
        }
        // Without all its Nodes there is no prompt to check.
        if unknown.is_empty() {
            for &(context_length, rules_budget) in &limits {
                let pinned = pinned_context(&world_file, question.secrets, rules_budget)?;
                let pinned_keys: Vec<String> = pinned
                    .ids()
                    .into_iter()
                    .filter_map(|id| ids.key(id))
                    .map(str::to_string)
                    .collect();
                // The needed Nodes only: a distractor that happens to hold the answer does not make it told.
                let context: Vec<String> = prompt::needed_entries(question, &pinned_keys)
                    .into_iter()
                    .map(str::to_string)
                    .collect();
                let prompt = prompt::build(&world_file, &ids, &pinned, &context, question)?;
                let citable: Vec<&str> = prompt
                    .citable
                    .iter()
                    .filter_map(|id| ids.key(*id))
                    .collect();
                reasons.extend(untold_facts(question, &prompt.given, &everything));
                reasons.extend(uncitable(question, &citable));
                reasons.extend(does_not_fit(&prompt, context_length));
            }
        }
        let mut reported = BTreeSet::new();
        for reason in reasons {
            if reported.insert(reason.clone()) {
                problems.push(Problem {
                    question: Some(question.id.clone()),
                    reason,
                });
            }
        }

        let mut needed = Vec::new();
        for key in prompt::needed_entries(question, &[]) {
            if let Some(id) = ids.id(key) {
                needed.push(NeededNode {
                    key: key.to_string(),
                    entry: lore_entries(&world_file, &[id], question.secrets)?.text,
                });
            }
        }
        questions.push(Review {
            question: question.clone(),
            needed,
        });
    }
    Ok(Check {
        world: world.name,
        problems,
        questions,
    })
}

/// One reason per type whose number of questions is not the one in TYPE_COUNTS for `size`, in table order. It
/// names the type, how many there are and how many there should be:
/// `type time: 4 questions, not 5`.
///
/// `size` is already 300 for the control, which is asked the 300-Node World's questions.
fn type_counts(_size: SizeClass, _questions: &[Question]) -> Vec<String> {
    todo!("ticket 04; look the counts up in {TYPE_COUNTS:?}")
}

/// The reason when the question's type is not in TYPE_COUNTS; it names the type. Checked on every World.
fn unknown_type(_question: &Question) -> Option<String> {
    todo!("ticket 04")
}

/// The reason when the question's text holds an accepted spelling of one of its required facts:
/// `the question contains its own answer: <spelling>`. One reason, for the first such spelling.
///
/// Compared as scoring compares a reply (`score::normal`, `score::has_word`): whole words, ignoring case.
fn gives_itself_away(_question: &Question) -> Option<String> {
    todo!("ticket 04")
}

/// The reason, which contains `yes/no`, when the question can be answered with yes or no. Either:
///
/// - an accepted spelling of a required fact is just "yes" or "no" (ignoring case), or
/// - a clause of the text opens with one of: am is are was were do does did has have had can could will would
///   shall should may might must, or its contraction with n't (isn't, didn't, can't, won't, ...; straight or
///   curly apostrophe), and no earlier clause of the same sentence has one of the words who whom whose what which
///   how why.
///
/// A sentence ends at `.`, `?`, `!`; clauses are split at `,`, `;`, `:`. So "In 405, was Tam a pilot?" is refused,
/// and "Which members, if any, are pilots?" is not. "when" and "where" do not count as question words here, as
/// they also open a side clause: "When the war ended, had Harrow won?" is refused.
fn yes_or_no(_question: &Question) -> Option<String> {
    todo!("ticket 04")
}

/// The reason when a 300-Node World's question needs more than `embeddings::CONTEXT_NODES` different Nodes
/// (`prompt::needed_entries` with nothing pinned; a World Rule counts). It gives the number needed. None on any
/// other `size`, or without one.
fn too_many_nodes(_question: &Question, _size: Option<SizeClass>) -> Option<String> {
    todo!("ticket 04")
}

/// Why the required facts cannot be checked in a reply to this prompt. Nothing for an unanswerable question.
///
/// - An answerable question without a required fact, or with a fact that has no spelling: one reason, which
///   contains `no required fact`.
/// - Each required fact with none of its spellings in `given`, one reason each, naming its first spelling:
///   `<spelling> is not in the World's facts` when `everything` lacks it too, else
///   `<spelling> is not in the Facts supplied context`.
///
/// Compared as scoring does: `score::strip_markers` on `given` and `everything` first, so a Node's id is never read
/// as a fact, then `score::normal` and `score::has_word`.
///
/// A count is worked out, not stated, so in a `list` question a fact with a spelling of digits only (such as
/// `["two", "2"]`) is not looked for.
fn untold_facts(_question: &Question, _given: &str, _everything: &str) -> Vec<String> {
    todo!("ticket 04")
}

/// One reason per `cite` key not in `citable` (the keys of the Nodes the prompt names):
/// `<key> cannot be cited: the Facts supplied context does not name it`.
fn uncitable(_question: &Question, _citable: &[&str]) -> Vec<String> {
    todo!("ticket 04")
}

/// The reason when `prompt.tokens()`, which includes room for the reply, is more than `context_length`:
/// `the needed Nodes do not fit a context of <context_length> tokens`. It does not give the prompt's own size,
/// which differs between tiers and would report one problem twice.
fn does_not_fit(prompt: &Prompt, _context_length: usize) -> Option<String> {
    todo!("ticket 04; the prompt takes {} tokens", prompt.tokens())
}

/// The review sheet. First the problems, then every question in order, with a blank line before each:
///
/// ```text
/// World tiny: 2 problems
/// - type time: 4 questions, not 5
/// - q001: the question contains its own answer: Ilse
///
/// q001 (relationship, secrets off)
/// Question: Who rules Vare?
/// Fact: Queen Ilse / Ilse
/// Wrong value: Aldric
/// Cite: ilse
/// Needs: ilse
/// [3] Queen Ilse (Person)
/// Hook: ...
/// ```
///
/// The heading says `no problems` when there are none, and `1 problem` for one. There is one `Fact:` line per required fact, with its
/// spellings joined by ` / `, and one `Wrong value:` line per `forbidden` value. An unanswerable question has the
/// line `Answer: none, the model must refuse` in place of the `Fact:` lines. `Cite:` and `Needs:` list keys joined
/// by `, `, and each is left out when empty. The `NeededNode::entry` texts follow, one after another.
impl fmt::Display for Check {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!("ticket 04")
    }
}
