// The picture governor's pressure input (src/core/picture-pressure.ts, scene-quality.ts reportPicturePressure): the web
// host publishes its worklet's strain with health (src/web/host.js `audioPressure.strain`, src/web/relief.js), the reader
// turns the strain, the desktop's future overrun / late-note counters and the transport's phase into the governor's one input, and
// reports only changes. Pure Node on stand-ins (tests/lib/web-host-rig.mjs): no browser, nothing plays.
//   node tests/picture-pressure.mjs
import assert from 'node:assert/strict';
import {installWebHostRig, hostModule} from './lib/web-host-rig.mjs';
import {createPicturePressureFeed, HOLD_MS} from '../src/core/picture-pressure.js';
import {createDropoutWatch, CLEAR_MS} from '../src/core/dropouts.js';

// ===== The reader.
{
  const reports = [], feed = createPicturePressureFeed(p => reports.push({...p}));
  feed.accept({}, 0); assert.deepEqual(reports, [], 'nothing published: clear and idle, nothing reported');
  feed.accept({audioPressure: {strain: 'strained'}}, 10); assert.deepEqual(reports.at(-1), {audio: 'strained', take: 'idle'}, 'strained: strained');
  feed.accept({audioPressure: {strain: 'relieving'}}, 20); assert.equal(reports.length, 1, 'relieving is strained too; only changes are reported');
  feed.accept({audioPressure: {strain: 'clear'}}, 30); assert.deepEqual(reports.at(-1), {audio: 'clear', take: 'idle'});
  // Desktop counters (not published by the engine yet): the first value is a baseline; a rise holds strained for HOLD_MS.
  feed.accept({audioPressure: {overruns: 5, lateNotes: 2}}, 100); assert.equal(feed.last.audio, 'clear', 'a first count is a baseline');
  feed.accept({audioPressure: {overruns: 6, lateNotes: 2}}, 200); assert.equal(feed.last.audio, 'strained', 'an overrun strains the audio');
  feed.accept({audioPressure: {overruns: 6, lateNotes: 2}}, 200 + HOLD_MS - 1); assert.equal(feed.last.audio, 'strained', 'for HOLD_MS');
  feed.accept({audioPressure: {overruns: 6, lateNotes: 2}}, 200 + HOLD_MS); assert.equal(feed.last.audio, 'clear', 'then clear');
  feed.accept({audioPressure: {overruns: 6, lateNotes: 3}}, 2000); assert.equal(feed.last.audio, 'strained', 'a late note too');
  feed.accept({audioPressure: {overruns: 0, lateNotes: 0}}, 4000); assert.equal(feed.last.audio, 'clear', 'counts that go down (an engine restart) are a new baseline');
  // The take: the transport's recording and overdubbing phases.
  for (const [phase, take] of [['playing', 'idle'], ['countIn', 'idle'], ['recording', 'recording'], ['overdubbing', 'recording'], ['paused', 'idle']]) {
    feed.accept({audio: {loop: {state: {phase}}}}, 5000); assert.equal(feed.last.take, take, phase);
  }
  feed.accept({audio: {loop: null}}, 5000); assert.equal(feed.last.take, 'idle');
  console.log('PASS the reader: the web\'s strain, counter rises held for 1 s, baselines, the take\'s phases; only changes reported');
}
// ===== Into the governor: reportPicturePressure is the default target.
{
  const Q = await import('../src/core/scene-quality.js');
  const feed = createPicturePressureFeed();
  feed.accept({audioPressure: {strain: 'strained'}, audio: {loop: {state: {phase: 'recording'}}}}, 0);
  assert.deepEqual(Q.picturePressure(), {audio: 'strained', take: 'recording'});
  assert.equal(Q.pictureQuality().audio, 'strained', 'published at once');
  feed.accept({}, 1); assert.deepEqual(Q.picturePressure(), {audio: 'clear', take: 'idle'});
  console.log('PASS the reader reports to the picture governor\'s one input');
}
// ===== The web host publishes the strain with health.
{
  const rig = installWebHostRig();
  const {createWebHost} = await hostModule();
  const host = await createWebHost({query: new URLSearchParams('engine=web&mute=1')});
  const health = async () => (await host.invoke('desktop_events')).health;
  assert.deepEqual((await health()).audioPressure, {strain: 'clear'}, 'clear at start');
  rig.node().port.deliver({type: 'state', state: null, relief: {phase: 'relieving', level: 1, engaged: 1, shed: 1}});
  assert.deepEqual((await health()).audioPressure, {strain: 'relieving'}, 'the worklet\'s relief reaches health');
  rig.node().port.deliver({type: 'state', state: null, relief: {phase: 'clear', level: 0, engaged: 1, shed: 3}});
  assert.deepEqual((await health()).audioPressure, {strain: 'clear'}, 'and clear again');
  console.log('PASS the web host publishes the worklet\'s strain as health.audioPressure.strain');
}

// ===== When the sound breaks up enough to say so (src/core/dropouts.ts).
{
  const watch = createDropoutWatch(1024);
  let overruns = 0, inputs = 0, buffer = 256, phase = 'idle', opening = null, recording = null, report;
  const at = (now, more = 0, moreInput = 0) => report = watch.accept({audioPressure: {overruns: overruns += more, inputOverruns: inputs += moreInput},
    audio: {loop: {state: {phase}}}, audioTracks: {recording}, songs: {opening}, output: {name: 'Speakers', buffer, available: true, bufferRequested: buffer}}, now);
  at(0); at(100, 1); at(1500, 1); at(2900, 1); assert.equal(report.breaking, null, 'dropouts at launch say nothing');
  at(10_000, 1); at(30_000); assert.equal(report.breaking, null, 'one on its own says nothing');
  at(40_000, 3); at(40_100, 5); at(40_200, 2); assert.equal(report.breaking, null, 'a burst in one second is one dropout');
  at(42_000, 1); assert.equal(report.breaking, null);
  at(44_000, 1); assert.equal(report.breaking, 'buffer', 'repeated ones raise it, with what would help');
  for (let t = 45_000; t <= 44_000 + CLEAR_MS - 1; t += 1000) { at(t); assert.equal(report.breaking, 'buffer', 'held while it was recent'); }
  at(44_000 + CLEAR_MS); assert.equal(report.breaking, null, 'gone once it has been fine');
  at(70_000, 1); at(72_000, 1); assert.equal(report.breaking, null, 'and it takes repeats to come back');
  // A song opening and a buffer change drop buffers by themselves.
  opening = {}; at(100_000, 1); opening = null; at(101_000, 1); at(102_000, 1); assert.equal(report.breaking, null, 'opening a song');
  buffer = 1024; at(120_000, 1); at(121_000, 1); at(122_000, 1); assert.equal(report.breaking, null, 'changing the output');
  at(130_000, 1); at(131_000, 1); at(132_000, 1); assert.equal(report.breaking, 'apps', 'at the largest buffer there is none larger');
  // A take recorded through it: said once, after it.
  phase = 'recording'; at(133_000, 1); at(134_000); assert.equal(report.gap, false, 'not during the take');
  phase = 'playing'; at(135_000); assert.equal(report.gap, true); at(135_100); assert.equal(report.gap, false, 'once');
  at(200_000); phase = 'recording'; at(201_000); phase = 'idle'; at(202_000); assert.equal(report.gap, false, 'a clean take');
  phase = 'recording'; at(203_000, 1); phase = 'idle'; at(204_000); assert.equal(report.gap, false, 'one isolated dropout during a take');
  // An audio take's input missing a deadline is a hole in the recording itself.
  recording = {}; phase = 'recording'; at(300_000); at(301_000, 0, 1); phase = 'idle'; recording = null; at(302_000);
  assert.equal(report.gap, true, 'an input dropout in an audio take');
  console.log('PASS dropouts: grace, one is quiet, repeats raise it, it clears without flickering, takes with a gap');
}
