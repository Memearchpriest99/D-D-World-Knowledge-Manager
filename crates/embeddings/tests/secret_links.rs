//! With secrets off, the Lore Assistant is not given a link that a secret made (ADR 0034, secrets-and-knowers ticket 06),
//! neither in the lore nor as something to cite, though both Nodes at its ends are public. With secrets on it is given like
//! any other Edge, and nobody is told who knows it.
use std::path::PathBuf;
use std::sync::Arc;

use embeddings::{
    ask, lore_context, shared_embedding_model, Answer, AnswerKind, Citation, Conversation,
    LoreContext, ASSISTANT_KIND, CONTEXT_EDGES_PER_NODE,
};
use inference::{Ai, Cancel, FakeBackend, Priority};
use tempfile::TempDir;
use world_engine::{
    create_edge, create_node, create_world, edges_of_node, parse_model_tiers, rename_edge,
    stale_embeddings, store_embedding, update_node, ModelTiers, NodeContent, SecretContent,
};

const MIB: u64 = 1024 * 1024;
/// Low enough for the fake's word-overlap scores, high enough that texts sharing no word stay out.
const MIN: f32 = 0.1;
const ABOUT_DUKE: &str = "Who is Duke Perrin of the marches?";
/// Only the Known by list of the secret names this Node.
const KNOWER: &str = "Zorvath Kreel";

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

fn model() -> String {
    shared_embedding_model(&tiers()).unwrap()
}

/// Duke Perrin's secret says that he pays the Quiet Hand, and the knower knows it. Both Nodes are public, and the link is
/// their only Edge.
struct Rig {
    _dir: TempDir,
    fake: Arc<FakeBackend>,
    ai: Ai,
    world: PathBuf,
    knower: i64,
    hand: i64,
    duke: i64,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let gpu = FakeBackend::gpu(1, "RTX", 7899 * MIB, 7131 * MIB, false);
    let fake = Arc::new(FakeBackend::new(vec![gpu]));
    let ai = Ai::new(fake.clone(), tiers(), dir.path().join("ai.json"));
    ai.start();
    let world = dir.path().join("campaign.world");
    create_world(&world, "Eldermarch").unwrap();
    let node = |title: &str| create_node(&world, title).unwrap().id;
    let (knower, hand, duke) = (node(KNOWER), node("Quiet Hand"), node("Duke Perrin"));
    let rig = Rig {
        _dir: dir,
        fake,
        ai,
        world,
        knower,
        hand,
        duke,
    };
    rig.save_duke("Lord of the marches.", true);
    rig
}

impl Rig {
    fn save_duke(&self, hook: &str, with_secret: bool) {
        let secret = SecretContent {
            id: None,
            text: format!("He pays @[Quiet Hand](node:{}).", self.hand),
            knower_ids: vec![self.knower],
        };
        let content = NodeContent {
            title: "Duke Perrin".into(),
            hook: hook.into(),
            secrets: with_secret.then_some(secret).into_iter().collect(),
            ..Default::default()
        };
        update_node(&self.world, self.duke, content, None).unwrap();
    }

    fn link(&self) -> i64 {
        let edges = edges_of_node(&self.world, self.duke).unwrap();
        assert_eq!(edges.len(), 1);
        edges[0].edge.id
    }

    fn lore(&self, include_secrets: bool) -> LoreContext {
        lore_context(&self.world, &[self.duke, self.hand], include_secrets).unwrap()
    }

    /// Embeds every stale vector, then asks about the Duke. The model answers with a citation of the Quiet Hand.
    fn ask(&self, include_secrets: bool) -> (Answer, String) {
        for job in stale_embeddings(&self.world, &model()).unwrap() {
            let vector = self.ai.embed(&job.text, Priority::Background).unwrap();
            let hash = &job.content_hash;
            store_embedding(&self.world, job.node_id, job.index, &model(), hash, &vector).unwrap();
        }
        let reply = format!("He has a friend [{}].", self.hand);
        self.fake.set_reply(ASSISTANT_KIND, &reply);
        let conversation = Conversation {
            include_secrets,
            ..Conversation::default()
        };
        let answer = ask(
            &self.ai,
            &model(),
            &self.world,
            &conversation,
            ABOUT_DUKE,
            MIN,
            &mut |_| {},
            &Cancel::new(),
        )
        .unwrap();
        assert_eq!(answer.kind, AnswerKind::Answer);
        let request = self.fake.requests().pop().expect("the model was asked");
        assert_eq!(request.kind, ASSISTANT_KIND);
        let sent: Vec<&str> = request
            .messages
            .iter()
            .map(|m| m.content.as_str())
            .collect();
        (answer, sent.join("\n"))
    }
}

fn ids(citations: &[Citation]) -> Vec<i64> {
    citations.iter().map(|c| c.id).collect()
}

fn edge_counts(lore: &LoreContext) -> Vec<usize> {
    lore.nodes.iter().map(|n| n.edges.len()).collect()
}

#[test]
fn with_secrets_off_the_lore_of_neither_end_has_the_link() {
    let rig = rig();

    let off = rig.lore(false);
    assert_eq!(edge_counts(&off), [0, 0], "{}", off.to_text());
    let alone = lore_context(&rig.world, &[rig.duke], false).unwrap();
    assert_eq!(ids(&alone.citable()), [rig.duke]);
    assert!(!format!("{alone:?}").contains("Quiet Hand"));

    let on = rig.lore(true);
    assert_eq!(edge_counts(&on), [1, 1]);
    let line = format!("- Duke Perrin is mentioned Quiet Hand [{}]", rig.hand);
    assert!(on.to_text().contains(&line), "{}", on.to_text());
    assert!(!format!("{on:?} {}", on.to_text()).contains("Zorvath"));
}

#[test]
fn a_renamed_link_is_left_out_too_and_so_is_one_whose_secret_is_gone() {
    let rig = rig();
    rename_edge(&rig.world, rig.link(), "bankrolls").unwrap();
    for with_secret in [true, false] {
        rig.save_duke("Lord of the marches.", with_secret);
        assert_eq!(edge_counts(&rig.lore(false)), [0, 0], "{with_secret}");
        let on = rig.lore(true).to_text();
        assert!(on.contains("Duke Perrin bankrolls Quiet Hand"), "{on}");
    }
}

#[test]
fn a_public_mention_of_the_same_node_gives_the_link_with_secrets_off() {
    let rig = rig();
    assert_eq!(edge_counts(&rig.lore(false)), [0, 0]);
    rig.save_duke(
        &format!("Seen with @[Quiet Hand](node:{}).", rig.hand),
        true,
    );
    assert_eq!(edge_counts(&rig.lore(false)), [1, 1]);
}

#[test]
fn links_left_out_take_no_place_in_the_limit_of_edges_per_node() {
    let rig = rig();
    // More links than the limit, all older than the public Edges.
    let mut text = String::new();
    for i in 0..=CONTEXT_EDGES_PER_NODE {
        let den = create_node(&rig.world, &format!("Den {i}")).unwrap().id;
        text.push_str(&format!("@[Den {i}](node:{den}) "));
    }
    let content = NodeContent {
        title: "Duke Perrin".into(),
        secrets: vec![SecretContent {
            text,
            ..Default::default()
        }],
        ..Default::default()
    };
    update_node(&rig.world, rig.duke, content, None).unwrap();
    let roads: Vec<i64> = (0..CONTEXT_EDGES_PER_NODE)
        .map(|i| {
            let road = create_node(&rig.world, &format!("Road {i}")).unwrap().id;
            create_edge(&rig.world, rig.duke, road, "holds", false).unwrap();
            road
        })
        .collect();

    let off = lore_context(&rig.world, &[rig.duke], false).unwrap();

    let shown: Vec<i64> = off.nodes[0].edges.iter().map(|e| e.other_id).collect();
    assert_eq!(shown, roads);
}

#[test]
fn with_secrets_off_the_link_is_not_sent_cited_or_listed_with_the_answer() {
    let rig = rig();
    let (answer, sent) = rig.ask(false);
    assert!(sent.contains("Lord of the marches."), "{sent}");
    for leak in ["Quiet Hand", "is mentioned", "Zorvath"] {
        assert!(!sent.contains(leak), "the prompt has {leak:?}: {sent}");
        assert!(!format!("{answer:?}").contains(leak), "{answer:?}");
    }
    assert!(answer.citations.is_empty());
    assert_eq!(ids(&answer.sources), [rig.duke]);
}

#[test]
fn with_secrets_on_the_link_is_sent_and_can_be_cited_and_no_knower_is_named() {
    let rig = rig();
    let (answer, sent) = rig.ask(true);
    assert!(
        sent.contains("Duke Perrin is mentioned Quiet Hand"),
        "{sent}"
    );
    assert_eq!(ids(&answer.citations), [rig.hand]);
    assert!(answer.include_secrets, "the answer read secrets");
    assert!(!sent.contains("Zorvath"), "{sent}");
    assert!(!format!("{answer:?}").contains("Zorvath"), "{answer:?}");
}
