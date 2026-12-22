# Aquarium

Swimming fish behind glass, lit by the music. `app-scene.ts` is the scene NOTE loads; the other modules draw the fish, water, glass, lights and film treatment. The fish are closed 3D bodies with photo-textured fins; glass, refraction and light are real-time rasterized approximations, not path tracing. Looks are **Opal** (default) and **Original · deep water**.

## Development files

- `index.html`, `study.js` and `specimen.html` are standalone study pages (`/scenes/aquarium/`, after `npm run build`).
- `tools/model-fish.py` rebuilds the fish geometry in Blender: `blender --background --python scenes/aquarium/tools/model-fish.py -- /absolute/path/to/scenes/aquarium/assets/anatomy.json`
- `assets/anatomy.blend` is the editable source geometry.
- `node tests/aquarium-motion.mjs` checks swimming over five minutes.

## Assets

All photographic assets in this scene were generated with an image generation tool for this project; no service or API key is needed to use them. `fish-atlas.png` holds six specimens, `anatomy.json` the meshes fitted to them, `tank-photo.png` the empty tank, `glass-surface.png` the pane and `room-reflection.png` the room it reflects. Three.js is vendored in `../shared-pool/vendor/` with its licence.
