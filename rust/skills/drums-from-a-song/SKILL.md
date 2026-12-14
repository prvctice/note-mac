---
name: drums-from-a-song
description: Analyze a reference groove and build editable drum steps for the musician's own kit. Use for a beat, groove or drum pattern based on a recording, or to change individual hits.
metadata:
  title: Build a drum groove
  summary: Hear the rhythm and sketch it on your kit
  say: Build a groove with my kit
  icon: drums
---
Use a recording as a rhythm guide. Your kit plays the groove at your song's tempo. You can move, add or remove every hit.

1. Choose a recording and a passage you like.
2. Estimate the tempo and listen for the kick, snare and hi-hats.
3. Check the patterns already in your song.
4. Add an editable pattern using your kit.
5. Show which passage guided the groove and where it starts in your song.

## Notes for the assistant

For a request to put drums from a reference into the open song, call `analyze_drum_reference` with the local file. Give it a downbeat if the musician specified a passage. Otherwise let it find a rhythmic passage and estimate the tempo. Review its kick, snare and hi-hat estimates, then use `get_song_drums` and `put_song_drums` to apply the pattern as editable sequencer steps. The project plays its own kit at its own tempo. Tell the musician which passage you used and where the pattern landed. The same drum tools can read and edit a pattern without a reference.

Use `edit_song_drum_steps` to revise individual hits in an existing pattern.

- Pass a local path when the musician supplies a reference file.
- Writes carry the session, song ID and revision of your latest read. If NOTE says they changed, read the song again before writing.
- `put_song_drums` keeps the earlier patterns, and one Undo in NOTE takes the placement back.
