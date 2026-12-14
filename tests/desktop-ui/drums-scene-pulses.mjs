// Drum hits on the scenes (src/core/drum-pulses.ts through src/desktop/bus.ts), on the fake desktop host: muted
// headless Chrome, no app window, no sound, no mic.
//   - The native side lights every drum hit (lightOn/lightOff, owner 'drums', midi = the pad's GM note). On the page
//     those reach the scenes as pulses (pulseOn, id pad + 0.25), never as notes: no destination hears a drums lightOn,
//     and the bus never holds the pad's midi (a kick on 36 must not light or end the piano's C2).
//   - Not spam: a dense pattern (every sixteenth on four pads, ratchets) at 200 BPM starts at most 12 pulses a second,
//     and every pulse ends.
//   node tests/desktop-ui/drums-scene-pulses.mjs     (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  await sleep(800);
  await read(`(() => { const log = window.__scene = {lights: [], pulses: [], offs: [], held36: 0};
    __vizi.bus.subscribe({name: 'test-drums',
      lightOn(n, e) { log.lights.push({midi: e.midi, owner: e.owner}); },
      pulseOn(p, e) { log.pulses.push({id: e.id, t: performance.now()}); },
      pulseOff(id) { log.offs.push(id); }});
    setInterval(() => { if (__vizi.bus.held.has(36)) log.held36++; }, 5);
    return true; })()`);
  const all = Array.from({length: 16}, (_, i) => i);
  for (const voice of [0, 2, 4, 9]) await read(`NoteDesktop.drum(${JSON.stringify({kind: 'paint', pattern: 0, voice, steps: all, on: true})}, 1)`);
  await read(`NoteDesktop.drum(${JSON.stringify({kind: 'setSteps', pattern: 0, voice: 4, steps: all, change: {ratchet: 3}})}, 1)`);
  await fake.send({type: 'tempo', bpm: 200});
  await fake.send({type: 'loop', action: 'play'});
  await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.state === 'playing'`, {what: 'the drums playing'});
  await sleep(3000);
  await fake.send({type: 'loop', action: 'stop'});
  await sleep(400);
  const log = JSON.parse(await read(`JSON.stringify(window.__scene)`));
  assert.equal(log.lights.filter(l => l.owner === 'drums').length, 0, 'no destination hears a drum hit as a note light');
  assert.equal(log.held36, 0, 'the bus never holds the kick\'s midi as a note');
  assert.ok(log.pulses.length >= 6, 'the scenes pulse with the drums: ' + log.pulses.length);
  assert.ok(log.pulses.every(p => [36, 38, 42, 49].map(n => n + .25).includes(p.id)), 'pulse ids are pad + 0.25');
  let worst = 0;
  for (const p of log.pulses) worst = Math.max(worst, log.pulses.filter(q => q.t >= p.t && q.t - p.t < 1000).length);
  assert.ok(worst <= 12, 'at most 12 pulses start in any second: ' + worst);
  assert.equal(await read(`__vizi.bus.pulses.size`), 0, 'every pulse ends');
  console.log(`ok ${log.pulses.length} pulses in 3 s of 64 hits a bar at 200 BPM (at most ${worst} in a second), no note lights`);
  assert.deepEqual(errors, [], 'no page errors');
}, {scene: 'passage'});
console.log('PASS drum hits reach the scenes as throttled pulses, never as notes');
