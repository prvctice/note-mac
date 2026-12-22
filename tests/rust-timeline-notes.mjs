// Actual WASM gestures versus frozen edit formulas and the original Looper's
// committed note normalization. No replacement snapping/fit implementation.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {Edit} from './reference/timeline-edit.mjs';
import {create as originalLooper} from './reference/note-looper.mjs';
import {createRustTimelineNotesBackend,readRustTimelineNotesCore,createTimelineNotes,installRustTimelineNotes,timelineNotesBackend} from '../src/ui/rust-timeline-notes.js';
const {instance}=await WebAssembly.instantiate(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url))),core=instance.exports;
const backend=createRustTimelineNotesBackend(core),report={passed:false,cases:0,comparisons:0,lifetimeCases:0,maximumError:0};
function near(a,b){report.comparisons++;if(Object.is(a,b))return;const error=Math.abs(a-b);report.maximumError=Math.max(report.maximumError,error);assert(error<=2e-10+1e-12*Math.abs(b),`${a} != ${b}`);}
const clone=x=>JSON.parse(JSON.stringify(x));
function looper(){return originalLooper({clock:()=>0,tempo:()=>120,setTimer:()=>1,clearTimer(){},noteOn(){},noteOff(){},cancel(){},onState(){}});}
let seed=0x147de03;const random=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/2**32);
const clean=()=>assert.equal(core.note_timeline_notes_live(),0,'All gesture owners retire.');
for(const resize of [false,true])for(const free of [false,true])for(const grid of [0,1,.5,.25])for(let c=0;c<35;c++){
  const reference=looper(),expected=looper(),editor=backend.create();
  try{
    const doc={version:2,length:8,layers:[0,1].map(track=>({track,notes:Array.from({length:4},(_,i)=>({id:1+track*4+i,beat:random()*6.9,duration:.08+random(),midi:Math.floor(random()*128),velocity:.2+random()*.8}))})),quantize:[0,0]};
    reference.load(doc);const q=[grid,[0,.25,.5,1][c%4]];q.forEach((g,t)=>reference.quantize(t,g));
    const before=reference.notes(false),saved=reference.snapshot(),byId=new Map(before.map(n=>[n.id,n]));
    const ids=[7,2,5],anchor=byId.get(ids[c%ids.length]);
    const context={length:8,loop:true,quantize:q,enabled:true};editor.sync(before,context);
    editor.select([7,2,7,5,999]);assert.deepEqual(editor.state.ids,ids);
    assert(editor.press(anchor.id,100,100,72.5,11.3,resize,false));
    let moved=false,changes=[];
    for(const [dx,dy]of [[1,1],[(random()-.5)*600,(random()-.5)*280],[(random()-.5)*600,(random()-.5)*280]]){
      editor.motion(100+dx,100+dy,free);moved ||= Math.hypot(dx,dy)>=3;changes=[];
      if(moved){const host={length:8,editNotes:edits=>(changes=edits,edits.length)};
        const g=Edit.grid({quantized:t=>q[t]},anchor.track);
        if(resize)Edit.resize(host,anchor,Edit.dragResize(anchor,dx/72.5,g,free));
        else {const m=Edit.dragMove(anchor,dx/72.5,-dy/11.3,g,free);Edit.move(host,ids.map(id=>byId.get(id)),m.dBeat,m.dPitch);}
      }
      assert.equal(editor.state.moved,moved);
      expected.load(clone(saved));if(changes.length)expected.editNotes(changes);
      const after=new Map(expected.notes(false).map(n=>[n.id,n]));
      for(const n of before){const p=editor.preview(n.id)||n,want=after.get(n.id);near(p.beat,want.beat);near(p.midi,want.midi);near(p.duration,want.duration);}
      // Equivalent observations, even fresh arrays, do not cancel musical motion.
      const revision=editor.state.revision;editor.sync(before.map(n=>({...n})),context,true);assert.equal(editor.state.revision,revision);assert(editor.state.dragging);
    }
    const commit=editor.finish();assert.equal(commit?.edits.length||0,changes.length);
    if(commit)for(let i=0;i<changes.length;i++){
      assert.deepEqual(Object.keys(commit.edits[i]),Object.keys(changes[i]));
      for(const key of Object.keys(changes[i]))near(commit.edits[i][key],changes[i][key]);
    }
    editor.settle();assert(!editor.state.pending);report.cases++;
  }finally{editor.dispose();reference.stop();expected.stop();}
  clean();
}
const data=[{id:1,track:0,layer:0,beat:.13,midi:60,duration:.4,velocity:.7},{id:2,track:1,layer:1,beat:1.37,midi:64,duration:.4,velocity:.8}];
const context={length:4,loop:true,quantize:[.5,1],enabled:true};
// Original Timeline end(): a plain body click collapses selection; a stationary
// duration-handle click keeps the group. Neither creates a document transaction.
for(const resize of [false,true]){
 const e=backend.create();try{e.sync(data,context);e.select([2,1]);assert(e.press(1,0,0,100,10,resize,false));
  assert.equal(e.finish(),null);assert.deepEqual(e.state.ids,resize?[2,1]:[1]);assert.equal(e.state.pending,false);report.cases++;
 }finally{e.dispose();}clean();
}
for(const reason of ['cancel','clear','notes','grid','disabled']){
 const e=backend.create();try{e.sync(data,context);e.select([2,1]);e.press(1,0,0,100,10,false,false);e.motion(20,-10,true);
  assert(e.state.moved);assert.equal(e.preview(1).beat,.5);assert.equal(e.preview(2).beat,2);
  if(reason==='cancel')e.cancel();else if(reason==='clear')e.clear();
  else e.sync(reason==='notes'?data.map(n=>({...n,beat:n.beat+.5})):data,{...context,...(reason==='grid'?{quantize:[.25,1]}:{}),...(reason==='disabled'?{enabled:false}:{})},true);
  assert.equal(e.finish(),null);report.cases++;
 }finally{e.dispose();}clean();
}
// Identical observations on animation frames need no new WASM command. Context changes
// without a new note array must still reach the editor and invalidate stale drags.
{
 let syncs=0;
 const wrapped={...core,note_timeline_notes_command(id,op){
   if(op===1)syncs++;
   return core.note_timeline_notes_command(id,op);
 }};
 const e=createRustTimelineNotesBackend(wrapped).create();
 const part={layer:0,key:7,track:0,start:0,end:4,moveLimits:[0,8]};
 const c={...context,parts:[part]};
 try{
   e.sync(data,c);e.sync(data,c);
   let before=syncs;
   for(let i=0;i<120;i++)e.sync(data,{...c,parts:[{...part}]});
   assert.equal(syncs,before,'unchanged animation frames reuse the editor snapshot');
   part.moveLimits[1]=10;e.sync(data,c);assert.equal(syncs,++before,'nested part changes');
   e.sync(data,{...c,meter:3});assert.equal(syncs,++before,'meter changes');
   e.sync(data,c,true);assert.equal(syncs,++before,'forced synchronization');
   e.sync(data.slice(),c);assert.equal(syncs,++before,'new committed array');
   assert(e.press(1,0,0,100,10,false,false));e.motion(20,-10,true);
   e.sync(data,c);e.sync(data,c);assert(e.state.dragging);
   e.sync(data,{...c,enabled:'select'});assert(!e.state.dragging,'edit gate changes cancel a drag');
   e.sync(data,c);e.sync(data,c);before=syncs;
   e.select([2]);e.sync(data,c);assert.equal(syncs,before+1,'a command breaks the observation sequence');
   assert.deepEqual(e.state.ids,[2]);
   report.cases++;
 }finally{e.dispose();}clean();
}
// Invalid startup/packets, memory growth and reentrant projection failures.
assert.throws(()=>readRustTimelineNotesCore({}),/memory/);
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_version:()=>1}),/ABI/);
const error=Error('projection callback');
for(const boundary of ['note_timeline_notes_input','note_timeline_notes_command','note_timeline_notes_output_len','note_timeline_notes_output']){
 let armed=false;const wrapped={...core,[boundary](...args){const result=core[boundary](...args);if(armed){armed=false;core.memory.grow(1);}return result;}};
 const e=createRustTimelineNotesBackend(wrapped).create();try{armed=true;e.sync(data,context);assert.equal(e.state.revision,1);report.lifetimeCases++;}finally{e.dispose();}clean();
}
for(const operation of ['throw-note','dispose-note','throw-ids','dispose-ids']){
 const e=backend.create();e.sync(data,context);e.select([2,1]);
 try{
  if(operation.includes('note')){
   const n={...data[0],get beat(){if(operation.startsWith('dispose'))e.dispose();throw error;}};
   assert.throws(()=>e.sync([n],context,true),caught=>caught===error);
  }else{
   const ids={*[Symbol.iterator](){yield 1;if(operation.startsWith('dispose'))e.dispose();throw error;}};
   assert.throws(()=>e.select(ids),caught=>caught===error);
  }
  if(operation.startsWith('throw'))assert.deepEqual(e.state.ids,[2,1]);report.lifetimeCases++;
 }finally{e.dispose();}clean();
}
for(const [method,bad]of [['note_timeline_notes_output',()=>0],['note_timeline_notes_output_len',()=>4],['note_timeline_notes_input',()=>0],['note_timeline_notes_command',()=>0]]){
 const b=createRustTimelineNotesBackend({...core,[method]:bad});
 if(method.includes('output'))assert.throws(()=>b.create());else {const e=b.create();assert.throws(()=>e.sync(data,context));e.dispose();}
 clean();report.lifetimeCases++;
}
for(let i=0;i<20;i++){const e=backend.create();e.sync(data,context);e.dispose();e.dispose();assert.throws(()=>e.clear(),/disposed/);assert.throws(()=>e.sync(data,context),/disposed/);report.lifetimeCases++;clean();}
const fresh=await import('../src/ui/rust-timeline-notes.js?uninitialized');assert.throws(()=>fresh.createTimelineNotes(),/require/);assert.throws(()=>fresh.timelineNotesBackend(),/require/);
installRustTimelineNotes(backend);assert.equal(timelineNotesBackend(),'rust');const e=createTimelineNotes();e.dispose();clean();
report.passed=true;console.log(JSON.stringify({...report,owners:core.note_timeline_notes_live()}));
