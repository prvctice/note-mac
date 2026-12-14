// Authored part requirements. Frozen old Looper comparisons cover unchanged
// operations; this suite checks the corrected arrangement and saved metadata.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend,readRustLoopFormatCore} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
import {createRustTimelineNotesBackend} from '../src/ui/rust-timeline-notes.js';
import {create as legacy} from './reference/note-looper.mjs';
// The page-side loader (src/record/rust-loop-format.ts stored(), the old website's and the fake desktop host's path) does not
// carry endSet (a hand-set song end); the shipped apps reopen songs in Rust, which keeps it (rust/src/looper/music_end_tests.rs).
const reopened=s=>{if(!s)return s;const {endSet,...rest}=s;return rest;};
const core=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)))).exports;
const format=createRustLoopFormatBackend(core);installRustLoopFormat(format);
const create=createRustLooperBackend(core),notes=createRustTimelineNotesBackend(core);
const host=(meter=()=>4)=>({clock:()=>0,tempo:()=>120,meter,setTimer:()=>1,clearTimer(){},noteOn(){},noteOff(){},cancel(){},onState(){}});
const n=(id,beat,midi=60)=>({id,beat,midi,duration:.5,velocity:.7});
const doc=()=>({version:2,length:4,layers:[{track:0,notes:[n(1,.13),n(2,1.37,64)]},{track:1,notes:[n(3,1,67)]}],instruments:['glass','rhodes']});
const copy=x=>structuredClone(x),span=(l,i=0)=>{const r=l.regions().find(r=>r.layer===i);return[r.start,r.end];};
let cases=0,roundtrips=0;
function clean(){for(const name of ['note_looper_live_loopers','note_looper_live_operations','note_looper_live_buffers','note_loop_format_live_buffers','note_timeline_notes_live'])assert.equal(core[name](),0,name);}
// A part's key names it while its song is open: a reopened song names its parts afresh.
const unkeyed=regions=>regions.map(({key,...r})=>r);
function roundtrip(l){const saved=l.snapshot(),other=create(host(()=>l.regions()[0]?.bar??4));try{assert(other.load(JSON.parse(JSON.stringify(saved))));assert.deepEqual(reopened(other.snapshot()),reopened(saved));assert.deepEqual(unkeyed(other.regions()),unkeyed(l.regions()));roundtrips++;}finally{other.dispose();}}
// The editor sees the song's notes and parts.
const observe=(e,l,quantize=[0,0])=>e.sync(l.notes(false),{length:l.length,loop:true,quantize,enabled:true,meter:4,parts:l.regions()});
function transaction(l,change,verify){const before=l.snapshot();assert(change());const after=l.snapshot();verify(after);l.undo();assert.deepEqual(l.snapshot(),before,'One undo restores the whole part and song reach');l.redo();assert.deepEqual(l.snapshot(),after);roundtrip(l);cases++;}

// A part moves anywhere its span stays in the song (D2): original timing and
// inactive alternatives travel with it and never hold it off beat 0 (a played
// onset that would land before the song is kept at 0). Preview and commit agree.
for(const grouped of [false,true]){
 const l=create(host()),e=notes.create();try{
  const layers=[{track:0,notes:[{...n(1,4),raw:3.8}],...(grouped?{group:7,take:1,active:true}:{})}];
  if(grouped)layers.push({track:0,group:7,take:2,active:false,notes:[{...n(2,4,64),raw:3.2}]});
  l.load({version:2,length:16,quantize:[1,0],layers});const before=l.snapshot(),source=l.regions()[0];
  observe(e,l,[1,0]);
  assert(e.pressRegion(source.layer,0,0,50,'move'));e.regionMotion(-400,0,null,false);
  const delta=-4;assert.equal(source.moveLimits[0],delta);assert.equal(e.regions.preview.delta,delta);
  const plan=e.finishRegion();assert.equal(plan.action.delta,delta);
  transaction(l,()=>l.regionMove(0,{dBeat:plan.action.delta}),after=>{
   assert.deepEqual(span(l),[source.start+delta,source.end+delta]);assert(format.sanitize(after));
   for(let i=0;i<layers.length;i++)assert.equal(after.layers[i].notes[0].raw,Math.max(0,before.layers[i].notes[0].raw+delta));
  });e.settle();cases++;
 }finally{e.dispose();l.dispose();}clean();
}
{
 const l=create(host()),e=notes.create();try{
  const source={version:2,length:16,quantize:[1,0],layers:[
   {track:0,span:[4,8],group:7,take:1,active:true,notes:[{...n(1,4),raw:3.8}]},
   {track:0,span:[4,8],group:7,take:2,active:false,notes:[{...n(2,4),raw:3.2}]}]};
  // The song is replaced under the drag with the same notes: its parts are new parts, so the drag is dropped with
  // no edit, though the notes (and so the note revision) are the same.
  l.load(source);observe(e,l,[1,0]);
  const revision=e.state.revision,bounds=l.regions()[0];e.pressRegion(bounds.layer,0,0,50,'move');e.regionMotion(-100,0,null,false);
  assert(e.regions.dragging);
  source.layers[1].notes[0].raw=3.1;l.load(source);observe(e,l,[1,0]);
  assert.equal(e.state.revision,revision);const current=l.regions()[0];assert.deepEqual([current.start,current.end],[bounds.start,bounds.end]);
  assert.equal(e.regions.preview,null);assert.equal(e.finishRegion(),null);cases++;
 }finally{e.dispose();l.dispose();}clean();
}
{
 const l=create(host()),e=notes.create();try{
  l.load({version:2,length:4096,quantize:[1,0],layers:[{track:0,span:[4091,4091.25],notes:[{...n(1,4091),raw:4091.49}]}]});
  const source=l.regions()[0],before=l.snapshot();observe(e,l,[1,0]);
  e.pressRegion(source.layer,0,0,100,'loop');e.regionMotion(1e6,0,null,false);const times=e.regions.preview.times;
  assert.equal(times,19,'A live loop repeats up to the song limit (its notes are not copied)');
  assert.equal(l.regionLoop(0,times+1),false);assert.deepEqual(l.snapshot(),before);
  transaction(l,()=>l.regionLoop(0,times),after=>assert(format.sanitize(after)));e.cancel();cases++;
 }finally{e.dispose();l.dispose();}clean();
}

// The exact reproduced defect: preserve the opening rest and full four-beat
// part when the notes move one beat. History and reload retain [1,5]. An older
// song opens with its parts' drawn bounds as their spans (D5).
{
 const l=create(host());try{
  assert(l.load(doc()));const before=l.snapshot();assert.deepEqual(before.layers.map(l=>l.span),[[0,4],[0,4]]);
  transaction(l,()=>l.regionMove(0,{dBeat:1}),after=>{assert.deepEqual(span(l),[1,5]);assert.equal(after.length,8);assert.deepEqual(after.layers[0].span,[1,5]);assert.deepEqual(after.layers[0].notes,before.layers[0].notes.map(n=>({...n,beat:n.beat+1})));assert.deepEqual(after.layers[1],before.layers[1]);assert.deepEqual(after.instruments,before.instruments);});
  // This retains the former duplicate/move/split/repeat/clipboard trace with
  // explicit requirements for each part and its opening/trailing rests.
  const duplicateBeats=l.snapshot().layers[0].notes.map(n=>n.beat+7);
  transaction(l,()=>l.regionDuplicate(0,{to:8,track:1})!==null,after=>{assert.deepEqual(span(l,2),[8,12]);assert.equal(after.layers[2].track,1);assert.deepEqual(after.layers[2].notes.map(n=>n.beat),duplicateBeats);});
  const movedBeats=duplicateBeats.map(beat=>beat-1.25);
  transaction(l,()=>l.regionMove(2,{dBeat:-1.25,track:0}),after=>{assert.deepEqual(span(l,2),[6.75,10.75]);assert.equal(after.layers[2].track,0);assert.deepEqual(after.layers[2].notes.map(n=>n.beat),movedBeats);});
  transaction(l,()=>l.regionSplit(2,8),after=>{assert.deepEqual(span(l,2),[6.75,8]);assert.deepEqual(span(l,3),[8,10.75]);assert.equal(after.layers[2].notes.length,1);assert.equal(after.layers[3].notes.length,1);});
  // A live loop (D3): the part repeats to 10.5; its notes are not copied.
  transaction(l,()=>l.regionLoop(2,2),after=>{assert.deepEqual(span(l,2),[6.75,8]);assert.equal(l.regions()[2].loopEnd,10.5);assert.equal(after.layers[2].loopEnd,10.5);assert.deepEqual(after.layers[2].notes.map(n=>n.beat),[movedBeats[0]]);});
  const clip=l.regionsCopy([0,2,3,3]);assert.equal(clip.regions.length,3);const count=l.snapshot().layers.length;
  transaction(l,()=>l.regionsPaste(clip,{beat:24,track:0})!==null,after=>{for(let i=0;i<clip.regions.length;i++){const r=clip.regions[i],part=after.layers[count+i];assert.deepEqual(part.span,[24+r.start,24+r.end]);assert.equal(part.loopEnd,r.loopEnd===undefined?undefined:24+r.loopEnd);assert.deepEqual(part.notes.map(n=>[n.beat,n.duration,n.midi,n.velocity]),r.notes.map(n=>[n.beat+24,n.duration,n.midi,n.velocity]));}});
 }finally{l.dispose();}clean();
}
// Format admission preserves optional spans and rejects corrupt authored bounds.
{
 const source=doc();source.layers[0].span=[.25,4.25];const normalized=format.sanitize(source);
 assert.deepEqual(normalized.layers[0].span,[.25,4.25]);assert.deepEqual(normalized.layers[0].notes,format.sanitize(doc()).layers[0].notes);
 for(const value of [null,[],[0],[0,1,2],[-1,4],[4,4],[4,3],[0,4097],[NaN,4],[0,Infinity],['0',4]]){const bad=doc();bad.layers[0].span=value;assert.equal(format.sanitize(bad),null);cases++;}
 assert.throws(()=>readRustLoopFormatCore({...core,note_loop_format_version:()=>1}),/version/);
}
// Alternate takes share one part envelope; moving and choosing a take cannot
// jump its boundaries. Every take, including the inactive one, moves intact.
{
 const l=create(host());try{
  l.load({version:2,length:16,layers:[{track:0,group:7,take:1,active:true,notes:[n(1,.13)]},{track:0,group:7,take:2,active:false,notes:[n(2,5.37,64)]}]});
  assert.deepEqual(span(l,0),[0,8]);assert.deepEqual(span(l,1),[0,8]);
  transaction(l,()=>l.regionMove(0,{dBeat:1}),after=>{assert.deepEqual(after.layers.map(l=>l.span),[[1,9],[1,9]]);assert.deepEqual(after.layers.map(l=>l.notes[0].beat),[1.13,6.37]);});
  assert(l.chooseTake(7,2));assert.deepEqual(span(l,1),[1,9]);assert.equal(l.notes(false)[0].midi,64);roundtrip(l);cases++;
  const taken=l.snapshot();assert.equal(l.regionSplit(0,5),false,'A split that needs empty alternative takes is unavailable, never promoted into simultaneous parts');assert.deepEqual(l.snapshot(),taken);cases++;
 }finally{l.dispose();}clean();
}
// Whole-part limits are shared with the gesture preview, and rejected copy,
// paste and repeat requests leave document/history unchanged.
{
 const l=create(host()),e=notes.create();try{
  l.load({version:2,length:4096,layers:[{track:0,span:[4092,4096],notes:[n(1,4093)]}]});
  const before=l.snapshot();observe(e,l);
  e.pressRegion(0,0,0,50,'move');e.regionMotion(500,0,null,false);assert.equal(e.regions.preview.delta,0);assert.equal(e.finishRegion(),null);
  assert.equal(l.regionMove(0,{dBeat:1}),false);assert.equal(l.regionDuplicate(0,{to:4096}),null);assert.equal(l.regionLoop(0,1),false);
  const clip=l.regionsCopy([0]);assert.equal(l.regionsPaste(clip,{beat:4096}),null);assert.deepEqual(l.snapshot(),before);l.undo();assert.equal(l.snapshot(),null,'Rejected operations add no history entry');l.redo();assert.deepEqual(l.snapshot(),before);
  transaction(l,()=>l.regionMove(0,{dBeat:-1e9}),()=>{assert.deepEqual(span(l),[0,4]);assert.equal(l.notes(false)[0].beat,1);});
 }finally{e.dispose();l.dispose();}clean();
}
// Authored boundaries are stable under quantize and meter changes, expand when
// the player explicitly edits/adds outside them, and survive a shorter song end.
{
 let meter=4;const l=create(host(()=>meter));try{
  l.load({...doc(),length:16,layers:[doc().layers[0]]});l.regionMove(0,{dBeat:1});
  const original=l.snapshot();l.quantize(0,.5);assert.deepEqual(span(l),[1,5]);l.quantize(0,0);assert.deepEqual(span(l),[1,5]);assert.deepEqual(l.snapshot().layers[0].notes,original.layers[0].notes);
  transaction(l,()=>l.editNote(2,{beat:6.25,duration:.5}),()=>assert.deepEqual(span(l),[1,6.75]));
  transaction(l,()=>l.addNote(0,{beat:9.25,midi:67,duration:.5})!==null,()=>assert.deepEqual(span(l),[1,9.75]));
  meter=3;assert.deepEqual(span(l),[1,9.75]);l.setLength(3);assert.deepEqual(span(l),[1,9.75]);roundtrip(l);cases++;
 }finally{l.dispose();}clean();
}
{
 const l=create(host(()=>3));try{
  l.load({version:2,length:4092,layers:[{track:0,span:[4088,4092],notes:[n(1,4089)]}]});
  transaction(l,()=>l.regionMove(0,{dBeat:4}),after=>{assert.equal(after.length,4096);assert.deepEqual(span(l),[4092,4096]);});
 }finally{l.dispose();}clean();
}
// Generated musical comparisons retain the old core as an independent note
// oracle, while exact part envelopes and history follow the corrected contract.
let seed=0x7150ab;const random=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/2**32);
for(const grouped of [false,true])for(const grid of [0,.25,1])for(let i=0;i<32;i++){
 const l=create(host()),ref=legacy(host());try{
  const source={version:2,length:16,quantize:[grid,0],layers:[{track:0,notes:[n(1,4.13),n(2,5.37,64)],...(grouped?{group:9,take:1,active:true}:{})},{track:grouped?0:1,notes:[n(3,4.41,67)],...(grouped?{group:9,take:2,active:false}:{})}]};
  l.load(source);ref.load(source);const before=l.snapshot(),delta=-3+random()*10,target=i%2;
  transaction(l,()=>l.regionMove(0,{dBeat:delta,track:target}),after=>{
   assert(ref.regionMove(0,{dBeat:delta,track:target}));const expected=ref.snapshot(),end=8+delta;
   for(const j of grouped?[0,1]:[0])expected.layers[j].span=[4+delta,end];
   if(!grouped)expected.layers[1].span=[4,8]; // the other part's span, filled in on load (D5)
   expected.length=Math.max(expected.length,Math.ceil((end-1e-6)/4)*4);
   assert.deepEqual(after,expected);assert.deepEqual(span(l),[4+delta,end]);
  });assert.deepEqual(before.layers.map(l=>l.notes.map(n=>n.id)),l.snapshot().layers.map(l=>l.notes.map(n=>n.id)));
 }finally{l.dispose();ref.stop();}clean();
}
console.log(JSON.stringify({accepted:true,cases,roundtrips,owners:0}));
