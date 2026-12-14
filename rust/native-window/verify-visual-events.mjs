// Read-only B1 acceptance: retain the existing audio/input verification, then
// require the new source → UI → post-window event accounting explicitly.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
await import('./verify.mjs');
const report=JSON.parse(readFileSync(process.argv[2],'utf8'));
const source=report.cleanup.visualEvents,final=report.window.visualLane,ui=report.window.ui.visualLane;
assert(source&&final&&ui,'Source and both visual receipt boundaries must be present.');
assert.equal(source.fault,null);assert.equal(source.undelivered,null);assert.equal(source.resolvedLights,0);
assert.equal(final.fault,null);assert.equal(ui.fault,null);
assert.equal(final.producerClosed,true);assert.equal(final.publishedCountReconciled,true);
assert.equal(final.capacity,4096);
assert(source.published>0&&Number.isSafeInteger(source.published));
assert.equal(final.received,source.published);assert.equal(final.lastSequence,source.published);
assert.equal(ui.lastSequence,ui.received);
assert.equal(ui.received+final.receivedAfterWindow,final.received,'Final off edges are separately retained after the UI ends.');
for(const row of [ui,final]) {
 assert.equal(row.voiceOn+row.voiceOff+row.lightOn+row.lightOff+row.moves,row.received);
 assert(Number.isSafeInteger(row.lastAudioFrame)&&row.lastAudioFrame>=0&&row.lastAudioFrame<=report.capture.frames);
 assert(Number.isFinite(row.lastControlSeconds)&&row.lastControlSeconds>=0);
}
assert(ui.received>0,'Actual native UI drains the typed event lane.');
assert(ui.lastAudioFrame<=final.lastAudioFrame&&ui.lastControlSeconds<=final.lastControlSeconds);
assert.equal(final.voiceOn,report.events.filter(e=>e.kind==='voice-on').length);
assert.equal(final.voiceOff,report.events.filter(e=>e.kind==='voice-off').length);
assert.equal(final.voiceOn,report.cleanup.allocatedVoices);
assert.equal(final.voiceOff,report.cleanup.logicalEnded);
assert.equal(final.lightOn,final.lightOff,'Every published visual light reaches its final off.');
console.log(`PASS native visual events ${report.qa.mode}: ${source.published} ordered source edges = ${ui.received} UI receipts + ${final.receivedAfterWindow} final tail; no fault, missing edge or retained light.`);
