# Shared post-voice mixer graph

The shared Rust mixer now composes NOTE's existing track, instrument, room and
master processors. It passes 132 native, actual-WASM and original Web Audio graph
comparisons across 8, 22.05, 44.1, 48, 96 and 192 kHz. This is a graph checkpoint;
at this checkpoint neither application selected it. The subsequent
[native graph integration](NATIVE-MIXER.md) now uses it for all nine sounds;
website DSP adoption remains work.

`note_dsp::mixer::Mixer` receives finite stereo voice outputs with an immutable
track/backing destination and instrument identity. Each track has separate lazy
EQ/pan/fader instances for each sound. All tracks and backing on one instrument
meet before that instrument's single compressor and calibrated output trim.
Backing bypasses track strips. Rhodes retains its additional input trim and
low-pass filter. Instrument bus calibration belongs to the shared DSP instrument
profiles; channel identities, dB conversion, ranges and saved values remain in
`note_core::mixer`.

The combined instrument output feeds the original dry/normalized 2.4-second room
mix, then master EQ/fader and the 4x output guard. `pre_master` is the music
recording tap. External audio joins before the master and bypasses instrument
processing and room. The monitor adds the click at its original 0.5 gain, then
applies global volume/mute. Click, volume and mute do not alter recorded music.
The website's separate `recordingInput` is a recorder service endpoint; it is not
a second implicit path into the master.

The source renderer now emits routed stereo without duplicating voices or
advancing shared Ice/Rhodes modulation more than once per frame. Organ emits
separate destination cabinets. A recycled voice slot rejoins in connection order.
The existing summed API preserves its original addition order and cabinet
sum grouping. One-voice validation engines retain inline storage, including the
new connection-order metadata; existing pending-source allocation tests caught
and prevented an allocation regression here.

## Controls and real-time boundary

All room, FFT, kernel, bus-route and source storage is prepared before rendering.
Activation, accumulation, live controls and processing allocate/free nothing.
A new per-instrument track instance takes the latest requested strip values
immediately; existing instances retain their own glides. Track/master controls
use the existing 7 ms target time constant. Reverb and unmuted monitor-volume
changes use 50 ms; mute/unmute uses 10 ms and remembers volume changed while
muted. Rejected controls/nonfinite inputs do not advance the mixer clock.

The mixer owns one monotonically advancing sample clock. The engineering WASM
bridge accepts an initial absolute clock, with a unit check for nonzero origin;
nonzero-origin browser equivalence and suspended graph history are not yet
accepted. The source-only resume protocol must not be applied to an active mixer.
Native continuous rendering and website startup/suspend adoption remain separate
host work. The bridge's input/output scratch and WASM memory stay fixed during
processing, and every comparison frees its host. Native/WASM outputs are byte
identical with both mixed and fixed 2048-frame caller chunks.

## Numerical evidence and the composition budget

The initial full-graph gate used maximum error 0.00001 for recording/monitor and
0.0001 for raw master output, plus minimum SNR 80 dB. It passed 130/132 cases;
`four-tracks-192000` and `live-strips-192000` exceeded the first limit. Those
reports and failed vectors remain under `artifacts/mixer-triple-matrix-v1`.

Isolation showed the master strip agrees with the browser on identical input.
More decisively, four repeated renders of the unchanged original graph produced
two output hashes, differing by up to 0.000012725591659545898. The original browser
therefore fails that 0.00001 graph gate against itself. Tiny upstream float
summation/convolution differences are amplified by float feedback during live
low-shelf automation at 192 kHz. This is a measured explanation, not an audible
listening or performance result.

The composed graph now uses the existing raw-master budget, maximum error
0.0001 and minimum SNR 80 dB, at all three taps and every rate. Primitive gates
remain unchanged. The stricter original recording/monitor metrics remain in each
row as `strictTaps`. Both named 192 kHz cases additionally require:

- The exact master input captured in the same browser render, without a second
  oracle render or fitted alignment/gain.
- Upstream native/browser input error at most 0.00001 and SNR at least 80 dB.
- The shared strip on that exact browser input within 0.0000001 of the browser
  master output, and reconstruction of the native master within the same limit.
- Byte-identical native/WASM full-graph PCM.

The repeatability diagnostic, original strict failures and composition matrix
have separate retained receipts. No case/rate was removed and no comparison-time
normalization or fitting is used. The broader extreme-parameter compressor
failure remains open; the graph uses only NOTE's two canonical profiles and does
not accept that unrelated compressor case by changing its gate.

## Verification and application work

`npm run test:mixer` runs formatting, graph unit checks, debug/release allocation
guards, strict lint, native/WASM builds and the full muted browser comparison.
`NOTE_MIXER_ARTIFACTS` retains its evidence. `NOTE_MIXER_RATES` and
`NOTE_MIXER_CASE` select diagnoses, not the full acceptance command. Failed runs
retain files; passing PCM is hashed and discarded. Native/WASM overrides can
select the frozen evidence binaries. The main `test:dsp` command includes the
mixer graph comparison.

All 219 DSP tests pass (130 library, 89 integration). A continuous five-second
all-nine-source/three-destination run exercises live EQ/pan/reverb, monitor,
bend/release/cleanup and complete tail drain with zero allocations or frees in
both debug and release. Regression checks pass for all 114 strip cases, seven
modal/Organ chord cases, 12 Piano/Felt overlap/cleanup cases across six rates,
38 pending-source lifecycle cases and the existing source-only resume protocol.
Audio-assets, native-audio and native-window consumers compile with their locks.
These selected source regressions do not replace the earlier complete instrument
and asset matrices.

The validation receipt binds reports, logs, binaries
and source snapshot. Device performance, listening, graph meters and physical
MIDI are not accepted by offline comparisons. Next, connect the graph to native
routes, live controls and recording, then adopt it in the website's Worklet with
verified startup/suspend/resource ownership. Native global level currently acts
as a new-voice multiplier; adoption must make it the website's monitor volume
without multiplying voices twice. Complete recording/export, UI, scenes and
GarageBand-standard Tracks workflows remain part of the full rewrite.

[Architecture map](../ARCHITECTURE-MAP.md) ·
[Native Piano/Felt](../../rust/native-audio/src/control/piano_host.rs) ·
Track workflow acceptance
