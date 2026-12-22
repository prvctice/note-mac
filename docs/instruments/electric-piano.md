# Electric piano (`note-electric-piano`)

A suitcase electric piano (a Rhodes suitcase), worn, as if in a basement:
tines that sing and bloom, a damper thump, a bark that grows as you dig in and
turns reedy as you push it, the suitcase preamp, tube amp and stereo tremolo.
Definition:
[note-electric-piano.json](../../rust/instrument/suite/note-electric-piano.json).

## Controls

- Pad x, **Mellow to bite** (rest 0.3): how hard the tine swings past the
  pickup (x0.72 to x2.2). Mellow is nearly pure fundamental; bite is the bark
  of the pickup folding the swing, and from 0.45 a blend toward a reed
  (Wurlitzer) pickup. It also opens the filters and adds 4 dB of amp drive.
- Pad y, **Dry to tremolo** (rest 0.35): the suitcase's stereo vibrato depth
  (the two speakers swinging in antiphase). Its rate rises a little with
  depth, 3.05 to the suitcase's classic 3.8 Hz.
- **Tone** (k1, rest 0.55): the preamp's bass and treble (shelves at 200 Hz,
  +3 to -2 dB, and 2.5 kHz, -6 to +5 dB).
- **Pedal** (k2, rest 0.3): how far the sustain rail lifts the damper felts
  off the tines (see "The Pedal").
- **Amp** (k3, rest 0.35): the tube amp's drive, 2 to 28 dB.

Old songs open at pad (0.3, 0.69) for Rhodes, (0.45, 0.88) for Soul Suitcase
and (0.85, 0.2) for Wurlitzer, with the Pedal at rest.

## Reference

jRhodes3d (Jeff Learman's 1977 Rhodes Mark I Stage 73), mono, full length,
five velocity layers, every fourth white key F1 to C7:
<https://github.com/sfzinstruments/jlearman.jRhodes3d>. License: the
samples are CC BY-NC 4.0 (the author offers commercial licenses on
request); control files CC0. Used here only as a measurement on the local
disk (`artifacts/electric-piano-reference/`, git-ignored, fetched by a
script); nothing from it is in the repository or any build. **This license
is not one NOTE accepts for material it ships (CC0, CC BY, public domain);
it was the only dry multi-layer Rhodes found. Only measured numbers (rates, ratios, level
differences between layers of the same key) come from it.** If that is not
acceptable, the author's address is in the set's LICENSE.

The recording is straight from the harp connector but with the author's EQ
("treble boost and low-mid scoop") and noise removal. So: absolute spectra
are not the instrument; differences between layers of one key, decay rates,
frequency ratios and the time course are. The EQ was estimated jointly with
the pickup (below) and came out as a scoop of 2-4 dB at 120-500 Hz and a
fall of 5-13 dB from 4 to 16 kHz relative to 1 kHz (the latter is the coil's
own roll-off plus the author's boost; they cannot be separated).

Layer velocities (the set's map): layer 5 (soft) MIDI 1-47, 4 48-72,
3 73-95, 2 96-111, 1 112-127. The laptop keyboard's 0.7 is MIDI 89: layer 3.

## Where each number comes from

The jRhodes3d recordings are CC BY-NC. Each constant of the voice, and what it rests on:

| constant | value | rests on |
|---|---|---|
| pickup output is the coil's voltage, dPhi/dt | (engine, `output: emf`) | physics (Faraday's law; Shear 2011 eq. 2.5) |
| pickup curve, flux of a tine passing a pole, 1/(1+z^2) | form | physics (Shear 2011 §2.2: harmonic distortion from the pickup, voicing by the tine's offset from the pole axis; Pfeifle DAFx-17: the tine moves almost sinusoidally, the distortion is the pickup's) |
| rest offset of the tine from the pole axis | 0.5 widths | NC recordings alone (fit) |
| rest voicing: the swing x0.6 of the fit | 0.6 | the instrument's character, round and smooth at rest (instrument-lab `suite_keys`: mf h2 under -16 dB). The 1977 set was voiced barker (mf h2 -8.8); a Rhodes is voiced by the tine's distance from the pickup, so a smoother rest is a voicing, not a different instrument |
| swing per key A(key), 0.021 / 0.04 / 0.12 nepers per key | fitted | NC recordings alone (fit) |
| swing per velocity, exp(2.8 (v - 0.66)) | fitted | NC recordings alone (fit) |
| tine decay, 27.3 f0 / Q dB/s | Q 949 (Eb2), 731 (Eb3), 1040-1520 (B3-Eb4), 2175 (Eb5), 1761 (Eb6) | published: Shear 2011, Tables 2.1 and 5.1 (a 1974 Mark I) |
| per-key decay scatter | +-16 % by key_hash | published: the spread of adjacent keys' Q in Shear's Table 5.1 |
| second bending mode | 7.11 x f0 | published: Gabrielli et al., JASA 148 (2020), SLDV on an F1 tine, as cited by Sonderbo (AAU 2024); the NC set agrees (7.1-7.5) |
| third bending mode | 20.25 x f0 | published: same source; NC set 19.4-21.5 |
| second and third mode levels and decays (0.0022, 0.00015 of the swing; 100 and ~300 dB/s) | fitted | NC recordings alone |
| component at 2.3-2.55 x f0 | 0.003 of the swing, 40 dB/s | NC recordings alone (source unidentified) |
| hammer noise level and band | fitted | NC recordings alone (and judgment above 4 kHz, where the set's EQ is unknown) |
| coil/cable lowpass, (2900 + 3800 v^2) Hz scaled by pad x (about 4.8 kHz at rest, v 0.7), plus 8.5 kHz on the bus | judgment | estimate: the fitted recording EQ falls 5-13 dB from 4 to 16 kHz, coil plus the author's EQ, not separable |
| key evenness gain | fitted to the voice | the model's own output (no recording) |
| no chorus in the voice | mix 0 | physics: a suitcase Rhodes has none |
| key-up damper rate | the Release control, unchanged | no source; see the damper below |

So: the form of everything (pickup physics, one decaying tine, its two
bending modes at the published ratios, the decay) stands without the NC
set. What rests on it alone is the pickup's voicing and how far the tine
swings per key and velocity (how much bark, where), the levels of the
strike's modes, the 2.5x component and the hammer noise. Without the set
those would have to come from another recording (a Rhodes with a clear
license) or from a measured pickup field (Shear's Figure 2.5 shows the
harmonics against the tine's offset at 196 Hz, as a figure only).

The decay uses Shear's published Q (D4 6.9 dB/s, 5.7 as rendered with its
scatter), not a fit to the recordings (D4 3.4 dB/s): the two instruments, a
1977 Stage 73 and a 1974 Mark I, differ by up to 2x in the middle.

## How it is measured

Harness `rust/native-audio/examples/suite_live.rs` (any suite id through the
live app path: `Host::interactive`, the controls through the app's own
`SoundAction::Controls`, notes as MIDI packets, the host's capture).
Variants keep the id (seeds match): `app`, `norev` (no environment), `dry`
(no attitude, no environment), `bare` (dry, bus input 20 dB down so the bus
compressor never acts).
Every measure is aligned on the note's onset
(first sample at 1 % of the peak). Partial levels: complex demodulation,
Hann window of 6-8 periods and at least 25 ms. Decay slopes: least squares
over 0.3-3.0 s (at least 2 s, so a slow beat is not read as decay); the
residual's spread is reported as "beat".

## How the voice works, and what was rejected

### Bark growth and the third harmonic

D4, second harmonic re the fundamental, 0.12-0.25 s (the voice's swing as
fitted to the recordings, before the smoother rest voicing below):

| | soft (L5 / v 0.19) | keyboard (L3 / v 0.7) | hard (L1 / v 0.94) |
|---|---|---|---|
| Rhodes | -21 | -8.8 | +5.6 |
| fitted voice | -28 | -14 | +1.1 |

Third harmonic at v 0.7: Rhodes -12, voice -10.

The pickup curve `1 / (1 + z^2)` at `z = u - offset` has no third-order term
at offset 1 and no second-order term at offset 0.577, so the offset must not
sit at or travel through either; it is fixed at 0.5. The swing into the pickup
has to be large enough to be nonlinear and has to carry the loudness with
velocity: a gain after a nearly linear pickup gives no bark. Fitting the
pickup to all 65 recordings (one offset, one swing per key and layer, the
recording EQ as a smooth curve; 5.4 dB RMS over harmonics 2-6) gives offset
0.5 and swings that grow about 2.8 nepers per unit velocity (16x from soft to
hard) and shrink up the keyboard (1.4 widths at F1, 1.0 at A2, 0.5 at D4,
0.18 at E5, 0.05 at G6 for layer 3). The fit needs the coil's voltage rather
than the flux: with the flux the recording EQ would have to fall 35 dB to
16 kHz; with the voltage it is the scoop the author describes.

### The coil's voltage

A magnetic pickup delivers `dPhi/dt`: harmonic k arrives k times stronger and
a swing `a` at `f` arrives in proportion to `a f`. So the long bass tine's
wide slow swing and the short treble tine's narrow fast one come out at
similar levels, which is how the harp is even across the keyboard. The pickup
shaper's `"output": "emf"` does this (the default `"flux"` keeps the old
`rhodes` and `wurlitzer` definitions bit for bit). With it the envelope acts
on the tine, before the pickup.

### One decaying tine

The tine is one sine with one exponential decay per key. Rejected: a tone
sine, an FM carrier and a detuned "tonebar" sine with hand-drawn stages. The
recordings show no unison partner: no beating, and soft notes peak at
15-30 ms.

Fundamental decay of the Rhodes, dB/s, 0.3-3 s, soft:

| key | F1 | A2 | D3 | D4 | B4 | E5 | D6 | G6 |
|---|---|---|---|---|---|---|---|---|
| Rhodes | -1.8 | -1.8 | -2.5 | -3.1 | -4.4 | -10.5 | -6.8 | -14.4 |

It does not beat (fit residual 0.0-0.2 dB), and harmonic k falls about k times
as fast as the fundamental (D4: 3.1 / 6.4 / 9.8). The bloom is physical: a
hard strike folds the fundamental in the pickup, and it rises as the tine
settles (bass at v 0.7 peaks at 1.3-2.8 s; the Rhodes's layer 3 at 0.5-2.4 s).

### The strike's modes

Rejected: an FM modulator at 14.02x (the DX7 tine recipe), whose sidebands put
a 4 kHz ping 23-31 dB over the Rhodes for half a second. The strike shows the
tine's own bending modes through the pickup: a second mode at 7.1-7.5x (6.3-
6.5x at the top), -20 to -45 dB, gone in 100-300 ms; a third near 20x; and a
component at 2.2-2.6x whose source the recordings cannot name (likely the
tonebar). The voice plays these three before the pickup, so it mixes them
with the fundamental as the real one does (the FM source carries the third
mode at index 0.001: no audible FM).

### No chorus

A modulated delay in the voice chain swung each partial by up to ±2.5 dB at
0.38 Hz. A suitcase Rhodes has no chorus, so its mix is 0 (the block stays,
because the format requires it).

### The damper

The key up is a felt on the tine, not a fade of the speaker: the envelope
moves the tine before the pickup, so the bark falls faster than the
fundamental (25 ms after the key up, D4 at v 0.7: fundamental -2 to -7 dB,
second harmonic -15 dB). A second noise source starting at release gives a
muffled 220-420 Hz felt thump, and low tines ring 1.5x the release, high ones
0.75x.

### The onset

With a voltage pickup, an exponential onset gives the tine a velocity ten
times its own at the end of the rise, a click (above 10 kHz in the first
30 ms: -42 dB re the whole on B1; the Rhodes -71). The onset is the hammer's
contact, a raised cosine over 2 ms: -67 dB.

### Tremolo

The `tremolo` block (`rust/dsp/src/chain/tremolo.rs`) is the suitcase's linear
law: `gL = 1 - d(1+m)/2`, `gR = 1 - d(1 - c m)/2`. At `spread` 1 the sum is
constant, so the mono sum does not pulse (an equal-power pan's does, at twice
the rate). `shape` rounds the sine toward a square, RMS makeup holds each
channel's loudness as depth rises, and the rate glides phase-continuously.

## Controls, measured (chord D3 A3 D4 F4, v 0.7, app path)

- Mellow to bite: centroid 252 to 471 Hz, smooth and monotonic.
- Dry to tremolo: left/right swing 1.6 to 26.8 dB, smooth.
- Tone: steady, monotonic (centroid +10 %).
- Amp: centroid +18 %, level +0.3 dB.

No control refuses 0 or 1.

## The room (environment), separated

App minus no-environment, D4 and A2 at v 0.7: the room adds 16-18 dB in the
2-4 kHz bands at 30-150 ms (the strike's spray smeared into the reflections)
and 1-3 dB at 250-500 Hz; at 63 Hz its low cut takes 0.7-4 dB away.

## Tests

`rust/instrument/tests/stock_electric_piano.rs`: the bark grows with
velocity (>18 dB), the third harmonic at rest (see "The rest voicing"),
one decay without beating (D4 soft -2.0 to -4.5 dB/s, residual < 0.5 dB),
no strike click, the key up darkens, keys even within 2.5 dB, Mellow to
bite raises the bark at every step (>10 dB end to end).

## Limits

1. The bass's first 30 ms is 7-12 dB brighter than the Rhodes above 5 kHz at
   B1-A2 (the fold-over at a wide swing); the treble's strike spray above
   10 kHz is 3-17 dB short at B4-G6. Above 4 kHz the reference's EQ is
   unknown, so neither is a settled fault.
2. One pickup offset for every key. The Rhodes's keys scatter (B1 sits near
   the second-harmonic null). Each key's drive varies instead (see "1977").
3. The damper's rate is the Release control's (about 200-300 dB/s on the
   tine); there are no release recordings to fit it.
4. The source of the 2.2-2.6x component is not identified.
5. The pickup's tonebar coupling is a fixed component, not two resonators
   exchanging energy.
6. The reference's license (see "Reference").

## The rest voicing

At the fitted swing the rest (pad x 0.3, v 0.7) barks as much as the 1977 set
(D4 h2 -14 dB re h1). The instrument is meant to be smooth at rest and the
bark there rests on the fit alone, so the swing is x0.6 everywhere (the pickup
moved a little away, as a technician voices it) and the level after the pickup
raised to match (+4.4 dB, held at the format's limit of 4 above C7). D4 at v
0.35 / 0.7 / 1.0: h2 -33 / -23 / -10 dB re h1, h3 -42 / -25 / -9 (the bark
grows 23 dB soft to hard; the Rhodes's 27). Level at v 0.7 through the app:
-20.2 to -22.8 dB from F1 to G6. The third-harmonic test in
`stock_electric_piano.rs` guards the null (h3 within 35 dB at 0.7, 15 dB at
1.0).

## 1977

The rest position is a suitcase Rhodes as a 1977 session had it: the tremolo
gently on, the tines a little worn and uneven, round at the keyboard's 0.7 and
barking only when dug in, the speakers miked in a small wooden room, on 2-inch
tape at 15 ips.

- **Uneven tines.** Tines sit at slightly different distances from their
  pickups, so each key's drive is scaled by
  `lerp(0.88, 1.12, 1 - 2 |key_hash - 0.5|)`, fixed per key, on top of the
  strike-to-strike 6 %. At v 0.7 from C3 to B4 the second harmonic moves -1.7
  to +1.4 dB per key (sd 0.9 dB).
- The attitude, "Suitcase amp on two-inch tape": the tone controls, amp,
  tremolo and speakers, a transformer console stage, a levelling amp, and a
  15 ips tape (wow 0.03 %, flutter 0.02 %, hiss -86, bump +1.5 dB at 55 Hz,
  flat to 18 kHz, oxide saturating at -6 dBFS, about 15 dB over its loudest
  level).

At rest (`suite_live`) the first note D4 at 0.7 is -30.0 LUFS with a 296 Hz
centroid; a mixed phrase is -25.4 LUFS with -13.6 dBFS peak. On the phrase the
tape's saturation takes 0.4 dB off the peaks and the console stage 0.3 dB.

## The Pedal

**What it is.** A Rhodes has a sustain pedal: its rail lifts every damper
felt off its tine. Without it each note stops at the key up, which on a
computer keyboard (short taps at one velocity) makes the instrument feel
clipped. The knob is the rail's height.

**The model (the tine voice, `rust/dsp/src/rhodes.rs`).** Built as the
Piano's Pedal is (`resonator_piano::felt_grip`, as
`felt_grip_at` with the felt's sizes as arguments), for a tine:

- At the key up the felt either lands (the Pedal at 0: the usual release fade, the key up darkening as the felt stops the tine; bit for bit the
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

**Rest: 0.3, a light pedal.** A player tapping chords on a computer
keyboard holds each for a fraction of a second; at 0 a tapped chord falls
20 dB in 0.28 s, which reads as clipped. At 0.3 it falls 20 dB in 0.56 s
and 40 dB in 0.78 s: the tap rings on and bleeds a little into the next
chord, but a change of chord stays clean (at 0.4, 0.66 s, the bleed
starts to blur quick changes). These tap times were measured before a
released note rang out by itself (below), so the real tail at 0.3 is longer.

**Tests.** native-audio `stock_electric_piano_pedal_knob.rs`:
`the_electric_pianos_pedal_works_from_exactly_0_to_exactly_1_and_lengthens_the_release`
(every tenth accepted through the app's command path, never shorter as it
rises, 0 to 1 over 15 dB, no tenth more than twice the mean step),
`the_sustain_pedal_catches_a_released_tine`, `a_restruck_tine_holds_one_voice`;
instrument-lab `electric_piano_pedal.rs` (120 repeats and 60 chords at full
pedal: nothing refused, the peak within 1.5 dB of one strike's, finite, silent
8 s after). The damper's own tests are read at Pedal 0, where the felt lands
fully.

## A released note rings out by itself

A raised felt leaves a released tine ringing, so no timer may stop it: a
cleanup timer set from the damped release cut it dead about 0.6 s after the
key up, harder the higher the knob (9.8 dB in 10 ms at Pedal 1).

- The tine rings out by itself (`rust/dsp/src/rhodes.rs`). Under a raised (or
  sustain-held) felt it keeps decaying past its tone's last stage at that
  stage's rate; once its swing is -100 dB of its strike (`RUNG_OUT`; under
  -78 dB of the loudest after pickup and amp) it fades a further 80 dB over
  0.1 s, its sources stop, and the voice reports its end
  (`VoiceState::source_ended`).
- The controller's cleanup timer is only a backstop: a tine whose felt the
  Pedal raises (`TineProfile::ring_seconds`) waits at least as long as it can
  ring. At Pedal 0 the release fade and timer apply as usual.
- A key struck again fades that key's earlier ringing note (80 dB in 30 ms),
  so fast repeats at full pedal hold one renderer voice, nothing refused.

With the felt raised (Pedal 0.3 to 1) no 10 ms window in C4's or C6's tail
falls more than 2.1 dB below the one before. C4 at Pedal 1 passes under -60
dBFS at 5.8 s and reaches -100 dBFS at 12.4 s; at 0.5, 1.4 s and 4.3 s; at 0,
0.26 s and 2.05 s. The knob's tenths (the D3 measure above) run -87.5 to
-29.1 dB in steps of 2.3 to 9.6 dB.

Known: on low keys (E2) a dip of 5-7 dB around -74 dBFS, about 53 dB under the
note's peak, remains at every Pedal height. The saturation blocks raise their
DC blocker's corner from 8 to 80 Hz once their input has been under -70 dBFS
for 5 ms (`rust/dsp/src/chain/saturation.rs`, "No thump after the music"),
which takes the 82 Hz fundamental down. Every instrument shares that.

Tests: `stock_electric_piano.rs`
`a_released_note_rings_out_under_the_pedal_without_a_step`; instrument-lab
`electric_piano_pedal.rs` `a_released_note_never_stops_with_a_step_at_any_pedal`.
The tail table comes from `rust/instrument-lab/examples/ep_release_tail.rs`.

### Velocity and the front of the note

The measure is defined in [the analog synth's
page](analog-synth.md#velocity-and-the-front-of-the-note): front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB.

The tine strike already follows velocity. C4: velocity 127 1.2 / 1.9 / 738 /
-20.2; 96 1.4 / 49 / 498 / -22.5; 64 1.8 / 56 / 402 / -27.3; 32 1.9 / 56 /
365 / -33.3; computer keys (0.7) 1.5 / 55 / 470 / -23.4. C6 goes from 2229 to
1433 Hz from 127 to 32 (keys 1910). The rise reads 2 ms at 127 because the
strike is then the loudest moment of the first 150 ms; below that, the bloom
is.
