//! The Lore Assistant is told who knows each fact (ADR 0034, amendment of 2026-12-30): a Node, a secret, an Edge or a
//! World Rule that is not Public carries its level and its knowers in words, and a Public one carries none. The
//! instructions say what the words mean, and to bring them up only when asked.
//!
//! The words: `(known only to A [1], B [2])`, `(secret, hidden by A [1], B [2])`, `(known to nobody in the World)`.
//! `world_engine::known_by_words` is the one place that writes them.
use std::path::PathBuf;
use std::sync::Arc;

use embeddings::{
    ask, lore_context, shared_embedding_model, Answer, AnswerKind, Conversation, ASSISTANT_KIND,
    SYSTEM_PROMPT,
};
use inference::{Ai, Cancel, FakeBackend, Priority};
use tempfile::TempDir;
use world_engine::{
    calendar_preset, create_edge, create_node, create_world, list_labels, parse_model_tiers,
    save_calendar, save_card, save_eras, set_edge_certainty, set_edge_known_by,
    set_edge_time_state, set_node_known_by, set_node_labels, stale_embeddings, store_embedding,
    CalendarPreset, CardContent, Certainty, EraInput, KnownByContent, KnownByScope, ModelTiers,
    NotationKind, SecretEntry, TimeState, WORLD_RULES_LABEL,
};

const MIB: u64 = 1024 * 1024;
/// Low enough for the Duke's share of the question's words, high enough that a Node sharing none stays out.
const MIN: f32 = 0.2;
/// It shares a word with the Duke alone: not "the", which other titles have.
const ABOUT_DUKE: &str = "Who is Duke Perrin?";
const HOOK: &str = "Lord of the marches.";
/// What the instructions say about the words. It is part of `SYSTEM_PROMPT`, which the benchmark sends too.
const INSTRUCTION: &str = "Notes say who in the World knows an entry, a World Rule, a DM Secrets line or an Edge: \
(known only to ...), (secret, hidden by ...) or (known to nobody in the World). Without such a note, everyone knows it. \
If a Node is only named, who knows it is not given. \
Say who knows something, or that it is secret, only when the question asks.";

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

fn model() -> String {
    shared_embedding_model(&tiers()).unwrap()
}

/// Four Nodes, all Public, with no secret and no Edge.
struct Rig {
    _dir: TempDir,
    fake: Arc<FakeBackend>,
    ai: Ai,
    world: PathBuf,
    hand: i64,
    silas: i64,
    mill: i64,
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
    let (hand, silas) = (node("The Ashen Hand"), node("Silas Quint"));
    let (mill, duke) = (node("The Mill"), node("Duke Perrin"));
    let rig = Rig {
        _dir: dir,
        fake,
        ai,
        world,
        hand,
        silas,
        mill,
        duke,
    };
    rig.save(duke, "Duke Perrin", HOOK, vec![]);
    rig
}

impl Rig {
    /// Saves a card with these secrets, each with who knows it.
    fn save(&self, id: i64, title: &str, hook: &str, secrets: Vec<(&str, KnownByContent)>) {
        let entry = |(text, known_by): (&str, KnownByContent)| SecretEntry {
            id: None,
            text: text.into(),
            known_by,
        };
        let content = CardContent {
            title: title.into(),
            hook: hook.into(),
            traits: Vec::new(),
            secrets: secrets.into_iter().map(entry).collect(),
        };
        save_card(&self.world, id, content, None).unwrap();
    }

    /// A World Rule with one secret, both with who knows them.
    fn rule(&self, known_by: KnownByContent, secret: KnownByContent) -> i64 {
        let id = create_node(&self.world, "No spellcasting").unwrap().id;
        let labels = list_labels(&self.world).unwrap();
        let rules = labels.iter().find(|l| l.name == WORLD_RULES_LABEL).unwrap();
        set_node_labels(&self.world, id, &[rules.id]).unwrap();
        let secrets = vec![("Relics are bones.", secret)];
        self.save(id, "No spellcasting", "Magic is not cast.", secrets);
        set_node_known_by(&self.world, id, known_by).unwrap();
        id
    }

    /// Each level, with the words for it. The knowers are sent highest id first, and named lowest first.
    fn levels(&self) -> [(KnownByContent, String); 5] {
        let (hand, silas) = (self.hand, self.silas);
        [
            (everyone(), String::new()),
            (
                only(&[silas, hand]),
                format!(" (known only to The Ashen Hand [{hand}], Silas Quint [{silas}])"),
            ),
            (
                hidden_by(&[hand]),
                format!(" (secret, hidden by The Ashen Hand [{hand}])"),
            ),
            (
                hidden_by(&[silas, hand]),
                format!(" (secret, hidden by The Ashen Hand [{hand}], Silas Quint [{silas}])"),
            ),
            (nobody(), " (known to nobody in the World)".to_string()),
        ]
    }

    /// The lore of the Duke as the model reads it.
    fn lore(&self) -> String {
        lore_context(&self.world, &[self.duke]).unwrap().to_text()
    }

    /// Embeds every stale vector now, as the background refresh would.
    fn index(&self) {
        for job in stale_embeddings(&self.world, &model()).unwrap() {
            let vector = self.ai.embed(&job.text, Priority::Background).unwrap();
            let hash = &job.content_hash;
            store_embedding(&self.world, job.node_id, &model(), hash, &vector).unwrap();
        }
    }

    /// Asks about the Duke. The answer, then the system message and the last user message the model was sent.
    fn ask(&self) -> (Answer, String, String) {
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
        let system = request.messages[0].content.clone();
        let user = request.messages.last().unwrap().content.clone();
        (answer, system, user)
    }
}

fn choice(scope: KnownByScope, being_hidden: bool, knower_ids: &[i64]) -> KnownByContent {
    KnownByContent {
        scope,
        being_hidden,
        knower_ids: knower_ids.to_vec(),
    }
}

fn everyone() -> KnownByContent {
    choice(KnownByScope::Everyone, false, &[])
}

fn only(knower_ids: &[i64]) -> KnownByContent {
    choice(KnownByScope::Some, false, knower_ids)
}

fn hidden_by(knower_ids: &[i64]) -> KnownByContent {
    choice(KnownByScope::Some, true, knower_ids)
}

fn nobody() -> KnownByContent {
    choice(KnownByScope::Nobody, false, &[])
}

// ---- the lore entries ----------------------------------------------------------------------------

#[test]
fn a_node_says_who_knows_it_after_its_labels_and_a_public_one_says_nothing() {
    let rig = rig();
    for (known_by, words) in rig.levels() {
        set_node_known_by(&rig.world, rig.duke, known_by).unwrap();
        assert_eq!(
            rig.lore(),
            format!("[{}] Duke Perrin (Unsorted){words}\nHook: {HOOK}", rig.duke)
        );
    }
}

#[test]
fn each_secret_says_who_knows_it_before_its_text_and_a_public_one_says_nothing() {
    let rig = rig();
    // All on one card, so each keeps its own words.
    let levels = rig.levels();
    let secrets = levels.iter().map(|(known_by, _)| known_by.clone());
    let texts = ["One.", "Two.", "Three.", "Four.", "Five."];
    let secrets = texts.into_iter().zip(secrets).collect();
    rig.save(rig.duke, "Duke Perrin", HOOK, secrets);

    let lines: String = texts
        .iter()
        .zip(&levels)
        .map(|(text, (_, words))| format!("\nDM Secrets{words}: {text}"))
        .collect();
    assert_eq!(
        rig.lore(),
        format!("[{}] Duke Perrin (Unsorted)\nHook: {HOOK}{lines}", rig.duke)
    );
}

#[test]
fn an_edge_says_who_knows_it_last_on_its_line_from_both_ends() {
    let rig = rig();
    let edge = create_edge(&rig.world, rig.duke, rig.mill, "owns", false)
        .unwrap()
        .id;
    let line = |id: i64| -> String {
        let text = lore_context(&rig.world, &[id]).unwrap().to_text();
        text.lines().last().unwrap().to_string()
    };
    let (duke, mill) = (rig.duke, rig.mill);
    for (known_by, words) in rig.levels() {
        set_edge_known_by(&rig.world, edge, known_by).unwrap();
        assert_eq!(
            line(duke),
            format!("- Duke Perrin owns The Mill [{mill}]{words}")
        );
        assert_eq!(
            line(mill),
            format!("- Duke Perrin [{duke}] owns The Mill{words}")
        );
    }

    set_edge_known_by(&rig.world, edge, only(&[rig.hand])).unwrap();
    set_edge_time_state(&rig.world, edge, TimeState::Past).unwrap();
    set_edge_certainty(&rig.world, edge, Certainty::Rumor).unwrap();
    assert_eq!(
        line(duke),
        format!(
            "- Duke Perrin owns The Mill [{mill}] (past, rumor) (known only to The Ashen Hand [{}])",
            rig.hand
        )
    );
}

#[test]
fn a_node_with_a_level_gives_no_words_to_its_edges_or_its_secrets() {
    let rig = rig();
    create_edge(&rig.world, rig.duke, rig.mill, "owns", false).unwrap();
    let secrets = vec![("He gambles.", everyone())];
    rig.save(rig.duke, "Duke Perrin", HOOK, secrets);
    set_node_known_by(&rig.world, rig.duke, nobody()).unwrap();
    assert_eq!(
        rig.lore(),
        format!(
            "[{}] Duke Perrin (Unsorted) (known to nobody in the World)\nHook: {HOOK}\nDM Secrets: He gambles.\n\
             Edges:\n- Duke Perrin owns The Mill [{}]",
            rig.duke, rig.mill
        )
    );
}

// ---- the prompt ----------------------------------------------------------------------------------

#[test]
fn the_instructions_say_what_the_words_mean_and_to_mention_secrecy_only_when_asked() {
    assert!(SYSTEM_PROMPT.contains(INSTRUCTION), "{SYSTEM_PROMPT}");
    // They stand before the rule about a question that the lore does not answer.
    let refusal = SYSTEM_PROMPT.find("If the entries do not answer").unwrap();
    assert!(SYSTEM_PROMPT.find(INSTRUCTION).unwrap() < refusal);

    let rig = rig();
    rig.index();
    let (_, system, _) = rig.ask();
    assert!(system.contains(INSTRUCTION), "{system}");
}

#[test]
fn a_question_is_sent_with_who_knows_the_node_its_secret_its_edge_and_a_world_rule() {
    let rig = rig();
    let (hand, silas) = (rig.hand, rig.silas);
    let secrets = vec![("He is a changeling.", hidden_by(&[hand]))];
    rig.save(rig.duke, "Duke Perrin", HOOK, secrets);
    set_node_known_by(&rig.world, rig.duke, only(&[silas])).unwrap();
    let edge = create_edge(&rig.world, rig.duke, rig.mill, "owns", false).unwrap();
    set_edge_known_by(&rig.world, edge.id, nobody()).unwrap();
    let rule = rig.rule(hidden_by(&[silas]), only(&[hand]));
    rig.index();

    let (_, system, user) = rig.ask();

    let entry = format!(
        "[{}] Duke Perrin (Unsorted) (known only to Silas Quint [{silas}])\nHook: {HOOK}\n\
         DM Secrets (secret, hidden by The Ashen Hand [{hand}]): He is a changeling.\n\
         Edges:\n- Duke Perrin owns The Mill [{}] (known to nobody in the World)",
        rig.duke, rig.mill
    );
    assert!(user.contains(&entry), "{user}");
    let line = format!(
        "- [{rule}] No spellcasting (secret, hidden by Silas Quint [{silas}]): Magic is not cast. \
         DM Secrets (known only to The Ashen Hand [{hand}]): Relics are bones."
    );
    assert!(system.lines().any(|l| l == line), "no {line:?} in {system}");
}

#[test]
fn a_public_world_is_sent_with_no_words_about_who_knows_it() {
    let rig = rig();
    let secrets = vec![("He gambles.", everyone())];
    rig.save(rig.duke, "Duke Perrin", HOOK, secrets);
    create_edge(&rig.world, rig.duke, rig.mill, "owns", false).unwrap();
    rig.rule(everyone(), everyone());
    rig.index();

    let (_, system, user) = rig.ask();

    // The instructions name the words, so they are taken out first.
    let sent = format!("{}\n{user}", system.replace(INSTRUCTION, ""));
    assert!(sent.contains("He gambles.") && sent.contains("Relics are bones."));
    for words in ["known only to", "hidden by", "known to nobody"] {
        assert!(!sent.contains(words), "{words:?} is sent: {sent}");
    }
}

#[test]
fn an_eras_secret_is_sent_as_known_to_nobody_since_nobody_is_recorded_as_knowing_it() {
    let rig = rig();
    save_calendar(&rig.world, calendar_preset(CalendarPreset::Blank)).unwrap();
    let era = EraInput {
        name: "Age of Ash".into(),
        start: None,
        epoch: None,
        primary: NotationKind::After,
        hook: None,
        secret: true,
        dm_secret: Some("A comet caused it".into()),
    };
    save_eras(&rig.world, vec![era]).unwrap();
    rig.index();

    let (_, system, _) = rig.ask();

    let line = system.lines().find(|l| l.contains("Age of Ash")).unwrap();
    // Without the note, the instructions would say that everyone knows it.
    let secret = "DM Secret (known to nobody in the World): A comet caused it.";
    assert!(line.ends_with(secret), "{line}");
}

// ---- the answer ----------------------------------------------------------------------------------

#[test]
fn an_answer_can_cite_whoever_the_lore_or_a_world_rule_names_as_knowing_it() {
    let rig = rig();
    let secrets = vec![("He is a changeling.", hidden_by(&[rig.hand]))];
    rig.save(rig.duke, "Duke Perrin", HOOK, secrets);
    rig.rule(only(&[rig.silas]), nobody());
    rig.index();
    let (hand, silas, mill) = (rig.hand, rig.silas, rig.mill);
    let reply = format!("The Ashen Hand [{hand}] knows, and Silas Quint [{silas}]. Not [{mill}].");
    rig.fake.set_reply(ASSISTANT_KIND, &reply);

    let (answer, _, user) = rig.ask();

    assert!(!user.contains("The Mill"), "nothing names the Mill: {user}");
    let cited: Vec<(i64, &str)> = answer
        .citations
        .iter()
        .map(|c| (c.id, c.title.as_str()))
        .collect();
    assert_eq!(cited, [(hand, "The Ashen Hand"), (silas, "Silas Quint")]);
    // A knower is named by the lore, not retrieved.
    let sources: Vec<i64> = answer.sources.iter().map(|c| c.id).collect();
    assert_eq!(sources, [rig.duke]);
}

#[test]
fn only_the_knowers_that_are_named_can_be_cited() {
    let rig = rig();
    let ids: Vec<i64> = (0..12)
        .map(|n| create_node(&rig.world, &format!("Spy {n}")).unwrap().id)
        .collect();
    set_node_known_by(&rig.world, rig.duke, only(&ids)).unwrap();

    let lore = lore_context(&rig.world, &[rig.duke]).unwrap();

    let named: Vec<String> = ids[..10]
        .iter()
        .enumerate()
        .map(|(n, id)| format!("Spy {n} [{id}]"))
        .collect();
    let first = lore.to_text().lines().next().unwrap().to_string();
    let known = format!("(known only to {} and 2 more)", named.join(", "));
    assert!(first.ends_with(&known), "{first}");
    let citable: Vec<i64> = lore.citable().iter().map(|c| c.id).collect();
    assert_eq!(citable[0], rig.duke);
    assert_eq!(citable[1..], ids[..10]);
}

// ---- the vectors ---------------------------------------------------------------------------------

#[test]
fn a_change_of_who_knows_a_fact_makes_no_vector_stale() {
    let rig = rig();
    let edge = create_edge(&rig.world, rig.duke, rig.mill, "owns", false).unwrap();
    let stored = |known_by: KnownByContent| {
        let node = world_engine::get_node(&rig.world, rig.duke).unwrap();
        let content = CardContent {
            title: node.title,
            hook: node.hook,
            traits: node.traits,
            secrets: vec![SecretEntry {
                id: node.secrets.first().map(|s| s.id),
                text: "He is a changeling.".into(),
                known_by,
            }],
        };
        save_card(&rig.world, rig.duke, content, None).unwrap();
    };
    stored(everyone());
    rig.index();

    for (known_by, words) in rig.levels() {
        stored(known_by.clone());
        set_node_known_by(&rig.world, rig.duke, known_by.clone()).unwrap();
        set_edge_known_by(&rig.world, edge.id, known_by).unwrap();
        let stale = stale_embeddings(&rig.world, &model()).unwrap();
        assert!(stale.is_empty(), "{words:?} changed a vector: {stale:?}");
    }
}
