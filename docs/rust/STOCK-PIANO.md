# Piano (`note-piano`)

One grand piano, synthesized: no recording plays. Every key comes from tables fitted to the Salamander Grand recordings (see [their licence](../piano/reference-bank/README.md)). In blind tests of the underlying resonator piano, listeners could not tell it from the recordings. The definition is [`note-piano.json`](../../rust/instrument/suite/note-piano.json), the tables [`note-grand.json`](../../rust/instrument/tables/note-grand.json), built in with the `bundled-piano` feature. Their [provenance](../../rust/instrument-lab/data/piano-study/bake/PROVENANCE.md) records how to reproduce them. [Studio Piano](../../rust/instrument/suite/note-overtone.json) is a separate instrument.

## Controls

| Control | What it does | Default |
| --- | --- | ---: |
| Muffled to open | The bare grand from the middle up; below 0.4 a strip of felt softens the hammer and lowers the tone | 0.5 |
| Small room to big room | From a light room of under a second to a 4 s hall | 0.5 |
| Hammer | Hardness and felt thickness, not loudness. The felt multiplier is 1 at the default, 2.1 at the soft end and 0.35 at the hard end, because hardness alone runs out at the limits | 0.45 |
| Pedal | How far the dampers lift at the key up, and how much the open strings sing. Opens gradually through the first 40% | 0.4 |
| Tape | A cassette deck: nearly off at the low end, a worn deck at the top. Above 40% the compressor releases faster and its threshold rises with the ratio, so soft notes do not jump forward | 0.4 |

## The muffled end

Below pad x 0.15 the voice mutes further, by `D = ((0.15 - x) / 0.15)^2`, and the room draws in below 0.25, by `R = ((0.25 - x) / 0.25)^2`. Right of 0.25 the sound is unchanged.

- The hammer gets `0.8 D` softer, the low-pass `0.85 D` octaves lower (a C4 at velocity 0.7 goes from 2.3 kHz to 1.3 kHz) and the onset `7 D` ms slower.
- The level rises `1.5 D` dB, so the edge is about as loud as x 0.2 (within 1 LU).
- The room comes closer: mix 0.25 and 1.35 s at the edge, against 0.42 and 1.8 s without the draw-in.

At the edge against x 0.25, a C4 at 0.7 has 22 dB less energy from 2 to 8 kHz, with the body from 100 to 400 Hz within 1 dB ([`stock_piano_muted.rs`](../../rust/native-audio/tests/stock_piano_muted.rs)).

Partials under 150 Hz are centred in phase at the same power. The Salamander recordings' spaced microphone pair made the low end wide and out of phase on headphones.

## Why the chain is this light

A heavier chain buried the fitted voice: an open-string bank rang a halo 5 to 7 dB under every note and undid the dampers, a 2.4 s room sat over it, the glue compressor moved 2.5 to 6 dB, and tape wow and drive wobbled at rest. A bass shelf on the muffled end also drove the output stage about 4 dB harder for the same loudness. So the resting sound has no soundboard or widener, the felt's EQ applies only below x 0.4, Tape is cubic and there is no bass boost.

## Ring-out

The damper lift by pitch is 0.020, so low strings ring shorter and the stock four-bar export decays below the tail threshold before the 10 s cap. A test compares repeated strikes with Tape at rest and while it is being turned (`piano_tape_preserves_chords_during_a_turn_and_on_return`).

## Cost

The voice is 35 of 48 units, measured on the heaviest key's onset. 96 pedalled voices take at most 83% of a 128-frame callback (56% at the 99th percentile).

## Old songs

Grand piano opens on this Piano at rest, Felt at pad x 0.15 and Bedroom Felt at 0.14. Songs that already hold controls keep them. The earlier sampled definition is kept in [`note-piano-v2.json`](../../rust/instrument-lab/data/note-piano-v2.json) for comparison (`render-phrase piano compare`).

## The sampled-piano engine

Sampled instruments, including those a person builds, still use it:

- Equal-power crossfades between velocity layers. Two recordings add as uncorrelated signals, so a linear blend dips 3 dB at its middle.
- `mechanics.align` starts each recording that long before its own attack, so layers with different pre-roll do not cancel their low partials.
- `variation` gives each strike a little tuning, level, tone and start difference, seeded from the onset frame and key so renders repeat.
- Hammer and damper noise, a key-tracked damper, and stereo width and pan.
- A `string_resonance` chain block: 48 tuned string resonators excited by the partials a note shares with them.
