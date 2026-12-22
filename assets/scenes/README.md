# Scene browser images

One still per scene, used for both the gallery card and the large preview; no live renderer runs in the menu. Each was captured from the scene itself or from a screen recording of it.

`halation.jpg` is a 1280 × 720 frame rendered by Halation in the foil cue at medium intensity. With seed 1925, advance 19 frames at 30 Hz. Before frame 5, play MIDI pitches 36, 48, 55, 60, 64, 67, 72 and 84 at velocity 0.66. Release them before frame 15. The scene's five light maps come from the equations and seeded noise in `scripts/render-halation-lights.mjs`. Regenerate them with `node scripts/render-halation-lights.mjs` and FFmpeg. No input images are needed.

`aquarium.jpg` shows fish textures, tank and glass generated for the scene.
