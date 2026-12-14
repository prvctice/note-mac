# Signature instruments

**Built on branch `capture/signature-sounds`; not pushed.** Four crafted instruments that ship with
the desktop app: a voice (`note.instrument/1`) plus its own attitude and environment, made with
the instrument system's own method. Nobody programs them; they are picked and played.

| id | name | family | what it is |
| --- | --- | --- | --- |
| `funk-clav` | Funk Clav | modal | A tight, biting clav for funk: snappy strings off a pickup, the damper's knock when you let go, amp grit and an envelope filter that quacks when you dig in. |
| `soul-suitcase` | Soul Suitcase | tine | A warm suitcase electric piano for slow soul chords: round tines that bark only when you lean in, a deep stereo tremolo, tube warmth and a gentle plate. |
| `bedroom-felt` | Bedroom Felt | legacy sampled definition, migrated to the synthesized piano in the current app | An upright with the felt down, late at night: soft close hammers, a worn cassette's wobble and a small wooden room. |
| `dream-glass` | Dream Glass | modal | Struck glass that blooms into a pad: a clear bell on the attack, slow detuned partials through a wide chorus into a big soft hall. |

Sources: `rust/instrument/signature/*.json` (`note_instrument::SIGNATURE`). No artist names
appear in any id, name, word or description.

## How they ship

**A read-only bundled library, embedded in the binary.** `note_instrument::SIGNATURE` holds the
four definitions (`include_str!`). The desktop library (`native-audio/src/library`) installs them
for every host on its first pump after `Library::attach`, ahead of the user's folder, as
library entries marked `bundled` (no folder, never removed). They appear in the Sound panel's
library column next to the captured instruments, through the same catalog. Why this and not
seeding the user's folder on first launch:

- nothing to copy, migrate or go stale: an app update updates them; a user cannot half-edit one;
- no files, so nothing for the watcher to debounce; they are playable the moment a host runs;
- the ids are reserved in the user's folder (`library::check_folder` refuses them, as it refuses
  built-in ids; the MCP server and the fitter share that check), so a user folder can never shadow
  one; such a folder is listed as a warning on the bundled entry;
- the website stays stock: `note_core.wasm` and the browser host link none of it.

Their own **attitude and environment are also library characters** (`<id>-attitude`,
`<id>-environment`, `note_instrument::signature_characters`), named as a capture names its fields.
So the Sound panel's square works on them exactly as on a captured instrument: it chooses the
instrument's own fields for the armed track and moves their x axes (attitude clean ↔ worn,
environment close ↔ far). Their chain expressions read only the axes and `sr` for that reason.

**Slots.** `live::SLOTS` and `CUSTOM_BUSES` rose from 8 to 12, so the four bundled instruments do
not halve the user's eight. **Idle chains cost nothing:** a chained bus whose input has been
silent for its tail plus 4 s stops running its chain until sound returns; before this, every
installed library instrument's chain ran on every sample while its plan was current. A freshly
configured bus runs its chain on silence for that long first, and a parameter change wakes a
sleeping chain: a prepared chain's modulators (tape wander, delay wobble, reverb modulation)
and parameter glides settle in silence, not on the first note. (Starting idle, as first built,
broke five lab tests on capture/main: a fitted tape's wow read three times deep, a night-drive
echo and a church hall came in under level. Fixed on `suite/keys-clav`;
`mixer::tests::a_fresh_chain_settles_in_silence_and_a_parameter_change_wakes_it`.)

### The felt piano and the Salamander recordings

A felt piano needs real piano recordings to sound pro; a synthesized one sounds like an electric
piano. The recordings in the app are the Salamander Grand (CC BY 3.0, attribution in the
definition's `license`), reserved for definitions that ship with the app: the user's library still
refuses `"set": "salamander-grand"` (its recordings are installed per folder as file zones). Bedroom
Felt is a definition over the same set the built-in Felt plays, with its own voicing (a darker,
key-tracked felt lowpass, a softer 9 ms attack, a warmer low shelf) and its own attitude and
environment. Its notes start pending and load their recordings through the piano host exactly as
Piano and Felt notes do (cache, LRU, decode workers, `AttachPiano`), and choosing it warms the
piano cache as choosing Felt does (`Host::request_piano_plan`, `custom_plays_bank`).

## New engine pieces

- **Modal modes** (`note-dsp` `ModeSpec`, `compile::modal`): `phase` (start phase, cycles), a
  negative `level` (an inverted mode) and `"start": "release"` (a key-off mode: silent until the
  release, then its attack and decay). The clav's pickup comb is two band-limited sawtooth modes a
  fifth of a cycle apart, one inverted: a pulse whose harmonic n has |sin(πn/5)|, so every fifth
  harmonic is notched, as a pickup a fifth of the way along the string notches it. Phase-aligned
  sines then shape single harmonics (in phase with the pulse's n-th harmonic at phase
  frac(3/4 + n/10 + ½[n even] + ½[sin(πn/5) < 0]), measured).
- **`envelope_filter` chain block** (attitude): a touch-sensitive auto-wah. See the format
  document's block reference and `rust/dsp/src/chain/envelope.rs`.
- A decaying mode with level 0 renders silence (it produced NaN and faulted the renderer).

## Measured against the real instruments

Claude cannot listen. Each instrument was tuned to published measurements of the real one and
checked with `render-phrase signature` (`note_instrument_lab::signature`), which renders through the
app's own renderer and measures every note of a range phrase (six keys across the instrument's
range, velocities 0.3, 0.65 and 1).

### Clavinet: Gabrielli, Välimäki, Penttinen, Squartini and Bilbao, "A digital waveguide-based approach for Clavinet modeling and synthesis", EURASIP J. Adv. Signal Process. 2013:103 (Hohner D6 recordings)

| the real instrument | Funk Clav |
| --- | --- |
| 60 keys, F1 to E6, one string each | measured over F1-E6 |
| the second partial always more than 3 dB above the first, the third often above the second | second 6-8 dB above the first at every key and velocity; third 2-3 dB under the second |
| the pickup's comb: a notch at every fifth partial (A#2) | fifth harmonic 60-150 dB under the fourth |
| inharmonicity B 5e-4 (F1), 2e-4 (A#1), about 9e-5 from D3 up | the sine partials stretched by n·sqrt(1 + B n²) with B falling from 5e-4 at F1 to 9e-5 |
| partials beat at 0.5-2 Hz (up to 15 dB peak to peak), only below E4 | beating partners at 0.9 Hz on the second partial, fading out above E4; partial motion 0.6-2.2 dB (std) |
| sustain T60 up to 20 s and more in the low and middle range, shorter higher; the lowest partials last longest | the pulse decays to -100 dB over 16 s (F1) to 4 s (E6); second to fourth partials longer; upper partials die first (the lowpass sweep) |
| key release: the string's two parts join, the pitch falls three semitones briefly, the yarn damps it | key-off modes three semitones down (ratio 0.8409), 1 ms attack, about 70 ms long; 30-80 ms after the key up the note is 7-9 dB down |
| a tangent knock, energy under 1.2 kHz, audible in high notes | a 950 Hz knock (the same for every key), 45 ms |
| the amp: about -3 dB at 130 Hz, +3 dB at 4 kHz; 1 % THD, 3.6 % at fortissimo | the attitude's EQ is exactly those shelves; tube saturation 2-15 dB along worn (4x oversampled past 12 dB, so the bus costs 91 of 160 units) |

### Suitcase electric piano: Shear, "The Electromagnetically Sustained Rhodes Piano", M.S. thesis, UC Santa Barbara, 2011 (a 1974 Mark I, 88 keys)

| the real instrument | Soul Suitcase |
| --- | --- |
| Q 949 (E♭2), 731 (E♭3), 1520 (E♭4), 2175 (E♭5), 1761 (E♭6): T60 = 6.91 Q / (π f0) = 26.8, 10.3, 10.7, 7.7 and 3.1 s | the tine tone's T60 18 s at C2 falling to 3.5 s at C6 (13.5 s at E♭3, 9.8 s at E♭4, 6.2 s at E♭5) |
| inharmonic tine overtones, short-lived: the bell-like attack | a 6.27 ratio partial (a clamped-free bar's second mode, Fletcher and Rossing) dying in 0.25-0.55 s |
| the pickup distorts; the nearer the tine sits to the pickup's axis, the stronger the second harmonic | a second-harmonic FM layer (carrier 2f, modulator f) that follows the tine's decay, through the pickup curve; second harmonic -20 to -24 dB soft, -15 to -20 dB at mezzo-forte |
| bark when hit hard | harmonics 3-8 rise 16 dB from soft to hard on average (the built-in Rhodes 15.7 dB), the third harmonic to -13..-17 dB at full velocity |
| (the instrument's loudness across the keyboard) | 2.8 dB spread across E1-E6 at mezzo-forte (the built-in Rhodes 12.4 dB) |

### Felt piano: Askenfelt and Jansson, "From touch to string vibrations", JASA (1990-1993)

A softer, longer hammer contact (a few milliseconds, longer when soft) filters the strike: the
softer the felt, the lower the spectrum's upper limit. Bedroom Felt keeps the recorded grand's
partials and decays and lowers the felt cutoff to (620 + 2100 v² + 1.2 f0) Hz, so the spectrum's
top tracks the key and the touch.

### Glass: free-free bar modes 1 : 2.756 : 5.404 : 8.933 (Fletcher and Rossing, The Physics of Musical Instruments)

The strike partials of Dream Glass are exactly a free bar's (a celesta's or a glass bar's), short
and velocity-dependent (v²); the bloom is harmonic (1, 2, 3, 4 and a sub-octave) in detuned pairs
(±3-6 cents) with 0.3-0.9 s attacks.

### Numbers (`render-phrase signature`)

Under "Results" at the end of this document (the same tables `artifacts/signature-demos/index.md`
writes).

## Demos

```sh
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$TMPDIR/note-rust/capture-analysis"
cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --bin render-phrase -- \
  signature --out artifacts/signature-demos
```

Writes one phrase per instrument (a funk riff with ghost notes, dry and then with the wah pushed;
slow soul chords; a sparse pedalled felt melody; a glass arpeggio) and the same phrase on the
nearest built-in (`rhodes`, `lofi`, `glass`) for an A/B, each matched to -16 LUFS (quieter only
where a peak would pass -1 dBTP), plus `index.md`, `index.json` and `measurements.json`.
`render-phrase signature measure <id>` prints one instrument's measurements.

## Tests

- `instrument/tests/signature.rs`: the four conform to the schema, compile, fit the voice (48) and
  bus (160) budgets; their fields are characters of the same chains.
- `instrument/tests/format_modal_modes.rs`: the new mode options, their paths and cost.
- `instrument/tests/library.rs`: the ids and their characters' ids are reserved.
- `instrument-lab/tests/signature.rs`: inverted and half-cycle modes cancel; key-off modes are
  silent while held and sound three semitones down after; every instrument plays at pitch over
  its range (within 10 cents), changes timbre with velocity, stays within 6 dB of loudness across
  the range, does not alias (48 vs 96 kHz band excess under 1 dB) or click on release; a loud
  eight-note chord with the full sound stays under -1 dBTP; the clav's second partial is more than
  3 dB over the first and its fifth is notched.
- `native-audio` `library::tests::the_signature_instruments_ship_and_play_at_pitch`: with an empty
  folder the four are listed (bundled), install in a real host, play A3 at 220 Hz (the felt through
  the piano host's recordings), their fields chosen as a track's sound play, and moving the
  square's axis changes the sound; a user folder with a signature id only warns.
- `dsp` `chain_blocks.rs` (the envelope filter's known answers), `chain_allocations.rs` (no
  allocation), `mixer::tests::an_idle_chain_stops_running_and_wakes_with_the_next_sound`.

## Risks and not done

- **Tuned by measurement, not by ear.** Listen first to the clav's wah depth at pushed, the
  suitcase tremolo depth (0.85) and rate (4.4 Hz), the felt's cassette wear and the glass's chorus
  and hall.
- The clav is additive (a pulse comb plus shaped harmonics), not a waveguide string; its key-off
  is three-semitone modes rather than a joined string, and its knock is a tone, not a recorded
  thump.
- Bedroom Felt is the recorded grand, darkened; no felt-upright recordings and no mechanical or
  pedal noise.
- The suitcase's pickup asymmetry is the tine family's fixed `rhodes` curve; the second harmonic
  comes from the FM layer instead.
- Four of the twelve custom slots are taken by the bundled instruments.

## Results (November 5, 2026)

The demos (each matched to -16 LUFS; energy above 3 kHz against the whole):

| file | what plays | true peak | L/R correlation | side/mid | energy above 3 kHz |
| --- | --- | ---: | ---: | ---: | ---: |
| `01-funk-clav.wav` | A sixteenth-note funk riff with ghost notes, gently, then pushed so the wah digs in | -1.7 dBTP | 0.93 | -14.2 dB | -10.3 dB |
| `02-soul-suitcase.wav` | Slow soul chords, rolled, with a bass note under each | -3.8 dBTP | 0.57 | -5.6 dB | -53.9 dB |
| `02-soul-suitcase-built-in-rhodes.wav` | The same phrase on the built-in rhodes, for comparison | -5.3 dBTP | 0.78 | -9.2 dB | -55.9 dB |
| `03-bedroom-felt.wav` | A sparse late-night melody over soft left-hand chords, pedalled | -1.8 dBTP | 0.37 | -3.3 dB | -48.3 dB |
| `03-bedroom-felt-built-in-lofi.wav` | The same phrase on the built-in lofi, for comparison | -1.0 dBTP | 0.14 | -1.2 dB | -46.8 dB |
| `04-dream-glass.wav` | A rising and falling arpeggio over two chords, pedalled | -4.8 dBTP | 0.13 | -1.1 dB | -25.8 dB |
| `04-dream-glass-built-in-glass.wav` | The same phrase on the built-in glass, for comparison | -5.1 dBTP | 0.97 | -16.6 dB | -28.3 dB |

### Measured (the voice alone, across the range at velocities 0.3, 0.65 and 1)

| instrument | voice cost | bus cost | brightness, hard vs soft | harmonics 3-8, hard vs soft | level, hard vs soft | loudness spread | attack | attack to body | partial motion | release click | strongest alias |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Funk Clav | 37/48 | 91/160 | x1.39 | +3.8 dB | 15.0 dB | 1.1 dB | 2.0 ms | 5.3 dB | 1.3 dB | -1.0 dB | -88.7 dB |
| Soul Suitcase | 29/48 | 47/160 | x1.1 | +16.1 dB | 8.2 dB | 2.8 dB | 6.0 ms | 2.4 dB | 1.2 dB | 0.0 dB | -63.5 dB |
| built-in rhodes | - | - | x1.09 | +15.7 dB | 9.3 dB | 12.4 dB | 13.0 ms | 2.7 dB | 1.5 dB | 0.0 dB | -67.2 dB |
| Bedroom Felt | 4/48 | 55/160 | x1.26 | +8.7 dB | 16.2 dB | 3.3 dB | 15.0 ms | 9.7 dB | 1.6 dB | 0.0 dB | -90.0 dB |
| built-in lofi | - | - | x1.3 | +7.8 dB | 16.9 dB | 7.3 dB | 15.0 ms | 10.0 dB | 1.6 dB | -0.3 dB | -90.0 dB |
| Dream Glass | 31/48 | 40/160 | x1.27 | -0.1 dB | 10.1 dB | 5.2 dB | 13.0 ms | 2.7 dB | 2.9 dB | 0.0 dB | -90.0 dB |
| built-in glass | - | - | x1.0 | -0.1 dB | 4.2 dB | 3.9 dB | 4.0 ms | 6.9 dB | 1.0 dB | 0.0 dB | -87.9 dB |

### The square (each demo phrase with one axis at 0 and at 1)

| instrument | axis | loudness | energy above 3 kHz | above 8 kHz | tail after the music |
| --- | --- | ---: | ---: | ---: | ---: |
| Funk Clav | clean → worn | +0.4 dB | -1.1 dB | +9.2 dB | +1.2 dB |
| Funk Clav | close → far | +1.4 dB | -0.7 dB | -1.3 dB | +5.7 dB |
| Soul Suitcase | clean → worn | +0.0 dB | -1.7 dB | -15.0 dB | -0.2 dB |
| Soul Suitcase | close → far | +0.0 dB | +0.2 dB | -0.2 dB | +10.4 dB |
| Bedroom Felt | clean → worn | +0.0 dB | +4.6 dB | +4.0 dB | +0.1 dB |
| Bedroom Felt | close → far | +1.5 dB | -1.9 dB | -2.0 dB | +1.6 dB |
| Dream Glass | clean → worn | +0.2 dB | -0.6 dB | -2.5 dB | -0.1 dB |
| Dream Glass | close → far | +1.3 dB | -0.4 dB | -1.3 dB | -0.9 dB |

Reading the tables: "brightness, hard vs soft" is the ratio of the spectral centroid 0-60 ms
after the onset; "harmonics 3-8" the change in the energy of harmonics 3-8 against the
fundamental; "loudness spread" the range of BS.1770 loudness of mezzo-forte notes across the
keyboard; "partial motion" the standard deviation of harmonics 1-4, frame to frame after their
decay is removed (beating, chorus); "release click" how far the band above 8 kHz jumps at the key
up (0 is none); "strongest alias" the strongest 1-16 kHz peak present at 48 kHz and not at 96 kHz,
relative to the loudest partial (-90 is none). The square rows are the demo phrase with that axis
at 0 and at 1.
