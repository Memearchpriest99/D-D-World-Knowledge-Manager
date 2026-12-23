//! What a run asks: the plan as given, and the single questions it comes to.

use std::time::Duration;

use crate::models::Models;
use crate::records::RecordFile;
use crate::world::WorldFolder;
use crate::{BenchError, Mode};

/// What a run asks of every World folder. Every mode is asked at every temperature, `repeats` times.
#[derive(Clone, Debug, PartialEq)]
pub struct RunPlan {
    /// The ids of the Model Tiers to run, in order, such as `small` and `large`. Each is loaded in turn.
    pub models: Vec<String>,
    pub modes: Vec<Mode>,
    /// The sampling temperatures, in order. Search only has no reply, so it is asked once whatever they are.
    pub temperatures: Vec<f64>,
    /// How often each question is asked at each temperature.
    pub repeats: u32,
    /// How long the model may take for one reply. One that is not complete by then is cut off and recorded as
    /// failed.
    pub reply_limit: Duration,
}

impl Default for RunPlan {
    /// No model and no mode, which must be given; temperature 0, once, with two minutes for a reply.
    fn default() -> Self {
        RunPlan {
            models: Vec::new(),
            modes: Vec::new(),
            temperatures: vec![0.0],
            repeats: 1,
            reply_limit: Duration::from_secs(120),
        }
    }
}

impl RunPlan {
    /// Fails with BenchError::Plan, whose text names the value that is wrong, unless:
    ///
    /// - `models`, `modes` and `temperatures` each have at least one value, and none twice,
    /// - every model is the id of a tier in the tier file, for at least one of the backends in `models`,
    /// - every temperature is a number from 0 to 2 (so not NaN),
    /// - `repeats` and `reply_limit` are more than zero.
    pub(crate) fn check(&self, _models: &Models) -> Result<(), BenchError> {
        todo!("ticket 07")
    }

    /// What is left to ask `model`: every question of every World that `records` has no record of yet
    /// (`RecordFile::has`). In this order: World, mode, temperature, repeat, question, each as the plan or the
    /// folder lists it.
    ///
    /// Search only is asked once, with temperature None and repeat 1.
    pub(crate) fn left(
        &self,
        _worlds: &[WorldFolder],
        _model: &str,
        _records: &RecordFile,
    ) -> Vec<Ask> {
        todo!("ticket 07")
    }
}

/// One question to ask, once. With the model's id it is what makes a record unique.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ask {
    /// The index of the World among the run's.
    pub world: usize,
    /// The index of the question in that World.
    pub question: usize,
    pub mode: Mode,
    /// None for Search only.
    pub temperature: Option<f64>,
    /// From 1.
    pub repeat: u32,
}
