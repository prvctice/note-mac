# Organ keys and reserved sample preparation

The browser Rust session now uses `note_dsp::organ_keys::Keys`, the same key
model as the native host. Voice preparation inserts the reserved token before
constructing an Organ profile, derives percussion from destination-scoped held
keys and requested on/off times, and rolls back failed preparation. The browser
effect adapter executes release, stop and detach through that Rust ledger.
Read-only session view 4 reports retained Organ keys; existing views are stable.

The actual AudioWorklet now supports reserving a generation-stamped sample
credit before worker dispatch. `SampleStage::publish_reserved` preserves that
token and PCM across a confirmed queue refusal. Only an unpublished reservation
can be locally released; published PCM keeps its credit until the actual renderer
return. The previous automatic-publication API remains supported.

`rust-render-node.js` scopes reservation objects to one renderer and tracks an
outstanding publication/release until its receipt settles. A confirmed refusal
returns transferred PCM and permits retry. Uncertain delivery retains ownership;
successful publication followed by a lost reply is disposed only after actual
renderer destruction. A late rejection cannot recreate reservation bookkeeping
after disposal. Worklet error handling never returns transferred input as though
publication failed after its PCM was already accepted.

## Worker adapter

`rust-sample-preparer.js` supplies four browser workers, using Rust's exported
`PREPARATIONS` bound. It accepts explicit fetch jobs; it contains no sample
selection, LRU or resampling policy. `rust-sample-worker.js` streams bounded input
and calls the existing Rust FLAC decoder/resampler. Rust exports the encoded-byte
bound too. No browser `decodeAudioData` fallback is used by this service.

At most four jobs/results are outstanding. Fetch cancellation aborts I/O; a
synchronous Rust decode settles before the worker can process another message.
The main adapter marks cancellation immediately but waits for the actual result
before its job promise settles. Closing cancels outstanding jobs, waits for
their results, receives zero-decoder-owner close receipts and terminates the
worker threads. Worker faults are reported separately from normal close.
The caller continues to own renderer reservations and releases them after the
corresponding preparation settles. Rust cache/job orchestration remains the
next application integration step, not policy duplicated in this adapter.

The existing limits remain: 16 MiB encoded input and 8,000,000 frames per channel,
up to stereo, for each decoder. Four preparation results are distinct from the
cache's 64 entries/192 MiB and 512 MiB render-owned PCM limit. This is not a total
process-memory or performance claim.

## Verification

`npm run test:audio-services` builds Rust control, renderer and asset WASM and
checks actual muted browser services. The receipt
binds sources, binaries, report hashes and cleanup. Accepted service cases cover:

- Multi-key Organ construction across destinations and scheduled releases:
  percussion flags `1,0,1,0,1`, actual sound and five real voice retirements.
  A Rust boundary test also covers profile-failure key rollback.
- Two renderer instances with identical numeric sample tokens reject a foreign
  reservation before transferring its PCM. A real accepted publication with its
  reply deliberately withheld retains ownership until renderer disposal, then
  leaves zero platform reservation entries.
- Four real FLAC workers at 44.1, 48 and 96 kHz, twelve comparisons against native
  decoding under the original `1e-6` native/WASM limit and byte identity at 48 kHz.
  Real Piano and Felt voices use the prepared 7/11 layers; all four installed
  recordings return through the actual worklet.
- A full 4,096-command queue refuses reserved PCM and transfers it back, then
  accepts retry with the original reservation. Missing files and cancellation
  settle before credit release; close cancels four outstanding jobs with zero
  forced workers or decoder owners.

All twelve worker/native PCM outputs are byte-identical; the existing numerical
limits remain unchanged. Shared control passes eleven unit, seven session and
five operation tests; assets pass eighteen tests and browser runtime seven,
with strict Clippy. The six existing session-service cases, twelve six-rate
controller/PCM programs and renderer/input/suspension/refusal/allocation
regressions all pass again, including eight live virtual-sink contexts and
debug/release pull guards with zero allocations/frees. Native audio passes
all-target compilation. No new native window/device or
listening check is claimed; native preview `0d94230833a66638` is unchanged.

## Remaining application integration

These services now execute real Organ ownership and worker/resource lifetimes.
The existing shared Rust cache and pending-voice models still need connecting
to the browser application owner: warm/urgent selection, failure membership,
readiness-neighbor holds, LRU/eviction/actual-return accounting, bounded completed
work and publication ordering under pressure. Then the application effect pump,
first-gesture readiness, interruptions, full recording/export and website
track/polyphony capacities must pass before changing the selected backend.
Full Rust visual/UI/media/session/native and GarageBand-style Tracks/MIDI
acceptance remain part of the active goal. Nothing was pushed or deployed.
