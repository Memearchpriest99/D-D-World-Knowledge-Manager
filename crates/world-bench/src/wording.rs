//! Prompt wordings: the same questions asked with another paragraph of instructions, so that a fault of the prompt is
//! told apart from a fault of the model. A wording only appends to the instructions of the system message, in the
//! modes Facts supplied and Full. It changes no embedding, and nothing in the app.

use serde::{Deserialize, Serialize};

/// Which wording a run asks with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Wording {
    /// The prompts as they are, with nothing appended. A record without a wording has this one.
    #[default]
    Current,
    /// Rules about citing and naming.
    Rules,
    /// One worked example from another world.
    Example,
}

impl Wording {
    /// Every wording, in the order the usage names them.
    pub(crate) const ALL: [Wording; 3] = [Wording::Current, Wording::Rules, Wording::Example];

    /// The name the command line and the report use.
    pub fn name(self) -> &'static str {
        match self {
            Wording::Current => "current",
            Wording::Rules => "rules",
            Wording::Example => "example",
        }
    }

    pub(crate) fn is_current(&self) -> bool {
        *self == Wording::Current
    }

    /// The paragraph appended to the instructions of a question. Empty for `Current`.
    pub(crate) fn question_paragraph(self) -> &'static str {
        match self {
            Wording::Current => "",
            Wording::Rules => "Cite the number of every entry your answer rests on, including the own entry of each \
person, place or thing you name, not only an entry that mentions it. Name only what the question asks for; do not \
mention others, even to exclude them.",
            Wording::Example => "Example, from another world. Entries: [3] Mira (Person), Edges: Mira lives in Oakford. \
[4] Oakford (Village). Question: Where does Mira live? Answer: Mira lives in Oakford [3][4].",
        }
    }

    /// As `question_paragraph`, for a building task. The example's reply is in the shape of `build::schema`.
    pub(crate) fn building_paragraph(self) -> &'static str {
        match self {
            Wording::Current => "",
            Wording::Rules => "Refer to an existing entry by its number, never by its name. Never create an entry that \
already exists. Make only the changes the request states.",
            Wording::Example => "Example, from another world. Entries: [3] Mira (Person). [4] Oakford (Village). \
Request: Mira now lives in Oakford. Reply: {\"found\": [3, 4], \"reply\": \"Mira now lives in Oakford.\", \"steps\": \
[{\"do\": \"addEdge\", \"from\": 3, \"predicate\": \"lives in\", \"to\": 4, \"trueNow\": true, \"unconfirmed\": false, \
\"validFrom\": null, \"validTo\": null}]}",
        }
    }
}
