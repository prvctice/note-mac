//! Reusable native session host. The desktop WebView and diagnostic window use
//! the same control worker; neither frontend owns the audio callback.
pub mod export;
mod link;
pub mod loop_load;
pub mod midi;
mod midi_out;
pub mod persistence;
pub mod session;
pub mod songs;
pub mod store_host;
pub mod waits;
