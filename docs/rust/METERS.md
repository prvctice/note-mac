# Shared audio meters and native display

The mixer now supplies the original analyzer readings from Rust: the latest
2,048 samples, mixed to mono, with peak and RMS in dBFS. Each track is measured
after all of its per-instrument strips have been summed, before instrument bus
compression. Master is measured after its EQ/fader and before the output guard.
Room and external music reach Master; click, monitor volume and monitor mute do
not affect these taps. Stereo phase cancellation therefore has the same effect
on these mono meters as it does in the original website.

`note-dsp::meter` owns the window and chronological analysis. `Mixer` owns its
track/master taps. Window storage is reserved at preparation; first connection
is lazy and allocation-free. An unconnected window ignores incoming samples.
After connection it keeps its history while the host stops reading, matching the
original persistent analyzer nodes. Reading never changes the audio graph's
output or source lifetime. Native destruction remains on the ordinary owner
after the device stream stops.

Native meter frames carry the actual audio-frame position and three copied
readings through the existing bounded PCM queue. They add no queue entries or
voice leases, locks, timers, callbacks or file work to rendering. The control
owner rejects publications older than a new subscription and does not persist
meter state. The cadence follows the audio clock at about 20 Hz, retaining its
phase through block quantization rather than drifting to a lower refresh rate.

The native Mixer paints slim RMS bars and peak marks in the existing strip inks,
beside the faders. Closing the panel/window or minimizing cancels the display
subscription. The macOS adapter reads the system Reduce Motion setting, and
suppresses meter animation when requested. Other native platforms still need
that preference adapter. Full native accessibility remains separate work.
Controls, musical preferences, recording taps and the existing Sound-off behavior
remain available independently of the meter display.

## Build boundary

DSP now follows Core's build pattern: native dependents get a normal hashed Rust
library, and browser drivers explicitly request `cdylib` through `cargo rustc`.
This avoids the former unversioned archive collision between desktop and release
proof builds, while retaining one disposable compiler cache. The meter gate is
run after the final native build to verify that transition without another clean.

## Verification and scope

`npm run test:meter` compares native Rust and WebAssembly with the frozen original
engine meter, including its original lazy analyzer wiring. It checks every
sample's window alignment, both track/master connection paths, six rates,
silence, constants, stereo cancellation, noise, sine signals, window expiry and
late first connection. Invalid bridge batches cannot partially update history;
prepared views remain stable and handles return to zero. Callback allocation
checks cover connection, rendering, live controls and reads with all nine sounds.

All 84 meter cases pass with zero measured difference from the original, and
exact native/WASM bits. All 132 composed mixer cases pass their existing budget.
All 228 DSP tests, 72 native audio unit tests, four integration tests, five native
debug callback guards, the meter guard in release and 117 window tests pass.
Strict lint passes. Four real window checks use the exact packaged executable:
Piano/Felt each change mixer controls, play and reopen with byte-identical saved
settings. Their meters update 38-58 times per run, show activity on track/master
and retain silence on the unused track. All 52 prepared samples are returned,
all music history drains and both file workers join. Reduce Motion was off in
these runs; on-state subscription behavior is covered by widget tests, not a
manual system-preference switch. The final Piano and Felt screens were inspected.

The validation receipt binds sources, exact binaries,
packaged resources, comparison reports and native-window evidence. The native
preview for this checkpoint is `8537beb258ccb89a`. Automated native checks use
injected egui events and silent speaker output; they do not establish physical
OS input, MIDI, audible listening or performance acceptance.

Disposable native compiler output was cleaned only after packaging and checks.
Internal free space increased by 327,644 KiB (about 320 MiB) as measured by `df`.
Eight raw GPU frames were compressed and hash-verified before removal; PNGs,
WAVs, previews, source and preferences remain.

The website still uses its original Web Audio analyzer and gesture adapter.
Shared meter exports are ready for the complete website DSP adapter; this
checkpoint does not activate that backend or retire the website implementation.
The broader compressor edge, remaining visuals/UI, full Tracks workflow
acceptance and native media/export services remain work. The full rewrite stays
active; nothing is pushed or deployed by this checkpoint.
