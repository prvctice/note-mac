---
name: make-an-instrument
description: Build a new instrument the person can pick in NOTE's Sound panel from a description of a sound (a felt upright, a wobbly tape organ, a glassy bell). Use when the person asks for a new instrument or sound, or to change one they made.
metadata:
  title: Describe a sound
  summary: Turn your description into an instrument
  say: Make me a warm, worn upright piano
  icon: keys
---
Describe a sound in your own words and get a new instrument to play, in the Sound panel's Builder folder.

1. Say what you want to hear: what it is, how it's treated, and the room it's in.
2. Start from the closest instrument NOTE already has.
3. Shape it, play test phrases through it and measure them against what you asked for.
4. Save it as a new instrument, with a name and a few words that describe it.
5. Say where to find it, and whether NOTE is playing it yet.

## Notes for the assistant

When they ask for an instrument they mean a new entry they can pick in the Sound panel (`put_instrument`; it appears in the panel's Builder folder by its `name`), not a treatment on an existing one. A character alone is not something they can pick: characters show only on a track's sound page, which only the app launched with a hidden pro flag has.

## The shared language: three fields

The person, you and the app understand a sound through three fields. Talk in them, and keep every raw parameter underneath available.

- **Instrument**: what it is (a felt upright, a nylon guitar). In a definition: `voice` (sources, filters, envelopes), the `instrument` scope (shared LFOs, tape wobble) and the calibrated `bus` head.
- **Attitude**: how it is treated: clean or worn, gentle or pushed. EQ, compression (and pump), saturation, tape (wow, flutter, head bump, HF loss, hiss), noise floor (hiss, hum, crackle), width. Its 2D control: x clean (0) to worn (1), y gentle (0) to pushed (1).
- **Environment**: where it lives: close or far, small or vast. Rooms, plates, halls, predelay, delay. Its 2D control: x close (0) to far (1), y small (0) to vast (1). An instrument without an environment plays into the song's shared room; with one (even empty) it skips the song room.

Every field section carries `name`, a one-line `description` (at most 280 characters) and up to 8 lowercase `words`, plus its `axes` and its `chain`. Write good words and descriptions: they are how the person reads the sound. Block parameters are numbers or expressions over the field's `x` and `y`, the instrument's macro names and `sr`; that mapping is how the axes move the blocks. Each parameter has a stable id `field.block.name` (for example `attitude.deck.wow`) with a unit, range, default and glide; setting one directly overrides its axis mapping.

## Documents

- `note.instrument/1`: a definition (`id`, `name`, `voice`, optional `instrument`, `bus`, `controls`, `macros`, `variations`, `attitude`, `environment`). The stock instruments and built-ins (`get_instrument note-piano`, `note-electric-piano`, `glass` ...) are worked examples. `list_blocks` gives the voice families (each one's sources, source-slot limit and chain order, read from the engine; the `partials` and `bowed` sources included) and the chain block catalog; `list_blocks {include_schemas: true}` the full JSON Schemas.
- `note.character/1`: one field as a reusable document (`field`, `id`, `name`, `description`, `words`, `axes`, `chain`; expressions read only x, y and sr). Shipped: attitudes worn-cassette, dusty-vinyl, warm-tube-studio, lofi-sampler-pump, clean-studio, make-room-for-the-voice; environments seventies-plate, small-wood-room, big-hall, close-and-dry, cathedral.
- A phrase (for renders): `{notes: [{key, velocity 0-1, start, duration}], pedal?, controls?: {attitude {x,y}, environment {x,y}, macros, parameters, variation, reverb}, beat?, automation?, rate?, tail?}`. Times are seconds. Save one with `save_phrase: "name"` on any rendering call and pass `phrase: "name"` afterwards instead of the notes (kept in the library's `phrases/` folder, across sessions). A test phrase measures a sound; it is never music for the person.

Budgets: a voice costs at most 48 units; a bus chain (attitude plus environment) at most 160 units and 24 blocks. Errors name the JSON path of the problem (`definition $.attitude.chain[1].wow: evaluates to 3 at x = 1 ...`): fix the value at that path and try again.

## Pianos

A piano-like instrument (a grand, an upright, a felt piano, the piano on an old live radio recording) is built on the resonator family, the stock Piano's own voice: a grand synthesized from fitted tables, with its hammers, dampers, pedal and open strings. Start from the stock Piano: `get_instrument note-piano`, give the copy a new id and name, change it from there, then validate, render and `put_instrument`; it plays live and exports like any library instrument. Never build a piano on the modal, sampled or tine families: they cannot make one (no hammer, no strings, no dampers or pedal).

Shape it with the `resonator_piano` source's `hardness` (the hammer, soft felt to hard), `felt` (a felt strip between hammer and strings), `lift` (how far the dampers lift at the key up; the stock Piano's Pedal knob moves it), `sympathy` (open strings ringing through the bridge), `centre` (the lows imaged in the middle), `damper` and `gain`; the voice's own `lowpass` and `low_shelf`; the envelope's level; its macros; and its own attitude and environment. A record's character (tape, EQ, a desk, a studio room) belongs in the attitude and environment, not in a darker voice. The strings themselves (their partials, decay, detuning, soundboard and tuning) are the fitted tables' and are not open. `list_blocks` gives every parameter's range and default, read from the engine.

## Workflow

- **Inspect**: `list_instruments`, `get_instrument`, `list_characters`, `get_character`, `list_blocks`, `describe_parameters`.
- **Edit**: write or change the definition JSON (start from a built-in or a library instrument; give it a new id). Never edit files in the library folder directly: `validate_instrument` checks a definition without writing, `patch_instrument` changes a library instrument by JSON Patch or merge patch and writes it only when it checks.
- **Validate and render**: `render_phrase` with the inline `definition` (nothing is written). It renders silently through the app's engine and returns a WAV path plus measurements: loudness, true peak, per note pitch, onset, decay and partials (the first 12 notes; `detail: "minimal"` returns only the path, loudness and peak, `detail: "full"` everything). Try characters on with `characters: [{character: "worn-cassette"}]` and move the axes in `controls`. Each result's `not_included` says what the live app adds that the render left out; to hear what a track really plays, pass `track` (its Sound panel fields, pad, effects rack, strip, master rack, master and limiter, read from the open song).
- **Measure**: read the numbers against intent. For a finished record use `compare_tone` (no transcription: spectrum by octave, brightness, decay, movement, width, a noise floor only where it found real silence, and the feel: distorted, bell-like, plucked or soft, beating, held in). Give it the instrument (or inline definition) and a phrase instead of a WAV and it renders first, so a tuning round is one call. `compare_to_reference` is for a recording of exactly the phrase you render.
- **Write**: `put_instrument` or `patch_instrument` (validated, then written atomically; samples before the definition), `apply_character` (one field; a built-in needs `save_as`), `put_character`. The app picks the folder up; the result says where the person finds it.

## Is it playing?

A write is not proof that the app plays it. Each instrument's `live` says what the running app last made of it (`playing`, `parked`, `loading`, `last-good`, `refused`, with its reason); right after `put_instrument` or `patch_instrument` it reads `pending` (the app has not read the new files yet: ask `get_instrument` again in a second or two). `live` cannot tell a closed app from an idle one. Say it is written; never say it is playing unless `live` says so.

## Racks and saved chains

Every Mixer strip (each track, the drums, the master) has its own effects rack: a chain of units such as a phaser, tape or a plate, which `get_song_sound` reports and `render_phrase` with `track` plays (the track's rack and the master rack). Saved chains, the ones a rack loads by name, can be read and written with `list_chains`, `get_chain` and `put_chain`. You cannot yet edit the racks in a song: the person does that on the Mixer.
