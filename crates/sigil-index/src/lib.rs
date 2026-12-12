//! The derived search index under `state/index.sqlite`. `notes/` stays the source of truth:
//! `reconcile` brings the index up to date with it, and any damage is fixed by a rebuild.

mod reconcile;
mod schema;
mod search;

pub use reconcile::{ReconcileReport, Skipped};
pub use schema::{Error, Fresh, Index, Reset, Result, VERSION};
pub use search::{Capture, Hit, Query, Toward, json};
