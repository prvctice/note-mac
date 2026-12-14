// The 60-a-second cap the scene loop and the interface's canvases share (src/core/frame-loop.ts createFrameCap): on a
// 120 Hz screen every 2nd callback draws, on 60 Hz every one; a forced callback (a pointer drag) always draws; a loop
// that stopped at rest and starts again draws its first callback and keeps the measured refresh. Pure Node.
//   node tests/frame-cap.cjs
const assert = require('node:assert/strict');
const {createFrameCap} = require('../src/core/frame-loop.js');

function run(hz, n, force = () => false, cap = createFrameCap(), start = 1000) {
  const drawn = [];
  for (let k = 0; k < n; k++) { const t = start + k * 1000 / hz; if (cap.due(t, force(k))) drawn.push(k); }
  return {cap, drawn};
}
{
  const {cap, drawn} = run(120, 240);
  assert.equal(cap.every, 2);
  const late = drawn.filter(k => k >= 20);
  assert.ok(late.every((k, i) => i === 0 || k - late[i - 1] === 2), '120 Hz: every 2nd callback draws, evenly');
  assert.ok(Math.abs(drawn.length - 120) <= 4, '120 Hz: about 60 a second (' + drawn.length + ' in 2 s)');
}
{
  const {cap, drawn} = run(60, 120);
  assert.equal(cap.every, 1);
  assert.equal(drawn.length, 120, '60 Hz: every callback draws');
}
{
  // A drag: every callback while it lasts, at the screen's own rate.
  const {drawn} = run(120, 240, k => k >= 100 && k < 140);
  for (let k = 100; k < 140; k++) assert.ok(drawn.includes(k), 'a forced callback draws (' + k + ')');
  assert.ok(drawn.filter(k => k >= 160).every((k, i, a) => i === 0 || k - a[i - 1] === 2), 'the cap resumes after the drag');
}
{
  // Stopped at rest for a while, then woken: the first callback draws; the refresh is still known.
  const first = run(120, 60);
  const again = run(120, 10, () => false, first.cap, 5000);
  assert.equal(again.drawn[0], 0, 'a woken loop draws at once');
  assert.equal(first.cap.every, 2, 'the pause is not counted as a refresh');
}
console.log('PASS frame cap: 120 Hz draws every 2nd callback, 60 Hz every one, a drag every one, a woken loop at once');
