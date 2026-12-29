// The piano roll's arithmetic (src/ui/note-roll.ts): the band's layout, pitch rows and their scroll, velocity stems.
import assert from 'node:assert/strict';
import {ROLL, rollLayout, rowHeight, pitchClamp, pitchTop, pitchCenter, pitchReveal, pitchZoom, stemTop, velocityAt, pickStem, crossedStems, groupVelocity, chordBars, chordVelocity, quietSpans} from '../src/ui/note-roll.js';

// The velocity lane gives way before the notes are crushed.
const tall = rollLayout(400, 36), short = rollLayout(160, 36);
assert.ok(tall.velH >= ROLL.VEL_MIN && tall.velH <= ROLL.VEL_MAX && tall.bottom < tall.velTop && tall.velTop + tall.velH <= 400);
assert.equal(short.velH, 0); assert.equal(short.bottom, 160);
assert.equal(rowHeight(3), ROLL.ROW_MIN); assert.equal(rowHeight(99), ROLL.ROW_MAX); assert.equal(rowHeight(15.4), 15.4);

const centreRow = (scroll, h, viewH) => 127 - Math.floor((scroll + viewH / 2) / h);
assert.equal(centreRow(pitchCenter([], 16, 200), 16, 200), 60);
assert.equal(centreRow(pitchCenter([64, 72], 16, 200), 16, 200), 68);
// A spread wider than the view opens where the notes are, not on the empty middle.
const drums = [36, 36, 36, 38, 38, 96];
const at = pitchCenter(drums, 12, 195), top = m => pitchTop(m, 12, at);
assert.ok(top(38) >= 0 && top(36) + 12 <= 195, 'the low hits show');
assert.equal(pitchClamp(-5, 16, 200), 0);
assert.equal(pitchClamp(1e9, 16, 200), 128 * 16 - 200);
assert.equal(pitchTop(127, 16, 0), 0);
let s = pitchReveal(pitchCenter([60], 16, 200), 16, 200, 90, 90);
assert.ok(pitchTop(90, 16, s) >= 0 && pitchTop(90, 16, s) + 16 <= 200);
assert.equal(pitchReveal(s, 16, 200, 90, 90), s, 'already in view');
// Zoom keeps the pitch under the pointer.
s = pitchZoom(800, 16, 20, 50, 200);
assert.ok(Math.abs((800 + 50) / 16 - (s + 50) / 20) < .1);

for (const v of [1, 40, 100, 127]) assert.equal(velocityAt(stemTop(v / 127, tall), tall), v);
assert.equal(velocityAt(-1000, tall), 127); assert.equal(velocityAt(1000, tall), 1);
const stem = (id, x, velocity, selected = false) => ({id, beat: x / 10, x, velocity, selected, lit: false, faded: false});
const stems = [stem(1, 10, .2), stem(2, 30, .9), stem(3, 30, .3, true), stem(null, 50, .5)];
assert.equal(pickStem(stems, 11, stemTop(.2, tall), tall).id, 1);
assert.equal(pickStem(stems, 31, stemTop(.9, tall), tall).id, 3, 'the selected one first');
assert.equal(pickStem(stems, 80, 0, tall), null);
assert.deepEqual(crossedStems(stems, 0, 2).sort(), [1]);
assert.deepEqual(crossedStems(stems, 4, 2).sort(), [2, 3]);
const moved = groupVelocity(new Map([[1, 64 / 127], [2, 120 / 127]]), 1, 84);
assert.equal(Math.round(moved.get(1) * 127), 84); assert.equal(Math.round(moved.get(2) * 127), 127, 'held in range');
// A chord by hand is one bar at its loudest note; a selected note stands apart and the rest step back.
const hand = [[1, 4, .5], [2, 4.02, .8], [3, 4.05, .4], [4, 5, .6]].map(([id, beat, v]) => ({...stem(id, beat * 10, v), beat}));
let bars = chordBars(hand, .07, .18, false);
assert.deepEqual(bars.map(b => [b.id, b.ids, b.velocity, b.faded]), [[2, [1, 2, 3], .8, false], [4, [4], .6, false]]);
hand[2].selected = true; bars = chordBars(hand, .07, .18, true);
assert.deepEqual(bars.map(b => [b.ids, b.selected, b.faded]), [[[1, 2], false, true], [[3], true, false], [[4], false, true]]);
assert.deepEqual([...chordVelocity(new Map([[1, 50 / 127], [2, 100 / 127]]), 120).values()].map(v => Math.round(v * 127)), [60, 120]);
assert.deepEqual(quietSpans([{start: 4, end: 8}, {start: 6, end: 10}, {start: 12, end: 14}], 0, 16), [[0, 4], [10, 12], [14, 16]]);
console.log('note-roll arithmetic: all passed');
