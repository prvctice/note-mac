# Living Garden

Flowers in rain. Notes add showers and a wave of light and distortion; rain, film softness and breeze are settings.

`app-scene.ts` is the scene NOTE loads. `botany.ts` builds the petals, stems and springs, `grass.ts` the blades, `rain.ts` the drops and their collisions, `lens.ts` the water on the camera glass, `optics.ts` the soft rear image, depth of field, bloom and grain, `response.ts` the musical attack, hold and release, and `quality.ts` the render scale. It is a physically inspired simulation, not a fluid solver or a traced lens.

`assets/poppy-tissue.png` was generated with an image generation tool for this scene.

## Development files

- `index.html` and `garden.js` are a standalone study page (`/scenes/living-garden/`).
- `node scenes/living-garden/verify.mjs` checks collisions, springs, response and lens water with a fixed seed.
