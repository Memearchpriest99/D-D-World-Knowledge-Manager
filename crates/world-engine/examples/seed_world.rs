//! Seeds a deterministic World for the end-to-end harness (npm run e2e), and for manual checks.
//!
//! Usage: cargo run -p world-engine --example seed_world -- <out.world> <hierarchy|small|large> [--recent <recent-worlds.json>]
//!
//! Every Node, Edge, Label and Tier change goes through the public engine commands, so the seeds
//! stay valid as the engine evolves. The output path must not exist yet. With --recent the World
//! is also added to that recent-Worlds list, so the app's start screen offers it.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

// The frozen-World builder the engine's upgrade tests use, so the `frozen` scenario is the file an old
// version of the app left on disk.
#[path = "../tests/support/mod.rs"]
mod support;

use world_engine::{
    calendar_preset, create_child_node, create_edge, create_label, create_node, create_world,
    get_node, list_labels, record_recent_world, save_calendar, save_card, save_conversation,
    save_eras, set_edge_certainty, set_edge_dates, set_edge_known_by, set_edge_time_state,
    set_node_dates, set_node_labels, set_node_text, CalendarDate, CalendarInput, CalendarPreset,
    CardContent, Certainty, ConversationKind, ConversationRecord, DateEntry, DatePrecision,
    EngineError, EraInput, KnownByContent, KnownByScope, NotationKind, SecretEntry, TextField,
    TimeState, WorldInfo,
};

type Seeded<T> = Result<T, String>;

const USAGE: &str =
    "usage: seed_world <out.world> <hierarchy|small|large|frozen|frozen-secrets|frozen-levels> [--recent <recent-worlds.json>]";

/// The schema version the `frozen` scenario is built at. Below 7, so opening it leaves a `.pre-v7.bak` copy.
const FROZEN_VERSION: u32 = 6;

/// The schema version the `frozen-secrets` scenario is built at: the last one with a single secrets text per Node.
const FROZEN_SECRETS_VERSION: u32 = 16;

/// The schema version the `frozen-levels` scenario is built at: the last one before Known by had levels.
const FROZEN_LEVELS_VERSION: u32 = 18;

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(path) => {
            println!("{}", path.display());
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("seed_world: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Seeded<PathBuf> {
    let mut positional = Vec::new();
    let mut recent = None;
    let mut rest = args.into_iter();
    while let Some(arg) = rest.next() {
        if arg == "--recent" {
            recent = Some(PathBuf::from(rest.next().ok_or(USAGE)?));
        } else {
            positional.push(arg);
        }
    }
    let [out, scenario] = positional.as_slice() else {
        return Err(USAGE.to_string());
    };
    let out = PathBuf::from(out);
    // A frozen World is not opened here: opening it would upgrade it, which is what the test is for.
    let info = match scenario.as_str() {
        "hierarchy" => Some(hierarchy(&out)?),
        "small" => Some(small(&out)?),
        "large" => Some(large(&out)?),
        "large-known-by" => Some(large_known_by(&out)?),
        "rules" => Some(rules(&out)?),
        "calendar" => Some(calendar(&out)?),
        "calendar-eras" => Some(calendar_eras(&out)?),
        "audiences" => Some(audiences(&out)?),
        "audiences-tree" => Some(audiences_tree(&out)?),
        "summary" => Some(summary(&out)?),
        "frozen" => {
            frozen(&out, FROZEN_VERSION)?;
            None
        }
        "frozen-secrets" => {
            frozen_secrets(&out)?;
            None
        }
        "frozen-levels" => {
            frozen_levels(&out)?;
            None
        }
        other => {
            return Err(format!(
                "unknown scenario `{other}`; use hierarchy, small, large, large-known-by, rules, calendar, calendar-eras, audiences, audiences-tree, summary, frozen, frozen-secrets or frozen-levels"
            ))
        }
    };
    if let Some(list) = recent {
        let info =
            info.ok_or("a frozen World is not opened, so it cannot be added to the recent list")?;
        ok(record_recent_world(&list, &info))?;
    }
    Ok(out)
}

/// A World as an old schema version left it: the file a previous version wrote. Opening it upgrades it and takes a
/// Checkpoint. One from below version 7 also leaves `<name>.pre-v7.bak` beside it.
fn frozen(out: &Path, version: u32) -> Seeded<()> {
    let dir = out
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stem = out
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("the output needs a file name")?;
    let built = support::frozen_world(dir, stem, version);
    if built != out {
        return Err(format!(
            "expected the frozen World at {}, built {}",
            out.display(),
            built.display()
        ));
    }
    Ok(())
}

/// A World from before secrets had knowers (ADR 0034), written as that version stored it, with no engine call. The
/// Duke's one secrets text names two Nodes, so he has two mention Edges: the DM gave the first a Known by list, and
/// renamed the second (a rename clears the mention flag). The DM's own Label `secret` is on the Drowned Hand, in a Tier.
fn frozen_secrets(out: &Path) -> Seeded<()> {
    frozen(out, FROZEN_SECRETS_VERSION)?;
    let node = |title: &str, label: i64| {
        let id = support::add_node(out, title);
        support::label_node(out, id, label);
        id
    };
    let person = support::label_id(out, "Person");
    let duke = node("Duke Perrin", person);
    let ysra = node("Lady Ysra", person);
    node("Silas Quint", person);
    let guard = node("Boar Guard", support::label_id(out, "Faction"));
    let mill = node("Old Mill", support::label_id(out, "Dungeon/POI"));
    let own = support::add_label(out, "secret");
    node("The Drowned Hand", own);

    let link = support::add_edge(out, duke, guard, "is mentioned", false);
    support::add_edge(out, duke, mill, "secretly owns", false);
    let text =
        format!("He pays the @[Boar Guard](node:{guard}) and owns the @[Old Mill](node:{mill}).");
    let conn = support::open(out);
    let write = |sql: &str, values: &[&dyn rusqlite::ToSql]| {
        conn.execute(sql, values)
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    write(
        "UPDATE nodes SET secrets = ?1 WHERE id = ?2",
        &[&text, &duke],
    )?;
    write("UPDATE edges SET from_mention = 1 WHERE id = ?1", &[&link])?;
    write(
        "INSERT INTO edge_audiences (edge_id, node_id) VALUES (?1, ?2)",
        &[&link, &ysra],
    )?;
    write(
        "INSERT INTO tier_labels (label_id, tier_id) SELECT ?1, id FROM tiers WHERE name = 'City'",
        &[&own],
    )
}

/// A World from before Known by had levels (ADR 0034, amendment of 2026-12-30), written as that version stored it, with no
/// engine call. Two Nodes have the built-in Secret Label: Lady Ysra knows the Cult, and nobody knows the Crypt. The Duke
/// has one secret that Lady Ysra knows and one that nobody knows, and one of his two Edges is known only by her.
fn frozen_levels(out: &Path) -> Seeded<()> {
    frozen(out, FROZEN_LEVELS_VERSION)?;
    let label = |name: &str| support::label_id(out, name);
    let node = |title: &str, labels: &[i64]| {
        let id = support::add_node(out, title);
        for label in labels {
            support::label_node(out, id, *label);
        }
        id
    };
    let duke = node("Duke Perrin", &[label("Person")]);
    let ysra = node("Lady Ysra", &[label("Person")]);
    let mill = node("Old Mill", &[label("Dungeon/POI")]);
    let cult = node("The Cult", &[label("Faction"), label("Secret")]);
    node("The Crypt", &[label("Secret")]);
    support::add_secret(out, duke, 0, "He gambles.", &[ysra]);
    support::add_secret(out, duke, 1, "He is a changeling.", &[]);
    support::add_edge(out, duke, ysra, "loves", false);
    let owns = support::add_edge(out, duke, mill, "owns", false);
    let conn = support::open(out);
    for (sql, of, knower) in [
        (
            "INSERT INTO node_knowers (node_id, knower_id) VALUES (?1, ?2)",
            cult,
            ysra,
        ),
        (
            "INSERT INTO edge_audiences (edge_id, node_id) VALUES (?1, ?2)",
            owns,
            ysra,
        ),
    ] {
        conn.execute(sql, [of, knower]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn ok<T>(result: Result<T, EngineError>) -> Seeded<T> {
    result.map_err(|e| e.to_string())
}

/// Known by this Node alone, which does not hide it.
fn known_only_to(node: i64) -> KnownByContent {
    KnownByContent {
        scope: KnownByScope::Some,
        being_hidden: false,
        knower_ids: vec![node],
    }
}

/// The id of a built-in or custom Label by its name.
fn label(path: &Path, name: &str) -> Seeded<i64> {
    ok(list_labels(path))?
        .into_iter()
        .find(|l| l.name == name)
        .map(|l| l.id)
        .ok_or_else(|| format!("no Label named {name}"))
}

fn node(path: &Path, title: &str, labels: &[&str]) -> Seeded<i64> {
    let id = ok(create_node(path, title))?.id;
    if !labels.is_empty() {
        let ids = labels
            .iter()
            .map(|name| label(path, name))
            .collect::<Seeded<Vec<i64>>>()?;
        ok(set_node_labels(path, id, &ids))?;
    }
    Ok(id)
}

/// Gives a Node its hook and trait bullets (the card's text).
fn describe(path: &Path, id: i64, title: &str, hook: &str, traits: &[&str]) -> Seeded<()> {
    // The Node's secrets are kept as they are, Known by included: the list is the whole truth, so it is sent back unchanged.
    let secrets = ok(get_node(path, id))?
        .secrets
        .into_iter()
        .map(|s| {
            let known = s.known_by.expect("the DM reads who knows a secret");
            SecretEntry {
                id: Some(s.id),
                text: s.text,
                known_by: KnownByContent {
                    scope: known.scope,
                    being_hidden: known.being_hidden,
                    knower_ids: known.knowers.into_iter().map(|k| k.id).collect(),
                },
            }
        })
        .collect();
    let content = CardContent {
        title: title.to_string(),
        hook: hook.to_string(),
        traits: traits.iter().map(|t| t.to_string()).collect(),
        secrets,
    };
    ok(save_card(path, id, content, None)).map(|_| ())
}

/// An Edge from source to target. A containment Edge reads "source located in target".
fn edge(path: &Path, source: i64, target: i64, predicate: &str, containment: bool) -> Seeded<i64> {
    Ok(ok(create_edge(path, source, target, predicate, containment))?.id)
}

fn past(path: &Path, id: i64) -> Seeded<()> {
    ok(set_edge_time_state(path, id, TimeState::Past)).map(|_| ())
}

fn rumor(path: &Path, id: i64) -> Seeded<()> {
    ok(set_edge_certainty(path, id, Certainty::Rumor)).map(|_| ())
}

/// The World the e2e suite drives: a containment hierarchy in every Tier, a Node in two containers,
/// a redundant shortcut, a Tier mismatch, a root with no Tier, an unplaced Node, a Session Log whose
/// bullet mentions two Nodes with no Edge between them, and past, rumoured and past-rumoured Edges.
fn hierarchy(out: &Path) -> Seeded<WorldInfo> {
    let info = ok(create_world(out, "Eldermarch"))?;
    let p = out;

    let eldermarch = node(p, "Eldermarch", &["Planet"])?;
    let northmarch = node(p, "Northmarch", &["Continent"])?;
    let southreach = node(p, "Southreach", &["Continent"])?;
    let khazan = node(p, "Khazan", &["Kingdom"])?;
    let ashford = node(p, "Ashford", &["City"])?;
    let port_vell = node(p, "Port Vell", &["City"])?;
    let lord_mire = node(p, "Lord Mire", &["Person"])?;
    let sable_isle = node(p, "Sable Isle", &["Planet"])?;
    let shrine = node(p, "Wandering Shrine", &[])?;
    let _lost_letter = node(p, "The Lost Letter", &[])?;
    let king = node(p, "King Aldric", &["Person"])?;
    let far_isles = node(p, "The Far Isles", &[])?;
    let session = node(p, "Session 12", &["Session Log"])?;

    describe(
        p,
        lord_mire,
        "Lord Mire",
        "Lord of the Mire, sworn to King Aldric.",
        &["Keeps the causeway"],
    )?;
    describe(p, king, "King Aldric", "Ruler of Eldermarch.", &[])?;
    describe(p, khazan, "Khazan", "A kingdom of salt roads.", &[])?;

    // Containment: the child is the source, the container the target (ADR 0018).
    edge(p, northmarch, eldermarch, "located in", true)?;
    edge(p, southreach, eldermarch, "located in", true)?;
    edge(p, khazan, northmarch, "located in", true)?;
    edge(p, ashford, khazan, "located in", true)?;
    edge(p, port_vell, khazan, "located in", true)?;
    edge(p, port_vell, southreach, "located in", true)?;
    edge(p, ashford, eldermarch, "located in", true)?;
    edge(p, lord_mire, ashford, "located in", true)?;
    edge(p, sable_isle, ashford, "located in", true)?;
    edge(p, sable_isle, shrine, "located in", true)?;
    ok(create_child_node(
        p,
        lord_mire,
        "Mire Keep",
        "is seat of",
        true,
    ))?;

    // Ordinary Edges with Time State and Certainty.
    edge(p, king, lord_mire, "funds", false)?;
    edge(p, lord_mire, khazan, "trades with", false)?;
    let spies = edge(p, king, ashford, "has spies in", false)?;
    rumor(p, spies)?;
    let allied = edge(p, king, far_isles, "allied with", false)?;
    past(p, allied)?;
    let bribed = edge(p, king, khazan, "once bribed", false)?;
    past(p, bribed)?;
    rumor(p, bribed)?;

    // A session bullet that mentions two Nodes with no Edge between them.
    describe(
        p,
        session,
        "Session 12",
        "The party sailed for the Far Isles.",
        &["x"],
    )?;
    let mention =
        format!("@[Lord Mire](node:{lord_mire}) rode to @[The Far Isles](node:{far_isles})");
    ok(set_node_text(
        p,
        session,
        TextField::Trait(0),
        &mention,
        None,
    ))?;

    Ok(info)
}

/// Three Nodes and two Edges: the smallest World with something to look at.
fn small(out: &Path) -> Seeded<WorldInfo> {
    let info = ok(create_world(out, "Small World"))?;
    let p = out;
    let alpha = node(p, "Alpha", &["Person"])?;
    let beta = node(p, "Beta", &["Town/Village"])?;
    let gamma = node(p, "Gamma", &[])?;
    edge(p, alpha, beta, "allied with", false)?;
    edge(p, beta, gamma, "trades with", false)?;
    Ok(info)
}

/// A World with a calendar (ADR 0026), present on 1 June, year 1000. One Edge runs from year 100 to 140, one Node is an
/// Event on 2 March, year 500, and one Edge is undated. The Timeline (ADR 0031) also has a Herald, a Siege Period and an
/// undated Event. The as-of view (ADR 0031) hides the first and the Event at a
/// year such as 200, and the undated Edge always shows.
fn calendar(out: &Path) -> Seeded<WorldInfo> {
    let info = ok(create_world(out, "Calendar World"))?;
    let p = out;
    let mut input: CalendarInput = calendar_preset(CalendarPreset::EarthStyle);
    input.present = CalendarDate {
        year: 1000,
        month: 6,
        day: 1,
    };
    ok(save_calendar(p, input))?;
    let aldric = node(p, "Aldric", &["Person"])?;
    let harbour = node(p, "Harbour", &["Town/Village"])?;
    let market = node(p, "Market", &[])?;
    let coronation = node(p, "Coronation", &["Event"])?;
    let rules = edge(p, aldric, harbour, "rules", false)?;
    ok(set_edge_dates(
        p,
        rules,
        Some(exact_day(100, 1, 1)),
        Some(exact_day(140, 12, 31)),
    ))?;
    edge(p, aldric, market, "trades at", false)?;
    edge(p, aldric, coronation, "crowned at", false)?;
    ok(set_node_dates(
        p,
        coronation,
        Some(exact_day(500, 3, 2)),
        None,
    ))?;
    // Timeline (ADR 0031, ticket 11): a Herald one day after the Coronation, so the two stack at era zoom; a Siege
    // Period that spans 480 to 510; and an Event with no date, which waits in the Unplaced tray.
    let herald = node(p, "Herald", &["Event"])?;
    ok(set_node_dates(p, herald, Some(exact_day(500, 3, 3)), None))?;
    ok(create_label(p, "Battle"))?;
    let siege = node(p, "Siege", &["Period", "Battle"])?;
    ok(set_node_dates(
        p,
        siege,
        Some(exact_day(480, 1, 1)),
        Some(exact_day(510, 12, 31)),
    ))?;
    node(p, "Unsung Feast", &["Event"])?;
    Ok(info)
}

/// The `calendar` World with one Era, open at the start. The Timeline has an axis with a width only when there is an
/// Era, and that Era starts at the earliest Event: the Siege in 480, or the Coronation in 500 when the Siege is hidden.
fn calendar_eras(out: &Path) -> Seeded<WorldInfo> {
    let info = calendar(out)?;
    ok(save_eras(
        out,
        vec![EraInput {
            name: "Age of Ash".into(),
            start: None,
            epoch: None,
            primary: NotationKind::After,
            hook: None,
            secret: false,
            dm_secret: None,
        }],
    ))?;
    Ok(info)
}

/// Audiences (ADR 0028, ticket 02): Aldric's `rules` Edge to Harbour is known only by the Cult, and `trades at` to
/// Market is known to everyone. Viewed as Aldric, Harbour and its Edge are left out.
fn audiences(out: &Path) -> Seeded<WorldInfo> {
    let info = ok(create_world(out, "Audience World"))?;
    let p = out;
    let aldric = node(p, "Aldric", &["Person"])?;
    let harbour = node(p, "Harbour", &["Town/Village"])?;
    let market = node(p, "Market", &[])?;
    let cult = node(p, "Cult of the Seven", &["Faction"])?;
    let rules = edge(p, aldric, harbour, "rules", false)?;
    ok(set_edge_known_by(p, rules, known_only_to(cult)))?;
    edge(p, aldric, market, "trades at", false)?;
    Ok(info)
}

/// The Tree-mode View as scenario (ADR 0018, ADR 0028). Tree mode draws containment only, so every Node here is placed by
/// a containment Edge: Aldric and Market lie in Marches for everyone, but Harbour's containment Edge is known only by
/// the Cult. Viewing as Aldric leaves Harbour out of the tree. Kept apart from `audiences`, whose Graph-mode counts
/// (the `rules` Edge and Harbour) must not shift.
fn audiences_tree(out: &Path) -> Seeded<WorldInfo> {
    let info = ok(create_world(out, "Audience Tree World"))?;
    let p = out;
    let aldric = node(p, "Aldric", &["Person"])?;
    let harbour = node(p, "Harbour", &["Town/Village"])?;
    let market = node(p, "Market", &[])?;
    let marches = node(p, "Marches", &["Kingdom"])?;
    let cult = node(p, "Cult of the Seven", &["Faction"])?;
    edge(p, aldric, marches, "lives in", true)?;
    edge(p, market, marches, "part of", true)?;
    let part = edge(p, harbour, marches, "part of", true)?;
    ok(set_edge_known_by(p, part, known_only_to(cult)))?;
    Ok(info)
}

/// The body of an onboarding summary as the app stored it before onboarding was removed (ADR 0037): compact JSON,
/// camelCase names. The ids are those of the two Nodes `summary` creates first.
const SUMMARY_BODY: &str = r#"{"mode":"conversational","modeName":"Conversational","text":"Harasia is a port city of glass towers, ruled by Lady Veyl.","nodes":[{"id":1,"title":"Harasia"},{"id":2,"title":"Lady Veyl"}]}"#;

/// Two Nodes and one saved onboarding summary (ADR 0023). The app makes no new summaries, so the settings dialog's
/// list, open and delete are tested on this one.
fn summary(out: &Path) -> Seeded<WorldInfo> {
    let info = ok(create_world(out, "Summary World"))?;
    let p = out;
    node(p, "Harasia", &["City"])?;
    node(p, "Lady Veyl", &["Person"])?;
    ok(save_conversation(
        p,
        None,
        &ConversationRecord {
            kind: ConversationKind::OnboardingSummary,
            title: "Conversational onboarding".into(),
            turns: 0,
            body: SUMMARY_BODY.into(),
        },
    ))?;
    Ok(info)
}

fn exact_day(year: i64, month: u32, day: u32) -> DateEntry {
    DateEntry::Exact {
        year: Some(year),
        month: Some(month),
        day: Some(day),
        precision: DatePrecision::Day,
        about: false,
    }
}

/// Eight World Rules with full 200-character hooks: more than either tier's budget holds (ADR 0027), so the Label
/// catalogue names the rules left out. Plus one ordinary Node, which is not pinned.
fn rules(out: &Path) -> Seeded<WorldInfo> {
    let info = ok(create_world(out, "Rules World"))?;
    let p = out;
    let hook: String =
        "Every rule is stated plainly so the model can follow it without guessing at the setting. "
            .repeat(3)
            .chars()
            .take(200)
            .collect();
    for i in 1..=8 {
        let title = format!("Rule {i}");
        let id = node(p, &title, &["World Rules"])?;
        describe(p, id, &title, &hook, &[])?;
    }
    node(p, "Harasia", &["City"])?;
    Ok(info)
}

/// A hub with 599 spokes: 600 Nodes in all, enough for the 500-Node batch cap and Show more.
fn large(out: &Path) -> Seeded<WorldInfo> {
    let info = ok(create_world(out, "Large World"))?;
    let p = out;
    let hub = node(p, "Hub", &["City"])?;
    for i in 1..600 {
        let citizen = node(p, &format!("Citizen {i:03}"), &["Person"])?;
        edge(p, citizen, hub, "knows", false)?;
    }
    Ok(info)
}

/// The `large` World with every Edge of the Hub known only by Citizen 001, so each of its 599 Known by fields is Only
/// these and lists Nodes to pick. Written to the file in one go: 599 engine writes would take most of a minute.
fn large_known_by(out: &Path) -> Seeded<WorldInfo> {
    let info = large(out)?;
    support::open(out)
        .execute_batch(
            "INSERT INTO edge_audiences (edge_id, node_id)
             SELECT e.id, n.id FROM edges e, nodes n WHERE n.title = 'Citizen 001';
             UPDATE edges SET known_by_scope = 'some';",
        )
        .map_err(|e| e.to_string())?;
    Ok(info)
}
