// Read-only instrument workflow acceptance. The existing full WAV, device,
// command-generation and cleanup gates remain unchanged in verify.mjs.
import assert from 'node:assert/strict';
import {readFileSync}from'node:fs';
await import('./verify.mjs');
const report=JSON.parse(readFileSync(process.argv[2],'utf8'));
const restored=report.qa.mode==='InstrumentRestore';
assert(restored||report.qa.mode==='Instruments');
const ui=report.window.ui,source=report.cleanup.visualEvents,receipts=report.window.visualLane,paper=ui.paper;
assert(report.device.hardMuted&&!report.device.monitorEnabled);
assert.equal(report.completion.reason,'window-close');assert.equal(ui.closeRequests,1);
assert.equal(ui.noteOns,restored?1:4);assert.equal(ui.noteOffs,restored?1:4);assert.equal(ui.pointerCaptures,0);
assert.deepEqual(report.instruments.tracks,['wurlitzer','vibraphone']);assert.equal(report.instruments.selected,'vibraphone');
assert.equal(report.instruments.selectionDisposed,true);assert.equal(report.instruments.followQueued,false);assert.equal(report.instruments.settingsPersistent,false);
assert.equal(report.looper.disposed,true);assert.equal(report.looper.notes.length,2);
assert.deepEqual(report.looper.notes.map(n=>[n.track,n.midi,n.velocity]).sort(),[[0,48,.7],[1,50,.7]]);
const starts=report.commands.filter(row=>row.intent.kind==='start');
const kinds=[...new Set(starts.map(row=>row.intent.instrument??'glass'))].sort();
assert.deepEqual(kinds,restored?['vibraphone','wurlitzer']:['glass','vibraphone','wurlitzer']);
const states=ui.instrumentStates;
assert(states.some(row=>row.selected==='vibraphone'&&JSON.stringify(row.tracks)==='["wurlitzer","vibraphone"]'));
if(!restored){
 const wurl=states.findIndex(row=>row.selected==='wurlitzer');
 const glass=states.findIndex((row,i)=>i>wurl&&row.selected==='glass');
 assert(wurl>=0&&glass>wurl&&states.some((row,i)=>i>glass&&row.selected==='vibraphone'),'Selection follows the armed track through shared policy.');
 const held=starts.filter(row=>row.intent.instrument==='vibraphone'&&row.intent.midi===48);
 assert.equal(held.length,1,'One live Vibraphone note is held through the natural ending.');
 const start=held[0],ended=report.events.filter(row=>row.kind==='source-ended'&&row.slot===start.slot&&row.generation===start.generation);
 assert.equal(ended.length,1,'Exactly one source-ended acknowledgment for this generation.');
 const elapsed=ended[0].audioFrame/report.device.sampleRate-start.intent.requestedTime;
 assert(elapsed>=9-1/report.device.sampleRate&&elapsed<=9+512/report.device.sampleRate,'The original nine-second source stop remains on the audio clock.');
 assert(!report.commands.some(row=>row.slot===start.slot&&row.generation===start.generation&&row.intent.kind==='envelope'),'Stopping the loop preserves the held player voice.');
 const index=report.events.indexOf(ended[0]);
 assert(report.events.findIndex(row=>row.kind==='voice-off'&&row.voice===ended[0].voice)>index,'The held-key intent remains until its physical release.');
}
assert.equal(source.fault,null);assert.equal(source.undelivered,null);assert.equal(source.resolvedLights,0);
assert.equal(receipts.fault,null);assert.equal(receipts.producerClosed,true);assert.equal(receipts.publishedCountReconciled,true);
assert.equal(receipts.received,source.published);assert.equal(receipts.voiceOn,report.events.filter(row=>row.kind==='voice-on').length);
assert.equal(receipts.voiceOff,receipts.voiceOn);assert.equal(receipts.lightOn,receipts.lightOff);
assert.equal(paper.error,null);assert.equal(paper.received,receipts.received);assert.equal(paper.consumed,paper.received);
assert.equal(paper.disposed,true);assert.equal(paper.surfaceLive,false);assert.equal(paper.textureLive,false);
assert.equal(ui.layout.soundOpen,true);assert.equal(ui.layout.instrumentSelectors.length,6);
for(const rect of ui.layout.instrumentSelectors){assert(rect&&rect.height>=44);assert(rect.y>=ui.layout.scene.y);assert(rect.y+rect.height<=ui.layout.scene.y+ui.layout.scene.height);}
assert.equal(report.persistence.enabled,true);assert.equal(report.persistence.restored,restored);
assert.equal(report.persistence.threadJoined,true);assert.equal(report.persistence.savedLatest,true);
assert.equal(report.persistence.pending,false);assert.equal(report.persistence.queuedTickets,0);
if(restored)assert.equal(report.persistence.written,0);else assert(report.persistence.written>0);
console.log(`PASS native ${report.qa.mode}: shared selection, track sounds, ${restored?'unchanged restore':'natural source ending'}, silent device and complete cleanup.`);
