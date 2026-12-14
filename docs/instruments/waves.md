# Waves (`note-waves`)

Branch `inst/suite`. The warm analog pad: two detuned saws, a triangle and
a sub, a slow-opening filter, a glow of upper partials that blooms in
(pad x), motion of the filter and the image (pad y), Swell (k1), Drift
(k2), Space (k3). An invented instrument: judged against what the best
analog pads do, not one recording.

## What was checked (app path, `suite_live`)

- **Aliasing: none measurable.** Energy off the harmonic series (of the
  sub, +-1.5 %) on held notes, 1.5-3.5 s: C6 -87 dB re the total, C7
  -100, G7 -105, C8 -106 (with the glow fully up: -84 to -108). The
  saw and triangle tables are band-limited.
- **No zipper or steps while controls move.** Each control swept 0 → 1 → 0
  over 8 s in 10 ms steps through the app's command path under a held
  chord: the content above 8 kHz stays at -80 to -92 dBFS and its 5 ms
  frame-to-frame jumps (99th percentile 2.6-2.9 dB) are the same moving as
  still.
- **Voice stealing is smooth.** 28 keys held one after another 80 ms
  apart: no frame above 12 kHz more than 15 dB over its surroundings, the
  level moving by at most 2-3 dB per 20 ms as voices are taken.
- **Velocity:** soft (0.35) to hard (1.0) is 4.7 dB, even across the keys.
- **Controls:** Glow: centroid 234 → 428 Hz, level +2 dB, monotonic.
  Motion: centroid 247 → 336 Hz, the image's movement grows, monotonic.
  Swell: the opening slows (centroid of the first seconds falls 284 →
  224 Hz), monotonic. Drift: the pitch wander of a held note (the sub,
  150 ms smoothing, no room) 0.15 → 1.6 cents rms (6.3 cents peak to
  peak), with the tape's hiss and top loss; small but audible, as a
  drift should be. Space: the room. No control refuses 0 or 1.

## Open

1. **Loudness rises up the keyboard.** The voice alone is level in rms
   from C1 to C8 (within 1.5 dB at every velocity), but loudness-weighted
   (ITU-R BS.1770 K weighting, held, v 0.7) the app path goes -34.3 dB at
   C1, -28.8 at C2, -25.1 at C4, -22.1 at C5, -19.3 at C7: 9.5 dB from C2
   to C7. About 6.5 dB of that is the ear's weighting of a flat-level
   sound whose spectrum moves up with the note; about 3 dB more is the
   attitude (its moving resonant filter at 2-4 kHz lifts C5-C7). Whether
   the best pads level this out (by key-tracked level) is a voicing
   decision for the owner; it was not changed.
2. **Drift is shared, not per voice.** The pitch wander comes from the
   tape and the ensemble on the whole bus, so every voice moves together;
   each voice's own detune is fixed when the note starts (a key-dependent
   and a random part). An analog polysynth's oscillators wander each on
   their own. Per-voice slow pitch wander is an engine feature (a seeded
   random walk per mode); not done tonight.

## Second pass (both fixed)

**Why the loudness rose.** The voice holds one spectral shape at every
pitch (its lowpass tracks the note 100 %, its oscillators are the same
saws, triangle and sub), so at one rms level the sound moves up into the
frequencies the ear weights more: BS.1770's K weighting alone (its low
roll-off under ~100 Hz and its +4 dB shelf above ~1.5 kHz) makes the voice
read 6.4 dB louder at C7 than at C2 (voice alone, v 0.7, held). Changing
the filter's key tracking does nothing to that (tried 100 %, 70 %, 50 %,
35 %: under 0.6 dB anywhere), because the energy is in the lowest
harmonics. The attitude adds about 3 dB more at C5-C7: its `motion`
block is a resonant lowpass (q 1.2, peak about +2.4 dB) wandering round
2-5 kHz, where those notes' lower harmonics sit and C2's are weak.

**Fix (the voice).** The voice's level falls 0.3 x 6.02 = 1.8 dB an
octave above C4 and rises as much below (`pow(261.63 / hz, 0.3)`, held
inside C1-C8), the loudness law of a flat-spectrum source moving up the
keyboard, in the voice and not a per-key trim. K-weighted, held, v 0.7:

| | C1 | C2 | C3 | C4 | C5 | C6 | C7 | C8 |
|---|---|---|---|---|---|---|---|---|
| voice alone, before | -31.6 | -28.6 | -25.1 | -25.1 | -25.9 | -24.5 | -22.2 | |
| voice alone, after | -26.4 | -26.3 | -24.4 | -25.4 | -27.6 | -27.9 | -27.3 | -28.6 |
| app, before | -34.3 | -28.8 | -26.0 | -25.1 | -22.1 | -21.9 | -19.3 | |
| app, after | -29.7 | -27.1 | -25.4 | -25.4 | -24.4 | -24.4 | -22.9 | -28.6 |

The voice is now within 1.6 dB from C1 to C8 (C2 to C7: 9.5 dB through
the app before, 4.2 after). What remains in the app path is the image
filter's resonance on the upper register; it is the attitude's character
and was left as designed. C1's fundamental and its sub (16 Hz) sit under
the speakers' high-pass.

**Drift per voice.** The engine's modal voice takes `drift` (cents rms,
bandwidth): every oscillator of every note wanders on its own seeded
random walk (white noise through two one-pole lowpasses, stepped every
64 frames and glided; started in its stationary spread, as a warm card
is). The Waves: `lerp(0.5, 4, k2)` cents at 0.3 Hz. A held C4's sub (one
oscillator, voice alone, 150 ms smoothing): 0.64 / 1.77 / 4.08 cents rms
at Drift 0 / rest / 1 (before 0.15 at every setting without the tape).
The shared tape wow stays on top. Cost: about 25 multiply-adds per note
per 64 frames, and the walk's settling at the note's start (~20k simple
operations, allocation-free).

Tests: `stock_waves.rs` (the level law, 1.6-2 dB an octave; Drift's
cents follow the knob).

## 1977

**The rest sound.** A string machine and poly synth pad as a 1977 session
had it: detuned saws and a soft triangle over a sub, dark and slow to
open, the ensemble's three-phase chorus clearly on, oscillators that never
quite sit still, onto 2-inch tape and sent to a steel plate (not a hall).
That is the definition's description.

**What changed:**

- Rest controls: Glow 0.35 -> 0.25 (darker: the filter's cutoff over the
  note lower, the glow partials quieter), Swell 0.3 -> 0.45 (slower to
  open), Drift 0.35 -> 0.2 (the oscillators steadier and the tape far less
  worn; see below). Motion 0.4 and Space 0.45 stay.
- Attitude "Ensemble and two-inch tape" in place of "Breathing tape": the
  motion (unchanged); the ensemble's mix lerp(0.18, 0.42, pad y) ->
  lerp(0.4, 0.55, pad y) (0.28 -> 0.46 at rest: on, as a string
  machine's is); the shape EQ; the console's transformer stage in place of
  the tape-curve "warmth" stage, its drive still on Drift (3-9 dB, 4.2 at
  rest); the levelling amp (now before the tape); the tape at 15 ips whose
  wear still grows with Drift (wow 0.03-0.38 %, flutter 0.02-0.08 %, top
  18 -> 7.5 kHz, hiss -90 -> -80, age 0-0.7; at rest wow 0.10 %, was 0.15,
  top 15.9 kHz, was 13.7, age 0.14, was 0.25), bump +1.5 dB at 55 Hz, oxide
  saturating at -8 dBFS; the width; a +0.5 dB trim.
- Environment "Plate" in place of "Soft hall": the tape echo (unchanged)
  and the new `plate` block (below): decay lerp(1.2, 4.5, Space) (2.7 s
  at rest), predelay 25 ms, damping 0.5 above 5 kHz, the send cut at 150
  Hz, mix as the hall's was (0.2 at rest).

**The plate, built** (`rust/dsp/src/chain/plate.rs`, an environment
block). A steel plate is not a room: it carries bending waves whose speed
rises with the square root of frequency, so the highs reach the pickups
first and the lows after (for 0.5 mm steel over 1.5 m, 150 Hz about 25 ms
after 6 kHz); it has no early reflections and dense echoes from the
start; a damping pad sets its decay; it barely moves at the bottom. The
block: the mono drive cut below `low_cut` and above 12 kHz (the exciter
and pickups), the predelay, then dispersion by first-order all-passes
whose corners were fitted to the plate's `f^(-1/2)` group-delay law
(within 2 % from 150 Hz to 6 kHz, less the law's value at 12 kHz which
is bulk delay), eight copies on the drive (150 Hz 17 ms after 6 kHz) and
one in each of eight loops (7-21 ms of bulk, Hadamard-mixed every pass),
so the chirp is in the onset and keeps smearing through the tail; a
first-order damping shelf in each loop; two pickups as two sign patterns.
A loop's dispersion is a fraction of one real crossing (0.7 ms at 1 kHz):
eight full laws a loop would cost eight times as much, and after a few
passes the tail is as smeared either way. Tests (`chain_blocks.rs`):
`plate_disperses_its_lows_after_its_highs` (the law within 2.5 %; on the
impulse response 250 Hz arrives 8.6-9.2 ms after 4 kHz against the
drive's 12.0), `plate_decays_as_set_and_its_damping_shortens_the_top`
(RT60 at 1 kHz within 12 % at 1, 2.5 and 5 s; damping 1 at 2 kHz: 8 kHz
decays in 0.26 s against 500 Hz's 1.9), `plate_level_matches_the_room`
(the wet energy within 0.1 dB of the fdn reverb's at the same decay and
mix; the low cut takes the 60 Hz band down 12 dB and more),
`plate_controls_move_without_clicks`; no allocation
(`chain_allocations.rs`). Cost 75 ns a frame (12.1 units, priced 16; the
fdn reverb measured 70-92 ns in the same runs): the drive's 64 all-passes
run as eight chains side by side, a frame apart (7 frames of delay in
all).

**Before and after, at rest** (`suite_live`, app path):

| | LUFS | peak dBFS | crest dB | centroid Hz | octaves 63 / 125 / 250 / 500 / 1k / 4k re total |
|---|---|---|---|---|---|
| first note C4 0.7, before | -31.8 | -22.7 | 13.1 | 301 | -77 -6 -2 -14 -13 -32 |
| first note C4 0.7, after | -32.3 | -21.6 | 14.6 | 338 | -81 -8 -2 -11 -11 -36 |
| C3 G3 C4 E4, before | -27.1 | -17.4 | 13.2 | 207 | -10 -3 -5 -15 -17 -34 |
| C3 G3 C4 E4, after | -27.5 | -17.7 | 13.2 | 235 | -11 -3 -4 -14 -14 -38 |
| phrase, before | -27.8 | -16.2 | 14.1 | 230 | -6 -5 -5 -11 -16 -31 |
| phrase, after | -27.1 | -15.6 | 15.0 | 251 | -8 -6 -4 -9 -16 -34 |

The top (4 kHz and up) is 3-5 dB down: darker. The centroid still rises,
because the low end below 150 Hz is lighter: the ensemble's wet signal
carries no bass (its 180 Hz high-pass) and is now half the sound, and the
plate's send is cut at 150 Hz where the hall kept its lows; under a full
arrangement that is the low end kept clean. The plate in place of the hall
at the same mix is 0.7 dB louder on the phrase. The tape's saturation and
the console stage take 0.7 and 0.5 dB off the peaks.

**In plain words.** Darker and slower to bloom, the string machine's
chorus shimmering on every note, less tape wobble, and a smooth, dense
plate behind it instead of a hall.

### Velocity and the front of the note (2026-11-13)

Measured with `instrument-lab`'s `attack` (the measure is defined there
and in docs/instruments/analog-synth.md, "Velocity and the front of the
note"): one note held through the app's engine path; front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB, at
velocity 127, 96, 64, 32 and the computer keys' 0.7.

Unchanged. Velocity already sets the pad's level (0.22 + 0.38 v) and the
filter's cutoff over the note (2.2 + 6 v ... 6 + 18 v times the pitch), so
a softer note is darker as well as quieter; it has no hard front at any
velocity (the first 150 ms sit 5 dB under the held note). C4: 127 -5.6 /
110 / 573 / -29.7; 32 -4.6 / 104 / 682 / -34.9; keys -5.4 / 104 / 592 /
-31.4. The first 30 ms read brighter at lower velocities only because the
tape's hiss (-90 to -80 dB with Drift) sits under that quiet swell; with
the hiss taken out (a lab copy, `hiss_db` -120) C4 reads 387 / 339 / 329 /
293 Hz at 127 / 96 / 64 / 32, every step duller. Tried and dropped:
velocity on the oscillators' own attacks. A modal source's sustained mode
(no `decay`) ignores its `attack` (`dsp` `Mode::amplitude`: an infinite
decay returns the level at once; the main oscillators at a 0.5 s attack
measured the same as without), so the glow partials' written attacks
(0.5-4.5 s) are probably not heard either. Left as it is: fixing it would
change the pad at rest. The 10-90 % rise reads only the first 150 ms, so
it does not show a pad's swell.
