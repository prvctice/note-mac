//! Real-time audio-input primitives for audio tracks.
//!
//! Threads and ownership:
//! - Input callback: owns an [`InputLease`] (the persistent [`InputProcessor`])
//!   and only calls `process`. Blocks go to the record ring, frames to the
//!   monitor ring; counters and meters live in [`InputShared`].
//! - Output callback: owns a [`MonitorResampler`] and a [`ClipPlayer`]; both
//!   `render` without allocating, freeing or locking.
//! - `note-audio-takes` thread ([`Recorder`]): drains the record ring, places
//!   samples with [`TakeWriter`] and streams them through [`WavWriter`].
//! - Control thread: [`ClipControl`], [`Recorder`] commands, `attach`/`lend`.
//!
//! Host time is nanoseconds in the device timestamp domain; [`AnchorCell`]
//! relates it to output frames and to the process clock [`mono_ns`].
pub mod capture;
pub mod clips;
pub mod clock;
pub mod gain;
pub mod resample;
pub mod virtual_input;
pub mod wav;
pub mod writer;

pub use capture::{
    input_rings, lend, Block, InputAnchor, InputLease, InputProcessor, InputReturned, InputShared,
    MonitorConsumer, RecordConsumer, BLOCK_FRAMES, MONITOR_FRAMES, RECORD_BLOCKS,
};
pub use clips::{
    clip_channel, ClipControl, ClipHandle, ClipPlayer, PlayRequest, Refusal, Shape, CLIP_BUDGET_BYTES,
    CLIP_SLOTS, CLIP_VOICES, FADE_SECONDS, MAX_PULL, TRACKS,
};
pub use clock::{frame_at, mono_ns, ns_at, Anchor, AnchorCell, OutputAnchor, RateEstimator};
pub use resample::{resample_offline, MonitorResampler, MonitorStats};
pub use virtual_input::{spawn_virtual_input, VirtualHandle, VirtualInput, VirtualOptions};
pub use wav::{parse_wav, read_wav, recover, Recovered, WavData, WavWriter};
pub use writer::{
    bytes_per_minute, free_bytes, preflight, recover_partials, Recorder, RecorderCommand,
    RecorderEvent, Source, TakeReport, TakeSpec, TakeWriter, PREFLIGHT_MINUTES,
};
