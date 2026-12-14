// Shared command plans versus the frozen edit rules, plus independent workflow
// requirements for full-phrase placement and an emptied document.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {Edit} from './reference/timeline-edit.mjs';
import {createRustTimelineNotesBackend,readRustTimelineNotesCore} from '../src/ui/rust-timeline-notes.js';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
// The page-side loader (src/record/rust-loop-format.ts stored(), the old website's and the fake desktop host's path) does not
// carry endSet (a hand-set song end); the shipped apps reopen songs in Rust, which keeps it (rust/src/looper/music_end_tests.rs).
const reopened=s=>{if(!s)return s;const {endSet,...rest}=s;return rest;};
const {instance}=await WebAssembly.instantiate(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url))),core=instance.exports;
const backend=createRustTimelineNotesBackend(core);
installRustLoopFormat(createRustLoopFormatBackend(core));
const report={accepted:false,cases:0,lifetimeCases:0};
const clean=()=>assert.equal(core.note_timeline_notes_live(),0);
const context={length:16,loop:true,quantize:[0,.5],enabled:true};
const input={play:.86,meter:4,track:null,armed:0};
let seed=0xc11b0a;const random=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/2**32);
for(const grid of [0,.25,.5,1])for(let c=0;c<60;c++){
 const e=backend.create();try{
  const data=Array.from({length:8},(_,i)=>({id:i+1,track:i%2,layer:i%2,beat:.1+random()*4,midi:24+Math.floor(random()*65),duration:.1+random(),velocity:.1+random()*.9}));
  const q=[grid,[0,.5,1,.25][c%4]],ids=[7,2,5],selected=ids.map(id=>data[id-1]);
  e.sync(data,{...context,quantize:q});e.select(ids);
  assert.equal(e.planCommand('copy',input).status,'copied');assert.equal(e.commands.clipboard,3);
  const clip=Edit.clip(selected),g=Edit.grid({quantized:t=>q[t]},selected[0].track);
  const paste=e.planCommand('paste',input).action;
  assert.equal(paste.kind,'place');assert.equal(paste.at,Math.round(input.play/g)*g);
  assert.equal(paste.track,selected[0].track);assert.deepEqual(paste.notes,clip.notes);assert.equal(paste.initializeLength,null);
  const duplicate=e.planCommand('duplicate',input).action;
  assert.equal(duplicate.at,clip.from+Math.max(g,Math.ceil(clip.span/g-1e-9)*g));assert.deepEqual(duplicate.notes,clip.notes);
  for(const [name,key]of [['left','ArrowLeft'],['right','ArrowRight'],['up','ArrowUp'],['down','ArrowDown']])for(const big of [false,true]){
   // ⇧← and ⇧→ move a bar (ae6a3630), as a part moves; ⇧↑ ⇧↓ an octave.
   const across=big&&(key==='ArrowLeft'||key==='ArrowRight');
   let want=[];Edit.nudge({length:16,quantized:t=>across?input.meter:q[t],editNotes:n=>(want=n,n.length)},selected,key,across?false:big);
   const plan=e.planCommand(name,{...input,big});assert.deepEqual(plan.action?.edits||[],want);
  }
  const range=Edit.cycleBars(clip.from,clip.from+clip.span,4);
  assert.deepEqual(e.planCommand('cycle',input).action,{kind:'cycle',...range});
  assert.deepEqual(e.planCommand('delete',input).action,{kind:'delete',ids});
  e.clear();assert(e.canCommand('paste'));assert.equal(e.commands.clipboard,3);
  e.planCommand('selectAll',input);assert.deepEqual(e.state.ids,data.map(n=>n.id));
  e.clear();e.planCommand('selectAll',{...input,track:1});assert.deepEqual(e.state.ids,[2,4,6,8]);
  report.cases++;
 }finally{e.dispose();}clean();
}
// Real shared Looper/history: the clipboard survives deleting the last notes.
for(const meter of [3,4,7])for(const grid of [0,.25,.5,1]){
 const e=backend.create(),create=createRustLooperBackend(core);
 const l=create({clock:()=>0,tempo:()=>120,meter:()=>meter,setTimer:()=>1,clearTimer(){},noteOn(){},noteOff(){},cancel(){},onState(){}});
 try{
  l.load({version:2,length:28,layers:[{track:0,notes:[{id:1,beat:0,midi:60,duration:.5,velocity:.6},{id:2,beat:19,midi:64,duration:.75,velocity:.9}]}],quantize:[grid,0]});
  const sync=()=>e.sync(l.notes(false),{length:l.length,loop:true,quantize:[l.quantized(0),l.quantized(1)],enabled:true});
  sync();e.select([1,2]);e.planCommand('copy',{...input,meter});
  const before=l.notes(false).map(({beat,midi,duration,velocity})=>({beat,midi,duration,velocity}));
  l.deleteNotes(e.planCommand('delete',{...input,meter}).action.ids);sync();
  assert.equal(l.length,0);assert(e.canCommand('paste'));
  const action=e.planCommand('paste',{...input,meter,play:400}).action;
  assert.equal(action.at,0);assert(action.initializeLength>=19.75);
  l.batch(()=>{for(const [i,n]of action.notes.entries()){
   assert.notEqual(l.addNote(action.track,{...n,beat:n.beat+action.at}),null);
   if(i===0)l.setLength(action.initializeLength);
  }});
  assert.deepEqual(l.notes(false).map(({beat,midi,duration,velocity})=>({beat,midi,duration,velocity})),before);
  l.undo();assert.equal(l.notes(false).length,0);l.redo();assert.equal(l.notes(false).length,2);
  const saved=l.snapshot();l.clear();l.load(saved);assert.deepEqual(reopened(l.snapshot()),reopened(saved));
  // Nonempty loops reject the complete placement before any document write.
  sync();const unchanged=l.snapshot(),plan=e.planCommand('paste',{...input,meter,play:l.length-1});
  assert.equal(plan.status,'noRoom');assert.equal(plan.action,null);assert.deepEqual(l.snapshot(),unchanged);assert.equal(e.commands.clipboard,2);
  report.cases++;
 }finally{e.dispose();l.dispose();}clean();
}
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_commands_version:()=>0}),/ABI/);
for(const boundary of ['action_output','action_output_len']){
 let grow=false;const key='note_timeline_notes_'+boundary;
 const wrapped={...core,[key](...args){const r=core[key](...args);if(grow){grow=false;core.memory.grow(1);}return r;}};
 const e=createRustTimelineNotesBackend(wrapped).create();try{grow=true;e.sync([],{...context,length:0});assert.equal(e.commands.clipboard,0);report.lifetimeCases++;}finally{e.dispose();}clean();
}
// A malformed second packet cannot publish half of a host snapshot.
{
 let bad=false;const wrapped={...core,note_timeline_notes_action_output_len(id){return bad?3:core.note_timeline_notes_action_output_len(id);}};
 const e=createRustTimelineNotesBackend(wrapped).create();try{
  const data=[{id:1,track:0,layer:0,beat:0,midi:60,duration:.5,velocity:.7}];e.sync(data,context);e.select([1]);const before=e.state,commands=e.commands;
  bad=true;assert.throws(()=>e.planCommand('copy',input),/size/);assert.equal(e.state,before);assert.equal(e.commands,commands);report.lifetimeCases++;
 }finally{e.dispose();}clean();
}
{
 const a=backend.create(),b=backend.create();try{
  const data=[{id:1,track:0,layer:0,beat:0,midi:60,duration:.5,velocity:.7}];a.sync(data,context);b.sync(data,context);a.select([1]);a.planCommand('copy',input);
  assert.equal(b.commands.clipboard,0);a.clearClipboard();assert.equal(a.commands.clipboard,0);a.dispose();assert.throws(()=>a.planCommand('copy',input),/disposed/);report.lifetimeCases++;
 }finally{a.dispose();b.dispose();}clean();
}
report.accepted=true;console.log(JSON.stringify({...report,owners:core.note_timeline_notes_live()}));
