// The main window's voice for an export, from the state lane alone (src/desktop/export.ts ExportCarry; second
// state-machine pass A4): an export started in a popped-out Library is carried by the main window once its Export
// window has been seen and closed, and how it ended is said once. Headless: the real client on a fake bridge.
//   node tests/export-voice.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {nodeDesktop} from './lib/node-desktop.mjs';

const desk = await nodeDesktop();
const exp = await import('../src/desktop/export.js');
const said = [];
exp.connectExportVoice((text, hold = false, alert = false) => said.push([text, hold, alert]));
const idle = {opening: null, exporting: false, export: null, ended: null, exportWindow: false, filesWaiting: 0, instrumentsWaiting: 0};
const songs = v => desk.publish([{type: 'songs', value: {...idle, ...v}}]);
const progress = (fraction, more = {}) => ({exporting: true, export: {kind: 'wav', name: 'Night drive', phase: 'rendering', fraction, renders: null, started: 1000}, ...more});

// History: an ending from before this page is not said.
await songs({ended: {id: 1, kind: 'wav', name: 'Old', outcome: 'finished', receipt: {kind: 'wav', path: '/a/Old.wav', folder: 'a', seconds: 3}, message: null, fraction: 1, took: 2}});
assert.deepEqual(said, [], 'history is not said');

// Another window (a popped-out Library) exports: this page's exportRun knows nothing of it.
await songs({exporting: true, export: {kind: 'wav', name: 'Night drive', phase: 'choosing', fraction: null, renders: null, started: null}});
await songs(progress(.1));
assert.deepEqual(said, [], 'its save sheet and its first moments, before its window shows: nothing');
await songs(progress(.2, {exportWindow: true}));
assert.deepEqual(said, [], 'its window open speaks for it');
await songs(progress(.3));
assert.equal(said.length, 1, 'its window closed mid-bounce: the main window carries it (A4)');
assert.match(said[0][0], /^Exporting/); assert.equal(said[0][1], true, 'held while it runs');
await songs(progress(.6));
assert.match(said.at(-1)[0], /60%/, 'the carried line follows the percent');
await songs({ended: {id: 2, kind: 'wav', name: 'Night drive', outcome: 'finished', receipt: {kind: 'wav', path: '/Music/Night drive.wav', folder: 'Music', seconds: 95}, message: null, fraction: 1, took: 40}});
assert.match(said.at(-1)[0], /Bounced “Night drive” as WAV/, 'how it ended is said');
assert.equal(said.at(-1)[1], false);
const n = said.length;
await songs({ended: {id: 2, kind: 'wav', name: 'Night drive', outcome: 'finished', receipt: {kind: 'wav', path: '/Music/Night drive.wav', folder: 'Music', seconds: 95}, message: null, fraction: 1, took: 40}, filesWaiting: 1});
assert.equal(said.length, n, 'once');
assert.deepEqual(exp.exportCarryOf(), {kind: 'idle', ended: 2, said: true});
console.log('ok an export from another window: carried once its window closed, its end said once');

// An export whose window stays open: nothing said, at its end either.
await songs({...progress(.1), export: {...progress(.1).export, started: 2000}, exportWindow: true});
await songs({ended: {id: 3, kind: 'wav', name: 'Night drive', outcome: 'failed', receipt: null, message: 'The disk is full.', fraction: .4, took: 3}, exportWindow: true});
assert.equal(said.length, n, 'its window says it all');
console.log('ok an export shown in its window throughout: the voice says nothing');

// A failure carried by the voice is an alert.
await songs({...progress(.1), export: {...progress(.1).export, started: 3000}, exportWindow: true});
await songs({...progress(.2), export: {...progress(.2).export, started: 3000}});
await songs({ended: {id: 4, kind: 'wav', name: 'Night drive', outcome: 'failed', receipt: null, message: 'The disk is full.', fraction: .4, took: 3}});
assert.deepEqual(said.at(-1).slice(1), [false, true], 'a carried failure is an alert');
console.log('ok a carried failure is an alert');

// The transition alone: an export never seen in its window is not carried; openFailed carries.
{
  const run = {kind: 'running', started: 5, window: 'unseen', ended: null};
  const s = {...idle, exporting: true, export: {kind: 'midi', name: 'X', phase: 'rendering', fraction: .5, renders: null, started: 5}};
  assert.equal(exp.stepExportCarry(run, s).line.kind, 'release', 'unseen: not carried');
  const f = exp.stepExportCarry(run, s, 'openFailed');
  assert.deepEqual([f.carry.window, f.line.kind], ['failed', 'hold'], 'its window could not open: carried');
  const ended = exp.stepExportCarry({kind: 'idle', ended: 6, said: false}, {...idle, ended: {id: 6, kind: 'midi', name: 'X', outcome: 'finished', receipt: {kind: 'midi', path: '/X.mid', folder: '', seconds: 1}, message: null, fraction: 1, took: 0}}, 'openFailed');
  assert.equal(ended.line.kind, 'say', 'ended before its window, which then could not open: its end is said');
  console.log('ok stepExportCarry: unseen is silent, a failed window carries');
}
process.exit(0);
