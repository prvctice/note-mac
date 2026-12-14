// Shared ruler transactions against the real Looper, not a second host algorithm.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustTimelineNotesBackend,readRustTimelineNotesCore} from '../src/ui/rust-timeline-notes.js';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
// The page-side loader (src/record/rust-loop-format.ts stored(), the old website's and the fake desktop host's path) does not
// carry endSet (a hand-set song end); the shipped apps reopen songs in Rust, which keeps it (rust/src/looper/music_end_tests.rs).
const reopened=s=>{if(!s)return s;const {endSet,...rest}=s;return rest;};
const core=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)))).exports;
installRustLoopFormat(createRustLoopFormatBackend(core));const backend=createRustTimelineNotesBackend(core);
const report={accepted:false,commits:0,cancellations:0,lifetimes:0};
for(const meter of [3,4,7])for(const looping of [false,true])for(const kind of ['body','start','end','new','length']){
 const e=backend.create(),l=createRustLooperBackend(core)({clock:()=>0,tempo:()=>120,meter:()=>meter,setTimer:()=>1,clearTimer(){},noteOn(){},noteOff(){},cancel(){},onState(){}});
 try{
  l.load({version:2,length:meter*4,cycle:[meter,meter*2],layers:[{track:0,notes:[{id:1,beat:meter,midi:60,duration:.5,velocity:.7}]}]});l.setLoop(looping);
  const input=()=>({meter,cycle:l.cycle,enabled:true});
  const sync=()=>e.sync(l.notes(false),{length:l.length,loop:looping,quantize:[0,0],enabled:true});sync();e.select([1]);
  const before=l.snapshot(),context=input();assert(e.pressRange(kind,100,meter*1.25,36,context));
  e.rangeMotion(160,kind==='start'?0:kind==='body'?meter*2.25:meter*3);const p=e.ranges.preview;
  const want=kind==='body'?[meter*2,meter*3]:kind==='start'?[0,meter*2]:kind==='end'||kind==='new'?[meter,meter*3]:[0,meter*3];
  if(kind==='length')assert.equal(p.length,meter*3);else assert.deepEqual([p.start,p.end],want);
  assert.deepEqual(l.snapshot(),before);assert.equal(e.canCommand('copy'),false);
  const plan=e.finishRange();assert(plan?.action);assert(e.ranges.pending);assert.deepEqual(e.state.ids,[1]);
  if(plan.action.kind==='length')l.setLength(plan.action.length);else l.setCycle(plan.action.start,plan.action.end);
  sync();e.observeRange(input());e.settle();assert.equal(e.ranges.preview,null);
  if(kind==='length')assert.equal(l.length,meter*3);else assert.deepEqual([l.cycle.start,l.cycle.end],want);
  const saved=l.snapshot();l.clear();l.load(saved);assert.deepEqual(reopened(l.snapshot()),reopened(saved));report.commits++;
 }finally{e.dispose();l.dispose();}
 for(const k of ['note_timeline_notes_live','note_looper_live_loopers','note_looper_live_operations','note_looper_live_buffers','note_loop_format_live_buffers'])assert.equal(core[k](),0,k);
}
for(const reason of ['revision','cycle','meter','enabled','loop','length','cancel','clear']){
 const e=backend.create();try{
  const note={id:1,beat:4,midi:60,duration:.5,velocity:.7,track:0,layer:0},ctx={length:16,loop:true,quantize:[0,0],enabled:true};
  e.sync([note],ctx);e.select([1]);e.planCommand('copy',{play:0,meter:4,track:null,armed:0});
  const input={meter:4,cycle:{start:4,end:8},enabled:true};assert(e.pressRange('body',100,5,36,input));e.rangeMotion(160,9);
  e.observeRange(input);assert(e.ranges.dragging);
  if(reason==='cancel')e.cancel();else if(reason==='clear')e.clear();else if(reason==='revision')e.sync([{...note,beat:5}],ctx);else if(reason==='loop'||reason==='length')e.sync([note],{...ctx,...(reason==='loop'?{loop:false}:{length:20})});else e.observeRange({...input,...(reason==='cycle'?{cycle:{start:0,end:8}}:reason==='meter'?{meter:3}:{enabled:false})});
  assert.equal(e.finishRange(),null);assert.equal(e.ranges.dragging,false);assert.equal(e.commands.clipboardKind,'notes');report.cancellations++;
 }finally{e.dispose();}assert.equal(core.note_timeline_notes_live(),0);
}
for(const key of ['range_output','range_output_len']){
 let grow=false;const name='note_timeline_notes_'+key,wrapped={...core,[name](...args){const r=core[name](...args);if(grow){grow=false;core.memory.grow(1);}return r;}};
 const e=createRustTimelineNotesBackend(wrapped).create();try{e.sync([],{length:16,loop:true,quantize:[0,0],enabled:true});grow=true;assert(e.pressRange('end',100,8,36,{meter:4,cycle:{start:4,end:8},enabled:true}));e.rangeMotion(200,12);assert.equal(e.ranges.preview.end,12);report.lifetimes++;}finally{e.dispose();}assert.equal(core.note_timeline_notes_live(),0);
}
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_commands_version:()=>2}),/ABI/);
assert.throws(()=>readRustTimelineNotesCore({...core,note_timeline_notes_ranges_version:()=>0}),/ABI/);
report.accepted=true;console.log(JSON.stringify({...report,owners:core.note_timeline_notes_live()}));
