// A part drag must paint the final musical positions without editing the song.
// Compare copied Rust preview packets with the actual Looper transaction, including
// hidden takes, destination grids, reversible raw timing and loop-edge extension.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
import {createRustTimelineNotesBackend} from '../src/ui/rust-timeline-notes.js';
const core=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)))).exports;
installRustLoopFormat(createRustLoopFormatBackend(core));
const create=createRustLooperBackend(core),backend=createRustTimelineNotesBackend(core);
const host=meter=>({clock:()=>0,tempo:()=>120,meter:()=>meter,setTimer:()=>1,clearTimer(){},noteOn(){},noteOff(){},cancel(){},onState(){}});
const context=(l,meter=4,parts=l.regions())=>({length:l.length,loop:l.loop,quantize:[l.quantized(0),l.quantized(1)],enabled:true,meter,parts});
const projection=n=>({id:n.id,beat:n.beat,midi:n.midi,duration:n.duration,track:n.track,copy:0});
let cases=0,notes=0,lifetime=0;
function clean(){for(const name of ['note_timeline_notes_live','note_looper_live_loopers','note_looper_live_operations','note_looper_live_buffers'])assert.equal(core[name](),0,name);}
function check(document,meter,dx,target,free=true){
 const l=create(host(meter)),e=backend.create();try{
  assert(l.load(document));l.setLoop(document.loop!==false);assert.equal(l.loop,document.loop!==false);const before=l.snapshot(),data=l.notes(false),source=l.regions()[0];
  e.sync(data,context(l,meter));assert(e.pressRegion(source.layer,100,100,50,'move'));
  assert.deepEqual(e.regions.notes,[]);e.regionMotion(100+dx*50,120,target,free);
  const preview=e.regions.preview,projected=e.regions.notes;
  assert(projected.length);assert(Object.isFrozen(projected));assert(projected.every(Object.isFrozen));
  assert(projected.every(n=>n.track===(target??source.track)));
  assert.deepEqual(l.snapshot(),before,'Preview leaves document and history alone');
  const plan=e.finishRegion();
  if(!plan){assert.equal(preview.delta,0);assert.equal(preview.toTrack,source.track);e.cancel();cases++;return;}
  assert(e.regions.pending);assert.deepEqual(e.regions.notes,projected,'Pending paint survives until acknowledgment');
  assert(l.regionMove(0,{dBeat:plan.action.delta,...(plan.action.track!=null?{track:plan.action.track}:{})}));
  assert.equal(l.length,preview.length,'Quantize uses the length after covering all takes');
  const ids=new Set(projected.map(n=>n.id));
  assert.deepEqual(projected,l.notes(false).filter(n=>ids.has(n.id)).map(projection));notes+=projected.length;
  const after=l.snapshot();l.undo();assert.deepEqual(l.snapshot(),before);l.redo();assert.deepEqual(l.snapshot(),after);
  e.sync(l.notes(false),context(l,meter));assert.equal(e.regions.preview,null);assert.deepEqual(e.regions.notes,[]);cases++;
 }finally{e.dispose();l.dispose();}clean();
}
for(const meter of [3,4,7])for(const grid of [0,.25,.5,1])for(const looping of [false,true])for(const grouped of [false,true])for(const target of [0,1])for(const delta of [-9,-.4,.4,3.7,5000]){
 const layers=[{track:0,span:[4,8],notes:[{id:1,beat:4,raw:3.8,midi:60,duration:.5,velocity:.7},{id:2,beat:6,raw:5.8,midi:64,duration:.75,velocity:.8}],...(grouped?{group:9,take:1,active:true}:{})}];
 if(grouped)layers.push({track:0,span:[4,8],group:9,take:2,active:false,notes:[{id:3,beat:5,raw:4.7,midi:67,duration:12,velocity:.6}]});
 check({version:2,length:8,loop:looping,quantize:[1,grid],layers},meter,delta,target);
}
// A wrapped note can move to beat four as extending the part removes the old
// loop-edge wrap. Translating the old rectangle would leave it near beat zero.
for(const looping of [false,true])for(const grid of [0,.25,1])for(const delta of [0,.05,4]){
 check({version:2,length:4,loop:looping,quantize:[1,grid],layers:[{track:0,span:[0,4],notes:[{id:1,beat:0,raw:3.9,midi:60,duration:.02,velocity:.7}]}]},4,delta,1);
}
// An inactive take's tail or meter can change without changing any visible note
// or bounds, or the part can go: the editor sees it in the parts and cancels both
// active and pending previews. Region focus stays unless the part is gone.
for(const pending of [false,true])for(const reason of ['reach','bar','missing']){
 let meter=4;const l=create({...host(4),meter:()=>meter}),e=backend.create();try{
  const document={version:2,length:8,layers:[{track:0,span:[4,8],group:7,take:1,active:true,notes:[{id:1,beat:4,midi:60,duration:.5,velocity:.7}]},{track:0,span:[4,8],group:7,take:2,active:false,notes:[{id:2,beat:4,midi:64,duration:.5,velocity:.7}]}]};
  l.load(document);
  const source=l.regions()[0];e.sync(l.notes(false),context(l));e.pressRegion(source.layer,0,0,50,'move');e.regionMotion(50,0,null,false);
  if(pending)e.finishRegion();assert(e.regions.notes.length);const revision=e.state.revision;
  if(reason==='reach'){document.layers[1].notes[0].duration=12;assert(l.load(document));}else if(reason==='bar')meter=3;
  const current=l.regions()[0];
  assert.deepEqual([current.start,current.end],[source.start,source.end]);
  if(reason==='reach')assert.equal(current.reach,16);if(reason==='bar')assert.equal(current.bar,3);
  // A reload names its parts afresh: the selection, like the drag, goes with the old song.
  e.sync(l.notes(false),context(l,meter,reason==='missing'?[]:l.regions()));
  assert.equal(e.state.revision,revision);assert.equal(e.regions.preview,null);assert.deepEqual(e.regions.notes,[]);assert.equal(e.regions.selection,reason==='bar'?0:null);assert.equal(e.finishRegion(),null);lifetime++;
 }finally{e.dispose();l.dispose();}clean();
}
console.log(JSON.stringify({accepted:true,cases,notes,lifetime,liveOwners:0}));
