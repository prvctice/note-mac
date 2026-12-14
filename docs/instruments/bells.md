# Bells (`note-bells`)

Branch `inst/suite`. Mallet bars that can bloom into a pad: a vibraphone
with its motor at the struck end of the pad (x 0), celesta and glass bars
(x up to 0.36), then slow detuned glass partials (the bloom). Rest: pad
(0.12, 0.3), Mallet 0.4, Decay 0.5, Space 0.35.

## Reference

University of Iowa Musical Instrument Samples, vibraphone (Andrew
Thierauf, 2013, anechoic chamber, 24-bit 44.1 kHz stereo), "sustain" at
pp, mf and ff, one note per semitone: <https://theremin.music.uiowa.edu/MISvibraphone.html>.
Terms: "freely available on this website and may be downloaded and used
for any projects, without restrictions." Downloaded to
`artifacts/bells-reference/iowa-vibraphone/` (git-ignored) and split into
notes by `seg_iowa.py` (each expected note's onset where a narrow band
round its fundamental rises 15 dB in 30 ms within 12 dB of its maximum).
A3 (57) to F6 (89) segmented cleanly; the low file did not (its first
notes were not found) and is not used. The recordings have no motor (the
fundamental's level swings 0.1-0.8 dB, no periodicity). Celesta and glass
references were not fetched; that end of the pad is not judged here.

## What was wrong

### The vibraphone died three times too fast

Fundamental decay, dB/s, least squares 0.3-5 s, demodulated (10 periods,
at least 50 ms), voice alone, v 0.7 (Iowa: mf; pp and ff agree within
0.5 dB/s, as a bar's damping does not depend on the strike):

| key | A3 | D4 | F4 | A4 | D5 | F5 | A5 | D6 | F6 |
|---|---|---|---|---|---|---|---|---|---|
| vibraphone | -3.2 | -3.7 | -2.4 | -3.6 | -5.8 | -9.2 | -4.5 | -4.0 | -5.3 |
| before (rest) | -10.7 | -11.8 | -12.3 | -13.6 | -15.3 | -16.4 | -18.2 | -19.7 | -21.4 |
| after, pad x 0 (the vibraphone) | -3.0 | -3.2 | -3.3 | -3.6 | -3.8 | -3.9 | -4.2 | -4.4 | -4.7 |
| after, rest (x 0.12) | -4.1 | -4.4 | -4.5 | -5.0 | -5.3 | -5.4 | -5.8 | -6.1 | -6.4 |

The tuned overtone two octaves up (4.00x on every bar, measured) fell
30-45 dB/s; the vibraphone's falls 7 dB/s at A3, rising to 20-35 at
A4-F5 and back to 4-9 at C6-F6. After (pad x 0, measured): 7.9 (A3),
13.7 (D4), 23 (A4), 29 (D5-F5), 22 (A5), 12 (D6), 5 (F6).

Cause: the decay laws (`lerp(9, 3.4, pitch_t)` s and `lerp(2.4, 0.8,
pitch_t)` s at Decay's middle, to -91 dB) were not set from a vibraphone;
they made a held note last 4-8 s where the bar rings for 20-30 s.

Fix (definition only): the fundamental's rate is the measured one,
`3 + 0.05 (key - 57)` dB/s (at least 2.5), and the 4x overtone's
`7 + 1.4 (key - 57)` rising to D5 and `- 2.2` per key above E5, both at
Decay's middle (0.5); the Decay knob keeps its range around it (x0.24 to
x1.76 of the time). The glass end's decay and everything else are
unchanged; at the resting pad the bar is still a third of the way toward
the celesta, so it rings a little shorter than the pure vibraphone, as the
pad is designed.

Test: `stock_bells.rs::the_vibraphone_rings_as_long_as_a_vibraphone`
(pad x 0: the fundamental 2.4-5 dB/s and the 4x 4-40 dB/s across A3-F6;
before 9.5-21).

## Checked and right

- Mode ratios: 4.00x (the tuned overtone) on every bar, as measured; the
  third mode at 9.59x at rest, 9.92x at x 0 (measured 9.25-10.40, most
  near 10.0).
- Velocity changes level and brightness (the 4x at 30 ms: -21, -14, -9 dB
  re the fundamental for v 0.35, 0.7, 1.0) but not the decay, as on the
  instrument.

## Open

1. **The motor (fixed in the second pass, below).**
2. **The mallet's strike.** In the first 30 ms the recordings show a
   broadband knock (the yarn mallet on the bar) as strong as the
   fundamental, spread over 1.5-20 times the note; the voice's strike is
   its modes (the 2.76x glass mode at -20 dB at rest, 4x at -13, 9.6x at
   -24). The onset alignment here starts on the knock (as the piano's did
   on its thump); measuring the knock properly needs the strike-aligned
   method of `docs/piano/LIVE.md`. Not settled.
3. The low register below A3 (F3-G#3) is unmeasured (segmentation failed
   on that file).
4. The room separated: not measured for this instrument.

## Second pass: the motor turns each bar's tube

What was wrong: the motor sat on the summed bus and split it at 1100 Hz
(full depth below, 0.18 above). On the instrument the tube under each bar
is tuned to that bar's fundamental and the disc in its mouth opens and
closes it, so each bar's fundamental swells and fades whatever its pitch
and its tuned overtones do not. The split got both ends wrong.

Swing at the motor's rate (4.4 Hz at rest), dB peak to peak, app path
without the room, pad x 0 (the vibraphone):

| bar | fundamental before | after | 4x overtone before | after |
|---|---|---|---|---|
| F3 (175 Hz) | 5.2 | 5.6 | 1.3 | 0.4 |
| D4 (294 Hz) | 5.2 | 4.8 | 1.4 | 0.6 |
| D5 (587 Hz) | 3.5 | 5.1 | 0.8 | 0.9 |
| D6 (1175 Hz) | **0.9** | **6.7** | 1.4 | 0.8 |

(the 0.4-0.9 left on the overtone is the attitude's tape and chorus, which
move every partial a little; without them the voice's overtone moves
under 0.6 dB, the test's bound).

Fix (engine): a mode can be carried by a tube (`tube` 0..1 on a modal
mode; the stock Bells' fundamental has 1). The `motor` block with
`per_bar` 1 leaves the sound alone and hands its shaft (turn, speed with
its inertia, depth) to the engine once per block (`Chain::bar_motor` →
`InstrumentEngine::set_bus_motor`, as the organ's drawbars are handed
over); the engine turns the shaft on frame by frame and every voice on the
bus scales its tube modes by `1 - depth * tube * (1 - cos 2 pi turn) / 2`.
All bars share one shaft, as on the instrument. The pad's speed and depth
mappings are unchanged. Lost: the old block's stereo `spread` (the shaft is
mono now); the engine change is a multiply per tube mode per sample.

Not done: the open tube also takes energy from the bar faster, so the
fundamental's decay should dip slightly while the disc is open. No
measurement of a vibraphone with the motor running was found to set it
(the Iowa set is without), so it is not modelled rather than guessed.

Test: `stock_bells_motor.rs` (F3 and D6: the fundamental swings 4-8 dB
peak to peak at the shaft's rate, the 4x overtone under 0.6 dB).

## The mallet's knock (second pass measured; third pass built)

Aligned on the strike (the first 1 ms frame within 20 dB of the loudest
in the first 0.4 s, the method of `docs/piano/LIVE.md`), energy away from
the bar's modes (not within 3 % of f0, 4 f0 or ~10 f0) as a share of
everything, Iowa vibraphone mf against the stock Bells at pad x 0, v 0.7,
voice and attitude without the room:

| key | 0-5 ms Iowa | engine | 5-20 ms Iowa | engine | 20-60 ms Iowa | engine |
|---|---|---|---|---|---|---|
| A3 | -18 | -39 | -17 | -33 | -24 | -33 |
| D4 | -10 | -34 | -22 | -33 | -30 | -31 |
| A4 | -12 | -33 | -23 | -33 | -24 | -31 |

(D5 and above: the segmentation's strike landed off for D5, and two
renders were too short for the measure; not reported.)

So the real bar's first 5 ms carry a knock 15-24 dB stronger than the
voice's, gone to the engine's level by 20-60 ms: the yarn mallet's
contact and the bar's higher bending and torsional modes, rung for a few
milliseconds. The voice's strike is its modes alone (and a 15.7x "mallet"
mode at low level). Building it needs a short noise source in the modal
voice (its eleven slots are full: fundamental, 4x, 9.6x, the glass modes,
the mallet mode and the bloom's partials) or a burst of short high modes;
that is an engine change of its own and was not done tonight. The knock's
band and level per key are in the numbers above.

### Built (third pass)

The modal source has a `knock`: white noise through a broad band (flat
from 400 Hz to its `hz`, 6 dB an octave outside), falling by 1/e every
`decay` s from the onset, seeded per note, summed with the modes (one per
voice; `dsp` `Knock`). The Bells' is `0.3 v^2` at 3.5 kHz, 6 ms. Measured
again on Iowa's vibraphone (mf, ff; off-mode energy re the total, the
1, 2, 4 and 8 kHz octaves; A3, D4, A4, D5, A5) against the Bells at pad x
0 (voice and attitude, no room; v 0.6 for mf, 0.85 for ff):

| | 0-5 ms | 5-15 ms | 15-40 ms |
|---|---|---|---|
| Iowa mf | -29 -37 -37 -43 | -41 -45 -41 -48 | -28 -41 -37 -42 |
| Bells v 0.6 | -33 -29 -36 -50 | -38 -41 -45 -60 | -48 -53 -59 -65 |
| Iowa ff | -26 -32 -37 -40 | -36 -37 -37 -46 | -32 -31 -34 -44 |
| Bells v 0.85 | -29 -24 -29 -42 | -35 -36 -38 -53 | -45 -49 -57 -67 |

The knock now sits within 3-8 dB of the recording's in its first 15 ms
and is gone by 40 ms. The 2 kHz octave reads high because the voice's
own upper modes (the glass modes, the mallet mode) count as off-mode in
this measure; the 8 kHz octave is still 7 dB under (a yarn mallet's
contact is shorter than 6 ms). The recordings' 15-40 ms off-mode level is
their room and noise floor. Test: `stock_bells_knock.rs` (A4: a firm
strike's top in its first 5 ms more than 10 dB over 20-40 ms, and 6 dB
more than a soft strike's).

## 1977

**The rest sound.** A vibraphone as a 1977 session had it: soft yarn
mallets, the motor turning slowly, miked close in a wooden room, onto
2-inch tape at 15 ips. The description says so for the rest, and keeps the
pad's journey (celesta and glass bars, then the bloom).

**What changed:**

- Rest controls: Close to shimmer 0.3 -> 0.15 (the motor 4.4 -> 4.0 Hz and
  its depth 0.34 at the struck end; the close end's warmth), Mallet 0.4
  -> 0.25 (softer yarn: less of the bar's upper modes and of the knock).
  Struck to bloom 0.12, Decay 0.5 and Space 0.35 stay. Space was tried at
  0.3 and kept at 0.35: at 0.3 the room took 3.6 dB off C4's held note
  (its tail carries much of a sustained bar's level).
- Attitude "Motor and two-inch tape" in place of "Basement motor": the
  shape EQ and the motor (unchanged), the console's transformer stage (4
  dB) in place of the old tape-curve saturation (5 dB at rest), the
  levelling amp (now before the tape), the 15 ips tape in place of the
  worn deck (its pad-driven wow 0.06 %, hiss -81, age 0.23 and 110 Hz bump
  at the new rest replaced by wow 0.03 %, hiss -86, age 0.1, bump +1.5 dB
  at 55 Hz, flat to 18 kHz, oxide saturating at -11 dBFS, about 15 dB over
  the bars' loudest level into it), then the shimmer choruses and width
  as before. The shimmer still opens up the pad.
- `stock_bells.rs`'s rest test records the new rest.

**Before and after, at rest** (`suite_live`, app path):

| | LUFS | peak dBFS | crest dB | centroid Hz | octaves 125 / 250 / 500 / 1k / 2k / 4k re total |
|---|---|---|---|---|---|
| first note C4 0.7, before | -37.1 | -28.9 | 12.9 | 294 | -38 -0 -37 -14 -33 -50 |
| first note C4 0.7, after | -37.0 | -28.0 | 13.5 | 283 | -38 -0 -37 -16 -36 -53 |
| C4 E4 G4, before | -33.6 | -22.9 | 15.2 | 353 | -37 -2 -5 -17 -20 -36 |
| C4 E4 G4, after | -33.4 | -22.1 | 15.7 | 345 | -38 -2 -5 -19 -21 -40 |
| phrase, before | -31.1 | -15.8 | 18.1 | 371 | -8 -3 -5 -14 -18 -28 |
| phrase, after | -31.2 | -18.3 | 15.7 | 361 | -8 -3 -5 -15 -20 -30 |

Each new stage on the phrase: the tape's saturation takes 2.1 dB off the
mallets' peaks; the console stage adds nothing measurable here (the bars
are quiet into it). The upper octaves fall 2-4 dB with the softer mallet.

**In plain words.** A softer stroke with less ping, the slow motor's
pulse, the room around it; the strike rounded by the tape, at the same
loudness.

### Velocity and the front of the note (2026-11-13)

Measured with `instrument-lab`'s `attack` (the measure is defined there
and in docs/instruments/analog-synth.md, "Velocity and the front of the
note"): one note held through the app's engine path; front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB, at
velocity 127, 96, 64, 32 and the computer keys' 0.7.

Unchanged: the mallet already follows velocity. C4: 127 3.5 / 4.3 / 927 /
-30.0; 96 3.5 / 72 / 736 / -33.0; 64 3.5 / 81 / 567 / -38.1; 32 3.5 / 81 /
510 / -45.4; keys 3.5 / 81 / 694 / -34.0. At C2 and 32 the first 30 ms
read brighter (295 Hz against 226 at 64): that is the tape's hiss under a
front at -48 dB, not the bars; with the hiss taken out (a lab copy,
`hiss_db` -120) the brightness falls at every step from 1.0 to 0.1 (C4 925
-> 369 Hz, C2 257 -> 132 Hz).
