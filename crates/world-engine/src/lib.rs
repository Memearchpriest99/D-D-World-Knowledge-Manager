//! World Engine: the single owner of World persistence and rules.
//! The UI reaches it only through the command functions exposed here.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, ErrorCode, OpenFlags, Params, Transaction};
use serde::{Deserialize, Serialize};

mod graph;
mod mentions;
pub use graph::{
    graph_cache_loads, graph_cache_size, hidden_in_view, list_unplaced, neighbourhood,
    neighbourhood_node_rows_loaded, neighbourhood_page, neighbourhood_uncapped, tree_view,
    EdgeFilter, HopLimit, NeighbourNode, Neighbourhood, NodePage, TreeNode, TreeView, NODE_CAP,
};
mod hop_buttons;
mod tiers;
pub use hop_buttons::{add_hop_button, list_hop_buttons, remove_hop_button, HOP_BUTTON_RANGE};
pub use tiers::{
    assign_label_to_tier, list_tiers, resolve_tiers, unassign_label_from_tier, NodeTier, Tier,
    TierRef,
};
mod search;
pub use mentions::{set_node_text, visible_text, TextChange, TextField, MENTION_PREDICATE};
pub use search::{search_nodes, SearchHit, SEARCH_LIMIT};
mod edge_states;
mod structure;
mod undo;
pub use edge_states::{
    set_edge_certainty, set_edge_time_state, set_edges_certainty, set_edges_time_state,
};
pub use undo::{
    clear_undo_history, close_world, history_labels, redo, set_undo_clock, undo, History,
};
mod events;
pub use events::{
    clear_event_sink, event_sink_is_set, set_event_sink, EngineEvent, EventSink, FailureReason,
};
mod checkpoint;
pub use checkpoint::{
    checkpoint_on_open, clear_checkpoint_dir, list_checkpoints, restore_checkpoint,
    set_checkpoint_clock, set_checkpoint_dir, Checkpoint, CheckpointFailure, CheckpointOutcome,
    RestoreChats, CHECKPOINT_INTERVAL_MS, CHECKPOINT_LIMIT,
};
mod embeddings;
pub use embeddings::{
    embedding_progress, keyword_search, keyword_search_with_secrets, semantic_search,
    stale_embeddings, store_embedding, EmbeddingJob, EmbeddingProgress, SemanticHit, VectorIndex,
    EMBEDDING_DIMENSIONS, EMBED_TEXT_LIMIT,
};
mod model_tiers;
pub use model_tiers::{
    parse_model_tiers, BackendTiers, Measured, Model, ModelTier, ModelTiers, TierFileError,
    ALLOWED_LICENCES, SUPPORTED_SCHEMA_VERSION,
};
mod proposals;
pub use proposals::{
    create_historical_event, dismiss_proposal, dismiss_proposals, session_proposals,
    ConvertProposal, EndEdgeGroup, EndEdgeProposal, HistoricalEvent, NewEdgeProposal,
    ProposalEvidence, SessionProposals, HISTORICAL_EVENT_LABEL, SESSION_LOG_LABEL,
};
mod conversations;
pub use conversations::{
    delete_conversation, list_conversations, load_conversation, save_conversation,
    ConversationKind, ConversationRecord, ConversationSummary, StoredConversation,
};
mod audiences;
mod known_by;
pub use known_by::{
    edge_known_by_of_node, set_edge_known_by, EdgeKnownBy, KnownBy, KnownByContent, KnownByLevel,
    KnownByScope,
};
mod secrets;
pub use audiences::{
    accept_session_edge, accept_session_edge_known_by, delete_node_refusal, edge_audiences_of_node,
    set_edge_audiences, DeleteNodeRefusal, EdgeAudiences,
};
pub use secrets::{
    node_known_by_count, secret_node_ids, secret_node_titles, secret_texts, set_node_knowers,
    AudienceNode, CardContent, Secret, SecretContent, SecretEntry,
};
mod calendar;
pub use calendar::{
    add_calendar_rename, calendar_is_off, calendar_preset, calendar_write_error,
    delete_calendar_rename, list_calendar_renames, read_calendar, save_calendar, turn_off_calendar,
    turn_on_calendar, Calendar, CalendarBlock, CalendarDate, CalendarInput, CalendarMonth,
    CalendarPreset, CalendarWriteError, DatedRename, LeapRule, MonthInput, RenameInput, RenameKind,
};
mod dates;
mod eras;
pub use dates::{
    edge_dates, edge_dates_of_node, list_dated, node_dates, repeat_occurrences,
    repeat_occurrences_in_range, set_edge_dates, set_node_dates, set_node_repeat, AsOfHidden,
    DateEntry, DatePrecision, DatedKind, DatedNode, DatedView, EdgeDates, InWorldDate, NodeDates,
    NodeOccurrences, Occurrence, Repeat, EVENT_LABEL, PERIOD_LABEL,
};
pub use eras::{
    delete_era, era_of, era_retrieval_text, list_eras, notations_for_date, save_eras,
    timeline_summary, Epoch, EpochInput, Era, EraInput, EraStart, Notation, NotationKind,
    TimelineSummary,
};
mod world_rules;
pub use world_rules::{
    estimate_tokens, pinned_context, PinnedContext, PinnedRule, WORLD_RULES_LABEL,
};
mod session_ai;
pub use session_ai::{
    session_ai_request, AiEdgeChoice, AiFlipChoice, AiFlipSuggestion, AiPredicateSuggestion,
    AiSessionReply, AiSessionSuggestions, SessionAiRequest, AI_AUDIENCE_MAX_CHARS,
    AI_PREDICATE_MAX_CHARS, SESSION_AI_SYSTEM,
};
use undo::write_world;

/// The schema version this build writes. Older files are migrated on open;
/// newer files are refused.
pub const CURRENT_SCHEMA_VERSION: u32 = 19;

/// The most characters a Node hook may have. Counted in characters, not bytes.
pub const HOOK_LIMIT: usize = 200;
/// More traits than this raises a soft nudge on the Node; it never blocks a save.
pub const TRAIT_NUDGE_THRESHOLD: usize = 5;

/// The Labels every World starts with. Only `Session Log` has any meaning beyond its name.
pub const CORE_LABELS: [&str; 15] = [
    "Planet",
    "Continent",
    "Country",
    "Kingdom",
    "City",
    "Town/Village",
    "Dungeon/POI",
    "Person",
    "Family",
    "Faction",
    "Pantheon/God",
    "Magic System",
    "Artifact/Object",
    "Historical Event/War",
    "Session Log",
];

/// The built-in Label a Node gets when it is created without Labels, and the one a bare Node gets on
/// upgrade. It is in no Tier. Every Node has at least one Label (ADR 0003).
pub const DEFAULT_LABEL: &str = "Unsorted";

/// The built-in Label that marks a Node as provisional (ADR 0030). Recognised by name, cannot be renamed or
/// deleted. The Label has no other behaviour: the list of its Nodes and the provisional mark are the only uses.
pub const NEEDS_DETAIL_LABEL: &str = "Needs detail";

/// The built-in Label that marks a whole Node as secret (ADR 0034). Recognised by name, cannot be renamed or deleted.
/// A Node that carries it has a Known by list, and the list is empty when nobody knows the Node.
pub const SECRET_LABEL: &str = "Secret";

/// How many entries the recent-Worlds list keeps.
pub const RECENT_LIMIT: usize = 10;

const WORLD_EXTENSION: &str = "world";
const WORLDS_FOLDER: &str = "worlds";
const UNTITLED: &str = "Untitled World";

/// The World a call opened or created. Wire form: the path is text (as stored), then name, schema_version
/// and upgrade_notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorldInfo {
    #[serde(serialize_with = "path_text")]
    pub path: PathBuf,
    pub name: String,
    pub schema_version: u32,
    /// What the upgrade on this open changed: the backup copy and any containment loops demoted.
    /// Empty when the World was already current.
    pub upgrade_notes: Vec<String>,
}

#[derive(Debug)]
pub enum EngineError {
    /// A SQLite error that is not one of the classified cases below.
    Sqlite(rusqlite::Error),
    Io(io::Error),
    NotFound(PathBuf),
    AlreadyExists(PathBuf),
    /// The file is not a SQLite database with World metadata (e.g. a text file or another app's database).
    NotAWorld(PathBuf),
    /// The file looks like a World but its contents are damaged or unreadable.
    CorruptWorld(PathBuf),
    /// The file was written by a newer schema than this build understands.
    SchemaTooNew {
        path: PathBuf,
        found: u32,
        supported: u32,
    },
    InvalidName,
    /// A Node needs a title.
    InvalidTitle,
    /// A title may not contain the mention token text `](node:`, which stores mentions.
    TitleContainsMentionToken,
    /// The hook is longer than HOOK_LIMIT characters.
    HookTooLong {
        length: usize,
        limit: usize,
    },
    NodeNotFound(i64),
    /// A secret id that is not a secret of this Node, or that a secret list names twice. Nothing is saved.
    SecretNotFound(i64),
    /// A Label needs a name.
    InvalidLabelName,
    /// A Label with this name (ignoring case) is already in the catalogue.
    DuplicateLabel(String),
    /// A built-in Label (such as City or Session Log) is recognised by name and cannot be renamed.
    BuiltInLabel(String),
    /// A calendar that is not valid. Carries the reason in words for the DM.
    InvalidCalendar(String),
    /// An Era list that is not valid, or an Era that cannot be deleted. Carries the reason in words for the DM.
    InvalidEra(String),
    /// A date was given to a Node that carries neither the Event nor the Period Label (ADR 0026).
    NotDatable(i64),
    /// A date does not fit the World's calendar or its own shape. The reason is shown and nothing is saved.
    InvalidDate(String),
    /// A custom Label that is still on Nodes cannot be deleted. Carries its name, how many Nodes use it, and every such Node id.
    LabelInUse {
        name: String,
        count: usize,
        node_ids: Vec<i64>,
    },
    /// A Node that is the only Audience of some Edges cannot be deleted while those Edges would stay (ADR 0028).
    /// Carries the Node's title, how many Edges it would leave unknown to anyone else, each Edge id, and each Edge
    /// as "Source —predicate→ Target" in the same order.
    SoleAudience {
        name: String,
        count: usize,
        edge_ids: Vec<i64>,
        edge_names: Vec<String>,
    },
    /// A session Edge names an Audience title that more than one Node has, so the engine will not pick one. Carries
    /// the title and the candidate Node ids, lowest first.
    AmbiguousAudience {
        title: String,
        node_ids: Vec<i64>,
    },
    /// A calendar edit, or turning the calendar off, that would break stored dates (ADR 0026, ticket 08). Lists the
    /// Nodes, Edges and Eras that hold them. Nothing is saved.
    /// Boxed so the error type stays small (clippy result_large_err).
    CalendarInUse(Box<calendar::CalendarBlock>),
    LabelNotFound(i64),
    /// A Node must keep at least one Label, so an empty Label set is refused and nothing changes.
    NodeNeedsLabel,
    /// A Known by list is set on a Node without the Secret Label. Nothing is saved.
    NotSecret(i64),
    /// A Known by is set on a secret link, which follows its secrets. `secrets` names them, never their text. Nothing is
    /// saved (ADR 0034, known-by ticket 04).
    SecretEdge {
        edge_id: i64,
        secrets: Vec<String>,
    },
    /// Known by is set to Only these with nobody picked. Nothing is saved (ADR 0034, known-by ticket 01).
    NoKnowers,
    /// A suggested Edge has a Secret Node at one end and no Audience was chosen, so it would be public by accident.
    /// Carries the secret end's id. Nothing is saved (ADR 0034).
    AudienceNeeded(i64),
    /// An Edge needs a Predicate.
    InvalidPredicate,
    /// A Time State word that is neither `current` nor `past`.
    UnknownTimeState(String),
    /// A Certainty word that is neither `canon` nor `rumor`.
    UnknownCertainty(String),
    /// An Edge must connect two different Nodes.
    SelfLoop,
    EdgeNotFound(i64),
    /// A trait bullet position that does not exist on the Node.
    TraitNotFound(usize),
    /// A neighbourhood reaches at least 1 hop; 0 is refused.
    InvalidHopCount(u32),
    /// A structural (current, canon containment) Edge would close a loop: the container is already
    /// inside the child, or is the child itself. `chain` runs from the container up to the child.
    ContainmentLoop {
        child: String,
        container: String,
        chain: Vec<String>,
    },
    /// The copy made before an upgrade failed, so the World was not upgraded.
    BackupFailed {
        path: PathBuf,
        reason: String,
    },
    TierNotFound(i64),
    /// The Node is not a Session Log, so it has no proposals to dismiss or convert.
    NotSessionLog(i64),
    /// The Session Log already has a Historical Event made from it.
    AlreadyConverted(i64),
    /// A proposal needs the fingerprint it was offered with.
    InvalidFingerprint,
    /// A custom hop button must be a number from 1 to 20.
    HopButtonOutOfRange(i64),
    DuplicateHopButton(i64),
    HopButtonNotFound(i64),
    /// Checkpoints need a folder (set by the app at startup); none is configured.
    CheckpointFolderNotSet,
    /// No Checkpoint with this id belongs to the World.
    CheckpointNotFound(String),
    /// The Checkpoint exists but fails its checks, so it was not restored.
    CheckpointDamaged {
        id: String,
        reason: String,
    },
    /// The World could not be checkpointed before an upgrade, so it was not upgraded.
    UpgradeRefused {
        path: PathBuf,
        reason: String,
    },
    /// The World could not be checkpointed before a restore, so nothing was restored.
    RestoreRefused {
        path: PathBuf,
        reason: String,
    },
    /// An embedding vector is not EMBEDDING_DIMENSIONS finite numbers.
    InvalidVector {
        length: usize,
        expected: usize,
    },
    /// No saved assistant conversation with this id in the World.
    ConversationNotFound(String),
    /// The conversation was deleted from the World, but this Checkpoint could not be cleaned of it.
    ConversationScrubFailed {
        checkpoint: PathBuf,
        reason: String,
    },
}

impl EngineError {
    /// The variant's name, for logs. It never quotes a title, a Label or a path, unlike the message.
    pub fn kind(&self) -> &'static str {
        match self {
            EngineError::Sqlite(_) => "Sqlite",
            EngineError::Io(_) => "Io",
            EngineError::NotFound(_) => "NotFound",
            EngineError::AlreadyExists(_) => "AlreadyExists",
            EngineError::NotAWorld(_) => "NotAWorld",
            EngineError::CorruptWorld(_) => "CorruptWorld",
            EngineError::SchemaTooNew { .. } => "SchemaTooNew",
            EngineError::InvalidName => "InvalidName",
            EngineError::InvalidTitle => "InvalidTitle",
            EngineError::TitleContainsMentionToken => "TitleContainsMentionToken",
            EngineError::HookTooLong { .. } => "HookTooLong",
            EngineError::NodeNotFound(_) => "NodeNotFound",
            EngineError::SecretNotFound(_) => "SecretNotFound",
            EngineError::InvalidLabelName => "InvalidLabelName",
            EngineError::DuplicateLabel(_) => "DuplicateLabel",
            EngineError::LabelNotFound(_) => "LabelNotFound",
            EngineError::BuiltInLabel(_) => "BuiltInLabel",
            EngineError::InvalidCalendar(_) => "InvalidCalendar",
            EngineError::InvalidEra(_) => "InvalidEra",
            EngineError::NotDatable(_) => "NotDatable",
            EngineError::InvalidDate(_) => "InvalidDate",
            EngineError::LabelInUse { .. } => "LabelInUse",
            EngineError::SoleAudience { .. } => "SoleAudience",
            EngineError::AmbiguousAudience { .. } => "AmbiguousAudience",
            EngineError::CalendarInUse(_) => "CalendarInUse",
            EngineError::NodeNeedsLabel => "NodeNeedsLabel",
            EngineError::NotSecret(_) => "NotSecret",
            EngineError::SecretEdge { .. } => "SecretEdge",
            EngineError::NoKnowers => "NoKnowers",
            EngineError::AudienceNeeded(_) => "AudienceNeeded",
            EngineError::InvalidPredicate => "InvalidPredicate",
            EngineError::UnknownTimeState(_) => "UnknownTimeState",
            EngineError::UnknownCertainty(_) => "UnknownCertainty",
            EngineError::SelfLoop => "SelfLoop",
            EngineError::EdgeNotFound(_) => "EdgeNotFound",
            EngineError::TraitNotFound(_) => "TraitNotFound",
            EngineError::InvalidHopCount(_) => "InvalidHopCount",
            EngineError::ContainmentLoop { .. } => "ContainmentLoop",
            EngineError::BackupFailed { .. } => "BackupFailed",
            EngineError::TierNotFound(_) => "TierNotFound",
            EngineError::NotSessionLog(_) => "NotSessionLog",
            EngineError::AlreadyConverted(_) => "AlreadyConverted",
            EngineError::InvalidFingerprint => "InvalidFingerprint",
            EngineError::HopButtonOutOfRange(_) => "HopButtonOutOfRange",
            EngineError::DuplicateHopButton(_) => "DuplicateHopButton",
            EngineError::HopButtonNotFound(_) => "HopButtonNotFound",
            EngineError::CheckpointFolderNotSet => "CheckpointFolderNotSet",
            EngineError::CheckpointNotFound(_) => "CheckpointNotFound",
            EngineError::CheckpointDamaged { .. } => "CheckpointDamaged",
            EngineError::UpgradeRefused { .. } => "UpgradeRefused",
            EngineError::RestoreRefused { .. } => "RestoreRefused",
            EngineError::InvalidVector { .. } => "InvalidVector",
            EngineError::ConversationNotFound(_) => "ConversationNotFound",
            EngineError::ConversationScrubFailed { .. } => "ConversationScrubFailed",
        }
    }

    /// A code-level detail for logs: the SQLite error code or the I/O error kind. None for the other
    /// variants, and never a message that could quote lore.
    pub fn diagnostic_detail(&self) -> Option<String> {
        match self {
            EngineError::Sqlite(rusqlite::Error::SqliteFailure(e, _)) => {
                Some(format!("{:?}", e.code))
            }
            EngineError::Io(e) => Some(format!("{:?}", e.kind())),
            _ => None,
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Sqlite(e) => write!(f, "could not read the World file: {e}"),
            EngineError::Io(e) => write!(f, "could not write the file: {e}"),
            EngineError::NotFound(p) => write!(f, "No World file at {}.", p.display()),
            EngineError::AlreadyExists(p) => {
                write!(f, "A file already exists at {}. Choose another name.", p.display())
            }
            EngineError::NotAWorld(p) => {
                write!(f, "{} is not a DM World file. It was left unchanged.", p.display())
            }
            EngineError::CorruptWorld(p) => {
                write!(f, "{} is damaged and cannot be opened. It was left unchanged.", p.display())
            }
            EngineError::SchemaTooNew { path, found, supported } => write!(
                f,
                "{} was made by a newer version of the app (schema {found}; this version reads up to {supported}). It was left unchanged.",
                path.display()
            ),
            EngineError::InvalidName => write!(f, "A World needs a name."),
            EngineError::InvalidTitle => write!(f, "A Node needs a title."),
            EngineError::TitleContainsMentionToken => {
                write!(f, "A title cannot contain \"](node:\" because mentions are stored with that text. Nothing was saved.")
            }
            EngineError::HookTooLong { length, limit } => write!(
                f,
                "The hook is {length} characters; the limit is {limit}. Nothing was saved."
            ),
            EngineError::NodeNotFound(id) => write!(f, "No Node with id {id} in this World."),
            EngineError::SecretNotFound(id) => {
                write!(f, "No secret with id {id} on this Node. Nothing was saved.")
            }
            EngineError::InvalidLabelName => write!(f, "A Label needs a name."),
            EngineError::DuplicateLabel(_) => write!(f, "Label already exists."),
            EngineError::InvalidCalendar(reason) => write!(f, "{reason} Nothing was saved."),
            EngineError::InvalidEra(reason) => write!(f, "{reason} Nothing was saved."),
            EngineError::NotDatable(id) => write!(f, "Node {id} needs the Event or Period Label before it can have a date. Nothing was saved."),
            EngineError::InvalidDate(reason) => write!(f, "{reason} Nothing was saved."),
            EngineError::BuiltInLabel(name) => write!(
                f,
                "The built-in Label \"{name}\" cannot be renamed or deleted. Nothing was saved."
            ),
            EngineError::LabelInUse { name, count, .. } => write!(
                f,
                "The Label \"{name}\" is on {count} {} and cannot be deleted until none use it. Nothing was saved.",
                if *count == 1 { "Node" } else { "Nodes" }
            ),
            EngineError::SoleAudience { name, count, edge_names, .. } => write!(
                f,
                "\"{name}\" is the only Audience of {count} {}: {}. Give {} another Audience or clear it first. Nothing was saved.",
                if *count == 1 { "Edge" } else { "Edges" },
                edge_names.join("; "),
                if *count == 1 { "that Edge" } else { "those Edges" }
            ),
            EngineError::AmbiguousAudience { title, node_ids } => {
                let ids: Vec<String> = node_ids.iter().map(|id| format!("Node {id}")).collect();
                write!(
                    f,
                    "More than one Node is titled \"{title}\" ({}). Rename or merge them, then accept the Edge again. Nothing was saved.",
                    ids.join(", ")
                )
            }
            EngineError::CalendarInUse(block) => write!(f, "{} Nothing was saved.", block.reason),
            EngineError::LabelNotFound(id) => write!(f, "No Label with id {id} in this World."),
            EngineError::NodeNeedsLabel => {
                write!(f, "A Node needs at least one Label. Nothing was changed.")
            }
            EngineError::NotSecret(id) => write!(
                f,
                "Node {id} needs the Secret Label before it can have a Known by list. Nothing was saved."
            ),
            EngineError::AudienceNeeded(id) => write!(
                f,
                "Node {id} is secret, so this Edge would be public by accident. Pick who knows it, or tick Known by everyone. Nothing was saved."
            ),
            EngineError::SecretEdge { edge_id, secrets } => match secrets.as_slice() {
                [] => write!(
                    f,
                    "Edge {edge_id} is a secret link, so it follows its secret, and no secret names it now. Delete it, or name its Node in a text again. Nothing was saved."
                ),
                [one] => write!(
                    f,
                    "Edge {edge_id} is a secret link, so it follows its secret: {one}. Change who knows it there. Nothing was saved."
                ),
                many => write!(
                    f,
                    "Edge {edge_id} is a secret link, so it follows its secrets: {}. Change who knows it there. Nothing was saved.",
                    many.join(", ")
                ),
            },
            EngineError::NoKnowers => write!(
                f,
                "Only these needs at least one Node. Pick who knows it, or choose Nobody. Nothing was saved."
            ),
            EngineError::InvalidPredicate => write!(f, "An Edge needs a predicate. Nothing was saved."),
            EngineError::UnknownTimeState(word) => {
                write!(f, "Unknown Time State {word}: use current or past.")
            }
            EngineError::UnknownCertainty(word) => {
                write!(f, "Unknown Certainty {word}: use canon or rumor.")
            }
            EngineError::SelfLoop => write!(f, "An Edge cannot connect a Node to itself. Nothing was saved."),
            EngineError::EdgeNotFound(id) => write!(f, "No Edge with id {id} in this World."),
            EngineError::TraitNotFound(index) => write!(f, "No trait bullet at position {index} on this Node."),
            EngineError::InvalidHopCount(n) => write!(f, "A neighbourhood reaches at least 1 hop, not {n}."),
            EngineError::TierNotFound(id) => write!(f, "No Tier with id {id} in this World."),
            EngineError::NotSessionLog(id) => write!(f, "Node {id} is not a Session Log. Nothing was changed."),
            EngineError::AlreadyConverted(id) => {
                write!(f, "Session Log {id} already has a Historical Event made from it. Nothing was created.")
            }
            EngineError::InvalidFingerprint => write!(f, "A proposal needs its fingerprint. Nothing was changed."),
            EngineError::HopButtonOutOfRange(n) => {
                write!(f, "A custom hop button is a number from 1 to 20, not {n}. Nothing was saved.")
            }
            EngineError::DuplicateHopButton(n) => write!(f, "There is already a {n}-hop button. Nothing was saved."),
            EngineError::HopButtonNotFound(n) => write!(f, "There is no {n}-hop button to remove."),
            EngineError::BackupFailed { path, reason } => write!(
                f,
                "Could not make a backup copy of {} before upgrading it, so it was not upgraded. Nothing was changed. ({reason})",
                path.display()
            ),
            EngineError::CheckpointFolderNotSet => write!(
                f,
                "Checkpoints are not set up on this computer, so this World cannot be checkpointed or restored. Nothing was changed."
            ),
            EngineError::CheckpointNotFound(id) => {
                write!(f, "There is no Checkpoint called {id} for this World. Nothing was changed.")
            }
            EngineError::CheckpointDamaged { id, reason } => write!(
                f,
                "The Checkpoint {id} is damaged and cannot be restored ({reason}). The World was left unchanged."
            ),
            EngineError::UpgradeRefused { path, reason } => write!(
                f,
                "Could not take a Checkpoint of {} before upgrading it, so it was not upgraded. Nothing was changed. ({reason})",
                path.display()
            ),
            EngineError::RestoreRefused { path, reason } => write!(
                f,
                "Could not checkpoint the current {} before restoring, so nothing was restored. ({reason})",
                path.display()
            ),
            EngineError::InvalidVector { length, expected } => write!(
                f,
                "An embedding vector must be {expected} finite numbers, not {length}. Nothing was stored."
            ),
            EngineError::ConversationNotFound(_) => {
                write!(f, "That conversation is no longer saved in this World.")
            }
            EngineError::ConversationScrubFailed { checkpoint, reason } => write!(
                f,
                "The conversation was deleted from the World, but the automatic copy {} still holds it and could not be cleaned ({reason}). Try deleting again.",
                checkpoint.display()
            ),
            EngineError::ContainmentLoop {
                child,
                container,
                chain,
            } => {
                if chain.len() < 2 {
                    write!(
                        f,
                        "\"{child}\" cannot be located in itself, so this would close a loop. Nothing was saved."
                    )
                } else {
                    let mut names = chain.iter();
                    let first = names.next().expect("a chain has a first Node");
                    let second = names.next().expect("a chain has a second Node");
                    let mut sentence = format!("\"{first}\" is already inside \"{second}\"");
                    for name in names {
                        sentence.push_str(&format!(", which is inside \"{name}\""));
                    }
                    write!(
                        f,
                        "\"{child}\" cannot be located in \"{container}\": {sentence}, so this would close a loop. Nothing was saved."
                    )
                }
            }
        }
    }
}

impl std::error::Error for EngineError {}

impl From<io::Error> for EngineError {
    fn from(e: io::Error) -> Self {
        EngineError::Io(e)
    }
}

/// Maps a SQLite failure on a file to the clear error the user sees.
pub(crate) fn classify(path: &Path, e: rusqlite::Error) -> EngineError {
    match e.sqlite_error_code() {
        Some(ErrorCode::NotADatabase) => EngineError::NotAWorld(path.to_path_buf()),
        Some(ErrorCode::DatabaseCorrupt) => EngineError::CorruptWorld(path.to_path_buf()),
        _ => EngineError::Sqlite(e),
    }
}

fn validate_name(name: &str) -> Result<String, EngineError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        Err(EngineError::InvalidName)
    } else {
        Ok(trimmed.to_string())
    }
}

/// Creates a new World file at `path` named `name`. Refuses to touch an existing file.
pub fn create_world(path: &Path, name: &str) -> Result<WorldInfo, EngineError> {
    let name = validate_name(name)?;
    if path.exists() {
        return Err(EngineError::AlreadyExists(path.to_path_buf()));
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )
    .map_err(|e| classify(path, e))?;
    conn.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);")
        .map_err(|e| classify(path, e))?;
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('schema_version', '2'), ('name', ?1)",
        params![name],
    )
    .map_err(|e| classify(path, e))?;
    drop(conn);
    // A new World is built by the same upgrade chain as an old one, so the
    // schema is defined in exactly one place.
    migrate(path, 2)?;
    Ok(WorldInfo {
        path: path.to_path_buf(),
        name,
        schema_version: CURRENT_SCHEMA_VERSION,
        upgrade_notes: Vec::new(),
    })
}

/// Opens an existing World file, migrating it to the current schema if it is older.
/// Files that are not Worlds, are damaged, or come from a newer schema are rejected
/// without being written to.
pub fn open_world(path: &Path) -> Result<WorldInfo, EngineError> {
    if !path.is_file() {
        return Err(EngineError::NotFound(path.to_path_buf()));
    }
    let header = read_header(path)?;
    if header.version > CURRENT_SCHEMA_VERSION {
        return Err(EngineError::SchemaTooNew {
            path: path.to_path_buf(),
            found: header.version,
            supported: CURRENT_SCHEMA_VERSION,
        });
    }
    if header.version < CURRENT_SCHEMA_VERSION {
        let mut upgrade_notes = Vec::new();
        // The copy comes first, so it is byte-for-byte the file as it was; the Checkpoint hook may
        // add the identity row. If the hook refuses, the copy made here is removed again.
        let backup = if header.version < 7 {
            Some(backup_before_upgrade(path)?)
        } else {
            None
        };
        if let Err(e) = checkpoint::before_upgrade(path) {
            if let Some(backup) = &backup {
                let _ = fs::remove_file(backup);
            }
            return Err(e);
        }
        if let Some(backup) = backup {
            upgrade_notes.push(format!(
                "Saved a copy of the World before upgrading it to schema {CURRENT_SCHEMA_VERSION} at {}.",
                backup.display()
            ));
        }
        upgrade_notes.extend(migrate(path, header.version)?);
        let mut info = open_world(path)?;
        info.upgrade_notes = upgrade_notes;
        return Ok(info);
    }
    let name = header
        .name
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| EngineError::CorruptWorld(path.to_path_buf()))?;
    Ok(WorldInfo {
        path: path.to_path_buf(),
        name,
        schema_version: header.version,
        upgrade_notes: Vec::new(),
    })
}

/// How many numbered backup names are tried before giving up.
const BACKUP_ATTEMPTS: u32 = 1000;

/// Copies the World file to `<file>.pre-v7.bak` beside it, before an upgrade from below version 7.
/// The copy is created new, so an existing backup is never overwritten: `-2`, `-3`... are tried instead.
/// If the copy cannot be made, the error is returned and the caller must not upgrade.
fn backup_before_upgrade(path: &Path) -> Result<PathBuf, EngineError> {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "world".to_string());
    let fail = |reason: String| EngineError::BackupFailed {
        path: path.to_path_buf(),
        reason,
    };
    for attempt in 1..=BACKUP_ATTEMPTS {
        let suffix = if attempt == 1 {
            "pre-v7.bak".to_string()
        } else {
            format!("pre-v7-{attempt}.bak")
        };
        let dest = path.with_file_name(format!("{file_name}.{suffix}"));
        let mut out = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)
        {
            Ok(out) => out,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(fail(e.to_string())),
        };
        let copied = fs::File::open(path)
            .and_then(|mut source| io::copy(&mut source, &mut out))
            .and_then(|_| out.sync_all());
        if let Err(e) = copied {
            drop(out);
            let _ = fs::remove_file(&dest);
            return Err(fail(e.to_string()));
        }
        return Ok(dest);
    }
    Err(fail("no free backup file name was found".to_string()))
}

struct Header {
    version: u32,
    name: Option<String>,
}

/// Reads schema version and name without writing to the file.
fn read_header(path: &Path) -> Result<Header, EngineError> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| classify(path, e))?;
    let has_meta: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'meta'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    if has_meta == 0 {
        return Err(EngineError::NotAWorld(path.to_path_buf()));
    }
    let version_text = read_meta(&conn, "schema_version").map_err(|e| classify(path, e))?;
    let version_text = version_text.ok_or_else(|| EngineError::NotAWorld(path.to_path_buf()))?;
    let version: u32 = version_text
        .parse()
        .map_err(|_| EngineError::CorruptWorld(path.to_path_buf()))?;
    let name = read_meta(&conn, "name").map_err(|e| classify(path, e))?;
    Ok(Header { version, name })
}

fn read_meta(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    match conn.query_row(
        "SELECT value FROM meta WHERE key = ?1",
        params![key],
        |row| row.get(0),
    ) {
        Ok(value) => Ok(Some(value)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Upgrades the file one schema version at a time, each step in its own transaction.
/// Version 1 had no World name; it takes the file name.
fn migrate(path: &Path, from: u32) -> Result<Vec<String>, EngineError> {
    let mut version = from;
    let mut notes = Vec::new();
    while version < CURRENT_SCHEMA_VERSION {
        let mut conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|e| classify(path, e))?;
        let tx = conn.transaction().map_err(|e| classify(path, e))?;
        match version {
            1 => upgrade_1_to_2(&tx, path)?,
            2 => upgrade_2_to_3(&tx, path)?,
            3 => upgrade_3_to_4(&tx, path)?,
            4 => upgrade_4_to_5(&tx, path)?,
            5 => upgrade_5_to_6(&tx, path)?,
            6 => notes.extend(upgrade_6_to_7(&tx, path)?),
            7 => upgrade_7_to_8(&tx, path)?,
            8 => upgrade_8_to_9(&tx, path)?,
            9 => upgrade_9_to_10(&tx, path)?,
            10 => upgrade_10_to_11(&tx, path)?,
            11 => upgrade_11_to_12(&tx, path)?,
            12 => upgrade_12_to_13(&tx, path)?,
            13 => upgrade_13_to_14(&tx, path)?,
            14 => calendar::upgrade_14_to_15(&tx, path)?,
            15 => audiences::upgrade_15_to_16(&tx, path)?,
            16 => notes.extend(secrets::upgrade_16_to_17(&tx, path)?),
            17 => notes.extend(secrets::upgrade_17_to_18(&tx, path)?),
            18 => known_by::upgrade_18_to_19(&tx, path)?,
            _ => return Err(EngineError::CorruptWorld(path.to_path_buf())),
        }
        version += 1;
        tx.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
            params![version.to_string()],
        )
        .map_err(|e| classify(path, e))?;
        tx.commit().map_err(|e| classify(path, e))?;
    }
    Ok(notes)
}

fn upgrade_1_to_2(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| UNTITLED.to_string());
    tx.execute(
        "INSERT OR IGNORE INTO meta (key, value) VALUES ('name', ?1)",
        params![stem],
    )
    .map_err(|e| classify(path, e))?;
    Ok(())
}

/// Adds Nodes and the full-text index over title, hook and traits.
/// The index is an external-content FTS5 table kept in step by triggers, so
/// every write in the same transaction updates it. DM Secrets are not indexed.
fn upgrade_2_to_3(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE nodes (
             id INTEGER PRIMARY KEY,
             title TEXT NOT NULL,
             hook TEXT NOT NULL DEFAULT '',
             traits TEXT NOT NULL DEFAULT '[]',
             secrets TEXT NOT NULL DEFAULT ''
         );
         CREATE VIRTUAL TABLE node_fts USING fts5(
             title, hook, traits, content='nodes', content_rowid='id'
         );
         CREATE TRIGGER nodes_ai AFTER INSERT ON nodes BEGIN
             INSERT INTO node_fts (rowid, title, hook, traits)
             VALUES (new.id, new.title, new.hook, new.traits);
         END;
         CREATE TRIGGER nodes_ad AFTER DELETE ON nodes BEGIN
             INSERT INTO node_fts (node_fts, rowid, title, hook, traits)
             VALUES ('delete', old.id, old.title, old.hook, old.traits);
         END;
         CREATE TRIGGER nodes_au AFTER UPDATE ON nodes BEGIN
             INSERT INTO node_fts (node_fts, rowid, title, hook, traits)
             VALUES ('delete', old.id, old.title, old.hook, old.traits);
             INSERT INTO node_fts (rowid, title, hook, traits)
             VALUES (new.id, new.title, new.hook, new.traits);
         END;",
    )
    .map_err(|e| classify(path, e))
}

/// Adds the Label catalogue and the Node-to-Label join table, then seeds the core Labels.
/// Used for both upgraded and newly created Worlds, so the core set is defined in one place.
fn upgrade_3_to_4(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE labels (
             id INTEGER PRIMARY KEY,
             name TEXT NOT NULL UNIQUE COLLATE NOCASE,
             builtin INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE node_labels (
             node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
             label_id INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
             PRIMARY KEY (node_id, label_id)
         );
         CREATE INDEX node_labels_by_label ON node_labels (label_id);",
    )
    .map_err(|e| classify(path, e))?;
    for name in CORE_LABELS {
        tx.execute(
            "INSERT INTO labels (name, builtin) VALUES (?1, 1)",
            params![name],
        )
        .map_err(|e| classify(path, e))?;
    }
    Ok(())
}

/// Opens a World for a write. Always goes through `open_world`, so the file is
/// migrated and version-checked before any command touches it.
pub(crate) fn connect(path: &Path) -> Result<Connection, EngineError> {
    open_world(path)?;
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| classify(path, e))?;
    // SQLite leaves foreign keys off per connection; Edges rely on ON DELETE CASCADE.
    conn.pragma_update(None, "foreign_keys", true)
        .map_err(|e| classify(path, e))?;
    Ok(conn)
}

/// Adds Edges. Each Edge references its two Nodes with ON DELETE CASCADE, so
/// removing a Node (ticket 06) removes its Edges with it.
fn upgrade_4_to_5(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE edges (
             id INTEGER PRIMARY KEY,
             source INTEGER NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
             target INTEGER NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
             predicate TEXT NOT NULL,
             time_state TEXT NOT NULL DEFAULT 'current' CHECK (time_state IN ('current', 'past')),
             certainty TEXT NOT NULL DEFAULT 'canon' CHECK (certainty IN ('canon', 'rumor')),
             containment INTEGER NOT NULL DEFAULT 0 CHECK (containment IN (0, 1)),
             CHECK (source <> target)
         );
         CREATE INDEX edges_source ON edges (source);
         CREATE INDEX edges_target ON edges (target);",
    )
    .map_err(|e| classify(path, e))
}

/// Marks Edges that were made by a mention, so removing the mention can remove them (ADR 0005).
/// Existing Edges were all made by hand, so they default to not from a mention.
fn upgrade_5_to_6(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "ALTER TABLE edges ADD COLUMN from_mention INTEGER NOT NULL DEFAULT 0 CHECK (from_mention IN (0, 1));",
    )
    .map_err(|e| classify(path, e))
}

/// The Tiers every World has from version 7, highest first, with the Labels that start in each (ADR 0017).
/// Each Tier takes the colour slot of its position.
const DEFAULT_TIERS: [(&str, &[&str]); 7] = [
    ("World", &["World"]),
    ("Planet", &["Planet"]),
    ("Continent", &["Continent"]),
    ("Country/Kingdom", &["Country", "Kingdom"]),
    ("City", &["City"]),
    ("Town/Village", &["Town/Village"]),
    ("Dungeon/POI", &["Dungeon/POI"]),
];

/// Adds Tiers (ADR 0017), the Label-to-Tier table and saved custom hop buttons.
/// Tier rows are only created here; the Tier list is fixed in version 7.
fn upgrade_6_to_7(tx: &Transaction, path: &Path) -> Result<Vec<String>, EngineError> {
    // A custom Label called World (any case) becomes the built-in one: same id, same Node assignments.
    tx.execute(
        "UPDATE labels SET name = 'World', builtin = 1 WHERE name = 'World' COLLATE NOCASE",
        [],
    )
    .map_err(|e| classify(path, e))?;
    tx.execute(
        "INSERT INTO labels (name, builtin)
         SELECT 'World', 1 WHERE NOT EXISTS (SELECT 1 FROM labels WHERE name = 'World' COLLATE NOCASE)",
        [],
    )
    .map_err(|e| classify(path, e))?;
    tx.execute_batch(
        "CREATE TABLE tiers (
             id INTEGER PRIMARY KEY,
             name TEXT NOT NULL UNIQUE,
             position INTEGER NOT NULL UNIQUE CHECK (position >= 0),
             colour_slot INTEGER NOT NULL UNIQUE CHECK (colour_slot BETWEEN 0 AND 7)
         );
         CREATE TABLE tier_labels (
             label_id INTEGER PRIMARY KEY REFERENCES labels (id) ON DELETE CASCADE,
             tier_id INTEGER NOT NULL REFERENCES tiers (id) ON DELETE CASCADE
         );
         CREATE INDEX tier_labels_by_tier ON tier_labels (tier_id);
         CREATE TABLE hop_buttons (
             number INTEGER PRIMARY KEY CHECK (number BETWEEN 1 AND 20)
         );",
    )
    .map_err(|e| classify(path, e))?;
    for (position, (name, labels)) in DEFAULT_TIERS.iter().enumerate() {
        tx.execute(
            "INSERT INTO tiers (name, position, colour_slot) VALUES (?1, ?2, ?2)",
            params![*name, position as i64],
        )
        .map_err(|e| classify(path, e))?;
        let tier_id = tx.last_insert_rowid();
        for label in labels.iter() {
            tx.execute(
                "INSERT INTO tier_labels (label_id, tier_id)
                 SELECT id, ?1 FROM labels WHERE name = ?2 COLLATE NOCASE",
                params![tier_id, *label],
            )
            .map_err(|e| classify(path, e))?;
        }
    }
    // Containment must be acyclic (ADR 0016). Walk the containment Edges in id order and keep each
    // one unless it would close a loop with the Edges already kept; the later Edge is demoted.
    let rows: Vec<(i64, i64, i64, String)> = {
        let mut stmt = tx
            .prepare(
                "SELECT id, source, target, predicate FROM edges WHERE containment = 1 ORDER BY id",
            )
            .map_err(|e| classify(path, e))?;
        let collected = stmt
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .map_err(|e| classify(path, e))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| classify(path, e))?;
        collected
    };
    let mut containers: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut demoted = Vec::new();
    for (id, child, container, predicate) in rows {
        if reaches_upwards(&containers, container, child) {
            demoted.push((id, child, container, predicate));
        } else {
            containers.entry(child).or_default().push(container);
        }
    }
    let mut notes = Vec::new();
    for (id, child, container, predicate) in demoted {
        tx.execute(
            "UPDATE edges SET containment = 0 WHERE id = ?1",
            params![id],
        )
        .map_err(|e| classify(path, e))?;
        let child_title = node_title(tx, path, child)?;
        let container_title = node_title(tx, path, container)?;
        notes.push(format!(
            "Edge {id}: \"{child_title}\" {predicate} \"{container_title}\" closed a containment loop, so it is now a plain link."
        ));
    }
    Ok(notes)
}

/// Adds the table of dismissed session proposals (ticket 26). Keyed by the Session Log and the
/// proposal's fingerprint; a Node delete removes its dismissals.
fn upgrade_7_to_8(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE dismissed_proposals (
             session_node_id INTEGER NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
             fingerprint TEXT NOT NULL,
             PRIMARY KEY (session_node_id, fingerprint)
         );",
    )
    .map_err(|e| classify(path, e))
}

/// Seeds the built-in default Label (ticket 03) and gives it to every Node that has no Label, so every
/// Node has at least one. A custom Label of that name (ignoring case) is taken over with its id and
/// assignments, as the World Label was in version 7. Nodes that already have a Label are untouched.
fn upgrade_8_to_9(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute(
        "UPDATE labels SET name = ?1, builtin = 1 WHERE name = ?1 COLLATE NOCASE",
        params![DEFAULT_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    tx.execute(
        "INSERT INTO labels (name, builtin)
         SELECT ?1, 1 WHERE NOT EXISTS (SELECT 1 FROM labels WHERE name = ?1 COLLATE NOCASE)",
        params![DEFAULT_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    tx.execute(
        "INSERT INTO node_labels (node_id, label_id)
         SELECT nodes.id, labels.id FROM nodes, labels
         WHERE labels.name = ?1 COLLATE NOCASE
           AND NOT EXISTS (SELECT 1 FROM node_labels WHERE node_labels.node_id = nodes.id)",
        params![DEFAULT_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    Ok(())
}

/// Gives a Node the default Label. Used by each creation path that is not given Labels.
fn give_default_label(tx: &Transaction, path: &Path, node_id: i64) -> Result<(), EngineError> {
    tx.execute(
        "INSERT INTO node_labels (node_id, label_id)
         SELECT ?1, id FROM labels WHERE name = ?2 COLLATE NOCASE",
        params![node_id, DEFAULT_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    Ok(())
}

/// Adds the derived vector table (Phase 3 ticket 04, ADR 0012): each Node's public and full embedding,
/// tagged with the model that made it and the hash of the text it was made from. Not journaled for undo;
/// a Node delete removes its vectors.
fn upgrade_9_to_10(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE node_vectors (
             node_id INTEGER NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
             kind TEXT NOT NULL CHECK (kind IN ('public', 'full')),
             model TEXT NOT NULL,
             content_hash TEXT NOT NULL,
             vector BLOB NOT NULL,
             PRIMARY KEY (node_id, kind)
         );",
    )
    .map_err(|e| classify(path, e))
}

/// Adds the Lore Assistant's saved conversations (Phase 3 ticket 10, ADR 0023). Not journaled for undo;
/// the id is random and never reused, so a delete can find the same conversation in a Checkpoint.
fn upgrade_10_to_11(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE conversations (
             id TEXT PRIMARY KEY,
             created_ms INTEGER NOT NULL,
             updated_ms INTEGER NOT NULL,
             title TEXT NOT NULL,
             turns INTEGER NOT NULL CHECK (turns >= 0),
             read_secrets INTEGER NOT NULL CHECK (read_secrets IN (0, 1)),
             body TEXT NOT NULL
         );",
    )
    .map_err(|e| classify(path, e))
}

/// Gives each saved conversation a kind, so an onboarding summary is kept beside the assistant's chats (ADR
/// 0023). Every conversation saved before is an assistant chat.
fn upgrade_11_to_12(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "ALTER TABLE conversations ADD COLUMN kind TEXT NOT NULL
             DEFAULT 'assistant' CHECK (kind IN ('assistant', 'onboarding_summary'));",
    )
    .map_err(|e| classify(path, e))
}

/// Adds the built-in World Rules Label (ADR 0027). A custom Label of that name (ignoring case) is taken over
/// with its id and Node assignments, as the Unsorted Label was in version 9. Used for both upgraded and new
/// Worlds, so the Label is defined in one place.
fn upgrade_12_to_13(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute(
        "UPDATE labels SET name = ?1, builtin = 1 WHERE name = ?1 COLLATE NOCASE",
        params![world_rules::WORLD_RULES_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    tx.execute(
        "INSERT INTO labels (name, builtin)
         SELECT ?1, 1 WHERE NOT EXISTS (SELECT 1 FROM labels WHERE name = ?1 COLLATE NOCASE)",
        params![world_rules::WORLD_RULES_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    Ok(())
}

/// Adds the built-in Needs detail Label (ADR 0030). A custom Label of that name (ignoring case) is taken over with
/// its id and Node assignments, as the World Rules Label was in version 13. Used for both upgraded and new Worlds.
fn upgrade_13_to_14(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute(
        "UPDATE labels SET name = ?1, builtin = 1 WHERE name = ?1 COLLATE NOCASE",
        params![NEEDS_DETAIL_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    tx.execute(
        "INSERT INTO labels (name, builtin)
         SELECT ?1, 1 WHERE NOT EXISTS (SELECT 1 FROM labels WHERE name = ?1 COLLATE NOCASE)",
        params![NEEDS_DETAIL_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    Ok(())
}

/// True when `to` is reached from `from` by following containers upwards (child to container).
fn reaches_upwards(containers: &HashMap<i64, Vec<i64>>, from: i64, to: i64) -> bool {
    let mut seen = HashSet::from([from]);
    let mut stack = vec![from];
    while let Some(node) = stack.pop() {
        if node == to {
            return true;
        }
        for &up in containers.get(&node).into_iter().flatten() {
            if seen.insert(up) {
                stack.push(up);
            }
        }
    }
    false
}

fn node_title(tx: &Transaction, path: &Path, id: i64) -> Result<String, EngineError> {
    tx.query_row(
        "SELECT title FROM nodes WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )
    .map_err(|e| classify(path, e))
}

const REVISION_KEY: &str = "revision";

/// The World's revision: a counter that goes up by one in the same transaction as every command
/// that changes World data, so views can tell when to reload. A World with no writes yet is at
/// revision 0; the row is created by the first write.
pub fn world_revision(path: &Path) -> Result<u64, EngineError> {
    let conn = connect(path)?;
    revision_on(&conn, path)
}

fn revision_on(conn: &Connection, path: &Path) -> Result<u64, EngineError> {
    match read_meta(conn, REVISION_KEY).map_err(|e| classify(path, e))? {
        None => Ok(0),
        Some(text) => text
            .parse()
            .map_err(|_| EngineError::CorruptWorld(path.to_path_buf())),
    }
}

/// Moves the revision on by one. Called inside the transaction of every command that changes World data.
pub(crate) fn bump_revision(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, '1')
         ON CONFLICT(key) DO UPDATE SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)",
        params![REVISION_KEY],
    )
    .map_err(|e| classify(path, e))?;
    Ok(())
}

/// The name of a row in the labels or tiers table.
pub(crate) fn name_of(
    conn: &Connection,
    path: &Path,
    table: &str,
    id: i64,
) -> Result<String, EngineError> {
    conn.query_row(
        &format!("SELECT name FROM {table} WHERE id = ?1"),
        params![id],
        |row| row.get(0),
    )
    .map_err(|e| classify(path, e))
}

fn validate_title(title: &str) -> Result<String, EngineError> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        Err(EngineError::InvalidTitle)
    } else if trimmed.contains(mentions::TOKEN_MIDDLE) {
        Err(EngineError::TitleContainsMentionToken)
    } else {
        Ok(trimmed.to_string())
    }
}

/// A Label from the World's catalogue. Built-in Labels ship with every World; the DM can add more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub id: i64,
    pub name: String,
    pub builtin: bool,
}

/// A Node as the DM sees its index card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: i64,
    pub title: String,
    pub hook: String,
    /// The Labels on this Node, sorted by name.
    pub labels: Vec<Label>,
    pub traits: Vec<String>,
    /// Every DM Secret of this Node in the DM's order, each with the Nodes that know it.
    pub secrets: Vec<Secret>,
    /// True while the Node has a title and nothing else (no hook, no traits and no secret).
    pub stub: bool,
    /// True when the Node has more traits than TRAIT_NUDGE_THRESHOLD. Saved anyway.
    pub over_trait_nudge: bool,
    /// True when the Node carries the Session Log Label (ignoring case). The panel reads this flag.
    pub is_session_log: bool,
    /// True when the Node carries the built-in Secret Label (ADR 0034).
    pub secret: bool,
    /// The Nodes that know this secret Node, lowest id first. Empty means nobody. Empty for a Node without the Label.
    pub knowers: Vec<AudienceNode>,
}

/// The editable fields of a Node. Title is required; the rest may be empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeContent {
    pub title: String,
    pub hook: String,
    pub traits: Vec<String>,
    /// The whole list of secrets (see `secrets::write_list`). An empty list deletes every secret of the Node, so there
    /// is no default: a call without it is an error.
    pub secrets: Vec<SecretContent>,
}

/// The number of characters a hook shows: mentions count as the title they display.
pub fn visible_hook_length(text: &str) -> usize {
    mentions::visible_text(text.trim()).chars().count()
}

/// The visible length of a hook being typed, and the limit the engine enforces. Wire form: length,
/// then limit (the UI's hook counter reads both).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct HookLength {
    pub length: usize,
    pub limit: usize,
}

/// The hook-length report for a hook being typed (see `visible_hook_length`).
pub fn hook_length(text: &str) -> HookLength {
    HookLength {
        length: visible_hook_length(text),
        limit: HOOK_LIMIT,
    }
}

/// Trims the card's text and enforces the hard rules. Blank traits are dropped.
fn normalize_text(
    title: &str,
    hook: &str,
    traits: &[String],
) -> Result<(String, String, Vec<String>), EngineError> {
    let title = validate_title(title)?;
    let hook = hook.trim().to_string();
    // A mention counts as the title it shows, not as its stored token.
    let length = mentions::visible_text(&hook).chars().count();
    if length > HOOK_LIMIT {
        return Err(EngineError::HookTooLong {
            length,
            limit: HOOK_LIMIT,
        });
    }
    let traits = traits
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    Ok((title, hook, traits))
}

/// The Known by a secret of the older list gets (`update_node`): nobody when the list names no knower, otherwise its
/// knowers, hiding it. The older list cannot say anything else, so it overwrites whatever the secret had.
fn legacy_known_by(knower_ids: &[i64]) -> KnownByContent {
    if knower_ids.is_empty() {
        KnownByContent {
            scope: KnownByScope::Nobody,
            being_hidden: false,
            knower_ids: Vec::new(),
        }
    } else {
        KnownByContent {
            scope: KnownByScope::Some,
            being_hidden: true,
            knower_ids: knower_ids.to_vec(),
        }
    }
}

/// Replaces every editable field of a Node, with its secrets in the older list form (see `legacy_known_by`). Returns the
/// saved Node. Edits that pass the same group key within a short pause are one undo step.
pub fn update_node(
    path: &Path,
    id: i64,
    content: NodeContent,
    group: Option<&str>,
) -> Result<Node, EngineError> {
    let (title, hook, traits) = normalize_text(&content.title, &content.hook, &content.traits)?;
    let secrets = content
        .secrets
        .into_iter()
        .map(|s| SecretEntry {
            known_by: legacy_known_by(&s.knower_ids),
            id: s.id,
            text: s.text,
        })
        .collect();
    write_card(
        path,
        id,
        CardContent {
            title,
            hook,
            traits,
            secrets,
        },
        group,
    )
}

/// Saves a Node's whole card as the UI sends it: its title, hook, traits, and every secret with its Known by (ADR 0034).
/// Nothing is saved when a check fails, and a save that changes nothing records no Undo step.
pub fn save_card(
    path: &Path,
    id: i64,
    content: CardContent,
    group: Option<&str>,
) -> Result<Node, EngineError> {
    let (title, hook, traits) = normalize_text(&content.title, &content.hook, &content.traits)?;
    write_card(
        path,
        id,
        CardContent {
            title,
            hook,
            traits,
            secrets: content.secrets,
        },
        group,
    )
}

/// The one write behind `save_card` and `update_node`. The content is already trimmed and checked.
fn write_card(
    path: &Path,
    id: i64,
    content: CardContent,
    group: Option<&str>,
) -> Result<Node, EngineError> {
    let traits_json = serde_json::to_string(&content.traits).map_err(io::Error::other)?;
    write_world(path, group, |tx| {
        let old_title = title_of(tx, path, id)?;
        let before = mentions::mentions_of(tx, path, id)?;
        // Only a changed card is written, so a save that changes nothing leaves no journal entry.
        tx.execute(
            "UPDATE nodes SET title = ?1, hook = ?2, traits = ?3
             WHERE id = ?4 AND (title <> ?1 OR hook <> ?2 OR traits <> ?3)",
            params![content.title, content.hook, traits_json, id],
        )
        .map_err(|e| classify(path, e))?;
        secrets::write_list(tx, path, id, &content.secrets)?;
        if old_title != content.title {
            mentions::show_new_title(tx, path, id, &content.title)?;
        }
        mentions::reconcile(tx, path, id, &before)?;
        let node = load_node(tx, path, id)?;
        Ok((node, format!("Edit Node {}", content.title)))
    })
}

fn title_of(conn: &Connection, path: &Path, id: i64) -> Result<String, EngineError> {
    match conn.query_row(
        "SELECT title FROM nodes WHERE id = ?1",
        params![id],
        |row| row.get(0),
    ) {
        Ok(title) => Ok(title),
        Err(rusqlite::Error::QueryReturnedNoRows) => Err(EngineError::NodeNotFound(id)),
        Err(e) => Err(classify(path, e)),
    }
}

/// Creates a Node with only a title, which makes it a Stub. It carries the default Label (ticket 03).
pub fn create_node(path: &Path, title: &str) -> Result<Node, EngineError> {
    let title = validate_title(title)?;
    write_world(path, None, |tx| {
        let id = insert_stub(tx, path, &title)?;
        let node = load_node(tx, path, id)?;
        Ok((node, format!("Create Node {title}")))
    })
}

/// Inserts a Node with only a title and gives it the default Label. The caller validates the title and runs
/// inside a write. Shared by every path that creates a Stub (create_node, accept_session_edge).
pub(crate) fn insert_stub(tx: &Transaction, path: &Path, title: &str) -> Result<i64, EngineError> {
    tx.execute("INSERT INTO nodes (title) VALUES (?1)", params![title])
        .map_err(|e| classify(path, e))?;
    let id = tx.last_insert_rowid();
    give_default_label(tx, path, id)?;
    Ok(id)
}

/// The Node with this id.
pub fn get_node(path: &Path, id: i64) -> Result<Node, EngineError> {
    let conn = connect(path)?;
    load_node(&conn, path, id)
}

/// How many Edges deleting this Node would remove. The UI shows this before asking for confirmation.
pub fn node_deletion_impact(path: &Path, id: i64) -> Result<usize, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, id)?;
    count_edges_touching(&conn, path, id)
}

fn count_edges_touching(conn: &Connection, path: &Path, id: i64) -> Result<usize, EngineError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM edges WHERE source = ?1 OR target = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    Ok(count as usize)
}

/// Deletes a Node. Its Edges and Label assignments go with it (ON DELETE CASCADE),
/// and its full-text entry is removed by trigger. Returns how many Edges were removed.
pub fn delete_node(path: &Path, id: i64) -> Result<usize, EngineError> {
    write_world(path, None, |tx| {
        let title = title_of(tx, path, id)?;
        audiences::refuse_sole_audience(tx, path, id, &title)?;
        let removed = count_edges_touching(tx, path, id)?;
        mentions::show_as_plain_text(tx, path, id, &title)?;
        tx.execute("DELETE FROM nodes WHERE id = ?1", params![id])
            .map_err(|e| classify(path, e))?;
        Ok((removed, format!("Delete Node {title}")))
    })
}

/// Every Node that is still a Stub (title only), oldest first.
pub fn list_stubs(path: &Path) -> Result<Vec<Node>, EngineError> {
    Ok(list_nodes(path)?.into_iter().filter(|n| n.stub).collect())
}

/// Every Node carrying the Needs detail Label (ADR 0030), oldest first: the DM's provisional Nodes.
pub fn list_needs_detail(path: &Path) -> Result<Vec<Node>, EngineError> {
    let conn = connect(path)?;
    collect_nodes(
        &conn,
        path,
        "SELECT n.id, n.title, n.hook, n.traits
         FROM nodes n
         JOIN node_labels nl ON nl.node_id = n.id
         JOIN labels l ON l.id = nl.label_id
         WHERE l.name = ?1 COLLATE NOCASE ORDER BY n.id",
        params![NEEDS_DETAIL_LABEL],
    )
}

/// Every Node in the World, oldest first, each with its Labels. Duplicate titles are all listed.
pub fn list_nodes(path: &Path) -> Result<Vec<Node>, EngineError> {
    let conn = connect(path)?;
    collect_nodes(
        &conn,
        path,
        "SELECT id, title, hook, traits FROM nodes ORDER BY id",
        [],
    )
}

/// Every Node carrying this Label, oldest first. Fails if the Label does not exist.
pub fn list_nodes_with_label(path: &Path, label_id: i64) -> Result<Vec<Node>, EngineError> {
    let conn = connect(path)?;
    require_label(&conn, path, label_id)?;
    collect_nodes(
        &conn,
        path,
        "SELECT n.id, n.title, n.hook, n.traits
         FROM nodes n JOIN node_labels nl ON nl.node_id = n.id
         WHERE nl.label_id = ?1 ORDER BY n.id",
        params![label_id],
    )
}

fn collect_nodes(
    conn: &Connection,
    path: &Path,
    sql: &str,
    args: impl Params,
) -> Result<Vec<Node>, EngineError> {
    let mut stmt = conn.prepare(sql).map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(args, node_from_row)
        .map_err(|e| classify(path, e))?;
    let mut nodes = rows
        .collect::<rusqlite::Result<Vec<Node>>>()
        .map_err(|e| classify(path, e))?;
    attach_labels(conn, path, &mut nodes)?;
    secrets::attach(conn, path, &mut nodes)?;
    Ok(nodes)
}

pub(crate) fn load_node(conn: &Connection, path: &Path, id: i64) -> Result<Node, EngineError> {
    let mut node = match conn.query_row(
        "SELECT id, title, hook, traits FROM nodes WHERE id = ?1",
        params![id],
        node_from_row,
    ) {
        Ok(node) => node,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Err(EngineError::NodeNotFound(id)),
        Err(e) => return Err(classify(path, e)),
    };
    node.labels = labels_of(conn, path, id)?;
    node.is_session_log = is_session_log_labelled(&node.labels);
    secrets::attach(conn, path, std::slice::from_mut(&mut node))?;
    Ok(node)
}

/// Whether a Node's Labels include the Session Log Label. The match ignores case, as the write path does.
fn is_session_log_labelled(labels: &[Label]) -> bool {
    labels
        .iter()
        .any(|l| l.name.eq_ignore_ascii_case(proposals::SESSION_LOG_LABEL))
}

/// Loads many Nodes, Labels included, with one query per chunk of ids plus one Label query.
/// The result is in no particular order; callers match Nodes by id.
pub(crate) fn load_nodes(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<Vec<Node>, EngineError> {
    const CHUNK: usize = 500;
    let mut nodes = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(CHUNK) {
        let marks = vec!["?"; chunk.len()].join(",");
        let sql = format!("SELECT id, title, hook, traits FROM nodes WHERE id IN ({marks})");
        let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), node_from_row)
            .map_err(|e| classify(path, e))?;
        for row in rows {
            nodes.push(row.map_err(|e| classify(path, e))?);
        }
    }
    attach_labels(conn, path, &mut nodes)?;
    secrets::attach(conn, path, &mut nodes)?;
    Ok(nodes)
}

fn node_from_row(row: &rusqlite::Row) -> rusqlite::Result<Node> {
    let traits_json: String = row.get(3)?;
    let traits: Vec<String> = serde_json::from_str(&traits_json).unwrap_or_default();
    let hook: String = row.get(2)?;
    // Labels are classification, not content, so they do not make a Node stop being a Stub. The secrets are not
    // in this row: `secrets::attach` clears the Stub flag of a Node that holds one.
    let stub = hook.is_empty() && traits.is_empty();
    let over_trait_nudge = traits.len() > TRAIT_NUDGE_THRESHOLD;
    Ok(Node {
        id: row.get(0)?,
        title: row.get(1)?,
        hook,
        labels: Vec::new(),
        traits,
        secrets: Vec::new(),
        stub,
        over_trait_nudge,
        is_session_log: false,
        secret: false,
        knowers: Vec::new(),
    })
}

pub(crate) fn label_from_row(row: &rusqlite::Row) -> rusqlite::Result<Label> {
    Ok(Label {
        id: row.get(0)?,
        name: row.get(1)?,
        builtin: row.get::<_, i64>(2)? != 0,
    })
}

fn labels_of(conn: &Connection, path: &Path, node_id: i64) -> Result<Vec<Label>, EngineError> {
    let mut stmt = conn
        .prepare(
            "SELECT l.id, l.name, l.builtin FROM node_labels nl
             JOIN labels l ON l.id = nl.label_id
             WHERE nl.node_id = ?1 ORDER BY l.name",
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![node_id], label_from_row)
        .map_err(|e| classify(path, e))?;
    rows.collect::<rusqlite::Result<Vec<Label>>>()
        .map_err(|e| classify(path, e))
}

/// Fills in the Labels of many Nodes with one query.
fn attach_labels(conn: &Connection, path: &Path, nodes: &mut [Node]) -> Result<(), EngineError> {
    let mut stmt = conn
        .prepare(
            "SELECT nl.node_id, l.id, l.name, l.builtin FROM node_labels nl
             JOIN labels l ON l.id = nl.label_id ORDER BY l.name",
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                Label {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    builtin: row.get::<_, i64>(3)? != 0,
                },
            ))
        })
        .map_err(|e| classify(path, e))?;
    let mut by_node: HashMap<i64, Vec<Label>> = HashMap::new();
    for row in rows {
        let (node_id, label) = row.map_err(|e| classify(path, e))?;
        by_node.entry(node_id).or_default().push(label);
    }
    for node in nodes.iter_mut() {
        node.labels = by_node.remove(&node.id).unwrap_or_default();
        node.is_session_log = is_session_log_labelled(&node.labels);
    }
    Ok(())
}

/// Every Label in the catalogue, built-in and custom, by name.
pub fn list_labels(path: &Path) -> Result<Vec<Label>, EngineError> {
    let conn = connect(path)?;
    let mut stmt = conn
        .prepare("SELECT id, name, builtin FROM labels ORDER BY name")
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], label_from_row)
        .map_err(|e| classify(path, e))?;
    rows.collect::<rusqlite::Result<Vec<Label>>>()
        .map_err(|e| classify(path, e))
}

/// Adds a custom Label to the catalogue. The name is trimmed and must be unique ignoring case.
pub fn create_label(path: &Path, name: &str) -> Result<Label, EngineError> {
    let name = validate_label_name(name)?;
    write_world(path, None, |tx| {
        let inserted = tx.execute(
            "INSERT INTO labels (name, builtin) VALUES (?1, 0)",
            params![name],
        );
        match inserted {
            Ok(_) => {
                let step = format!("Create Label {name}");
                let label = Label {
                    id: tx.last_insert_rowid(),
                    name: name.clone(),
                    builtin: false,
                };
                Ok((label, step))
            }
            Err(e) if e.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
                Err(EngineError::DuplicateLabel(name))
            }
            Err(e) => Err(classify(path, e)),
        }
    })
}

/// Renames a custom Label. The name is trimmed and must be non-empty and unique ignoring case, except that
/// a case-only change to the Label's own name is allowed. The Label keeps its id, so Node and Tier
/// assignments are unchanged. Built-in Labels are refused.
pub fn rename_label(path: &Path, id: i64, name: &str) -> Result<Label, EngineError> {
    let name = validate_label_name(name)?;
    // A rename to the exact current name changes nothing, so it writes nothing: no revision bump, no undo step.
    // Built-in and unknown Labels are still refused first.
    {
        let conn = connect(path)?;
        let (current, builtin) = label_name_and_kind(&conn, path, id)?;
        if builtin {
            return Err(EngineError::BuiltInLabel(current));
        }
        if current == name {
            return Ok(Label {
                id,
                name: current,
                builtin: false,
            });
        }
    }
    write_world(path, None, |tx| {
        let (old_name, builtin) = label_name_and_kind(tx, path, id)?;
        if builtin {
            return Err(EngineError::BuiltInLabel(old_name));
        }
        let taken: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM labels WHERE name = ?1 COLLATE NOCASE AND id != ?2",
                params![name, id],
                |row| row.get(0),
            )
            .map_err(|e| classify(path, e))?;
        if taken > 0 {
            return Err(EngineError::DuplicateLabel(name));
        }
        tx.execute(
            "UPDATE labels SET name = ?1 WHERE id = ?2",
            params![name, id],
        )
        .map_err(|e| classify(path, e))?;
        let label = Label {
            id,
            name: name.clone(),
            builtin: false,
        };
        Ok((label, format!("Rename Label {old_name} to {name}")))
    })
}

/// Deletes a custom Label and its Tier membership, as one undoable step. Built-in Labels are refused, and so is a
/// Label still on any Node: the refusal lists every Node that uses it. Delete never detaches Labels from Nodes.
pub fn delete_label(path: &Path, id: i64) -> Result<(), EngineError> {
    write_world(path, None, |tx| {
        let (name, builtin) = label_name_and_kind(tx, path, id)?;
        if builtin {
            return Err(EngineError::BuiltInLabel(name));
        }
        let node_ids: Vec<i64> = {
            let mut stmt = tx
                .prepare("SELECT node_id FROM node_labels WHERE label_id = ?1 ORDER BY node_id")
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map(params![id], |row| row.get(0))
                .map_err(|e| classify(path, e))?;
            rows.collect::<Result<Vec<i64>, _>>()
                .map_err(|e| classify(path, e))?
        };
        if !node_ids.is_empty() {
            return Err(EngineError::LabelInUse {
                name,
                count: node_ids.len(),
                node_ids,
            });
        }
        tx.execute("DELETE FROM labels WHERE id = ?1", params![id])
            .map_err(|e| classify(path, e))?;
        Ok(((), format!("Delete Label {name}")))
    })
}

/// The name and built-in flag of a Label, or LabelNotFound when no Label has this id.
fn label_name_and_kind(
    tx: &Connection,
    path: &Path,
    id: i64,
) -> Result<(String, bool), EngineError> {
    tx.query_row(
        "SELECT name, builtin FROM labels WHERE id = ?1",
        params![id],
        |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0)),
    )
    .map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => EngineError::LabelNotFound(id),
        other => classify(path, other),
    })
}

/// Replaces the Labels on a Node with exactly these Labels, so add, remove and swap are one call.
/// Duplicate ids are stored once. Nothing changes if any id or the Node is missing.
pub fn set_node_labels(path: &Path, node_id: i64, label_ids: &[i64]) -> Result<Node, EngineError> {
    write_world(path, None, |tx| {
        let title = title_of(tx, path, node_id)?;
        if label_ids.is_empty() {
            return Err(EngineError::NodeNeedsLabel);
        }
        for id in label_ids {
            require_label(tx, path, *id)?;
        }
        let was_secret = secrets::has_secret_label(tx, path, node_id)?;
        tx.execute(
            "DELETE FROM node_labels WHERE node_id = ?1",
            params![node_id],
        )
        .map_err(|e| classify(path, e))?;
        for id in label_ids {
            tx.execute(
                "INSERT OR IGNORE INTO node_labels (node_id, label_id) VALUES (?1, ?2)",
                params![node_id, *id],
            )
            .map_err(|e| classify(path, e))?;
        }
        // A secret Node keeps no public vector, and the one it had goes in this write, not at the next refresh.
        embeddings::drop_secret_public_vectors(tx, path, Some(node_id))?;
        // A Node that loses the Secret Label loses its Known by list too, so adding the Label again starts empty.
        if was_secret && !secrets::has_secret_label(tx, path, node_id)? {
            secrets::clear_node_knowers(tx, path, node_id)?;
        }
        let node = load_node(tx, path, node_id)?;
        Ok((node, format!("Change Labels on {title}")))
    })
}

pub(crate) fn require_label(conn: &Connection, path: &Path, id: i64) -> Result<(), EngineError> {
    let found: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM labels WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    if found == 0 {
        Err(EngineError::LabelNotFound(id))
    } else {
        Ok(())
    }
}

fn validate_label_name(name: &str) -> Result<String, EngineError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        Err(EngineError::InvalidLabelName)
    } else {
        Ok(trimmed.to_string())
    }
}

/// Where a new World named `name` goes by default: the worlds folder inside the OS user-data directory.
pub fn default_world_path(data_dir: &Path, name: &str) -> Result<PathBuf, EngineError> {
    let name = validate_name(name)?;
    let stem: String = name
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let stem = stem.trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        return Err(EngineError::InvalidName);
    }
    Ok(data_dir
        .join(WORLDS_FOLDER)
        .join(format!("{stem}.{WORLD_EXTENSION}")))
}

/// A World on the recent list. Wire form: the path is text (as stored), then name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentWorld {
    #[serde(serialize_with = "path_text")]
    pub path: PathBuf,
    pub name: String,
}

/// Serialises a path as the text it is stored as (lossy only for a name that is not UTF-8).
fn path_text<P: AsRef<Path>, S: serde::Serializer>(
    path: &P,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&path.as_ref().to_string_lossy())
}

/// Recent Worlds, newest first, skipping files that no longer exist.
/// A missing or damaged list is treated as empty so the app always starts.
pub fn recent_worlds(list_file: &Path) -> Result<Vec<RecentWorld>, EngineError> {
    Ok(read_recent(list_file)
        .into_iter()
        .filter(|w| w.path.is_file())
        .collect())
}

/// Puts an opened World at the top of the recent list.
pub fn record_recent_world(list_file: &Path, info: &WorldInfo) -> Result<(), EngineError> {
    let mut list = read_recent(list_file);
    list.retain(|w| w.path != info.path);
    list.insert(
        0,
        RecentWorld {
            path: info.path.clone(),
            name: info.name.clone(),
        },
    );
    list.truncate(RECENT_LIMIT);
    if let Some(parent) = list_file.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&list).map_err(io::Error::other)?;
    fs::write(list_file, text)?;
    Ok(())
}

fn read_recent(list_file: &Path) -> Vec<RecentWorld> {
    fs::read_to_string(list_file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Whether an Edge is true of the World now or only used to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeState {
    Current,
    Past,
}

impl TimeState {
    /// Reads the word the UI sends for a state: `current` or `past`. Any other word is refused, and
    /// nothing changes.
    pub fn from_word(word: &str) -> Result<TimeState, EngineError> {
        match word {
            "current" => Ok(TimeState::Current),
            "past" => Ok(TimeState::Past),
            other => Err(EngineError::UnknownTimeState(other.to_string())),
        }
    }
}

/// Whether an Edge is established lore or unconfirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Certainty {
    Canon,
    Rumor,
}

impl Certainty {
    /// Reads the word the UI sends for a certainty: `canon` or `rumor`. Any other word is refused, and
    /// nothing changes.
    pub fn from_word(word: &str) -> Result<Certainty, EngineError> {
        match word {
            "canon" => Ok(Certainty::Canon),
            "rumor" => Ok(Certainty::Rumor),
            other => Err(EngineError::UnknownCertainty(other.to_string())),
        }
    }
}

/// A directed, named link between two Nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub id: i64,
    pub source: i64,
    pub target: i64,
    pub predicate: String,
    pub time_state: TimeState,
    pub certainty: Certainty,
    pub containment: bool,
    /// True when the Edge comes from a secret and follows it: who knows it is the knowers of those secrets (ADR 0034).
    pub secret: bool,
    /// How widely the Edge is known (ADR 0034). None in a View as, where it would tell the Audience who else knows
    /// the Edge; the DM always has it.
    pub level: Option<KnownByLevel>,
}

impl Edge {
    /// Only a current, canon containment Edge is structural: it places Nodes in the hierarchy and
    /// takes part in the loop rule. Past and rumored ones are history or hearsay (ADRs 0015, 0016).
    pub fn is_structural(&self) -> bool {
        self.containment
            && self.time_state == TimeState::Current
            && self.certainty == Certainty::Canon
    }
}

/// Which way an Edge points relative to the Node whose card lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeDirection {
    Outgoing,
    Incoming,
}

/// An Edge as listed on one Node's card: its direction and the Node at the other end.
/// Wire form: the Edge's fields at the top level, then direction, other_id and other_title (the UI's
/// Edges list reads them flat).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeEdge {
    #[serde(flatten)]
    pub edge: Edge,
    pub direction: EdgeDirection,
    pub other_id: i64,
    pub other_title: String,
}

fn validate_predicate(predicate: &str) -> Result<String, EngineError> {
    let trimmed = predicate.trim();
    if trimmed.is_empty() {
        Err(EngineError::InvalidPredicate)
    } else {
        Ok(trimmed.to_string())
    }
}

pub(crate) fn require_node(conn: &Connection, path: &Path, id: i64) -> Result<(), EngineError> {
    match conn.query_row("SELECT 1 FROM nodes WHERE id = ?1", params![id], |_| Ok(())) {
        Ok(()) => Ok(()),
        Err(rusqlite::Error::QueryReturnedNoRows) => Err(EngineError::NodeNotFound(id)),
        Err(e) => Err(classify(path, e)),
    }
}

/// Connects `source` to `target` with a named, directed Edge. New Edges are
/// current and canon. Self-loops and missing Nodes are rejected.
pub fn create_edge(
    path: &Path,
    source: i64,
    target: i64,
    predicate: &str,
    containment: bool,
) -> Result<Edge, EngineError> {
    let predicate = validate_predicate(predicate)?;
    if source == target && !containment {
        return Err(EngineError::SelfLoop);
    }
    write_world(path, None, |tx| {
        require_node(tx, path, source)?;
        require_node(tx, path, target)?;
        if source == target {
            // The table forbids a self-Edge, so the shared loop check would never see it: refuse
            // it here with the same error (a plain self-link was refused above as `SelfLoop`).
            let title = title_of(tx, path, source)?;
            return Err(EngineError::ContainmentLoop {
                child: title.clone(),
                container: title.clone(),
                chain: vec![title],
            });
        }
        let edge = insert_edge(tx, path, source, target, &predicate, containment)?;
        Ok((edge, format!("Create Edge {predicate}")))
    })
}

/// Inserts a current, canon Edge and returns it. The caller has checked the Nodes and the Predicate and runs inside
/// a write. Shared by create_edge and accept_session_edge.
pub(crate) fn insert_edge(
    tx: &Transaction,
    path: &Path,
    source: i64,
    target: i64,
    predicate: &str,
    containment: bool,
) -> Result<Edge, EngineError> {
    tx.execute(
        "INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, ?3, ?4)",
        params![source, target, predicate, containment],
    )
    .map_err(|e| classify(path, e))?;
    load_edge(tx, path, tx.last_insert_rowid())
}

/// A child Node and the Edge from its parent to it, created together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildNode {
    pub node: Node,
    pub edge: Edge,
}

/// Creates a Node titled `title` and an Edge from it to `parent_id` (the child is the source,
/// the container the target), in one transaction: either both exist afterwards or neither does.
/// This is the Tab child-creation command. The Edge is current and canon; `containment` says
/// whether it is a hierarchy link.
pub fn create_child_node(
    path: &Path,
    parent_id: i64,
    title: &str,
    predicate: &str,
    containment: bool,
) -> Result<ChildNode, EngineError> {
    let title = validate_title(title)?;
    let predicate = validate_predicate(predicate)?;
    write_world(path, None, |tx| {
        require_node(tx, path, parent_id)?;
        let parent = title_of(tx, path, parent_id)?;
        tx.execute("INSERT INTO nodes (title) VALUES (?1)", params![title])
            .map_err(|e| classify(path, e))?;
        let child_id = tx.last_insert_rowid();
        give_default_label(tx, path, child_id)?;
        tx.execute(
            "INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, ?3, ?4)",
            params![child_id, parent_id, predicate, containment],
        )
        .map_err(|e| classify(path, e))?;
        let edge = load_edge(tx, path, tx.last_insert_rowid())?;
        let node = load_node(tx, path, child_id)?;
        Ok((
            ChildNode { node, edge },
            format!("Create Node {title} inside {parent}"),
        ))
    })
}

/// Changes the Predicate of an Edge. Returns the saved Edge.
pub fn rename_edge(path: &Path, id: i64, predicate: &str) -> Result<Edge, EngineError> {
    let predicate = validate_predicate(predicate)?;
    write_world(path, None, |tx| {
        let changed = tx
            .execute(
                "UPDATE edges SET predicate = ?1, from_mention = 0 WHERE id = ?2",
                params![predicate, id],
            )
            .map_err(|e| classify(path, e))?;
        if changed == 0 {
            return Err(EngineError::EdgeNotFound(id));
        }
        let edge = load_edge(tx, path, id)?;
        Ok((edge, format!("Rename Edge to {predicate}")))
    })
}

/// Sets or clears an Edge's containment flag. The Edge keeps its direction (source to target).
/// Turning containment on is refused, and nothing changes, if it would close a loop (checked in
/// the shared write path, see `structure`).
pub fn set_edge_containment(path: &Path, id: i64, containment: bool) -> Result<Edge, EngineError> {
    let current = {
        let conn = connect(path)?;
        load_edge(&conn, path, id)?
    };
    if current.containment == containment {
        return Ok(current);
    }
    write_world(path, None, |tx| {
        let edge = load_edge(tx, path, id)?;
        tx.execute(
            "UPDATE edges SET containment = ?1 WHERE id = ?2",
            params![containment, id],
        )
        .map_err(|e| classify(path, e))?;
        let saved = load_edge(tx, path, id)?;
        let step = if containment {
            format!("Make Edge {} containment", edge.predicate)
        } else {
            format!("Make Edge {} a plain link", edge.predicate)
        };
        Ok((saved, step))
    })
}

/// Swaps an Edge's source and target (hardening decision 6). The predicate, Time State, Certainty,
/// containment flag stay as they were; the mention flag is cleared, since a reversed Edge is the
/// DM's own and the new source's text never mentioned it. A structural Edge that would close a loop
/// in its new direction is refused by the shared write path (see `structure`), and nothing changes.
/// One undo step restores the original direction.
pub fn reverse_edge(path: &Path, id: i64) -> Result<Edge, EngineError> {
    write_world(path, None, |tx| {
        let edge = load_edge(tx, path, id)?;
        tx.execute(
            "UPDATE edges SET source = ?1, target = ?2, from_mention = 0 WHERE id = ?3",
            params![edge.target, edge.source, id],
        )
        .map_err(|e| classify(path, e))?;
        let saved = load_edge(tx, path, id)?;
        Ok((saved, format!("Reverse Edge {}", edge.predicate)))
    })
}

/// Removes one Edge. Its Nodes are untouched.
pub fn delete_edge(path: &Path, id: i64) -> Result<(), EngineError> {
    write_world(path, None, |tx| {
        let predicate: String = tx
            .query_row(
                "SELECT predicate FROM edges WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => EngineError::EdgeNotFound(id),
                e => classify(path, e),
            })?;
        tx.execute("DELETE FROM edges WHERE id = ?1", params![id])
            .map_err(|e| classify(path, e))?;
        Ok(((), format!("Delete Edge {predicate}")))
    })
}

/// The Edge with this id.
pub fn get_edge(path: &Path, id: i64) -> Result<Edge, EngineError> {
    let conn = connect(path)?;
    load_edge(&conn, path, id)
}

/// Every Edge touching a Node, outgoing and incoming, oldest first, each with the
/// Node at its other end.
pub fn edges_of_node(path: &Path, node_id: i64) -> Result<Vec<NodeEdge>, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, node_id)?;
    let mut stmt = conn
        .prepare(
            &format!(
                "SELECT e.id, e.source, e.target, e.predicate, e.time_state, e.certainty, e.containment,
                        e.secret{}, n.id, n.title
                 FROM edges e
                 JOIN nodes n ON n.id = CASE WHEN e.source = ?1 THEN e.target ELSE e.source END
                 WHERE e.source = ?1 OR e.target = ?1
                 ORDER BY e.id",
                known_by::known_by_columns("e")
            ),
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![node_id], |row| {
            let source: i64 = row.get(1)?;
            Ok(NodeEdge {
                edge: edge_from_row(row)?,
                direction: if source == node_id {
                    EdgeDirection::Outgoing
                } else {
                    EdgeDirection::Incoming
                },
                other_id: row.get(11)?,
                other_title: row.get(12)?,
            })
        })
        .map_err(|e| classify(path, e))?;
    rows.collect::<rusqlite::Result<Vec<NodeEdge>>>()
        .map_err(|e| classify(path, e))
}

pub(crate) fn load_edge(conn: &Connection, path: &Path, id: i64) -> Result<Edge, EngineError> {
    match conn.query_row(
        &format!(
            "SELECT id, source, target, predicate, time_state, certainty, containment, secret{}
             FROM edges WHERE id = ?1",
            known_by::known_by_columns("edges")
        ),
        params![id],
        edge_from_row,
    ) {
        Ok(edge) => Ok(edge),
        Err(rusqlite::Error::QueryReturnedNoRows) => Err(EngineError::EdgeNotFound(id)),
        Err(e) => Err(classify(path, e)),
    }
}

/// Reads the first eight columns of an Edge row, then the Known by columns (`known_by::known_by_columns`). The CHECK
/// constraints in the schema guarantee the enum text is one of the known values.
pub(crate) fn edge_from_row(row: &rusqlite::Row) -> rusqlite::Result<Edge> {
    let time_text: String = row.get(4)?;
    let certainty_text: String = row.get(5)?;
    let time_state = match time_text.as_str() {
        "current" => TimeState::Current,
        "past" => TimeState::Past,
        _ => {
            return Err(rusqlite::Error::InvalidColumnType(
                4,
                time_text,
                rusqlite::types::Type::Text,
            ))
        }
    };
    let certainty = match certainty_text.as_str() {
        "canon" => Certainty::Canon,
        "rumor" => Certainty::Rumor,
        _ => {
            return Err(rusqlite::Error::InvalidColumnType(
                5,
                certainty_text,
                rusqlite::types::Type::Text,
            ))
        }
    };
    let secret: bool = row.get(7)?;
    let scope_text: String = row.get(8)?;
    let scope = known_by::scope_from_text(&scope_text).ok_or_else(|| {
        rusqlite::Error::InvalidColumnType(8, scope_text, rusqlite::types::Type::Text)
    })?;
    let being_hidden: bool = row.get(9)?;
    let link_level: String = row.get(10)?;
    Ok(Edge {
        id: row.get(0)?,
        source: row.get(1)?,
        target: row.get(2)?,
        predicate: row.get(3)?,
        time_state,
        certainty,
        containment: row.get(6)?,
        secret,
        level: Some(known_by::edge_level(
            secret,
            scope,
            being_hidden,
            &link_level,
        )),
    })
}
