//! Hooks are YAML files under `hooks/`. Each run writes one record under `state/runs/`.

pub mod agent_step;
mod brief_note;
pub mod catchup;
pub mod edit;
pub mod hook;
pub mod launchd;
pub mod overview;
mod regular_file;
pub mod runlog;
pub mod runner;
pub mod schedule;
mod template;

pub use hook::{Action, Hook, Hooks, LoadError, MissedPolicy, Trigger};
pub use runlog::{Claim, FiredBy, RunId, RunLog, RunOutcome, RunRecord, SlotKey};
pub use runner::{Ran, StepError};
pub use schedule::{Schedule, Slot, WeekdaySet};
