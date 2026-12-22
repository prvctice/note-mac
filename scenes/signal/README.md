# Signal

Footage that notes break apart and remake: luminance sorting, displaced motion blocks and feedback, with grain and halation. A strong accent can move to the next shot. The visual panel also offers a folder of videos, a camera and street cameras; see [the scene guide](../README.md).

`app-scene.ts` is the scene, on the shared [WebGL 2 layer](../gl/README.md). `playlist.ts`, `collection.ts` and `shots.ts` choose the excerpts: every original take plays before an alternate excerpt repeats, neighbouring subjects are kept apart, and the position is remembered.

## Media

The clips are not in Git. A fresh checkout restores them with `node scripts/fetch-signal-media.mjs`, which checks sizes and SHA-256 against `media-manifest.json` (`--check` verifies without downloading). Source attribution is in `assets/CREDITS.md`.

## Development files

`node tests/signal-order.mjs` and `node tests/signal-dynamics.mjs` check the playlist and response. `tests/signal-browser.html` and `tests/signal-playlist.html` are browser harnesses, left out of releases.
