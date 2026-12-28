//! With secrets off, nothing the Lore Assistant sends the model or gives back holds a secret Node or an Edge that touches
//! one (ADR 0034, secrets-and-knowers ticket 05). One leak test per path to the prompt: search by meaning, the keyword
//! fallback, the lore entries, their Edges, citations, World Rules, the timeline, earlier turns and saved conversations.
//! With secrets on the Node is found, used and cited, and nobody is told who knows it.
use std::path::PathBuf;
use std::sync::Arc;

use embeddings::{
    ask, lore_context, open_saved_conversation, retrieve, save_chat, search,
    shared_embedding_model, Answer, AnswerKind, ChatTurn, Citation, Conversation, FallbackReason,
    ASSISTANT_KIND, CONTEXT_EDGES_PER_NODE, CONTEXT_NODES,
};
use inference::{Ai, Cancel, FakeBackend, Gpu, Priority};
use tempfile::TempDir;
use world_engine::{
    create_edge, create_node, create_world, list_labels, parse_model_tiers, save_calendar,
    save_eras, set_edge_audiences, set_node_dates, set_node_knowers, set_node_labels,
    stale_embeddings, store_embedding, update_node, CalendarDate, CalendarInput, DateEntry,
    DatePrecision, EraInput, ModelTiers, MonthInput, NodeContent, NotationKind, SecretContent,
};

const MIB: u64 = 1024 * 1024;
/// Low enough for the fake's word-overlap scores, high enough that texts sharing no word stay out.
const MIN: f32 = 0.1;

/// Every word that belongs to the secret Node alone. No question that must not leak uses one.
const LEAKS: [&str; 4] = ["Quiet Hand", "poisoners", "Stonemere", "bankrolls"];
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
    rig.set_labels(rig.cult, &["Faction", "Secret"]);
    set_node_knowers(&rig.world, rig.cult, &[rig.knower]).unwrap();
    rig.edge(rig.duke, rig.cult, "bankrolls");
    rig
}

fn rig() -> Rig {
    rig_on(rtx())
}

impl Rig {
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
            store_embedding(&self.world, job.node_id, job.index, &model(), hash, &vector).unwrap();
        }
    }

    /// The ids a retrieval returns, as the assistant asks for it.
    fn retrieved(&self, question: &str, include_secrets: bool) -> Vec<i64> {
        retrieve(
            &self.ai,
            &model(),
            &self.world,
            question,
            include_secrets,
            CONTEXT_NODES,
        )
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

    fn requests(&self) -> usize {
        self.fake
            .requests()
            .iter()
            .filter(|r| r.kind == ASSISTANT_KIND)
            .count()
    }

    /// Every message of the last prompt.
    fn sent(&self) -> String {
        let request = self.fake.requests().pop().expect("the model was asked");
        assert_eq!(request.kind, ASSISTANT_KIND);
        let messages = request.messages.iter().map(|m| m.content.as_str());
        messages.collect::<Vec<_>>().join("\n")
    }
}

fn chat(include_secrets: bool) -> Conversation {
    Conversation {
        include_secrets,
        ..Conversation::default()
    }
}

fn assert_no_leak(text: &str, what: &str) {
    for leak in LEAKS {
        assert!(!text.contains(leak), "{what} contains {leak:?}: {text}");
    }
}

fn ids(citations: &[Citation]) -> Vec<i64> {
    citations.iter().map(|c| c.id).collect()
}

// ---- search --------------------------------------------------------------------------------------

#[test]
fn with_secrets_off_search_by_meaning_never_returns_a_secret_node() {
    let rig = rig();
    rig.index();

    assert!(!rig.retrieved(ABOUT_CULT, false).contains(&rig.cult));
    let box_hits = search(&rig.ai, &model(), &rig.world, ABOUT_CULT, false).unwrap();
    assert_no_leak(&format!("{box_hits:?}"), "the search box");
    let answer = rig.ask(&chat(false), ABOUT_CULT);
    assert_eq!(answer.kind, AnswerKind::NotInWorld);
    assert_eq!(rig.requests(), 0, "there is nothing to ask the model about");

    assert_eq!(rig.retrieved(ABOUT_CULT, true).first(), Some(&rig.cult));
}

#[test]
fn with_secrets_off_the_keyword_fallback_never_returns_a_secret_node() {
    // Without AI, and with AI before anything is indexed.
    for (gpu, reason) in [
        (tiny_gpu(), FallbackReason::AiUnavailable),
        (rtx(), FallbackReason::NotIndexed),
    ] {
        let rig = rig_on(gpu);
        let off = rig.ask(&chat(false), "the poisoners and Duke Perrin");
        assert_eq!(off.kind, AnswerKind::Keyword);
        assert_eq!(off.fallback, Some(reason));
        let hits: Vec<i64> = off.hits.iter().map(|h| h.id).collect();
        assert_eq!(hits, [rig.duke]);
        assert_no_leak(&format!("{off:?}"), "the keyword answer");
        assert!(!off.include_secrets);
    }
}

#[test]
fn with_secrets_on_the_keyword_fallback_finds_a_secret_node_and_marks_the_answer() {
    let rig = rig_on(tiny_gpu());

    let on = rig.ask(&chat(true), "poisoners");
    assert_eq!(on.kind, AnswerKind::Keyword);
    assert_eq!(on.hits.len(), 1);
    assert_eq!(on.hits[0].id, rig.cult);
    assert!(on.include_secrets, "it shows what the DM keeps secret");

    // Keywords read no secret text, so an answer without a secret Node is not marked.
    let public = rig.ask(&chat(true), "Perrin");
    assert_eq!(public.hits.len(), 1);
    assert!(!public.include_secrets);
    assert!(rig.ask(&chat(true), "Stonemere").hits.is_empty());
}

#[test]
fn the_label_takes_effect_in_the_next_question_without_a_refresh() {
    let rig = rig();
    rig.set_labels(rig.cult, &["Faction"]);
    rig.index();
    assert!(rig.retrieved(ABOUT_CULT, false).contains(&rig.cult));

    rig.set_labels(rig.cult, &["Faction", "Secret"]);

    assert!(!rig.retrieved(ABOUT_CULT, false).contains(&rig.cult));
    rig.ask(&chat(false), ABOUT_DUKE);
    assert_no_leak(&rig.sent(), "the prompt");
}

// ---- the lore entries ----------------------------------------------------------------------------

#[test]
fn with_secrets_off_a_secret_node_is_no_lore_entry_even_when_it_is_asked_for_by_id() {
    let rig = rig();
    let ids = [rig.cult, rig.duke];

    let off = lore_context(&rig.world, &ids, false).unwrap();
    assert_eq!(
        off.nodes.iter().map(|n| n.id).collect::<Vec<_>>(),
        [rig.duke]
    );
    assert_no_leak(&format!("{off:?}"), "the lore context");

    let on = lore_context(&rig.world, &ids, true).unwrap();
    assert_eq!(on.nodes.len(), 2);
    assert!(on.to_text().contains("A cabal of poisoners."));
}

#[test]
fn with_secrets_off_no_edge_that_touches_a_secret_node_reaches_the_lore_context() {
    let rig = rig();
    let mill = rig.node("The Mill", "", None);
    rig.edge(rig.cult, rig.duke, "bankrolls in turn");
    rig.edge(rig.duke, mill, "owns");

    let off = lore_context(&rig.world, &[rig.duke], false).unwrap();
    let edges: Vec<&str> = off.nodes[0]
        .edges
        .iter()
        .map(|e| e.predicate.as_str())
        .collect();
    assert_eq!(edges, ["owns"]);
    assert_eq!(ids(&off.citable()), [rig.duke, mill]);
    assert_no_leak(&format!("{off:?} {}", off.to_text()), "the lore context");

    let on = lore_context(&rig.world, &[rig.duke], true).unwrap();
    assert_eq!(on.nodes[0].edges.len(), 3);
    assert!(on.to_text().contains(&format!(
        "- Duke Perrin bankrolls The Quiet Hand [{}]",
        rig.cult
    )));
}

#[test]
fn hidden_edges_take_no_place_in_the_limit_of_edges_per_node() {
    let rig = rig();
    // With the first Edge, more secret Edges than the limit, all older than the public ones.
    for i in 0..CONTEXT_EDGES_PER_NODE {
        rig.edge(rig.duke, rig.cult, &format!("bankrolls again {i}"));
    }
    let mut roads = Vec::new();
    for i in 0..CONTEXT_EDGES_PER_NODE + 2 {
        let road = rig.node(&format!("Road {i}"), "", None);
        rig.edge(rig.duke, road, "holds");
        roads.push(road);
    }

    let off = lore_context(&rig.world, &[rig.duke], false).unwrap();

    let shown: Vec<i64> = off.nodes[0].edges.iter().map(|e| e.other_id).collect();
    assert_eq!(shown, roads[..CONTEXT_EDGES_PER_NODE]);
}

#[test]
fn a_node_that_only_holds_a_secret_reaches_the_model_as_before() {
    let rig = rig();
    let mill = rig.node("The Mill", "It grinds barley.", Some("It is haunted."));
    rig.edge(rig.duke, mill, "owns");
    rig.index();

    let answer = rig.ask(&chat(false), "Who owns The Mill that grinds barley?");

    assert!(ids(&answer.sources).contains(&mill));
    let sent = rig.sent();
    assert!(sent.contains(&format!(
        "[{mill}] The Mill (Unsorted)\nHook: It grinds barley."
    )));
    assert!(sent.contains("Duke Perrin"), "its Edges too: {sent}");
    assert!(!sent.contains("haunted"), "{sent}");
}

// ---- the answer ----------------------------------------------------------------------------------

#[test]
fn with_secrets_off_no_secret_node_is_sent_cited_or_listed_with_the_answer() {
    let rig = rig();
    rig.set_labels(rig.cult, &["Secret", "Needs detail"]);
    rig.index();
    let reply = format!("The Duke is named in [{}] and [{}].", rig.duke, rig.cult);
    rig.fake.set_reply(ASSISTANT_KIND, &reply);

    let answer = rig.ask(&chat(false), ABOUT_DUKE);

    assert_eq!(answer.kind, AnswerKind::Answer);
    assert_no_leak(&rig.sent(), "the prompt");
    assert_eq!(ids(&answer.citations), [rig.duke]);
    assert!(!ids(&answer.sources).contains(&rig.cult));
    assert!(answer.provisional.is_empty());
    assert_no_leak(&format!("{answer:?}"), "the answer");
    assert!(!answer.include_secrets);
}

#[test]
fn with_secrets_on_a_secret_node_is_found_used_and_cited_and_marks_the_answer() {
    let rig = rig();
    rig.index();
    let reply = format!("It is a cabal [{}].", rig.cult);
    rig.fake.set_reply(ASSISTANT_KIND, &reply);

    let answer = rig.ask(&chat(true), ABOUT_CULT);

    assert_eq!(answer.kind, AnswerKind::Answer);
    assert_eq!(ids(&answer.sources)[0], rig.cult);
    assert_eq!(ids(&answer.citations), [rig.cult]);
    assert!(answer.include_secrets, "the answer read secrets");
    let sent = rig.sent();
    for lore in LEAKS {
        assert!(sent.contains(lore), "{lore}: {sent}");
    }

    // Saved, the chat keeps the mark after its toggle goes off.
    let conversation = Conversation {
        include_secrets: false,
        turns: vec![ChatTurn {
            question: ABOUT_CULT.into(),
            answer,
        }],
    };
    let saved = save_chat(&rig.world, None, &conversation).unwrap();
    assert!(saved.read_secrets);
}

#[test]
fn no_known_by_list_of_a_node_a_secret_or_an_edge_is_sent_with_secrets_on() {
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
    rig.set_labels(rule, &["World Rules", "Secret"]);
    set_node_knowers(&rig.world, rule, &[rig.knower]).unwrap();
    rig.index();

    let context = lore_context(&rig.world, &[rig.duke, rig.cult], true).unwrap();
    let answer = rig.ask(&chat(true), ABOUT_DUKE);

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
fn with_secrets_off_a_world_rule_that_is_a_secret_node_is_not_pinned_or_cited() {
    let rig = rig();
    rig.set_labels(rig.cult, &["World Rules", "Secret"]);
    let rule = rig.node("No spellcasting", "Magic is not cast.", None);
    rig.set_labels(rule, &["World Rules"]);
    rig.index();
    let reply = format!("By [{}] and [{}].", rig.cult, rule);
    rig.fake.set_reply(ASSISTANT_KIND, &reply);

    let off = rig.ask(&chat(false), ABOUT_DUKE);
    assert!(rig.sent().contains("Magic is not cast."));
    assert_no_leak(&rig.sent(), "the prompt");
    assert_eq!(ids(&off.citations), [rule]);

    let on = rig.ask(&chat(true), ABOUT_DUKE);
    assert!(rig.sent().contains("A cabal of poisoners."));
    assert_eq!(ids(&on.citations), [rig.cult, rule]);
}

#[test]
fn the_timeline_in_the_prompt_names_no_dated_secret_node() {
    let rig = rig();
    let present = CalendarDate {
        year: 1204,
        month: 1,
        day: 3,
    };
    let calendar = CalendarInput {
        months: vec![MonthInput {
            name: "Thaw".into(),
            days: 10,
            outside_week: false,
        }],
        weekdays: vec![],
        days_per_week: 7,
        leap: None,
        present,
    };
    save_calendar(&rig.world, calendar).unwrap();
    let era = EraInput {
        name: "The Long Peace".into(),
        start: None,
        epoch: None,
        primary: NotationKind::After,
        hook: None,
        secret: false,
        dm_secret: None,
    };
    save_eras(&rig.world, vec![era]).unwrap();
    rig.set_labels(rig.cult, &["Event", "Secret"]);
    let founded = DateEntry::Exact {
        year: Some(1200),
        month: None,
        day: None,
        precision: DatePrecision::Year,
        about: false,
    };
    set_node_dates(&rig.world, rig.cult, Some(founded), None).unwrap();
    rig.index();

    rig.ask(&chat(false), ABOUT_DUKE);

    assert!(rig.sent().contains("The Long Peace"), "{}", rig.sent());
    assert_no_leak(&rig.sent(), "the prompt");
}

// ---- earlier turns -------------------------------------------------------------------------------

/// An answered turn as it was saved, with the Nodes it drew on and cited then.
fn turn(text: &str, sources: &[i64], citations: &[i64], include_secrets: bool) -> ChatTurn {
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
            include_secrets,
            ..Answer::default()
        },
    }
}

#[test]
fn with_secrets_off_an_earlier_answer_about_a_node_that_is_secret_now_is_not_sent_again() {
    let rig = rig();
    rig.index();
    // All three were answered with secrets off, before the DM made the Node secret.
    let told = [
        (
            "it was a source",
            turn("SOURCE-TURN", &[rig.cult], &[], false),
        ),
        (
            "it was cited through an Edge",
            turn("CITED-TURN", &[rig.duke], &[rig.duke, rig.cult], false),
        ),
        (
            "it was named, in other letter case, and not cited",
            turn(
                "NAMED-TURN: he pays the QUIET hand.",
                &[rig.duke],
                &[],
                false,
            ),
        ),
    ];
    for (why, told) in told {
        let mark = told.answer.text[..10].to_string();
        let mut conversation = Conversation {
            include_secrets: false,
            turns: vec![turn("PUBLIC-TURN", &[rig.duke], &[rig.duke], false), told],
        };

        rig.ask(&conversation, ABOUT_DUKE);
        let sent = rig.sent();
        assert!(!sent.contains(&mark), "{why}: {sent}");
        assert_no_leak(&sent, "the prompt");
        assert!(sent.contains("PUBLIC-TURN"), "other turns stay: {sent}");

        conversation.include_secrets = true;
        rig.ask(&conversation, ABOUT_DUKE);
        assert!(rig.sent().contains(&mark), "{why}: sent with secrets on");
    }
}

#[test]
fn a_saved_conversation_reopened_with_secrets_off_sends_nothing_of_a_secret_node() {
    let rig = rig();
    rig.index();
    let conversation = Conversation {
        include_secrets: false,
        turns: vec![
            turn("PUBLIC-TURN", &[rig.duke], &[rig.duke], false),
            turn(
                "Poison is made by poisoners.",
                &[rig.cult],
                &[rig.cult],
                true,
            ),
            turn(
                "They meet beneath Stonemere.",
                &[rig.cult],
                &[rig.cult],
                false,
            ),
        ],
    };
    let saved = save_chat(&rig.world, None, &conversation).unwrap();

    let reopened = open_saved_conversation(&rig.world, &saved.id)
        .unwrap()
        .conversation;
    assert_eq!(reopened, conversation, "the saved chat keeps every turn");
    rig.ask(&reopened, ABOUT_DUKE);

    assert!(rig.sent().contains("PUBLIC-TURN"));
    assert_no_leak(&rig.sent(), "the prompt");
}

// ---- what the DM wrote in public -----------------------------------------------------------------

#[test]
fn a_public_mention_of_a_secret_node_shows_its_title_to_the_model_and_is_the_dms_text() {
    let rig = rig();
    let content = NodeContent {
        title: "Duke Perrin".into(),
        hook: format!("He fears @[The Quiet Hand](node:{}).", rig.cult),
        ..Default::default()
    };
    update_node(&rig.world, rig.duke, content, None).unwrap();
    rig.index();
    let reply = format!("He fears it [{}].", rig.cult);
    rig.fake.set_reply(ASSISTANT_KIND, &reply);

    let answer = rig.ask(&chat(false), ABOUT_DUKE);

    // The DM decided this (2026-12-28): the editor warns, and the text goes out as written.
    let sent = rig.sent();
    assert!(sent.contains("Hook: He fears The Quiet Hand."), "{sent}");
    // The title in that text is all of it: not the Edge the mention made, nor the Node, nor a citation.
    assert_eq!(sent.matches("The Quiet Hand").count(), 1, "{sent}");
    assert!(!sent.contains("is mentioned"), "{sent}");
    assert!(!sent.contains("poisoners"), "{sent}");
    assert!(answer.citations.is_empty(), "{:?}", answer.citations);
}
