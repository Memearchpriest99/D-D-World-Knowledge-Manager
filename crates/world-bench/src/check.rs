//! Checks a World folder against the writing rules of ADR 0033 before a run is spent on it. Needs no AI and no GPU.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

use world_engine::{pinned_context, ModelTiers};

use crate::answering::Answering;
use crate::build::{self, Expect, ExpectedAction, ASK_OPTIONS, BUILDING};
use crate::conversation::{self, ASKS, FOLLOW_UPS, MESSAGES, TASKS_PER_KIND};
use crate::lore::lore_entries;
use crate::prompt::Variant;
use crate::prompt::{self, Prompt};
use crate::score;
use crate::wording::Wording;
use crate::world::{self, expect_keys, Question, SizeClass, WorldFolder};
use crate::BenchError;

/// The question types and how many of each a World of 300, 700 and 1,500 Nodes has (ADR 0033). The 300-Node World has five
/// more `secret` questions than that table says: ones on who knows a fact and whether they hide it (ADR 0034).
const TYPE_COUNTS: [(&str, [usize; 3]); 9] = [
    ("direct", [3, 7, 15]),
    ("relationship", [4, 9, 20]),
    ("chain", [6, 14, 30]),
    ("time", [5, 12, 25]),
    ("list", [3, 7, 15]),
    ("rumor", [2, 5, 10]),
    ("secret", [8, 7, 15]),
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
    /// Every question, in file order, with or without problems. Not the skipped ones.
    pub questions: Vec<Review>,
    /// How many questions are skipped (`Question::skipped`): no problems, and not in `questions`, but counted for the
    /// mix of types all the same.
    pub skipped: usize,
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
    let ids = world::generate(&world, &world_file)?;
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
        let pinned = pinned_context(&world_file, usize::MAX)?;
        let question = Question {
            id: String::new(),
            kind: String::new(),
            secrets: None,
            text: String::new(),
            facts: Vec::new(),
            cite: Vec::new(),
            needs: None,
            forbidden: Vec::new(),
            answerable: true,
            expect: None,
            dm_knows: None,
            follow_ups: None,
        };
        prompt::build(
            &world_file,
            &ids,
            &pinned,
            &keys,
            &question,
            Wording::Current,
            Variant::NONE,
            Answering::default(),
            &[],
        )?
        .given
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
    for reason in task_counts(&world) {
        problems.push(Problem {
            question: None,
            reason,
        });
    }
    for reason in &world.known_by_problems {
        problems.push(Problem {
            question: None,
            reason: reason.clone(),
        });
    }
    let mut questions = Vec::new();
    let mut skipped = 0;
    let repeated = world.repeated_ids();
    for (place, question) in world.questions.iter().enumerate() {
        if question.skipped() {
            skipped += 1;
            continue;
        }
        let mut reasons = Vec::new();
        if repeated.contains(&place) {
            reasons.push("another question has the same id".to_string());
        }
        reasons.extend(unknown_type(question));
        reasons.extend(gives_itself_away(question));
        reasons.extend(yes_or_no(question));
        reasons.extend(too_many_nodes(question, rules_size));
        reasons.extend(bad_task(&world, question));
        reasons.extend(bad_script(question));
        let unknown = world.unknown_keys(question);
        for key in &unknown {
            reasons.push(format!("it names {key}, and no Node has that key"));
        }
        // Without all its Nodes there is no prompt to check.
        if unknown.is_empty() {
            let asked = whole_script(question);
            for &(context_length, rules_budget) in &limits {
                let pinned = pinned_context(&world_file, rules_budget)?;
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
                let prompt = prompt::build(
                    &world_file,
                    &ids,
                    &pinned,
                    &context,
                    &asked,
                    Wording::Current,
                    Variant::NONE,
                    Answering::default(),
                    &[],
                )?;
                let citable: Vec<&str> = prompt
                    .citable
                    .iter()
                    .filter_map(|id| ids.key(*id))
                    .collect();
                reasons.extend(untold_facts(question, &prompt.given, &everything));
                reasons.extend(uncitable(question, &citable));
                reasons.extend(untold_nodes(question, &citable));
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
                    entry: lore_entries(&world_file, &[id], &[], false)?.text,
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
        skipped,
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

/// One reason per kind of multi-step building task of which the World has some, but not TASKS_PER_KIND:
/// `type building-asks: 3 tasks, not 10`. None for a World without a size class (a fixture).
fn task_counts(world: &WorldFolder) -> Vec<String> {
    if world.facts.size_class.is_none() {
        return Vec::new();
    }
    [ASKS, FOLLOW_UPS]
        .iter()
        .filter_map(|kind| {
            let have = world.questions.iter().filter(|q| q.kind == *kind).count();
            (have != 0 && have != TASKS_PER_KIND)
                .then(|| format!("type {kind}: {have} tasks, not {TASKS_PER_KIND}"))
        })
        .collect()
}

/// The question with everything the DM may say in it as its text, which is what must fit the context. The model's
/// replies are not known before a run, so they are not in it.
fn whole_script(question: &Question) -> Question {
    let answers = question.dm_knows.iter().flatten().map(|k| &k.answer);
    let messages = question.follow_ups.iter().flatten();
    let mut whole = question.clone();
    for message in answers.chain(messages) {
        whole.text = format!("{}\n\n{message}", whole.text);
    }
    whole
}

/// The reason when the question's type is neither in TYPE_COUNTS nor a building task's; it names the type. Checked on every World.
fn unknown_type(question: &Question) -> Option<String> {
    let known =
        is_task_type(&question.kind) || TYPE_COUNTS.iter().any(|(kind, _)| *kind == question.kind);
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

/// The reason, which contains `yes/no`, when the question can be answered with yes or no. None for a building task (`is_task`): a
/// request may be put as "Can you ...?". Either:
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
    if is_task(question) {
        return None;
    }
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

/// Why the required facts cannot be checked in a reply to this prompt. Nothing for an unanswerable question or a
/// building task (`is_task`).
///
/// - An answerable question without a required fact, or with a fact that has no spelling: one reason, which
///   contains `no required fact`.
/// - Each required fact with none of its spellings in `given`, one reason each, naming its first spelling:
///   `<spelling> is not in the World's facts` when `everything` lacks it too, else
///   `<spelling> is not in the Facts supplied context`.
///
/// Compared as scoring does (`score::searchable`, `score::states`). A count (`score::is_count`) is not looked for.
fn untold_facts(question: &Question, given: &str, everything: &str) -> Vec<String> {
    if !question.answerable || is_task(question) {
        return Vec::new();
    }
    if question.facts.is_empty() || question.facts.iter().any(|group| group.is_empty()) {
        return vec!["the question has no required fact, or one with no spelling".to_string()];
    }
    let given = score::searchable(given);
    let everything = score::searchable(everything);
    let mut reasons = Vec::new();
    for group in &question.facts {
        if score::is_count(question, group) || score::states(&given, group) {
            continue;
        }
        let place = if score::states(&everything, group) {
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

/// Whether the rules for building tasks hold in place of those about an answer: `yes_or_no` and `untold_facts` find
/// nothing then. True with either of the two that go together, so that a task that lacks one has that one problem.
fn is_task(question: &Question) -> bool {
    is_task_type(&question.kind) || question.expect.is_some()
}

/// Whether this is the type of a building task: BUILDING, or a multi-step one's.
fn is_task_type(kind: &str) -> bool {
    [BUILDING, ASKS, FOLLOW_UPS].contains(&kind)
}

/// What is wrong with the script of a multi-step building task, in this order. Nothing for a question without `dmKnows`
/// and `followUps` that is of another type.
///
/// - `dmKnows` and the type `building-asks` do not go together, or `followUps` and `building-follow-ups` do not:
///   `<type> needs <field>`, or `<field> is only for the type <type>`.
/// - `Expect::Ask`: `a multi-step task expects the final changes, not an Ask`.
/// - A number of the DM's messages outside `conversation::MESSAGES`: `the DM sends two to four messages, and this task
///   has <n>`. A blank one: `the DM has a blank message`.
/// - `dmKnows` without an entry: `the DM knows nothing`. Per entry: a blank answer, `the DM has a blank message`; no
///   word in `about`, or a blank one, `the answer "<answer>" has no word to match a question by`; a value without a
///   spelling, `the answer "<answer>" has a value with no spelling`; a value the answer does not state, so that it
///   would never count as told, `the answer "<answer>" does not state <spelling>`; and one the request states, so that
///   it is not missing, `the request already states <spelling>`.
fn bad_script(question: &Question) -> Vec<String> {
    let mut reasons = Vec::new();
    for (kind, field, given) in [
        (ASKS, "dmKnows", question.dm_knows.is_some()),
        (FOLLOW_UPS, "followUps", question.follow_ups.is_some()),
    ] {
        match (question.kind == kind, given) {
            (true, false) => reasons.push(format!("{kind} needs {field}")),
            (false, true) => reasons.push(format!("{field} is only for the type {kind}")),
            _ => {}
        }
    }
    let scripted = question.dm_knows.is_some() || question.follow_ups.is_some();
    if scripted && matches!(question.expect, Some(Expect::Ask(_))) {
        reasons.push("a multi-step task expects the final changes, not an Ask".to_string());
    }
    let blank = "the DM has a blank message";
    if let Some(messages) = &question.follow_ups {
        let sent = messages.len() + 1;
        if !MESSAGES.contains(&sent) {
            reasons.push(format!(
                "the DM sends two to four messages, and this task has {sent}"
            ));
        }
        if messages.iter().any(|m| m.trim().is_empty()) {
            reasons.push(blank.to_string());
        }
    }
    let Some(known) = &question.dm_knows else {
        return reasons;
    };
    if known.is_empty() {
        reasons.push("the DM knows nothing".to_string());
    }
    let request = score::searchable(&question.text);
    for conversation::DmAnswer {
        answer,
        about,
        values,
    } in known
    {
        if answer.trim().is_empty() {
            reasons.push(blank.to_string());
        }
        if about.is_empty() || about.iter().any(|word| word.trim().is_empty()) {
            reasons.push(format!(
                "the answer \"{answer}\" has no word to match a question by"
            ));
        }
        for value in values {
            let Some(first) = value.first() else {
                reasons.push(format!(
                    "the answer \"{answer}\" has a value with no spelling"
                ));
                continue;
            };
            if !score::states(&score::searchable(answer), value) {
                reasons.push(format!("the answer \"{answer}\" does not state {first}"));
            }
            if score::states(&request, value) {
                reasons.push(format!("the request already states {first}"));
            }
        }
    }
    reasons
}

/// What is wrong with a building task whatever its prompt, in this order. Nothing for a question of another type without
/// `expect`.
///
/// - A building task's type (`is_task_type`) without `expect`: `a building task needs expect`, and `expect` with another type:
///   `expect is only for the type building`. Either is the only reason.
/// - `facts` or `forbidden` is not empty, or `answerable` is false:
///   `a building task has expect in place of facts, forbidden and answerable`.
/// - The World has a size class other than 300, or is the control:
///   `building tasks belong on the 300-Node World only` (ADR 0033). A multi-step task may also be on the 700-Node World:
///   `multi-step building tasks belong on the 300 and 700-Node Worlds only`.
/// - `Expect::Actions` without an action: `expect has no action`. More than `build::MAX_ACTIONS`:
///   `expect has <n> actions, and a reply has at most 6`.
/// - A createNode's `key` that is a Node's, or that an earlier createNode of the list has:
///   `the key <key> of the new Node is taken`.
/// - An editEdge, endEdge or reverseEdge, both of whose ends are Nodes, with no such Edge in `facts.json`:
///   `no Edge goes from <source> to <target>`.
/// - `Expect::Ask` with a number of options outside `build::ASK_OPTIONS`:
///   `an Ask has two to four options, and expect has <n>`. An option without a spelling:
///   `expect has an option with no spelling`.
///
/// A key that no Node has is not reported here: `WorldFolder::unknown_keys` finds it.
fn bad_task(world: &WorldFolder, question: &Question) -> Vec<String> {
    if !is_task(question) {
        return Vec::new();
    }
    let Some(expect) = &question.expect else {
        return vec!["a building task needs expect".to_string()];
    };
    if !is_task_type(&question.kind) {
        return vec!["expect is only for the type building".to_string()];
    }
    let mut reasons = Vec::new();
    if !question.facts.is_empty() || !question.forbidden.is_empty() || !question.answerable {
        reasons.push(
            "a building task has expect in place of facts, forbidden and answerable".to_string(),
        );
    }
    // A World without a size class (a fixture) is not held to it.
    let multi_step = question.kind != BUILDING;
    let right_size = match world.facts.size_class {
        None | Some(SizeClass::Nodes300) => true,
        Some(SizeClass::Nodes700) => multi_step,
        Some(SizeClass::Nodes1500) => false,
    };
    if !right_size || world.facts.control {
        reasons.push(if multi_step {
            "multi-step building tasks belong on the 300 and 700-Node Worlds only".to_string()
        } else {
            "building tasks belong on the 300-Node World only".to_string()
        });
    }
    let existing = |key: &str| world.facts.nodes.iter().any(|n| n.key == key);
    match expect {
        Expect::Actions(actions) => {
            let most = build::MAX_ACTIONS;
            if actions.is_empty() {
                reasons.push("expect has no action".to_string());
            } else if actions.len() > most {
                reasons.push(format!(
                    "expect has {} actions, and a reply has at most {most}",
                    actions.len()
                ));
            }
            let mut created: Vec<&str> = Vec::new();
            for action in actions {
                match action {
                    ExpectedAction::CreateNode { key: Some(key), .. } => {
                        if existing(key) || created.contains(&key.as_str()) {
                            reasons.push(format!("the key {key} of the new Node is taken"));
                        }
                        created.push(key.as_str());
                    }
                    ExpectedAction::EditEdge { source, target }
                    | ExpectedAction::EndEdge { source, target }
                    | ExpectedAction::ReverseEdge { source, target } => {
                        let both = existing(source) && existing(target);
                        let edge = world
                            .facts
                            .edges
                            .iter()
                            .any(|e| e.source == *source && e.target == *target);
                        if both && !edge {
                            reasons.push(format!("no Edge goes from {source} to {target}"));
                        }
                    }
                    _ => {}
                }
            }
        }
        Expect::Ask(options) => {
            if !ASK_OPTIONS.contains(&options.len()) {
                reasons.push(format!(
                    "an Ask has two to four options, and expect has {}",
                    options.len()
                ));
            }
            if options.iter().any(|option| option.is_empty()) {
                reasons.push("expect has an option with no spelling".to_string());
            }
        }
    }
    reasons
}

/// One reason per existing Node that `expect` names (`node`, `inside`, `source`, `target`) and that is not in `citable`,
/// each once, in the order of `expect`:
/// `<key> cannot be used: the Facts supplied context does not name it`. The model would have to guess its id.
fn untold_nodes(question: &Question, citable: &[&str]) -> Vec<String> {
    let Some(Expect::Actions(actions)) = &question.expect else {
        return Vec::new();
    };
    // Only called when every key is a Node's, so `expect_keys` names the existing Nodes alone.
    let mut reasons: Vec<String> = Vec::new();
    for key in expect_keys(actions) {
        let line = format!("{key} cannot be used: the Facts supplied context does not name it");
        if !citable.contains(&key) && !reasons.contains(&line) {
            reasons.push(line);
        }
    }
    reasons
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
/// q001 (relationship)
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
/// by `, `, and each is left out when empty. A building task has `Request:` in place of `Question:`, and in place of the
/// `Fact:` lines one `Expect: <expected action>` per action (its Display), or one `Expect an option: Vare / the city` per
/// option of an Ask. A multi-step one has, after the request, one `Then: <message>` per follow-up, or one
/// `When asked about where / lives: In Vare. (value: Vare)` per answer. The `NeededNode::entry` texts follow, one after another.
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
        match self.skipped {
            0 => {}
            1 => writeln!(
                f,
                "Skipped 1 secret question marked as asked with secrets off."
            )?,
            n => writeln!(
                f,
                "Skipped {n} secret questions marked as asked with secrets off."
            )?,
        }
        for review in &self.questions {
            let q = &review.question;
            writeln!(f)?;
            writeln!(f, "{} ({})", q.id, q.kind)?;
            match &q.expect {
                Some(expect) => {
                    writeln!(f, "Request: {}", q.text)?;
                    for message in q.follow_ups.iter().flatten() {
                        writeln!(f, "Then: {message}")?;
                    }
                    for known in q.dm_knows.iter().flatten() {
                        write!(
                            f,
                            "When asked about {}: {}",
                            known.about.join(" / "),
                            known.answer
                        )?;
                        for value in &known.values {
                            write!(f, " (value: {})", value.join(" / "))?;
                        }
                        writeln!(f)?;
                    }
                    match expect {
                        Expect::Actions(actions) => {
                            for action in actions {
                                writeln!(f, "Expect: {action}")?;
                            }
                        }
                        Expect::Ask(options) => {
                            for option in options {
                                writeln!(f, "Expect an option: {}", option.join(" / "))?;
                            }
                        }
                    }
                }
                None => {
                    writeln!(f, "Question: {}", q.text)?;
                    if q.answerable {
                        for group in &q.facts {
                            writeln!(f, "Fact: {}", group.join(" / "))?;
                        }
                    } else {
                        writeln!(f, "Answer: none, the model must refuse")?;
                    }
                }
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
