// The drum panel's predictions (src/drums/drum-predictions.ts), in Node (needs the TypeScript build: npm run build:ts):
//   - a burst of sends costs one apply each (a 32-step paste by the old per-step edits was quadratic: 2.9 s blocked);
//   - a receipt never replays the list; a publish that matches the prediction never replays it either;
//   - "no change" after a predicted change, and a refusal, rebase on the engine's machine;
//   - the engine restarting (revision back) or its drums going away drops every prediction;
//   - duplicate and make unique are not predicted, so they never show twice.
//   node tests/drums-predictions.mjs
import assert from 'node:assert/strict';
import {applyEdit, blankMachine, patternOf} from '../src/drums/drum-model.js';
import {createPredictions} from '../src/drums/drum-predictions.js';

const paint = (voice, steps, on = true) => ({kind: 'paint', pattern: 0, voice, steps, on});
const engine = (m, ...edits) => edits.reduce((x, e) => applyEdit(x, e)?.machine ?? x, m);

// ---- A burst: one apply per send, however many wait.
{
  const base = engine(null, paint(0, [0]));
  const P = createPredictions(base, 1);
  const edits = [];
  for (let s = 0; s < 32; s++) { edits.push({kind: 'setSteps', pattern: 0, voice: 1, steps: [s], change: {velocity: .5}}); edits.push({kind: 'setLock', pattern: 0, voice: 1, steps: [s], param: 'tune', value: s % 24}); }
  edits.unshift(paint(1, Array.from({length: 32}, (_, i) => i)));
  const t = performance.now(), ps = edits.map(e => P.predict(e));
  assert.equal(P.applied, edits.length, 'each send applied once: ' + P.applied);
  assert.ok(performance.now() - t < 500, 'the burst is quick');
  assert.equal(patternOf(P.shown, 0).lanes[1].steps.length, 32, 'shown at once');
  // Receipts: none replays.
  const before = P.applied;
  ps.forEach((p, i) => P.settle(p, 0, 2 + i));
  assert.equal(P.applied, before, 'receipts apply nothing');
  // The engine publishes what was predicted: no replay, nothing left.
  const real = engine(base, ...edits);
  assert.equal(P.publish(real, 2 + edits.length - 1), false, 'the engine shows what was shown');
  assert.equal(P.applied, before, 'a matching publish replays nothing');
  assert.equal(P.pending, 0);
}

// ---- Halfway: the engine shows the first half; the rest stays on top without a replay.
{
  const P = createPredictions(null, 0);
  const a = P.predict(paint(0, [0])), b = P.predict(paint(0, [4]));
  P.settle(a, 0, 1); P.settle(b, 0, 2);
  const n = P.applied;
  P.publish(engine(null, paint(0, [0])), 1);
  assert.equal(P.applied, n, 'the engine at the first edit: no replay');
  assert.deepEqual(patternOf(P.shown, 0).lanes[0].steps.map(s => s.at), [0, 4], 'the second still shows');
  P.publish(engine(null, paint(0, [0]), paint(0, [4])), 2);
  assert.equal(P.pending, 0);
}

// ---- Another window's edit: the engine differs, so the list rebases onto it.
{
  const P = createPredictions(null, 0);
  const a = P.predict(paint(0, [0]));
  P.publish(engine(null, paint(2, [8])), 1); // someone else's edit, ours not yet in
  assert.deepEqual([patternOf(P.shown, 0).lanes[0].steps.length, patternOf(P.shown, 0).lanes[2].steps.length], [1, 1], 'both show');
  P.settle(a, 0, 2); P.publish(engine(null, paint(2, [8]), paint(0, [0])), 2);
  assert.equal(P.pending, 0);
}

// ---- "No change" after a predicted change, and a refusal: the shown machine is the engine's again.
{
  const base = engine(null, paint(0, [0]));
  const P = createPredictions(base, 1);
  const a = P.predict(paint(0, [5]));
  assert.equal(patternOf(P.shown, 0).lanes[0].steps.length, 2);
  assert.equal(P.settle(a, null, 1), true, 'answered "no change": the shown machine changes back');
  assert.equal(patternOf(P.shown, 0).lanes[0].steps.length, 1);
  const b = P.predict(paint(0, [6])), c = P.predict(paint(0, [7]));
  assert.equal(P.refuse(b), true, 'refused: rebased');
  assert.deepEqual(patternOf(P.shown, 0).lanes[0].steps.map(s => s.at), [0, 7], 'the refused edit is gone, the later one stays');
  P.settle(c, 0, 2);
}

// ---- Never stuck: the engine restarting, or its drums going away.
{
  const P = createPredictions(blankMachine(), 40);
  P.predict(paint(0, [1])); const q = P.predict(paint(0, [2])); P.settle(q, 0, 41);
  assert.equal(P.pending, 2);
  P.publish(blankMachine(), 3); // a fresh engine: revision 3
  assert.equal(P.pending, 0, 'a revision going back drops every prediction');
  assert.equal(patternOf(P.shown, 0).lanes[0].steps?.length ?? 0, 0, 'and shows the engine\'s machine');
  P.predict(paint(0, [1]));
  P.publish(null, 4);
  assert.equal(P.pending, 0, 'the drums going away drops them too');
  assert.equal(P.shown, null);
}

// ---- Duplicate and make unique show once.
{
  const base = engine(null, paint(0, [0]));
  const P = createPredictions(base, 1);
  const d = P.predict({kind: 'duplicate', from: 0});
  assert.equal(P.shown.patterns.length, 1, 'a duplicate is not predicted');
  const real = engine(base, {kind: 'duplicate', from: 0});
  P.publish(real, 2); // published before its receipt
  assert.equal(P.shown.patterns.length, 2, 'it shows once the engine has it');
  P.settle(d, 1, 2);
  assert.equal(P.shown.patterns.length, 2, 'and once only');
  assert.equal(P.pending, 0);
}
console.log('PASS drum predictions: linear bursts, no replays on receipts, rebase on refusals, never stuck, no double duplicates');
