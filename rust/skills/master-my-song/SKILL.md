---
name: master-my-song
description: Master the open NOTE song into one finished WAV at a loudness and peak target, and report how it measures. Use when the person asks for a master, a final bounce, a loud or streaming-ready version, or a WAV of the whole song.
metadata:
  title: Master my song
  summary: A finished, loud, clean WAV of the open song
  say: Master my song for streaming
  icon: master
---
Turn the song that's open in NOTE into one finished WAV file, as loud as you ask for and never clipping.

1. Say how loud you want it, or where it's going. Streaming is a good default.
2. NOTE reads the song as it plays now.
3. If you ask, the level or pan of a track or the drums changes, for this master only.
4. The song is bounced through your mixer and mastered to that loudness and peak, as a new WAV.
5. You're told where the file is and how loud it measured.

## Notes for the assistant

When the musician asks for a final master, read the open arrangement, then call `master_song_export` with its session, song ID and revision. Use the musician's loudness and peak targets when supplied. The optional mix settings adjust track and drum levels or pan for that export. Give the musician the new WAV path and its measured loudness and true peak. If the peak ceiling limits the attainable loudness, report the achieved value.

- Read the open arrangement with `get_song_arrangement`.
- Without targets the master aims at -14 LUFS integrated with a -1 dBTP ceiling, the usual streaming levels.
- The export is a new, verified 24-bit, 48 kHz stereo WAV; the song in NOTE stays as it plays. An existing file is never overwritten: a second master of the same name gets a number.
- `get_song_sound` reports each Mixer strip's effects rack and the master rack; the person edits those on the Mixer.
