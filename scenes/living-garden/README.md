# Living Garden — rain study

Local standalone NOTE visual study. Serve the repository and open
`/scenes/living-garden/` (current preview: port 8899).

Seventeen established flowers, 183 individually sprung petals across open poppies, narrow daisies, and cupped blooms, a cream/red/yellow/
orange/cobalt palette, a blue atmosphere, and a grounded bed of swaying grass. The cream flower is lowered into the canopy. A gentle ambient shower keeps the garden moving; notes add finite
showers and an immediate wave of image distortion and color-separated light. Steady rain is adjustable. Touch a bloom
or use A–K to send a localized shower and rain-driven movement through it. MIDI
note-on messages do the same when a keyboard is connected and permission is
available. The experiment does not produce audio and is not yet a registered
scene in NOTE's main scene selector.

## Implementation

- `botany.js`: continuous radial petal meshes, curved stems, leaves, pollen,
  surface shading, damped springs, and flexible petal curvature.
- `grass.js`: instanced curved blades with shared flowing wind.
- `rain.js`: swept-segment intersections against lower-resolution versions of
  the moving petal surfaces; reflected spray; attached draining beads; clear reflected droplets and a shared impact-energy envelope.
- `lens.js`: pinned/slipping water on the camera glass, bounded droplet recycling.
- `optics.js`: a separate half-resolution garden capture projected as a distorted,
  vertically smeared color reflection behind the actual geometry; note energy
  drives this rear layer while foreground wobble is reduced to 16%. Low notes
  stretch the rear exposure; high notes tear it into smaller folds. Also depth-of-field, quarter-resolution highlight bloom, restrained
  highlight dispersion, a continuous drifting moisture field, broad lens scatter,
  coarse 18 fps film grain, slight gate weave, stronger defocus, broken pencil
  contours, exposure smearing, and local lens-drop refraction. Periodic horizontal
  wave/band terms were replaced with two-dimensional turbulence. No background sun, rainbow arc, or individual colored mist sprites.
- `response.js`: immediate note attack, held-note sustain, release, and a bounded
  pool of spatial ripples. Low notes move the deeper layers in broad rolls;
  high notes add tighter curls and animate foreground pencil contours; chords
  blend the voices. This response is independent of rain flight time.
- `garden.js`: scene, timing, controls, drag-to-brush interaction, subtle pointer parallax,
  MIDI, and diagnostics.

The lower, closer camera crops into a loosely grouped flower bed. The mood-board
direction uses saturated dye colors and dark foliage rather than pastel light. Grass extends
beyond the frame over an opaque green ground; the foreground is never blue.

This is an interactive physically inspired simulation, not a fluid solver or
an optically traced lens. Collision proxies approximate the visible surfaces;
the generated tissue supplies visual detail rather than changing collisions.
Beads drain toward the petal base. Spray droplets are ballistic after their
initial impact; secondary spray-to-flower collisions are not simulated.

`assets/poppy-tissue.png` was generated with the built-in image generation tool
for this study. It is a fictional ivory botanical surface map, sampled within
its central region. The user's reference photos are not bundled or uploaded.

## Validation

Run `node scenes/living-garden/verify.mjs` from the repository root.
The seeded test checks surface collisions, bounded spring deflection, recovery,
rain-off behavior, pause, finite transforms, unchanged established scale,
concurrent note showers, impact-driven atmosphere, return to silence when
steady rain is disabled, plus immediate musical attack, hold, release, and
bounded chord response, independent bass/treble voices and blended chords, plus lens water motion, recycling, bounds, and pause.

Browser-reviewed at the narrow default viewport and 1280 × 800. Tested shower
interaction, softness, pause/resume, and rendering. Live diagnostics are on the
canvas as `data-fps`, `data-impacts`, and `data-deflection` (updated each second).
Hardware MIDI remains unverified. This preview is not deployed.

## NOTE integration

Living Garden is available in the main app scene picker. `app-scene.js` adapts the shared botanical, rain and optics modules to the host animation clock, note-on/off, drag and recording canvas. Rain, film softness and breeze persist per scene. The standalone study remains available for visual experiments. Lens water includes varied large drops and blurred trailing rivulets.

## Performance pass

Main-app renderer adapts its drawing-buffer pixel ratio between 0.65 and min(devicePixelRatio, 1.25), with a warmup, sustained-load detection, and slower quality recovery. Flowers use 22×20 petal grids instead of 38×34; collision proxies are unchanged. The soft rear projection refreshes at 20 Hz, with eight smear samples instead of sixteen. Final depth blur uses twelve disk samples instead of thirty-two. Collision normal-buffer recomputation was removed: ray intersections derive face normals from the deformed positions.

Local in-app browser measurements at a 1440×900 viewport: approximately 30.6 fps / 2.2 ms CPU before, 64.2 fps / 1.1 ms CPU after at an adaptive pixel ratio of 0.85. These are short local observations, not guarantees for physical phones or all scene/thermal conditions. Canvas data-fps, data-cpu-ms and data-pixel-ratio expose ongoing two-second measurements.

## Playability pass (2026-09-25)

Output is unchanged; only work that could not affect a pixel was removed.

- Rain collisions test a drop's path against each petal's bend-padded local box, then only the row bands it crosses. On a seeded 4,000-frame run with rapid chords, every impact, petal deflection, spray and bead position matched the previous code; rain step time fell from about 7.1 ms to 1.7 ms (p95 10.7 to 3.1 ms, server CPU).
- The final lens shader reads the depth under each pixel once instead of per ripple, and skips empty ripple slots, invisible lens drops and dry rivulet lanes. Headless Chromium frames compared at 0 differing pixels, with and without notes and lens water.
- The output canvas no longer requests multisampling; it only ever receives one full-screen quad.
- Leaving the scene shrinks its render targets and drawing buffer to 1×1; returning reallocates them. The shared pool does the same while another scene is showing.

## Rain on the glass

Drops land on the camera glass on their own while steady rain is on (none when it is at zero), and every note throws one more at it. Sizes are mostly fine mist with a few large drops, and each drop gets its own squash, lobes, lean and thickness, with a sagging lower half. Drops that touch pull together, and enough water tips a bead into a runner that stretches into a short streak. Each drop is a small ball lens: it shows the garden shrunk and upside down, with a dark rim, a highlight and a focused crescent of light on its lower edge. Drops above a size threshold hold, then break loose and run down with a stutter, leaving a thinning wet trail and sweeping up the beads they cross. The drainage streams keep their wash cycle and now carry a faint edge and highlight. Everything lives in the existing final pass: the drop loop skips pixels outside each drop's bounds, and no buffers were added.
