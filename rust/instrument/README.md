# note-instrument

NOTE's instrument definition format, `note.instrument/1`: an instrument is inert JSON
that wires `note-dsp` blocks together. This crate owns everything about the format:
JSON parsing, the [JSON Schema](schema/note.instrument-1.schema.json), validation with
JSON-path errors, the expression language, the per-voice cost budget and compilation.
`note-dsp` stays free of serde/JSON because it builds for WASM and the audio thread.

See the [stock definitions](suite/) for working examples. Start with [Piano](suite/note-piano.json) to see how the controls shape a resonator voice.

## Use

```rust
let glass = note_instrument::compile(note_instrument::bundled("glass").unwrap())?;
let controls = glass.default_controls();          // macros + hidden values
glass.start(&mut engine, VoiceId(1), params, &controls, Route { destination: 0, bus: 0 })?;
```

The fifteen [stock instruments](suite/) are what the app lists. The nine older built-ins stay compiled for old songs, and hosts reach them through [`Builtins`](src/builtins.rs): it compiles the
bundled definitions once (`Builtins::compile()`, ordinary-thread work), one per
instrument bus (the built-in's `Instrument::code`), prepares an engine for all of them
(`prepare(engine, uniforms, organ_destinations)`, host noise count `noise_frames(rate)`),
gives the mixer its `bus_profiles()`, maps the app's Organ setting names
(`organ_registration`, `organ_chorus`, `organ_speed`), and starts a built-in voice by id
(`start(engine, id, instrument, params, Start::Ready | Pending | Organ(options),
destination)`). `envelope(...)` and `sample_plan(...)` give the control side the
voice-envelope profile and the recordings to load. `note-audio-render::instruments()`
holds the process's compiled set; both the native host and the browser AudioWorklet host
start every voice from it.

- `compile(json)` / `compile_value(&Value)` → `CompiledInstrument`, or a
  `DefinitionError { kind, path, message }` such as
  `$.voice.chain[0].cutoff: unknown identifier 'tone' (allowed here: v, key, ...)`.
- Every start takes a `note_dsp::Route { destination, bus }`: the routing destination
  and the host's bus id for the instrument (its mixer bus; it also keys the instrument
  scope tine and string voices share). Nothing about a voice depends on which built-in
  it is; what the hand-written engine keyed on identity is explicit data:
  `voice.parameter_start` (`"admission"` for Waves, Ice and the Organ: Web Audio
  parameters initialized when the voice is admitted), the sweep's Q (the lowpass's),
  and the bus.
- Each definition compiles onto a **renderer family** (`family()`), chosen by its source
  types. Modal: `profile(rate, &VoiceParams, &ControlValues)` evaluates the compiled
  expressions at note start without allocating and returns the same `InstrumentProfile`
  the hand-written code builds; `start` passes it to `InstrumentEngine::start_profile`
  (`ModalVoice`). Sampled: `sampled_profile(...)` returns the same
  `note_dsp::piano::SampledProfile` the hand-written Piano/Felt build (its `plan` names
  the recordings a host loads from the `sample_set()`); `start` and `start_pending` pass
  it to `InstrumentEngine::start_sampled` (cached, or pending until
  `attach_piano_sources`). Tonewheel: `organ_profile(rate, &VoiceParams, &ControlValues,
  first_key)` returns the `InstrumentProfile` with `organ::VoiceProfile` the hand-written
  Organ builds; `prepare_organ(engine, destinations, bus)` prepares the bank with the click's
  `noise_burst()` and the cabinets from `cabinet_profile()`; `start_keyed(engine, id,
  params, &controls, KeyContext { first_key, destination })` starts it through
  `InstrumentEngine::start_organ_profile` (`start` is a lone key on the dry output). The
  host's destination key ledger (`organ_keys::Keys`) answers `first_key`.
  Tine: `tine_profile(...)` returns the
  `note_dsp::rhodes::TineProfile` the hand-written Rhodes builds; string:
  `string_profiles(...)` returns Ice's `InstrumentProfile` and `ice::StringProfile`; `start`
  passes them to `start_tine` / `start_strings`. `prepare(engine, uniforms)` prepares what the
  family needs (tables; the tine or string bank with the definition's noise burst, whose host
  uniforms number `noise_frames(rate)`).
- Standard controls: `heard_release`, `release_setting` (inverse), `release_time(ms)`,
  `release_from_display(seconds)`, `heard_attack`, `shown_controls`, `min_attack_ms`.
- Macros (at most eight; the player controls `pad_x`, `pad_y`, `k1`-`k3`, `glide` carry `poles` and
  `readout` metadata) and variations: `set_macro`, `apply_variation` (resets to
  defaults, then applies), `macro_value`.
- `bus_profile()` gives the instrument bus as `note_dsp::instrument::BusProfile`.
- Organ live settings: `chorus_setting(name)` / `rotary_speed(name)` map the app's
  `organChorus` / `rotary` names to the values `OrganChorus` / `OrganSpeed` send; the
  compiled cabinet profile holds what each setting means.

Bundled definitions: [`glass`](definitions/glass.json), [`waves`](definitions/waves.json),
[`wurlitzer`](definitions/wurlitzer.json), [`vibraphone`](definitions/vibraphone.json)
(modal), [`piano`](definitions/piano.json) and [`lofi`](definitions/lofi.json) (Felt;
sampled), [`organ`](definitions/organ.json) (tonewheel), [`rhodes`](definitions/rhodes.json)
(tine) and [`ice`](definitions/ice.json) (string).

## Earlier signature instruments

The four definitions in [`signature/`](signature/) no longer install; their ids open on stock instruments. Their attitude and environment remain available as sound characters.

## Custom definitions and live swap (desktop)

A host holds the nine built-ins plus custom definitions, of which up to `live::SLOTS` hold a plan slot at once (the app parks unused ones, so the [library](../../docs/rust/LIBRARY.md) is not capped):

- [`InstrumentSet`](src/set.rs) (ordinary thread): `stage(id, json)` validates and
  compiles a definition and picks its slot and next generation without changing the set
  (`Staged`: `custom()`, `put()`, `plan(rate, uniforms)`); `commit(staged)` installs it
  (`Put { slot, generation, replaced, cost }`; `Stale` if the set changed since);
  `put(id, json)` is both. `removal(id)` looks a removal up, `remove(id)` makes it;
  `get(id)` (a built-in's bundled JSON or a custom one), `custom(id)`, `entries()`, and
  `plan(id, rate, uniforms)`, the boxed [`Plan`](src/live.rs) for the audio thread. A
  host that publishes stages, publishes the plan, then commits, so a failed publication
  changes nothing. Refused with a `SetError`: built-in ids (`Builtin`), ids outside the
  format's id rule (`InvalidId`), a definition whose own `id` differs (`IdMismatch`),
  invalid definitions (`Definition`, with the JSON path), tonewheel definitions
  (`Unsupported`: the Organ bank and cabinets are per engine), a full set. A
  replacement keeps its slot and gets a new generation.
- [`live::Plans`](src/live.rs) (audio thread, fixed capacity, no allocation):
  `install(engine, plan, out)` binds a plan to a free custom bus
  (`note_dsp::instrument::COUNT..BUSES`, 8 of them) and reports `Outcome::Bound { bus,
  profile }`, or `Pending` while every custom bus is still sounding or draining;
  `remove(slot, out)` reports `Removed` for every removed plan, bound or waiting;
  `poll(engine, out)` once per block frees buses whose notes have ended and that have
  been quiet for `BUS_QUIET_SECONDS` (0.1 s; reported `Freed { bus }`, so the host stops
  running that mixer bus) and binds waiting plans; `start(engine, id, slot, generation,
  params, controls, pending, destination)` starts a note from the slot's current plan
  with the note's own control values (another generation is refused, `NotPrepared`). A
  plan holds the compiled definition and the bus burst, not control values: knobs,
  macros and variations apply per note without republishing. Every replaced plan and
  drained bus burst leaves through `out` as `Outcome::Retire` for the host to drop off
  the audio thread.
- [`voice_params(compiled, base, overrides)`](src/sound.rs): the one rule for the
  standard sound controls (an explicit override, else the definition's sound defaults,
  else the host's sound), used by the native audition and `render_phrase`.
- Each plan gets a bus of its own: `InstrumentEngine::rebind_bus` clears the bus's
  instrument scope and binds the plan's noise burst (`PreparedBurst`, prepared with the
  plan), and the host's mixer bus starts over (`Mixer::configure_bus`). So a replaced
  definition's sounding notes finish on the old bus with their burst, scope and bus
  processing, and new notes play exactly as on a fresh engine. Two tine or two string
  definitions with different bursts or scopes play side by side.
- The shared renderer carries plans in its command queue (`CommandPort::install_plan`,
  `remove_plan`, `Ack::Plan`, `Control::StartCustom` with the note's `ControlValues`,
  `Port::collect_retired_plans`); `note-audio-control::Voice::prepare_custom` builds a
  custom note's controller (a tine definition releases over its compiled release); the
  native host's `put_instrument`, `remove_instrument`, `custom_status`, `plan_outcome`,
  `wait_bound` and `audition` use them, over an `Instruments` set owned above the
  device session. The browser host publishes no plans and its voice wire refuses custom
  starts.

## render_phrase and compare_to_reference (`rust/instrument-lab`)

`note-instrument-lab` renders a definition playing a phrase offline and silently through
the app's engine path (the shared renderer with desktop headroom and the shared voice
controllers) and analyzes it. Library: `render_phrase(&Definition, &Phrase, &Options) ->
PhraseRender { audio, report }`, `compare_to_reference(&Definition, &Phrase, &Audio,
&Options) -> Comparison` (`to_json()`, `differences()`), `analyze(&Audio, &[Note])`,
`list_blocks()`, `wav::{read, decode, write_f32}`. A built-in id plays its built-in voice
on its bus; JSON plays as a custom plan (bit-identical to the built-in it copies). Voices
are owned by the shared `note_audio_control::session::Session` and run through its
effect loop (`Session::run`), as in the native host. `Options::samples` defaults to this
source tree's recordings (a compile-time path); a shipped host passes its own.

Phrase (JSON; times in seconds, `key` a MIDI note, `velocity` 0..1):

```json
{
  "rate": 48000,
  "tail": 2.0,
  "notes": [{ "key": 60, "velocity": 0.8, "start": 0.0, "duration": 0.5 }],
  "pedal": [{ "down": 0.4, "up": 2.0 }],
  "controls": { "attack": 0.004, "release": 0.4, "brightness": 1.0, "reverb": 0.0,
                "variation": "jazz", "macros": { "bark": 0.7 } }
}
```

Only `notes` is required. A key up under the pedal releases when it lifts. Sound
controls default to the definition's sound defaults, `reverb` to 0 (the dry instrument).

Report (`analysis`): `loudness` (`integrated_lufs`, BS.1770-4 gated; `sample_peak_dbfs`;
`true_peak_dbtp`, 4x oversampled), `rms_db` and `centroid_hz` every 50 ms, and per note
`fundamental` (Hz, cents), `onset` (`delay_ms` to -20 dB, `attack_ms` 10-90 %,
`peak_ms`, `peak_dbfs`), `decay` (`drop_20db_ms`, `drop_40db_ms`, `drop_60db_ms` from
the peak, `t60_ms` by the T20 fit) and the strongest `partials` (`hz`, `ratio` to the
nominal fundamental, `level_dbfs`, `relative_db`); plus the definition's cost (units,
budget, ns per voice-sample). A note's segment runs to the next later onset. WAV input:
16/24-bit PCM or 32-bit float, mono or stereo; other formats are refused by name.

```sh
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$TMPDIR/note-rust/instrument-format"
cd rust/instrument-lab
# One note of the bundled Rhodes (C4, velocity 0.8, held 1 s); report to stdout.
cargo run --release --bin render-phrase -- --definition rhodes --note 60:0.8:1.0
# A JSON definition playing a phrase, to a WAV and a report.
cargo run --release --bin render-phrase -- --definition my-ep.json \
  --phrase phrases/arpeggio.json --wav "$TMPDIR/my-ep.wav" --report "$TMPDIR/my-ep.json"
# Compare a clip (playing the same phrase) with a render at the clip's rate.
cargo run --release --bin render-phrase -- --definition my-ep.json \
  --phrase phrases/arpeggio.json --reference clip.wav --report "$TMPDIR/compare.json"
# The block catalog and JSON Schema.
cargo run --release --bin render-phrase -- --blocks
```

## Code layout

`src/compile/mod.rs` holds what every instrument shares (metadata, standard controls,
macros, values, variations, the bus, expression evaluation, probes, the cost budget and
the family dispatch); each renderer family is one module: `src/compile/modal.rs`,
`src/compile/sampled.rs`, `src/compile/tonewheel.rs`, `src/compile/tine.rs`,
`src/compile/strings.rs`; blocks the tine and string families share are in
`src/compile/blocks.rs`. A new family adds its module, a `VoicePlan`/`Family` variant,
a line in `family_of` and its arms in the dispatching `match`es. Tests follow the same
split: `tests/parity_<family>.rs`, `tests/format_<family>.rs`, shared helpers in
`tests/common/` (null measure, notes, the schema evaluator).

## Voice options (modal, string and tonewheel families)

- `voice.parameter_start`: `"first_pull"` (default) or `"admission"`. When the host gives
  no initialization time, the voice's oscillator and tremolo parameters start at its
  admission rather than at its first rendered quantum. Sampled and fm voices accept only
  the default.
- A lowpass `sweep` retunes with the lowpass's own `q`. Sweep endpoints (and the
  `cutoff` a sweep reads) are 10 Hz..24 kHz at every sample rate: the voice lowpass
  computes its coefficients from the declared frequency, and Waves and Ice sweep past
  Nyquist at rates below 32 and 14 kHz.
- `ends: "max_length"` needs the first mode to have the lowest ratio (the voice reports
  source end from it).

## Voice blocks and rules (modal family)

- `sources`: modal banks (at most 11 modes in all), per-mode `ratio`, `level`, `attack`,
  `decay` (omit to sustain), `detune`, `waveform`; `drop_above` (`at_limit` keep/drop) and
  `if_empty` (silent/reject).
- `chain`, in signal order: one `lowpass` (`cutoff`, `q`, optional exponential `sweep`),
  an optional `tremolo` (`rate` Hz, `base`, `depth`: gain = base + depth·sin), an optional
  `pan`.
- `envelope` (`level`; attack and release come from `controls`) and `ends`: `release`, or
  `max_length` (the sources also stop 9 s after onset and the voice reports source end
  for the host to clean, as the struck instruments do).

## Voice blocks and rules (sampled family)

- `sources`: one `samples` source: `set` (the legacy external bank layout
  `salamander-grand`), `roots` (`lowest`, `highest`, `step`: a key plays the nearest root,
  ties up, clamped to the range), `layers` (`velocities` evenly spaced on a 1..`out_of`
  scale, `crossfade` `neighbors` or `none`) and `offset` (seconds skipped into each
  recording). Every zone must exist in the set. A zone plays at 2^((key − root)/12).
- `chain`, in signal order: an optional stereo `lowpass` (`cutoff` 0..sr/2, `q`; no
  sweep), then an optional `low_shelf` (`frequency`, `q`, `gain_db`).
- `envelope` (`level`) and `ends: "samples"` (required): the voice ends when its
  recordings end and reports source end for the host to clean.

## Voice blocks and rules (tonewheel family)

- `sources`, in this order: one `drawbars` (`waveform`, `limit`, 1–9 `bars` of `ratio` and
  `level`; sustained), an optional `percussion` (`when` `always`/`first_key`, `enabled`,
  `waveform`, `ratio`, `limit`, `level`, `decay`, `stop` seconds after onset) and an
  optional `noise` key click (seeded, a `highpass` filter, an optional `enabled`; played at
  the note's k-rate detune). `limit` is `{ hz, rule }`: `fold_back` halves the ratio while
  hz·ratio is above the limit, `clamp` plays at the limit.
- `chain`: one `lowpass` (0..sr/2, no sweep). `envelope` (`level`), `ends: "release"` (the
  host delivers the cleanup). `voice.velocity.response: "ignored"` refuses any expression
  that reads `v` (any family).
- `bus`: `scanner_chorus` then `rotary_cabinet` first (both or neither), one composite
  cabinet per Organ destination: plain numbers plus the named `settings` (off, warm, wide)
  and `speeds` (slow, fast, still) the runtime commands select. Registrations are
  `variations` over hidden `values`.

## Voice blocks and rules (tine family: Rhodes)

- `sources`, exactly: `fm` (carrier `ratio`, `level`; `modulator.ratio` and `index`
  `{ from, to, end }`, `end` one term or two added to the onset), `oscillator` (tone),
  `oscillator` (bell) (`waveform: "sine_table"`, `ratio`, `level`), `noise` (hammer:
  `random: "host"`, a `bandpass` filter).
- `chain`, exactly: `shaper` (`curve: "rhodes"`, `oversample: 2`, `drive`), `highpass`,
  `gain`, `low_shelf`, `high_shelf`, `lowpass` (no sweep), `delay` (`time`, `mix`), `pan`.
- `envelope` `{ "curve": "exponential", "level" }`; `ends: "release"`.

## Voice blocks and rules (string family: Ice)

- `sources`, exactly: three `string` pairs (`ratio`, `detune`, `level`, `saw`), `oscillator`
  (body: table `waveform`, `ratio`, `detune`, constant `level`), `oscillator` (partial, same
  fields, `level` may move), `noise` (thump: `random: { "seed": n }`, a `lowpass` filter).
- `chain`, exactly: `lowpass` (optional `sweep`), `amp` (`from`, `stages`), `shaper`
  (`curve: "tape"`), `gain`, `high_shelf`, `highpass`.
- `envelope` (linear `level`); `ends: "release"`.

## The noise source (all three families)

One block, `noise`, for the Organ's key click, Rhodes's hammer and Ice's thump:
`{ "type": "noise", "enabled"?, "burst": { "seconds", "round"?, "fade", "random" },
"filter": { "type", "cutoff" | "frequency", "q"? }, "level" }`. The burst is prepared once per
engine (`note_dsp::blocks::NoiseBurst`): `seconds` long, rounded to samples by `round`
(`floor`, default, or `ceil`), white noise from host uniforms (`random: "host"`, mapped to
`2u − 1`) or a 32-bit generator (`random: { "seed": n }`), times its `fade`: `{ "power": p }`
is `(1 − i/n)^p`, `{ "decay": s }` is `exp(−i / (sr · s))`. Then one biquad and the `level`
gain. Each family fixes the filter kind (tonewheel `highpass`, tine `bandpass`, string
`lowpass`) and where the noise comes from (tine host, the others seeded); only tonewheel
voices read `enabled` (sounds when above 0).

## Shared by the tine and string families

- **Instrument scope** `instrument.modulators`: at most two named modulators, each the sum of
  one or two sine LFOs (`rate` Hz, `depth`), run once per instrument on an engine and shared by
  its voices. A parameter follows one as `{ "base": ..., "mod": "<name>" }`: the tine delay
  `time` and pan `position`, the string sources' `detune` (all tone sources the same, or none).
- **Stage levels** `{ "from", "stages": [{ "to", "end", "over"? }] }`: exponential stages in
  seconds after onset; `over` (default the stage's length) is the span the curve is normalized
  over.

## Expressions

Numbers or strings such as `"clamp(hz * (12 + 18 * v) * b, 500, 16000)"`. Operators
`+ - * /` (and `× ÷ −`), parentheses, unary minus; `min max clamp lerp pow exp log f32`.
Inputs: `v key hz pitch_t b sr attack release key_hash rand rand2 rand3` (`rand*`: three per-note uniforms in [0, 1) from the onset frame and key, see the format document's "Per-note variation"), macro names and value names;
`heard` only in `controls.release.inverse`, `cutoff` only in a lowpass `sweep`.
Parsed once to a postfix program (at most 128 operations, nesting 24, stack 32);
unknown names, wrong arity and non-finite constants fail at parse time. The compiler
then evaluates the whole voice at probe inputs (velocity, key, brightness, sample
rates 44.1–192 kHz, attack, release, every macro's range, every variation) and rejects
any NaN, infinity or out-of-range parameter, naming its JSON path. At note start a
non-finite value refuses the note and out-of-range values are clamped.

## Cost budget

The units are measured render time: one unit is 6.25 ns per voice-sample (release build,
48 kHz, the measuring Mac), so the 48-unit budget is 300 ns. Block costs are kept in
hundredths and a voice costs their sum rounded up; a voice over 48 is refused
(`compile_with_budget` takes another limit).

| block | units | block | units |
| --- | --- | --- | --- |
| voice + linear envelope | 1.51 | sample layer | 1.19 |
| direct sine oscillator | 1.53 | stereo filter (sampled) | 0.01 |
| table oscillator (any table) | 3.03 | noise read (while it plays) | 0.41 |
| table voice (once, modal/tonewheel) | 1.47 | stage level | 0.45 |
| mode decay (per decaying mode) | 0.79 | 2x shaper | 6.97 |
| biquad / lowpass | 0.29 | modulated detune (per oscillator) | 0.71 |
| lowpass sweep | 3.05 | moving pan (on top of pan) | 0.03 |
| tremolo | 0.46 | tine graph (FM index, delay, exp. envelope) | 5.10 |
| pan | 0.00 | string graph | 0.00 |

Gain blocks and end rules are free; instrument-scope LFOs and the Organ cabinet run once
per instrument or destination, outside the voice budget. Costs: Glass 12, Waves 19,
Wurlitzer 12, Vibraphone 10, Grand piano 4, Felt 4, Organ 36, Rhodes 29, Ice 44. The
heaviest modal voice (eleven decaying table modes, sweep, tremolo, pan) costs 49 and is
refused; it measures about 310 ns.

Re-measure after changing a renderer:

```sh
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$TMPDIR/note-rust/instrument-format"
cargo run --release --example cost_measure    # about a minute; --modes for the modal fit
```

It times each block by differential renders of definitions that differ in that block
(the biquad and shaper as note-dsp primitives), the nine instruments over an onset and a
sustain window, and prints each derived unit next to the constant in use. See the design
doc's cost calibration section for the method and the measured table.

## Tests

The hand-written instruments in `note-dsp` are behind its non-default `reference`
feature; this crate's dev-dependency enables it for the parity tests.

```sh
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$TMPDIR/note-rust/instrument-format"  # any off-volume dir
cargo test -- --nocapture        # prints parity numbers
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

- `tests/parity_modal.rs`: bit-identical profiles over 247,824 inputs (four instruments,
  six sample rates) and a 48 kHz phrase set rendered on both paths, including struck notes
  held past 9 s with the test acting as the host for source end; null depth per case,
  worst reported, plus negative controls.
- `tests/parity_sampled.rs`: bit-identical `SampledProfile`s over 466,202 inputs and a
  48 kHz phrase set on generated stereo notes (decoded by
  `note-audio-assets`, a dev-dependency), the test acting as the host (loading, pending
  attach, pedal, bend, cleaning when the samples end); negative controls.
- `tests/parity_tonewheel.rs`: bit-identical Organ profiles and voice data over 370,080
  inputs (every registration, percussion on and off, six sample rates), the cabinet, click
  and settings mapping, and 214 phrases at 48 kHz on both paths with the test acting as
  the host (key ledger, cleanup, live rotary and chorus changes); negative controls.
- `tests/parity_tine.rs`, `tests/parity_strings.rs`: bit-identical Rhodes and Ice profiles
  over 69,438 inputs each and a 48 kHz phrase set rendered on both paths with the test acting
  as the host (`tests/common/host.rs`), including overlapping voices that share the instrument
  scope; negative controls; bus and catalog release rules.
- `tests/format_sampled.rs`, `tests/format_tonewheel.rs`: family validation errors and
  paths, schema, costs.
- `tests/format_tine.rs`, `tests/format_strings.rs`: tine, string and instrument-scope
  validation errors and paths, schema, costs, shared scopes and bursts on an engine.
- `tests/validation.rs`: rejected (modal) documents and their error paths.
- `tests/controls.rs`: release mapping against the catalog and its inverse; macros and
  variations; schema/compiler enum agreement.
- `tests/schema.rs`: the schema accepts the bundled modal definitions and rejects
  structural mistakes (draft 2020-12 subset evaluator in `tests/common/schema.rs`;
  `pattern` not evaluated).
- `tests/parity_rates.rs`: every built-in's compiled profile against the hand-written
  one at 12 sample rates from 8 to 384 kHz (3,672,000 profiles).
- `tests/golden_live.rs`: the pinned golden scenarios of `rust/dsp/tests/*_golden.rs`
  (shared modules in `rust/dsp/tests/golden/`) prepared and started from `Builtins`
  produce every pinned hash.
- `tests/live_swap.rs`: modal, tine and string definitions replaced mid-phrase (with
  another burst, scope and bus): old notes bit-identical to an unswapped render, new
  notes bit-identical to a fresh engine; a JSON copy of Rhodes on a custom bus equals
  the built-in; waiting, refused and removed plans; the set's refusals.
- `tests/no_alloc_live.rs`: 300 swaps under sounding notes allocate and free nothing.
- `tests/no_alloc.rs`, `tests/no_alloc_tonewheel.rs`, `tests/no_alloc_tine_strings.rs`:
  profile evaluation and voice start (modal, sampled cached and pending, tonewheel keyed
  into cabinets, tine, string) do not allocate.
