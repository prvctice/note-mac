# Pool companions

Original models created in Blender 5.0.1, without downloaded assets.
`rubber-duck.blend` preserves the editable duck; `pool-pets.blend` includes the duck
and koi scenes. `rubber-duck.glb` is a portable duck model. Browser meshes contain
world-space position, normal, linear color and roughness:

- `duck-mesh.json`: 5,361 vertices / 10,702 triangles.
- `koi-mesh.json`: 5,470 vertices / 10,832 triangles; ivory and vermilion coloring.

Visual → Pets offers None / Ducks / Koi on Pool. Existing Ducks selections migrate
naturally to Ducks. Each kind loads only on selection, then remains cached for reuse.
None and other grounds stop pet simulation/rendering. Koi own three textures and framebuffers; the duck owns five of each, including
a 3-by-1 double-buffered buoyancy state. Each owns one depth renderbuffer and mesh buffers. At most two
kinds are cached. There is no per-frame GPU-to-CPU readback. Duck picking reads one state texel
and one alpha texel on pointer-down only.

The browser renders live meshes into a 2304 × 768 RGBA8 atlas for the duck, mirrored view and projected shadow, or
a 1280 × 640 surface for two close-up koi, each with 16-bit depth,
then composites them into Pool. Continuous yaw replaced the original stepped image
views, which remain only as reference assets. Material lighting includes diffuse
bounce, GGX-style highlights and local note light. The duck uses a higher camera angle, a separate mirrored-camera mesh pass,
and a directional projection of its geometry for the floor shadow. Reflections
use water-normal distortion and restrained Fresnel opacity. The duck reflects
the same procedural strip/softbox/panel environment as Pool. These are raster
approximations: no path tracing, captured environment or self-shadow map.
The soft floor shadow is composited over the water rather than included in its
full transmission calculation.

The duck is 36% smaller than the oversized pass (two successive 20% reductions), with a draggable position.
It can drift or be dragged off-screen without frame bounds or automatic wrapping.
Perspective scaling stops changing beyond the viewport to avoid inverted geometry. Portrait layouts cap its size to the available width.
The duck has brighter yellow rubber. Click/touch its body and drag to move it;
release to resume drifting. The grab offset is preserved and the target is followed
smoothly. Water gestures outside the mesh still play notes; dragging the duck does
not. Pointer cancellation, lost capture and window blur release the grab.
Picking approximates the small wave-driven bob/roll at the silhouette boundary.
Geometry below z=0.24 is clipped with a darker wet band. The old drawn oval
contact ring and flipped/compressed sprite reflection have been removed. Their projected contact point now
matches the water displacement center. A broad, gentle signed displacement
excites the live wave field around each duck; bob/roll sample that field. This is
an approximate floating-body wake, not a full displaced-volume collision solver
or airborne splash simulation.

Koi propel themselves, steer away from edges and each other, and bend their tails.
Close-up detail adds modeled lips, barbels and gill seams, with procedural scale
relief and fin rays in the lighting shader. The detail-koi.py script reproduces the
mesh export in Blender; scales are shader detail, not individual geometry. They render
beneath a blue-green absorption veil with ripple-driven refraction and no above-water
reflection. Koi do not use the duck contact-ring or wake forcing. Koi separation is steering, not collision physics. Tail normals use an approximation during deformation.

Previous three-duck validation (before the oversized single-duck change): JavaScript syntax, whitespace and weather scheduler checks passed.
Larger-duck shader startup and a 12-second six-note/rain check had no captured WebGL
errors/warnings; 8.3 ms median and 9.2 ms p95 frame intervals, with counts unchanged
at 22 textures / 20 framebuffers / one main allocation and zero active notes afterward.
The warmed Koi run also measured 8.3 ms median / 9.2 ms p95, with unchanged
25 textures / 23 framebuffers / one allocation after both kinds had loaded. All
active notes cleared; None/Ducks/Koi switching was checked in the browser.
These are desktop smoke checks, not mobile/thermal certification. Prior measurements
in tests/WATER_PERFORMANCE.md concern the water without companions.

Deployment requires scenes/galaxy/pool-ducks.js (was duck-renderer.js) and both *-mesh.json files alongside main.js
and index.html. Blender, GLB and PNG files are authoring/reference deliverables and
are not fetched by the app.

Close-up koi validation: mesh indices/finite data, JavaScript syntax and whitespace
checks passed. A 12-second six-note/rain browser run measured 8.3 ms median and
9.1 ms p95 frame intervals; 22 textures / 20 framebuffers / one allocation stayed
constant and active notes returned to zero. The shared renderer also loaded the
oversized duck after switching pets. This is a desktop smoke check, not a mobile
performance guarantee.

Duck dragging validation: browser body drag moved the duck without a note; a
water drag outside the duck produced D-sharp 3. No captured warning/error logs.
JavaScript syntax and whitespace checks passed.

Optics correction validation: three mesh views compiled and rendered without
captured WebGL warnings/errors; drag picking still worked with the revised camera.
A 12-second six-note/rain check measured 8.3 ms median / 9.2 ms p95 with unchanged
22 textures, 20 framebuffers and one main allocation, and zero active notes afterward.
The atlas is now three times the prior duck pixel area; counts alone do not measure
GPU memory or fill cost. Final waterline/roll adjustments were visually checked.

The duck drifts independently of the note-driven velocity field and holds its
yaw. Passing waves drive bob, pitch and roll through an exact critically damped
spring, sampling four points across a broad footprint. Pose is applied to mesh
positions and normals before body, reflection and shadow rendering. Pitch/roll
targets are limited to 0.07 radians and vertical displacement to 0.025 model units.
The camera elevation is approximately 45 degrees. Notes do not directly steer the
duck or change its material glow. Dragging still overrides horizontal position.
This is damped buoyancy, not a full rigid-body fluid solver.

Damped buoyancy validation: test-only GPU pose telemetry confirmed changing bob
and tilt under rain and six notes (pitch reached 0.0206 radians). The 12-second
instrumented check kept 24 textures / 22 framebuffers / one main allocation stable,
and active notes returned to zero. No captured warning/error logs. Dragging and
the lower camera view were visually checked. Test telemetry is not in production.

## Current shared-pool toys (2026-09-05)

The current selector is **None / Rubber duck / Beach ball**. Koi are retired from
selection; their old authoring files remain for history. Saved Koi choices migrate
to Rubber duck. Toy choice and None persist across reloads.

`pool-toys.blend` contains the revised duck and separate beach-ball scene.
`scripts/refine-pool-toys.py` reproduces both from the original duck scene:

- `duck-v2-mesh.json`: 13,722 vertices / 27,392 triangles; fuller lower shell,
  taller head, flatter extended bill and molded wing ridges.
- `beach-ball-mesh.json`: 8,650 vertices / 16,320 triangles; six colored vinyl
  panels, recessed welds, circular patch and inflation valve.

The shared renderer uses one cached mesh per toy and a shared 128px mipmapped
surface-grain texture for bump and roughness. Only the selected mesh is rendered.
Both use the same picking, drag offsets, current-driven turn, damped buoyancy,
wakes, water clipping, refraction, reflection, shadow and room-dimmer spotlight.
None disables toy wakes. These remain floating-body approximations, not an
inflatable-body deformation solver. The legacy pool can load either new mesh too.

For deployment include both new mesh JSON files, `main.js`, `scenes/galaxy/pool-ducks.js` (was `duck-renderer.js`),
`index.html`, and the updated shared-pool `scene.js`. The Blender and Python files
are editable authoring deliverables, not runtime downloads.

Shared Pool also offers **Pearl balls**: fourteen smaller warm off-white rubber spheres,
sharing one 40-by-24 sphere geometry, material and grain texture. Each has its
own damped buoyancy and current-following velocity, is individually draggable,
and deposits a small wake. Soft pairwise separation prevents sustained overlap.
The dim-room spotlight follows their center. They use the existing reflection,
refraction and shadow passes; no new render targets or downloaded assets.

Orange balls now rest with their centers 0.065 units below the mean water surface
(radius 0.27). The dry pass clips at the live wave height; underwater rubber is
rendered through the refraction pass with cooler attenuation. The wet band also
tracks wave height. Initial positions are staggered rather than a regular grid.

Beach-ball dragging now imparts linear velocity and rolling angular velocity.
Water drag slows travel faster than spin, letting the ball coast and turn after
release. Holding it still damps the motion. The mesh rotates about its spherical
center, preserving the waterline. `ball-motion.js` is a new runtime dependency;
`ball-motion.test.mjs` checks frame-rate independence and settling.
