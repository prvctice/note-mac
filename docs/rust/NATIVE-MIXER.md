# Native instrument, room and master graph

This graph-adoption checkpoint is followed by [native mixer controls and saved values](../../rust/native-audio/src/control/mixer_host.rs). The evidence below describes its original bundle.

Development bundle `e04a036ba351348a` connects all nine native instruments to the
shared Rust post-voice mixer. Its executable SHA-256 is
`c618d5ccb3c59d23ea4f5f11657ebcf2e8efa063ecd1fe3e2b307e1f1e7b249b`.
Open `artifacts/native-window/bundles/e04a036ba351348a/NOTE Native Preview.app`,
enable Sound, then select Grand piano or Felt. The existing NOTE presentation and
track controls remain. This is a native audio integration checkpoint, not
completion of the rewrite or website DSP adoption.

The callback now advances one routed source engine and one shared mixer per
sample. Each new source captures its track/backing destination. Changing the
armed track cannot reroute that source. Organ retains separate destination
cabinets; other sounds retain their instrument identity instead of collapsing
into one dry sum. Core still owns destination mapping, strip bands, ranges/dB
policy and instrument selection.

Tracks feed separate per-instrument EQ/pan/fader instances, followed by shared
instrument compression/trim, the original dry/normalized room mix, master EQ and
4x guard. Capture receives `pre_master`; click and monitor volume/mute follow it.
The earlier artificial 0.2 device multiplier and dry capture path are replaced.
Sound starts off, device faults remain silent, and `--silent` still hard-locks
output. The callback performs no decoding, I/O, locks, allocation or destruction
of transferred sample resources.

The existing Level control now changes listening volume on held notes while
leaving recorded music unchanged. Player/track expression starts at unity;
backing uses its separately restored `accompanimentVolume`. Global volume is
never multiplied into each new source as well. Room mix now follows selected
instrument defaults/stashes and saved `reverb`. These use the website's existing
keys, with unknown settings and other capabilities preserved. Track/master
controls have a typed ordered queue; their native UI and saved-mixer projection
remain work. This preview starts their strips flat and does not claim restoration
of the website's saved mixer values.

Selecting or restoring an instrument warms its shared bus ahead of a note,
without manufacturing a track strip or restarting the compressor on each key.
Source, Organ, mixer and sample-resource controls share one bounded queue and
ordered acknowledgments. Mixer controls have no fabricated voice lease. Reports
record structured operation values and application frames.

## Closing and recording history

A retired source is not evidence that the room and master history have finished.
The shared mixer now tracks a conservative remaining history from source/strip,
compressor, room and guard activity; monitor-only clicks do not extend it.
Native `Host::drained` requires that history to reach zero as well as all existing
voice, click, sample and worker ownership checks. Reports expose `mixerTailFrames`.
Normal close keeps rendering after voices retire. The wall-clock resource-drain
limit is six seconds, independently of storage I/O; bounded window auditions
reserve that time while leaving at least one second before a deadline stop.
A forced device drop remains a failed drain. Final graph destruction occurs only
after the device stream stops on its ordinary-thread owner.

## Evidence

Four real native-window runs use the exact packaged executable, with isolated
Piano/Felt record/play/reopen stores. The final three launches run from
`/private/tmp`, resolving all recordings inside the bundle. All pass the read-only
workflow verifier: zero speaker samples, late starts and callback faults;
complete music-tail drain; 52 samples loaded/returned; zero retained ownership,
credits, workers and forced cleanup; both persistence workers joined. Piano and
Felt screens were inspected. These use injected egui interactions in a real
window; physical keyboard/MIDI and audible listening remain separate evidence.

All 68 native audio unit tests pass. Four added integration tests pass in debug
and release: byte-identical recorded music during live monitor-volume changes,
independent track-strip output, room history after voice retirement, and separate
saved monitor/backing levels plus immutable player routing. All four existing
callback allocation guards pass in debug/release. The sampled callback guard now
retains initial pending silence and additionally renders the full room history to
exact final silence before confirming ownership return.

All 112 native-window tests and strict lint pass. Musical preference projection
checks cover independent room/monitor/backing keys and existing backing-level
normalization. All 222 DSP tests pass (133 library, 89 integration), including
warming and tail-history checks. The final DSP passes the complete 132-case
native/WASM/original-browser mixer gate, with its documented composition budget
and independent exact-input master checks. Primitive gates and the broader
unaccepted compressor edge are unchanged.

Artifacts are under `artifacts/native-mixer-window-v1` and
`artifacts/native-mixer-graph-gate-v1`; the
validation receipt binds code, binary, resource,
report and test evidence. The previous Piano/Felt bundle remains available.

Native mixer/room controls, saved mixer values, meters, external-input services,
full recording/media export, performance/listening, physical MIDI and complete
Tracks workflows remain work. Website startup/suspend and shared DSP adoption
remain work; its current runtime and production were not changed. Nothing was
pushed or deployed.

[Shared mixer DSP](MIXER-DSP.md) · [Architecture map](../ARCHITECTURE-MAP.md) ·
Track workflow acceptance
