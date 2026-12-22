# Pool

The Pool scene and the renderer it shares. One camera, mesh, floor, key light and captured environment serve the whole picture: a mirrored pass for reflection, a depth pass for submerged geometry, and a water surface that absorbs and refracts by depth, finished with one tone curve and bloom. A wave field with a velocity grid gives ripples and currents; duck meshes float on it, or Beams stands in as columns of light. It is raster rendering with planar reflection and screen-space refraction.

`scene.ts` is the scene NOTE loads. `waves.ts`, `water-geometry.ts`, `ball-motion.ts`, `beams.ts`, `atmosphere.ts`, `dreams.ts` and `logo.ts` are its parts.

## Development files

- `index.html` and `study.js` are a standalone lighting study.
- `water-geometry.test.mjs`, `ball-motion.test.mjs` and `beams.test.mjs` run with `node scenes/shared-pool/<name>`.

Three.js 0.180.0 is vendored in `vendor/` with its MIT licence; nothing loads from a CDN.
