//! NOTE's portable music system.
//!
//! Domain state and decisions live here; browser/native hosts execute effects
//! using their own audio, input, visual and timer objects. Public typed modules
//! can be used directly by a native Rust host. Numeric exports adapt the same
//! implementation to WebAssembly without importing browser APIs.

pub mod app_settings;
#[cfg(unix)]
pub mod agent_socket;
#[cfg(not(target_arch = "wasm32"))]
pub mod skills;
pub mod canvas_input;
pub mod chords;
pub mod click_controller;
pub mod computer_keys;
pub mod config;
pub mod constellation_voices;
pub mod demo;
pub mod display;
pub mod drum_machine;
pub mod expression;
pub mod held_notes;
pub mod instrument_catalog;
pub mod instrument_selection;
pub mod key_activation;
pub mod keyboard_input;
pub mod keyboard_view;
pub mod layers;
pub mod loop_format;
pub mod loop_persistence;
pub mod looper;
pub mod metronome;
pub mod midi_import;
pub mod midi_input;
pub mod mixer;
pub mod mixer_controls;
pub mod music;
pub mod music_settings;
pub mod note_bus;
#[cfg(test)]
mod note_bus_reference;
pub mod orb_light;
pub mod pitch;
pub mod rack;
pub mod readout;
pub mod recorder;
pub mod recall;
pub mod rhodes_control;
pub mod scene_catalog;
pub mod scene_quality;
pub mod scene_registry;
pub mod session;
pub mod settings;
pub mod setup;
pub mod signature;
pub mod song_control;
pub mod song_mix;
pub mod store;
pub mod take;
pub mod take_log;
pub mod take_shelf;
pub mod timers;
pub mod timeline_edit;
pub mod timeline_notes;
pub mod timeline_view;
pub mod transport;
pub mod water;
pub mod web_control;
