// Tracks planning and command effects against the frozen pre-migration model.
// Complete operations use the real shared Looper as an independent undo oracle.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import * as reference from './reference/timeline-edit.mjs';
import {createRustTimelineEditBackend} from '../src/ui/rust-timeline-edit.js';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
const module = new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm', import.meta.url)));
assert.deepEqual(WebAssembly.Module.imports(module), []);
const {exports} = new WebAssembly.Instance(module), backend = createRustTimelineEditBackend(exports), actual = backend.edit;
let comparisons = 0;
function exact(actual, expected, label) { assert.deepEqual(actual, expected, label); comparisons++; }
function clean() { assert.equal(exports.note_timeline_edit_live(), 0, 'all temporary operations released'); }
const notes = () => [{id: 1, beat: .5, midi: 2, duration: .25, velocity: .8, track: 0},
  {id: 2, beat: 7, midi: 125, duration: 1, velocity: .3, track: 1}];

for (const t of [-Infinity, -1, -0, 0, 1, 1.5, 2, 3, NaN, Infinity, '1', undefined, null]) exact(backend.lane(t), reference.lane(t), 'lane');
for (const v of [-Infinity, -0, 0, .5, 5, Infinity, NaN]) for (const [lo,hi] of [[0,1],[-2,2],[3,1],[NaN,1]]) exact(backend.clamp(v,lo,hi),reference.clamp(v,lo,hi),'clamp');
const edge = [-Infinity, -9, -1, -.5, -0, 0, 1e-10, .49999999999999994, .5, 1, 3.6, 9, Infinity, NaN];
for (const v of edge) {
  for (const grid of [0, 1/32, .25, 1, 4, NaN]) for (const free of [false,true]) {
    exact(actual.dragMove({beat:.75},v,-v,grid,free),reference.Edit.dragMove({beat:.75},v,-v,grid,free),'drag move');
    exact(actual.dragResize({beat:.75,duration:.5},v,grid,free),reference.Edit.dragResize({beat:.75,duration:.5},v,grid,free),'resize preview');
    exact(actual.dragRegion(4,v,grid,free),reference.Edit.dragRegion(4,v,grid,free),'region preview');
  }
  exact(actual.clampMove(notes(),v,-v,8),reference.Edit.clampMove(notes(),v,-v,8),'group clamp');
  exact(actual.loopTimes(8,v),reference.Edit.loopTimes(8,v),'repeat count');
  exact(actual.cycleBars(v,3,4),reference.Edit.cycleBars(v,3,4),'bar range');
}
exact(actual.clip([]),reference.Edit.clip([]),'empty clip');
exact(actual.clip(notes()),reference.Edit.clip(notes()),'clip order and offsets');
let seed=0x1378921;const rand=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/2**32;};
for(let i=0;i<650;i++){
  const ns=Array.from({length:Math.floor(rand()*9)},(_,id)=>({id,beat:rand()*24,midi:Math.floor(rand()*128),duration:rand()*4,velocity:rand(),track:id%2}));
  const d=rand()*60-30,p=rand()*50-25,L=rand()<.2?0:32;
  exact(actual.clampMove(ns,d,p,L),reference.Edit.clampMove(ns,d,p,L),'generated group');
  exact(actual.clip(ns),reference.Edit.clip(ns),'generated clip');
  const a=rand()*40-8,b=rand()*40-8,bar=[3,4,5,7][i%4];
  exact(actual.cycleBars(a,b,bar),reference.Edit.cycleBars(a,b,bar),'generated cycle');
}
clean();

function rig(edit, options={}) {
  const r={edit, log:[], notes:notes(), ids:[1,2,2], clip:notes(), length:8, q:0, count:2, hooks:new Map(), nextId:20};
  const call=(name,...args)=>{r.log.push([name,...structuredClone(args)]);return r.hooks.get(name)?.(...args);};r.call=call;
  const l={};r.looper=l;
  Object.defineProperty(l,'length',{get(){call('length');return r.length;}});
  const methods={
    quantized(t){call('quantized',t);return r.q;},
    editNotes(changes){call('editNotes',changes);return changes.length;},
    deleteNotes(ids){assert.equal(ids,r.ids);call('deleteNotes',ids);return ids.length;},
    deleteNote(id){call('deleteNote',id);return id!==2;},
    batch(fn){call('batch.begin');try{return fn();}finally{call('batch.end');}},
    addNote(t,n){call('addNote',t,n);return options.nullIds && r.nextId++%2 ? null : r.nextId++;},
    trackInfo(){call('trackInfo');return [{notes:r.count},{notes:0}];},
    clearTrack(t){call('clearTrack',t);},
    regionMove(...a){call('regionMove',...a);return true;},regionDelete(...a){call('regionDelete',...a);return true;},
    regionDuplicate(...a){call('regionDuplicate',...a);return 4;},regionSplit(...a){call('regionSplit',...a);return false;},regionLoop(...a){call('regionLoop',...a);return true;},
  };
  for(const [name,fn] of Object.entries(methods)) Object.defineProperty(l,name,{configurable:true,get(){call('get.'+name);return name==='deleteNotes'&&options.legacy?undefined:fn;}});
  return r;
}
function pair(label, action, decorate, options) {
  const e=rig(reference.Edit,options),a=rig(createRustTimelineEditBackend(exports).edit,options);
  decorate?.(e);decorate?.(a);
  const eIds=e.ids,aIds=a.ids,eIterator=e.ids[Symbol.iterator],aIterator=a.ids[Symbol.iterator];
  let eo,ao,ee,ae,et=false,at=false;try{eo=action(e);}catch(error){ee=error;et=true;}try{ao=action(a);}catch(error){ae=error;at=true;}
  exact(ao,eo,label+' result');exact(at,et,label+' exception');exact(ae?.message,ee?.message,label+' error');exact(a.log,e.log,label+' host trace');
  exact(a.notes,e.notes,label+' live notes');
  // Each rig owns its custom iterator function. Compare indexed ID contents,
  // and check array/iterator identity within each rig instead of across rigs.
  exact(Array.prototype.slice.call(a.ids),Array.prototype.slice.call(e.ids),label+' live IDs');
  assert.equal(e.ids,eIds);assert.equal(a.ids,aIds);
  assert.equal(e.ids[Symbol.iterator],eIterator);assert.equal(a.ids[Symbol.iterator],aIterator);clean();
}
for(const q of [undefined,-1,0,.25,2,Infinity,NaN])pair('grid '+q,r=>{r.q=q;return r.edit.grid(r.looper,1);});
for(const action of [r=>r.edit.move(r.looper,r.notes,1,3),r=>r.edit.move(r.looper,[],1,3),r=>r.edit.move(r.looper,r.notes,0,0),
  r=>r.edit.resize(r.looper,r.notes[0],2),r=>r.edit.resize(r.looper,r.notes[0],.25),r=>r.edit.remove(r.looper,r.ids),
  r=>r.edit.add(r.looper,1,99,70,.25),r=>r.edit.add(r.looper,1,2,null,.25),r=>r.edit.place(r.looper,1,r.clip,3),
  r=>r.edit.clearTrack(r.looper,0),r=>r.edit.clearTrack(r.looper,1),r=>r.edit.regionMove(r.looper,2,-1,null),
  r=>r.edit.regionMove(r.looper,2,-1,1),r=>r.edit.regionDelete(r.looper,1),r=>r.edit.regionDuplicate(r.looper,1),
  r=>r.edit.regionSplit(r.looper,1,3),r=>r.edit.regionLoop(r.looper,1,0),r=>r.edit.regionLoop(r.looper,1,3)])pair('command',action);
for(const key of ['ArrowLeft','ArrowRight','ArrowUp','ArrowDown','Enter'])for(const big of [false,true])pair('nudge',r=>r.edit.nudge(r.looper,r.notes,key,big));
pair('legacy batch',r=>r.edit.remove(r.looper,r.ids),undefined,{legacy:true});
pair('live legacy iteration',r=>r.edit.remove(r.looper,r.ids),r=>{r.hooks.set('deleteNote',id=>{if(id===1)r.ids.push(4);});},{legacy:true});
pair('place null IDs',r=>r.edit.place(r.looper,0,r.clip,4),undefined,{nullIds:true});
pair('place observes callback mutation',r=>r.edit.place(r.looper,0,r.clip,4),r=>{r.hooks.set('addNote',()=>{r.clip[1].midi=91;});});
pair('move method is captured before map',r=>r.edit.move(r.looper,r.notes,1,0),r=>{
  const original=r.notes.map;Object.defineProperty(r.notes,'map',{get(){r.call('notes.map');Object.defineProperty(r.looper,'editNotes',{value(){throw Error('replacement must not run');}});return original;}});
});
pair('place method captured before note fields',r=>r.edit.place(r.looper,0,r.clip,4),r=>{
  let done=false;Object.defineProperty(r.clip[0],'beat',{get(){r.call('note.beat');if(!done){done=true;Object.defineProperty(r.looper,'addNote',{get(){r.call('get.replacedAdd');return (t,n)=>{r.call('replacedAdd',t,n);return 90;};}});}return .5;},enumerable:true});
});
pair('reentrant move on property lookup',r=>r.edit.move(r.looper,r.notes,1,0),r=>{let done=false;r.hooks.set('get.editNotes',()=>{if(!done){done=true;r.edit.resize(r.looper,r.notes[0],.75);}});});
for(const action of [r=>r.edit.move(r.looper,r.notes,1,0),r=>r.edit.clip(r.notes)])pair('custom map sees exact projected values',action,r=>{
  Object.defineProperty(r.notes,'map',{value:function(fn){const mapped=Array.prototype.map.call(this,fn);r.call('map.outputs',mapped);mapped.hostMarker='kept';return mapped;}});
});
pair('sparse place and captured filter receiver',r=>r.edit.place(r.looper,0,r.clip,4),r=>{
  delete r.clip[0];Object.defineProperty(r.clip,'map',{value:function(fn){const mapped=Array.prototype.map.call(this,fn);mapped.filter=function(predicate){assert.equal(this,mapped);r.call('filter.receiver');return Array.prototype.filter.call(this,predicate);};return mapped;}});
});
pair('each beat read remains live',r=>r.edit.dragMove(r.notes[0],.6,2,.25,false),r=>{let n=0;Object.defineProperty(r.notes[0],'beat',{get(){r.call('beat');return ++n;},enumerable:true});});
for(const failure of ['length','get.editNotes','editNotes','batch.begin','addNote','batch.end','get.quantized','quantized','trackInfo','clearTrack']) {
  const action=failure.includes('quantized')?r=>r.edit.grid(r.looper,0):failure.includes('track')||failure==='clearTrack'?r=>r.edit.clearTrack(r.looper,0):failure.includes('batch')||failure==='addNote'?r=>r.edit.place(r.looper,0,r.clip,4):r=>r.edit.move(r.looper,r.notes,1,0);
  pair('throw '+failure,action,r=>{r.hooks.set(failure,()=>{throw Error(failure);});});
}
pair('iterator closes after body throws',r=>r.edit.remove(r.looper,r.ids),r=>{
  r.ids[Symbol.iterator]=function*(){try{yield 1;yield 2;}finally{r.call('iterator.closed');}};
  r.hooks.set('deleteNote',()=>{throw Error('delete body');});
},{legacy:true});
pair('undefined host error is preserved',r=>r.edit.move(r.looper,r.notes,1,0),r=>{r.hooks.set('editNotes',()=>{throw undefined;});});

// Both policy implementations drive separate actual Rust loopers, including
// clamped drags, batches, sparse placement, undo and redo after every edit.
const makeLooper=createRustLooperBackend(exports);
function musicRig(edit){const l=makeLooper({clock:()=>0,tempo:()=>120,noteOn(){},noteOff(){},onState(){},setTimer:()=>1,clearTimer(){}});
  for(const [t,beat,midi,duration] of [[0,0,60,2],[0,0,64,2],[0,0,67,2],[1,.25,72,.25],[1,.5,74,.25]])l.addNote(t,{beat,midi,duration,velocity:.8});l.setLength(8);return {edit,l};}
const e=musicRig(reference.Edit),a=musicRig(actual);
try {
  const compare=label=>{exact(a.l.snapshot(),e.l.snapshot(),label);exact([a.l.canUndo,a.l.canRedo],[e.l.canUndo,e.l.canRedo],label+' history');};
  for(let i=0;i<20;i++){
    const delta=[-20,-.5,.375,1.5,20][i%5],rows=i%7-3,free=!!(i%2);
    const gesture=r=>{const selected=r.l.notes().filter(n=>n.track===1),preview=r.edit.dragMove(selected[0],delta,rows,.25,free);
      const constrained=r.edit.clampMove(selected,preview.dBeat,preview.dPitch,r.l.length);
      return {preview,constrained,changed:r.edit.move(r.l,selected,constrained.dBeat,constrained.dPitch)};};
    const before=a.l.snapshot(),ao=gesture(a),eo=gesture(e);exact(ao,eo,'preview and commit agreement');compare('gesture commit');
    if(ao.changed){a.l.undo();e.l.undo();compare('gesture undo');exact(a.l.snapshot(),before,'gesture has one undo step');}
  }
  const actions=[r=>r.edit.move(r.l,r.l.notes().filter(n=>n.track===0),1,2),
    r=>r.edit.nudge(r.l,r.l.notes().filter(n=>n.track===1),'ArrowUp',true),
    r=>r.edit.resize(r.l,r.l.notes()[0],1),
    r=>r.edit.place(r.l,1,r.edit.clip(r.l.notes().filter(n=>n.track===0)).notes,4),
    r=>r.edit.remove(r.l,r.l.notes().filter(n=>n.track===1).map(n=>n.id)),r=>r.edit.clearTrack(r.l,0),
    r=>r.edit.add(r.l,0,99,70,.5)];
  for(const action of actions){exact(action(a),action(e),'actual looper result');compare('actual looper');a.l.undo();e.l.undo();compare('one undo');a.l.redo();e.l.redo();compare('redo');}
} finally {a.l.dispose();e.l.dispose();}
clean();

const startup=await import('../src/ui/timeline-edit.js?timeline-edit-startup');
assert.throws(()=>startup.Edit.loopTimes(4,8),/has not been initialized/);
const installed=createRustTimelineEditBackend(exports);startup.installRustTimelineEdit(installed);startup.installRustTimelineEdit(installed);
assert.equal(startup.Edit.loopTimes(4,8),2);assert.equal(startup.timelineEditBackend(),'rust');
assert.throws(()=>startup.installRustTimelineEdit(installed),/already in use/);clean();
console.log('PASS Rust timeline editing: '+comparisons+' exact plans/host traces and real shared-Looper undo checkpoints.');
