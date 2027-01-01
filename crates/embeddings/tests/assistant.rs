//! The lore assistant over the fake backend: answers from the top retrieved Nodes and their Edges, citations
//! limited to the Nodes it was given, the refusal when retrieval is weak, every secret used without a switch (ADR 0034,
//! amendment of 2026-12-30), keyword results without AI, streaming with Cancel, and earlier turns in the conversation.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use embeddings::{
    ask, lore_context, search, shared_embedding_model, Answer, AnswerKind, ChatTurn, Conversation,
    FallbackReason, ASSISTANT_KIND, CONTEXT_NODES, NOT_IN_WORLD,
};
use inference::{Ai, AiState, Cancel, FakeBackend, Gpu, Priority, Scripted};
use tempfile::TempDir;
use world_engine::{
    create_edge, create_node, create_world, get_node, parse_model_tiers, save_card,
    stale_embeddings, store_embedding, CardContent, KnownByContent, KnownByScope, ModelTiers,
    SecretEntry,
};

const MIB: u64 = 1024 * 1024;
/// Low enough for the fake's word-overlap scores, high enough that texts sharing no word stay out.
const MIN: f32 = 0.1;

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

fn model() -> String {
    shared_embedding_model(&tiers()).unwrap()
}

fn rtx() -> Gpu {
    FakeBackend::gpu(
        1,
        "NVIDIA GeForce RTX 5060 Laptop GPU",
        7899 * MIB,
        7131 * MIB,
        false,
    )
}

fn tiny_gpu() -> Gpu {
    FakeBackend::gpu(0, "Intel(R) UHD Graphics", 4096 * MIB, 1800 * MIB, true)
}

struct Rig {
    _dir: TempDir,
    fake: Arc<FakeBackend>,
    ai: Arc<Ai>,
    world: PathBuf,
}

fn rig(devices: Vec<Gpu>) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(FakeBackend::new(devices));
    let ai = Arc::new(Ai::new(
        fake.clone(),
        tiers(),
        dir.path().join("ai-settings.json"),
    ));
    ai.start();
    let world = dir.path().join("campaign.world");
    create_world(&world, "Eldermarch").unwrap();
    Rig {
        _dir: dir,
        fake,
        ai,
        world,
    }
}

impl Rig {
    fn node(&self, title: &str, hook: &str, secrets: &str) -> i64 {
        let id = create_node(&self.world, title).unwrap().id;
        let content = CardContent {
            title: title.into(),
            hook: hook.into(),
            // The Node is new when the helper runs, so it has no secrets to keep: blank text means none.
            secrets: if secrets.trim().is_empty() {
                Vec::new()
            } else {
                vec![SecretEntry {
                    id: None,
                    text: secrets.into(),
                    known_by: KnownByContent {
                        scope: KnownByScope::Nobody,
                        being_hidden: false,
                        knower_ids: vec![],
                    },
                }]
            },
            ..Default::default()
        };
        save_card(&self.world, id, content, None).unwrap();
        id
    }

    /// Embeds every stale vector now, as the background refresh would.
    fn index(&self) {
        for job in stale_embeddings(&self.world, &model()).unwrap() {
            let vector = self.ai.embed(&job.text, Priority::Background).unwrap();
            store_embedding(
                &self.world,
                job.node_id,
                &model(),
                &job.content_hash,
                &vector,
            )
            .unwrap();
        }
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

    fn generations(&self) -> usize {
        let call = format!("generate:{ASSISTANT_KIND}");
        self.fake.calls().iter().filter(|c| **c == call).count()
    }
}

/// A new conversation, as the app starts one.
fn chat() -> Conversation {
    Conversation::default()
}

/// Every message of the last prompt.
fn sent(rig: &Rig) -> String {
    let request = rig.fake.requests().pop().expect("the model was asked");
    let messages = request.messages.iter().map(|m| m.content.as_str());
    messages.collect::<Vec<_>>().join("\n")
}

#[test]
fn a_conversation_is_its_turns_and_nothing_else() {
    let sent: Conversation = serde_json::from_str(r#"{"turns":[]}"#).unwrap();

    assert_eq!(sent, chat());
    assert_eq!(
        serde_json::to_value(chat()).unwrap(),
        serde_json::json!({ "turns": [] })
    );
}

#[test]
fn the_answer_draws_on_at_most_the_top_six_nodes() {
    let rig = rig(vec![rtx()]);
    for i in 0..9 {
        rig.node(&format!("Salt Market {i}"), "Salt is sold here.", "");
    }
    rig.node("The Gilded Flagon", "A tavern by the docks.", "");
    rig.index();

    let answer = rig.ask(&chat(), "Where is salt sold?");

    assert_eq!(answer.kind, AnswerKind::Answer);
    assert_eq!(answer.sources.len(), CONTEXT_NODES);
    assert!(answer
        .sources
        .iter()
        .all(|s| s.title.starts_with("Salt Market")));
    assert_eq!(rig.generations(), 1);
}

#[test]
fn the_context_gives_each_node_its_one_hop_edges_and_its_secrets() {
    let rig = rig(vec![rtx()]);
    let harasia = rig.node(
        "Harasia",
        "A walled city on the river.",
        "The walls are hollow.",
    );
    let duke = rig.node("Duke Arvel", "Lord of the river lands.", "");
    let far = rig.node("The Far Isles", "Islands in the west.", "");
    create_edge(&rig.world, duke, harasia, "rules", false).unwrap();
    create_edge(&rig.world, duke, far, "exiled to", false).unwrap();

    let context = lore_context(&rig.world, &[harasia]).unwrap();

    let node = &context.nodes[0];
    assert_eq!(node.id, harasia);
    assert_eq!(
        node.edges.len(),
        1,
        "only Harasia's own Edges: {:?}",
        node.edges
    );
    assert_eq!(node.edges[0].predicate, "rules");
    assert_eq!(node.edges[0].other_id, duke);
    assert_eq!(node.edges[0].other_title, "Duke Arvel");
    let secrets: Vec<&str> = node.secrets.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(secrets, ["The walls are hollow."]);
    assert!(context.to_text().contains("hollow"));
    assert!(context.to_text().contains("Duke Arvel"));
}

#[test]
fn the_context_gives_every_secret_of_a_node_on_its_own_line_with_who_knows_it() {
    let rig = rig(vec![rtx()]);
    let silas = rig.node("Silas Quint", "A forger.", "");
    let guard = rig.node("Boar Guard", "", "");
    let duke = rig.node("Duke Perrin", "Lord of the marches.", "");
    let conn = rusqlite::Connection::open(&rig.world).unwrap();
    // The second secret is stored first: the DM's order counts, not the order of storing.
    for (position, text) in [
        (1, format!("He reports to the @[Boar Guard](node:{guard}).")),
        (0, "He is a changeling.".to_string()),
    ] {
        conn.execute(
            "INSERT INTO secrets (node_id, position, text, known_by_scope, being_hidden)
             VALUES (?1, ?2, ?3, 'some', 1)",
            rusqlite::params![duke, position, text],
        )
        .expect("the World stores secrets in rows");
        conn.execute(
            "INSERT INTO secret_knowers (secret_id, node_id) VALUES (?1, ?2)",
            [conn.last_insert_rowid(), silas],
        )
        .unwrap();
    }
    drop(conn);
    let text = || lore_context(&rig.world, &[duke]).unwrap().to_text();

    // Who knows a secret stands before its text (`knowledge_levels.rs` has every level).
    let known = format!("DM Secrets (secret, hidden by Silas Quint [{silas}])");
    let public = format!("[{duke}] Duke Perrin (Unsorted)\nHook: Lord of the marches.");
    assert_eq!(
        text(),
        format!("{public}\n{known}: He is a changeling.\n{known}: He reports to the Boar Guard.")
    );

    // With the first secret removed, the one after it is still given.
    let rest: Vec<SecretEntry> = get_node(&rig.world, duke)
        .unwrap()
        .secrets
        .into_iter()
        .skip(1)
        .map(|s| SecretEntry {
            id: Some(s.id),
            text: s.text,
            known_by: KnownByContent {
                scope: KnownByScope::Some,
                being_hidden: true,
                knower_ids: s.known_by.unwrap().knowers.iter().map(|k| k.id).collect(),
            },
        })
        .collect();
    let blank_first = CardContent {
        title: "Duke Perrin".into(),
        hook: "Lord of the marches.".into(),
        secrets: rest,
        ..Default::default()
    };
    save_card(&rig.world, duke, blank_first, None).unwrap();
    assert_eq!(
        text(),
        format!("{public}\n{known}: He reports to the Boar Guard.")
    );
}

#[test]
fn citations_are_the_cited_nodes_that_were_in_the_context() {
    let rig = rig(vec![rtx()]);
    let harasia = rig.node("Harasia", "A walled city on the river.", "");
    let flagon = rig.node("The Gilded Flagon", "A tavern by the docks.", "");
    let duke = rig.node("Duke Arvel", "Lord of the marches.", "");
    create_edge(&rig.world, duke, harasia, "rules", false).unwrap();
    rig.index();
    rig.fake.set_reply(
        ASSISTANT_KIND,
        &format!("Harasia is a walled city [{harasia}] ruled by [{duke}]. See also [{flagon}] and [999]. Again [{harasia}]."),
    );

    let answer = rig.ask(&chat(), "What is Harasia?");

    assert_eq!(answer.kind, AnswerKind::Answer);
    assert_eq!(
        answer.sources.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![harasia]
    );
    let cited: Vec<(i64, &str)> = answer
        .citations
        .iter()
        .map(|c| (c.id, c.title.as_str()))
        .collect();
    assert_eq!(
        cited,
        vec![(harasia, "Harasia"), (duke, "Duke Arvel")],
        "the Duke is named by Harasia's Edge; the Flagon and 999 were not in the context"
    );
    assert!(answer.text.starts_with("Harasia is a walled city"));
}

#[test]
fn weak_retrieval_says_so_without_asking_the_model() {
    let rig = rig(vec![rtx()]);
    rig.node("Harasia", "A walled city on the river.", "");
    rig.node("The Gilded Flagon", "A tavern by the docks.", "");
    rig.index();

    let answer = rig.ask(&chat(), "What do dragons eat?");

    assert_eq!(answer.kind, AnswerKind::NotInWorld);
    assert_eq!(answer.text, NOT_IN_WORLD);
    assert!(answer.citations.is_empty() && answer.sources.is_empty());
    assert_eq!(rig.generations(), 0, "no lore is invented");
}

#[test]
fn a_stale_node_is_left_out_of_the_assistant_and_the_search_box_alike() {
    let rig = rig(vec![rtx()]);
    let duke = rig.node(
        "Duke Arvel",
        "Lord of the river lands who poisoned queen Ysolde.",
        "",
    );
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();
    // The DM moves the sentence into DM Secrets; the refresh has not run yet.
    save_card(
        &rig.world,
        duke,
        CardContent {
            title: "Duke Arvel".into(),
            hook: "Lord of the river lands.".into(),
            secrets: vec![SecretEntry {
                id: None,
                text: "He poisoned queen Ysolde.".into(),
                known_by: KnownByContent {
                    scope: KnownByScope::Nobody,
                    being_hidden: false,
                    knower_ids: vec![],
                },
            }],
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let answer = rig.ask(&chat(), "Who poisoned queen Ysolde?");
    let found = search(&rig.ai, &model(), &rig.world, "Who poisoned queen Ysolde?").unwrap();

    assert!(
        answer.sources.iter().all(|s| s.id != duke),
        "the assistant was given the stale Node: {:?}",
        answer.sources
    );
    assert!(
        found.hits.iter().all(|h| h.id != duke),
        "the search box shows the stale Node: {:?}",
        found.hits
    );
}

#[test]
fn a_model_that_finds_nothing_in_the_context_gives_the_refusal_without_citations() {
    let rig = rig(vec![rtx()]);
    let harasia = rig.node("Harasia", "A walled city on the river.", "");
    rig.index();
    rig.fake.set_reply(
        ASSISTANT_KIND,
        &format!("I don't have that in your world. [{harasia}]"),
    );

    let answer = rig.ask(&chat(), "Who founded Harasia?");

    assert_eq!(answer.kind, AnswerKind::NotInWorld);
    assert!(answer.citations.is_empty());
}

#[test]
fn a_question_is_answered_from_a_secret_text_without_a_switch() {
    let rig = rig(vec![rtx()]);
    let duke = rig.node(
        "Duke Arvel",
        "Lord of the river lands.",
        "He poisoned queen Ysolde.",
    );
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();

    let answer = rig.ask(&chat(), "Who poisoned queen Ysolde?");

    assert_eq!(answer.kind, AnswerKind::Answer);
    assert_eq!(answer.sources.first().map(|s| s.id), Some(duke));
    assert!(sent(&rig).contains("He poisoned queen Ysolde."));
}

#[test]
fn without_ai_the_answer_is_keyword_results_and_no_generation() {
    let rig = rig(vec![tiny_gpu()]);
    assert_eq!(rig.ai.status().state, AiState::Unavailable);
    rig.node("Harasia", "A walled city on the river.", "");
    rig.node(
        "The Gilded Flagon",
        "A tavern by the docks.",
        "Secret cellar.",
    );

    let answer = rig.ask(&chat(), "where is the flagon");

    assert_eq!(answer.kind, AnswerKind::Keyword);
    assert_eq!(answer.fallback, Some(FallbackReason::AiUnavailable));
    assert_eq!(
        answer.hits.first().map(|h| h.title.as_str()),
        Some("The Gilded Flagon")
    );
    assert!(answer.text.is_empty());
    assert_eq!(rig.generations(), 0);
}

#[test]
fn the_reply_streams_and_cancel_stops_it() {
    let rig = rig(vec![rtx()]);
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();
    let words: Vec<String> = (0..40).map(|i| format!("word{i}")).collect();
    rig.fake.push_reply(Scripted::Slow {
        text: words.join(" "),
        per_token: Duration::from_millis(20),
    });
    let cancel = Cancel::new();
    let stopper = cancel.clone();
    let mut pieces = Vec::new();

    let answer = ask(
        &rig.ai,
        &model(),
        &rig.world,
        &chat(),
        "What is Harasia?",
        MIN,
        &mut |piece| {
            pieces.push(piece.to_string());
            if pieces.len() == 3 {
                stopper.cancel();
            }
        },
        &cancel,
    )
    .unwrap();

    assert!(answer.cancelled);
    assert_eq!(pieces.len(), 3);
    assert_eq!(answer.text, pieces.concat());
}

#[test]
fn earlier_turns_go_to_the_model_with_the_question() {
    let rig = rig(vec![rtx()]);
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();
    let turn = |answer: &str| ChatTurn {
        question: "Tell me about Harasia".into(),
        answer: Answer {
            kind: AnswerKind::Answer,
            text: answer.into(),
            ..Answer::default()
        },
    };
    let conversation = Conversation {
        turns: vec![turn("FIRST-EARLIER"), turn("SECOND-EARLIER")],
    };

    rig.ask(&conversation, "What is Harasia?");

    let sent = sent(&rig);
    let first = sent.find("FIRST-EARLIER").expect("the first turn is sent");
    let second = sent
        .find("SECOND-EARLIER")
        .expect("the second turn is sent");
    assert!(first < second, "in the order they were asked: {sent}");
}

/// Khazan, the DM's test World, over the real models: prints the top retrieval scores for questions the World
/// answers and questions it does not (how MIN_SCORE was chosen), and the real model's answers. Local only: set
/// DM_WORLD_KHAZAN to a copy of Khazan.world, DM_AI_REAL=1 and DM_WORLD_AI_DIR. CI and scripts/check.sh skip it.
#[test]
fn khazan_assistant() {
    let Some(source) = std::env::var_os("DM_WORLD_KHAZAN").map(PathBuf::from) else {
        eprintln!("skipped: set DM_WORLD_KHAZAN to a copy of Khazan.world to run");
        return;
    };
    if !std::env::var("DM_AI_REAL").is_ok_and(|v| v == "1") {
        eprintln!("skipped: set DM_AI_REAL=1 and DM_WORLD_AI_DIR to run over the real models");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let folder =
        inference::ModelFolder::resolve(dir.path(), std::env::var_os(inference::MODEL_FOLDER_ENV));
    let backend = Arc::new(
        inference::SidecarBackend::new(
            folder,
            dir.path().join("checksums.json"),
            tiers().backend("vulkan").unwrap(),
        )
        .unwrap(),
    );
    let ai = Ai::new(backend, tiers(), dir.path().join("real-ai.json"));
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready, "{status:#?}");
    let world = dir.path().join("Khazan.world");
    std::fs::copy(&source, &world).unwrap();
    world_engine::set_checkpoint_dir(&dir.path().join("checkpoints"));
    world_engine::open_world(&world).unwrap();
    for job in stale_embeddings(&world, &model()).unwrap() {
        let vector = ai.embed(&job.text, Priority::Background).unwrap();
        store_embedding(&world, job.node_id, &model(), &job.content_hash, &vector).unwrap();
    }
    for node in world_engine::list_nodes(&world).unwrap() {
        eprintln!("node [{}] {} | {}", node.id, node.title, node.hook);
    }
    let questions: Vec<String> = std::env::var("DM_KHAZAN_QUESTIONS")
        .map(|q| q.split('|').map(str::to_string).collect())
        .unwrap_or_default();
    for question in &questions {
        let found = embeddings::search(&ai, &model(), &world, question).unwrap();
        let top: Vec<String> = found
            .hits
            .iter()
            .take(3)
            .map(|h| format!("{} ({:.3})", h.title, h.score.unwrap_or_default()))
            .collect();
        let min = std::env::var("DM_KHAZAN_MIN")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(embeddings::MIN_SCORE);
        let answer = ask(
            &ai,
            &model(),
            &world,
            &chat(),
            question,
            min,
            &mut |_| {},
            &Cancel::new(),
        )
        .unwrap();
        eprintln!(
            "Q: {question}\n   top: {top:?}\n   {:?}: {}\n   cited: {:?}",
            answer.kind,
            answer.text.trim(),
            answer.citations
        );
    }
    ai.shutdown();
}

/// Gives a Node this built-in Label and no other.
fn set_label(rig: &Rig, id: i64, name: &str) {
    let label = world_engine::list_labels(&rig.world)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .expect("a built-in Label")
        .id;
    world_engine::set_node_labels(&rig.world, id, &[label]).unwrap();
}

/// A World Rules Node: its hook is pinned at the start of every answer's system message (ADR 0027).
fn world_rule(rig: &Rig, title: &str, hook: &str) -> i64 {
    let id = rig.node(title, hook, "");
    set_label(rig, id, world_engine::WORLD_RULES_LABEL);
    id
}

#[test]
fn the_pinned_rules_open_the_answer_s_system_message_before_the_assistant_instructions() {
    let rig = rig(vec![rtx()]);
    world_rule(&rig, "No spellcasting", "Magic is not cast by anyone.");
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();

    rig.ask(&chat(), "What is Harasia?");

    let request = rig.fake.requests().pop().unwrap();
    let system = &request.messages[0].content;
    assert!(
        system.starts_with("World Rules. These hold in this World"),
        "the rules come first: {system}"
    );
    assert!(system.contains("No spellcasting"));
    assert!(system.contains("You answer a Dungeon Master"));
}

#[test]
fn a_rule_that_retrieval_also_finds_is_sent_once() {
    let rig = rig(vec![rtx()]);
    let rule = world_rule(&rig, "No spellcasting", "Magic is not cast by anyone.");
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();

    let answer = rig.ask(&chat(), "What is No spellcasting?");

    assert!(
        !answer.sources.iter().any(|s| s.id == rule),
        "a pinned rule is not listed again as a retrieved source"
    );
    let request = rig.fake.requests().pop().unwrap();
    let sent: String = request.messages.iter().map(|m| m.content.clone()).collect();
    assert_eq!(
        sent.matches("Magic is not cast by anyone.").count(),
        1,
        "the rule's text reaches the model once"
    );
}

/// Gives a Node the built-in Needs detail Label, so it is provisional (ADR 0030).
fn mark_needs_detail(rig: &Rig, id: i64) {
    set_label(rig, id, world_engine::NEEDS_DETAIL_LABEL);
}

#[test]
fn an_answer_resting_on_a_needs_detail_node_says_so_to_the_dm_and_to_the_model() {
    let rig = rig(vec![rtx()]);
    let god = rig.node("The god of storms", "Vaelor, the storm god, maybe.", "");
    mark_needs_detail(&rig, god);
    rig.index();

    let answer = rig.ask(&chat(), "Who is the god of storms?");

    assert_eq!(answer.kind, AnswerKind::Answer);
    assert_eq!(
        answer.provisional.iter().map(|c| c.id).collect::<Vec<_>>(),
        vec![god],
        "the DM is told which retrieved Node is provisional"
    );
    let request = rig.fake.requests().pop().unwrap();
    let user = &request.messages.last().unwrap().content;
    assert!(
        user.contains("Provisional entries") && user.contains("The god of storms"),
        "the model is told the entry is provisional: {user}"
    );
}

#[test]
fn an_answer_without_a_needs_detail_node_has_no_provisional_note() {
    let rig = rig(vec![rtx()]);
    rig.node("The god of storms", "Vaelor, the storm god.", "");
    rig.index();

    let answer = rig.ask(&chat(), "Who is the god of storms?");

    assert!(answer.provisional.is_empty());
    let request = rig.fake.requests().pop().unwrap();
    let user = &request.messages.last().unwrap().content;
    assert!(!user.contains("Provisional entries"), "no note: {user}");
}

/// A calendar with one dated Era, a secret Era and a present date (ADR 0031, ticket 13).
fn dated_world(rig: &Rig) {
    use world_engine::{CalendarDate, CalendarInput, EraInput, EraStart, MonthInput, NotationKind};
    let months = ["Frost", "Thaw"]
        .iter()
        .map(|name| MonthInput {
            name: name.to_string(),
            days: 10,
            outside_week: false,
        })
        .collect();
    world_engine::save_calendar(
        &rig.world,
        CalendarInput {
            months,
            weekdays: vec![],
            days_per_week: 7,
            leap: None,
            present: CalendarDate {
                year: 1204,
                month: 2,
                day: 3,
            },
        },
    )
    .unwrap();
    let era = |name: &str, start: Option<i64>, secret: bool, dm_secret: Option<&str>| EraInput {
        name: name.to_string(),
        start: start.map(|year| EraStart {
            year,
            month: Some(1),
            day: Some(1),
        }),
        epoch: None,
        primary: NotationKind::After,
        hook: Some(format!("{name} hook.")),
        secret,
        dm_secret: dm_secret.map(str::to_string),
    };
    world_engine::save_eras(
        &rig.world,
        vec![
            era("Founding", None, false, None),
            era("Ashfall", Some(1000), false, None),
            era(
                "The Lost Century",
                Some(1100),
                true,
                Some("The gods slept through it."),
            ),
        ],
    )
    .unwrap();
}

#[test]
fn a_calendar_puts_the_present_date_and_the_eras_in_the_system_message_after_the_rules() {
    let rig = rig(vec![rtx()]);
    world_rule(&rig, "No spellcasting", "Magic is not cast by anyone.");
    dated_world(&rig);
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();

    rig.ask(&chat(), "What is Harasia?");

    let request = rig.fake.requests().pop().unwrap();
    let system = &request.messages[0].content;
    assert!(system.starts_with("World Rules. These hold in this World"));
    assert!(
        system.contains("The present date is 3 Thaw 1204"),
        "{system}"
    );
    assert!(
        system.contains("Ashfall") && system.contains("Ashfall hook."),
        "{system}"
    );
    assert!(
        system.find("No spellcasting").unwrap() < system.find("Ashfall").unwrap(),
        "the timeline follows the pinned rules: {system}"
    );
    assert!(system.contains("You answer a Dungeon Master"));
}

#[test]
fn a_world_without_a_calendar_sends_no_timeline_to_the_model() {
    let rig = rig(vec![rtx()]);
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();

    rig.ask(&chat(), "What is Harasia?");

    let request = rig.fake.requests().pop().unwrap();
    let system = &request.messages[0].content;
    assert!(
        !system.contains("The present date is"),
        "no calendar, no timeline: {system}"
    );
}

#[test]
fn a_secret_eras_secret_reaches_the_model() {
    let rig = rig(vec![rtx()]);
    dated_world(&rig);
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();

    rig.ask(&chat(), "What is Harasia?");

    let sent = sent(&rig);
    assert!(sent.contains("The Lost Century"), "{sent}");
    assert!(sent.contains("The gods slept through it."), "{sent}");
}

#[test]
fn a_world_rules_secret_reaches_the_model() {
    let rig = rig(vec![rtx()]);
    let rule = rig.node(
        "No spellcasting",
        "Magic is not cast by anyone.",
        "Relics are the bones of gods.",
    );
    set_label(&rig, rule, world_engine::WORLD_RULES_LABEL);
    rig.node("Harasia", "A walled city on the river.", "");
    rig.index();

    rig.ask(&chat(), "What is Harasia?");

    let request = rig.fake.requests().pop().unwrap();
    let system = &request.messages[0].content;
    assert!(system.contains("Magic is not cast by anyone."), "{system}");
    assert!(system.contains("Relics are the bones of gods."), "{system}");
}
