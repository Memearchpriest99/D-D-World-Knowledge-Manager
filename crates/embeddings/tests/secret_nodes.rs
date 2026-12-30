//! Nothing about a secret Node is kept from the DM (ADR 0034, amendment of 2026-12-30): with no switch to turn on, the Lore
//! Assistant and the search find it, use it, cite it and keep every earlier turn about it. One test per path to the prompt:
//! search by meaning, the keyword fallback, the lore entries, their Edges, citations, World Rules, and earlier turns.
//! Nobody is told who knows it.
use std::path::PathBuf;
use std::sync::Arc;

use embeddings::{
    ask, lore_context, open_saved_conversation, retrieve, save_chat, search,
    shared_embedding_model, Answer, AnswerKind, ChatTurn, Citation, Conversation, FallbackReason,
    ASSISTANT_KIND, CONTEXT_NODES,
};
use inference::{Ai, Cancel, FakeBackend, Gpu, Priority};
use tempfile::TempDir;
use world_engine::{
    create_edge, create_node, create_world, list_labels, parse_model_tiers, save_conversation,
    set_edge_audiences, set_node_known_by, set_node_labels, stale_embeddings, store_embedding,
    update_node, ConversationKind, ConversationRecord, KnownByContent, KnownByScope, ModelTiers,
    NodeContent, SecretContent,
};

const MIB: u64 = 1024 * 1024;
/// Low enough for the fake's word-overlap scores, high enough that texts sharing no word stay out.
const MIN: f32 = 0.1;

/// Words that belong to the secret Node alone: its title, hook and secret, and its Edge.
const HIDDEN_LORE: [&str; 4] = ["Quiet Hand", "poisoners", "Stonemere", "bankrolls"];
/// Only Known by lists name this Node.
const KNOWER: &str = "Zorvath Kreel";
const ABOUT_DUKE: &str = "Who is Duke Perrin of the marches?";
const ABOUT_CULT: &str = "Which cabal has poisoners beneath Stonemere?";

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

fn model() -> String {
    shared_embedding_model(&tiers()).unwrap()
}

fn rtx() -> Gpu {
    FakeBackend::gpu(1, "RTX", 7899 * MIB, 7131 * MIB, false)
}

fn tiny_gpu() -> Gpu {
    FakeBackend::gpu(0, "Intel(R) UHD Graphics", 4096 * MIB, 1800 * MIB, true)
}

/// The Duke is public. The Quiet Hand is a secret Node with a secret of its own, known by the knower. The Duke
/// bankrolls it, which is his only Edge.
struct Rig {
    _dir: TempDir,
    fake: Arc<FakeBackend>,
    ai: Ai,
    world: PathBuf,
    duke: i64,
    cult: i64,
    knower: i64,
}

fn rig_on(gpu: Gpu) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(FakeBackend::new(vec![gpu]));
    let ai = Ai::new(fake.clone(), tiers(), dir.path().join("ai.json"));
    ai.start();
    let world = dir.path().join("campaign.world");
    create_world(&world, "Eldermarch").unwrap();
    let mut rig = Rig {
        _dir: dir,
        fake,
        ai,
        world,
        duke: 0,
        cult: 0,
        knower: 0,
    };
    rig.duke = rig.node("Duke Perrin", "Lord of the marches.", None);
    rig.cult = rig.node(
        "The Quiet Hand",
        "A cabal of poisoners.",
        Some("It meets beneath Stonemere."),
    );
    rig.knower = rig.node(KNOWER, "", None);
    rig.set_labels(rig.cult, &["Faction"]);
    rig.hide(rig.cult);
    rig.edge(rig.duke, rig.cult, "bankrolls");
    rig
}

fn rig() -> Rig {
    rig_on(rtx())
}

impl Rig {
    /// Makes a Node one that only the knower knows, and hides.
    fn hide(&self, node: i64) {
        let hidden = KnownByContent {
            scope: KnownByScope::Some,
            being_hidden: true,
            knower_ids: vec![self.knower],
        };
        set_node_known_by(&self.world, node, hidden).unwrap();
    }

    fn node(&self, title: &str, hook: &str, secret: Option<&str>) -> i64 {
        let id = create_node(&self.world, title).unwrap().id;
        let content = NodeContent {
            title: title.into(),
            hook: hook.into(),
            secrets: secret
                .map(|text| SecretContent {
                    text: text.into(),
                    ..Default::default()
                })
                .into_iter()
                .collect(),
            ..Default::default()
        };
        update_node(&self.world, id, content, None).unwrap();
        id
    }

    fn set_labels(&self, node: i64, names: &[&str]) {
        let labels = list_labels(&self.world).unwrap();
        let ids: Vec<i64> = names
            .iter()
            .map(|name| labels.iter().find(|l| l.name == *name).unwrap().id)
            .collect();
        set_node_labels(&self.world, node, &ids).unwrap();
    }

    fn edge(&self, source: i64, target: i64, predicate: &str) -> i64 {
        create_edge(&self.world, source, target, predicate, false)
            .unwrap()
            .id
    }

    /// Embeds every stale vector now, as the background refresh would.
    fn index(&self) {
        for job in stale_embeddings(&self.world, &model()).unwrap() {
            let vector = self.ai.embed(&job.text, Priority::Background).unwrap();
            let hash = &job.content_hash;
            store_embedding(&self.world, job.node_id, &model(), hash, &vector).unwrap();
        }
    }

    /// The ids a retrieval returns, as the assistant asks for it.
    fn retrieved(&self, question: &str) -> Vec<i64> {
        retrieve(&self.ai, &model(), &self.world, question, CONTEXT_NODES)
            .unwrap()
            .hits
            .iter()
            .map(|h| h.id)
            .collect()
    }

    fn ask(&self, conversation: &Conversation, question: &str) -> Answer {
        ask(
            &self.ai,
            &model(),
            &self.world,
            conversation,
            question,
            MIN,
            &mut |_| {},
            &Cancel::new(),
        )
        .unwrap()
    }

    /// Every message of the last prompt.
    fn sent(&self) -> String {
        let request = self.fake.requests().pop().expect("the model was asked");
        assert_eq!(request.kind, ASSISTANT_KIND);
        let messages = request.messages.iter().map(|m| m.content.as_str());
        messages.collect::<Vec<_>>().join("\n")
    }
}

/// A new conversation, as the app starts one.
fn chat() -> Conversation {
    Conversation::default()
}

fn assert_has_hidden_lore(text: &str, what: &str) {
    for lore in HIDDEN_LORE {
        assert!(text.contains(lore), "{what} lacks {lore:?}: {text}");
    }
}

fn ids(citations: &[Citation]) -> Vec<i64> {
    citations.iter().map(|c| c.id).collect()
}

// ---- search --------------------------------------------------------------------------------------

#[test]
fn search_by_meaning_finds_a_secret_node_in_the_assistant_and_the_search_box_alike() {
    let rig = rig();
    rig.index();

    assert_eq!(rig.retrieved(ABOUT_CULT).first(), Some(&rig.cult));
    let found = search(&rig.ai, &model(), &rig.world, ABOUT_CULT).unwrap();
    assert_eq!(found.hits.first().map(|h| h.id), Some(rig.cult));
}

#[test]
fn the_keyword_fallback_finds_a_secret_node_in_the_assistant_and_the_search_box_alike() {
    // Without AI, and with AI before anything is indexed.
    for (gpu, reason) in [
        (tiny_gpu(), FallbackReason::AiUnavailable),
        (rtx(), FallbackReason::NotIndexed),
    ] {
        let rig = rig_on(gpu);
        let question = "the poisoners and Duke Perrin";

        let answer = rig.ask(&chat(), question);
        let found = search(&rig.ai, &model(), &rig.world, question).unwrap();

        assert_eq!(answer.kind, AnswerKind::Keyword);
        assert_eq!(answer.fallback, Some(reason));
        assert_eq!(found.fallback, Some(reason));
        for hits in [&answer.hits, &found.hits] {
            let mut hits: Vec<i64> = hits.iter().map(|h| h.id).collect();
            hits.sort_unstable();
            assert_eq!(hits, [rig.duke, rig.cult]);
        }
        // Keywords read titles and hooks only, so a word that is only in a secret text finds nothing.
        assert!(rig.ask(&chat(), "Stonemere").hits.is_empty());
    }
}

// ---- the lore entries ----------------------------------------------------------------------------

#[test]
fn a_secret_node_its_secret_and_every_edge_that_touches_it_are_in_the_lore_context() {
    let rig = rig();
    let mill = rig.node("The Mill", "", None);
    rig.edge(rig.cult, rig.duke, "bankrolls in turn");
    rig.edge(rig.duke, mill, "owns");

    let lore = lore_context(&rig.world, &[rig.duke, rig.cult]).unwrap();

    assert_eq!(
        lore.nodes.iter().map(|n| n.id).collect::<Vec<_>>(),
        [rig.duke, rig.cult]
    );
    let edges: Vec<&str> = lore.nodes[0]
        .edges
        .iter()
        .map(|e| e.predicate.as_str())
        .collect();
    assert_eq!(edges, ["bankrolls", "bankrolls in turn", "owns"]);
    assert_eq!(ids(&lore.citable()), [rig.duke, rig.cult, mill]);
    let text = lore.to_text();
    assert_has_hidden_lore(&text, "the lore context");
    assert!(
        text.contains(&format!(
            "- Duke Perrin bankrolls The Quiet Hand [{}]",
            rig.cult
        )),
        "{text}"
    );
}

// ---- the answer ----------------------------------------------------------------------------------

#[test]
fn a_secret_node_is_found_used_and_cited() {
    let rig = rig();
    rig.index();
    let reply = format!("It is a cabal [{}].", rig.cult);
    rig.fake.set_reply(ASSISTANT_KIND, &reply);

    let answer = rig.ask(&chat(), ABOUT_CULT);

    assert_eq!(answer.kind, AnswerKind::Answer);
    assert_eq!(ids(&answer.sources)[0], rig.cult);
    assert_eq!(ids(&answer.citations), [rig.cult]);
    assert_has_hidden_lore(&rig.sent(), "the prompt");
}

#[test]
fn no_known_by_list_of_a_node_a_secret_or_an_edge_is_sent() {
    let rig = rig();
    let content = NodeContent {
        title: "Duke Perrin".into(),
        hook: "Lord of the marches.".into(),
        secrets: vec![SecretContent {
            id: None,
            text: "He is a changeling.".into(),
            knower_ids: vec![rig.knower],
        }],
        ..Default::default()
    };
    update_node(&rig.world, rig.duke, content, None).unwrap();
    let mill = rig.node("The Mill", "", None);
    let owns = rig.edge(rig.duke, mill, "owns");
    set_edge_audiences(&rig.world, owns, &[rig.knower]).unwrap();
    let rule = rig.node("No spellcasting", "Magic is not cast.", None);
    rig.set_labels(rule, &["World Rules"]);
    rig.hide(rule);
    rig.index();

    let context = lore_context(&rig.world, &[rig.duke, rig.cult]).unwrap();
    let answer = rig.ask(&chat(), ABOUT_DUKE);

    let sent = rig.sent();
    for lore in ["The Quiet Hand", "changeling", "The Mill", "Magic is not"] {
        assert!(sent.contains(lore), "{lore}: {sent}");
    }
    for (what, text) in [
        ("the lore context", format!("{context:?}")),
        ("the prompt", sent),
        ("the answer", format!("{answer:?}")),
    ] {
        assert!(!text.contains("Zorvath"), "{what} names a knower: {text}");
    }
}

// ---- the system message --------------------------------------------------------------------------

#[test]
fn a_world_rule_that_is_a_secret_node_is_pinned_with_its_secret_and_can_be_cited() {
    let rig = rig();
    rig.set_labels(rig.cult, &["World Rules"]);
    let rule = rig.node("No spellcasting", "Magic is not cast.", None);
    rig.set_labels(rule, &["World Rules"]);
    rig.index();
    let reply = format!("By [{}] and [{}].", rig.cult, rule);
    rig.fake.set_reply(ASSISTANT_KIND, &reply);

    let answer = rig.ask(&chat(), ABOUT_DUKE);

    let request = rig.fake.requests().pop().expect("the model was asked");
    let system = &request.messages[0].content;
    for text in [
        "A cabal of poisoners.",
        "It meets beneath Stonemere.",
        "Magic is not cast.",
    ] {
        assert!(system.contains(text), "{text}: {system}");
    }
    assert_eq!(ids(&answer.citations), [rig.cult, rule]);
}

// ---- earlier turns -------------------------------------------------------------------------------

/// An answered turn as it was saved, with the Nodes it drew on and cited then.
fn turn(text: &str, sources: &[i64], citations: &[i64]) -> ChatTurn {
    let nodes = |ids: &[i64]| {
        ids.iter()
            .map(|&id| Citation {
                id,
                title: "Title then".into(),
            })
            .collect()
    };
    ChatTurn {
        question: "Tell me more.".into(),
        answer: Answer {
            kind: AnswerKind::Answer,
            text: text.into(),
            sources: nodes(sources),
            citations: nodes(citations),
            ..Answer::default()
        },
    }
}

#[test]
fn no_earlier_turn_is_left_out_because_it_is_about_a_secret_node() {
    let rig = rig();
    rig.index();
    // One drew on the secret Node, one cited it, and one only names it.
    let conversation = Conversation {
        turns: vec![
            turn("SOURCE-TURN", &[rig.cult], &[]),
            turn("CITED-TURN", &[rig.duke], &[rig.duke, rig.cult]),
            turn("NAMED-TURN: he pays the QUIET hand.", &[rig.duke], &[]),
        ],
    };

    rig.ask(&conversation, ABOUT_DUKE);

    let sent = rig.sent();
    for mark in ["SOURCE-TURN", "CITED-TURN", "NAMED-TURN"] {
        assert!(sent.contains(mark), "{mark}: {sent}");
    }
}

#[test]
fn a_chat_saved_with_the_old_switch_continues_with_every_turn_and_with_secrets() {
    for switch in [true, false] {
        let rig = rig();
        rig.index();
        let told = Conversation {
            turns: vec![
                turn("They meet beneath a mill.", &[rig.cult], &[rig.cult]),
                turn("PUBLIC-TURN", &[rig.duke], &[rig.duke]),
            ],
        };
        let saved = save_chat(&rig.world, None, &told).unwrap();
        // What an older version wrote: the switch as it was left, and an answer that read secrets.
        let mut body = serde_json::to_value(&told).unwrap();
        body["includeSecrets"] = switch.into();
        body["turns"][0]["answer"]["includeSecrets"] = true.into();
        body["turns"][1]["answer"]["includeSecrets"] = false.into();
        let record = ConversationRecord {
            kind: ConversationKind::Assistant,
            title: saved.title,
            turns: 2,
            body: body.to_string(),
        };
        save_conversation(&rig.world, Some(&saved.id), &record).unwrap();

        let reopened = open_saved_conversation(&rig.world, &saved.id)
            .unwrap()
            .conversation;
        rig.ask(&reopened, ABOUT_CULT);

        let sent = rig.sent();
        assert!(
            sent.contains("They meet beneath a mill."),
            "{switch}: {sent}"
        );
        assert!(sent.contains("PUBLIC-TURN"), "{switch}: {sent}");
        assert_has_hidden_lore(&sent, "the prompt");
    }
}
