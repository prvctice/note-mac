//! The host timer queue moved to `note_core::timers` (the browser's song
//! control runs the same queue in the page); re-exported here unchanged.
pub use note_core::timers::{Error, Timers};
