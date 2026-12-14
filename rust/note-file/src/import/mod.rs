//! Importing a file into a data folder: a plan that decides ([`plan`]),
//! then an apply that writes ([`apply`]). Importing never overwrites.
mod apply;
mod plan;

pub use apply::{apply_import, Imported};
pub use plan::{plan_import, Action, Plan, Planned, SongAction};
