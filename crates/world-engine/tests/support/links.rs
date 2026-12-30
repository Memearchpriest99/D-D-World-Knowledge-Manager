//! Secret links (ADR 0034, secrets-and-knowers ticket 06): the World the link tests share, and who knows an Edge as the
//! engine's answers give it: its Known by, the older list of Audiences, and what View as hides.
use std::path::{Path, PathBuf};

use tempfile::{tempdir, TempDir};
use world_engine::{
    create_node, create_world, edge_audiences_of_node, edge_known_by_of_node, edges_of_node,
    get_edge, get_node, hidden_in_view, list_nodes, save_card, update_node, CardContent, Edge,
    EdgeDirection, EdgeFilter, KnownBy, KnownByContent, KnownByLevel, KnownByScope, NodeContent,
    SecretContent, SecretEntry,
};

/// Duke Perrin holds the secrets. The Boar Guard and the Old Mill are what they name. Silas Quint and Lady Ysra are who
/// may know them. No two Nodes are linked.
pub struct Cards {
    _dir: TempDir,
    pub path: PathBuf,
    pub silas: i64,
    pub ysra: i64,
    pub guard: i64,
    pub mill: i64,
    pub duke: i64,
}

pub fn cards() -> Cards {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let node = |title: &str| create_node(&path, title).unwrap().id;
    let (silas, ysra, guard, mill, duke) = (
        node("Silas Quint"),
        node("Lady Ysra"),
        node("Boar Guard"),
        node("Old Mill"),
        node("Duke Perrin"),
    );
    Cards {
        _dir: dir,
        path,
        silas,
        ysra,
        guard,
        mill,
        duke,
    }
}

pub fn choice(scope: KnownByScope, being_hidden: bool, knower_ids: &[i64]) -> KnownByContent {
    KnownByContent {
        scope,
        being_hidden,
        knower_ids: knower_ids.to_vec(),
    }
}

pub fn everyone() -> KnownByContent {
    choice(KnownByScope::Everyone, false, &[])
}

pub fn only(knower_ids: &[i64]) -> KnownByContent {
    choice(KnownByScope::Some, false, knower_ids)
}

pub fn hidden_by(knower_ids: &[i64]) -> KnownByContent {
    choice(KnownByScope::Some, true, knower_ids)
}

pub fn nobody() -> KnownByContent {
    choice(KnownByScope::Nobody, false, &[])
}

/// Who knows a Node, as the DM reads it.
#[track_caller]
pub fn node_known_by(path: &Path, node: i64) -> KnownBy {
    get_node(path, node)
        .unwrap()
        .known_by
        .expect("the DM reads who knows a Node")
}

/// These Nodes know it and hide it, as a Secret Node had it before. No Nodes is Nobody.
pub fn secret_to(knower_ids: &[i64]) -> KnownByContent {
    if knower_ids.is_empty() {
        nobody()
    } else {
        hidden_by(knower_ids)
    }
}

/// What a card sends to leave a Known by as it was read.
pub fn sent_back(known: &KnownBy) -> KnownByContent {
    KnownByContent {
        scope: known.scope,
        being_hidden: known.being_hidden,
        knower_ids: known.knowers.iter().map(|k| k.id).collect(),
    }
}

/// A secret that is new to the card, with its Known by.
pub fn new_entry(text: impl Into<String>, known_by: KnownByContent) -> SecretEntry {
    SecretEntry {
        id: None,
        text: text.into(),
        known_by,
    }
}

/// A Node's secrets, as the card sends them back when the DM changed nothing.
pub fn entries(path: &Path, node: i64) -> Vec<SecretEntry> {
    get_node(path, node)
        .unwrap()
        .secrets
        .into_iter()
        .map(|s| SecretEntry {
            id: Some(s.id),
            text: s.text,
            known_by: sent_back(&s.known_by.expect("the DM reads who knows a secret")),
        })
        .collect()
}

/// A secret that is new to the card, in the older form: nobody knows it, or its knowers are hiding it.
pub fn secret(text: impl Into<String>, knower_ids: &[i64]) -> SecretContent {
    SecretContent {
        id: None,
        text: text.into(),
        knower_ids: knower_ids.to_vec(),
    }
}

/// The Nodes that do not have this Edge hidden from them in View as, lowest id first.
pub fn viewers(path: &Path, edge: i64) -> Vec<i64> {
    let sees = |audience: i64| {
        let filter = EdgeFilter {
            audience: Some(audience),
            ..EdgeFilter::default()
        };
        !hidden_in_view(path, filter)
            .unwrap()
            .edge_ids
            .contains(&edge)
    };
    let nodes = list_nodes(path).unwrap();
    nodes.iter().map(|n| n.id).filter(|&id| sees(id)).collect()
}

/// Who knows this Edge by the older list of Audiences, read from the Edges of either end. None is an Edge with no entry,
/// which is one known to everyone.
pub fn listed(path: &Path, edge: i64) -> Option<Vec<i64>> {
    let ends = get_edge(path, edge).unwrap();
    let from = |node: i64| {
        edge_audiences_of_node(path, node)
            .unwrap()
            .into_iter()
            .find(|e| e.edge_id == edge)
            .map(|e| e.audiences.iter().map(|n| n.id).collect::<Vec<i64>>())
    };
    let found = from(ends.source);
    assert_eq!(found, from(ends.target), "both ends list the same knowers");
    found
}

/// The Known by of an Edge, read from the Edges of either end. Every Edge has an entry, whatever its level.
#[track_caller]
pub fn known_by(path: &Path, edge: i64) -> KnownBy {
    let ends = get_edge(path, edge).unwrap();
    let from = |node: i64| {
        edge_known_by_of_node(path, node)
            .unwrap()
            .into_iter()
            .find(|e| e.edge_id == edge)
            .expect("every Edge of a Node is listed")
            .known_by
    };
    let found = from(ends.source);
    assert_eq!(found, from(ends.target), "both ends say the same");
    assert_eq!(Some(found.level), ends.level, "the Edge has the same level");
    found
}

/// Exactly this is who knows the Edge, in every answer about it. Neither end may be a secret Node.
#[track_caller]
pub fn assert_known(path: &Path, edge: i64, expected: &KnownByContent) {
    match expected.scope {
        KnownByScope::Everyone => return assert_public(path, edge),
        KnownByScope::Nobody => assert_eq!(expected.knower_ids, [] as [i64; 0]),
        KnownByScope::Some => assert_ne!(expected.knower_ids, [] as [i64; 0]),
    }
    let known = known_by(path, edge);
    assert_eq!(&sent_back(&known), expected);
    let level = match (expected.scope, expected.being_hidden) {
        (KnownByScope::Nobody, _) => KnownByLevel::Unknown,
        (_, true) => KnownByLevel::Secret,
        (_, false) => KnownByLevel::LittleKnown,
    };
    assert_eq!(known.level, level);
    assert_eq!(viewers(path, edge), expected.knower_ids, "who sees it");
    assert_eq!(
        listed(path, edge).as_ref(),
        Some(&expected.knower_ids),
        "who the older list names"
    );
}

/// The Edge is secret and exactly these Nodes know it. An empty list is nobody. Neither end may be a secret Node.
#[track_caller]
pub fn assert_known_by(path: &Path, edge: i64, knowers: &[i64]) {
    assert_eq!(viewers(path, edge), knowers, "who sees the link in View as");
    assert_eq!(
        listed(path, edge).as_deref(),
        Some(knowers),
        "who the older list names; a link nobody knows has an empty entry, not none"
    );
    let known = known_by(path, edge);
    let ids: Vec<i64> = known.knowers.iter().map(|k| k.id).collect();
    assert_eq!(ids, knowers, "who its Known by names");
    let expected = if knowers.is_empty() {
        (KnownByScope::Nobody, false, KnownByLevel::Unknown)
    } else {
        (KnownByScope::Some, true, KnownByLevel::Secret)
    };
    assert_eq!((known.scope, known.being_hidden, known.level), expected);
}

/// The Edge is known to everyone.
#[track_caller]
pub fn assert_public(path: &Path, edge: i64) {
    let everyone: Vec<i64> = list_nodes(path).unwrap().iter().map(|n| n.id).collect();
    assert_eq!(viewers(path, edge), everyone, "who sees the Edge");
    assert_eq!(listed(path, edge), None, "who the older list names");
    let known = known_by(path, edge);
    assert_eq!(
        (known.scope, known.being_hidden, known.level),
        (KnownByScope::Everyone, false, KnownByLevel::Public)
    );
    assert_eq!(known.knowers, []);
}

impl Cards {
    /// The stored token for a mention of this Node.
    pub fn at(&self, id: i64) -> String {
        format!("@[{}](node:{id})", get_node(&self.path, id).unwrap().title)
    }

    /// Saves a Node's whole card, keeping its title.
    pub fn write(&self, id: i64, hook: &str, secrets: Vec<SecretContent>) {
        self.write_in(id, hook, secrets, None);
    }

    pub fn write_in(&self, id: i64, hook: &str, secrets: Vec<SecretContent>, group: Option<&str>) {
        let content = NodeContent {
            title: get_node(&self.path, id).unwrap().title,
            hook: hook.into(),
            secrets,
            ..Default::default()
        };
        update_node(&self.path, id, content, group).unwrap();
    }

    /// Saves the Duke's card with these secrets and no other text.
    pub fn save(&self, secrets: Vec<SecretEntry>) {
        self.save_in(secrets, None);
    }

    pub fn save_in(&self, secrets: Vec<SecretEntry>, group: Option<&str>) {
        save_card(&self.path, self.duke, self.card("", secrets), group).unwrap();
    }

    /// The Duke's card as the UI sends it.
    pub fn card(&self, hook: &str, secrets: Vec<SecretEntry>) -> CardContent {
        CardContent {
            title: get_node(&self.path, self.duke).unwrap().title,
            hook: hook.into(),
            traits: vec![],
            secrets,
        }
    }

    /// Every Edge from one Node to another, oldest first.
    pub fn edges(&self, from: i64, to: i64) -> Vec<Edge> {
        edges_of_node(&self.path, from)
            .unwrap()
            .into_iter()
            .filter(|e| e.direction == EdgeDirection::Outgoing && e.other_id == to)
            .map(|e| e.edge)
            .collect()
    }

    /// The id of the one Edge from one Node to another.
    #[track_caller]
    pub fn link(&self, from: i64, to: i64) -> i64 {
        let edges = self.edges(from, to);
        assert_eq!(edges.len(), 1, "one Edge from {from} to {to}: {edges:?}");
        edges[0].id
    }

    /// The Duke reports to the Boar Guard, by a secret these Nodes know. Returns the link.
    pub fn duke_reports(&self, knower_ids: &[i64]) -> i64 {
        let text = format!("He reports to {}.", self.at(self.guard));
        self.write(self.duke, "", vec![secret(text, knower_ids)]);
        self.link(self.duke, self.guard)
    }
}
