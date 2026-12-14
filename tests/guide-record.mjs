// The first-run guide's Record step reads the one transport phase (src/ui/guide-record.ts; second state-machine pass
// A6): a first take and an overdub both count, the count-in and the wait for a first note already say "Play, then
// press ⌘R.", and playing the kept layers completes the step.
//   node tests/guide-record.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {recordStep} from '../src/ui/guide-record.js';

// Feed publications in order, as the guide's looper subscription does; returns each stage and whether it completed.
function run(layersAt, ...pubs) {
  let saw = false; const out = [];
  for (const s of pubs) { const r = recordStep(saw, s, layersAt); saw = r.saw; out.push(r.done ? 'done' : r.stage); if (r.done) break; }
  return out;
}

// A first take on an empty song (the engine stops with the pass, then play).
assert.deepEqual(run(0, {state: 'empty', phase: 'countIn', countIn: true, layers: 0}, {state: 'recording', phase: 'recording', layers: 0},
  {state: 'paused', phase: 'paused', layers: 1}, {state: 'playing', phase: 'playing', layers: 1}),
  ['recording', 'recording', 'kept', 'done'], 'first take: count-in says play, kept waits for play, playing completes');

// The guide replayed on a song with music: ⌘R is an overdub (the engine's state 'overdubbing', never 'recording').
assert.deepEqual(run(2, {state: 'playing', phase: 'playing', layers: 2}, {state: 'overdubbing', phase: 'overdubbing', layers: 2},
  {state: 'playing', phase: 'playing', layers: 3}),
  ['', 'recording', 'done'], 'an overdub completes the step (A6)');

// Waiting for a first note is part of the pass.
assert.deepEqual(run(0, {state: 'empty', phase: 'waiting', waiting: true, layers: 0}), ['recording'], 'the wait for a first note says play');

// Illegal: playing what was there before is not "kept"; a pass that kept nothing is not kept.
assert.deepEqual(run(2, {state: 'playing', phase: 'playing', layers: 2}), [''], 'playing the old layers completes nothing');
assert.deepEqual(run(1, {state: 'recording', phase: 'recording', layers: 1}, {state: 'paused', phase: 'paused', layers: 1}), ['recording', ''], 'nothing kept: back to waiting');
assert.deepEqual(run(0, {state: 'paused', phase: 'paused', layers: 1}, {state: 'playing', phase: 'playing', layers: 1}), ['', ''], 'layers from elsewhere (a song opened) without a take complete nothing');
console.log('ok the Record step: first take and overdub, count-in and waiting say play, kept waits for play, playing completes');
