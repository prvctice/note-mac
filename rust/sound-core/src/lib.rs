//! What a played note sounds like, as plain functions and small state over
//! the instrument set and each track's sound: no threads, clocks, files or
//! operating system. The desktop host (`rust/native-audio`, `Host`) and the
//! browser engine (`rust/web-session`) both call it, so the two decide a
//! note's sound with one implementation (docs/web/SOUND-CORE.md).
//!
//! - [`controls`]: the player controls (the pad's `pad_x`, `pad_y`, the
//!   knobs `k1`..`k3`) a definition declares, a track's values for them and
//!   the [`ControlValues`](note_instrument::ControlValues) a note starts with.
//! - [`plan_chain`]: a bound plan's own chain (its attitude and environment)
//!   following the player controls: the parameter batches it glides by
//!   (`MixerControl::Chain`).
//! - [`fields`]: the Sound square: a track's chosen attitude and
//!   environment (a character, or the instrument's own section) compiled
//!   into one chain with its live controls (`MixerControl::TrackParams`).
//! - [`mono`]: mono (legato) voices: which held voice a note takes over and
//!   which key sounds when one comes up.
//! - [`sound`]: a definition's starting sound (attack, release, tone, room)
//!   and a note's voice parameters.
//! - [`drums`]: the drum machine's sound: the kit a song plays, a hit's
//!   sound, the cap on drum voices, the drums' strip.
pub mod controls;
pub mod drums;
pub mod fields;
pub mod mono;
pub mod plan_chain;
pub mod sound;

pub use controls::{controls_on_track, moved_controls, player_controls, PlayerControl};
pub use fields::{
    track_chain, Character, CharacterInfo, Characters, FieldChain, TrackChainParts, TrackInstrument,
};
pub use mono::{KeyUp, MonoVoice, MonoVoices};
pub use plan_chain::PlanChain;
pub use sound::{note_params, starting_sound};
