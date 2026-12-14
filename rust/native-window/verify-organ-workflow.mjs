// Independent read-only acceptance of native Organ record/play/reopen artifacts.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
await import('./verify.mjs');
const report=JSON.parse(readFileSync(process.argv[2],'utf8'));
assert(['Organ','OrganRestore'].includes(report.qa.mode));
const restored=report.qa.mode==='OrganRestore',ui=report.window.ui;
assert(report.device.hardMuted&&!report.device.monitorEnabled);
assert.equal(report.completion.reason,'window-close');
assert.equal(ui.closeRequests,1);assert.equal(ui.noteOns,restored?2:4);assert.equal(ui.noteOffs,restored?1:3);assert.equal(ui.pointerCaptures,0);
assert.deepEqual(report.instruments.tracks,['organ','vibraphone']);assert.equal(report.instruments.selected,'organ');
assert.equal(report.instruments.settingsPersistent,true);assert.equal(report.instruments.selectionDisposed,true);assert.equal(report.instruments.followQueued,false);
assert.equal(report.looper.disposed,true);
assert.deepEqual(report.looper.notes.map(n=>[n.track,n.midi,n.velocity]).sort(),[[0,48,.7],[1,50,.7]]);
const starts=report.commands.filter(r=>r.intent.kind==='start');
assert.deepEqual([...new Set(starts.map(r=>r.intent.instrument))].sort(),['organ','vibraphone']);
const organ=starts.filter(r=>r.intent.instrument==='organ');assert(organ.length>0);
assert(organ.every(r=>r.intent.registration===1&&r.intent.destination===0));
const targets=report.commands.filter(r=>r.intent.kind==='organ-control');
assert.equal(targets.length,restored?1:2);
assert.equal(targets.at(-1).intent.speed,1,'Fast rotary reaches the prepared renderer.');
assert.equal(targets[0].intent.chorus,2,'Wide chorus reaches the prepared renderer.');
assert.deepEqual(ui.layout.organSettings,{registration:'jazz',chorus:'wide',rotary:'fast'});
for(const start of organ) {
 const commands=report.commands.filter(r=>r.slot===start.slot&&r.generation===start.generation);
 assert.deepEqual(commands.filter(r=>r.intent.kind==='clean-mode').map(r=>r.intent.mode).sort((a,b)=>a-b),Array.from({length:start.intent.percussion?11:10},(_,i)=>i));
}
const closing=organ.at(-1);assert.equal(closing.intent.midi,48);
assert(report.commands.some(r=>r.slot===closing.slot&&r.generation===closing.generation&&r.intent.kind==='envelope'&&r.intent.endKind==='Stop'));
for(const event of report.events.filter(r=>r.kind==='loop-note-on')){
 const matched=starts.filter(r=>r.intent.midi===event.midi&&Math.abs(r.intent.requestedTime-event.when)<1e-10);
 assert.equal(matched.length,1);assert.equal(matched[0].intent.instrument,event.track===0?'organ':'vibraphone');
}
assert.deepEqual([...new Set(report.events.filter(r=>r.kind==='loop-note-on').map(r=>r.track))].sort(),[0,1]);
if(!restored){
 for(const action of ['organ-registration-up','organ-chorus-up','organ-rotary-up'])assert(ui.injectedInput.some(r=>r.action===action));
 const held=starts.filter(r=>r.intent.instrument==='vibraphone'&&r.intent.midi===48);assert.equal(held.length,1);
 assert(!report.commands.some(r=>r.slot===held[0].slot&&r.generation===held[0].generation&&r.intent.kind==='envelope'&&r.intent.endKind==='Stop'),'Loop Stop preserves the held player.');
}
assert(ui.instrumentStates.some(r=>r.selected==='vibraphone'));
assert(ui.instrumentStates.some(r=>r.selected==='organ'&&JSON.stringify(r.tracks)===JSON.stringify(['organ','vibraphone'])));
const source=report.cleanup.visualEvents,receipts=report.window.visualLane,paper=ui.paper;
assert.equal(source.fault,null);assert.equal(source.undelivered,null);assert.equal(source.resolvedLights,0);
assert.equal(receipts.fault,null);assert.equal(receipts.producerClosed,true);assert.equal(receipts.publishedCountReconciled,true);
assert.equal(receipts.received,source.published);assert.equal(receipts.voiceOn,report.events.filter(r=>r.kind==='voice-on').length);
assert.equal(receipts.voiceOff,receipts.voiceOn);assert.equal(receipts.lightOn,receipts.lightOff);
assert.equal(paper.error,null);assert.equal(paper.received,receipts.received);assert.equal(paper.consumed,paper.received);
assert.equal(paper.disposed,true);assert.equal(paper.surfaceLive,false);assert.equal(paper.textureLive,false);
assert.equal(ui.layout.soundOpen,true);assert.equal(ui.layout.instrumentSelectors.length,7);assert(ui.layout.instrumentSelectorsVisible.every(Boolean));
assert.equal(ui.layout.soundAttack,null);assert.equal(ui.layout.soundRelease,null);
assert(ui.layout.organControls.every(r=>r&&r.height>=44));
for(const rect of ui.layout.instrumentSelectors){assert(rect.height>=44);assert(rect.x>=ui.layout.scene.x);assert(rect.x+rect.width<=ui.layout.scene.x+ui.layout.scene.width);assert(rect.y>=ui.layout.scene.y);assert(rect.y+rect.height<=ui.layout.scene.y+ui.layout.scene.height);}
for(const [key,persistence] of [['loop',report.persistence],['preferences',report.settingsPersistence]]) {
 assert.equal(persistence.enabled,true,key);assert.equal(persistence.restored,restored,key);assert.equal(persistence.threadJoined,true,key);assert.equal(persistence.savedLatest,true,key);assert.equal(persistence.pending,false,key);assert.equal(persistence.queuedTickets,0,key);
 if(restored&&key==='loop')assert.equal(persistence.written,0,key);else assert(persistence.written>0,key); // Armed-track follow changes the saved selected instrument.
}
console.log('PASS native '+report.qa.mode+': Organ choices, shared track routing/percussion, hard-muted device, preferences, loop and complete cleanup.');
