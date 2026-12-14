# Gain staging

## The desktop's output stage (2026-11-12)

The owner: "the app in general is really quiet? I have to max the audio and my
computer at full volume to really get it loud in my headphones. The loudest
this gets is at like half volume".

**Why it was quiet.** The desktop's only output stage was the website's
soft-clip guard (`Curve::output_guard`: linear to 0.7 = -3.1 dBFS, then a tanh
knee toward 0.89), so the whole mix was cut 4.5 dB ahead of it
(`MIX_HEADROOM_DB`, 3a6dc0d6) to keep the hardest piano chords out of the knee.
Nothing made the level up again: the owner's song of November 7 on the stock
Piano at rest played at -18.1 LUFS, true peak -6.7 dBTP, and the device heard
that times a Level of 0.85.

**What it is now** (`note_dsp::mixer`, `Options::limiter`, the desktop only):

    mix sum -> master strip -> make-up (+1.0 dB) -> true-peak limiter -> pre_master tap
            (recording, export, bounce) -> + click, input monitor -> Level -> device

- The -4.5 dB mix cut is gone; `OUTPUT_MAKEUP_DB` = +1.0 dB after the master
  strip. Everything plays **5.5 dB louder**; every instrument, chain, room,
  strip and the relative balance are untouched (one gain for the whole mix).
- The look-ahead true-peak limiter (`chain/limiter.rs`: 4x polyphase
  windowed-sinc peak estimate, stereo-linked, sliding-minimum hold, box-filter
  ramps, unity below the ceiling) replaces the guard at the end of the master
  path: ceiling -1 dBTP (`OUTPUT_CEILING_DB`), release 0.2 s
  (`OUTPUT_RELEASE_SECONDS`), look-ahead 1 ms (`OUTPUT_LOOKAHEAD_SECONDS`).
- **Why +1.0 dB.** It is the most that leaves the limiter idle on ordinary
  playing: the Nov 7 song on the Piano at rest peaks at -1.2 dBTP (open, at
  -1.1). The orchestrating plan asked for about +8 dB (-14 LUFS on every
  stock instrument); that would have put the Piano at rest on his own song
  under 2.3 dB of limiting (12 % of the time) and the four-track arrangement
  under 7.2 dB (99 %). The stock instruments' own balance spans about 15 LU
  on the same song and about 12 LU on each one's own kind of playing, so no
  single make-up puts all nine between -16 and -13 LUFS without changing
  their balance (not done here).
- **Latency.** The limiter delays the music 63 frames at 48 kHz (1.31 ms:
  48 frames of look-ahead plus its detector's 15); the guard it replaces
  delayed it 192 (4 ms), so the desktop's output path is **2.7 ms shorter**.
  Every place that counts it follows `Mixer::output_latency`: the aligned
  click pad (the click joins after `pre_master` and is held back by the same
  amount, so click and music still meet), `bus_latency`/`monitor_latency`
  (the published `Shared::monitor_latency` that the bounce, recorded-audio
  alignment and audio tracks use), `monitor_latency_frames(rate)`, the pad
  storage and the mixer's tails (the limiter rings out its delay line).
- **Real time.** The limiter's buffers are allocated with the mixer; the
  callback allocates nothing (`mixer_alignment_allocations`, `no_alloc`,
  `audio_input_no_alloc`); the heaviest output callback's stack high-water is
  53,280 bytes (52.0 KiB) of 128 KiB (about 52.9 KiB before).
- **Metering.** The master meter reads after the make-up, before the limiter.
  The renderer publishes the limiter's deepest reduction each block
  (`Shared::output_reduction`); a bounce reports it (`Rendered::reduction_db`).
- **The website** keeps the guard and its levels: its graph renders bit for
  bit as before (the pinned unaligned mixer hashes, the 132 native/WASM/Web
  Audio mixer comparisons, and render-phrase WAVs of all nine stock
  instruments byte-identical against the previous build).

### Before and after (desktop bounce, master 0 dB, 48 kHz)

`native-audio` `bounce::level_tests::the_gain_staging_survey` (ignored; prints
this table): BS.1770 gated integrated loudness over the song, true peak (8x
interpolated) over the song and tail, the limiter's deepest reduction, the
share of the song it held more than 0.5 dB and the longest time from a 1 dB
push back under 0.1 dB. "Nov 7" is the owner's song (2 passes, 32 beats at
90 bpm, every note at 0.7); "own playing" is each instrument's own kind of
part (8 bars at 120 bpm at 0.7). Before = the tree at f9c5fa34 (the guard
idle in every case but the arrangement).

| Case | LUFS before | LUFS after | dBTP before | dBTP after | Max reduction | Held > 0.5 dB | Recovery |
|---|---|---|---|---|---|---|---|
| Piano at rest, Nov 7 | -18.1 | -12.6 | -6.7 | -1.2 | 0.0 | 0 % | - |
| Electric piano at rest, Nov 7 | -26.0 | -20.5 | -15.7 | -10.2 | 0.0 | 0 % | - |
| Organ at rest, Nov 7 | -19.7 | -14.2 | -9.8 | -4.3 | 0.0 | 0 % | - |
| Clav at rest, Nov 7 | -27.4 | -21.9 | -14.8 | -9.3 | 0.0 | 0 % | - |
| Bells at rest, Nov 7 | -33.5 | -28.0 | -22.3 | -16.8 | 0.0 | 0 % | - |
| Waves at rest, Nov 7 | -28.6 | -23.1 | -18.7 | -13.2 | 0.0 | 0 % | - |
| Bass at rest, Nov 7 | -19.8 | -14.3 | -11.1 | -5.6 | 0.0 | 0 % | - |
| Synth at rest, Nov 7 | -22.8 | -17.3 | -16.0 | -10.5 | 0.0 | 0 % | - |
| Strings at rest, Nov 7 | -24.1 | -18.6 | -12.2 | -6.7 | 0.0 | 0 % | - |
| Bass, bass line | -21.3 | -15.8 | -11.0 | -5.5 | 0.0 | 0 % | - |
| Strings, pads | -22.1 | -16.6 | -12.0 | -6.5 | 0.0 | 0 % | - |
| Waves, pads | -25.6 | -20.1 | -15.3 | -9.8 | 0.0 | 0 % | - |
| Organ, pads | -20.3 | -14.8 | -10.4 | -4.9 | 0.0 | 0 % | - |
| Bells, melody | -32.0 | -26.5 | -23.9 | -18.4 | 0.0 | 0 % | - |
| Clav, line | -27.0 | -21.5 | -18.5 | -13.0 | 0.0 | 0 % | - |
| Synth, line | -23.7 | -18.2 | -18.8 | -13.3 | 0.0 | 0 % | - |
| Piano, the gain-staging reference phrase | -22.3 | -16.8 | -9.6 | -4.1 | 0.0 | 0 % | - |
| Basement kit groove | -24.4 | -18.9 | -9.9 | -4.4 | 0.0 | 0 % | - |
| Boom kit groove | -24.5 | -19.0 | -12.0 | -6.5 | 0.0 | 0 % | - |
| Tight kit groove | -24.2 | -18.7 | -9.0 | -3.5 | 0.0 | 0 % | - |
| Dust kit groove | -24.5 | -19.0 | -9.3 | -3.8 | 0.0 | 0 % | - |
| Piano open (pad x 1), Nov 7 | -17.9 | -12.4 | -6.6 | -1.1 | 0.0 | 0 % | - |
| Piano hardest Hammer (k1 1), Nov 7 | -18.0 | -12.5 | -6.8 | -1.3 | 0.0 | 0 % | - |
| Piano Pedal full (k2 1), Nov 7 | -16.6 | -11.1 | -5.2 | -1.0 | 1.4 | 1 % | 0.46 s |
| Piano open, hardest, Pedal full, Nov 7 | -16.4 | -10.9 | -5.0 | -1.0 | 1.6 | 1 % | 0.46 s |
| Piano six-note forte chords (velocity 1) at rest | -18.2 | -12.7 | -5.7 | -1.0 | 0.8 | 1 % | - |
| The same, open, hardest, Pedal full | -18.4 | -12.9 | -5.8 | -1.0 | 0.8 | 1 % | - |
| Electric piano Pedal full (k2 1), Nov 7 | -24.3 | -18.8 | -14.9 | -9.4 | 0.0 | 0 % | - |
| Four tracks + Drums (Piano Nov 7, bass line, string pads, Electric piano chords, Basement groove; all at rest) | -14.2 | -9.6 | -1.9 (guard) | -1.0 | 4.7 | 63 % | 0.51 s |

Every case the limiter leaves alone moved by exactly +5.5 dB, so the kit
against Piano gaps are unchanged (the reference phrase against the kits:
-2.5 / -2.3 / -2.3 / -2.5 LU, before and after). With the limiter at work the
loudness moves less than the gain (the arrangement +4.6 LU). Recovery: the
release is a 0.2 s time constant, so a push recovers within about half a
second (a full Pedal passage's longest, 1 dB to under 0.1 dB, 0.46 s), with
no hold beyond the 1 ms look-ahead. Below the ceiling the stage is the
make-up and a pure delay, bit for bit
(`the_output_limiter_is_make_up_and_a_delay_under_its_ceiling`); over it the
true peak stays at -1 dBTP (`the_output_limiter_holds_the_true_peak_at_its_ceiling`,
`the_stock_piano_plays_at_the_desktop_level`: -1.05 dBTP on the hardest
case). The four-track arrangement takes 4.7 dB, over the 3 to 4 dB the plan
allowed; it is reported here, the make-up not lowered for it.

**Pinned:** `bounce::level_tests::the_stock_piano_plays_at_the_desktop_level`
holds the Nov 7 song on the Piano at rest at -12.6 LUFS +/- 1, at or under
-1 dBTP with the limiter idle, and the hardest Piano case at or under -1 dBTP
with at most 2.5 dB of reduction, recovered within 0.6 s.

### The Level control

The monitor Level (the `volume` setting) is still a linear gain 0..1 and is
saved as before, so a saved value means the same loudness (0.71 is -3 dB, the
old default 0.85 is -1.4 dB). Its control is now even in decibels: the bottom
is off, then -40 dB to 0 dB at the top (`note_core::mixer_controls::
monitor_level_gain`, `src/ui/sound-controls.ts` `levelGain`), half a decibel a
step, the readout in dB ("Off", "-1.4 dB"); typed values are decibels (a "%"
is still read as a percent of the gain). Before, 0.85 sat at 85 % of the
travel and most of the travel was within 3 dB of the top. New desktop
installs start at 0 dB (`src/core/rust-app-settings.ts`); the website keeps
its default. The native window's slider follows the same mapping.

# Gain staging (2026-10-03)

The signal chain is drawn in [AUDIO_SUITE.md](../AUDIO_SUITE.md#signal-chain-and-gain-staging).
This pass changes levels only: no filter, envelope, oscillator, sample, effect,
velocity curve, compressor or reverb setting was touched. Subjective listening
has not been done yet.

## What changed

One trim per instrument, in dB, applied **after** that instrument's bus
compressor (`NoteAudioSuite.trims` in `audio-suite.js`):

- `rhodesHeadroom` (after the Rhodes compressor) is now `.6 × trim(rhodes)`.
- Each suite instrument has its own bus, compressor and fixed trim gain before
  dry/reverb (`audio-engine.js`, those in use built ahead of their first note), so
  loop tracks and live play in different instruments are each levelled on their own.
  (Originally one shared `suiteTrim` followed the selected instrument; one
  instrument alone renders identically either way — the golden render checks it.)
- The channel mixer (2026-10-23) adds a strip per track in front of the instrument
  buses and a master strip before the output guard. Flat, they are a pass-through:
  every golden case is identical except `organ backing` from 4.01 s, where the live
  chord now plays through Track 1's own rotary cabinet instead of the backing's
  (two organ paths, two cabinets; re-saved). The instrument compressors stay
  shared across channels on purpose: compressing the backing and a live chord
  separately (tried first) costs up to 1.1 dB of the −1 dBFS pre-limiter headroom
  (Felt over Invention reached −0.85 dBFS); shared, every backing measures as before.
- trim = `balance[voice] + headroom`. `balance` loudness-matches the voices;
  `headroom` (−4.7 dB) is the single overall level change.

Because each trim follows its compressor, everything downstream is linear: the
measured peaks and loudness moved by exactly the trim, and the compressors see
the same input as before (same amount of compression, same character).

| Voice | balance | trim (dB) |
|---|---|---|
| Grand | +3.3 | −1.4 |
| Rhodes | +1.8 | −2.9 |
| Organ | +1.1 | −3.6 |
| Felt | +3.6 | −1.1 |
| Waves | −1.0 | −5.7 |
| Glass | +2.7 | −2.0 |
| Wurlitzer | +0.4 | −4.3 |
| Vibraphone | −1.1 | −5.8 |
| Ice | −3.5 | −8.2 |

## Targets and results

Measured with the default sound settings (reverb 35%, Felt/Ice 52%, backing
150%, rotary slow, original registration) at 48 kHz.

- **Chords:** six-note velocity-1.0 chords (C3 G3 C4 E4 G4 C5, and C2 G2 C3 E3
  G3 C4) peak at or below −3.1 dBFS into the output guard on every voice, i.e.
  below its knee, so the guard does not touch them (before: up to −1.6).
- **Backing + live:** all 14 backings, full length, at the default 150%, with a
  forte six-note chord every 8 s: worst −1.6 dBFS into the guard (Grand over
  Blue in Green; before: up to +1.7 dBFS, Wurlitzer over the Bach prelude).
  Other voices' worst cases: Felt −1.6, Wurlitzer −2.6, Glass −3.0, Organ −3.6,
  Vibraphone −4.4, Waves −5.8, Ice −6.6, Rhodes −8.2.
- **Loudness match:** velocity 0.6, C3/C4/C5, max momentary K-weighted loudness:
  seven voices within 0.07 dB of each other; Felt sits 0.7 dB and Grand 1.4 dB
  under them; every voice is within 1.2 dB of the mean (spread before: 8.2 dB).
  Grand and Felt have the widest velocity range and sharpest attacks, so their
  forte chords over a backing set the ceiling.
- **Overall level:** the mid-velocity average is 4.6 dB quieter than before
  (−23.2 → −27.8 LUFS momentary max); loud voices dropped most (Ice −8.2 dB).
- **Recording:** takes record `preMaster` (after the guard), so WAV PCM never
  exceeds the guard ceiling (0.874, −1.17 dBFS); no sample reached 24-bit full
  scale; the decoded WAV matches the monitor tap to 1.8e-7 (dither only). The
  monitor hears the same signal × the volume control (default 85%); the
  metronome is monitor-only. A live mic/interface input joins the recording
  after the guard (`recordingInput`) and is not covered by this ceiling.

No make-up gain was added. Solo chords alone would allow about +2 dB, but the
backing + forte chord case keeps 0.6 dB of margin below −1 dBFS: a real-time
cross-check in the actual app read Grand chords 0.2–0.45 dB hotter than the
offline render (onsets do not land on exact render-quantum boundaries), and any
make-up would push that case into the guard again.

### Before → after (post-guard unless stated; peak and RMS in dBFS, loudness in LUFS)

| Voice | C4 v0.6 peak / RMS / LUFS-M max | Chord v1 pre-guard peak / RMS | Low chord v1 pre-guard peak |
|---|---|---|---|
| Grand | −16.8 / −37.2 / −26.9 → −18.2 / −38.6 / −28.3 | −1.7 / −20.5 → −3.1 / −21.9 | −3.1 → −4.5 |
| Rhodes | −18.8 / −31.9 / −24.2 → −21.7 / −34.8 / −27.1 | −7.5 / −20.5 → −10.4 / −23.4 | −7.8 → −10.7 |
| Organ | −18.9 / −29.6 / −25.3 → −22.5 / −33.2 / −28.9 | −5.5 / −18.6 → −9.1 / −22.2 | −6.0 → −9.6 |
| Felt | −16.5 / −35.8 / −27.0 → −17.6 / −36.9 / −28.1 | −3.6 / −19.8 → −4.7 / −20.9 | −3.6 → −4.7 |
| Waves | −16.7 / −27.4 / −22.1 → −22.4 / −33.1 / −27.8 | −4.5 / −16.2 → −10.2 / −21.9 | −3.2 → −8.9 |
| Glass | −19.7 / −35.8 / −25.7 → −21.7 / −37.8 / −27.7 | −6.2 / −24.0 → −8.2 / −26.0 | −5.5 → −7.5 |
| Wurlitzer | −17.8 / −34.0 / −23.7 → −22.1 / −38.3 / −28.0 | −1.6 / −21.5 → −5.9 / −25.8 | −1.8 → −6.1 |
| Vibraphone | −15.9 / −32.3 / −22.3 → −21.7 / −38.1 / −28.1 | −2.0 / −20.7 → −7.8 / −26.5 | −2.2 → −8.0 |
| Ice | −17.2 / −28.5 / −20.9 → −25.4 / −36.7 / −29.1 | −5.9 / −17.6 → −14.1 / −25.8 | −2.7 → −10.9 |

The pre-compressor taps are unchanged by design (for example the Rhodes chord
still enters its compressor at +4.3 dBFS, which is the voiced sound).

## Metrics

- **Peak:** sample peak over both channels (not true peak).
- **RMS:** plain stereo RMS over 0–3 s from the note-on (a full-scale sine
  reads −3 dBFS). Notes are held 2 s, then released.
- **LUFS-M max:** highest 400 ms ITU-R BS.1770 K-weighted loudness, ungated,
  100 ms hop. Used for matching because it tracks how loud a note sounds when
  struck for both decaying (piano, glass) and sustained (organ, waves) voices.
  The harness also reports 3 s short-term loudness.

## Harness (silent)

`node tests/gain-staging-run.mjs [--port 8751] [--out file.json]` starts a
local static server and headless Chrome with `--mute-audio`, opens
`tests/gain-staging.html?mute=1`, and renders the production graph in
`OfflineAudioContext`s. The page runs the production engine
(`NoteAudioEngine.create({context})` from `audio-engine.js`, with
`rhodes-voice.js` and `audio-suite.js` as shipped) and slices only `encodeWav`
and the metronome click out of `main.js`, so it measures the real code; the
engine is built with hard silence, so nothing is ever routed to an output device. It taps the compressor inputs, the sum entering the
output guard, `preMaster`, and the real `pcm-recorder.js` worklet + `encodeWav`.
It fails if a chord or backing exceeds −1 dBFS into the guard, a voice is more
than 1.5 dB from the mean, or a WAV clips or differs from the monitor tap.
About 1.5 minutes. Query options: `--query "voices=piano,organ"`,
`backings=…`, `backingSeconds=full`, `singles=0`. The 14-backing survey used
`singles=0&backingSeconds=full` one piece per run.

`node tests/gain-staging.cjs` is the fast static guard: it pins the trim table
and the guard ceiling; `node tests/audio-engine.cjs` checks the post-compressor
wiring and the voiced bus constants on the real graph (fake context).

`node tests/gain-staging-run.mjs --golden` is the refactor gate: it renders each
voice's chord, a soft note, a scheduled note-off and a backing excerpt, organ
settings and the metronome click with `Math.random` seeded, and compares
per-block fingerprints with `tests/audio-golden.json` (−120 dBFS tolerance:
Chrome's offline renders repeat only to about 1e-8). `--save` rewrites the
baseline; adopt changes only for a declared fix.

Cross-check against the running app (headless, `--mute-audio`, `?mute=1`,
real-time context, ScriptProcessor tap on `preMaster`, forte chord): Rhodes
−10.1 vs −10.1 offline; Grand −2.4 to −2.6 vs −2.8; Waves −10.3 vs −9.9;
Organ −9.6 vs −8.8 (free-running rotor phase); Ice varied ±1 dB between runs
with the free-running tape wow. The offline graph is the shipped graph.

Harness note: the decoded-sample cache holds 64 buffers, fewer than a wide
backing touches, so the app can decode some backing notes on demand and start them
late. The harness makes each note's samples resident before it sounds so its
results are deterministic.
