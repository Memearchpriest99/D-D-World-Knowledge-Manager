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
}

impl Aid {
    /// Every aid, in the order the usage names them.
    pub const ALL: [Aid; 5] = [
        Aid::Schema,
        Aid::Names,
        Aid::Retry,
        Aid::Steps,
        Aid::Examples,
    ];

    /// The name the command line and the records use.
    pub fn name(self) -> &'static str {
        match self {
            Aid::Schema => "schema",
            Aid::Names => "names",
            Aid::Retry => "retry",
            Aid::Steps => "steps",
            Aid::Examples => "examples",
        }
    }

    /// The aid with this name, if there is one.
    pub fn named(text: &str) -> Option<Aid> {
        Aid::ALL.into_iter().find(|aid| aid.name() == text)
    }
}
