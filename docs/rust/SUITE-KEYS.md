# Stock suite: Electric piano and Clav

**Branch `suite/keys-clav`, not pushed (November 5, 2026).** Two of the six stock instruments:
`note-electric-piano` (replaces Rhodes, Wurlitzer and Soul Suitcase) and `note-clav` (from Funk
Clav). Sources: `rust/instrument/suite/note-electric-piano.json`, `note-clav.json`. Each rests at
the basement-tape demo: warm, worn, a little tape and a small real room.

## Controls

| | pad across (`pad_x`) | pad up (`pad_y`) | `k1` | `k2` | `k3` |
| --- | --- | --- | --- | --- | --- |
| Electric piano | mellow ↔ bite (0.3) | dry ↔ tremolo (0.35) | Tone (0.55) | Tremolo speed, 1.2·7^k2 Hz (0.6 = 3.8 Hz) | Amp (0.35) |
| Clav | muted thump ↔ bright quack (0.55) | clean ↔ amp grit (0.3) | Wah (0.4) | Mute (0.15) | Room (0.35) |

Defaults in brackets. What each one moves:

- **Electric piano, across** (the voice, at each note's start): the pickup's voicing (the tine's
  rest offset from the pole, 1.2 → 0.5 widths), the swing into it (×0.8 → ×1.6), the blend into
  the reed pickup (from 0.45, so the far end is reedy Wurlitzer bark), the FM attack ping, the
  high shelf and lowpass; plus 4 dB more amp drive. **Up**: the `tremolo` block's depth (0 → 1,
  stereo antiphase). **Tone**: preamp shelves (200 Hz +3 → −2 dB, 2.5 kHz −6 → +5 dB).
  **Tremolo speed**: 1.2 to 8.4 Hz, gliding. **Amp**: tube drive 2 → 28 dB (level tracked) and
  its top-end rolloff.
- **Clav, across**: the pickup's balance of fundamental to upper partials (the h1 shaping sine,
  the 4th and 6th harmonic levels), the lowpass, its resonance and sweep: thump is the
  fundamental, quack the second partial 10 dB over it. **Up**: tube amp drive 1 → 22 dB.
  **Wah**: the envelope filter's mix (0 → 0.95), range, sensitivity and resonance. **Mute**:
  the foam mute: sustain ×1 → ×0.1 (upper partials ×0.06), a shorter, darker sweep and a quieter
  key-off. **Room**: the basement room's size, decay (0.35 → 1.3 s) and mix (0.02 → 0.34).

**Where the old sounds open** (`suite::MIGRATIONS`): rhodes at pad (0.3, 0.69), speed 0.606
(3.9 Hz); soul-suitcase (0.45, 0.88), speed 0.668 (4.4 Hz); wurlitzer (0.85, 0.2), speed 0.702
(4.7 Hz, a light 1.9 dB swing); funk-clav at pad (0.72, 0.3), Wah 0.75, Mute 0, Room 0.3. The
old tremolo depths are converted from an equal-power pan to the new linear law by the swing of
one channel.

## The references and what they are praised for

| reference | praised for |
| --- | --- |
| Spectrasonics Keyscape (Rhodes Mark I/II, suitcase, Wurlitzer 200A, Clavinet C and D6) | deep multisampling with many velocity layers, so the bark comes in smoothly as you dig in; recorded release and mechanical noises; the suitcase's own preamp and stereo vibrato; a Clavinet with its pickup switches and real key-off |
| Arturia Stage-73 V | a physical model of tine, tonebar, hammer and pickup that you can voice (pickup distance and position, hammer hardness); suitcase vibrato; playability |
| Arturia Clavinet V | a modelled string, pickup selection and position, the mute slider, the key-off, the classic amp and wah chain |
| Native Instruments Scarbee Mark I | the warm, round Mark I tone and its release noises |
| Logic Vintage Electric Piano / Vintage Clav | dependable stock models with bell, damper and tremolo controls (Clav: pickup modes, damper, click) |

Turned into behaviours to measure: the bark grows with velocity and depends on key; harmonic
character along the pickup (mellow, growl, reed); level range across velocity; loudness even
across the keyboard; a damper you hear at the key up without a click; tremolo channels in
antiphase with a steady mono sum, at the knob's rate; sustain motion (beating); for the Clav, the
second partial over the first, the pickup notch, a key-off that drops the note, mute, and the
envelope filter's sweep.

## Engine work (in the engine, all optional: the old Rhodes renders bit for bit)

- **Pickup** (`note_dsp::rhodes::Pickup`, tine shaper `curve: "pickup"`, `offset`, `reed`).
  Closes "pickup nonlinearity varying with key position" and "velocity-dependent bark". The
  source mix times `drive` is the tine's swing past a magnetic pole: flux `1/(1+z²)` at
  `z = u − offset`, unit slope at rest. Small swings are nearly linear with a second harmonic of
  `|c2|·a/2`, `c2 = (6o² − 2)/(4o(1 + o²))`, so the second harmonic rises with the swing
  (velocity). Swings near the offset fold over the pole into odd-harmonic growl. The reed pickup
  is a Wurlitzer reed in a plate slot, `1/(1+z⁴)` at `max(offset, 0.4)`, nasal even and odd
  harmonics at every level. The definition voices the offset by key: bass nearer the pole
  (growl), treble further (clean). Computed at 2x (`Shaper2x::process_with`, the same kernels).
- **Tonebar** (an optional third oscillator, slot 5). Closes "tine/tonebar interaction" as
  well as an additive voice can. A sine 0.8-2.4 cents from the tone (per key, `key_hash`) blooms
  in over 80-160 ms and outlasts the attack, so the sustain sings and beats slowly. It bends with
  the tone and stops with it.
- **Damper** (an optional second noise source with `"start": "release"`). Closes "key-off damper
  noise". At a release (not a stop) the hammer's prepared burst replays through a bandpass run
  twice (12 dB/octave skirts, so no click) after the output envelope: a muffled 220-420 Hz felt
  thump. Plus `envelope.release_scale`: low tines ring 1.5x the release, high ones 0.75x.
- **`tremolo` chain block** (`rust/dsp/src/chain/tremolo.rs`). Closes "tremolo realism". It is
  the suitcase's linear law: `gL = 1 − d(1+m)/2`, `gR = 1 − d(1 − c·m)/2`. At `spread` 1 the sum
  is constant, so the mono sum does not pulse; at 0 it is the Wurlitzer's one-speaker tremolo.
  `shape` rounds the sine toward a square (an optical cell lingering). RMS makeup keeps each
  channel's loudness as depth rises. Gains are computed at control rate and the rate glides
  phase-continuously. Cost 0.84 bus units measured, priced at 1.0.

## Measured (`examples/suite_keys.rs measure`, the voice alone; numbers in `artifacts/suite-keys-demos/measure-*.json`)

| | old Rhodes | Soul Suitcase | old Wurlitzer | **EP at rest** | **EP at bite** |
| --- | ---: | ---: | ---: | ---: | ---: |
| C4 2nd harmonic, v 0.3 / 0.65 / 1 | −35 / −37 / −35 dB | −21 / −16 / −12 | −19 / −16 / −12 | **−27 / −22 / −20** | **−12 / −11 / −8** |
| C4 3rd harmonic, v 1 | −19 dB | −21 | −25 | **−32** | **−12** |
| harmonics 3-8, hard vs soft | +15.6 dB | +16.1 | +10.4 | **+18.3** | **+22.6** |
| level, hard vs soft | 9.3 dB | 8.2 | 7.8 | **16.6** | **13.1** |
| loudness spread across E1-E6 (mf) | 12.3 dB | 2.4 | 4.4 | **5.2** | **3.9** |
| key-off: noise between partials rises | +2.2 dB | +2.8 | −1.7 | **+8.0** (−33 dB under the note) | +5.8 |
| release click | 0 | 0 | 0 | **0** | 0 |
| partial motion (beating) | 1.4 dB | 1.1 | 2.9 | **2.0** | 1.8 |
| voice / bus cost | 29 / – | 29 / 47 | 12 / – | **35 / 99** | 35 / 99 |

The old Rhodes is nearly a sine plus a bell partial (its second harmonic sits at −35 dB even
when hit hard), which is why it sounds smooth. The new one keeps that at rest (−22 dB at
mezzo-forte) but lets the bark arrive with the hands, and the pad's far end becomes a Wurlitzer
(second harmonic −11 dB at mezzo-forte, odd harmonics close behind).

Tremolo on a held chord (the full sound, room included), swing of each channel at its own rate:
the old Rhodes's equal-power pan 9.6 dB per side with a mono sum that pulses at twice the rate.
The new one at pad up = 1 swings 36 dB per side dry (17 dB with the room), with the mono sum
within 0.9 dB dry. Rate is exactly 1.2·7^k2 (tested at 1.2, 3.85 and 8.4 Hz).

| | Funk Clav | **Clav (rest)** |
| --- | ---: | ---: |
| 2nd partial over the 1st (C2-C4, all velocities) | +6.5…+7.8 dB | **+2.1…+3.5** (thump −2, quack +10) |
| 5th partial (pickup notch) | −60…−150 dB | **−80…−120** |
| key-off: noise between partials, 43 ms after the key up, vs the note | **−9.2 dB** | **−27.5 dB** |
| level 0-30 ms after the key up (mf, E2 / E4 / E6) | +0.8 / +1.0 / **+14.4** dB | **−1.6 / −2.0 / −1.7** |
| harmonics 3-8, hard vs soft; level range | +3.7; 14.9 dB | +3.8; 14.6 |
| voice / bus cost | 37 / 91 | 35 / 98 |

The Funk Clav's key-off was a triangle three semitones down, nearly as loud as the note (and
14 dB louder than it at the top), so every staccato note ended in a second, lower tone: the
synthetic edge. Now it is two short sines (the joined string's first two partials, 20-30 ms)
15-25 dB down that fade toward the top and under Mute, and the note itself drops.

## Gaps against the references

Closed (numbers above): per-strike variation (the format's new `rand` inputs: eight strikes of
C4 at one velocity on the Clav spread 0.74 dB in harmonics 2-4, 3.5 % in early brightness and
0.81 dB in level; the samplers' round robins, without samples), velocity-dependent bark, key-dependent pickup voicing, a reedy far end,
the damper's thump, damping by key, a linear-law stereo tremolo with a steady mono sum, a slow
tonebar beating, the Clav's loud synthetic key-off, a real mute, and the pad's thump-to-quack.

Open:
- **The Clav is still additive**, not a waveguide string. A waveguide would give per-partial
  decay and the joined string's real pitch drop at the key-off. Building it means a new voice
  family across `note-dsp/src/lib.rs` (about 40 sites), `compile/mod.rs`, the controllers and
  the hosts, files other suite builders were editing the same day. The biggest measured gap (the
  key-off) closed inside the modal definition. Next: a `string` waveguide family with known
  answers (loop delay, loss filter, dispersion, pickup comb, a length change at the release).
- **Key-off pitch**: neither instrument's key-off glides. The Clav's drop is fixed modes three
  semitones down.
- **The Clav's tangent knock is still a tone** (now 420-760 Hz by key, 12 ms, quieter at quack),
  not a recorded thump; the modal family has no noise source.
- **The tonebar is additive beating**, not two coupled resonators exchanging energy (no
  attack-dependent transfer).
- **The pickup is a displacement pickup**: the real one senses velocity (its output is the flux's
  time derivative, about +6 dB/octave); the tone filters stand in for that tilt.
- **Damper noise** is the hammer's burst replayed (the same noise per bus), with no release
  velocity.
- **The chorus delay's comb** (kept from the old Rhodes, part of its sound) moves single
  harmonics by a few dB depending on when a note is struck, so tests average over keys.
- **The wah depth** stays set by numbers: range up to 3.6 octaves and resonance up to 12.5 dB,
  in the range of a Mu-Tron III's sweep; not compared with a recording.
- **Nothing was compared against recordings** of the references; Tim's ears are the judge.

## Demos (`artifacts/suite-keys-demos/`, 24-bit 48 kHz, matched to −16 LUFS)

`index.md` lists every file with its loudness before matching, true peak, stereo and brightness.
Electric piano (`ep-*`): a slow gospel-soul progression with fills, two dug-in phrases and a long
held chord. Clav (`clav-*`): a sixteenth-note funk riff, gently then pushed.

- `ep-01-default`, `clav-01-default`: the resting positions.
- `*-02..05-corner-x?-y?`: the four pad corners.
- `*-06..10-sweep-*`: each control swept 0 → 1 across the phrase (chain controls glide; voice
  controls apply from each note).
- `ep-11-old-rhodes` / `ep-12-new-as-rhodes`, `ep-13-old-wurlitzer` / `ep-14-new-as-wurlitzer`,
  `ep-15-old-soul-suitcase` / `ep-16-new-as-soul-suitcase`, `clav-11-old-funk-clav` /
  `clav-12-new-as-funk-clav`: each old sound and the new instrument where that old id opens.

Listen first: `ep-11` against `ep-12` (is it still the Rhodes Tim liked, with a softer
tremolo?), `ep-06` (the bark coming in along the pad), `clav-11` against `clav-12` (the
key-off), then `ep-07` (the tremolo) and `clav-09` (Mute).

```sh
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$TMPDIR/note-rust/capture-analysis"
cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example suite_keys -- demos --out artifacts/suite-keys-demos
cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example suite_keys -- measure rust/instrument/suite/note-electric-piano.json pad_x=1
```

## Tests

- `dsp/tests/tine_pickup.rs`: both pickup curves' unit slope and Taylor second harmonic at six
  offsets; the bark rises with the swing (more for the reed); the damper is bit-identical until
  the key up, thumps after it, ends with its burst and is absent on a stop; the tonebar beats at
  the bar's mistuning.
- `dsp/tests/chain_blocks.rs`: the tremolo law (constant sum, swing limits, the gain at every
  phase within 1e-4, the rate, RMS makeup at sine and square shapes, mono at spread 0, exact
  passthrough at depth 0) at 44.1-192 kHz; speed and depth glide without steps.
  `chain_allocations.rs`: the tremolo allocates nothing.
- `instrument/tests/format_tine.rs`: the options compile, are priced, reach the profile, and
  refuse misuse by path. `no_alloc_tine_strings.rs`: an Electric piano note start allocates
  nothing.
- `instrument-lab/tests/suite_keys.rs`: the behaviours above through the app's render path:
  bark by velocity and pad (averaged over four keys), damper without click, tremolo rate and
  antiphase, the Clav's second partial and notch, thump to quack, key-off and Mute; both at
  pitch and alias-free (< −60 dB) at rest and at bite.
  `repeated_strikes_differ_but_renders_repeat_exactly`: eight strikes of C4 at velocity 0.7
  differ (harmonics 2-4 spread over 0.5 dB; the Clav measures 0.74 dB, 3.5 % in early centroid,
  0.81 dB in level) yet stay within 1.5 dB of each other (the Electric piano within 3.5 dB: its
  chorus delay alone moves 2.5 dB), and the same phrase renders identical samples twice.
  `format_tine.rs` `per_note_uniforms_vary_by_onset_and_repeat_exactly`: identical at the same
  onset, different per onset and per key, uniform, probed at rand=1, refused in chains.
- The pinned golden renders (`rhodes_ice_render_golden.rs`, `golden_live.rs`) pass unchanged.
