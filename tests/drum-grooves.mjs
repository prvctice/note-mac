import assert from 'node:assert/strict';
import {GROOVES, shapeHits, startGroove} from '../src/drums/grooves.js';
import {applyEdit, blankPattern, laneLength, patternOf} from '../src/drums/drum-model.js';
import {createMemoryDrumClient} from '../src/drums/drum-client.js';

for (const groove of GROOVES) {
  for (const length of [1, 7, 16, 17, 48, 64]) {
    const blank = blankPattern(2);
    blank.length = length;
    blank.name = 'Bridge';
    blank.lanes[4] = {rate: .5, length: 5, swing: 64};
    blank.swing = 59;
    const before = structuredClone(blank), result = startGroove(blank, groove);
    assert.deepEqual(blank, before);
    assert.equal(result.swing, 59);
    assert.equal(result.name, 'Bridge');
    assert.equal(result.lanes[4].swing, 64);
    assert.equal(result.lanes[4].rate, .5);
    assert.equal(startGroove(result, groove), null);
    for (const [v, row] of result.lanes.entries()) {
      let last = -1;
      for (const s of row.steps ?? []) {
        assert.ok(s.at > last && s.at < laneLength(result, v));
        assert.ok(s.velocity > 0 && s.velocity <= 1);
        last = s.at;
      }
    }
    const m = applyEdit(null, {kind: 'paste', to: 2, pattern: result}).machine;
    assert.deepEqual(patternOf(JSON.parse(JSON.stringify(m)), 2), result);
  }
  const client = createMemoryDrumClient();
  const pattern = startGroove(blankPattern(0), groove);
  assert.equal(pattern.swing, groove.swing);
  await client.send({kind: 'paste', to: 0, pattern}, client.gesture());
  assert.deepEqual(patternOf(client.machine, 0), pattern);
  client.undo();
  assert.deepEqual(patternOf(client.machine, 0), blankPattern(0));
  client.redo();
  assert.deepEqual(patternOf(client.machine, 0), pattern);
}
const steps = [0, 3, 6, 8, 26].map(at => ({at, velocity: .8, ratchet: 3, probability: 65, nudge: -5, locks: {tune: 2}}));
for (const shape of ['alternate', 'rise', 'fall', 'ghost', 'accent', 'even']) {
  const selected = [3, 0, 8];
  const after = shapeHits(steps, selected, shape);
  assert.deepEqual(after.map(s => ({...s, velocity: .8})), steps);
  assert.equal(after[2], steps[2]);
  assert.equal(after[4], steps[4]);
  assert.deepEqual(shapeHits(after, selected, shape), after);
  if (shape === 'rise') assert.ok(after[0].velocity < after[1].velocity && after[1].velocity < after[3].velocity);
  if (shape === 'alternate') assert.equal(after[1].velocity, .496);
}
console.log('PASS editable grooves, timing, undo, hit shapes, hidden hits and locks');
