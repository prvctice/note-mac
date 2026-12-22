// Audio-part waveform geometry (src/ui/audio-waveform.ts): beats to take buckets, and clipping to the part, the view
// and the audio the take holds. Pure; no WASM, browser or audio.
import assert from 'node:assert/strict';
import {waveformColumns, takeSeconds, bucketAt, takeEnd, takeClock, followTempo} from '../src/ui/audio-waveform.js';

// 120 bpm: a beat is half a second. 10 buckets a second: a beat is 5 buckets.
const bpm = 120, bps = 10;
const ramp = n => ({bucketsPerSecond: bps, seconds: n / bps, min: Array.from({length: n}, (_, i) => -i / n), max: Array.from({length: n}, (_, i) => i / n)});

// Beats to seconds to buckets: the take starts at beat 4.
assert.equal(takeSeconds(4, 4, bpm), 0);
assert.equal(takeSeconds(6, 4, bpm), 1);
assert.equal(takeSeconds(3, 4, bpm), -.5);
assert.equal(bucketAt(takeSeconds(6, 4, bpm), bps), 10);
assert.equal(bucketAt(takeSeconds(6.1, 4, bpm), bps), 10); // 1.05 s, still bucket 10
assert.equal(bucketAt(takeSeconds(6.2, 4, bpm), bps), 11);
assert.equal(takeEnd(4, 3, bpm), 10);

// One pixel per bucket: 5 px a beat, origin 0, scroll 0. A 40-bucket take (4 s = 8 beats) at beat 4, the part
// sounding over its whole take [4, 12].
const view = {scroll: 0, pixelsPerBeat: 5, origin: 0, width: 1000};
let cols = waveformColumns(ramp(40), {start: 4, end: 12, at: 4}, bpm, view);
assert.equal(cols.length, 40);
assert.equal(cols[0].x, 20);
assert.deepEqual([cols[0].min, cols[0].max], [-0, 0]);
assert.equal(cols[39].x, 59);
assert.equal(cols[39].max, 39 / 40);
for (const [i, c] of cols.entries()) { assert.equal(c.max, i / 40, 'column ' + i + ' reads bucket ' + i); assert.equal(c.w, 1); }

// A trimmed part: [6, 8] sounds, the take still starts at 4. The columns start at the part's start (x 30) and read
// from bucket 10 (one second in), not from the take's first sample.
cols = waveformColumns(ramp(40), {start: 6, end: 8, at: 4}, bpm, view);
assert.equal(cols.length, 10);
assert.equal(cols[0].x, 30);
assert.equal(cols[0].max, 10 / 40);
assert.equal(cols.at(-1).x, 39);
assert.equal(cols.at(-1).max, 19 / 40);

// A part reaching before the take's first sample, or past its last bucket, draws only where there is audio.
cols = waveformColumns(ramp(40), {start: 2, end: 20, at: 4}, bpm, view);
assert.equal(cols[0].x, 20);
assert.equal(cols.at(-1).x + cols.at(-1).w, 60);

// A recording take whose overview is shorter than its part: the shape ends where the buckets end.
cols = waveformColumns(ramp(12), {start: 4, end: 12, at: 4}, bpm, view);
assert.equal(cols.length, 12);

// Clipped to the view: scrolled so beat 8 is at x 0 and 30 px wide (beats 8 to 14).
cols = waveformColumns(ramp(40), {start: 4, end: 12, at: 4}, bpm, {scroll: 8, pixelsPerBeat: 5, origin: 0, width: 30});
assert.equal(cols[0].x, 0);
assert.equal(cols[0].max, 20 / 40); // beat 8 is 2 s in: bucket 20
assert.equal(cols.length, 20); // to beat 12, x 20
// Entirely outside the view: nothing.
assert.deepEqual(waveformColumns(ramp(40), {start: 4, end: 12, at: 4}, bpm, {scroll: 20, pixelsPerBeat: 5, origin: 0, width: 100}), []);

// Zoomed out, several buckets per column: each column is the extremes of its buckets.
cols = waveformColumns(ramp(40), {start: 4, end: 12, at: 4}, bpm, {scroll: 0, pixelsPerBeat: 1, origin: 0, width: 1000});
assert.equal(cols.length, 8);
assert.deepEqual([cols[0].min, cols[0].max], [-4 / 40, 4 / 40]); // buckets 0..4
assert.deepEqual([cols[1].min, cols[1].max], [-9 / 40, 9 / 40]); // buckets 5..9
// Zoomed in, several columns per bucket: each repeats its bucket.
cols = waveformColumns(ramp(40), {start: 4, end: 5, at: 4}, bpm, {scroll: 0, pixelsPerBeat: 50, origin: 0, width: 1000});
assert.equal(cols.length, 50);
assert.equal(cols[0].max, 0); assert.equal(cols[9].max, 0); assert.equal(cols[10].max, 1 / 40);
// A coarser step: columns step px wide.
cols = waveformColumns(ramp(40), {start: 4, end: 12, at: 4}, bpm, view, 2);
assert.equal(cols.length, 20); assert.equal(cols[1].x, 22); assert.equal(cols[1].max, 3 / 40);

// A part that follows the song's tempo counts its take's beats at the take's own, whatever the song's; one told to keep
// its speed, or whose take's tempo is not known, reads by the song's.
const take = {tempo: 120, reach: [.75, 4 / 3]};
for (const song of [90, 120, 150, 160]) assert.deepEqual(takeClock({at: 4}, 6, take, song), {bpm: 120, at: 4});
assert.deepEqual(takeClock({at: 4, tempo: 60}, 6, take, 70), {bpm: 60, at: 4}, 'counted at half time');
assert.deepEqual(takeClock({at: 4, tempo: 0}, 6, take, 150), {bpm: 150, at: 4});
assert.deepEqual(takeClock({at: 4}, 6, {tempo: null, reach: [.75, 4 / 3]}, 150), {bpm: 150, at: 4});
assert.deepEqual(takeClock({at: 4}, 6, null, 150), {bpm: 150, at: 4});
assert.deepEqual([followTempo({at: 4}, take), followTempo({at: 4, tempo: 0}, take), followTempo({at: 4, tempo: 60}, take), followTempo({at: 4}, null)], [120, null, 60, null]);
// The same picture at another tempo.
assert.deepEqual(waveformColumns(ramp(40), {start: 6, end: 8, at: 4}, takeClock({at: 4}, 6, take, 150).bpm, view),
  waveformColumns(ramp(40), {start: 6, end: 8, at: 4}, bpm, view));
// Too far to follow: from the same sample (two beats in, one second), at the take's own speed.
const far = takeClock({at: 4}, 6, take, 240);
assert.deepEqual(far, {bpm: 240, at: 2});
assert.equal(takeSeconds(6, far.at, far.bpm), 1);
assert.equal(takeSeconds(10, far.at, far.bpm), 2);

// Samples outside −1…1 are clipped; non-finite buckets are skipped; bad input draws nothing.
cols = waveformColumns({bucketsPerSecond: bps, seconds: .2, min: [-3, NaN], max: [2, NaN]}, {start: 0, end: 1, at: 0}, bpm, view);
assert.deepEqual(cols.map(c => [c.min, c.max]), [[-1, 1]]);
assert.deepEqual(waveformColumns(null, {start: 0, end: 1, at: 0}, bpm, view), []);
assert.deepEqual(waveformColumns(ramp(40), {start: 0, end: 1, at: 0}, 0, view), []);
assert.deepEqual(waveformColumns(ramp(40), {start: 5, end: 5, at: 0}, bpm, view), []);
console.log('audio-waveform: ok');
