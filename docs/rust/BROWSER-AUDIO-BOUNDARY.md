# Browser renderer boundary

The shared Rust renderer now runs through an actual AudioWorklet with two stereo
input buses and separate monitoring/recording outputs. The platform adapter
supplies browser services and borrowed buffers. Music, source/effect execution,
mixing, meters and resource retirement stay in the same Rust engine as native.
The [API contract](../../rust/browser-audio/README.md) documents the numeric
protocol, resource ownership, startup and disposal.

The current website still uses its existing Web Audio engine. This checkpoint
does not change the UI, activate a second app backend, retire its TypeScript
implementation or complete the full rewrite. The latest user-facing native
preview remains `60650b20c3909520`; no new GUI package is opened by these tests.

## Clock and input support

Prepared graphs can start at a nonzero absolute audio frame without rendering
elapsed silence. Source initialization metadata travels in one bounded packet,
with the original call clock validated before admission. The input buses admit
their complete geometry/finite values before rendering. External music enters
the master strip and recording tap; live-input monitoring bypasses both.
The float graph output retains values above one while device output retains
its established conversion/clamping behavior.

Live testing reproduced a pause/resume transition at actual frame 8448 with the
renderer expecting 8320. A paused context can expose one unpulled destination
batch. The adapter now records that observed clock, epoch and processing-buffer
budget before resuming. Only the matching bounded whole-quantum gap is accepted.
Unmarked, stale, backward and out-of-budget jumps remain errors. No general
seek, discarded-frame rendering or missed-onset retiming is introduced.

The shared clock transition retains sample cursors and oscillator/filter/room
histories. Piano cursors and active Organ cabinets now participate, alongside
the existing voice automation and click route. Native device behavior remains
on its original path unless its host explicitly supplies an observation.

## Evidence and limits

The receipt binds exact sources,
binaries and reports. Actual AudioWorklet monitoring and recording PCM match
native replay of the same commands/clocks byte-for-byte in 12 early/late cases
across 8–192 kHz. Separate browser checks cover both input routes, refused
command prefixes, returned transferred PCM and live pause/resume with all nine
held instruments and a Rust click. Deterministic Rust tests reject unobserved
jumps, retain sample position across a valid gap and preserve absolute stops.
Debug/release guards cover all nine instruments, publication/retirement,
input buses, metering and a suspension without callback allocations/frees.

The previous 72 complete-renderer native/WASM cases and frozen native extraction
oracle remain separate from this real-worklet gate. Original full-mixer checks
retain their existing thresholds and strict diagnostics. Earlier high-rate
mixed-channel Felt and compressor failures remain unaccepted.
The later Piano/Felt filter-tail correction closes the
Felt cases; the broader compressor edge remains separate unfinished work.

The next application work is the main-thread Rust lifecycle/lease/cache wiring,
initial gesture/readiness, interruption and recording/export acceptance. The
candidate has not established all browser/device or physical MIDI behavior,
audible listening, performance acceptance or universal numerical identity.
The complete native UI/visual/media and GarageBand-style Tracks requirements
remain in the original full goal. Nothing is pushed or production-deployed.
