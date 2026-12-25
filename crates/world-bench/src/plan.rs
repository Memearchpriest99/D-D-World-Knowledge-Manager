//! What a run asks: the plan as given, and the single questions it comes to.

use std::time::Duration;

use crate::aids::Aid;
use crate::answering::Answering;
use crate::models::Models;
use crate::records::RecordFile;
use crate::report::chosen_temperature;
use crate::search::Retrieval;
use crate::wording::Wording;
use crate::world::WorldFolder;
use crate::{BenchError, Mode};

/// What a run asks of every World folder: its questions, and its building tasks in the modes Facts supplied and Full.
/// Every mode is asked at every temperature, `repeats` times, but for the two
/// that have none (`temperatures`).
#[derive(Clone, Debug, PartialEq)]
pub struct RunPlan {
    /// The ids of the Model Tiers to run, in order, such as `small` and `large`. Each is loaded in turn.
    pub models: Vec<String>,
    pub modes: Vec<Mode>,
    /// The sampling temperatures, in order. None: each model is asked at the temperature chosen for its questions
    /// (`Report::choices`, whether or not it qualifies) by the records already in the output folder, building tasks too,
    /// and at 0 when they give no choice. Search only has no reply and the Lore Assistant sets no
    /// temperature, so those two are asked once whatever they are.
    pub temperatures: Option<Vec<f64>>,
    /// How often each question is asked at each temperature.
    pub repeats: u32,
    /// How long the model may take for one reply. One that is not complete by then is cut off and recorded as
    /// failed.
    pub reply_limit: Duration,
    /// What is appended to the instructions in Facts supplied and Full.
    pub wording: Wording,
    /// The opt-in changes to the building tasks (`Aid`). Empty: the default prompt and replies.
    pub aids: Vec<Aid>,
    /// Ask only the single-message building tasks (the experiments of `--only building`).
    pub building_only: bool,
    /// Ask only the multi-step building tasks, of both kinds (`--only multi-step`).
    pub multi_step_only: bool,
    /// The answering rules of the questions in Full and Facts supplied (`Answering`). None by default.
    pub answering: Answering,
    /// What retrieval does with its hits in Search only and Full (`Retrieval::current` is the app's).
    pub retrieval: Retrieval,
    /// Whether the building tasks are left out of every mode (the retrieval experiments ask questions only).
    pub questions_only: bool,
}

impl Default for RunPlan {
    /// No model and no mode, which must be given; the chosen temperature or else 0, once, with two minutes for a reply.
    fn default() -> Self {
        RunPlan {
            models: Vec::new(),
            modes: Vec::new(),
            temperatures: None,
            repeats: 1,
            reply_limit: Duration::from_secs(120),
            wording: Wording::Current,
            aids: Vec::new(),
            building_only: false,
            multi_step_only: false,
            answering: Answering::default(),
            retrieval: Retrieval::current(),
            questions_only: false,
        }
    }
}

impl RunPlan {
    /// The plans of the temperature sweep for `models`, one per temperature because the repeats differ, in this order:
    /// 0 once, 0.3 three times, 0.6 three times. Each in the modes Facts supplied and Full.
    pub(crate) fn sweep(models: &[String], reply_limit: Duration) -> Vec<RunPlan> {
        let modes = vec![Mode::FactsSupplied, Mode::Full];
        [(0.0, 1), (0.3, 3), (0.6, 3)]
            .into_iter()
            .map(|(temperature, repeats)| RunPlan {
                models: models.to_vec(),
                modes: modes.clone(),
                temperatures: Some(vec![temperature]),
                repeats,
                reply_limit,
                wording: Wording::Current,
                aids: Vec::new(),
                building_only: false,
                multi_step_only: false,
                answering: Answering::default(),
                retrieval: Retrieval::current(),
                questions_only: false,
            })
            .collect()
    }

    /// Fails with BenchError::Plan, whose text names the value that is wrong, unless:
    ///
    /// - `models`, `modes` and `temperatures` (when given) each have at least one value, and none twice,
    /// - every model is the id of a tier in the tier file, for at least one of the backends in `models`,
    /// - every temperature is a number from 0 to 2 (so not NaN),
    /// - `repeats` and `reply_limit` are more than zero.
    pub(crate) fn check(&self, models: &Models) -> Result<(), BenchError> {
        let plan_error = |text: String| Err(BenchError::Plan(text));
        if self.models.is_empty() {
            return plan_error("no model is given".into());
        }
        if self.modes.is_empty() {
            return plan_error("no mode is given".into());
        }
        let temperatures = self.temperatures.as_deref();
        if temperatures.is_some_and(<[f64]>::is_empty) {
            return plan_error("no temperature is given".into());
        }
        if let Some(i) =
            (1..self.models.len()).find(|&i| self.models[..i].contains(&self.models[i]))
        {
            return plan_error(format!("the model {} is given twice", self.models[i]));
        }
        if let Some(i) = (1..self.modes.len()).find(|&i| self.modes[..i].contains(&self.modes[i])) {
            return plan_error(format!("the mode {:?} is given twice", self.modes[i]));
        }
        let temperatures = temperatures.unwrap_or_default();
        if let Some(i) =
            (1..temperatures.len()).find(|&i| temperatures[..i].contains(&temperatures[i]))
        {
            return plan_error(format!(
                "the temperature {} is given twice",
                temperatures[i]
            ));
        }
        let tiers = &models.tiers;
        for model in &self.models {
            let known = tiers
                .backends
                .iter()
                .any(|b| b.tiers.iter().any(|t| t.id == *model));
            if !known {
                return plan_error(format!(
                    "the model {model} is not a Model Tier in the tier file"
                ));
            }
        }
        for &temperature in temperatures {
            if !(0.0..=2.0).contains(&temperature) {
                return plan_error(format!("the temperature {temperature} is not from 0 to 2"));
            }
        }
        if self.repeats == 0 {
            return plan_error("the repeats must be more than zero".into());
        }
        if self.reply_limit.is_zero() {
            return plan_error("the timeout must be more than zero".into());
        }
        Ok(())
    }

    /// What is left to ask `model`: every question of every World that `records` has no record of yet
    /// (`RecordFile::has`). In this order: World, mode, temperature, repeat, question, each as the plan or the
    /// folder lists it.
    ///
    /// Search only and the Lore Assistant are asked once, with temperature None and repeat 1. They are not asked the
    /// building tasks (`Question::expect`).
    pub(crate) fn left(
        &self,
        worlds: &[WorldFolder],
        model: &str,
        records: &RecordFile,
    ) -> Vec<Pending> {
        let given = match &self.temperatures {
            Some(temperatures) => temperatures.clone(),
            None => vec![chosen_temperature(&records.records, model).unwrap_or(0.0)],
        };
        let mut asks = Vec::new();
        for (world, folder) in worlds.iter().enumerate() {
            for &mode in &self.modes {
                let (temperatures, repeats): (Vec<Option<f64>>, u32) =
                    if matches!(mode, Mode::SearchOnly | Mode::LoreAssistant) {
                        (vec![None], 1)
                    } else {
                        (given.iter().map(|&t| Some(t)).collect(), self.repeats)
                    };
                for temperature in temperatures {
                    for repeat in 1..=repeats {
                        for (question, asked) in folder.questions.iter().enumerate() {
                            // A building task is asked in Facts supplied and Full only, and not at all when the
                            // plan asks questions only.
                            let no_tasks = matches!(mode, Mode::SearchOnly | Mode::LoreAssistant);
                            if asked.expect.is_some() && (no_tasks || self.questions_only) {
                                continue;
                            }
                            let multi_step = asked.multi_step().is_some();
                            if self.building_only && (asked.expect.is_none() || multi_step) {
                                continue;
                            }
                            if self.multi_step_only && !multi_step {
                                continue;
                            }
                            let ask = Pending {
                                world,
                                question,
                                mode,
                                temperature,
                                repeat,
                            };
                            if !records.has(worlds, model, &ask) {
                                asks.push(ask);
                            }
                        }
                    }
                }
            }
        }
        asks
    }
}

/// One question to send to a model, once. With the model's id it is what makes a record unique.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pending {
    /// The index of the World among the run's.
    pub world: usize,
    /// The index of the question in that World.
    pub question: usize,
    pub mode: Mode,
    /// None for Search only and the Lore Assistant.
    pub temperature: Option<f64>,
    /// From 1.
    pub repeat: u32,
}
