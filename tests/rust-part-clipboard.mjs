// Complete take folders and raw timing are independent requirements, rather than
// parity with the old active-take-only clipboard. Looper remains the writer.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustLooperBackend,readRustLooperCore} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
const core=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)))).exports;
const format=createRustLoopFormatBackend(core);installRustLoopFormat(format);const create=createRustLooperBackend(core);
const host=meter=>({clock:()=>0,tempo:()=>120,meter:()=>meter,setTimer:()=>1,clearTimer(){},noteOn(){},noteOff(){},cancel(){},onState(){}});
const clone=x=>structuredClone(x),near=(a,b)=>assert(Math.abs(a-b)<1e-9,`${a} != ${b}`);
const document=(grid=1,active=1)=>({version:2,length:16,quantize:[grid,1],layers:[
 {track:0,span:[4,8],group:7,take:1,active:active===0,notes:[{id:1,beat:grid?Math.round(3.8/grid)*grid:3.8,raw:3.8,midi:60,duration:.5,velocity:.7}]},
 {track:0,span:[4,12],group:7,take:2,active:active===1,notes:[{id:2,beat:grid?Math.round(7.8/grid)*grid:7.8,raw:7.8,midi:67,duration:.75,velocity:.8}]},
 {track:1,span:[0,4],notes:[{id:3,beat:1,midi:72,duration:.5,velocity:.6}]}]});
function clean(){for(const n of ['note_looper_live_loopers','note_looper_live_operations','note_looper_live_buffers','note_loop_format_live_buffers'])assert.equal(core[n](),0,n);}
let cases=0,roundtrips=0,rejected=0;
function roundtrip(l,meter){const saved=l.snapshot(),other=create(host(meter));try{assert(format.sanitize(saved));assert(other.load(clone(saved)));assert.deepEqual(other.snapshot(),saved);roundtrips++;}finally{other.dispose();}}
function transaction(l,run,check,meter=4){const before=l.snapshot(),value=run();assert(value!=null);const after=l.snapshot();check(value,after,before);l.undo();assert.deepEqual(l.snapshot(),before);l.redo();assert.deepEqual(l.snapshot(),after);roundtrip(l,meter);cases++;return value;}
function verify(clip,after,indexes,at,track,grid,looping,before){
 const placed=after.layers.slice(before.layers.length);assert.equal(placed.length,clip.regions.length);
 const group=placed[0].group;assert(group>7);assert(placed.every(l=>l.group===group));assert.equal(indexes.length,1);assert.equal(after.layers[indexes[0]].active,true);
 for(let i=0;i<placed.length;i++){const p=placed[i],r=clip.regions[i];assert.equal(p.track,track);assert.equal(p.take,r.take);assert.equal(p.active,r.active);assert.deepEqual(p.span,[r.start+at,r.end+at]);
  for(let j=0;j<r.notes.length;j++){const n=r.notes[j],a=p.notes[j];let raw=(n.raw??n.beat)+at,b=n.beat+at;
   if(grid){b=Math.round(raw/grid)*grid;if(raw<after.length&&b>=after.length)b=looping?0:Math.floor((after.length-1e-9)/grid)*grid;}
   near(a.beat,b);if(grid)near(a.raw,raw);else assert.equal(a.raw,undefined);assert.equal(a.duration,n.duration);assert.equal(a.midi,n.midi);assert.equal(a.velocity,n.velocity);
  }
 }
 const ids=after.layers.flatMap(l=>l.notes.map(n=>n.id));assert.equal(new Set(ids).size,ids.length);assert.deepEqual(after.layers.slice(0,before.layers.length),before.layers);
}
for(const meter of [3,4,7])for(const src of [0,.25,1])for(const dst of [0,.25,1])for(const active of [0,1])for(const looping of [false,true]){
 const l=create(host(meter));try{
  const data=document(src,active);data.quantize[1]=dst;assert(l.load(data));l.setLoop(looping);const before=l.snapshot(),undo=l.canUndo,clip=l.regionsCopy([active,1-active,active]);
  assert.equal(clip.kind,'note-regions');assert.equal(clip.version,2);assert.equal(clip.regions.length,2);assert.deepEqual(l.snapshot(),before);assert.equal(l.canUndo,undo);
  for(let i=0;i<2;i++){const c=clip.regions[i],s=before.layers[i];assert.equal(c.group,7);assert.equal(c.take,i+1);assert.equal(c.active,i===active);assert.deepEqual([c.start,c.end],[0,i?8:4]);assert.equal(c.notes[0].beat,s.notes[0].beat-4);if(src)assert.equal(c.notes[0].raw,s.notes[0].raw-4);else assert.equal(c.notes[0].raw,undefined);}
  const at=16; // exactly where it is asked to go: the editor snaps the playhead to its grid, the Looper rounds nothing
  transaction(l,()=>l.regionsPaste(clone(clip),{track:1,beat:16}),(ids,after,old)=>verify(clip,after,ids,at,1,dst,looping,old),meter);
  l.undo();assert.deepEqual(l.snapshot(),before);
  transaction(l,()=>l.regionDuplicate(active),(lead,after,old)=>verify(clip,after,[lead],12,0,src,looping,old),meter);
  const copied=l.regionsCopy([2,active]);assert.equal(copied.regions[0].track,1,'Selected part order is retained');assert.equal(copied.regions.length,3);
 }finally{l.dispose();}clean();
}
// A negative relative onset/raw value is valid clipboard data. At the timeline
// start, advance the anchor just enough to retain every note and the exact rests.
{
 const l=create(host(4)),empty=create(host(4));try{
  l.load({version:2,length:8,quantize:[1,0],layers:[{track:0,span:[.2,4.2],notes:[{id:1,beat:0,raw:0,midi:60,duration:.5,velocity:.7}]}]});const clip=l.regionsCopy([0]);assert.equal(clip.regions[0].notes[0].beat,-.2);assert.equal(clip.regions[0].notes[0].raw,-.2);
  empty.quantize(0,1);transaction(empty,()=>empty.regionsPaste(clip,{track:0,beat:0}),(ids,after)=>{assert.deepEqual(ids,[0]);near(after.layers[0].span[0],.2);near(after.layers[0].span[1],4.2);assert.equal(after.layers[0].notes[0].beat,0);assert.equal(after.layers[0].notes[0].raw,0);assert.equal(after.length,8);});
 }finally{l.dispose();empty.dispose();}clean();
}
// Cover the pasted part before reapplying quantize: original loop-edge wraps
// can move to beat four once the destination song extends to eight beats.
{
 const l=create(host(4)),dest=create(host(4));try{
  l.load({version:2,length:4,quantize:[1,0],layers:[{track:0,span:[0,8],group:7,take:1,active:false,notes:[{id:1,beat:0,raw:3.9,midi:60,duration:.02,velocity:.7}]},{track:0,span:[0,8],group:7,take:2,active:true,notes:[{id:2,beat:0,raw:3.7,midi:67,duration:.02,velocity:.8}]}]});dest.quantize(0,1);const clip=l.regionsCopy([1]);
  transaction(dest,()=>dest.regionsPaste(clip,{beat:0}),(ids,after)=>{assert.deepEqual(ids,[1]);assert.equal(after.length,8);assert.deepEqual(after.layers.map(l=>l.notes[0].beat),[4,4]);assert.deepEqual(after.layers.map(l=>l.notes[0].raw),[3.9,3.7]);});
 }finally{l.dispose();dest.dispose();}clean();
}
// Malformed complete folders fail as one operation; no fallback to legacy,
// dropped alternative, changed history, consumed IDs or partial placement.
{
 const l=create(host(4));try{l.load(document());const original=l.snapshot(),valid=l.regionsCopy([1]),undo=l.canUndo,redo=l.canRedo;
  const mutate=[c=>c.version=3,c=>c.regions[0].active=true,c=>c.regions[0].group=null,c=>c.regions[0].take=0,c=>c.regions[1].notes=[],c=>c.regions[0].notes[0].raw=null,c=>c.regions[0].notes[0].raw=NaN,c=>c.regions[0].notes[0].midi=128,c=>c.regions[0].notes[0].midi={__noteNegativeZero:true},c=>c.regions[0].notes[0].raw={__noteNegativeZero:true},c=>c.regions[0].track=5,c=>c.regions[0].end=5000];
  for(const change of mutate){const c=clone(valid);change(c);assert.equal(l.regionsPaste(c,{track:1,beat:16}),null);assert.deepEqual(l.snapshot(),original);assert.equal(l.canUndo,undo);assert.equal(l.canRedo,redo);rejected++;}
  const lead=l.regionDuplicate(1,{to:4096});assert.equal(lead,null);assert.deepEqual(l.snapshot(),original);rejected++;
  transaction(l,()=>l.regionsPaste(valid,{track:1,beat:16}),(ids,after)=>{assert.equal(after.layers[3].notes[0].id,4);assert.equal(after.layers[3].group,8);});
 }finally{l.dispose();}clean();
}
// Legacy v1 clips still paste with their existing permissive note admission.
{
 const l=create(host(4));try{l.load({version:2,length:4,layers:[{track:0,notes:[{id:1,beat:0,midi:60,duration:.5,velocity:.7}]}]});assert.deepEqual(l.regionsPaste({kind:'note-regions',version:1,regions:[{track:0,start:0,end:4,notes:[{beat:0,midi:64,duration:.5,velocity:.7},{beat:-1,midi:128,duration:0,velocity:1}]}]},{beat:4}),[1]);assert.equal(l.snapshot().layers[1].notes.length,1);cases++;}finally{l.dispose();}clean();
}
// Capacity covers every take. A failed folder copy consumes neither IDs nor
// group tags, and freeing one note admits the whole two-note folder atomically.
{
 const l=create(host(4));try{const d=document();d.layers[2].notes=Array.from({length:65533},(_,i)=>({id:i+3,beat:0,midi:72,duration:.5,velocity:.6}));l.load(d);const clip=l.regionsCopy([1]),before=l.snapshot(),undo=l.canUndo;
  assert.equal(l.regionDuplicate(1),null);assert.equal(l.regionsPaste(clip,{beat:16}),null);assert.deepEqual(l.snapshot(),before);assert.equal(l.canUndo,undo);rejected+=2;
  l.deleteNote(3);const made=l.regionsPaste(clip,{beat:16});assert.equal(made.length,1);const after=l.snapshot();assert.equal(after.layers[3].notes[0].id,65536);assert.equal(after.layers[4].notes[0].id,65537);assert.equal(after.layers[3].group,8);assert.equal(after.layers.flatMap(l=>l.notes).length,65536);assert(format.sanitize(after));cases++;
 }finally{l.dispose();}clean();
}
// An exhausted external ID/group counter must reject the whole operation,
// including the f64 addition boundary where computing next + count can round.
for(const field of ['id','group']){
 const l=create(host(4));try{const d=document();if(field==='id'){d.layers[1].notes[0].id=Number.MAX_SAFE_INTEGER-1;d.layers[2].notes[0].id=3;}else for(let i=0;i<2;i++)d.layers[i].group=Number.MAX_SAFE_INTEGER;
 l.load(d);const before=l.snapshot(),clip=l.regionsCopy([1]),undo=l.canUndo;assert.equal(l.regionsPaste(clip,{beat:16}),null);assert.deepEqual(l.snapshot(),before);assert.equal(l.canUndo,undo);rejected++;}finally{l.dispose();}clean();
}
// A real host callback can replace the song during publication. The created
// layer result is captured before the callback; no stale indexes are dereferenced.
for(const operation of ['paste','duplicate']){
 let l,armed=false,calls=0;l=create({...host(4),onChange(){if(armed){armed=false;calls++;l.clear();}}});try{
  l.load(document());const clip=l.regionsCopy([1]);armed=true;
  if(operation==='paste')assert.deepEqual(l.regionsPaste(clip,{beat:16}),[4]);else assert.equal(l.regionDuplicate(1),4);
  assert.equal(calls,1);assert.equal(l.layerCount,0);assert.equal(l.state,'empty');cases++;
 }finally{l.dispose();}clean();
}
// Meter is also a host callback. Copy/duplicate must not use a selection's old
// layer indexes after that callback changes the document.
for(const operation of ['copy','duplicate']){
 let l,armed=false;l=create({...host(4),meter(){if(armed){armed=false;l.clear();}return 4;}});try{
  l.load(document());armed=true;assert.equal(operation==='copy'?l.regionsCopy([1]):l.regionDuplicate(1),null);assert.equal(l.layerCount,0);cases++;
 }finally{l.dispose();}clean();
}
assert.throws(()=>readRustLooperCore({...core,note_looper_version:()=>1}),/ABI/);
console.log(JSON.stringify({accepted:true,cases,roundtrips,rejected,owners:0}));
