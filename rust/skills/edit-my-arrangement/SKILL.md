---
name: edit-my-arrangement
description: Read and change the open NOTE song's timeline: place, move, transpose, retime or fix MIDI notes, choose takes, and move, duplicate, split, loop or trim parts. Use for notes, parts, keyframe volume automation, fades and ducking.
metadata:
  title: Edit my arrangement
  summary: Arrange notes, draw volume curves and fade tracks
  say: Move the chorus up an octave
  icon: arrange
---
Change what's on your song's timeline by asking: notes, their timing, pitch or loudness, takes and parts.

1. Say what to change, and where: the track and the bars.
2. NOTE reads the song as it is now: its tracks, notes, parts and tempo.
3. The change is made on the timeline, and you can undo it in NOTE like any edit.
4. If the song changed in the meantime, NOTE reads it again before going on.
5. Say what changed, by track and bar.

## Notes for the assistant

Use `get_song_arrangement` to read the current tracks, MIDI notes, parts (`regions`) and tempo. `edit_song_arrangement` places notes, changes their timing, pitch or velocity, selects takes and edits parts. Timeline tracks and note beats count from zero. Song bar numbers start at one. Read the song again after a conflicting edit before deciding whether the original request still applies.

- Each edit carries the session, song ID and revision of your latest read, and is one entry in NOTE's undo history.
- The person counts bars from one, as the song does; note beats in the tools count from zero (bar 1 starts at beat 0).

## Volume automation

Read the `automation` map from `get_song_arrangement`. Each strip uses [absolute beat, linear gain] pairs. Beat 0 is bar 1. A beat is a quarter note. Bar N starts at (N − 1) × `beats_per_bar`, which `get_song_arrangement` gives (4 in 4/4, 3 in 3/4 and 6/8). Gain 1 keeps the fader level and 0 is silence. A lane holds its first and last levels beyond its points. Use `track0` for the first track, `drums` for the kit or `master` for the whole mix.

For a live song, pass one of these actions to `edit_song_arrangement` with the latest session, song_id and revision. Read back the edited lane and revision. For an arranged copy, supply an ordered `automation` array to `sequence_song_copy` with the parts. Its beats refer to the new timeline. Unmentioned strips retain their original curves. A copy leaves the open song alone.

- Fade in the whole mix over two bars of 4/4 with `{"kind":"fade_in","strip":"master","start":0,"end":8}`. For the outro, use `fade_out` ending at the song length. Fades replace points within the interval.
- Duck the second track for one bar of 4/4 with `{"kind":"duck","strip":"track1","start":16,"end":20,"depth_db":-6,"ramp_beats":0.5}`. It returns to the existing curve. Defaults are −12 dB and one eighth of the span on each edge.
- Replace a complete lane with `{"kind":"volume","strip":"drums","points":[[0,1],[12,1],[13,0.5],[16,1]]}`. Keep up to 512 points in strictly increasing beat order inside the song.
- Remove one lane with `{"kind":"clear_volume","strip":"drums"}`. Check inherited curves when changing the length of a copy. A previous outro may need to move.

The `lanes` map holds the song's other automation: pan, reverb, low cut, sends and effect controls, each as places along that control from 0 to 1. The person draws those in Tracks, from the name of a track's lane; these tools read them and leave them as they are.

Use editable curves for sequencing. The fades in `master_song_export` are additional processing on the exported file. Avoid applying the same fade twice.

## Racks

Every Mixer strip (each track, the drums, the master) has its own effects rack: a chain of units such as a phaser, tape or a plate, which `get_song_sound` reports and `render_phrase` with `track` plays (the track's rack and the master rack). Saved chains, the ones a rack loads by name, can be read and written with `list_chains`, `get_chain` and `put_chain`. You cannot yet edit the racks in a song: the person does that on the Mixer.
