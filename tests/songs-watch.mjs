// The songs list follows the engine's song phase (src/desktop/songs.ts; second state-machine pass A5): it is read again
// once an open ends, never on an export's progress steps or the other fields the songs state carries.
// Headless: the real client on a fake bridge (tests/lib/node-desktop.mjs).
//   node tests/songs-watch.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {nodeDesktop} from './lib/node-desktop.mjs';

const list = {current: 'a', songs: [{id: 'a', name: 'First', modified: 1, empty: false, firstTake: null}]};
const desk = await nodeDesktop({answer: {desktop_songs: () => list}});
const {desktopSongs, songsWatchOf, stepSongsWatch} = await import('../src/desktop/songs.js');
const songs = desktopSongs();
await desk.poll();
const reads = () => desk.calls('desktop_songs').filter(a => a.action.kind === 'list').length;
const idle = {opening: null, exporting: false, export: null, ended: null, exportWindow: false, filesWaiting: 0, instrumentsWaiting: 0};
let changes = 0; songs.onChange(() => changes++);
await desk.publish([{type: 'songs', value: idle}]);
const before = reads();

// An export runs: twenty progress steps, the window opening and closing, files waiting.
for (let i = 1; i <= 20; i++) await desk.publish([{type: 'songs', value: {...idle, exporting: true, export: {phase: 'rendering', fraction: i / 20}, exportWindow: i < 10}}]);
await desk.publish([{type: 'songs', value: {...idle, filesWaiting: 1}}]);
assert.equal(reads(), before, 'an export\'s progress does not read the song list again (A5)');
assert.ok(changes >= 20, 'the rows still follow the songs state (an export running shows)');

// An open: the list is read once, when it ends.
await desk.publish([{type: 'songs', value: {...idle, opening: {from: 'a', to: 'b', step: 'saving'}}}]);
await desk.publish([{type: 'songs', value: {...idle, opening: {from: 'a', to: 'b', step: 'loading'}}}]);
assert.equal(reads(), before, 'not while it runs');
await desk.publish([{type: 'songs', value: idle}]);
await desk.settle();
assert.equal(reads(), before + 1, 'once when it ends');
assert.equal(songsWatchOf(), 'idle');
console.log('ok the song list is read again when an open ends, never on an export\'s progress');

// The transition alone.
const opening = {...idle, opening: {from: 'a', to: 'b', step: 'saving'}};
assert.deepEqual(stepSongsWatch('unknown', idle), {watch: 'idle', ended: false}, 'the first state is no ended open');
assert.deepEqual(stepSongsWatch('unknown', opening), {watch: 'opening', ended: false});
assert.deepEqual(stepSongsWatch('opening', idle), {watch: 'idle', ended: true}, 'opening → idle: the one edge');
assert.deepEqual(stepSongsWatch('idle', {...idle, export: {phase: 'rendering', fraction: .5}}), {watch: 'idle', ended: false}, 'idle → idle is no edge');
assert.deepEqual(stepSongsWatch('opening', null), {watch: 'opening', ended: false}, 'no songs state: nothing moves');
console.log('ok stepSongsWatch: only opening → idle ends an open');
process.exit(0);
