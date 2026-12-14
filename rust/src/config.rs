//! Product dimensions shared by the native engine and generated frontend contract.
/// The most tracks a song can hold (the engine's capacity: every per-track
/// array, bus and mixer strip is this long). A song uses 1..=this many
/// ([`looper::Publication::tracks_in_use`](crate::looper::Publication)).
pub const TRACK_COUNT: usize = 6;
/// The tracks a song had before songs chose their own count: a saved song
/// without a `tracks` field uses this many (or more, when its parts sit on
/// later tracks), and the website always has this many.
pub const LEGACY_TRACKS: usize = 2;
const _: () = assert!(LEGACY_TRACKS <= TRACK_COUNT && TRACK_COUNT <= 64);
