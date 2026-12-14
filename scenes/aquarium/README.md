# Aquarium

Local study: `/scenes/aquarium/`. Play the water, A–L, or **Play a little**.
The production adapter is `app-scene.js` and is loaded by NOTE's Aquarium scene.

The image is assembled from independently swimming, closed 3D fish bodies,
translucent photo-textured fins, two directional light fields with fish shadows,
participating water, depth-dependent optical softness, bloom, red halation and
film grain. Music widens the optical footprint and lengthens light trails.

Clear water uses a separate closed, bowed glass pane with physical
transmission, reflection, dispersion and absorption. Its reflections are added
after the soft tank image, so the pane can occupy a different focus plane.
Each fish vertex is projected through the water interface by solving Snell's
law. The apparent magnification and the fixed pane's weak prism distortion
depend on the vertex's depth, rather than moving the finished image as a whole.
Illuminated suspended matter has its own focus and tests against fish depth.
The rear overhead source transmits through fins; the front source lights scales.
Highlights use a color-preserving tone curve to retain deep reds and golds.
The `?glass=legacy` study route retains the earlier treatment for comparison.
Fluted glass uses that treatment to preserve its ridged blocks.
This is a rasterized real-time approximation; it is not path tracing.

## Asset provenance

All photographic assets used by this scene were generated with the built-in
image tool for this project. No Fal service or API key is required. The user's
reference photographs guided mood, lighting and material behavior; they are
not embedded as the moving scene.

- `fish-atlas.png`: six fish specimens, transparent atlas, 2 columns × 3 rows.
- `anatomy.json`: closed meshes fitted to each atlas specimen's body profile.
- `anatomy.blend`: editable source geometry, retained for development only.
- `tank-photo.png`: empty dark tank and gravel photographic plate.
- `glass-surface.png`: pane roughness, surface relief and illuminated deposits.
- `room-reflection.png`: dark room environment used by the physical pane.
- `fish-angles.png`, `fish-body.json`, `tank.jpg`: earlier look-development
  experiments, not included in the production release.

Rebuild geometry with Blender in background mode, passing the output path:

```sh
blender --background --python scenes/aquarium/tools/model-fish.py -- /absolute/path/to/scenes/aquarium/assets/anatomy.json
```

Three.js is vendored in `../shared-pool/vendor/`; its license is retained there.
The study plays the same synthesized Grand Piano as the web app. Run `npm run build` before serving the study locally.

## Review boundaries

The photographic material match remains a visual review task. Successful
loading, adequate frame rate and passing integration checks do not establish
photorealism. Body/fin transitions at oblique angles, foreground anatomy,
glass readability and overhead lighting should be reviewed in moving playback.

`node tests/aquarium-motion.mjs` simulates five minutes at maximum swim speed,
including a landscape-to-portrait resize, and checks continuity, independent
paths, diving and clearance from the front pane. Integration checks are
`tests/scene-preview.cjs`, `tests/recording-safety.cjs` and
`tests/visualizer-persistence.cjs`. Browser playback and an audible exported film
are separate checks from those automated tests.

## Print and musical light

**Seventies film** adds a warm print response, red highlight scatter,
correlated emulsion grain, subpixel gate weave and slow exposure breathing.
It is an artistic treatment, not a calibrated named film stock. Zero keeps the
original print finish. Fish animation stays continuous; only grain changes
at 24 Hz. The default is now 85%, at the user's request.

**Musical light** drives four colored lights with smooth attack, held-note sustain,
and a release that settles to darkness. Acid green, cyan, violet, red and amber
reach the scales, fins, suspended matter and water surface through the same
spatial light field. Dragging a held note guides its source. Default: 65%.
The rippling upper surface uses the same wave slopes that bend the light shafts.

**Light stretch** now controls a separate multiscale highlight convolution.
Notes spread bright radiance into long smooth streaks with red halation; the fish
body is not repeatedly sampled across the performed streak's length. Its quiet
optical softness remains. These are rasterized approximations, not path tracing.

The soft lens pass runs at 75% resolution in clear water; the physical pane and
film grain remain at full resolution. Fluted glass keeps its full-resolution
lens pass to preserve ridge detail.

## Opal alternate look

Choose **Aquarium → Glass → Look → Opal · light through glass** in NOTE.
**Original · deep water** retains the existing dark aquarium. The look is saved
with Aquarium's scene settings and setups; switching keeps the school moving.
Local entry: `/?scene=aquarium&look=opal` or the standalone
`/scenes/aquarium/?look=opal` study.

Opal adds a procedural rear light field shared by the fish and background,
more transparent fin membranes, clearer front glass, fine rear plants, and an
animated upper reflection sampling the living fish pass. Rose, pearl and gold
light refracts through the water while notes retain the existing light response.
The supplied photographs are visual references, not embedded scene plates.
`opal.js` is included by the release builder's recursive module discovery.

Opal's **Musical light** uses a more saturated cyan, acid green, rose/red and
amber palette. Notes illuminate finite depth lanes with directional light and
moving caustics on the fish. Lit pigment becomes strongly saturated while the
unlit side remains shaded; water and rear-pane spill stay faint. Fish and
water use shadow maps, with an artistic approximation for the colored lamps.
Held chords sustain the light; release leaves a roughly 2.6-second exponential
afterglow. Set Musical light to zero for the quiet daylight look. Original
retains its prior palette and timing.

The Tokyo shop / 16mm pass uses soft emissive city-light planes with analytic
ray intersections for the bowed front pane and wavy upper surface. Narrow caustics
and a shadowed shaft are integrated along refracted water rays. This remains
hybrid rasterization, analytic light reflections and volume ray marching, not
full scene path tracing. Surface crests produce sparse moving glints. A higher
highlight threshold isolates the stronger bloom from the dark water; bright
fish and lamps create red halation and optical streaks. The existing Film
control now also scales Opal's denser print, 24 Hz emulsion grain and gate weave.

Opal's final film diffusion now samples the completed glass image before the
print curve and grain, so pane reflections and regenerated surface highlights
share the same soft lens as the fish. The Softness control widens this aperture;
broad highlight scatter creates colored overexposure and halation. Neon spill
samples two water depths and the volume scattering is stronger, restoring a
colored water glow alongside the saturated fish while keeping shadowed lanes.

Opal's bloom, highlight streaks, optical diffusion and lingering light history
now align vertically with the overhead lamps. The longest glow samples upward
from each pixel, so the visible trail falls downward from its source. Original
keeps its existing horizontal optical treatment.

The city lights now sit on three receding, angled planes beyond the rear glass,
viewed through the refracted camera ray. Broad out-of-focus areas replace both
the front-pane neon outlines and the repeated vertical rear-glass bands. A
subtle floor with fish shadows recedes toward the rear pane, plant contrast is
reduced, and Opal exposure is lifted by roughly one third of a stop. Fish,
vertical musical trails and the soft film treatment are retained.

Opal is the default Aquarium look; Original remains selectable. The Pool metal
badge floats just below the surface and reflects the green street glow and
note-driven right-side warm backlight. First visits open on Aquarium and tour
Pool / Living Garden every 30 idle seconds; input ends the tour permanently
for that visit. Saved scenes and reduced-motion preferences are respected.
