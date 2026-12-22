# Clav (`note-clav`)

A Hohner Clavinet D6: strings off pickups from a muted thump to a bright
quack, through a small amp with an envelope wah, on 2-inch tape in a small
wooden room. Definition:
[note-clav.json](../../rust/instrument/suite/note-clav.json).

## Controls

| control | label | 0 → 1 | rest | what it moves |
| --- | --- | --- | ---: | --- |
| `pad_x` | Thump to quack | muted thump → bright quack | 0.5 | the pickup's balance of fundamental to upper partials, the lowpass, its resonance and sweep |
| `pad_y` | Clean to grit | clean → amp grit | 0.3 | tube amp drive, 1 to 22 dB |
| `k1` | Wah | | 0.3 | the envelope filter's mix (0 to 0.95), range, sensitivity and resonance |
| `k2` | Mute | | 0.3 | the yarn damper: sustain down to a tenth, a darker, shorter sweep, a quieter key-off |
| `k3` | Room | | 0.35 | the room's size, decay (0.35 to 1.3 s) and mix |

Songs made with Funk Clav open at pad (0.72, 0.3), Wah 0.75, Mute 0, Room 0.3.

## Reference

No recording with a usable license was found (every D6 set found is
commercial or unlicensed). The voice is judged against a published
measurement study of a D6: Gabrielli, Välimäki, Penttinen, Squartini,
Bilbao, "A digital waveguide-based approach for Clavinet modeling and
synthesis", EURASIP J. Adv. Signal Process. 2013:103 (open access).

| The D6 (paper) | The stock Clav (C3 v 0.7, voice alone) |
|---|---|
| pickup comb: notches at every 5th partial | two opposed saws a fifth of a period apart: h5 -48, h10 -56, h15 -52 dB re h1 (others -1 to -20) |
| 2nd partial always 3 dB or more over the 1st, often the 3rd over the 2nd | h2 +2.9, h3 -1.0 dB |
| inharmonicity B: F1 5e-4, A#1 2e-4, D3 9e-5, F#5 9e-5, E6 8e-5 | the same law (`max(9e-5, 5e-4 2^-(key-29)/6)`) |
| key up: the string's two parts join, the pitch drops three semitones briefly, the yarn stops it | release modes at 0.841 and 1.682, 20-30 ms; heard release 78 ms |
| amplifier: -3 dB shelf at 130 Hz, +3 dB at 4 kHz | the attitude's amp EQ |
| beating in low keys (to E4), up to 15 dB peak to peak at 0.5-2 Hz, sometimes | a second h2 detuned 0.9 Hz in the bass |
| T60 up to 20 s in the bass, shorter up the keyboard | 16 s to 4 s (to -100 dB) over the range |
| T60 falls with partial number; the lowest 2-4 partials ring much longer | the string's loss, below |

The key-off is two short sines 15-25 dB under the note, fading toward the top
and under Mute, while the note itself drops. A louder, lower release tone
ended every staccato note in a second pitch and sounded synthetic.

Level from C2 to F6 at v 0.7 (first 300 ms) is even within 3.5 dB; the top
decays faster, as on the instrument.

Controls, measured on the chord C3 G3 C4 E4 through the app: Thump to quack
moves the centroid from 383 to 753 Hz; Clean to grit adds 3.5 dB above
2.5 kHz and 1.5 dB of level; Mute takes 9 dB of level and 30 % of the
centroid; all monotonic, and 0 and 1 are accepted. Wah darkens the strike
slightly over its first tenth (a lowpass wah at low sensitivity is darker
than the dry string) and does little in its first fifth.

## The string's loss

A string loses energy to air and to the steel's internal friction faster at
higher frequencies. The standard model of a struck steel string (Chaigne and
Askenfelt, JASA 95, 1994) writes the partial decay as
`sigma(f) = b1 + b3 (2 pi f)^2`, with b3 = 6.25e-9 s for a steel piano
string. The D6 study gives no loss constants, so that b3 is an estimate
borrowed from another instrument: a partial decays an extra 2.1 dB/s at
1 kHz, 8.6 at 2 kHz, 34 at 4 kHz.

The modal voice's lowpass takes `string_loss` (b3): four real poles at
`sqrt(2) / (2 pi sqrt(b3 t))` Hz, which remove nothing at the strike and
follow the law below their corner. Retuned every 32 frames; two biquads per
voice. Without it, every partial decays at one rate once the filter sweep
ends, and a held note keeps its spectrum instead of darkening.

Slopes, dB/s, 0.3-2.5 s, voice alone, v 0.7:

| note | h1-h4 without | with | h8-h12 without | with | h16 without | with |
|---|---|---|---|---|---|---|
| C3 | -10.9 to -5.4 | -11.3 to -5.5 | -8.3 to -7.6 | -10.5 to -11.3 | -8.0 | -13.9 |
| E4 | -12.5 to -7.1 | -12.7 to -10.0 | -11.9 to -11.6 | -19.0 to -23.8 | -11.7 | -24.0 |

The study's partial-to-partial T60 ripple is not modeled. Test:
`stock_clav.rs` (a held E4: h8-h12 decay at least 5 dB/s faster than h1-h4).

## 1977

The rest position is a Clavinet as a 1977 session had it: the pickups toward
their warm, thick setting, the yarn damper partly on, the wah mild until
turned up.

- Thump to quack rests at 0.5. At 0.4 and 0.45 the second partial no longer
  leads the first at rest, and that is the Clavinet's signature (the test
  asks for 1.5 dB; they gave 1.43 at E3 and 1.22 at E4).
- The attitude, "Clav amp, wah and two-inch tape": the amp's tone, the wah,
  the amp, a transformer console stage, a levelling amp, and a 15 ips tape
  (wow 0.03 %, bump +1.5 dB at 55 Hz, flat to 18 kHz, hiss -86, oxide
  saturating at -5 dBFS).

At rest (`suite_live`, the app path) the first note C4 at 0.7 is -31.8 LUFS
with a 612 Hz centroid, and a mixed phrase -26.6 LUFS with -13.1 dBFS peak.
On the phrase the tape's saturation takes 1.6 dB off the peaks and the console
stage 0.8 dB.

### Velocity and the front of the note

The measure is defined in [the analog synth's
page](analog-synth.md#velocity-and-the-front-of-the-note): front dB over the
note / 10-90 % rise ms / centroid of the first 30 ms Hz / level dB.

The pluck already follows velocity. C4: velocity 127 7.7 / 2.0 / 1977 /
-25.5; 96 7.0 / 3.6 / 1524 / -27.4; 64 5.9 / 4.4 / 1094 / -30.3; 32 6.8 /
14.7 / 802 / -36.8; computer keys (0.7) 6.5 / 3.6 / 1419 / -27.9. From 127 to
32, C2 goes from 1268 to 564 Hz and C6 from 3248 to 1778 Hz. The front is not
softened: it is the Clavinet's character.

## Limits

- The voice is additive, not a waveguide string: no real pitch drop at the
  key-off (the drop is fixed modes three semitones down, with no glide).
- The tangent knock is a short tone (420-760 Hz by key, 12 ms), not a
  recorded thump.
- The wah's range and resonance are set by numbers, in the range of a Mu-Tron
  III's sweep, not compared with a recording.
- Nothing is compared against recordings of the instrument.

## Tests

`rust/instrument/tests/stock_clav.rs`; `rust/instrument-lab/tests/suite_keys.rs`
(through the app's render path: second partial and pickup notch, thump to
quack, key-off and Mute, pitch, aliasing under -60 dB, repeated strikes differ
while renders repeat exactly).
