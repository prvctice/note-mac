// What gives way first when the web's audio is strained (src/web/relief.js, src/core/scene-quality.ts,
// docs/web/WEB-SPEED.md, "Overload relief"; docs/architecture.md, "State and phases"): the picture, promptly; voices only if the
// strain lasts. One owner, the worklet's relief, keeps the strain's phase ('clear' → 'strained' → 'relieving') and
// publishes it with each state message; the web host puts it in health (`audioPressure.strain`), the picture's reader
// turns any phase but clear into 'strained' audio, and the governor steps down on the first strained window. Relief
// sheds voices as soon as the strain begins (GRACE_SECONDS is 0: a 2 s grace measured worse). Before: relief
// shed voices within about 0.1 s and the picture stepped after two strained windows (about 2 s).
// Pure Node on stand-ins: no browser, nothing plays.
//   node tests/web-audio-strain.mjs   (after scripts/build-ts.mjs)
import assert from 'node:assert/strict';
import {createRelief, relieve, GRACE_SECONDS} from '../src/web/relief.js';
import {PICTURE_POLICY} from '../src/core/scene-quality.js';
import {createPicturePressureFeed} from '../src/core/picture-pressure.js';
import {installWebHostRig, hostModule} from './lib/web-host-rig.mjs';

const RATE = 48000, QUANTUM = 128, QPS = RATE / QUANTUM;
const session = () => ({sheds: [], quanta: 0, shed(n) { this.sheds.push(this.quanta); return n; }, reliefLevel: () => 1});

// ===== Sustained strain: the phase moves at once, voices only after the grace.
{
  const r = createRelief(RATE), s = session();
  let strainedAt = -1;
  for (let q = 0; q < 6 * QPS; q++) {
    s.quanta = q;
    relieve(r, s, 0.97 * r.budget, q);
    if (strainedAt < 0 && r.phase === 'strained') strainedAt = q;
  }
  assert.ok(strainedAt >= 0 && strainedAt < 0.3 * QPS, `strained as the mean crosses 90 % (the 1/32 mean from rest: within 0.3 s) (${(strainedAt / QPS).toFixed(2)} s)`);
  assert.ok(s.sheds.length > 0, 'a strain that lasts does shed voices');
  const waited = (s.sheds[0] - strainedAt) / QPS;
  console.log(`strained ${(strainedAt / QPS).toFixed(2)} s after the load rose; the first voice shed ${waited.toFixed(2)} s after that`);
  assert.equal(GRACE_SECONDS, 0, 'no grace: a grace let a held Waves chord run over budget (see relief.js)');
  assert.ok(waited < 0.05, `voices are shed as soon as the strain begins (${waited.toFixed(2)} s)`);
  assert.equal(r.phase, 'relieving');
  assert.equal(r.engaged, 1);
  // The picture steps down on its first strained window too.
  assert.equal(PICTURE_POLICY.stepsStrained, 1);
  // Clear again: back under 75 %.
  for (let q = 6 * QPS; q < 8 * QPS; q++) { s.quanta = q; relieve(r, s, 0.2 * r.budget, q); }
  assert.equal(r.phase, 'clear'); assert.equal(r.level, 0);
}
// ===== A short strain sheds while it lasts, then clears and stops shedding.
{
  const r = createRelief(RATE), s = session();
  for (let q = 0; q < 1.2 * QPS; q++) { s.quanta = q; relieve(r, s, 0.97 * r.budget, q); }
  const shed = s.sheds.length;
  assert.ok(shed > 0, 'voices were shed during the strain');
  for (let q = 1.2 * QPS; q < 4 * QPS; q++) { s.quanta = q; relieve(r, s, 0.1 * r.budget, q); }
  assert.equal(r.phase, 'clear');
  for (let q = 4 * QPS; q < 5 * QPS; q++) { s.quanta = q; relieve(r, s, 0.5 * r.budget, q); }
  assert.ok(s.sheds.every(q => q < 1.5 * QPS), 'nothing is shed once the audio is clear');
}
// ===== Its transitions are one function, and it refuses a phase it does not know.
{
  const r = createRelief(RATE); r.phase = 'on';
  assert.throws(() => relieve(r, session(), 1, 0), /no phase/);
}
console.log('PASS relief sheds voices as soon as the audio is strained; the picture steps on its first strained window');

// ===== Published: the processor's state message → the host's health → the picture's reader.
{
  const rig = installWebHostRig();
  const {createWebHost} = await hostModule();
  const host = await createWebHost({query: new URLSearchParams('engine=web&mute=1')});
  const health = async () => (await host.invoke('desktop_events')).health;
  const reports = [], feed = createPicturePressureFeed(p => reports.push({...p}));
  assert.deepEqual((await health()).audioPressure, {strain: 'clear'});
  const was = console.info; console.info = () => {};
  for (const [phase, audio] of [['strained', 'strained'], ['relieving', 'strained'], ['clear', 'clear']]) {
    rig.node().port.deliver({type: 'state', state: null, relief: {phase, level: phase === 'relieving' ? 1 : 0, engaged: 1, shed: 0, load: 0}});
    const h = await health();
    assert.deepEqual(h.audioPressure, {strain: phase}, 'health publishes the phase');
    feed.accept(h, 0); assert.equal(feed.last.audio, audio, phase + ': the picture reads ' + audio);
  }
  console.info = was;
}
console.log('PASS the strain\'s phase reaches health and the picture governor\'s input');
process.exit(0);
