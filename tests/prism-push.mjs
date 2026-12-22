// Prism's note push (scenes/prism/prism-scene.ts): chord after chord must not carry the forms off until the picture is
// empty. Only the bodies' motion is checked, so the GPU is a stand-in.
import assert from 'node:assert/strict';
import {NotePrism} from '../scenes/prism/prism-scene.js';
globalThis.devicePixelRatio = 1;
const gl = new Proxy({}, {get: (_, name) => /^[A-Z_0-9]+$/.test(String(name)) ? 1 : () => ({})});
const notes = new Map(), canvas = {width: 1, height: 1, clientWidth: 1200, clientHeight: 600, style: {}, getContext: () => gl};
const scene = NotePrism.create(canvas, () => notes, () => ({prismLighting: 'warm', prismMaterial: 'metal', prismObject: 'star'}));
scene.setActive(true);
const HOME = [4.8, 9, 14, 18, 23, 7, 10, 16, 16, 22], nearest = [...HOME];
for (let f = 0; f < 60 * 40; f++) {   // five-note chords on eighths for forty seconds
  for (const m of [48, 55, 60, 64, 67]) if (f % 18 < 14) notes.set(m, {vel: .9}); else notes.delete(m);
  scene.frame(1 / 60);
  scene.stats.motion.forEach((p, i) => { nearest[i] = Math.min(nearest[i], p.z); });
}
HOME.forEach((home, i) => assert.ok(nearest[i] > home * .5, `form ${i} came to ${nearest[i].toFixed(1)} of ${home}`));
console.log('PASS Prism keeps its forms in front of the viewer under unbroken chords');
