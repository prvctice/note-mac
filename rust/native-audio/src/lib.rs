//! Native device boundary shared by the finite CLI and native window host.
mod audio_follow;
pub mod audio_import;
pub mod audio_input;
pub mod audio_send;
pub mod automation;
pub mod bounce;
pub mod capture;
pub mod control;
pub mod device;
pub mod drum_sample;
pub mod library;
pub mod lifecycle;
pub mod logbook;
pub mod preview;
pub mod render;
pub mod saved_instrument;
pub mod thread_class;
pub mod trash;
#[cfg(test)]
mod stack_paint;
pub use note_dsp::meter;
/// The instrument format and the stock suite (its old-id table among them),
/// for the hosts above this one and their tests.
pub use note_instrument;

#[cfg(test)]
#[path = "../../audio-assets/tests/support/piano_bank.rs"]
mod piano_bank;
