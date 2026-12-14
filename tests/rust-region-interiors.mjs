// The musical projection is checked against a complete Looper transaction, not
// against the old box-only repeat preview. Copy identity is source ID + ordinal.
// A repeat is a live loop (D3): the part's notes are not copied; each repeat
// plays them moved by whole parts, as the Looper expands them.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
import {createRustTimelineNotesBackend} from '../src/ui/rust-timeline-notes.js';
import {ENGINE_TRACKS} from '../src/core/tracks.js';
const core=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)))).exports;
installRustLoopFormat(createRustLoopFormatBackend(core));
const create=createRustLooperBackend(core),backend=createRustTimelineNotesBackend(core);
const host=meter=>({clock:()=>0,tempo:()=>120,meter:()=>meter,setTimer:()=>1,clearTimer(){},noteOn(){},noteOff(){},cancel(){},onState(){}});
const context=(l,parts=l.regions())=>({length:l.length,loop:l.loop,quantize:[l.quantized(0),l.quantized(1)],enabled:true,meter:4,parts});
let cases=0,projectedNotes=0,capacityCases=0,lifetimeCases=0;
function clean(){for(const name of ['note_timeline_notes_live','note_looper_live_loopers','note_looper_live_operations','note_looper_live_buffers','note_loop_format_live_buffers'])assert.equal(core[name](),0,name);}
for(const meter of [3,4,7])for(const grid of [0,.25,1])for(const looping of [false,true])for(const grouped of [false,true])for(const times of [1,2,7]){
 const l=create(host(meter)),e=backend.create();try{
  const layers=[{track:0,span:[0,4],notes:[{id:1,beat:0,raw:3.9,midi:48,duration:.02,velocity:.7},{id:2,beat:3,raw:2.6,midi:84,duration:.5,velocity:.8}],...(grouped?{group:7,take:1,active:true}:{})}];
  if(grouped)layers.push({track:0,span:[0,4],group:7,take:2,active:false,notes:[{id:3,beat:5,raw:4.7,midi:67,duration:9,velocity:.6}]});
  assert(l.load({version:2,length:4,quantize:[grid,0],layers}));l.setLoop(looping);
  const before=l.snapshot(),data=l.notes(false),source=l.regions()[0];e.sync(data,context(l));
  assert(e.pressRegion(source.layer,0,0,50,'loop'));e.regionMotion(times*4*50,0,null,false);
  const p=e.regions.preview,notes=e.regions.notes;assert.equal(p.times,times);assert.equal(notes.length,2*(times+1));assert(notes.length<=65536);
  assert.deepEqual(l.snapshot(),before);assert.equal(new Set(notes.map(n=>n.id+':'+n.copy)).size,notes.length);
  for(const original of data)assert.equal(e.regionNote(original.id),notes.find(n=>n.id===original.id&&n.copy===0));
  const plan=e.finishRegion();assert(e.regions.pending);assert.deepEqual(e.regions.notes,notes);
  assert.equal(plan.action.kind,'regionLoop');assert(l.regionLoop(0,plan.action.times));assert.equal(l.length,p.length);
  const after=l.snapshot(),actual=after.layers[0].notes;
  assert.deepEqual(actual,before.layers[0].notes,'A live loop copies no notes');assert.equal(after.layers[0].loopEnd,4+4*times);
  for(const n of notes){const a=actual.find(original=>original.id===n.id);
   assert.deepEqual({beat:n.beat,midi:n.midi,duration:n.duration,track:n.track},{beat:a.beat+4*n.copy,midi:a.midi,duration:a.duration,track:0});
  }
  l.undo();assert.deepEqual(l.snapshot(),before);l.redo();assert.deepEqual(l.snapshot(),after);
  e.sync(l.notes(false),context(l));assert.equal(e.regions.preview,null);assert.deepEqual(e.regions.notes,[]);assert.equal(e.regionNote(1),undefined);
  cases++;projectedNotes+=notes.length;
 }finally{e.dispose();l.dispose();}clean();
}
// A real nearly full document, with inactive alternatives, caps the complete
// take group rather than just its visible notes. Zero capacity submits no edit.
for(const room of [0,3]){
 const l=create(host(4)),e=backend.create();try{
  const filler=Array.from({length:65536-room-2},(_,i)=>({id:i+3,beat:0,midi:60,duration:.5,velocity:.5}));
  l.load({version:2,length:4,layers:[{track:0,span:[0,4],group:7,take:1,active:true,notes:[{id:1,beat:0,midi:48,duration:.5,velocity:.7}]},{track:0,span:[0,4],group:7,take:2,active:false,notes:[{id:2,beat:0,midi:64,duration:.5,velocity:.7}]},{track:1,notes:filler}]});
  const source=l.regions()[0];assert.equal(source.repeatLimit,Math.floor(room/2));e.sync(l.notes(false),context(l));e.pressRegion(source.layer,0,0,50,'loop');e.regionMotion(4000,0,null,false);
  assert.equal(e.regions.preview.times,Math.floor(room/2));assert.equal(e.regions.notes.length,room?2:0);
  // Its repeats count against the song's note limit; none are stored.
  const plan=e.finishRegion();if(room){assert(plan);assert(l.regionLoop(0,plan.action.times));assert.equal(l.snapshot().layers.flatMap(l=>l.notes).length,65536-room);assert.equal(l.regionLoop(0,plan.action.times+1),false);}else assert.equal(plan,null);
  capacityCases++;
 }finally{e.dispose();l.dispose();}clean();
}
// A malformed variable-size region packet must not replace any previously
// copied snapshot or the cached original-note lookup used by paint. A bad track
// is one past the engine's last (every engine track is valid since 6a590f72).
for(const bad of ['copy','track','count','nonfinite']){
 let corrupt=false;const wrapped={...core,note_timeline_notes_region_output(id){const ptr=core.note_timeline_notes_region_output(id);if(corrupt){const p=new Float64Array(core.memory.buffer,ptr,core.note_timeline_notes_region_output_len(id));if(bad==='copy')p[24]=3;if(bad==='track')p[23]=ENGINE_TRACKS;if(bad==='count')p[14]=65537;if(bad==='nonfinite')p[16]=NaN;}return ptr;}};
 const e=createRustTimelineNotesBackend(wrapped).create();try{
  e.sync([{id:1,layer:0,track:0,beat:0,midi:60,duration:.5,velocity:.7}],{length:16,loop:true,quantize:[1,0],enabled:true,meter:4,parts:[{layer:0,key:1,track:0,start:0,end:4}]});e.pressRegion(0,0,0,50,'loop');e.regionMotion(400,0,null,false);
  assert.equal(e.regions.notes.length,3);const before=[e.state,e.commands,e.regions,e.regionNote(1)];corrupt=true;assert.throws(()=>e.regionMotion(400,0,null,false),/invalid/);
  [e.state,e.commands,e.regions,e.regionNote(1)].forEach((value,i)=>assert.equal(value,before[i]));corrupt=false;e.cancel();assert.deepEqual(e.regions.notes,[]);assert.equal(e.regionNote(1),undefined);lifetimeCases++;
 }finally{e.dispose();}clean();
}
console.log(JSON.stringify({accepted:true,cases,projectedNotes,capacityCases,lifetimeCases,owners:0}));
