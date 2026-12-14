// Read-only Waves/Ice workflow acceptance; generic device/WAV/generation gates stay
// in the existing verifier. No window, device, compiler or storage mutations.
import assert from 'node:assert/strict';
import {readFileSync}from'node:fs';
await import('./verify.mjs');
const report=JSON.parse(readFileSync(process.argv[2],'utf8'));
assert(['Waves','WaveRestore','Ice','IceRestore','Rhodes','RhodesRestore'].includes(report.qa.mode));
const restored=report.qa.mode.endsWith('Restore'),ice=report.qa.mode.startsWith('Ice'),rhodes=report.qa.mode.startsWith('Rhodes'),lead=rhodes?'rhodes':ice?'ice':'waves';
const ui=report.window.ui,source=report.cleanup.visualEvents,receipts=report.window.visualLane,paper=ui.paper;
assert(report.device.hardMuted&&!report.device.monitorEnabled);
assert.equal(report.completion.reason,'window-close');assert.equal(ui.closeRequests,1);
assert.equal(ui.noteOns,restored?2:4);assert.equal(ui.noteOffs,restored?1:3);assert.equal(ui.pointerCaptures,0);
assert.deepEqual(report.instruments.tracks,[lead,'vibraphone']);assert.equal(report.instruments.selected,lead);
assert.equal(report.instruments.selectionDisposed,true);assert.equal(report.instruments.followQueued,false);assert.equal(report.instruments.settingsPersistent,report.settingsPersistence?.enabled===true&&report.settingsPersistence.savedLatest===true&&report.settingsPersistence.readError===null&&report.settingsPersistence.writeError===null);
assert.equal(report.looper.disposed,true);assert.equal(report.looper.notes.length,2);
assert.deepEqual(report.looper.notes.map(n=>[n.track,n.midi,n.velocity]).sort(),[[0,48,.7],[1,50,.7]]);
const starts=report.commands.filter(row=>row.intent.kind==='start');
assert.deepEqual([...new Set(starts.map(row=>row.intent.instrument??'glass'))].sort(),[lead,'vibraphone'].sort());
const leadVoices=starts.filter(row=>row.intent.instrument===lead);assert(leadVoices.length>0);
const closingVoice=leadVoices.at(-1);
assert.equal(closingVoice.intent.midi,48);
assert(report.commands.some(row=>row.slot===closingVoice.slot&&row.generation===closingVoice.generation&&(rhodes?row.intent.kind==='exponential-envelope'&&Math.abs(row.intent.duration-.006)<1e-10:row.intent.kind==='envelope'&&row.intent.endKind==='Stop')),'Closing the held voice executes its shared Stop envelope.');
assert(ui.instrumentStates.some(row=>row.selected==='vibraphone'));
assert(ui.instrumentStates.some(row=>row.selected===lead&&JSON.stringify(row.tracks)===JSON.stringify([lead,'vibraphone'])));
for(const event of report.events.filter(row=>row.kind==='loop-note-on')){
 assert.equal(typeof event.when,'number');
 const matches=starts.filter(row=>row.intent.midi===event.midi&&Math.abs(row.intent.requestedTime-event.when)<1e-10);
 assert.equal(matches.length,1,'Each scheduled loop note has one matching source generation.');
 assert.equal(matches[0].intent.instrument,event.track===0?lead:'vibraphone');
}
if(restored)assert.deepEqual([...new Set(report.events.filter(row=>row.kind==='loop-note-on').map(row=>row.track))].sort(),[0,1],'Reopening plays both saved track sounds.');
if(ice){
 assert(leadVoices.every(row=>Math.abs(row.intent.brightness-6200/8500)<1e-12),'Native Ice uses its shared authored tone default.');
 if(restored)assert(leadVoices.every(row=>row.intent.release===.9),'Session-only Ice release returns to its shared default.');
 else assert(leadVoices.every(row=>Math.abs(row.intent.release-.9)>.01),'The actual Release widget reaches live and loop Ice voices.');
}
if(rhodes){
 assert(leadVoices.every(row=>Math.abs(row.intent.brightness-1)<1e-12),'Fresh Rhodes uses the shared native tone default.');
 if(restored)assert(leadVoices.every(row=>row.intent.release===.7),'Session-only Rhodes release returns to the shared default.');
 else assert(leadVoices.every(row=>Math.abs(row.intent.release-.7)>.01),'The actual Release widget reaches live and loop Rhodes.');
 const reads=report.events.filter(row=>row.kind==='rhodes-gain-read');assert(reads.length>0);
 const closeRead=reads.findLast(row=>row.slot===closingVoice.slot&&row.generation===closingVoice.generation);
 assert(closeRead&&closeRead.origin==='renderer','Held close reads the actual generation-stamped output value.');
 const closeEnvelope=report.commands.findLast(row=>row.slot===closingVoice.slot&&row.generation===closingVoice.generation&&row.intent.kind==='exponential-envelope');
 assert.equal(closeEnvelope.intent.held,Math.max(Math.fround(closeRead.value),.0001));
 for(const start of leadVoices){const commands=report.commands.filter(row=>row.slot===start.slot&&row.generation===start.generation);
  assert(!commands.some(row=>row.intent.kind==='envelope'),'Rhodes never uses the Suite linear envelope.');
  assert(commands.some(row=>row.intent.kind==='exponential-envelope'));
  assert.deepEqual([...new Set(commands.filter(row=>row.intent.kind==='clean-mode').map(row=>row.intent.mode))].sort(),[0,1,2,3,4]);
 }
}
if(restored&&!ice&&!rhodes){
 assert(leadVoices.every(row=>row.intent.attack===.12),'Session-only sound controls restore their native default/minimum.');
}
if(!restored){
 if(!ice&&!rhodes)assert(leadVoices.every(row=>row.intent.attack>.12),'The actual Attack widget reaches both live and loop voices.');
 const held=starts.filter(row=>row.intent.instrument==='vibraphone'&&row.intent.midi===48);
 assert.equal(held.length,1,'One live Vibraphone is held across loop Stop.');
 assert(!report.commands.some(row=>row.slot===held[0].slot&&row.generation===held[0].generation&&row.intent.kind==='envelope'&&row.intent.endKind==='Stop'),'Loop Stop preserves the held player voice.');
}
assert.equal(source.fault,null);assert.equal(source.undelivered,null);assert.equal(source.resolvedLights,0);
assert.equal(receipts.fault,null);assert.equal(receipts.producerClosed,true);assert.equal(receipts.publishedCountReconciled,true);
assert.equal(receipts.received,source.published);assert.equal(receipts.voiceOn,report.events.filter(row=>row.kind==='voice-on').length);
assert.equal(receipts.voiceOff,receipts.voiceOn);assert.equal(receipts.lightOn,receipts.lightOff);
assert.equal(paper.error,null);assert.equal(paper.received,receipts.received);assert.equal(paper.consumed,paper.received);
assert.equal(paper.disposed,true);assert.equal(paper.surfaceLive,false);assert.equal(paper.textureLive,false);
assert.equal(ui.layout.soundOpen,true);assert.equal(ui.layout.instrumentSelectors.length,7);
assert(ui.layout.instrumentSelectorsVisible.every(Boolean),'Every sound selector is inside the visible clipped viewport.');
for(const rect of ui.layout.instrumentSelectors){assert(rect&&rect.height>=44);assert(rect.x>=ui.layout.scene.x);assert(rect.x+rect.width<=ui.layout.scene.x+ui.layout.scene.width);assert(rect.y>=ui.layout.scene.y);assert(rect.y+rect.height<=ui.layout.scene.y+ui.layout.scene.height);}
if(ice||rhodes){assert.equal(ui.layout.soundAttack,null);assert(ui.layout.soundRelease&&ui.layout.soundRelease.height>=44);}
else assert(ui.layout.soundAttack&&ui.layout.soundAttack.height>=44);
assert.equal(report.persistence.enabled,true);assert.equal(report.persistence.restored,restored);
assert.equal(report.persistence.threadJoined,true);assert.equal(report.persistence.savedLatest,true);
assert.equal(report.persistence.pending,false);assert.equal(report.persistence.queuedTickets,0);
if(restored)assert.equal(report.persistence.written,0);else assert(report.persistence.written>0);
console.log('PASS native '+report.qa.mode+': instrument controls, shared track routing/follow, silent device, saved loop and complete cleanup.');
