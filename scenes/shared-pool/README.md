# Shared Pool renderer

A shared-rendering preview for the unified atmosphere requested on September 4.
The existing NOTE renderer and presets remain the default application. This study is
at `scenes/shared-pool/index.html`; it is not a production replacement or deployment.

Run from the repository root:

```sh
python3 -m http.server 8773 --bind 127.0.0.1
```

Open http://127.0.0.1:8773/?sharedPool=1&mute=1 for the integrated NOTE preview.
It uses the original UI, instrument, MIDI and note routing, with a symmetric close pool
view and floor extending beyond the frame. Pool uses the new renderer; other grounds
and Koi fall back to the original renderer. The query is opt-in, not a deployed default.

The standalone lighting study remains at http://127.0.0.1:8773/scenes/shared-pool/ .
The following controls apply to that standalone study:

- A–K or the on-screen keys play the existing NOTE instrument.
- Drag on water to play and stir it.
- Drag the duck to move it; Shift-drag dips it, and release lets it rise.
- Scroll to change viewing distance; Rain toggles ambient drops.
- `?check=1` adds a bounded 12-second six-note/resource check followed by a dip/recovery check.

## What changed structurally

One perspective camera, world coordinate system, mesh, pool floor, room, shadow-casting
key light, secondary lights, and captured room environment replace the old sprite-style
composite. The duck is a real mesh with a wet material band, depth testing, and shadow
casting/receiving. Its actual geometry appears in reflection and refraction passes.

1. A mirrored camera renders the room and above-water geometry.
2. The main camera renders submerged geometry to a linear HDR target with a depth texture.
   The duck clips against the live height field rather than a fixed sprite waterline.
3. The water surface uses that depth for thickness-dependent absorption and screen-space
   refraction. The duck's shadow reaches the floor before water transmission is evaluated.
4. The complete scene renders to one HDR frame. A common final exposure, ACES curve,
   restrained bloom and color-space conversion affect all materials together.

The 160-by-160 height field uses the damped coupled-wave model from the earlier work,
adapted to world-space coordinates on the CPU. Waves interfere, propagate and dissipate.
The same field drives mesh displacement, normals, refraction, floor focusing and damped
buoyancy. This intentionally does not port the old dye advection/particle renderer.

Eight reusable underwater point lights respond to notes without changing the shader's
light count. Duck heading remains independent of notes; waves rock it through a damped
spring. Dipping and dragging contribute water disturbances. Picking uses the actual mesh.

The standalone study uses a same-origin audio-only iframe. In integrated mode the
renderer receives note events directly from the existing instrument; there is no iframe
or second keyboard handler. Captured duck drags bypass musical pointer input. The old
render loop pauses while the shared Pool is active and resumes for other presets.
Recording selects the visible canvas at the start of a take; keep the same renderer
selected during video takes (switching to another ground mid-take is not yet supported).
Both renderers still allocate resources. Exposure, rain amount and pet visibility are
connected; legacy dye/particle styling sliders and Mist/Breeze are not ported yet.
Koi continues to use the original compositor. Audio recording has its original routing.

## Deliberate approximations

This is raster rendering, not ray/path tracing. Reflection uses a planar mirrored camera
with normal distortion; refraction is screen-space. Caustic focusing is estimated from
surface curvature, and ambient lighting is captured once from the room. There is no
full volumetric scattering, light-path refraction, rigid-body fluid collision or dynamic
indirect-light solver. PCF shadows use a bounded resolution. The room is a lighting study,
not a finished environment asset.

## Dependencies and verification

Three.js 0.180.0 is vendored from the npm distribution through jsDelivr, with its MIT
license in vendor/LICENSE. Runtime does not depend on a CDN. Duck geometry is our existing
Blender asset; no third-party model or image was added.

`node scenes/shared-pool/waves.test.mjs` checks finite/stable wave propagation,
dissipation, off-screen sampling and frame-independent buoyancy. Existing weather tests
also pass. Browser verification covered shared materials, notes, wave response and a
12-second six-note run at 1280-by-720 CSS pixels: 8.3 ms median / 9.2 ms p95, unchanged
12 geometries / 8 textures in the new renderer, and zero held notes in both scene and
synth afterward. These counts exclude the embedded instrument's resources. This is a
local desktop smoke test, not a mobile/thermal guarantee.

The dip/recovery check moved the duck root from its resting region to y=-0.733
and back to y=-0.311 (rest is -0.29 plus live buoyancy), with no captured browser
warnings/errors. The original compositor checkpoint is commit 68a0a15.

Integrated preview verification: JavaScript syntax and wave tests pass; browser checks
covered keyboard note input, mesh dragging, Pop/Pool switching and keyboard collapse,
with no captured runtime warnings/errors. Video export has not been exercised in this pass.
The performance numbers above describe the earlier standalone scene, not this integration.

Current coupling: a 56-by-56 world-space velocity grid now restores the earlier
advection/pressure-projection approach. Pointer and duck strokes deposit directional
momentum. Both wave time levels travel with this current; the same resulting height
field still drives optics and buoyancy. Currents gently translate the duck without
steering its heading from notes. This is a partial port, not the old solver unchanged:
explicit vorticity confinement and the dye/particle fields remain absent. Tests cover
persistent drag momentum, changed wave propagation, finite state and current decay.

## Passing-light focus

There is now one Pool scene: passing light. The duplicate Day pool and scene selector
are removed. Legacy dream query parameters resolve to the same passing-light scene.

The approved pool, duck, camera, long tiles, moving source geometry and highlight/bloom
response remain intact. Two slow color cycles add petrol teal, jade green and blue
alongside the original rose flare. Each source color is shared by direct illumination,
its reflected emitter and the steam. Steam density gently varies from .135 to .185
(previously .1), preserving visibility of the duck and surface.

`atmosphere.js` integrates a moving 3D density field along view rays at half resolution.
Scene depth stops the steam at the first surface. Fourteen samples, local colored-light
falloff and exponential extinction approximate single scattering. There is no multiple
scattering or volumetric shadow solver. No generated photograph is loaded.

This is a local, opt-in preview, not deployed. The color/smoke refinement passed syntax
and whitespace checks; the browser preview was visually checked with no runtime errors.

## Expressive optics

Faint cyan/jade isoheight contours now sample the live wave simulation directly on the
water surface. Rain, touch, wakes and interference move the contours; there is no
independent animated terrain. A soft halo surrounds a subdued core, and slope gating
hides the effect on still water.

Independent star sprites have been removed. Highlight-derived crossed lens streaks
expand and brighten with a smoothed musical envelope from note velocity and held
notes, including when the preview is muted. Colored note lights illuminate scene
geometry above the surface. The duck still moves through buoyancy and currents,
not note-driven rotation. These are stylized real-time optics, not path tracing.

The original spaced cross/diagonal flare and close colored note lights are restored.
The musical flare spreads slightly farther, with roughly 10% less note-light power.
Only extreme highlight sources receive soft compression; normal light leaks retain
brightness and pixel-like echoes. Subtle monochrome grain refreshes at 24 Hz after
display conversion. Water simulation and refraction are unchanged.

Flare edges now receive a 1.35-pixel optical filter, with an 18% previous-frame
highlight echo. This is a short light trail rather than full geometry motion blur;
the spaced cross/diagonal pattern remains. The atmosphere is a restrained, independently lit volume: musical notes do not
illuminate or thicken the steam. Note lights share an 18-unit power budget across
a chord, with saturated teal/green/blue colors, avoiding additive white washout.
The pixelated flares and water physics are preserved.

## Performance without an art-direction change

The edge-blurred, previous-frame highlight field is now computed once at full
resolution into an RGBA16F target and reused by all 88 flare/bloom samples. Previously
each sample repeated six source/history reads. The optical stages now require about
94 reads per output pixel rather than 528, plus the extra target write. Flare offsets,
weights, history blend, grain, water resolution and lighting settings are unchanged.
There can be small subpixel differences from filtering the precomputed field.

`?sharedPool=1&mute=1&check=1` reports wave CPU time and asynchronous GPU timer-query
time where supported. Add `&legacyOptics=1` for the original repeated-filter shader.
These profiling tools are disabled in the normal preview. Local sequential chord
checks measured original GPU median/p95 of 14.4/22.7 ms and optimized 9.3/11.9 ms.
Browser frame scheduling and concurrent workloads vary; these are measurements on
this machine, not a cross-device frame-rate guarantee. The extra full-resolution
highlight target costs 8 bytes per rendered pixel. Memory counts remained stable
through the chord/release/submersion check.

Warm counterlight refinement: the second existing passing light now lingers within
3.2 world units of center, cycling rose/coral/amber with a 14-unit minimum and the
original 42-unit peak. Two of six note colors are warm accents. The 18-unit chord
budget, water, restrained haze and optimized optics are unchanged; no new lights
or render passes are added.

## Hidden-renderer workload fix

The legacy renderer's note onset/release splats, particle emission and held-note
interval work now return early while the shared pool is active. Previously they
continued updating invisible WebGL targets even though its main render loop was
paused. Legacy presets resume those effects normally when selected. Validation
reports legacy draw counts before/after a held chord alongside shared GPU timings.
This fix does not lower scene resolution, quality, light count or physics fidelity.

Duck yaw now integrates a damped angular velocity driven by current shear across
its hull and gentle ambient circulation. It has no note-on heading target, uses
continuous unwrapped angles and limits the maximum turn rate. Grabbing the duck
smoothly damps the turn. Rotation tests cover frame partition independence, braking
before a direction reversal and bounded response to extreme input.

### Beams in the pool

Scene → Pets → Beams replaces floating toys with crimson columns extending forty
world units above the surface, beyond the camera. Active synth notes (including
sustain-held notes) hold their columns; independent note releases fade their light.
Beam positions use the same screen-to-water mapping as key/touch ripples. Contact
points follow wave height and add restrained periodic impulses. Columns reflect
in the water, while their four shared point lights illuminate real scene geometry.
The submerged render pass excludes the columns. The toy-following spotlight is
inactive in beam mode. Twenty-four reusable beam slots cap geometry allocations;
notes beyond that visual cap still sound normally. `beams.js` is a runtime file.
`beams.test.mjs` checks holding, independent release, water forcing and cleanup.
