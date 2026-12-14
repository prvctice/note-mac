# Signal

A note-reactive footage scene in NOTE. Open `?scene=signal&mix=1` or choose Signal in the scene menu.

The default mix contains 66 edited excerpts from 48 original takes. Each shuffled pass shows all 48 originals before revisiting alternate excerpts, separates neighboring subjects, and resumes its saved position on a later visit. Most passages last 3.75–5.5 seconds. A strong musical accent can advance in the final quarter of a shot; Previous/Next gives manual control. The original footage is unchanged.

Luminance sorting, displaced motion blocks and temporal feedback destroy and reform the image. Distinct note attacks vary in strength, with regular full-intensity accents; a brief clean glimpse reveals each incoming shot. Sustained audio responds to rises in energy instead of staying at maximum. Source-derived color, saturation, grain, weave and halation surround the effect. Footage covers the stage without letterboxing.

Controls select Liquid signal, Rupture or Phosphor; adjust Breakup, Afterimage, Drift and Film character; or open a local image/video for the current tab. Videos play silently beneath the selected instrument or audio track. Local file selections are not persisted.

## Validation

Run `node tests/signal-order.mjs`, `node tests/signal-dynamics.mjs`, `node tests/scene-preview.cjs` and `node tests/visualizer-persistence.cjs`. Serve `tests/signal-browser.html` for live media/input checks and `tests/signal-playlist.html` for transitions and navigation. Browser tests are excluded from the release.

The renderer uses WebGL 2 with bounded luminance sorting, motion estimation and double-buffered feedback. Notes and decay use elapsed time. Deactivation pauses media and clears envelopes; activation restores held notes. Only the current and upcoming passages are loaded. Source attribution is in `assets/CREDITS.md`.

## Media storage

Video files are hosted under `https://prvctice.com/note/scenes/signal/assets/` (releases before the system-pass layout: `note/experiments/signal/assets/`) and excluded from Git. A fresh checkout can restore the exact release inputs with `node scripts/fetch-signal-media.mjs`. The manifest records sizes and SHA-256 checksums; existing modified local files are preserved and reported. Run with `--check` to verify local copies without downloading. Then build normally with `node scripts/build-release.mjs --base=/note/`. Posters and the editorial shot list remain in Git.
