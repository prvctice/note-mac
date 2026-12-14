# Clav (`note-clav`)

Branch `inst/suite`. A Hohner Clavinet D6 on a basement tape: strings off
pickups from a muted thump to a bright quack (pad x), clean to amp grit
(pad y), envelope wah (k1), mute (k2), room (k3).

## Reference

No recording with a usable licence was found (searched: sfzinstruments,
Freesound CC0, web; every D6 set found is commercial or unlicensed). The
voice is judged against the published measurement study of a D6:
Gabrielli, Välimäki, Penttinen, Squartini, Bilbao, "A digital
waveguide-based approach for Clavinet modeling and synthesis", EURASIP
J. Adv. Signal Process. 2013:103 (open access; read from the author copy
at ness.music.ed.ac.uk). What it reports, and what the stock Clav does:

| The D6 (paper) | The stock Clav (measured, C3 v 0.7, voice alone) |
|---|---|
| pickup comb: notches at every 5th partial | two opposed saws a fifth of a period apart: h5 -48, h10 -56, h15 -52 dB re h1 (others -1 to -20) |
| 2nd partial always 3 dB or more over the 1st, often the 3rd over the 2nd | h2 +2.9, h3 -1.0 dB |
| inharmonicity B: F1 5e-4, A#1 2e-4, D3 9e-5, F#5 9e-5, E6 8e-5 | the same law (`max(9e-5, 5e-4 2^-(key-29)/6)`) |
| key up: the string's two parts join, pitch drops three semitones briefly, the yarn stops it | release modes at 0.841 and 1.682 (-3 semitones), 20-30 ms; heard release 78 ms |
| amplifier: -3 dB shelf at 130 Hz, +3 dB at 4 kHz | the attitude's amp EQ: exactly that |
| beating in low keys (to E4), up to 15 dB p-p at 0.5-2 Hz, sometimes | a second h2 detuned 0.9 Hz in the bass |
| T60 up to 20 s in the bass, shorter up the keyboard | 16 s to 4 s (to -100 dB) over the range |
| **T60 decreases with partial number; the lowest 2-4 partials ring remarkably longer** | **after the first 0.16-0.4 s every partial decays at one rate** (below) |

Key-to-key level at v 0.7 (first 300 ms): -40.1 to -43.6 dB from C2 to F6
(even within 3.5 dB; the top decays faster, as on the instrument).

Controls (chord C3 G3 C4 E4, app path): Thump to quack: centroid 383 to
753 Hz, monotonic; Clean to grit: energy above 2.5 kHz +3.5 dB and level
+1.5 dB across the travel, monotonic; Mute: level -9 dB, centroid -30 %,
monotonic; Room: changes the tail. Wah (k1): the strike's centroid (0-40 ms)
895 → 842 Hz from 0 to 0.1, flat to 0.2, then rising to 1331 Hz at 1: the
first tenth darkens before the wah opens (a lowpass wah mixed in at low
sensitivity is darker than the dry string); not a dead zone, but the knob's
first fifth does little. No control refuses 0 or 1.

## Open: every partial decays at one rate after the strike

C3 at v 0.7, partials' slopes over 0.3-2.5 s: h1 -8.5, h2 -5.4, h3 -10.9,
h7-h16 -7.6 to -8.3 dB/s, all alike; h11-h16 stay 20-35 dB under h1 for
seconds. The D6's partials decay faster the higher they are, so a held
clav note darkens as it sustains; the stock Clav's holds the spectrum it
has 0.3 s after the strike.

Cause: the string is two sawtooth tables (all harmonics, one decay) through
one lowpass whose sweep from the strike cutoff to a lower one ends after
0.16-0.4 s. Per-partial decay needs either one mode per partial (the modal
source has 11 slots; the clav uses all 11 for the comb, the strike, the
upper partials and the release drop) or a filter whose attenuation grows
with time in proportion to a loss law. Not done tonight; the second is
the smaller change: a sweep law `fc(t) = fc0 / sqrt(1 + t / tau)` on a
two-real-pole lowpass gives each partial below the cutoff an extra decay
of about `8.7 (f / fc0)^2 / tau` dB/s, the f-squared loss of a string.
Its constants would come from the paper's Figure 8 (E4) or from a
recording; neither is in hand in numbers, so building it tonight would
have been a guess.

## Second pass: the string's loss (fixed)

The law: a string loses energy to air viscosity and the steel's internal
friction at a rate that grows with frequency; the standard model of a
struck steel string (Chaigne and Askenfelt, JASA 95, 1994) writes the
partial decay as `sigma(f) = b1 + b3 (2 pi f)^2`, with b3 = 6.25e-9 s for
a steel piano string. The D6 study gives no loss constants (its model's
loss filter is not tabulated; it shows only that T60 falls with partial
number, the lowest two to four partials ringing much longer, on an E4).
So b3 = 6.25e-9 s is an **estimate**: the published value for a steel
string of a different instrument, applied to the clav's steel strings.
The partial at `f` then decays an extra `8.686 b3 (2 pi f)^2` dB/s:
2.1 dB/s at 1 kHz, 8.6 at 2 kHz, 34 at 4 kHz.

Engine: the modal voice's lowpass takes `string_loss` (b3): a second
filter after it, four real poles at `sqrt(2) / (2 pi sqrt(b3 t))` Hz,
which removes nothing at the strike and follows the law for partials
below its corner (above it, by then 25 dB down or more, it falls short of
the law's Gaussian). Retuned every 32 frames; two biquads per clav voice.
The definition's strike filter and its sweep (the tangent's brightness)
are unchanged.

Slopes, dB/s, 0.3-2.5 s, voice alone, v 0.7:

| note | h1-h4 before | after | h8-h12 before | after | h16 before | after |
|---|---|---|---|---|---|---|
| C3 | -10.9 to -5.4 | -11.3 to -5.5 | -8.3 to -7.6 | -10.5 to -11.3 | -8.0 | -13.9 |
| E4 | -12.5 to -7.1 | -12.7 to -10.0 | -11.9 to -11.6 | -19.0 to -23.8 | -11.7 | -24.0 |

Against the study: partials above the fourth now fall faster the higher
they are, the lowest two to four last longest; a held E4 darkens through
its sustain instead of holding the spectrum it had at 0.3 s. The study's
T60 ripple from partial to partial is not modelled.

Test: `stock_clav.rs` (a held E4: h8-h12 decay at least 5 dB/s faster
than h1-h4; it read 2 before).

## 1977

**The rest sound.** A Clavinet as a 1977 session had it: the pickups
toward their warm, thick setting, the yarn damper partly on, through its
small amp with an envelope wah ready to be turned up, onto 2-inch tape at
15 ips in a small wooden room. That is the definition's description.

**What changed:**

- Rest controls: Thump to quack 0.55 -> 0.5 (toward the warm pickup
  setting), Mute 0.15 -> 0.3 (the yarn damper further on: every string's
  decay x0.73, was x0.87), Wah 0.4 -> 0.3 (the wah there but mild: its mix
  0.29, was 0.38; turn it up for the funk). Clean to grit 0.3 and Room 0.35
  stay.
- **Why not warmer still.** 0.4 and 0.45 were tried: both break
  instrument-lab's `the_clav_leads_with_its_second_partial_and_quacks_along_the_pad`
  at rest (the second partial over the first, the Clavinet's signature:
  1.43 dB at E3 0.3 and 1.22 at E4 0.65 against its 1.5). The pickups'
  warmest setting that keeps the signature is 0.5.
- Attitude "Clav amp, wah and two-inch tape": the amp's tone, the wah and
  the amp (unchanged), the console's transformer stage (4 dB), the
  levelling amp (now before the tape), the 15 ips tape (wow 0.05 -> 0.03
  %, bump +1.0 dB at 95 Hz -> +1.5 dB at 55 Hz, flat to 18 kHz (was 12),
  hiss -84 -> -86, age 0.25 -> 0.1, oxide saturating at -5 dBFS), the
  trim +0.3 dB.
- Environment renamed "Small wooden room" (unchanged values).

**Before and after, at rest** (`suite_live`, app path):

| | LUFS | peak dBFS | crest dB | centroid Hz | octaves 250 / 500 / 1k / 2k / 4k / 8k re total |
|---|---|---|---|---|---|
| first note C4 0.7, before | -31.9 | -19.3 | 18.3 | 650 | -6 -4 -5 -11 -28 -40 |
| first note C4 0.7, after | -31.8 | -19.9 | 18.1 | 612 | -6 -4 -5 -13 -26 -39 |
| C3 G3 C4 E4, before | -28.7 | -13.9 | 19.7 | 617 | -7 -3 -7 -13 -29 -42 |
| C3 G3 C4 E4, after | -28.3 | -15.8 | 18.0 | 580 | -7 -3 -7 -14 -28 -41 |
| phrase, before | -26.5 | -10.5 | 19.7 | 847 | -8 -5 -5 -8 -22 -34 |
| phrase, after | -26.6 | -13.1 | 17.2 | 793 | -7 -5 -5 -9 -20 -33 |

Each new stage on the phrase: the tape's saturation 1.6 dB off the peaks,
the console stage 0.8 dB; together 2.8 dB of crest at the same loudness.

**In plain words.** A little thicker and shorter-ringing (the damper),
the wah's quack softer until you turn it up, the attack's snap rounded by
the tape rather than clicking.

### Velocity and the front of the note (2026-11-13)

Measured with `instrument-lab`'s `attack` (the measure is defined there
and in docs/instruments/analog-synth.md, "Velocity and the front of the
note"): one note held through the app's engine path; front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB, at
velocity 127, 96, 64, 32 and the computer keys' 0.7.

Unchanged: the pluck already follows velocity. C4: 127 7.7 / 2.0 / 1977 /
-25.5; 96 7.0 / 3.6 / 1524 / -27.4; 64 5.9 / 4.4 / 1094 / -30.3; 32 6.8 /
14.7 / 802 / -36.8; keys 6.5 / 3.6 / 1419 / -27.9. C2 1268 -> 564 Hz, C6
3248 -> 1778 Hz from 127 to 32. Judged not too hard at rest: a Clavinet's
front is its character, and the rest pickups and damper are already on the
warm side ("1977").
