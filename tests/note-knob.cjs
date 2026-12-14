const assert = require('node:assert/strict');
const { valueFromDrag } = require('../src/ui/note-knob.js');

// Basic monotonic increase: dragging right and up increases the value.
{
  const v = valueFromDrag(0.5, 80, -80, 0, 1, 0.01, false);
  assert(v > 0.5, 'drag right+up increases value');
}

// Dragging left and down decreases the value.
{
  const v = valueFromDrag(0.5, -80, 80, 0, 1, 0.01, false);
  assert(v < 0.5, 'drag left+down decreases value');
}

// Divisor is 160 for a normal drag: dx=160,dy=0 over a 0..1 range moves by exactly 1 (clamped).
{
  const v = valueFromDrag(0, 160, 0, 0, 1, 0.01, false);
  assert.equal(v, 1, 'full divisor sweep clamps to max');
}
{
  const v = valueFromDrag(0.5, 80, 0, 0, 1, 0.01, false);
  assert(Math.abs(v - 1) < 1e-9, 'dx=80 over half range covers the remaining half exactly');
}

// Clamping: cannot exceed min/max regardless of drag distance.
{
  assert.equal(valueFromDrag(0.9, 10000, 0, 0, 1, 0.01, false), 1, 'clamps to max');
  assert.equal(valueFromDrag(0.1, -10000, 0, 0, 1, 0.01, false), 0, 'clamps to min');
  assert.equal(valueFromDrag(5, 10000, -10000, 2, 8, 1, false), 8, 'clamps to a non-zero-based max');
  assert.equal(valueFromDrag(5, -10000, 10000, 2, 8, 1, false), 2, 'clamps to a non-zero-based min');
}

// Step snapping: result always lands on a min + n*step grid.
{
  const v = valueFromDrag(0, 39, 0, 0, 1, 0.25, false);
  // 39/160 = .24375 -> nearest quarter-step is .25
  assert.equal(v, 0.25, 'snaps to the nearest step');
}
{
  const v = valueFromDrag(2, 80, 0, 2, 8, 1, false);
  // start 2, +80/160*(8-2)=+3 -> 5, step 1 -> 5
  assert.equal(v, 5, 'integer step snapping on a non-zero-based range');
}
{
  // A step that does not evenly divide the range still clamps after snapping.
  const v = valueFromDrag(9, 5, 0, 0, 10, 3, false);
  assert(v <= 10 && v >= 0, 'snapped value stays within range even when step does not divide evenly');
}

// Fine mode: Shift held uses a 1600 divisor, so the same dx moves 10x less.
{
  const normal = valueFromDrag(0.5, 80, 0, 0, 1, 0.001, false);
  const fine = valueFromDrag(0.5, 80, 0, 0, 1, 0.001, true);
  assert(fine < normal, 'fine mode moves less than normal mode for the same drag');
  const expectedFineDelta = 80 * 1 / 1600;
  assert(Math.abs((fine - 0.5) - expectedFineDelta) < 1e-6, 'fine mode uses the 1600 divisor exactly');
}

// Zero movement returns the (step-snapped, clamped) start value unchanged.
{
  const v = valueFromDrag(0.5, 0, 0, 0, 1, 0.01, false);
  assert.equal(v, 0.5, 'zero drag leaves the value unchanged (already on-grid)');
}

// Step of 0/undefined means no snapping (used for the raw drag accumulator).
{
  const v = valueFromDrag(0.333, 0, 0, 0, 1, 0, false);
  assert.equal(v, 0.333, 'falsy step performs no snapping, only clamping');
}

console.log('PASS note-knob: valueFromDrag clamping, step snapping and fine mode');
