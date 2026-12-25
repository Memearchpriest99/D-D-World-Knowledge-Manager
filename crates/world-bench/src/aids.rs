//! Opt-in changes to the building tasks, tested one at a time against the default (`--aids`). Each is off unless its name
//! is given, and then only in the building tasks; the default prompt, schema and records are as they were without them.

use serde::{Deserialize, Serialize};

/// One opt-in change to how a building task is asked or answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Aid {
    /// The ids the reply may give (`found`, `from`, `to`, `node`, `inside`) are only those of the entries in the prompt.
    /// A title of a Node the same reply creates stays possible.
    Schema,
    /// The existing Nodes whose titles the request names are given in the prompt, with their numbers.
    Names,
    /// A reply that makes a duplicate Node, an Edge that already exists or a no-op edit is asked again once, with the
    /// reason.
    Retry,
    /// One call chooses the kinds of change (or an Ask), and a second fills them in with a schema of those kinds only.
    Steps,
    /// The instructions give one short example per kind of change, from a world unlike this one.
    Examples,
    /// A step whose ends or subject the request does not refer to (by title or a distinctive part of it) is dropped,
    /// and so is a createNode whose title the request does not contain (`build::ground_reply`).
    Ground,
    /// A numeric string in `from`, `to`, `node`, `inside` or `found` is the number it spells (`build::numeric_ids`).
    Numeric,
    /// The model only lists the changes the request asks for, with the names as written; code resolves the names
    /// against the World, builds the steps, and asks in code when a name is ambiguous or unknown, or a relationship to
    /// change does not exist (`build::resolve_reply`).
    Resolve,
    /// After a reply that creates an entry, a second question asks for the relationships the request states between
    /// that entry and the existing entries it names that the reply does not link yet (`build::relations_request`).
    Complete,
    /// Three replies are given (each as the steps aid gives them), and only the steps at least two of them agree on are
    /// kept (`build::vote`).
    Vote,
    /// From the second message of a multi-step task on, the model is shown the changes held so far, numbered, and
    /// replies only with the changes to add and the numbers to remove. Code holds the list across turns and scores it
    /// (`conversation::merge`). Identical re-adds are kept once; the other aids act on the added steps only.
    RunningList,
}

impl Aid {
    /// Every aid, in the order the usage names them.
    pub const ALL: [Aid; 11] = [
        Aid::Schema,
        Aid::Names,
        Aid::Retry,
        Aid::Steps,
        Aid::Examples,
        Aid::Ground,
        Aid::Numeric,
        Aid::Resolve,
        Aid::Complete,
        Aid::Vote,
        Aid::RunningList,
    ];

    /// The name the command line and the records use.
    pub fn name(self) -> &'static str {
        match self {
            Aid::Schema => "schema",
            Aid::Names => "names",
            Aid::Retry => "retry",
            Aid::Steps => "steps",
            Aid::Examples => "examples",
            Aid::Ground => "ground",
            Aid::Numeric => "numeric",
            Aid::Resolve => "resolve",
            Aid::Complete => "complete",
            Aid::Vote => "vote",
            Aid::RunningList => "running-list",
        }
    }

    /// The aid with this name, if there is one.
    pub fn named(text: &str) -> Option<Aid> {
        Aid::ALL.into_iter().find(|aid| aid.name() == text)
    }
}
