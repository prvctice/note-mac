//! Piano fit: turn the `piano-study` measurements of the Salamander grand
//! into whole-keyboard laws and the tables the engine's resonator voice
//! (`note_dsp::resonator_piano`) reads, and score that voice against the
//! recordings with held-out keys kept apart (`docs/piano/M1.md`).
//!
//! - [`measure`]: read `analysis.json` and combine each key's layers.
//! - [`law`]: the smoothing and fitting machinery (P-spline surfaces,
//!   Rigaud's B law, the stretch curve).
//! - [`body`]: the body ring in the bands free of partials.
//! - [`fit`]: the split, the laws, their residuals, and the bake.
//! - [`knock`]: the attack (M3): the knock over and above the strings,
//!   fitted as a force pulse into the body, its laws, and its bake.
//! - [`onset`]: when the strings start after the knock (M3).
//! - [`image`]: the spaced pair's image (M4): each partial, ring mode and
//!   knock band per channel, and the knock's lag.
//! - [`bass`]: the board's low radiation and the strings' longitudinal
//!   motion (BASS.md).
//! - [`phase`]: the strings' starting phases on bass keys without a
//!   recording (BASS2.md).
//! - [`levels`]: the bass law keys' own level law, with the board's
//!   radiation in frequency (PARTIALS.md).
//! - [`damper`]: the key up (M5): the felt's damping rates, landing,
//!   buzz and thump, as laws over the keyboard.
//! - [`release`]: the key up rendered in phrases, its scorecard and its
//!   listening set (M5).
//! - [`tables`]: the `note.piano-tables/1` file.
//! - [`score`]: render, score, the M1 scorecard and the A/B/X listening set.
//!
//! Offline and silent: nothing is played.
pub mod bass;
pub mod body;
pub mod damper;
pub mod fit;
pub mod image;
pub mod knock;
pub mod law;
pub mod levels;
pub mod measure;
pub mod modes;
pub mod onset;
pub mod phase;
pub mod release;
pub mod score;
pub mod tables;
