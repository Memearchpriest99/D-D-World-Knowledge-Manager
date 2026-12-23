//! The command line, as a value.

use std::path::PathBuf;

use crate::RunPlan;

/// How the command is used; printed with every mistake in it.
pub const USAGE: &str = "\
Usage:
  world-bench check <World folder>...
      Checks World folders for mistakes. Needs no GPU.
  world-bench run <World folder>... --models <ids> [options]
      Asks the local models and writes the records and a report. Needs DM_AI_REAL=1.
      Continues the run that is in the output folder.

Options of run:
  --models <ids>          Model Tiers, such as small,large
  --modes <modes>         search, facts, full (default: all three)
  --temperatures <list>   such as 0,0.3,0.6 (default: 0)
  --repeats <n>           times each question is asked at each temperature (default: 1)
  --timeout <seconds>     the most time for one reply (default: 120)
  --out <folder>          the output folder (default: target/world-bench)
Lists are separated by commas.";

/// What to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Check {
        folders: Vec<PathBuf>,
    },
    Run {
        folders: Vec<PathBuf>,
        plan: RunPlan,
        out: PathBuf,
    },
}

/// Reads the arguments (without the program's name) as USAGE says. Options and folders may come in any order.
///
/// What is not given is as in `RunPlan::default` and DEFAULT_OUT; `modes` is then Search only, Facts supplied, Full.
///
/// Fails with one line that names the argument that is wrong: no command or an unknown one, no World folder, `run`
/// without `--models`, an unknown option (any for `check`), an option without a value or given twice, an unknown
/// mode, a value that is not a number (a whole one for `--repeats` and `--timeout`). Whether the values make sense is
/// left to `run`.
pub fn parse_args(_args: &[String]) -> Result<Command, String> {
    todo!("ticket 07")
}
