# Electric piano (`note-electric-piano`)

Branch `inst/suite` (from 807aea27). The instrument as the owner designed it:
"a worn suitcase electric piano in a basement": tines that sing and bloom, a
damper thump, a bark that grows as you dig in and turns reedy as you push it,
the suitcase preamp, tube amp and stereo tremolo. The real thing is a Rhodes
suitcase. This pass is about the voice underneath (the tine, the pickup,
the hammer and the damper); the suitcase, tape and room around it are his
design and were left as they were, except where noted.

## Controls (what each is meant to do)

- Pad x, Mellow to bite: how hard the tine swings past the pickup (the
  pickup's distance, the voicing). Mellow: nearly pure fundamental; bite:
  the bark of the pickup folding the swing, and past the middle a blend
  toward a reed pickup.
- Pad y, Dry to tremolo: the suitcase's stereo vibrato depth (the two
  speakers' levels swinging in antiphase), at the suitcase's classic rate,
  3.8 Hz.
- Tone (k1): the preamp's bass and treble (shelves at 200 Hz and 2.5 kHz).
- Pedal (k2): how far the sustain rail lifts the damper felts off the
  tines (see "The Pedal"). It replaced Tremolo speed (1.2 to 8.4 Hz).
- Amp (k3): the tube amp's drive.

## Reference

jRhodes3d (Jeff Learman's 1977 Rhodes Mark I Stage 73), mono, full length,
five velocity layers, every fourth white key F1 to C7:
<https://github.com/sfzinstruments/jlearman.jRhodes3d>. Licence: the
samples are CC BY-NC 4.0 (the author offers commercial licences on
request); control files CC0. Used here only as a measurement on the local
disk (`artifacts/electric-piano-reference/`, git-ignored, fetched by a
script); nothing from it is in the repository or any build. **This licence
is not on the brief's list (CC0, CC BY, public domain); it was the only
dry multi-layer Rhodes found. Only measured numbers (rates, ratios, level
differences between layers of the same key) come from it.** If that is not
acceptable, the author's address is in the set's LICENSE.

The recording is straight from the harp connector but with the author's EQ
("treble boost and low-mid scoop") and noise removal. So: absolute spectra
are not the instrument; differences between layers of one key, decay rates,
frequency ratios and the time course are. The EQ was estimated jointly with
the pickup (below) and came out as a scoop of 2-4 dB at 120-500 Hz and a
fall of 5-13 dB from 4 to 16 kHz relative to 1 kHz (the latter is the coil's
own roll-off plus his boost; they cannot be separated).

Layer velocities (the set's map): layer 5 (soft) MIDI 1-47, 4 48-72,
3 73-95, 2 96-111, 1 112-127. The laptop keyboard's 0.7 is MIDI 89: layer 3.

## Where each number comes from (second pass)

The jRhodes3d recordings are CC BY-NC, which the coordinator cannot clear;
the owner decides. Each constant of the voice, and what it rests on:

| constant | value | rests on |
|---|---|---|
| pickup output is the coil's voltage, dPhi/dt | (engine, `output: emf`) | physics (Faraday's law; Shear 2011 eq. 2.5) |
| pickup curve, flux of a tine passing a pole, 1/(1+z^2) | form | physics (Shear 2011 §2.2: harmonic distortion from the pickup, voicing by the tine's offset from the pole axis; Pfeifle DAFx-17: the tine moves almost sinusoidally, the distortion is the pickup's) |
| rest offset of the tine from the pole axis | 0.5 widths | NC recordings alone (fit) |
| rest voicing: the swing x0.6 of the fit | 0.6 | the owner's design ("round, smooth tines"; instrument-lab `suite_keys`: mf h2 under -16 dB). The 1977 set was voiced barker (mf h2 -8.8); a Rhodes is voiced by the tine's distance from the pickup, so a smoother rest is a voicing, not a different instrument |
| swing per key A(key), 0.021 / 0.04 / 0.12 nepers per key | fitted | NC recordings alone (fit) |
| swing per velocity, exp(2.8 (v - 0.66)) | fitted | NC recordings alone (fit) |
| tine decay, 27.3 f0 / Q dB/s | Q 949 (Eb2), 731 (Eb3), 1040-1520 (B3-Eb4), 2175 (Eb5), 1761 (Eb6) | published: Shear 2011, Tables 2.1 and 5.1 (a 1974 Mark I) |
| per-key decay scatter | +-16 % by key_hash | published: the spread of adjacent keys' Q in Shear's Table 5.1 |
| second bending mode | 7.11 x f0 | published: Gabrielli et al., JASA 148 (2020), SLDV on an F1 tine, as cited by Sonderbo (AAU 2024); the NC set agrees (7.1-7.5) |
| third bending mode | 20.25 x f0 | published: same source; NC set 19.4-21.5 |
| second and third mode levels and decays (0.0022, 0.00015 of the swing; 100 and ~300 dB/s) | fitted | NC recordings alone |
| component at 2.3-2.55 x f0 | 0.003 of the swing, 40 dB/s | NC recordings alone (source unidentified) |
| hammer noise level and band | fitted | NC recordings alone (and judgement above 4 kHz, where the set's EQ is unknown) |
| coil/cable lowpass 5 kHz | judgement | estimate: the fitted recording EQ falls 5-13 dB from 4 to 16 kHz, coil plus the author's EQ, not separable |
| key evenness gain | fitted to the voice | the model's own output (no recording) |
| no chorus in the voice | mix 0 | physics: a suitcase Rhodes has none |
| key-up damper rate | the Release control, unchanged | no source; see the damper below |

So: the form of everything (pickup physics, one decaying tine, its two
bending modes at the published ratios, the decay) stands without the NC
set. What rests on it alone is the pickup's voicing and how far the tine
swings per key and velocity (how much bark, where), the levels of the
strike's modes, the 2.5x component and the hammer noise. Without the set
those would have to come from another recording (a Rhodes with a clear
licence) or from a measured pickup field (Shear's Figure 2.5 shows the
harmonics against the tine's offset at 196 Hz, as a figure only).

The decay changed in this pass from the NC fit (D4 3.4 dB/s) to Shear's
published Q (D4 6.9 dB/s, 5.7 as rendered with its scatter): the two
instruments differ by up to 2x in the middle (1977 Stage 73 vs 1974
Mark I); the published one is used.

## How it is measured

Harness `rust/native-audio/examples/suite_live.rs` (any suite id through the
live app path: `Host::interactive`, the controls through the app's own
`SoundAction::Controls`, notes as MIDI packets, the host's capture).
Variants keep the id (seeds match): `app`, `norev` (no environment), `dry`
(no attitude, no environment), `bare` (dry, bus input 20 dB down so the bus
compressor never acts). Analysis scripts (numpy) in
`$NOTE_SCRATCH/tmp-inst/scripts/` (`ana.py`, `ep_char.py`,
`ep_decay.py`, `ep_pickup_alt.py`, `bands_cmp.py`, `levels.py`,
`clicks.py`, `ladder.py`). Every measure is aligned on the note's onset
(first sample at 1 % of the peak). Partial levels: complex demodulation,
Hann window of 6-8 periods and at least 25 ms. Decay slopes: least squares
over 0.3-3.0 s (at least 2 s, so a slow beat is not read as decay); the
residual's spread is reported as "beat".

## What was wrong, worst first, and the cause

### 1. No bark growth, and no third harmonic at the keyboard's velocity

D4, second harmonic re the fundamental, 0.12-0.25 s:

| | soft (L5 / v 0.19) | keyboard (L3 / v 0.7) | hard (L1 / v 0.94) |
|---|---|---|---|
| Rhodes | -21 | -8.8 | +5.6 |
| before | -26 | -21 | -18 |
| after | -28 | -14 | +1.1 |

Third harmonic at v 0.7: Rhodes -12, before -54 (gone), after -10.

Cause, two parts. (a) The pickup curve `1 / (1 + z^2)` at `z = u - offset`
has no third-order term at offset 1 (its third derivative is zero there)
and no second-order term at offset 0.577. The definition's offset,
`lerp(1.2, 0.5, pad_x) * lerp(0.9, 1.15, pitch_t)`, sat at 1.0 at the
resting pad, so the third harmonic was missing, and the pad's travel passed
through both nulls. (b) The swing into the pickup was 0.3-0.5 pickup widths
at every velocity and key, where the curve is nearly linear, and the
loudness with velocity came from a gain after the pickup instead.

What the Rhodes does: fitting the pickup to all 65 recordings (one offset
for the instrument, one swing per key and layer, the recording EQ as a
smooth curve; 5.4 dB rms over harmonics 2-6) gives offset 0.5 and swings
that grow about 2.8 nepers per unit velocity (16x from soft to hard) and
shrink up the keyboard (1.4 widths at F1, 1.0 at A2, 0.5 at D4, 0.18 at E5,
0.05 at G6 for layer 3). The fit is clearly better with the coil's voltage
(the flux's rate of change) than with the flux: with the flux the recording
EQ has to be a 35 dB fall to 16 kHz; with the voltage it is the scoop the
author describes.

### 2. The coil's voltage, not the flux

A magnetic pickup delivers `dPhi/dt`: harmonic k arrives k times stronger
and a swing `a` at `f` arrives in proportion to `a f`. The engine took the
flux. With the voltage, the long bass tine's wide slow swing and the short
treble tine's narrow fast one come out at similar levels, which is how the
real harp is even across the keyboard.

### 3. The tine decayed by drawn envelopes, at the wrong rate, and beat

Fundamental decay, dB/s, 0.3-3 s, soft (Rhodes layer 5 / v 0.35):

| key | F1 | A2 | D3 | D4 | B4 | E5 | D6 | G6 |
|---|---|---|---|---|---|---|---|---|
| Rhodes | -1.8 | -1.8 | -2.5 | -3.1 | -4.4 | -10.5 | -6.8 | -14.4 |
| before | -2.8 | -2.7 | -7.6 | -7.2 | -5.6 | -9.0 | -8.4 | -9.0 |
| after | -1.4 | -1.6 | -2.1 | -3.4 | -5.0 | -6.3 | -9.2 | -17.7 |

Residual of the fit (the beat): Rhodes 0.0-0.2 dB, before 0.8-3.0, after
0.0-0.2. Harmonics k now fall about k times the fundamental's rate, as they
do on the Rhodes (D4: 3.1 / 6.4 / 9.8 Rhodes, 3.4 / 7.4 / 10.6 after).

Cause: the voice summed a "tone" sine, an FM carrier at the same pitch and
a "tonebar" sine detuned 0.5-1.4 cents, each with three hand-drawn stages
(a bloom at 150-270 ms, then two slopes). Nothing in the recordings shows a
unison partner (no beating, the fundamental peaks at 15-30 ms on soft
notes). The beating also came from the voice's chorus (problem 5).

Now the tine is one sine with one exponential decay per key (fitted:
1.8 dB/s to A2, x1.04 per semitone above, x1.16 per semitone above E6),
struck at a swing set by the key and the velocity. The bloom is now the
physical one: at a hard strike the pickup folds the fundamental, and as
the tine settles the fold relaxes and the fundamental rises (bass at v 0.7
peaks at 1.3-2.8 s, as the Rhodes's layer 3 does at 0.5-2.4 s).

### 4. A 4 kHz ping that lasted half a second

D4 at v 0.7, the 2.8-5.7 kHz band was +31 dB over the Rhodes in 30-150 ms
and +23 dB in 150-500 ms (bands normalised on each sound's total in
150-500 ms). Cause: an FM modulator at 14.02x the note (the DX7 tine
recipe), whose sidebands sat at 13-15x and decayed over 0.5 s. The Rhodes
has no such component. Its strike shows the tine's own bending modes
through the pickup: a second mode at 7.1-7.5x (6.3-6.5x at the top), -20 to
-45 dB, gone in 100-300 ms, a third near 20x, and a component at 2.2-2.6x
whose source the recordings cannot name (the tonebar's own mode is the
likeliest). Now: the FM source plays the third mode (index 0.001: no FM),
the bell the second, the tonebar slot the 2.5x component, each at the
measured level and decay, all before the pickup, so the pickup mixes them
with the fundamental as the real one does.

### 5. A chorus in the voice

A modulated 11 ms delay at mix 0.28 in the voice chain swung each
partial's level by up to +-2.5 dB at 0.38 Hz (a moving comb). A suitcase
Rhodes has no chorus. Mix set to 0 (the block stays; the format requires
it). If the owner wants that shimmer it is one number.

### 6. The key up was a fade of the speaker, not a damper on the tine

Before: the output envelope faded after the pickup, every partial
together. Now (engine) the envelope moves the tine before the pickup, so
the bark falls faster than the fundamental: 25 ms after the key up, D4 at
v 0.7: fundamental -2 to -7 dB, second harmonic -15 dB (before -6 and -6).
The release time is unchanged (the Release control); there is no release
recording in the reference to fit it to.

### 7. The strike clicked once the pickup was physical

With the voltage pickup, the voice's exponential onset (from -80 dB to
full in 2 ms) gave the tine a velocity ten times its own at the end of the
rise: a click (>10 kHz in the first 30 ms: -42 dB re the whole on B1; the
Rhodes -71). The onset is now the hammer's contact, a raised cosine over
the attack time (2 ms) on the tine: -67 dB.

## What changed

Engine (`rust/dsp/src/rhodes.rs`, `rust/instrument/src/compile/tine.rs`,
schema): the pickup shaper's `"output": "emf"` (default `"flux"`, so the old
`rhodes`/`wurlitzer` definitions and the parity tests are bit-identical);
with it the envelope acts on the tine and its onset is a raised cosine. The
cost is a subtraction and a multiplication per sample; no allocation.

Definition (`rust/instrument/suite/note-electric-piano.json`): the voice
written from the fit above (written by
`$NOTE_SCRATCH/tmp-inst/scripts/ep_build.py`; the long expressions
are the fitted laws, repeated because values cannot be expressions):

- swing `A(key) * exp(2.8 (v - 0.66)) * 3^(pad_x - 0.3)`, `A` 1.0 at A2,
  rising 0.021 nepers a semitone below, falling 0.04 above and 0.12 above
  E5; offset 0.5; reed blend unchanged;
- one tine decay per key; second mode, third mode and the 2.5x component
  at their measured ratios, levels and decays; the hammer noise scaled
  against the swing so the strike's spray is right in the treble without
  flooding the bass;
- a fixed coil/cable lowpass at 5 kHz (it had followed velocity, a mask
  for the missing bark); after the pickup a gain that evens the keys
  (+-1 dB from F1 to G6 in the first 300 ms at v 0.7; G7 -1.4);
- chorus mix 0.

Level at v 0.7 through the app is within 1-2 dB of before. The velocity
range (soft 0.35 to hard 1.0) is 13.6 dB (before 16.1).

## Controls, measured (chord D3 A3 D4 F4, v 0.7, app path)

- Mellow to bite: centroid 252 to 471 Hz, smooth and monotonic (before
  226 to 245 Hz: nearly dead).
- Dry to tremolo: L/R swing 1.6 to 26.8 dB, smooth (unchanged).
- Tone: steady, monotonic (centroid +10 %; shelves +-5 dB at 2.5 kHz).
- Tremolo speed: no level change; rate as its readout.
- Amp: centroid +18 %, level +0.3 dB.
No control refuses 0 or 1.

## The room (environment), separated

App minus no-environment, D4 and A2 at v 0.7: the room adds 16-18 dB in
the 2-4 kHz bands at 30-150 ms (the strike's spray smeared into the
reflections) and 1-3 dB at 250-500 Hz; at 63 Hz it takes 0.7-4 dB away (its
`low_cut` of 140 Hz). The shared reverb is being reworked elsewhere; nothing
changed here.

## Tests

`rust/instrument/tests/stock_electric_piano.rs`: the bark grows with
velocity (>18 dB, was 7.7), the third harmonic at rest (> -22, was -54),
one decay without beating (D4 soft -2.0 to -4.5 dB/s, residual < 0.5 dB),
no strike click, the key up darkens, keys even within 2.5 dB, Mellow to
bite raises the bark at every step (>10 dB end to end).

## Open

1. The bass's first 30 ms is 7-12 dB brighter than the Rhodes above 5 kHz
   at B1-A2 (the fold-over at a 1.4-width swing); the treble's strike spray
   above 10 kHz is 3-17 dB short at B4-G6. Above 4 kHz the reference's EQ
   is unknown, so neither is a settled fault.
2. One pickup offset for every key. The Rhodes's keys scatter (B1 sits
   near the second-harmonic null: its h2 is 25 dB under the fit). A small
   per-key scatter (`key_hash`) would be truer; not done without a second
   instrument to tell scatter from this one's voicing.
3. The damper's rate. No release recordings; the felt rate is still the
   Release control's (about 200-300 dB/s on the tine).
4. The 2.2-2.6x component's source is not identified.
5. The reference licence (above).

## Second pass: the rest voicing

The first pass made the rest (pad x 0.3, v 0.7) as barky as the 1977 set
(D4 h2 -14 dB re h1), which broke instrument-lab's
`the_electric_piano_barks_with_velocity_and_turns_reedy_along_the_pad`
("smooth at rest": mf h2 under -16, measured -12.8). That test is the
owner's description of the instrument, and the bark at rest rests on the
NC fit alone, so the swing is scaled x0.6 everywhere (the pickup moved a
little away, as a technician voices it), the level after the pickup
raised to match (+4.4 dB, held at the format's limit of 4 above C7).
D4 at v 0.35 / 0.7 / 1.0: h2 -33 / -23 / -10 dB re h1, h3 -42 / -25 / -9
(the bark still grows 23 dB soft to hard; the Rhodes's 27). Level at
v 0.7 through the app: -20.2 to -22.8 dB from F1 to G6, as before.
`stock_electric_piano.rs`'s third-harmonic test now guards the null
itself (h3 within 35 dB at 0.7, 15 dB at 1.0; the null read -54).

## 1977

**The rest sound.** A suitcase Rhodes as a 1977 session had it: the
stereo tremolo gently on (depth 0.35 at 3.8 Hz), the tines a little worn
and uneven from key to key, round at the keyboard's 0.7 and barking only
when dug in, its two speakers miked in a small wooden room, onto 2-inch
tape at 15 ips. That is the definition's description.

**What changed:**

- **The tines uneven from key to key.** A worn instrument's tines sit at
  slightly different distances from their pickups (the technician's
  voicing drifts, tines get bent back): each key's pickup drive is scaled
  by `lerp(0.88, 1.12, 1 - 2 |key_hash - 0.5|)`, fixed per key (the tent
  of the key's hash, uncorrelated with the hash that already scatters each
  key's decay), on top of the strike-to-strike 6 %. Measured on the dry
  voice at 0.7, C3 to B4, the second harmonic re the first over 20-120 ms:
  new minus old -1.7 to +1.4 dB per key (sd 0.9 dB); the bark's growth
  with velocity, the null and the smooth rest are untouched
  (`stock_electric_piano.rs`, instrument-lab's `suite_keys`, passing).
- The rest controls stay: Mellow to bite 0.3, tremolo 0.35, Tone 0.55,
  speed 0.6 (3.8 Hz), Amp 0.35.
- Attitude "Suitcase amp on two-inch tape" in place of "Suitcase amp on
  tape": the suitcase's tone controls, amp, tremolo and speakers as they
  were, then the console's transformer stage (4 dB), the levelling amp
  (now before the tape), the 15 ips tape (wow 0.07 -> 0.03 %, flutter 0.03
  -> 0.02 %, hiss -82 -> -86, age 0.3 -> 0.1, bump +1.5 dB at 55 Hz, flat
  to 18 kHz, oxide saturating at -6 dBFS, about 15 dB over its loudest
  level into it).
- Environment renamed "Small wooden room" (unchanged values).

**Before and after, at rest** (`suite_live`, app path):

| | LUFS | peak dBFS | crest dB | centroid Hz | octaves 125 / 250 / 500 / 1k / 2k re total |
|---|---|---|---|---|---|
| first note D4 0.7, before | -30.0 | -22.3 | 12.3 | 296 | -46 -0 -24 -27 -47 |
| first note D4 0.7, after | -30.0 | -22.5 | 12.1 | 296 | -46 -0 -24 -27 -47 |
| D3 A3 D4 F4, before | -25.7 | -14.3 | 16.0 | 238 | -5 -2 -17 -28 -46 |
| D3 A3 D4 F4, after | -25.8 | -15.8 | 14.7 | 242 | -6 -1 -17 -27 -46 |
| phrase, before | -25.4 | -12.5 | 15.4 | 291 | -7 -3 -6 -17 -35 |
| phrase, after | -25.4 | -13.6 | 14.4 | 292 | -7 -3 -6 -17 -35 |

Each new stage on the phrase: the tape's saturation 0.4 dB off the peaks,
the console stage 0.3 dB; the rest of the 1 dB is the levelling amp now
ahead of the tape. The balance does not move.

**In plain words.** The same suitcase, gently swinging; what is gone is
the cassette's wobble and hiss. Played up and down the keys, some notes
bark a little more than their neighbours, as a real one does.

## The Pedal

**What it is.** A Rhodes has a sustain pedal: its rail lifts every damper
felt off its tine. Without it each note stops at the key up, which on the
laptop keyboard (short taps at one velocity) makes the instrument feel
clipped. The Pedal knob (k2) replaced Tremolo speed: the tremolo's depth
stays on the pad's vertical axis and its speed is fixed at 3.8 Hz (the
rate the knob's rest gave before, the suitcase's classic slow swing).

**The model (the tine voice, `rust/dsp/src/rhodes.rs`).** Built as the
Piano's Pedal is (`resonator_piano::felt_grip`, now
`felt_grip_at` with the felt's sizes as arguments), for a tine:

- At the key up the felt either lands (the Pedal at 0: the release fade as
  before, the key up darkening as the felt stops the tine; bit for bit the
  old voice) or stands `lift` x 2 mm off the tine (`TINE_RISE_MM`, the
  damper arm's travel, [I]). A raised felt grips only while the tine's
  swing reaches into it (a felt pressed x deep grips as x / 0.6 mm,
  `TINE_GRIP_MM`, [I]), averaged over a cycle: the felt takes energy at
  that share of the full damper's rate (the release fade's rate).
- The tine's swing at the felt: 1.2 mm at C4 at velocity 1 (`TINE_MM_C4`,
  [I]), 0.7 times per octave up, in proportion to the velocity, then its
  own decay (the tone's level since the strike) and what the felt has
  taken, re-read every 64 frames. So part way up the felt grazes: a loud
  tine is damped until its swing falls to the felt's height and rings on
  there at its own decay. At 1 the tine rings free, as long as it rings
  held.
- The sources ring to the tine's own end (its tone's -80 dB) instead of
  stopping after the release; once the felt has taken the tine to -80 dB
  they stop.
- **A MIDI sustain pedal** works too, the greater lift winning. While it
  is down every felt is held off (the player's MIDI model also holds the
  key ups, so held notes stay held); a note already let go and still
  sounding is caught (its felt lifts again; what it took stays taken);
  when the pedal comes up the felts land again at the knob's height.
- **Restruck keys do not pile up.** The player's voice control retires a
  key's earlier voice when the key is struck again: D4 struck ten times a
  second for six seconds at full pedal held 6 renderer voices at most (the
  ringing one and those just retired), none refused and no release tail
  cut. No folding was needed (the Piano needed it because its restruck
  string is one physical string sounding on).

**The knob's curve.** The knob's value is not the felt's height: the
height is a piecewise-linear curve of the knob (in the definition,
`envelope.lift`), spread so the released level moves by about equal steps
along the knob, from the app path's own measurement (a D3 at 0.7 tapped,
struck again while it sounds, let go; the level 0.7-1.7 s after the last
key up). Heights at the knob's tenths: 0, 0.229, 0.242, 0.255, 0.267,
0.281, 0.302, 0.334, 0.388, 0.542, 1. The released level, dB: -87.5,
-84.0, -80.8, -77.0, -73.3, -69.7, -66.3, -62.8, -59.3, -54.2, -52.3
(steps 1.9 to 5.1 dB, mean 3.5).

**Rest: 0.3, a light pedal.** A songwriter tapping chords on the laptop
keyboard holds each for a fraction of a second; at 0 a tapped chord falls
20 dB in 0.28 s, which reads as clipped. At 0.3 it falls 20 dB in 0.56 s
and 40 dB in 0.78 s: the tap rings on and bleeds a little into the next
chord, but a change of chord stays clean (at 0.4, 0.66 s, the bleed
starts to blur quick changes). The phrase at rest is 0.6 dB louder than
at 0 (-24.8 against -25.4 LUFS); the trim was left.

**Tests.** native-audio `stock_electric_piano_pedal_knob.rs`:
`the_electric_pianos_pedal_works_from_exactly_0_to_exactly_1_and_lengthens_the_release`
(every tenth accepted through the app's command path, never shorter as it
rises, 0 to 1 over 15 dB, no tenth more than twice the mean step),
`the_sustain_pedal_catches_a_released_tine` (damped -87.5, caught -61.7,
free -52.3 dB), `a_restruck_tine_holds_one_voice`; instrument-lab
`electric_piano_pedal.rs` (120 repeats and 60 chords at full pedal:
nothing refused, the peak within 1.5 dB of one strike's, finite, silent 8
s after). The damper's own tests (the key up darkens; the felt thumps
without a click) are read at the Pedal's 0, where the felt lands fully;
the tremolo test reads the fixed 3.8 Hz.

## The Pedal's cut-off (fixed 2026-11-12)

**What was wrong.** The owner: "a harsh cut off with the electric piano
pedal. moving the knob up just makes it more sustained with a harder cut
off at around the same length of time." The voice itself rang on under the
raised felt, but the tine's logical voice controller
(`note_core::rhodes_control`, through `audio-control/src/rhodes.rs`) set
its cleanup timer from the key up's release fade, as for a damped note:
the key up + the heard release (about 0.3 s at rest) + 0.25 s. When it
fired the host cleaned the voice and the ringing tine stopped dead. App
path, D4/C4 at 0.7 held 1 s, Pedal 1: 9.8 dB in 10 ms from -31 dBFS, 0.59 s
after the key up; Pedal 0.5 the same step from -44 dBFS; Pedal 0.3 from
-54 dBFS. The higher the knob, the louder the note when the timer cut it,
so the harder the cut. The tine voice also never reported its own end, and
past its tone's last stage it held that level (the stages are drawn for a
held note), so even without the timer it would have ended with a step at
its tone's -80 dB.

**What changed.**
- The tine rings out by itself (`rust/dsp/src/rhodes.rs`). Under a raised
  (or sustain-held) felt it keeps decaying past its tone's last stage at
  that stage's rate; once its own decay and what the felt took bring its
  swing to -100 dB of its strike (`RUNG_OUT`; through the pickup and amp,
  which squeeze the strike, that is under -78 dB of the note's loudest) it
  fades a further 80 dB over 0.1 s, its sources stop, and the voice
  reports its end (`VoiceState::source_ended`, set in `dsp/src/lib.rs`);
  the host cleans it then, as it cleans a Piano voice.
- The controller's cleanup timer is only a backstop for such a note
  (`audio-control`): a tine whose felt the Pedal raises
  (`TineProfile::ring_seconds`) waits at least as long as it can ring.
  At Pedal 0 nothing changed (the felt lands; the release fade and the
  timer as before).
- A key struck again strikes the same tine: an earlier note of it still
  ringing past its key up on the same bus fades out (80 dB in 30 ms) under
  the new strike (`State::restruck`). Before, the cut-off was what kept
  fast repeats at full pedal down to a few voices; now this does (D4 ten
  times a second at full pedal: one renderer voice, nothing refused, no
  release tail stopped).

**After** (same renders): with the felt raised (Pedal 0.3 to 1) no 10 ms
window falls more than 2.1 dB below the one before anywhere in C4's or
C6's tail (at 0 the felt's landing is as before); C4 at Pedal 1 rings
under -60 dBFS at 5.8 s and reaches -100 dBFS at 12.4 s; at 0.5, 1.4 s and
4.3 s; at 0, unchanged (0.26 s and 2.05 s). The Pedal knob's tenths
(native-audio's D3 measure, 0.7-1.7 s after the last key up) now run
-87.5 to -29.1 dB in steps of 2.3 to 9.6 dB (before, the cut made the top
half read the room's tail). The rest (0.3) rings longer than the "Rest"
paragraph above measured, which was read with the cut in place.

**Left as it is.** On low keys (E2) a dip of 5-7 dB around -74 dBFS (some
53 dB under the note's peak) remains in the app path at every Pedal
height, at the same level whatever the velocity: the attitude's
saturation blocks raise their DC blocker's corner from 8 to 80 Hz once
their input has been under -70 dBFS for 5 ms (`dsp/src/chain/saturation.rs`,
"No thump after the music"), which takes the 82 Hz fundamental down. It is
shared by every instrument and not part of this fix.

**Tests.** instrument `stock_electric_piano.rs`
`a_released_note_rings_out_under_the_pedal_without_a_step` (the voice
alone: at Pedal 0.5 and 1 it rings, reports its own end, fades from under
-70 dB and ends under -90 dB, no 10 ms step over 6 dB above -70 dB; at 0
the quick damped fade); instrument-lab `electric_piano_pedal.rs`
`a_released_note_never_stops_with_a_step_at_any_pedal` (the app path at
Pedal 0, 0.3, 0.5, 0.8 and 1: no step over 4 dB above -70 dBFS, the tail
reaches -100 dBFS). Both fail on the old code. Renders:
`rust/instrument-lab/examples/ep_release_tail.rs` (the tail table, and
`dump` for the other instruments' before/after byte comparison).

### Velocity and the front of the note (2026-11-13)

Measured with `instrument-lab`'s `attack` (the measure is defined there
and in docs/instruments/analog-synth.md, "Velocity and the front of the
note"): one note held through the app's engine path; front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB, at
velocity 127, 96, 64, 32 and the computer keys' 0.7.

Unchanged: the tine strike already follows velocity. C4: 127 1.2 / 1.9 /
738 / -20.2; 96 1.4 / 49 / 498 / -22.5; 64 1.8 / 56 / 402 / -27.3; 32 1.9
/ 56 / 365 / -33.3; keys 1.5 / 55 / 470 / -23.4. C6: 2229 -> 1433 Hz from
127 to 32 (keys 1910), the front 9.8 -> 8.6 dB. Not too hard at rest:
round at 0.7, the bark only when dug in. (The rise reads 2 ms at 127 where
the tine's strike is the loudest moment of the first 150 ms, 50 ms below
it where the note's bloom is.)
