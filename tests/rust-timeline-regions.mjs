// Actual WASM region gestures against the arrangement pass's rules (docs/recording/ARRANGE-PLAN.md D2-D4) and both
// Loopers: one zoom grid, the landing position snapped (or a neighbour's edge near it), ⌥ free, repeat a live loop.
// Canonical region bounds stay with the Looper, including take-group membership.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {Edit} from './reference/timeline-edit.mjs';
import {create as originalLooper} from './reference/note-looper.mjs';
import {createRustTimelineNotesBackend,readRustTimelineNotesCore} from '../src/ui/rust-timeline-notes.js';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
const {instance}=await WebAssembly.instantiate(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url))),core=instance.exports;
installRustLoopFormat(createRustLoopFormatBackend(core));
const backend=createRustTimelineNotesBackend(core),create=createRustLooperBackend(core),report={accepted:false,cases:0,frames:0,lifetimeCases:0};
const host=()=>({clock:()=>0,tempo:()=>120,meter:()=>4,setTimer:()=>1,clearTimer(){},noteOn(){},noteOff(){},cancel(){},onState(){}});
const context=l=>({length:l.length,loop:l.loop,quantize:[l.quantized(0),l.quantized(1)],enabled:true,meter:4,parts:l.regions()});
// The rules, as written in the plan: a sixteenth, eighth, beat or bar grid, the finest 12 px apart; a part's start (or
// end) pulled onto a neighbour's edge within 8 px, else its start onto the grid.
const grid=ppb=>[.25,.5,1].find(g=>g*ppb>=12)??4;
const near=(beat,edges,magnet)=>edges.filter(e=>Math.abs(e-beat)<=magnet).sort((a,b)=>Math.abs(a-beat)-Math.abs(b-beat))[0];
const snap=(beat,g,edges,magnet,free)=>free?beat:near(beat,edges,magnet)??Math.round(beat/g)*g;
const land=(start,width,g,edges,magnet,free)=>{if(free)return start;const a=near(start,edges,magnet),b=near(start+width,edges,magnet);
 if(a!=null&&(b==null||Math.abs(a-start)<=Math.abs(b-start-width)))return a;if(b!=null)return b-width;return Math.round(start/g)*g;};
// A loop's end a sliver (under a sixteenth) past a barline, where no repeat starts a note, ends on the barline
// (loop_format::settle_loop_end): onsets are the repeated notes' starts from the part's start.
const settle=(end,start,stop,bar,onsets)=>{const line=Math.floor(end/bar)*bar,over=end-line,width=stop-start;
 if(!(over>1e-9&&over<.25-1e-9)||!(line>stop+1e-9)||line>4096||Math.ceil((line-stop)/width-1e-9)>256)return end;
 return onsets.some(o=>{const first=stop+o,k=Math.max(0,Math.ceil((line-1e-9-first)/width));return first+k*width<end-1e-9;})?end:line;};
// Every other part's start and last end on the track, and the song's start.
const edgesOn=(l,track,layer)=>[0,...l.regions().filter(r=>r.track===track&&r.layer!==layer&&!r.live).flatMap(r=>[r.start,r.loopEnd??r.end])];
const clean=()=>{assert.equal(core.note_timeline_notes_live(),0);assert.equal(core.note_looper_live_loopers(),0);assert.equal(core.note_looper_live_operations(),0);assert.equal(core.note_looper_live_buffers(),0);};
let seed=0x6e7103;const random=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/2**32);
for(const repeat of [false,true])for(const free of [false,true])for(const step of [1,4])for(const grouped of [false,true])for(let c=0;c<18;c++){
 const l=create(host()),ref=originalLooper(host()),e=backend.create();try{
  const source={version:2,length:16,quantize:[c%2?.5:0,c%3?0:1],layers:[{track:0,notes:[{id:1,beat:4.13,midi:60,duration:.5,velocity:.7},{id:2,beat:5.37,midi:64,duration:.75,velocity:.8}],...(grouped?{group:9,take:1,active:true}:{})},{track:grouped?0:1,notes:[{id:3,beat:4.41,midi:67,duration:.7,velocity:.6}],...(grouped?{group:9,take:2,active:false}:{})}]};
  l.load(source);ref.load(source);const before=l.snapshot(),data=l.notes(false),region=l.regions().find(r=>r.layer===0),ppb=step===1?72.5:24;
  e.sync(data,context(l));assert(e.selectRegion(0));assert.equal(e.regions.selection,0);assert.deepEqual(e.state.ids,[]);
  assert(e.pressRegion(0,100,100,ppb,repeat?'loop':'move'));const g=grid(ppb),magnet=8/ppb,width=region.end-region.start;
  assert.equal(e.regions.preview.grid,g);
  const dx=repeat?(1+Math.floor(random()*3))*4*ppb:(random()-.25)*350,dy=(random()-.5)*80;
  let moved=false,lastTrack=0,delta=0,times=0;
  for(const [x,y,t]of [[1,1,null],[dx,dy,c%2],[dx+3,dy,null]]){
   e.regionMotion(100+x,100+y,t,free);moved ||=Math.hypot(x,y)>=3;
   if(moved){
    if(repeat){const end=settle(snap(region.end+x/ppb,g,edgesOn(l,0,0),magnet,free),region.start,region.end,region.bar,before.layers[0].notes.map(n=>n.beat).filter(b=>b>=region.start-1e-9&&b<region.end-1e-9).map(b=>b-region.start));times=Math.min(256,Math.max(0,(end-region.end)/width));if(times<1e-9)times=0;}
    else{if(t!=null)lastTrack=t;delta=Math.max(-region.start,land(region.start+x/ppb,width,g,edgesOn(l,lastTrack,0),magnet,free)-region.start);}
   }
   const p=e.regions.preview;assert.equal(p.moved,moved);assert(Math.abs(p.delta-delta)<1e-12,`${p.delta} ${delta}`);delta=p.delta;assert(Math.abs(p.times-times)<1e-12);times=p.times;assert.equal(p.toTrack,repeat?0:lastTrack);
   assert.deepEqual(l.snapshot(),before,'Preview never mutates notes or history');
   const revision=e.state.revision;e.sync(data.map(n=>({...n})),context(l),true);assert.equal(e.state.revision,revision);assert(e.regions.dragging);report.frames++;
  }
  const projectedLength=e.regions.preview.length,plan=e.finishRegion(),changed=moved&&(repeat?times>0:Math.abs(delta)>1e-9||lastTrack!==0);
  assert.equal(!!plan,changed);
  if(plan){
   assert(e.regions.pending);assert.equal(e.regions.dragging,false);
   const members=grouped?[0,1]:[0];
   if(repeat){
    // A live loop: the part repeats to its loop end; no note is copied.
    assert.deepEqual(plan.action,{kind:'regionLoop',layer:0,times});assert(l.regionLoop(0,times));
    const after=l.snapshot();for(const i of members)assert.equal(after.layers[i].loopEnd,region.end+width*times);
    assert.deepEqual(after.layers.map(l=>l.notes),before.layers.map(l=>l.notes));
    assert.equal(after.length,Math.max(before.length,Math.min(4096,Math.ceil((region.end+width*times-1e-6)/4)*4)));assert.equal(l.length,projectedLength);
   }else{
    assert.deepEqual(plan.action,{kind:'regionMove',layer:0,delta,track:lastTrack!==0?lastTrack:null});assert.equal(l.regionMove(0,{dBeat:delta,...(lastTrack!==0?{track:lastTrack}:{})}),ref.regionMove(0,{dBeat:delta,...(lastTrack!==0?{track:lastTrack}:{})}));
    // The frozen Looper still checks every note, ID, raw timing and track. Stored spans (filled in on load, D5) and
    // their song reach intentionally replace bar rounding.
    const span=[region.start+delta,region.end+delta];
    const expected=ref.snapshot();
    for(const i of members)expected.layers[i].span=[...span];if(!grouped)expected.layers[1].span=[4,8];
    expected.length=Math.max(expected.length,Math.min(4096,Math.ceil((span[1]-1e-6)/4)*4));
    assert.deepEqual(l.snapshot(),expected);assert.equal(l.length,projectedLength);
    const expectedRegions=ref.regions().map(r=>members.includes(r.layer)?{...r,start:span[0],end:span[1]}:r);
    assert.deepEqual(l.regions().map(({moveLimits,reach,bar,repeatLimit,key,loopEnd,...region})=>region),expectedRegions);
   }
   e.sync(l.notes(false),context(l),true);e.settle();assert.equal(e.regions.preview,null);
   const after=l.snapshot();l.undo();assert.deepEqual(l.snapshot(),before);l.redo();assert.deepEqual(l.snapshot(),after);
  }
  report.cases++;
 }finally{e.dispose();l.dispose();ref.stop();}clean();
}
// The old drag preview had no bound; the domain Looper has always applied 256.
const part={layer:0,key:1,track:0,start:0,end:4};
{
 const e=backend.create();try{const data=[{id:1,layer:0,track:0,beat:0,midi:60,duration:1,velocity:.7}];e.sync(data,{length:4,loop:true,quantize:[0,0],enabled:true,parts:[part]});e.pressRegion(0,0,0,50,'loop');e.regionMotion(1e308,0,null,false);assert.equal(e.regions.preview.times,256);assert(Edit.loopTimes(4,1e308/50)>256);e.cancel();assert.equal(e.finishRegion(),null);report.cases++;}finally{e.dispose();}clean();
}
// Region focus supplies the same command target as the website's selection:
// a note clipboard survives region selection and overrides the armed track.
{
 const e=backend.create();try{
  const data=[{id:1,layer:0,track:0,beat:0,midi:60,duration:.5,velocity:.7},{id:2,layer:1,track:1,beat:1,midi:64,duration:.5,velocity:.8}];
  e.sync(data,{length:8,loop:true,quantize:[0,0],enabled:true,parts:[part,{layer:1,key:2,track:1,start:0,end:4}]});e.select([2]);
  e.planCommand('copy',{play:0,meter:4,track:null,armed:1});e.selectRegion(0);
  assert.equal(e.commands.clipboard,1);assert.equal(e.planCommand('paste',{play:.5,meter:4,track:null,armed:1}).action.track,0);
  e.planCommand('selectAll',{play:0,meter:4,track:null,armed:1});assert.deepEqual(e.state.ids,[1]);assert.equal(e.regions.selection,null);report.cases++;
 }finally{e.dispose();}clean();
}
for(const reason of ['cancel','clear','notes','grid','disable']){
 const e=backend.create();try{const data=[{id:1,layer:0,track:0,beat:0,midi:60,duration:1,velocity:.7}],ctx={length:4,loop:true,quantize:[0,0],enabled:true,parts:[part]};e.sync(data,ctx);e.pressRegion(0,0,0,50,'move');e.regionMotion(50,0,1,false);
  if(reason==='cancel')assert.equal(e.cancel(),true);else if(reason==='clear')e.clear();else e.sync(reason==='notes'?data.map(n=>({...n,beat:1})):data,{...ctx,...(reason==='grid'?{quantize:[.5,0]}:{}),...(reason==='disable'?{enabled:false}:{})},true);
  assert.equal(e.finishRegion(),null);assert.equal(e.regions.preview,null);report.cases++;
 }finally{e.dispose();}clean();
}
// A canonical part change (its bar, here) can occur with the exact same note array, document and note revision; or
// the part can go. The editor sees it in the parts it is given: the gesture is dropped; the selection stays with a
// part that is still there.
for(const repeat of [false,true])for(const changed of ['bar','missing']){
 let meter=4;const l=create({...host(),meter:()=>meter}),e=backend.create();try{
  l.load({version:2,length:12,layers:[{track:0,notes:[{id:1,beat:.13,midi:60,duration:.5,velocity:.7},{id:2,beat:1.37,midi:64,duration:.75,velocity:.8}]}]});
  const before=l.snapshot(),data=l.notes(false);e.sync(data,context(l));const revision=e.state.revision;
  assert(e.pressRegion(0,0,0,24,repeat?'loop':'move'));e.regionMotion(150,0,null,false);
  e.sync(data,context(l));assert(e.regions.dragging);
  if(changed==='bar')meter=3;
  e.sync(data,{...context(l),parts:changed==='missing'?[]:l.regions()});assert.equal(e.state.revision,revision);
  assert.equal(e.regions.dragging,false);assert.equal(e.regions.preview,null);assert.equal(e.regions.selection,changed==='bar'?0:null);
  assert.equal(e.finishRegion(),null);assert.deepEqual(l.snapshot(),before);assert.equal(l.notes(false),data);report.cases++;
 }finally{e.dispose();l.dispose();}clean();
}
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_regions_version:()=>0}),/ABI/);
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_regions_version:()=>1}),/ABI/);
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_regions_version:()=>2}),/ABI/);
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_regions_version:()=>3}),/ABI/);
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_regions_version:()=>4}),/ABI/);
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_regions_version:()=>5}),/ABI/);
for(const boundary of ['region_output','region_output_len']){
 let grow=false;const key='note_timeline_notes_'+boundary,wrapped={...core,[key](...args){const r=core[key](...args);if(grow){grow=false;core.memory.grow(1);}return r;}};
 const e=createRustTimelineNotesBackend(wrapped).create();try{grow=true;e.sync([],{length:0,loop:true,quantize:[0,0],enabled:true});assert.equal(e.regions.selection,null);report.lifetimeCases++;}finally{e.dispose();}clean();
}
{
 let bad=false;const e=createRustTimelineNotesBackend({...core,note_timeline_notes_region_output_len(id){return bad?2:core.note_timeline_notes_region_output_len(id);}}).create();try{
  e.sync([{id:1,layer:0,track:0,beat:0,midi:60,duration:1,velocity:.7}],{length:4,loop:true,quantize:[0,0],enabled:true});e.selectRegion(0);const before=[e.state,e.commands,e.regions];bad=true;assert.throws(()=>e.clear(),/size/);[e.state,e.commands,e.regions].forEach((value,i)=>assert.equal(value,before[i]));report.lifetimeCases++;
 }finally{e.dispose();}clean();
}
report.accepted=true;console.log(JSON.stringify({...report,owners:core.note_timeline_notes_live()}));
