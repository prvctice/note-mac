# Bass (`note-bass`)

A fingered electric bass through a small amp onto the basement tape: the
instrument a songwriter reaches for under a piano or a guitar. General MIDI
program 33 (fingered bass).

## What makes it a bass, and where each is in the engine

The voice is a string played as its partials (engine: `dsp::partials`, a
`partials` source in a modal voice; see "Engine" below).
Every partial's frequency and level follow a law:

- **The finger's pluck**: the string released from a triangle at the
  plucking point `p`, rounded by the finger's width `w` (a fingertip is
  soft and wide, which is why a bass is not a pick): partial `k`'s
  displacement `sin(pi k p) sinc(k w) / k^2`.
- **The pickup**: a coil at `q` from the bridge reads velocity: times
  `k sin(pi k q)`, the comb that makes a neck pickup warm and a bridge
  pickup tight.
- **The string's loss**: each partial decays at `b1 + b3 (2 pi f)^2`
  (amplitude, per second; the standard model of a steel string's viscous
  and internal losses, Chaigne & Askenfelt 1994). **Measured** on
  Karoryfer's Fashionbass (two-year-old roundwounds, DI, neck pickup, CC0):
  fitted over 94-115 partials of every note at p, mf and f, b1 0.76-0.88
  /s and b3 4.1-4.7e-8 s (rms residual 0.4-0.5 /s), the same at every
  dynamic. Old flatwounds (Karoryfer's Swagbass, dead chrome flats, DI,
  CC0): b1 0.8-1.0 /s on the partials that last, and the upper partials
  already 30-60 dB down by 100 ms (E-flat 2: h8 -43, h12 -58 dB re h1;
  the rounds -5 to +20): b3 8e-7 s at the flats end puts h8 near -40 at
  100 ms. Flats to rounds moves b3 exponentially between the two.
- **Stiffness**: `f_k = k f0 sqrt(1 + B k^2)`, B 2.5e-4 at the bottom to
  8e-5 at the top (an estimate in the range given for bass strings).
- **The fretted note's release**: at the key up the fretting finger lifts
  and damps the string. **Measured** on Fashionbass's release recordings
  (D2-F3): partials fall 100-560 dB/s in the first 150 ms, median about
  300, with no clear trend over frequency: 35 /s (300 dB/s) plus a small
  `5e-8 (2 pi f)^2`. The note darkens slightly as it stops; never a gate.
- **Finger noise**: a short low burst (600 Hz band, 12 ms) at the pluck.
- **Tension modulation**: a plucked string's swing stretches it, so it
  starts sharp and settles as the swing dies. Measured on Fashionbass
  (pitch from h3 in 40 ms windows, strike-aligned): D2 p +26 cents at
  10 ms, +11 at 80 ms; f +80 cents to 40 ms, +25 at 80 ms, +14 at
  150 ms; A-flat 2 f +39 at 10 ms, +9 at 40 ms. The voice starts
  `(28 + 20 pad_x) v^2` cents sharp, falling by 1/e every 46 ms (an estimate;
  the windows are coarse).
- **Amp and cabinet** (the attitude): subsonics off at 35 Hz, a small
  bump at 90 Hz and dip at 250, a cabinet roll-off at 5.5 kHz, a tube
  stage, the tape, a gentle glue compressor. The room keeps its lows out
  (low cut 200 Hz) and is small and close.

## References

Karoryfer Samples' Fashionbass and Swagbass (multi-sampled basses, DI,
neck pickup, CC0 1.0: "royalty-free for all commercial and
non-commercial use"), from github.com/sfzinstruments, used for measurement
only.

## Controls (why these)

What a bass player reaches for: the strings on it, where the sound is
taken from, the tone knob, the palm mute, the amp.

- Pad x, **Flats to rounds**: the string's loss (b3 8e-7 → 4.5e-8 s,
  exponentially; b1 0.8 /s). Thump to ring.
- Pad y, **Neck to bridge**: the pickup (0.17 → 0.06 of the length from
  the bridge) and the plucking hand (0.24 → 0.10) move together, as a
  player's hand follows the pickup: warm and round to tight and growly.
- **Tone** (k1): the amp's treble shelf at 600 Hz, -10 to +6 dB.
- **Mute** (k2): the palm on the strings: the loss x8 (b1) and x6 (b3) at
  full, exponentially along the knob so each step is even.
- **Drive** (k3): the tube stage, 1 to 30 dB.

Measured (D2 + A2 dyad, v 0.7, app path, centroid / level): Flats to rounds
211 → 271 Hz, -20.5 → -18.6 dB; Neck to bridge 166 → 382 Hz; Tone the
share above 600 Hz moves 16 dB (centroid 204 → 238 Hz: the fundamentals
dominate it); Mute -19.8 → -27.6 dB, 0.8 dB per step, no jump; Drive
centroid 216 → 280 Hz. All monotonic; 0 and 1 accepted.

## Rest sound and level

Rest: pad (0.2, 0.25), Tone 0.5, Mute 0.15, Drive 0.25. The voice's level is
set to the Electric piano's -21 dB at rest.
Single held notes at v 0.7 through the app, K-weighted loudness over 1.5 s
and the 40-120 Hz band's level (dB), measured before the flats-ward 1977
rest: Bass E1 -23.2 / -23.4, C2 -21.5 / -28.2, G2 -22.5 / -26.4, C3 -22.6 /
-38.5; the Piano's left hand C2 -23.3 / -36.8, G2 -18.0 / -22.0, C3 -25.4 /
-41.0; the Electric piano C2 -26.2 / -25.2, G2 -24.1 / -23.2; the Basement
kit's kick -24.3 / -22.0, the Boom kit's -22.9 / -18.8. So the Bass sits at
the Piano's left-hand loudness, and its 40-120 Hz band never exceeds the
kicks' or the Piano's G2: it fills the bottom without booming.
Room: small and close (size 0.22, decay 0.45 s,
mix 0.08), lows kept and centered (`low_cut` 20, `mono_below` 150).

## Engine: the partial bank

`dsp::partials`: per voice slot a bank of recursive sine oscillators (up
to 128 partials x 4 players, those under 16 kHz played), their frequencies and levels evaluated from
the laws every 32 frames and glided in between, partials above 0.45 of
the sample rate silent, seeded per note. Banks are built once per voice
slot before rendering (`InstrumentEngine::prepare_partial_voices`; the
renderer prepares them with the percussion pool). Sixteen bass voices
cost 6.2 % of one core (up to 128 partials each; `no_alloc_partials.rs`
prints it), and starting, playing and releasing them allocates nothing.

## Tests

`stock_bass.rs`: upper partials die first and flats thump (h9 on flats at
least 5 dB/s faster than on rounds; h16 faster than h1 on both); the key up
damps from the top (h6 falls 2 dB more than h1 in the first 100 ms);
Neck to bridge raises h6 against h1 by more than 6 dB. The pluck is
bright and brighter when firm (rounds D2, first 30 ms: the 2-4 kHz octave
within 30 dB of the 125-250 Hz octave at v 0.85, and 6 dB up from v 0.35).
Partials are read wherever they are from on pitch to 80 cents sharp
(the tension modulation).
`no_alloc_partials.rs`: no allocation, cost printed.

## The onset (the pluck's brightness)

Measured strike-aligned (strike: the first 1 ms frame within 20 dB of the
loudest), octave bands re the window's total, DI recordings against the
dry voice at the neck end (pad y 0), means over four notes (rounds:
Fashionbass D2, F2, A-flat 2, B1 at p, mf, f; flats: Swagbass E-flat 2,
G2, C3, F#2 at p, f; the voice at v 0.35, 0.6, 0.85).

Three things decide the onset's brightness:

1. **The partial count** (the main one): a bank stopped at 40 partials ends
   at 2.9 kHz on D2, leaving the 2-4 kHz octave at -70 dB against the
   recordings' -28 to -45. The voice plays up to 128, those under 16 kHz.
2. **The finger's width**: 0.025-0.04 of the string (2-3.4 cm on 86 cm) rolls
   off harmonics that a fingertip about a centimeter wide cannot touch. The
   width goes from 0.035 at the softest (wider toward flats) to 0.006 at the
   firmest, since a hard pluck leaves the finger faster than its contact
   width. That is the recordings' soft-to-firm brightening: rounds' 2-4 kHz
   octave 8 dB and 4-8 kHz 17 dB up from p to f.
3. **The time window**: the comparison has to be strike-aligned and at the
   matching end of Flats to rounds, since flats lose their top quickly.
The fret and fingerboard: the recordings' first 5 ms are darker than
5-30 ms (the finger still on the string before it lets go), with no
broadband burst at f; no slap to model on these. The pickup: modeled
as before (velocity, comb at its position); not a cause.

dB re total, the 1, 2, 4 and 8 kHz octaves (measured before the frets below):

| | 0-30 ms | 30-150 ms |
|---|---|---|
| rounds p (Fashion) | -18 -27 -45 -62 | -23 -49 -61 -65 |
| voice rounds v 0.35 | -19 -30 -44 -67 | -21 -36 -68 -103 |
| rounds mf (Fashion) | -15 -20 -32 -61 | -16 -34 -51 -64 |
| voice rounds v 0.6 | -18 -25 -42 -64 | -20 -31 -63 -101 |
| rounds f (Fashion) | -15 -19 -28 -54 | -10 -27 -46 -61 |
| voice rounds v 0.85 | -17 -22 -31 -58 | -19 -29 -52 -95 |
| flats p (Swag) | -32 -63 -69 -68 | -54 -71 -73 -69 |
| voice flats v 0.35 | -23 -42 -73 -85 | -45 -68 -93 -110 |
| flats f (Swag) | -18 -35 -42 -63 | -46 -62 -63 -72 |
| voice flats v 0.85 | -21 -37 -64 -82 | -43 -63 -79 -103 |

(The recordings' floor, -60 to -70 dB here, is the DI's noise and
string noise; under it the voice reads lower.) The flats end's loss is
b3 8e-7 s: at 5e-7 the 1 kHz octave at 30-150 ms read 10-17 dB brighter
than Swagbass's.

Flats to rounds (v 0.6, D2): in the first 30 ms the 2-4 kHz octave goes from
-39 to -25 dB and 4-8 kHz from -68 to -42: flats lose their top within tens of
milliseconds, so the onset itself is darker, not only the decay; at
30-150 ms, 1-2 kHz goes from -45 to -20 and 2-4 kHz from -65 to -31.

## Soft flats and the frets

Strike-aligned on the recordings, two more behaviors:

- **A thumb's slow release.** Swagbass p (dead flats) rises to 90 % of
  its first-80-ms peak in 24.5 ms (median of 8 notes), Swagbass f in 13,
  Fashionbass p (rounds, fingers) in 9.5; and Swagbass p's 1-2 kHz octave
  falls within 30 ms while its 2-4 kHz octave is never there (-43 dB in
  the first 5 ms). That is a wide, slow pluck: the flesh of a thumb
  rolling off the string, which is how flats are played. The partial
  source has an `onset` (the finger letting the string go over it, every
  partial rising with it); the Bass's is `lerp(0.014, 0.0015, v)` s times 3 at
  the flats end and 1 at the rounds end; and its finger width widens at
  the flats end on a soft pluck (`0.035 + 0.045 (1 - x)` at the softest,
  0.006 at the firmest).
- **The frets at a firm pluck.** Swagbass f carries a 2-4 kHz band at
  5-15 ms that p does not (-45 against -63 dB): the string slapping the
  frets. It is not noise: 60-95 % of the 1.5-6 kHz energy at 5-25 ms
  sits on the string's own harmonics, falling from -22 dB (1-1.5 kHz) to
  -56 (3.5-4 kHz), with a plateau near -48 to 8 kHz. A string clipped by
  a fret adds to its own upper harmonics. The partial source's `fret`
  adds `level / k^2` to partial k from `hz` to eight times it (a clipped
  pluck's own fall, rolled off above), falling by 1/e in 15 ms. The
  Bass's is `40 v^5` at 700 Hz at the flats end, nothing at the rounds
  end (Fashionbass f needs none: its 2-8 kHz already sits within 3-5 dB).
  A first try as a band of noise was 6-11 dB over the recording at 8 kHz:
  a hiss on the pluck.

D2-region notes, the 1, 2, 4 and 8 kHz octaves, dB re total:

| | 0-30 ms | 30-150 ms |
|---|---|---|
| flats p (Swag) | -32 -63 -69 -68 | -54 -71 -73 -69 |
| voice flats v 0.35 | -34 -65 -70 -81 | -54 -97 -102 -115 |
| flats f (Swag) | -18 -35 -42 -63 | -46 -62 -63 -72 |
| voice flats v 0.85 | -26 -32 -43 -64 | -45 -61 -73 -95 |
| rounds f (Fashion) | -15 -19 -28 -54 | -10 -27 -46 -61 |
| voice rounds v 0.85 | -17 -22 -31 -59 | -19 -29 -52 -96 |

Rise to 90 %: voice flats soft 28 ms (Swag p 24.5), rounds soft 8 ms
(Fashion p 9.5). The soft flats sit on the recording; the firm flats'
2-8 kHz within 3 dB in the first 30 ms; their 1 kHz octave is 8 dB under
(not the frets: the flats' own loss at 1 kHz on a firm pluck), and the
4-8 kHz tail at 30-150 ms falls faster than the recording's. The fret term
is zero on the firm rounds.
Test: `soft_flats_are_slow_and_dark` (flats at D2: the soft note reaches
90 % at least 10 ms later than the firm one, and its 2-4 kHz octave is at
least 20 dB lower against the 125-250 Hz octave; the recordings: 28).

## Limits



- The recordings' fundamental sits 5-12 dB lower against the 125-250 Hz
  octave than the voice's (both at the neck): the pickup's and pluck's
  combs and the instrument's own fundamental are not separated.
- Stiffness B is an estimate (2.5e-4 low to 8e-5 high), not fitted.
- Fret buzz, slides and string-to-string bleed are not modeled.
## 1977

The rest position is a Precision-style bass as a 1977 session had it: worn
flatwounds plucked toward the neck with a little palm mute, through a tube
bass amp with one 15-inch speaker (the flip-top kind), a microphone close on
the speaker blended with the direct line, on 2-inch tape at 15 ips in a small,
dead amp room.

- Flats to rounds 0.2 (near worn flats), Neck to bridge 0.25 (the pluck at
  0.205 of the string), Tone 0.5, Drive 0.25 (the tube stage warm, not
  breaking up).
- Mute 0.15: the palm a little on (loss b1 x1.37, b3 x1.31) for a shorter,
  thumpier ring. A pitch check on this has to read the fundamental partial:
  autocorrelation weighs in the stiff string's sharp upper partials and read
  A3 8.8 cents sharp while the fundamental stayed within 3
  (`the_suite_ships_and_plays_at_pitch_and_its_pad_moves_it`).
- The attitude, "Tube amp and two-inch tape": cabinet, amp, a transformer
  console stage, a levelling amp, a 15 ips tape (wow 0.03 %, bump +1.5 dB at
  55 Hz, flat to 18 kHz, hiss -86, oxide saturating at -2 dBFS, about 15 dB
  over the bass's loudest level into it; the block is described in
  [the Organ's page](organ.md#1977)), and a +4.3 dB trim.

At rest (`suite_live`) the first note E1 at 0.7 is -25.5 LUFS with a 153 Hz
centroid; a mixed phrase is -21.8 LUFS with -4.7 dBFS peak. On the phrase the
tape's saturation takes 2.3 dB off the pluck's peaks (the top compressed
first) and the console stage 1.5 dB.

### Velocity and the front of the note

The measure is defined in [the analog synth's
page](analog-synth.md#velocity-and-the-front-of-the-note): front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB.

The pluck already follows velocity (softer, slower, darker). E2: velocity 127
8.1 / 6.8 / 555 / -18.5; 96 6.1 / 7.9 / 388 / -19.4; 64 5.5 / 10.5 / 290 /
-20.7; 32 5.1 / 21.7 / 254 / -22.8; computer keys (0.7) 5.9 / 12.7 / 370 /
-19.7. E3: from 127 to 32 the front goes 13.7 to 8.3 dB and the rise 3.4 to
24 ms (keys 9.0 dB, 12 ms).
