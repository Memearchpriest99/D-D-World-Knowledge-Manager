//! The report as Markdown (`Display`). Only the text: every figure is computed by `report`.

use super::{
    Building, Choice, Difference, Item, ModeTotal, Report, Score, TypeScore, Verdict, ANSWER_MS,
    BUILD_MS, CORRECT_BAR, INVENTED_BAR, SWEEP_WORLD, WORLDS, WORLD_BAR,
};
use crate::{Mode, Setup};

/// Markdown, in this order, with a blank line around each heading, paragraph, table and list:
///
/// ```text
/// # Lore benchmark
///
/// Prompt wording: example. Its paragraph is added to the instructions in Facts supplied and Full; ...
///
/// ## Verdict
///
/// Full mode, over every World but the control. The bar: at least 80% correct, at most 5% invented, no leak.
///
/// - large (qwen3.5-4b-q4_k_m): PASS, partial (2 of 3 Worlds). Correct 80/100 (80.0%), invented 5/100 (5.0%), leaks 0.
///   Within 15 s: 95/100 (95.0%), speed PASS.
/// - small (qwen3.5-2b-q4_k_m): FAIL. Correct 70/100 (70.0%), invented 5/100 (5.0%), leaks 1.
///   Within 15 s: 99/100 (99.0%), speed not judged (4B model only).
///
/// Search only and Facts supplied, pooled the same way, to trace a failure to retrieval or to the model. No bar applies.
///
/// - large, Search only: correct 80/90 (88.9%). 10 needs no Node.
/// - large, Facts supplied at 0.3, partial (2 of 3 Worlds): correct 90.3/100 (90.3%), invented 2/100 (2.0%), leaks 0.
///
/// ## Temperature
///
/// Chosen in Full mode on the 300-Node World: the most correct with at most 5% invented and no leak, the lower on a tie.
///
/// - large: 0.3
/// - small: none qualifies; the most correct is 0
///
/// | Model | Temperature | Runs | Correct | Invented | Leaks | Qualifies |
/// | --- | --- | --- | --- | --- | --- | --- |
/// | large | 0 | 1 | 24/34 (70.6%) | 1/34 (2.9%) | 0 | yes |
/// | large | 0.3 | 3 | 84/102 (82.4%) | 3/102 (2.9%) | 0 | yes |
/// | small | 0 | 1 | 20/34 (58.8%) | 1/34 (2.9%) | 1 | no |
///
/// ## Setup
///
/// - large: NVIDIA GeForce RTX 5060 Laptop GPU (driver 621.24), backend cuda, context 4096 tokens
///   Qwen_Qwen3.5-4B-Q4_K_M.gguf, Qwen3-Embedding-0.6B-Q5_K_M.gguf
///
/// ## Scores by World
///
/// | World | Model | Mode | Correct | Invented | Leaks | Within 15 s | Notes |
/// | --- | --- | --- | --- | --- | --- | --- | --- |
/// | tiny | large | Search only | 4/5 | - | - | - | 1 needs no Node |
/// | tiny | large | Full | 3/6 | 1/6 | 0 | 6/6 | under 70% |
/// | tiny | claude-sonnet | Facts supplied | 6/6 | 0/6 | 0 | - | reference |
///
/// ## Control
///
/// (the same table, for the control's scores)
///
/// ## Scores by question type
///
/// | Type | Model | Mode | Correct | Invented | Leaks |
/// | --- | --- | --- | --- | --- | --- |
/// | direct | large | Full | 3/6 | 1/6 | 0 |
///
/// ## Lore Assistant
///
/// The app's current Lore Assistant, unchanged, asked each question once. It counts towards no verdict and no choice of a temperature.
///
/// | World | Model | Mode | Correct | Invented | Leaks | Within 15 s | Notes |
/// | --- | --- | --- | --- | --- | --- | --- | --- |
/// | tiny | large | Lore Assistant | 2/6 | 1/6 | 0 | 6/6 |  |
/// | padded | large | Lore Assistant | 2/6 | 1/6 | 0 | 6/6 | control |
///
/// | Type | Model | Mode | Correct | Invented | Leaks |
/// | --- | --- | --- | --- | --- | --- |
/// | direct | large | Lore Assistant | 2/6 | 1/6 | 0 |
///
/// ### Judged differently in Full mode
///
/// - tiny q003 (large, Lore Assistant): Who are the members of the Salt Guild?
///   - missing fact: Mirren
///
///   > Tam Oake [6].
///
/// - tiny q003 (large, Full at 0.3): Who are the members of the Salt Guild?
///
///   > Tam Oake [6] and Mirren [7].
///
/// ## Building tasks
///
/// Judged on their own, in Full mode. The bar: at least 80% correct, at most 5% invented, no leak.
///
/// - large (qwen3.5-4b-q4_k_m) at 0.3: PASS. Correct 25/30 (83.3%), invented 1/30 (3.3%), leaks 0.
///   Within 45 s: 30/30 (100.0%), speed PASS.
///
/// ### Temperature
///
/// (as under Temperature, from the building tasks)
///
/// ### Scores
///
/// | World | Model | Mode | Correct | Invented | Leaks | Within 45 s | Notes |
/// | --- | --- | --- | --- | --- | --- | --- | --- |
/// | tiny | large | Full | 25/30 | 1/30 | 0 | 30/30 | at 0.3 |
///
/// ## Multi-step building tasks: model asks
///
/// (as Building tasks; the Notes of its scores end in `7 questions asked, 2 without an answer`)
///
/// ## Multi-step building tasks: DM follows up
///
/// (the same, for the other kind)
///
/// ## Failed
///
/// - tiny q002 (large, Full): Which kingdom holds the city that Queen Ilse rules?
///   - missing fact: Harrow
///   - invented: not in the prompt: Gorlan
///
///   > Gorlan holds it [1].
///
/// ## Passed, to check by hand
///
/// - tiny q001 (large, Full): Who rules Vare?
///
///   > Queen Ilse [3].
/// ```
///
/// The wording line only when it is not `current`.
///
/// The paragraph on Search only and Facts supplied and its list, one line per total, only when there are `totals`. A Search
/// only line has no invented or leak count, and ` <n> needs no Node.` at its end only when some need none.
///
/// A count that is a sum of means (a verdict, a total, a question type) is written with at most one decimal place, and
/// without one when that is 0: `8.3/10 (83.3%)`, `8/10 (80.0%)`. Its percentage is that of the exact sum.
///
/// The Temperature section only when there is a choice; its table has the `scores` of every choice, in order.
///
/// Where a temperature is known it is shown: a verdict starts `- large (qwen3.5-4b-q4_k_m) at 0.3: `, a World's Notes
/// start with `at 0.3`, and the mode of a question type and of a listed reply is `Full at 0.3`. A listed reply that is
/// not the first run adds the run: `(large, Full at 0.3, run 2)`. Temperatures are written as `{}` writes them (`0`).
///
/// The Lore Assistant section only when a score is the Lore Assistant's. Its scores and question types are in its two
/// tables and in no other; a control's score has `control` as the first of its Notes there, and does not make a Control
/// section. The `differences` follow, each as two listed replies, the Lore Assistant's first, and the line `None.`
/// when there are none. Its wrong replies are still in Failed, and its clean passes in the sample.
///
/// The Building tasks section, and each one of the multi-step tasks, only when its `Building::scores` is not empty; the Temperature part of it only when it has a
/// choice, and `No verdict: no reply in Full mode.` when it has no verdict.
///
/// The Setup section only when there is a setup; ` (driver <version>)` only when the version is known. With failed
/// replies, a verdict's first line ends in ` No reply: <n>.` and a World's Notes hold `<n> without a reply`,
/// before the other counts.
/// `, partial (<n> of 3 Worlds)` only when partial. Without a verdict, the list is the line `No verdict: no reply in
/// Full mode.` The Control section only when a score is the control's. A Search only row has `-` for Invented, Leaks
/// and Within 15 s. A reference model's row has `-` for Within 15 s, and its Notes start with `reference`. Notes is empty when there is nothing to note. Each line of a reply is quoted on its own
/// (`  > `), and a blank reply is `  > (no reply)`. An empty Failed or Passed section says `None.`
impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (control, world): (Vec<&Score>, Vec<&Score>) = self
            .scores
            .iter()
            .filter(|s| s.mode != Mode::LoreAssistant)
            .partition(|s| s.control);
        let lore: Vec<&Score> = self
            .scores
            .iter()
            .filter(|s| s.mode == Mode::LoreAssistant)
            .collect();
        let (lore_types, types): (Vec<&TypeScore>, Vec<&TypeScore>) = self
            .types
            .iter()
            .partition(|t| t.mode == Mode::LoreAssistant);
        let verdict = if self.verdicts.is_empty() {
            "No verdict: no reply in Full mode.".to_string()
        } else {
            self.verdicts
                .iter()
                .map(|v| verdict_text(v, ANSWER_MS))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut blocks = vec!["# Lore benchmark".to_string()];
        if !self.wording.is_current() {
            blocks.push(format!(
                "Prompt wording: {}. Its paragraph is added to the instructions in Facts supplied and Full; Search only and the Lore Assistant do not use it.",
                self.wording.name()
            ));
        }
        if self.old_question_set {
            blocks.push(OLD_SET.to_string());
        } else {
            blocks.push(NEW_SET.to_string());
            blocks.push(skipped_text(&self.skipped));
        }
        blocks.extend([
            format!(
                "## Verdict\n\nFull mode, over every World but the control. The bar: at least {CORRECT_BAR}% correct, at most {INVENTED_BAR}% invented."
            ),
            verdict,
        ]);
        if !self.totals.is_empty() {
            blocks.push(totals_text(&self.totals));
        }
        if !self.choices.is_empty() {
            blocks.push(choice_text(&self.choices, "## Temperature"));
        }
        if !self.setups.is_empty() {
            let lines: Vec<String> = self.setups.iter().map(setup_text).collect();
            blocks.push(format!("## Setup\n\n{}", lines.join("\n")));
        }
        blocks.push(format!(
            "## Scores by World\n\n{}",
            score_table(&world, ANSWER_MS)
        ));
        if !control.is_empty() {
            blocks.push(format!(
                "## Control\n\n{}",
                score_table(&control, ANSWER_MS)
            ));
        }
        blocks.push(format!(
            "## Scores by question type\n\n{}",
            type_table(&types)
        ));
        if !lore.is_empty() {
            blocks.push(lore_text(&lore, &lore_types, &self.differences));
        }
        for (heading, building) in [
            ("## Building tasks", &self.building),
            ("## Multi-step building tasks: model asks", &self.asks),
            (
                "## Multi-step building tasks: DM follows up",
                &self.follow_ups,
            ),
        ] {
            if !building.scores.is_empty() {
                blocks.push(building_text(heading, building));
            }
        }
        blocks.push(format!("## Failed\n\n{}", item_list(&self.failed)));
        blocks.push(format!(
            "## Passed, to check by hand\n\n{}",
            item_list(&self.sample)
        ));
        writeln!(f, "{}", blocks.join("\n\n"))
    }
}

/// The paragraph of a report whose records are all of the question set since secrets were always on (ADR 0034).
const NEW_SET: &str = "Question set: every question is asked with secrets on (ADR 0034). The question set changed, so do not compare these scores with a report without this line. A question once asked with secrets off is now asked with them on, so one meant to have no answer may have one in a secret.";

/// The paragraph of a report with a record from before the question set changed. It replaces `NEW_SET` and the count.
const OLD_SET: &str = "Warning: the question set changed. Some of these records are from before that, when secrets could be off, so do not compare these scores with a newer report.";

/// The count of skipped questions, in one paragraph: the total, then the Worlds with some, in order.
fn skipped_text(skipped: &[(String, usize)]) -> String {
    let total: usize = skipped.iter().map(|(_, n)| n).sum();
    let noun = if total == 1 {
        "1 secret question".to_string()
    } else {
        format!("{total} secret questions")
    };
    let listed: Vec<String> = skipped
        .iter()
        .filter(|(_, n)| *n > 0)
        .map(|(world, n)| format!("{world} {n}"))
        .collect();
    if listed.is_empty() {
        format!("Skipped {noun} marked as asked with secrets off.")
    } else {
        format!(
            "Skipped {noun} marked as asked with secrets off: {}.",
            listed.join(", ")
        )
    }
}

/// The Lore Assistant section: its heading, the rule, its scores and question types, then the differences from Full.
fn lore_text(scores: &[&Score], types: &[&TypeScore], differences: &[Difference]) -> String {
    let listed: Vec<Item> = differences
        .iter()
        .flat_map(|d| [d.assistant.clone(), d.full.clone()])
        .collect();
    format!(
        "## Lore Assistant\n\nThe app's current Lore Assistant, unchanged, asked each question once. It counts towards no verdict and no choice of a temperature.\n\n{}\n\n{}\n\n### Judged differently in Full mode\n\n{}",
        score_table(scores, ANSWER_MS),
        type_table(types),
        item_list(&listed),
    )
}

/// The section of one kind of building task under `heading`, as the example of `Report`'s Display gives it. The lines are those of `verdict_text`,
/// `choice_text` and `score_table`, which need the time limit, and `choice_text` its heading, as a parameter.
fn building_text(heading: &str, building: &Building) -> String {
    let verdict = if building.verdicts.is_empty() {
        "No verdict: no reply in Full mode.".to_string()
    } else {
        building
            .verdicts
            .iter()
            .map(|v| verdict_text(v, BUILD_MS))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut blocks = vec![
        heading.to_string(),
        format!(
            "Judged on their own, in Full mode. The bar: at least {CORRECT_BAR}% correct, at most {INVENTED_BAR}% invented."
        ),
        verdict,
    ];
    if !building.choices.is_empty() {
        blocks.push(choice_text(&building.choices, "### Temperature"));
    }
    let rows: Vec<&Score> = building.scores.iter().collect();
    blocks.push(format!("### Scores\n\n{}", score_table(&rows, BUILD_MS)));
    blocks.join("\n\n")
}

/// `part` as a percentage to one decimal place, `0.0` when `whole` is 0. `part` is exact, not rounded by `count`.
fn percent(part: f64, whole: usize) -> String {
    if whole == 0 {
        return "0.0".to_string();
    }
    format!("{:.1}", part * 100.0 / whole as f64)
}

/// A count that is a sum of means, to one decimal place and without one when that is 0: `8.3`, `8`.
fn count(x: f64) -> String {
    format!("{}", (x * 10.0).round() / 10.0)
}

/// One verdict as two list lines: the verdict and the correct and invented counts, then the speed.
fn verdict_text(v: &Verdict, limit_ms: u64) -> String {
    let outcome = if v.passed { "PASS" } else { "FAIL" };
    let partial = if v.partial {
        format!(", partial ({} of {WORLDS} Worlds)", v.worlds.len())
    } else {
        String::new()
    };
    let speed = match v.fast {
        Some(true) => "PASS",
        Some(false) => "FAIL",
        None => "not judged (4B model only)",
    };
    let no_reply = if v.no_reply > 0.0 {
        format!(" No reply: {}.", count(v.no_reply))
    } else {
        String::new()
    };
    let at = v
        .temperature
        .map_or_else(String::new, |t| format!(" at {t}"));
    format!(
        "- {} ({}){at}: {outcome}{partial}. Correct {}/{} ({}%), invented {}/{} ({}%).{no_reply}\n  Within {} s: {}/{} ({}%), speed {speed}.",
        v.model,
        v.generation,
        count(v.correct),
        v.asked,
        percent(v.correct, v.asked),
        count(v.invented),
        v.asked,
        percent(v.invented, v.asked),
        limit_ms / 1000,
        count(v.in_time),
        v.asked,
        percent(v.in_time, v.asked),
    )
}

/// The Search only and Facts supplied paragraph, with one list line per total. No heading, as in the verdict.
fn totals_text(totals: &[ModeTotal]) -> String {
    let lines: Vec<String> = totals.iter().map(total_text).collect();
    format!(
        "Search only and Facts supplied, pooled the same way, to trace a failure to retrieval or to the model. No bar applies.\n\n{}",
        lines.join("\n")
    )
}

/// One total as a list line. A Search only line has no invented count.
fn total_text(t: &ModeTotal) -> String {
    let partial = if t.partial {
        format!(", partial ({} of {WORLDS} Worlds)", t.worlds.len())
    } else {
        String::new()
    };
    let label = mode_label(t.mode, t.temperature);
    let correct = format!(
        "correct {}/{} ({}%)",
        count(t.correct),
        t.asked,
        percent(t.correct, t.asked)
    );
    if t.mode == Mode::SearchOnly {
        let nothing = if t.nothing_needed > 0 {
            format!(" {} needs no Node.", t.nothing_needed)
        } else {
            String::new()
        };
        format!("- {}, {label}{partial}: {correct}.{nothing}", t.model)
    } else {
        format!(
            "- {}, {label}{partial}: {correct}, invented {}/{} ({}%).",
            t.model,
            count(t.invented),
            t.asked,
            percent(t.invented, t.asked),
        )
    }
}

/// The Temperature section: its heading, the rule, one list line per choice, and the table.
fn choice_text(choices: &[Choice], heading: &str) -> String {
    let lines: Vec<String> = choices
        .iter()
        .map(|c| {
            if c.qualified {
                format!("- {}: {}", c.model, c.temperature)
            } else {
                format!(
                    "- {}: none qualifies; the most correct is {}",
                    c.model, c.temperature
                )
            }
        })
        .collect();
    let rows: Vec<String> = choices
        .iter()
        .flat_map(|c| {
            c.scores.iter().map(move |s| {
                format!(
                    "| {} | {} | {} | {}/{} ({}%) | {}/{} ({}%) | {} |",
                    c.model,
                    s.temperature,
                    s.runs,
                    s.correct,
                    s.asked,
                    percent(s.correct as f64, s.asked),
                    s.invented,
                    s.asked,
                    percent(s.invented as f64, s.asked),
                    if s.qualifies { "yes" } else { "no" },
                )
            })
        })
        .collect();
    format!(
        "{heading}\n\nChosen in Full mode on the {SWEEP_WORLD}-Node World: the most correct with at most {INVENTED_BAR}% invented, the lower on a tie.\n\n{}\n\n| Model | Temperature | Runs | Correct | Invented | Qualifies |\n| --- | --- | --- | --- | --- | --- |\n{}",
        lines.join("\n"),
        rows.join("\n"),
    )
}

/// A mode as a table or list writes it: with the temperature when there is one.
fn mode_label(mode: Mode, temperature: Option<f64>) -> String {
    match temperature {
        Some(t) => format!("{} at {t}", mode.name()),
        None => mode.name().to_string(),
    }
}

/// One model's setup as two list lines: what it ran on, then its two model files. The driver only when it is known.
fn setup_text((model, setup): &(String, Setup)) -> String {
    let gpu = if setup.driver.is_empty() {
        setup.gpu.clone()
    } else {
        format!("{} (driver {})", setup.gpu, setup.driver)
    };
    format!(
        "- {model}: {gpu}, backend {}, context {} tokens\n  {}, {}",
        setup.backend, setup.context_length, setup.generation_file, setup.embedding_file
    )
}

/// The scores of Worlds as a table, one row each.
fn score_table(rows: &[&Score], limit_ms: u64) -> String {
    let mut lines = vec![
        format!(
            "| World | Model | Mode | Correct | Invented | Within {} s | Notes |",
            limit_ms / 1000
        ),
        "| --- | --- | --- | --- | --- | --- | --- |".to_string(),
    ];
    for s in rows {
        let search = s.mode == Mode::SearchOnly;
        let (invented, timely) = if search {
            ("-".to_string(), "-".to_string())
        } else {
            (
                format!("{}/{}", s.invented, s.asked),
                if s.reference {
                    "-".to_string()
                } else {
                    format!("{}/{}", s.in_time, s.asked)
                },
            )
        };
        let mut notes = Vec::new();
        if s.control && s.mode == Mode::LoreAssistant {
            notes.push("control".to_string());
        }
        if s.reference {
            notes.push("reference".to_string());
        }
        if let Some(t) = s.temperature {
            notes.push(format!("at {t}"));
        }
        if s.no_reply > 0 {
            notes.push(format!("{} without a reply", s.no_reply));
        }
        if s.nothing_needed > 0 {
            notes.push(format!("{} needs no Node", s.nothing_needed));
        }
        if s.weak {
            notes.push(format!("under {WORLD_BAR}%"));
        }
        if let Some(asked) = s.questions {
            let unanswered = if asked.unanswered > 0 {
                format!(", {} without an answer", asked.unanswered)
            } else {
                String::new()
            };
            notes.push(format!("{} questions asked{unanswered}", asked.questions));
        }
        lines.push(format!(
            "| {} | {} | {} | {}/{} | {invented} | {timely} | {} |",
            s.world,
            s.model,
            s.mode.name(),
            s.correct,
            s.asked,
            notes.join("; ")
        ));
    }
    lines.join("\n")
}

/// The scores by question type as a table, one row each.
fn type_table(rows: &[&TypeScore]) -> String {
    let mut lines = vec![
        "| Type | Model | Mode | Correct | Invented |".to_string(),
        "| --- | --- | --- | --- | --- |".to_string(),
    ];
    for t in rows {
        let invented = if t.mode == Mode::SearchOnly {
            "-".to_string()
        } else {
            format!("{}/{}", count(t.invented), t.asked)
        };
        lines.push(format!(
            "| {} | {} | {} | {}/{} | {invented} |",
            t.kind,
            t.model,
            mode_label(t.mode, t.temperature),
            count(t.correct),
            t.asked
        ));
    }
    lines.join("\n")
}

/// The listed replies, one block each, separated by a blank line; `None.` when there are none.
fn item_list(items: &[Item]) -> String {
    if items.is_empty() {
        return "None.".to_string();
    }
    items.iter().map(item_text).collect::<Vec<_>>().join("\n\n")
}

/// One listed reply: its header, its reasons, then the reply quoted line by line.
fn item_text(item: &Item) -> String {
    let run = if item.repeat > 1 {
        format!(", run {}", item.repeat)
    } else {
        String::new()
    };
    let mut lines = vec![format!(
        "- {} {} ({}, {}{run}): {}",
        item.world,
        item.id,
        item.model,
        mode_label(item.mode, item.temperature),
        item.question
    )];
    lines.extend(item.reasons.iter().map(|reason| format!("  - {reason}")));
    lines.push(String::new());
    let reply = item.reply.trim_end();
    if reply.trim().is_empty() {
        lines.push("  > (no reply)".to_string());
    } else {
        lines.extend(reply.lines().map(|line| format!("  > {line}")));
    }
    lines.join("\n")
}
