// Reconcile actual native region gestures with canonical notes at each checkpoint.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
await import('./verify.mjs');
const r=JSON.parse(readFileSync(process.argv[2],'utf8'));assert.equal(r.qa.mode,'Regions');
assert(r.device.hardMuted&&!r.device.monitorEnabled);assert(r.persistence.savedLatest&&r.persistence.threadJoined);assert.equal(r.persistence.failures,0);
const actions=r.window.ui.injectedInput,at=name=>{const a=actions.find(a=>a.action===name);assert(a,name);return a;};
const initial=at('region-move-down').notesBefore,base=initial.find(n=>n.layer===0),other=initial.find(n=>n.layer===1);
assert.equal(initial.length,2);assert(base&&other);
const sourceRegion=at('region-move-down').regionsBefore.find(r=>r.layer===0);assert(sourceRegion);
for(const [name,track]of [['region-check-move',0],['region-check-cross',1]]){
 const movedRegion=at(name).regionsBefore.find(r=>r.layer===0);assert.deepEqual([movedRegion.start,movedRegion.end,movedRegion.track],[sourceRegion.start+1,sourceRegion.end+1,track]);
 const notes=at(name).notesBefore;assert.equal(notes.length,2);const moved=notes.find(n=>n.id===base.id);assert.deepEqual(moved,{...base,beat:base.beat+1,track});assert.deepEqual(notes.find(n=>n.id===other.id),other);
}
assert.deepEqual(at('region-check-cancel').notesBefore,initial);
assert.deepEqual(at('region-check-undo').notesBefore,initial);
const repeated=at('region-check-repeat').notesBefore,region=at('region-repeat-down').regionsBefore.find(r=>r.layer===0),span=region.end-region.start;
assert.equal(repeated.length,3);assert.deepEqual(repeated.find(n=>n.id===base.id),base);assert.deepEqual(repeated.find(n=>n.id===other.id),other);
const copy=repeated.find(n=>![base.id,other.id].includes(n.id));assert(copy);assert.deepEqual(copy,{...base,id:copy.id,beat:base.beat+span});
assert.deepEqual(at('region-check-redo').notesBefore,repeated);assert.deepEqual(r.looper.notes,repeated);
const repeatedRegion=r.looper.regions.find(r=>r.layer===0);assert.deepEqual([repeatedRegion.start,repeatedRegion.end],[region.start,region.end+span]);
const edits=r.events.filter(e=>e.kind==='loop-note-command');assert.equal(edits.length,3);assert(edits.every(e=>e.accepted&&e.revision===e.currentRevision));
assert.equal(r.window.ui.noteOns,2);assert.equal(r.window.ui.noteOffs,2);assert.equal(r.window.ui.tracksLayout.regionDragging,false);assert.equal(r.window.ui.tracksLayout.regionPending,false);assert.equal(r.window.ui.tracksLayout.regionSelection,0);
assert(r.window.ui.tracksLayout.regions.length>=2);
console.log('PASS native regions: snapped move, track transfer, repeat, cancellation, single-step history, canonical notes and saved cleanup.');
