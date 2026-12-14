// Paired region fixture: retain the general device/stop/cleanup checks, then
// compare this restore against its own canonical source rather than Tracks QA.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {dirname,join} from 'node:path';
await import('./verify.mjs');
const r=JSON.parse(readFileSync(process.argv[2],'utf8')),source=JSON.parse(readFileSync(join(dirname(process.argv[2]),'regions.json'),'utf8'));
assert.equal(r.qa.mode,'RegionsRestore');assert.equal(source.qa.mode,'Regions');assert(source.qa.passed);
assert(r.persistence.restored&&r.persistence.savedLatest&&r.persistence.threadJoined);assert.equal(r.persistence.written,0);assert.equal(r.persistence.failures,0);
assert.deepEqual(r.looper.notes,source.looper.notes);assert.deepEqual(r.looper.regions,source.looper.regions);assert.deepEqual(r.looper.quantize,source.looper.quantize);
assert.equal(r.window.ui.noteOns,2);assert.equal(r.window.ui.noteOffs,1);assert(r.window.ui.sawHeld);assert.equal(r.completion.reason,'window-close');
assert(r.window.ui.loopStates.some(s=>s.mode==='playing'&&s.notes===3));assert(r.window.ui.loopStates.some(s=>s.mode==='paused'&&s.notes===3));
assert(r.events.some(e=>e.kind==='loop-note-on'));assert(r.events.some(e=>e.kind==='loop-note-off'&&e.when===null));
assert(r.commands.some(c=>c.intent.kind==='envelope'&&c.intent.endKind==='Stop'));
console.log('PASS native region restore: identical arrangement, playback/pause, live audition, close while held and zero retained owners.');
