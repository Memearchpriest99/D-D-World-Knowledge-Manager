//! Checks a World folder against the writing rules of ADR 0033 before a run is spent on it. Needs no AI and no GPU.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

use world_engine::{pinned_context, ModelTiers};

use crate::lore::lore_entries;
use crate::prompt::{self, Prompt};
use crate::score;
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
fn type_counts(size: SizeClass, questions: &[Question]) -> Vec<String> {
    let column = match size {
        SizeClass::Nodes300 => 0,
        SizeClass::Nodes700 => 1,
        SizeClass::Nodes1500 => 2,
    };
    TYPE_COUNTS
        .iter()
        .filter_map(|(kind, counts)| {
            let have = questions.iter().filter(|q| q.kind == *kind).count();
            let want = counts[column];
            (have != want).then(|| format!("type {kind}: {have} questions, not {want}"))
        })
        .collect()
}

/// The reason when the question's type is not in TYPE_COUNTS; it names the type. Checked on every World.
fn unknown_type(question: &Question) -> Option<String> {
    let known = TYPE_COUNTS.iter().any(|(kind, _)| *kind == question.kind);
    (!known).then(|| format!("type {} is not an ADR 0033 question type", question.kind))
}

/// The reason when the question's text holds an accepted spelling of one of its required facts:
/// `the question contains its own answer: <spelling>`. One reason, for the first such spelling.
///
/// Compared as scoring compares a reply (`score::normal`, `score::has_word`): whole words, ignoring case.
fn gives_itself_away(question: &Question) -> Option<String> {
    let text = score::normal(&question.text);
    question
        .facts
        .iter()
        .flatten()
        .find(|spelling| score::has_word(&text, &score::normal(spelling.as_str())))
        .map(|spelling| format!("the question contains its own answer: {spelling}"))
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
fn yes_or_no(question: &Question) -> Option<String> {
    let answer_is_yes_or_no = question
        .facts
        .iter()
        .flatten()
        .any(|spelling| matches!(score::normal(spelling.as_str()).as_str(), "yes" | "no"));
    let opens_yes_or_no = question.text.split(['.', '?', '!']).any(|sentence| {
        let mut asked_a_question_word = false;
        for clause in sentence.split([',', ';', ':']) {
            let words = clause_words(clause);
            let Some(first) = words.first() else {
                continue;
            };
            let opens = YES_NO_OPENERS.contains(&first.as_str()) || first.ends_with("n't");
            if opens && !asked_a_question_word {
                return true;
            }
            asked_a_question_word |= words.iter().any(|w| QUESTION_WORDS.contains(&w.as_str()));
        }
        false
    });
    (answer_is_yes_or_no || opens_yes_or_no)
        .then(|| "a yes/no question: a reply of yes or no would answer it".to_string())
}

/// The words of a clause, lower case, with the punctuation at their ends taken off.
fn clause_words(clause: &str) -> Vec<String> {
    score::normal(clause)
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')
                .to_string()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// The words that open a yes/no question (ignoring the `n't` contractions, checked apart).
const YES_NO_OPENERS: &[&str] = &[
    "am", "is", "are", "was", "were", "do", "does", "did", "has", "have", "had", "can", "could",
    "will", "would", "shall", "should", "may", "might", "must",
];

/// The words that make a clause a wh-question, which a yes/no opener after them does not make yes/no.
const QUESTION_WORDS: &[&str] = &["who", "whom", "whose", "what", "which", "how", "why"];

/// The reason when a 300-Node World's question needs more than `embeddings::CONTEXT_NODES` different Nodes
/// (`prompt::needed_entries` with nothing pinned; a World Rule counts). It gives the number needed. None on any
/// other `size`, or without one.
fn too_many_nodes(question: &Question, size: Option<SizeClass>) -> Option<String> {
    if size != Some(SizeClass::Nodes300) {
        return None;
    }
    let needed = prompt::needed_entries(question, &[]).len();
    let most = embeddings::CONTEXT_NODES;
    (needed > most).then(|| {
        format!("it needs {needed} Nodes, and a 300-Node World's question may need at most {most}")
    })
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
fn untold_facts(question: &Question, given: &str, everything: &str) -> Vec<String> {
    if !question.answerable {
        return Vec::new();
    }
    if question.facts.is_empty() || question.facts.iter().any(|group| group.is_empty()) {
        return vec!["the question has no required fact, or one with no spelling".to_string()];
    }
    let given = score::normal(&score::strip_markers(given));
    let everything = score::normal(&score::strip_markers(everything));
    let mut reasons = Vec::new();
    for group in &question.facts {
        // A count is worked out, not stated, so a list's digits are not looked for.
        let is_count = question.kind == "list"
            && group
                .iter()
                .any(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()));
        if is_count {
            continue;
        }
        let said_in = |text: &str| {
            group
                .iter()
                .any(|s| score::has_word(text, &score::normal(s)))
        };
        if said_in(&given) {
            continue;
        }
        let place = if said_in(&everything) {
            "is not in the Facts supplied context"
        } else {
            "is not in the World's facts"
        };
        reasons.push(format!("{} {place}", group[0]));
    }
    reasons
}

/// One reason per `cite` key not in `citable` (the keys of the Nodes the prompt names):
/// `<key> cannot be cited: the Facts supplied context does not name it`.
fn uncitable(question: &Question, citable: &[&str]) -> Vec<String> {
    question
        .cite
        .iter()
        .filter(|key| !citable.contains(&key.as_str()))
        .map(|key| format!("{key} cannot be cited: the Facts supplied context does not name it"))
        .collect()
}

/// The reason when `prompt.tokens()`, which includes room for the reply, is more than `context_length`:
/// `the needed Nodes do not fit a context of <context_length> tokens`. It does not give the prompt's own size,
/// which differs between tiers and would report one problem twice.
fn does_not_fit(prompt: &Prompt, context_length: usize) -> Option<String> {
    (prompt.tokens() > context_length)
        .then(|| format!("the needed Nodes do not fit a context of {context_length} tokens"))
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
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.problems.len() {
            0 => writeln!(f, "World {}: no problems", self.world)?,
            1 => writeln!(f, "World {}: 1 problem", self.world)?,
            n => writeln!(f, "World {}: {n} problems", self.world)?,
        }
        for problem in &self.problems {
            match &problem.question {
                Some(id) => writeln!(f, "- {id}: {}", problem.reason)?,
                None => writeln!(f, "- {}", problem.reason)?,
            }
        }
        for review in &self.questions {
            let q = &review.question;
            let secrets = if q.secrets { "on" } else { "off" };
            writeln!(f)?;
            writeln!(f, "{} ({}, secrets {secrets})", q.id, q.kind)?;
            writeln!(f, "Question: {}", q.text)?;
            if q.answerable {
                for group in &q.facts {
                    writeln!(f, "Fact: {}", group.join(" / "))?;
                }
            } else {
                writeln!(f, "Answer: none, the model must refuse")?;
            }
            for value in &q.forbidden {
                writeln!(f, "Wrong value: {value}")?;
            }
            if !q.cite.is_empty() {
                writeln!(f, "Cite: {}", q.cite.join(", "))?;
            }
            let needed = q.needed();
            if !needed.is_empty() {
                writeln!(f, "Needs: {}", needed.join(", "))?;
            }
            for node in &review.needed {
                writeln!(f, "{}", node.entry)?;
            }
        }
        Ok(())
    }
}
