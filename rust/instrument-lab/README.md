# note-instrument-lab

Offline, silent renders and analysis for NOTE's instrument tools. Nothing here
opens a device or plays a sound.

- `render_phrase` / `compare_to_reference`: a definition (built-in id or JSON)
  plays a phrase through the app's engine path; the analysis reports loudness,
  RMS and centroid over time, and per note onset, decay and partials.
- `render_song`: the two-track system offline: an instrument phrase (on a
  track or the preview destination), audio tracks' takes entering their
  input buses through their sound (attitude and environment, built from
  character ids by `track_sound`, as `Host::set_track_sound` does), and a
  song environment. `voice::sung_line` is a deterministic synthetic singer
  for those tracks (glottal source, gliding formants, vibrato, "s"/"sh"
  bursts, soft to belted phrases, every vowel and sibilant span labelled).
- `capture::analyze`: measures a recording so it can be copied into a playable
  instrument and a character chain (below).
- `audio_file::read`: WAV (8/16/24/32-bit PCM, 32/64-bit float, plain or
  extensible, mono, stereo or multichannel downmixed by speaker position),
  AIFF and uncompressed AIFF-C (`NONE`/`twos`, `sowt`, `fl32`, `fl64`), and
  FLAC. Other formats are refused by name.

## Command line

Use a stock id such as `note-piano` for a synthesized instrument. With no
external bank, the `render-phrase` CLI opens legacy piano ids on the same
synthesized piano as the app. To compare the retired sampled definitions,
supply a bank with a `manifest.json` and the FLACs it lists.
Pass `--samples <dir>` or set `NOTE_PIANO_ASSETS`. Piano and signature demo
sets include their historical sampled A/B comparisons only with a supplied bank.
Instruments made from a musician's own recordings still load their samples
from the instrument folder.

```text
render-phrase --definition <id|definition.json> (--phrase <phrase.json> | --note <key>[:<velocity>[:<seconds>]])
              [--wav <out.wav>] [--report <out.json>] [--reference <clip.wav>] [--samples <dir>]
render-phrase --blocks
render-phrase capture <recording> --out <dir>
render-phrase fit <recording> --out <library dir> [--id <id>] [--name <name>]
              [--room auto|baked|dry] [--reverb fdn|impulse] [--rounds <n>]
              [--character-only] [--samples <dir>]
render-phrase demo --out <dir> [--samples <dir>]
```

`demo` renders every shipped character on a phrase that suits it (piano,
Rhodes, or the synthetic singer on audio track 1), the voice-and-piano recipe
and dry references, each matched to -16 LUFS (less where a peak would pass
-1 dBTP), as 24-bit WAVs with `index.md` and `index.json` (words, descriptions,
loudness before normalization, true peak, crest, loudness range, RT60, bus
cost). About a minute and 95 MB; nothing is played.

`capture` reads WAV, AIFF and FLAC directly. With `ffmpeg` on the PATH it also
reads anything ffmpeg does (m4a voice memos, mp3, ...): it converts to a
temporary 32-bit float WAV in the temporary directory and deletes it after
reading. It writes:

- `capture.json`: the report (schema below), with each sample's file name.
- `summary.txt`: the same in plain words, in the three fields.
- `samples/<key>-<n>.wav`: each clean single note, cut from the original
  recording at its own rate with its fades (mono for a mono source).
- `room-ir.wav`: the estimated room response, for the chain's
  `reverb: impulse` (stereo, decorrelated, for a stereo source): the
  reverberation alone, scaled against a unit direct sound it leaves out.
  The dry path is the direct sound; mix the room under it at the
  equal-power mix for the report's direct-to-reverb ratio, and moving the
  mix never doubles the direct.

`fit` analyzes and fits (below) and writes the desktop library layout
`<dir>/<id>/` (the id defaults to the file's name): `definition.json`,
`samples/<key>-<n>.wav`, `attitude.json`, `environment.json`, `capture.json`
(the analysis and the fit report), `room-ir.wav` for `--reverb impulse` and
`summary.txt`. `--character-only` fits the two characters alone (a strum or
a mix).

## Capture report

Analysis runs on a 48 kHz copy (windowed-sinc resampling), so results do not
depend on the file's rate; at most the first 180 s are analyzed. Every value is
a pure function of the samples. Every field has a `confidence` (0-1) and a
`could_not_measure` list of `{what, why}`; `guidance` says how to capture
better.

- `source`: rate, stereo, seconds, peak, clipped samples.
- `instrument` (what it is): `kind` (single_notes, monophonic_voice, chords,
  strum, mixed, none), `description`, `vibrato` (rate, depth), and `notes`:
  onset, attack, velocity (0-1, 36 dB below the loudest note is 0.1),
  `polyphony` (single, monophonic_voice, chord, strum, unclear), `pitch` (Hz,
  key, cents, confidence, spread), every pitch found, `timbre` (partials
  relative to the strongest, inharmonicity B, attack and settled centroid,
  decay rate and T60) and `sample` (start, end, fades, root key and cents,
  where it ends, how far it decayed, bleed from the previous note, loop points
  or why not) or `why_no_sample`.
- `attitude` (how it is treated): `words`, `description`, axes `clean_worn`
  and `gentle_pushed`; `tone` (1/6-octave long-term spectrum, tilt in dB per
  octave of power density, -3/-12 dB band edges, whether the hiss shares the
  top edge, resonances and head bump); `dynamics` (peak, RMS, crest, LUFS,
  loudness range, compression verdict (detected, possible, none, unknown)
  with threshold at the output, ratio, release when it can be told);
  `saturation` (verdict detected, possible, none or unknown, odd/even/mixed,
  THD of the generated harmonics, the tone's own `harmonics_db`, even-odd
  balance, equivalent tanh drive, per-harmonic slopes); `wow_flutter`
  (rate, depth, confidence, or limits); `noise_floor` (level, 1/3-octave bands,
  hiss level, tilt and colour, mains hum and harmonics, crackle rate);
  `stereo` (correlation, width, balance, per-band correlation).
- `environment` (where it lives): `words`, `description`, axes `close_far` and
  `small_vast`, `distance`, RT60 (500 Hz-1 kHz), EDT, predelay, direct-to-reverb
  ratio, per octave band 125 Hz-8 kHz (RT60, T20, T30, EDT, fit, decays,
  `release` or `note_decay` (an upper bound), DRR), tail correlation and the
  impulse-response specification.

The axes, words and descriptions follow stated rules (see `src/capture/vibe.rs`);
the raw measurements stay underneath them. Each reading moves an axis by its
strength times its confidence, so a weak reading moves it little.

### What it can tell, and what it can't

Every verdict needs evidence, and every confidence comes from it (seconds
of sound, numbers of notes, standard errors, fit residuals, agreement across
notes), never a constant. What it cannot tell it reports as unknown, with
the reason in `could_not_measure`.

It can tell:

- **One note with vibrato**, even ±100 cents: the YIN contour is cleaned of
  octave slips against its running median, its centre is the constant of a
  sinusoid-plus-line fit, and a smooth periodic contour wider than 8 cents
  is resampled along itself before its spectrum is read, so the harmonics
  stand still and the multi-pitch search sees one series (no "strum",
  "chord" or "unclear"); the pitch is the vibrato's centre within a cent.
- **Vibrato from tape wow and flutter, by physics, not depth.** A vibrato
  is each note's own and restarts with it; a tape's wobble is one process
  in absolute time through every note and gap. A note's strong 3.5-9 Hz
  swing is taken as tape flutter only when every partial moves alike, the
  notes' own rates agree within their errors, their own sinusoids lie on
  one sinusoid in absolute time (a chi-square test with model slack), their
  phasors add up, and that agreement outweighs a smooth prior that a
  transport does not wobble tens of cents. Wow and flutter fits are kept
  only when the notes' own fits agree with the joint one and at least one
  note shows them on its own, and they must stand above a removed
  vibrato's model error. The verdict does not change with the sample rate.
  A chord's or strum's strongest isolated partials feed the pitch track,
  so a strummed take still shows its tape's wow.
- **Compression** when two or more decays steepen at one level (within
  5 dB) and outnumber the straight decays through that level; one knee or
  scattered knees are only `possible`.
- **Saturation** when harmonics grow as the k-th power of the fundamental
  in at least half the notes that decay far enough to test; `thd_db`
  counts only those generated harmonics (the instrument's own harmonic
  content is `harmonics_db`).
- **The room's decay** per band from stopped notes; the direct-to-reverb
  ratio, the predelay and the distance only from a measured decay.

It can't tell, and says so:

- whether a single held note's 3.5-9 Hz swing is vibrato or flutter (taken
  as vibrato at half confidence);
- whether a dark or band-limited top is the instrument's or the chain's,
  unless the hiss shares the edge (the edge is reported, and the fit leaves
  it in the samples);
- a low cut within an octave of the lowest note, or one the spectrum
  itself does not show under its midrange (a dark source's tilt
  extrapolated down);
- saturation without a note that decays 8 dB or more while held
  (`unknown`, never `none`);
- whether a take is compressed with fewer than two free decays (`unknown`);
- the room, its direct-to-reverb ratio or its distance without a stopped
  note (`unknown`, never "close");
- resonances at the notes' partials (every measured partial and the first
  eight harmonics of every pitch are excluded).

## Piano study (`piano-study`)

Measures an external reference grand and scores synthesized notes against it.
Pass its directory with `--samples <dir>` or set `NOTE_PIANO_ASSETS`. The
original study used every third key A0–C8 at velocity layers 3, 7, 11 and 15.
Normal stock renders use the fitted tables in the repository.

```text
piano-study analyze --out <dir> [--samples <dir>] [--keys 21,60] [--layers 3,15]
piano-study score --definition <id|definition.json> --out <dir> [--label <text>] [--wav] [--keys ...] [--layers ...]
piano-study score-wavs --dir <renders> --out <dir> [--label <text>]
piano-study compare --render <render.wav> --reference <recording> --key <midi> [--json <out.json>]
```

- `analyze` writes `analysis.json`, `takes.csv`, `partials.csv` and
  `tables.md`: per take the stiff-string series (f0, B, up to 100
  partials), each of the first 40 partials' envelope (initial level, one
  line, early and late decay, two-stage prompt/aftersound and knee,
  beating), the attack spectrum (third-octave bands, centroid, slope,
  strike-position dips), the knock (the residual once the partials are
  demodulated and subtracted: level, duration, octave bands corrected for
  the subtraction's own loss, arrival lag between the microphones), the
  stereo image and the noise floor.
- `score` renders a definition at each take's key and velocity (layer/16),
  held as long as the recording, and `score-wavs` reads renders made
  elsewhere (`<dir>/<take>.wav`); both write `scores.json`, `scores.csv`
  and `summary.md`. The distances: loudness (a fixed gain and its spread),
  multi-resolution STFT spectral convergence and log magnitude (attack and
  0-6 s), third-octave band envelopes (0-50 ms, 50-500 ms, 0.5-3 s), pitch,
  B, partial frequencies, levels and spectral shape, early and late decay,
  the share of two-stage and beating partials, rise time, the first 100 ms
  envelope, the knock's level, duration and shape, stereo correlation and
  balance. The render is aligned by waveform cross-correlation and level
  matched on its first second.
- Each band distance is also reported above the recording's own noise
  floor (both levels read no lower than the recording's quietest quarter
  second in that band), and the two-stage and beat shares also over the
  partials both have a decay reading for ("paired"): the room hiss and a
  render's clean weak partials no longer count against a synthesized note.
- `data/piano-study/salamander-plain.json` plays each recording back (the
  sanity check: near zero on everything); `modal-baseline.json` (written by
  `modal-baseline.py`) is the modal voice set up as a piano from the
  analysis, the starting point.

## Piano fit (`piano-study fit`, `score-tables`, `listen`)

The synthesized piano's pipeline (`src/piano_fit/`, `docs/piano/M1.md`):
measure (`analyze`), fit whole-keyboard laws, bake the tables the engine's
resonator voice reads (`note_dsp::resonator_piano`, format in
`docs/piano/TABLES.md`), render and score.

```text
piano-study fit --analysis <analysis.json> --out <dir> [--samples <dir>]
piano-study render-tables --tables <tables.json> --out <dir> [--keys ...] [--layers ...]
piano-study score-tables --tables <tables.json> --out <dir> [--label <text>] [--wav] [--keys ...] [--layers ...]
piano-study listen --tables <tables.json> --out <dir> [--seconds 4] [--keys ...] [--layers ...]
piano-study damper --tables <tables.json> --out <dir>
piano-study release --tables <tables.json> [--keys ...]
piano-study release-listen --tables <tables.json> --out <dir>
```

- `fit` holds out every fourth sampled key (Eb1, Eb2 ... Eb7) and excludes
  C8, fits the laws on the rest (B by Rigaud's two asymptotes, stretch by
  a cubic, P-spline surfaces in key and log2 partial number for levels,
  velocity slopes, early and late decay, two-stage and beat shares and
  their parameters, the body ring in key and band; smoothing chosen by
  leave-one-key-out cross-validation on the fitted keys), and writes
  `laws.json`, `fit.md` (residuals: fitted, cross-validated, held out) and
  `tables.json`. Fitted keys keep their own measurements; every other key
  is the law plus its fitted neighbours' residuals at a weight chosen on
  the fitted keys. Each partial's modes are calibrated by analysis by
  synthesis: their summed envelope is read by the same `life` the
  recordings are read by until the early and late decay and beat depth
  come back.
- `render-tables` writes `<dir>/<take>.wav` (what `score-wavs` reads);
  `score-tables` renders and scores in one go and adds `scorecard.md`
  (held-out against fitted keys, per register) and `partials.csv`
  (recording and render readings side by side, partials 1-12).
- `listen` writes the blind A/B/X set for `tools/piano-listen/index.html`:
  per take (held-out keys by default) the recording and the render from 20
  ms before the onset, level-matched over the first second, as WAVs, and
  `manifest.js`.

## Tests

`cargo test` runs the known-answer suites in `tests/capture_*.rs` against
synthetic signals (`tests/support`) at 44.1, 48 and 96 kHz, mono and stereo,
including independently generated piano tones. The sample-loader tests use
Node to generate a deterministic FLAC bank in the build cache. Historical
comparisons of the retired sampled piano are opt-in with `NOTE_PIANO_ASSETS=/path/to/reference-bank cargo test --test piano -- --ignored`.
`tests/capture_independent.rs` uses signals the analyser's and the chain's
code did not make: an additive singer at ±10/30/60 cents and 44.1/48/96 kHz
(vibrato, no wow, flutter or compressor), a dry dark pluck through the
test's own low-pass (no tape, saturation or compressor), independent piano
notes through the test's own delay-line tape and playback filter (the wow,
hiss and edge come back), and plucks in the test's own feedback delay
network (its RT60 comes back). The fit's known answers in
`tests/capture_fit.rs` are labelled self-inversion where the reference is
rendered with the blocks the fitter writes. The
character suites (`characters.rs`, `signature_characters.rs`,
`vocal_characters.rs`, `two_track_pairing.rs`) measure every shipped
character through the renderer.

## Capture fitting

`capture::fit::fit(report, audio, options) -> CaptureResult` turns a capture
report into three things the app plays, and says how well each came back.

```rust
pub struct FitOptions { room: RoomMode /* Auto | Baked | Dry */, reverb: ReverbKind /* Algorithmic | Impulse */,
                        rounds: usize /* 3 */, samples: PathBuf, probe: Option<String>, id: String, name: String,
                        scratch: Option<PathBuf>, analysis: capture::Options }
pub struct CaptureResult { id, analysis: CaptureReport, definition: Option<Value>, instrument: Option<Instrument>,
                           attitude: Value, environment: Value, impulse: Option<(u32, Vec<Vec<f32>>)>, fit: FitReport }
fit::capture_character(audio, options) -> (attitude, environment, FitReport)   // no clean notes needed
fit::fit_character(report, audio, options) -> CaptureResult                    // the same, from a report
fit::library::write_library(result, dir) -> PathBuf                           // <dir>/<id>/...
```

**Instrument** (`fit::instrument`): a `note.instrument/1` sampled definition
with file zones (see the [schema](../instrument/schema/note.instrument-1.schema.json)), one per clean
note:

- root key and cents from the analysis (each zone is tuned to equal
  temperament at playback); a second opinion from the lab's fundamental
  estimate warns when the two disagree by more than 5 cents;
- notes on one key at velocities 0.12 or more apart are velocity layers,
  split at the midpoints on 1..127 and blended between neighbours; notes
  closer than that keep the cleaner take (round robins are not played);
- key ranges split at the midpoints between roots (ties up), an octave past
  the outer roots; keys stretched more than 5 semitones are warned about;
- levels by the analysis's velocity law (40 dB per unit of velocity): the
  envelope is `4 * pow(10, (v - 1) * 2)` and each zone's trim brings its
  captured velocity back to its captured level; the bus head keeps the
  required preset compressor 20 dB under its threshold and the trim
  restores the level;
- release from the measured decay: one RT60 with the room baked in, else a
  0.15 s damper;
- the recording's own noise floor (hiss, hum, crackle) as the definition's
  attitude, so the gaps are not digitally silent;
- the room: `Baked` keeps it in the samples and writes an empty environment
  (the instrument skips the song's room, so it never doubles); `Dry`
  suppresses the late reverberation in each sample (spectral subtraction of
  the late tail predicted from the band RT60s, at most 18 dB; the early
  reflections stay) and writes the fitted environment; `Auto` bakes a
  reverberant or unmeasured room and plays a measured dry take (RT60 under
  0.3 s) into the song's room;
- a take the analysis calls strums or chords gives no instrument.

**Attitude** (`fit::attitude`), in recording order: an input EQ (a low cut
the hiss shares, a head bump when there is no tape), saturation (`tape` for
odd harmonics, `tube` with bias for even or mixed; drive the setting at
which the saturation block itself gives the measured third harmonic to a
sine at the recording's peak (the block restores level, so a drive shows
only as harmonics growing with level, not as a loss); only when the
analysis detected
saturation), tape (wow and flutter as a W&F meter's peak percent; HF loss
the setting whose edge, measured on the tape block itself, is the hiss's
edge read on its power density; hiss), a compressor (threshold at the
output, ratio, release when told apart; only when the analysis detected
one), the noise floor (hum, crackle, hiss without tape) and a playback
low-pass when there is no tape and the hiss shares the music's edge. A tape
needs evidence: wow, flutter, or hiss with an edge under 14 kHz. Wow and
flutter are carried at confidence 0.15 or more, or when two or more notes
carry them in one phase (the analysis's direct test of a tape; a tape
played into a room keeps its phase while the room's interference lowers
the depth's significance), and then the report says the depth is
uncertain. A top edge
only the music shows is the instrument's own darkness: it stays in the
samples and nothing is fitted for it. "possible" and "unknown" verdicts
fit nothing and are reported.
Worn (x) raises hiss, wow and flutter and lowers the HF loss; pushed (y)
drives the saturation and the compressor; at the captured axes each
parameter is exactly the fitted value. The long-term tilt, other
resonances and the stereo width are left out (they belong to the
instrument as much as to its treatment), and the report says so.

**Environment** (`fit::environment`): an FDN reverb (decay from the bands
measured from stopped notes, `kind == "release"`; a note's own decay is an
upper bound that only caps; damping from the high band's ratio; size from
the decay; predelay and the direct-to-reverb ratio blended toward 10 ms and
8 dB by their confidence; width from the tail's correlation), or a
convolution with the analysis's room response (`room-ir.wav`, the
reverberation alone) mixed under the dry path at the equal-power mix for
the targeted direct-to-reverb ratio, so the direct sound is never doubled.
Far (x) moves the mix and predelay, vast (y) the decay and size. An unmeasured room is a stated small, close default.

**The closed loop.** Everything renders through `render_phrase` and is
measured with `capture::analyze`, the analysis that read the recording, so
like is compared with like:

- the environment on a dry "chime" probe (ten sustained modes from 100 Hz to
  7 kHz stopped sharply; it reads RT60 within 3 % from 0.4 to 4 s);
- the attitude on a dry "pluck" probe (straight decays, a clean pitch
  track), level-matched to the recording ahead of its compressor;
- the instrument by replaying the recording's own clean notes on the fitted
  definition (baked notes held to their samples' ends), measured with the
  recorded floor held on.

Each round corrects by bounded, damped steps (70 % of a dB error, a ratio to
the power 0.7) at most `rounds` times and keeps the best round. Only what
reads the same on any material is iterated: hiss, the hiss's own HF edge
(on its power density),
wow, flutter, hum and crackle; the room's decay, damping and predelay; zone
levels. The compressor, the drive and the mix are set from their readings
by their laws, because the analysis reads them differently on different
material (chasing a probe moved them away from known answers). No
randomness: the same input writes the same bytes.

**The fit report** (`FitReport`, in `capture.json` under `fit`): per
quantity the target, the parameter and its value, the value re-measured on
the fitted sound, the error, the tolerance, the confidence and a status
(`reproduced`, `approximate`, `default`, `not_reproduced`); every round's
errors; `could_not` with reasons; warnings for the musician.

**Measurements from the original reference run (before replacing the piano fixture)**

**Known answers, self-inversion** (`tests/capture_fit.rs`, references
rendered through `render_phrase` from a modal string, attitude and room
with every parameter set, `tests/support/known.rs`; the fit inverting its
own chain):

| quantity | known | fitted | tolerance |
| --- | ---: | ---: | --- |
| tape wow (cassette in a room) | 0.30 % | 0.22 % (the room smears it; three notes agree, depth reported uncertain) | 20 %, 35 % when uncertain |
| tape HF loss | 7000 Hz | 6650 Hz | 10 % |
| tape hiss | -64 dBFS | -63.6 dBFS | 3 dB |
| room decay | 1.10 s | 1.19 s | 10 % |
| flutter through the room | 0.10 % | not carried (the notes' own fits disagree) | reported |
| room mix / predelay | 0.30 / 20 ms | 0.30 / 10 ms (blended by confidence) | law asserted |
| drive and compressor through tape and room | 6 dB, -20 dB 3:1 | none, none (not detected) | reported |
| tanh drive, dry (block's measured law) | 6 dB | 5.2 dB | 3 dB |
| compressor after drive, dry | -20 dB, 3:1 | -19.3 dB, 2.4:1 | 3 dB, 35 % |
| room, baked / dry replay RT60 | recording's 1.04 s | 1.10 / 1.00 s | 15 % |
| room's share of the sound, baked / dry | recording's -19.1 dB | -18.1 / -17.0 dB | 1.5 / 4 dB |
| room doubled (baked + environment) | must not happen | -11.9 dB share, RT60 1.21 s | 3 dB more, asserted |
| dry samples' late energy against baked | lower | 7.0 dB lower on average (1.7-12 per note) | 1 dB each, 4 dB mean |
| impulse room RT60 on the probe | recording's 1.04 s | 0.99 s | 12 % |
| impulse room: direct through the mix 0.5 | cos(pi/4) = 0.707 | 0.707 | 0.02 |
| strum: tape wow and rate | 0.35 %, 0.7 Hz | 0.34 %, 0.70 Hz | 30 %, 20 % |
| Salamander: intervals from each root | 200 / -300 / -300 cents | 199.8 / -299.4 / -300.6 | 3 cents |

**Independent answers** (`tests/capture_independent.rs`):

| quantity | known | read | tolerance |
| --- | ---: | ---: | --- |
| singer ±10/30/60 c, 44.1/48/96 kHz: vibrato depth | 10 / 30 / 60 c | 9.97 / 29.9 / 59.8 c | 15 % |
| singer: pitch centre | 0 c | within 0.7 c | 3 c |
| singer: wow, flutter, compressor, tape block | none | none | asserted |
| dry dark pluck: tape, saturation, compressor, playback low-pass | none | none | asserted |
| piano on the test's tape: wow | 0.6 Hz, ±7 c | 0.60 Hz, ±6.75 c | 0.06 Hz, 25 % |
| piano on the test's tape: playback edge (block measured) | 4927 Hz | 4961 Hz | 15 % |
| piano on the test's tape: hiss | -68.8 dBFS | -68.8 dBFS | 2 dB |
| plucks in the test's FDN: RT60 | 1.20 s | 1.26-1.27 s | 10 % |

The analysis's weak spots carry into the fit: predelay and the
direct-to-reverb ratio on tonal music, compression and saturation read
through a room or one after the other (the cassette's compressor and
drive go undetected), flutter in a reverberant take, the FDN's per-band decays
(one decay and a damping shelf), and the pitch of low piano notes (C3 reads
15 cents flat to the capture analysis and about in tune to the lab's
fundamental).
