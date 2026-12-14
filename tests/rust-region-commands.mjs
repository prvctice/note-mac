// Shared application ownership, exercised against the real document/history.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustTimelineNotesBackend,readRustTimelineNotesCore} from '../src/ui/rust-timeline-notes.js';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
const {instance}=await WebAssembly.instantiate(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url))),core=instance.exports;
installRustLoopFormat(createRustLoopFormatBackend(core));
const backend=createRustTimelineNotesBackend(core),report={accepted:false,workflows:0,rejected:0,lifetimes:0};
const doc=()=>({version:2,length:16,layers:[
 {track:0,group:7,take:1,active:false,span:[4,8],notes:[{id:1,beat:4,raw:3.8,midi:60,duration:.5,velocity:.7}]},
 {track:0,group:7,take:2,active:true,span:[4,12],notes:[{id:2,beat:8,raw:7.8,midi:67,duration:.75,velocity:.8}]},
],quantize:[1,0]});
for(const meter of [3,4,7])for(const target of [0,1]){
 const e=backend.create(),l=createRustLooperBackend(core)({clock:()=>0,tempo:()=>120,meter:()=>meter,setTimer:()=>1,clearTimer(){},noteOn(){},noteOff(){},cancel(){},onState(){}});
 try{
  l.load(doc());
  const sync=()=>e.sync(l.notes(false),{length:l.length,loop:true,quantize:[l.quantized(0),l.quantized(1)],enabled:true,meter,parts:l.regions()});
  // The editor knows the selected part from the parts it was given; paste and split land on the zoom's grid.
  const input=(play=0)=>({play,meter,track:null,armed:target,pixelsPerBeat:100});
  const selected=()=>l.regions().find(r=>r.layer===e.regions.selection)||null;
  sync();assert(e.selectRegion(1));const original=l.snapshot();
  const copy=e.planCommand('copy',input());assert.deepEqual(copy.action,{kind:'regionCopy',layer:1});
  assert.equal(e.commands.clipboardKind,'none');
  const clip=l.regionsCopy([copy.action.layer]);assert(e.acceptRegionClip(clip,copy.revision));assert.equal(e.commands.clipboardKind,'regions');assert.equal(e.commands.clipboard,2);assert.deepEqual(l.snapshot(),original);
  const del=e.planCommand('delete',input()).action;assert.equal(del.kind,'regionDelete');l.regionDelete(del.layer);sync();
  assert.equal(l.length,0);assert(e.canCommand('paste',input()));
  const paste=e.planCommand('paste',input(100)).action;assert.equal(paste.kind,'regionPaste');assert.equal(paste.at,0);assert.equal(paste.track,target);
  const made=l.regionsPaste(paste.clip,{track:paste.track,beat:paste.at});sync();assert.deepEqual(made,[1]);assert(e.selectRegion(1));
  const pasted=l.snapshot();assert.equal(pasted.layers.length,2);assert.equal(pasted.layers[0].active,false);assert.equal(pasted.layers[1].active,true);
  assert(pasted.layers.every(n=>n.track===target));assert(pasted.layers.every((n,i)=>Math.abs(n.span[1]-n.span[0]-[4,8][i])<1e-10));
  assert(pasted.layers[0].notes[0].midi===60&&pasted.layers[1].notes[0].midi===67);
  l.undo();assert.equal(l.snapshot(),null);l.redo();assert.deepEqual(l.snapshot(),pasted);sync();
  const dupe=e.planCommand('duplicate',input()).action;assert.deepEqual(dupe,{kind:'regionDuplicate',layer:1});const index=l.regionDuplicate(dupe.layer);assert.equal(index,3);sync();e.selectRegion(index);
  assert.equal(e.commands.clipboardKind,'regions');assert.equal(e.commands.clipboard,2);
  l.undo();sync();e.selectRegion(1);
  const r=selected();for(const play of [r.start,r.end,r.start+1e-10])assert(!e.canCommand('split',input(play)));
  assert(e.canCommand('split',input((r.start+r.end)/2)));const split=e.planCommand('split',input((r.start+r.end)/2)).action;assert.equal(split.kind,'regionSplit');assert.equal(l.regionSplit(split.layer,split.at),false);assert.deepEqual(l.snapshot(),pasted);report.rejected++;
  const cycle=e.planCommand('cycle',input()).action;assert.equal(cycle.kind,'cycle');assert(cycle.start<=r.start&&cycle.end>=r.end);assert.equal(cycle.start%meter,0);assert.equal(cycle.end%meter,0);
  e.planCommand('deselect',input());assert.equal(e.regions.selection,null);assert.equal(e.commands.clipboardKind,'regions');
  // Copying notes replaces the region clipboard; later region copy replaces notes.
  e.select([pasted.layers[1].notes[0].id]);assert.equal(e.planCommand('copy',input()).status,'copied');assert.equal(e.commands.clipboardKind,'notes');assert.equal(e.planCommand('paste',input()).action.kind,'place');
  e.clear();assert(e.selectRegion(1));const again=e.planCommand('copy',input());assert(e.acceptRegionClip(l.regionsCopy([1]),again.revision));
  // Neither malformed nor stale replies may erase the last valid clipboard.
  for(const bad of [null,{...clip,version:3},{...clip,regions:[]}, {...clip,regions:clip.regions.map((r,i)=>i?r:{...r,notes:r.notes.map(n=>({...n,raw:NaN}))})}, {...clip,regions:clip.regions.map((r,i)=>i?r:{...r,notes:r.notes.map(n=>({...n,midi:{__noteNegativeZero:true}}))})}]){
   assert.equal(e.acceptRegionClip(bad,e.state.revision),false);assert.equal(e.commands.clipboardKind,'regions');report.rejected++;
  }
  const revision=e.state.revision;assert(l.regionMove(1,{dBeat:1}));sync();assert.equal(e.acceptRegionClip(clip,revision),false);assert.equal(e.commands.clipboardKind,'regions');report.rejected++;
  e.clear();const clear=e.planCommand('delete',{...input(),track:target}).action;assert.deepEqual(clear,{kind:'clearTrack',track:target});l.clearTrack(clear.track);sync();assert.equal(l.length,0);
  const final=e.planCommand('paste',input()).action;assert.equal(final.kind,'regionPaste');assert(l.regionsPaste(final.clip,{track:final.track,beat:final.at}));sync();
  const saved=l.snapshot();l.clear();l.load(saved);assert.deepEqual(l.snapshot(),saved);report.workflows++;
 }finally{e.dispose();l.dispose();}
 for(const key of ['note_timeline_notes_live','note_looper_live_loopers','note_looper_live_operations','note_looper_live_buffers','note_loop_format_live_buffers'])assert.equal(core[key](),0,key);
}
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_commands_version:()=>1}),/ABI/);
for(const boundary of ['clip_input','clip_output','clip_output_len']){
 let grow=false;const key='note_timeline_notes_'+boundary,wrapped={...core,[key](...args){const value=core[key](...args);if(grow){grow=false;core.memory.grow(1);}return value;}};
 const e=createRustTimelineNotesBackend(wrapped).create();try{
  const n={id:1,beat:0,midi:60,duration:.5,velocity:.7,track:0,layer:0};e.sync([n],{length:4,loop:true,quantize:[0,0],enabled:true});
  const clip={kind:'note-regions',version:2,regions:[{track:0,start:0,end:4,notes:[{beat:-0,midi:60,duration:.5,velocity:.7,raw:-0}]}]};grow=boundary==='clip_input';assert(e.acceptRegionClip(clip,e.state.revision));
  grow=boundary!=='clip_input';const plan=e.planCommand('paste',{play:0,meter:4,track:null,armed:0});assert.equal(plan.action.kind,'regionPaste');assert(Object.is(plan.action.clip.regions[0].notes[0].raw,-0));report.lifetimes++;
 }finally{e.dispose();}assert.equal(core.note_timeline_notes_live(),0);
}
report.accepted=true;console.log(JSON.stringify({...report,owners:core.note_timeline_notes_live()}));
