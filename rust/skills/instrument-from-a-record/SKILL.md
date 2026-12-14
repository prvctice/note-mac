---
name: instrument-from-a-record
description: Shape a playable NOTE instrument using a recording as a tone reference. Use for sound design, matching a tone or room, or sampling clean notes the musician recorded on their own instrument. For a record or mix, use measurement and synthesis only.
metadata:
  title: Build an instrument
  summary: Use a recording as your guide
  say: Build a piano with this warmth
  icon: record
---
Use a recording to guide the tone of a new instrument or shape one you already play. NOTE synthesizes sounds inspired by records and mixes. Only clean notes you record on your own instrument become samples.

1. Choose a recording and point out the sound you like.
2. Find out which parts of the sound NOTE can measure.
3. Build a playable sound or adjust the tone and space around an existing one.
4. Compare it with a full, clear passage of the recording.
5. Hear what changed, learn where the match falls short and find the instrument in Sound.

## Notes for the assistant

For the three fields, the documents, the budgets, pianos and the write workflow, read the make-an-instrument skill too (`get_skill` with `make-an-instrument`). Pass a local path when the musician supplies a reference file.

## Capture: from a recording to an instrument

- `analyze_audio` first: it says what the recording is (single notes, a strum, a mix), what it measured in each field, what it could not measure and how to record better.
- Single clean notes (low, middle and high; a few velocities) give a playable sampled instrument: `capture_instrument` (room auto, baked or dry; reverb fdn or impulse). A strum, chords or a whole mix give a character only: `capture_character`, optionally applied to an instrument ("give my Rhodes a warmer room sound"). On a finished record it fits the record's treatment (EQ, a slow level-holding compressor, width) against the instrument it is applied to, or the nearest built-in, and says what it left out on purpose (it never cuts the top to match a darker record).
- Neither adds hiss, hum or crackle unless the person asks: then pass `include_noise: true`.
- Fits take 10-25 s and report progress. Read the fit report: each quantity's status (reproduced, approximate, default, not_reproduced) and the `could_not` list. Tell the person plainly what came back and what did not.
- Then refine by hand: render, compare, adjust parameters, write.
- Never build a sampled instrument from a commercial recording (a record, a song, a film): synthesize instead, with a family voice matched by measurement, and keep no audio from it. Capture samples only from recordings the person made of their own instruments.

## Matching a record

- When the person asks for an instrument from a record, they mean a new entry they can pick in the Sound panel (`put_instrument`), not a character on one of NOTE's own.
- Match a loud, full passage, where the instrument plays out (`compare_tone`'s `reference_range` picks it), not a quiet intro, a fade-out or a worn stretch. The record's wear is not the instrument.
- Keep it warm and clear. A thin, hissy match sounds like a tin harp through a phone: when in doubt, err toward body and clarity.
- A piano on a record is built from the stock Piano on the resonator family (make-an-instrument's Pianos), and the record's character goes in its attitude and environment.

## Is it playing?

A write is not proof that the app plays it. Each instrument's `live` says what the running app last made of it (`playing`, `parked`, `loading`, `last-good`, `refused`, with its reason); right after `put_instrument` or `patch_instrument` it reads `pending` (the app has not read the new files yet: ask `get_instrument` again in a second or two). `live` cannot tell a closed app from an idle one. Say it is written; never say it is playing unless `live` says so.
