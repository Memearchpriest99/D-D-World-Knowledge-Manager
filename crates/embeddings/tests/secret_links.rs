//! The Lore Assistant is given a link that a secret made like any other Edge (ADR 0034, amendment of 2026-12-30): in the
//! lore of both ends and as something to cite, with no switch to turn on. Nobody is told who knows it.
use std::path::PathBuf;
use std::sync::Arc;

use embeddings::{
    ask, lore_context, shared_embedding_model, Answer, AnswerKind, Citation, Conversation,
    LoreContext, ASSISTANT_KIND,
};
use inference::{Ai, Cancel, FakeBackend, Priority};
use tempfile::TempDir;
use world_engine::{
    create_node, create_world, edges_of_node, parse_model_tiers, rename_edge, stale_embeddings,
    store_embedding, update_node, ModelTiers, NodeContent, SecretContent,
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

    fn lore(&self) -> LoreContext {
        lore_context(&self.world, &[self.duke, self.hand], true).unwrap()
    }

    /// Embeds every stale vector, then asks about the Duke. The model answers with a citation of the Quiet Hand.
    fn ask(&self) -> (Answer, String) {
        for job in stale_embeddings(&self.world, &model()).unwrap() {
            let vector = self.ai.embed(&job.text, Priority::Background).unwrap();
            let hash = &job.content_hash;
            store_embedding(&self.world, job.node_id, job.index, &model(), hash, &vector).unwrap();
        }
        let reply = format!("He has a friend [{}].", self.hand);
        self.fake.set_reply(ASSISTANT_KIND, &reply);
        let answer = ask(
            &self.ai,
            &model(),
            &self.world,
            &Conversation::default(),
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
fn the_lore_of_both_ends_has_the_link_and_names_no_knower() {
    let rig = rig();

    let lore = rig.lore();

    assert_eq!(edge_counts(&lore), [1, 1]);
    let text = lore.to_text();
    let line = format!("- Duke Perrin is mentioned Quiet Hand [{}]", rig.hand);
    assert!(text.contains(&line), "{text}");
    assert!(!format!("{lore:?} {text}").contains("Zorvath"));
}

#[test]
fn a_renamed_link_is_given_by_its_name_even_when_its_secret_is_gone() {
    let rig = rig();
    rename_edge(&rig.world, rig.link(), "bankrolls").unwrap();
    for with_secret in [true, false] {
        rig.save_duke("Lord of the marches.", with_secret);
        let text = rig.lore().to_text();
        assert!(text.contains("Duke Perrin bankrolls Quiet Hand"), "{text}");
    }
}

#[test]
fn the_link_is_sent_and_can_be_cited_and_no_knower_is_named() {
    let rig = rig();
    let (answer, sent) = rig.ask();
    assert!(
        sent.contains("Duke Perrin is mentioned Quiet Hand"),
        "{sent}"
    );
    assert_eq!(ids(&answer.citations), [rig.hand]);
    assert!(!sent.contains("Zorvath"), "{sent}");
    assert!(!format!("{answer:?}").contains("Zorvath"), "{answer:?}");
}
