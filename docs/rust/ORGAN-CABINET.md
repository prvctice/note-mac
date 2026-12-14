# Organ voices and destination state

The shared Rust DSP engine now renders Organ's nine drawbars, four registrations, foldback,
percussion, deterministic key click, tone, envelope, pitch and volume controls. It can render dry
voices or route them through prepared destination cabinets. The destination-scoped key ledger
supplies the single-trigger percussion decision. The native app still offers its six existing
instruments; its Organ routing, controls and preferences are the next integration. The website
continues to use its established Organ graph. No preview, package or deployment changes are part
of this checkpoint.

## Ownership

`organ::Options` captures registration and the key owner's percussion decision at construction.
Every drawbar retains its source identity, including zero-level drawbars. Optional percussion and
click sources follow them in the original order, up to eleven sources. Ice keeps its original nine
sources. All families reuse the existing envelope, source controls, filters, waveform tables and
voice storage; the platform adapter does not add another Organ release/volume controller.

`organ_cabinet::Cabinet` belongs to an audio destination, shared by all Organ keys routed there.
Its scanner oscillator, bass drum and treble horn keep their phase through new notes, control
changes and silent input. Separate destinations have separate cabinet state. It retains the
original input gain, scanner mix and delay, band split, Doppler delays, amplitude modulation,
stereo panning and independently smoothed speed/chorus controls.

`prepare(rate)` allocates tables and delay storage before the audio device starts. One later
`activate(frame, speed, chorus)` supplies the destination's first-use clock without allocating.
Processing and controls reject an inactive cabinet; a second activation rejects without resetting
it. Invalid channel sizes or nonfinite input reject before state/output changes.

The engine's `prepare_organ_destinations(count)` prepares fixed capacity before rendering.
`Command::StartOrgan` supplies a destination index, or `None` for isolated dry verification.
The first use activates the cabinet at the engine's construction clock, independently of the
note's scheduled onset. Further keys do not reset it. Speed and chorus commands affect existing
cabinets and initial settings of future destinations. Invalid routes fail before voice admission.
Organ source stops retain their logical voice until `Clean` or the shared controller's disconnect
effect arrives. The destination remains owned until the engine is dropped.

`organ_keys::Keys<N>` keeps bounded, destination-scoped onset/release state. A new note triggers
percussion only if no retained key on that destination is held at its requested onset. A future
key cannot suppress an earlier onset. Release clamps to that key's onset; Stop uses the actual
stop clock. Cleanup checks slot and generation together, so an old cleanup cannot remove a
replacement voice. The owner supplies valid current leases and clocks.

## Verification

Native rendering and actual DSP WASM are compared against frozen browser synthesis in real
`OfflineAudioContext`s. Dry cases bypass only the cabinet output connection. Complete-graph cases
expose its private input and retain a zero-valued source there to match Rust's explicit destination
lifetime. Voice/cabinet algorithms and automation remain unchanged. Current emitted Organ, envelope
and helper fragments must match the frozen source exactly. Every sample is compared without
alignment or level fitting, at the fixed maximum error `1e-5` and minimum SNR `80 dB` gates.

Cases cover registrations, fractional onsets, foldback, velocity/brightness inputs, early/scheduled/
late release, repeated stop, bends, volume, chords, percussion retrigger, independent/shared cabinets,
all speed/chorus combinations, late creation, cleanup/restart, idle changes, short gaps and tails.
Additional rates retain the same frame commands, extending duration when needed. The earlier
36 cabinet primitive cases cover 8, 22.05, 44.1, 48, 96 and 192 kHz and arbitrary caller chunks.
WASM memory/buffers stay stable after preparation. The receipt records measured counts and errors;
these are equivalence checks, not performance benchmarks or listening acceptance.

The allocator test exercises all four Organ registrations through two destinations after the
existing mixed-instrument workload. Deferred activation, rendering, pitch/volume/release/stop,
controls and key insert/release/cleanup allocate and free nothing while observed. Unit tests cover
preparation, foldback/source identities, route admission, retained ownership and scalar ABI errors.
Native hosts reject known DSP kinds without app routing before changing a saved track document.
Formatting, strict linting and consumer checks are recorded in the receipt.

## Destination lifetime and migration difference

The original browser can stop pulling a dormant scanner and parameter timelines after every
voice disconnects. Deferred graph cleanup produced different restart PCM for identical commands
in the broad comparison, while native PCM stayed identical. Diagnostic runs are retained.
Chromium describes [silent-node parameter pulling and deferred graph disabling](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/audio_handler.cc)
and the [delay's maximum tail](https://raw.githubusercontent.com/chromium/chromium/main/third_party/blink/renderer/modules/webaudio/delay_handler.cc).

Rust gives each prepared destination a continuous audio clock. The complete-graph comparison
explicitly uses that lifetime in the browser; it does not claim equivalence to asynchronous dormant
graph teardown. This stabilizes idle modulation and control updates. The existing website is
unchanged. Backend adoption still needs application-level acceptance of this migration difference,
listening and full routing checks.

`npm run test:dsp` builds the common native renderer, the cabinet example and DSP WASM, then runs
Organ in the modal comparison and the cabinet primitive comparison. The modal runner exercises
actual WASM when `NOTE_DSP_WASM` names the compiled library. Reports bind binary/source hashes.
Current validation and the earlier cabinet receipt
retain their separate scopes.

## Application integration

[Native Organ integration](../../rust/native-audio/src/control/organ_host.rs) now connects the prepared cabinets and key ledger to
shared track routing, native selection/controls and stored musical preferences. Its application
checks are distinct from this DSP checkpoint. The prepared graph still rejects skipped-pull
clock jumps; a full web suspension contract is not accepted. Website activation needs the complete
instrument/effects/mixer/recording graph and listening review. These remain in the active rewrite.
