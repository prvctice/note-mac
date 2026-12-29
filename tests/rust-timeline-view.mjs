// Unchanged original viewport statements versus actual Rust facade + promoted
// host navigation. Extraction supplies platform values, never replacement math.
import assert from 'node:assert/strict';
import * as noteRoll from '../src/ui/note-roll.js'; // the close-up's arithmetic the timeline imports
import {readFileSync} from 'node:fs';
import ts from 'typescript';
import {createRustTimelineNotesBackend,installRustTimelineNotes,createTimelineNotes} from '../src/ui/rust-timeline-notes.js';
import {createRustTimelineViewportBackend,readRustTimelineViewportCore,createTimelineViewport,installRustTimelineViewport,timelineViewportBackend} from '../src/ui/rust-timeline-view.js';
import {createNoteAudition} from '../src/ui/note-audition.js';
import {inPass,phaseOf} from '../src/record/transport-phase.js';
import {canvasScale,canvasSide} from '../src/ui/canvas-size.js';
import {LIMITS} from '../src/record/loop-format.js';
import {lanes as laneCount,setLanes} from '../src/ui/timeline-edit.js';
import {ENGINE_TRACKS,tracksShown,trackLabel} from '../src/core/tracks.js';
import {waveformColumns,takeEnd} from '../src/ui/audio-waveform.js';
import {desktopCapabilities} from '../src/desktop/capabilities.js';
import {createFrameCap} from '../src/core/frame-loop.js';
const original=readFileSync(new URL('./reference/timeline-view.mjs',import.meta.url),'utf8');
const actual=readFileSync(new URL('../src/ui/note-timeline.js',import.meta.url),'utf8');
const {instance}=await WebAssembly.instantiate(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url))),core=instance.exports;
const report={complete:false,checkpoints:0,numbers:0,frames:0,callbackCases:0,lifetimeCases:0,maximumError:0,limits:{absolute:2e-10,relative:1e-12},operations:{}};
const counted={...core,note_timeline_view_command(id,op){report.operations[op]=(report.operations[op]||0)+1;return core.note_timeline_view_command(id,op);}};
const backend=createRustTimelineViewportBackend(counted);
installRustTimelineNotes(createRustTimelineNotesBackend(core));
function between(s,a,b){const i=s.indexOf(a),j=s.indexOf(b,i+a.length);assert(i>=0&&j>i,'source extraction '+a);return s.slice(i,j);}
function declaration(s,name,kind='function'){
 const tree=ts.createSourceFile('host.js',s,ts.ScriptTarget.Latest,true,ts.ScriptKind.JS);let found;
 function walk(n){if(kind==='function'&&ts.isFunctionDeclaration(n)&&n.name?.text===name)found=n.getText(tree);
 if(kind==='variable'&&ts.isVariableDeclaration(n)&&n.name.getText(tree)===name)found='const '+n.getText(tree)+';';ts.forEachChild(n,walk);}walk(tree);assert(found,'declaration '+name);return found;
}
const sharedConstants=original.split('\n').filter(s=>s.includes('const BAR =')||s.includes('const FOLLOW =')).join('\n');
const clamp=readFileSync(new URL('./reference/timeline-edit.mjs',import.meta.url),'utf8').match(/export const clamp = ([^\n]+);/)[1];
let serial=0;
// The player's split (2b164c82, note-timeline.ts setSplit/told): kept apart from the viewport's, applied to it only
// with exactly two lanes (one lane, or three and four sharing evenly, keep the viewport's own), and the one the view
// reports, a divider preview included. The original applied and reported every split; its viewport math is unchanged,
// so the reference host keeps the player's split beside it by this rule (and starts its viewport's as splitFor does).
const playerSplit='let committed=clamp(Number.isFinite(+splitAt)?+splitAt:.5,SPLIT_MIN,SPLIT_MAX);split=LANES===2?committed:LANES>1?1/LANES:.5;function setPlayerSplit(v){const next=clamp(Number.isFinite(+v)?+v:.5,SPLIT_MIN,SPLIT_MAX);if(Math.abs(next-committed)<1e-9)return;committed=next;if(LANES===2)split=next;kick();told();}';
function host(reference,count=3,followAt=true,splitAt=.5){
 const s=reference?original:actual,trace=[],hooks={},data={state:'playing',length:32,beat:0,position:0,loop:true,notes:()=>[],pass:()=>[],trackInfo:()=>[],armed:0,regions:()=>[]};
 let api;
 const looper=new Proxy(data,{get(o,k){
 // The drawn playhead's two reads are the desktop host's (undefined here, so position is read as before).
 if(k!=='playhead'&&k!=='moving')trace.push('get:'+String(k));if(hooks.get)hooks.get(k,api);return o[k];}});
 const state=reference?between(s,'let zoom =','const widths ='): 'let drag=null,auto=null,reach=-Infinity,lanesY=0,lanesStep=0;const count=LANES,cancel=()=>{};'+between(s,'let userSplit =','let model =')+'const model=backend.create(LANES,followAt!==false,splitFor(LANES));';
 const axis=between(s,reference?'let bars = BAR;':'const xOf =','// Where the music is:');
 const nav=[...(reference?['zoomMin']:[]),'zoomTo','zoomFit','scrollBy','setFollow','setSplit'].map(n=>declaration(s,n)).join('\n')+'\n'+declaration(s,'zoomBy','variable');
 const advance=reference?between(s,'ppb = ppbOf(zoom);','const lb = laneBox()'):between(s,'let regionEnd = -Infinity;','const lb = ');
 const before=between(s,'const w = where(),',reference?'if (selKind ===':'if (told2 !== selKind()');
 const snap=reference?'[zoom,scroll,Number(follow),Number(paused),lastPlay===null?NaN:lastPlay,Number(pinned),Number(wasRunning),split,bars,ppb,W,H,lastEasing]':'model.snapshot().slice(0,13)';
 const text=`${sharedConstants}\nconst clamp=${clamp};let api;let W=0,H=0,reduced=false,lastEasing=0,dead=false;const NONE=[];const fn=(o,k)=>!!o&&typeof o[k]==='function',lane=t=>Number.isInteger(t)&&t>0&&t<LANES?t:0;const index=()=>{};const notes={ranges:{preview:null}}; // Ruler transactions have independent real-Looper and browser fixtures.
 ${state}\nconst kick=()=>{trace.push('kick');hooks.kick?.(api);};const onView=v=>{trace.push(['view',${reference?'{...v,split:committed}':'v'}]);hooks.view?.(api,v);};${declaration(s,'told','variable')}
 ${reference?playerSplit:''}
 ${axis}\n${declaration(s,'where')}\n${declaration(s,'regions')}\n${nav}
 api={zoomTo,zoomBy,zoomFit,scrollBy,setFollow,setSplit:${reference?'setPlayerSplit':'setSplit'},trace,hooks,data,
 resize(w,h){W=w;H=h;${reference?'':'model.resize(w,h);'}},meter(v){${reference?'bars=Math.min(16,Math.max(1,Math.round(+v||BAR)));':'model.setMeter(+v);'}},
 frame(dt,L,play,running,regs=[],dragging=false,reduce=false){drag=dragging?{}:null;reduced=reduce;${advance}lastEasing=Number(easing);return easing;},
 frameHost(dt){${before}${advance}lastEasing=Number(easing);return easing;},
 preview(v){${reference?'split=clamp(v,SPLIT_MIN,SPLIT_MAX);':'model.previewSplit(v);'}},
 activate(){${reference?'lastPlay=null;wasRunning=false;':'model.activate();'}}, // a showing band's running transport is a new start
 snapshot(){return ${snap};},laneBox,xOf,beatOf,dispose(){${reference?'':'model.dispose();'}},
 get zoom(){return ${reference?'zoom':'model.zoom'};}};return api;`;
 api=new Function('backend','LANES','followAt','splitAt','looper','trace','hooks','data',text+'\n//# sourceURL=timeline-extracted-'+serial++)(backend,count,followAt,splitAt,looper,trace,hooks,data);return api;
}
function value(a,e,label){report.numbers++;if(Object.is(a,e))return;if(Number.isNaN(a)&&Number.isNaN(e))return;if(a===0&&e===0)assert.fail(label+' signed zero');assert(Number.isFinite(a)&&Number.isFinite(e),label+' finite '+a+' '+e);const d=Math.abs(a-e);report.maximumError=Math.max(report.maximumError,d);assert(d<=report.limits.absolute+report.limits.relative*Math.max(Math.abs(a),Math.abs(e)),label+' '+a+' vs '+e);}
function compare(a,e,label){report.checkpoints++;const A=a.snapshot(),E=e.snapshot();A.forEach((n,i)=>value(n,E[i],label+'.state'+i));const al=a.laneBox(),el=e.laneBox();assert.deepEqual(al,el,label+' exact lane layout');assert.notEqual(a.laneBox(),al,'fresh lane box');assert.notEqual(a.laneBox().h,al.h,'fresh lane arrays');assert.deepEqual(a.trace,e.trace,label+' effects');a.trace.length=e.trace.length=0;}
function pair(count=3){return [host(false,count),host(true,count)];}
function each(pair,fn){for(const h of pair)fn(h);}
function clean(){assert.equal(core.note_timeline_view_live(),0,'all native viewport owners freed');assert.equal(core.note_timeline_notes_live(),0,'all note gesture owners freed');}
for(const lanes of [1,2,3,4,5,6]){
 const p=pair(lanes);try{
 each(p,h=>h.resize(804,399));compare(...p,'initial');
 for(let i=0;i<900;i++){
  each(p,h=>{if(i%73===0){h.resize(240+(i%9)*79,100+(i%11)*31);h.meter([3,4,6,7,16][i%5]);}
   if(i%97===0)h.zoomTo([.25,.7,1,2.5,4][i%5],i%2?null:70);
   if(i%61===0)h.scrollBy(i%2?-43:87);if(i%101===0)h.setFollow(i%202===0);if(i%113===0)h.setSplit(.1+(i%9)*.1);
   if(i%137===0)h.preview(.2+(i%7)*.1);if(i%149===0)h.activate();if(i%157===0)h.zoomFit();
   h.frame(i%11===0?0:1/60,64,(i*.2)%64,i%120>20,[{end:19},{end:78}],i%51<4,i%23===0);});
  report.frames++;compare(...p,'lane'+lanes+' frame'+i);
 }
 }finally{each(p,h=>h.dispose());}clean();
}
// Supported numeric operations preserve JS NaN/infinity/zero policy; structural
// flags/counts are validated separately. No tolerance can hide a branch/zero sign.
for(const v of [NaN,Infinity,-Infinity,-0,0,.25,4,1e-9]){const p=pair();try{each(p,h=>{h.resize(320,240);h.meter(v);h.frame(0,16,4,true);h.zoomTo(v,0);h.scrollBy(v);h.setSplit(v);});compare(...p,'numeric '+v);}finally{each(p,h=>h.dispose());}clean();}
// All hooks are real getters or original kick/onView stages in unchanged host
// functions. Reentrant changes are observable before the outer continuation.
const callbacks=[
 ['zoom old scale',h=>{h.hooks.get=(k)=>{if(k==='state'){delete h.hooks.get;h.resize(0,100);h.meter(7);h.scrollBy(50);h.zoomTo(2,25);}};h.zoomTo(3);}],
 ['explicit anchor avoids where',h=>{h.hooks.get=()=>{throw Error('unexpected where');};h.zoomTo(2,20);delete h.hooks.get;}],
 ['empty fit callback reset',h=>{h.data.length=0;h.zoomTo(2,40);h.hooks.view=()=>{delete h.hooks.view;h.scrollBy(100);};h.zoomFit();}],
 ['fit late width',h=>{h.hooks.get=k=>{if(k==='length'){delete h.hooks.get;h.resize(0,100);h.meter(7);}};h.zoomFit();}],
 ['captured draw values',h=>{h.data.position=30;h.hooks.get=k=>{if(k==='notes'){delete h.hooks.get;h.resize(400,200);h.setFollow(false);h.data.position=2;h.data.length=3;}};h.frameHost(.016);}],
 ['empty fit throws before reset',h=>{h.data.length=0;h.zoomTo(2,40);h.scrollBy(100);h.hooks.view=()=>{throw failure;};assert.throws(()=>h.zoomFit(),e=>e===failure);delete h.hooks.view;}],
];
const failure=Error('original callback failure');
for(const [name,fn]of callbacks){const p=pair();try{each(p,h=>{h.resize(804,300);h.frame(0,32,20,true);h.trace.length=0;fn(h);});compare(...p,name);report.callbackCases++;}finally{each(p,h=>h.dispose());}clean();}
// Required exports, constructor faults, independent ownership, fresh buffers,
// detached-view protection and terminal calls. These are new native lifetimes.
for(const suffix of ['version','new','free','live','input','command','output','lanes','lane_count','scale']){const bad={...core};delete bad['note_timeline_view_'+suffix];assert.throws(()=>readRustTimelineViewportCore(bad),/missing/);report.lifetimeCases++;}
assert.throws(()=>readRustTimelineViewportCore({...core,memory:undefined}),/memory/);assert.throws(()=>readRustTimelineViewportCore({...core,note_timeline_view_version:()=>1}),/unsupported/);
for(const [key,fn]of [['note_timeline_view_output',()=>0],['note_timeline_view_lanes',()=>3],['note_timeline_view_lane_count',()=>8],['note_timeline_view_output',()=>{throw failure;}]]){const b=createRustTimelineViewportBackend({...core,[key]:fn});assert.throws(()=>b.create(3,true,.5));clean();report.lifetimeCases++;}
const startup=await import('../src/ui/rust-timeline-view.js?timeline-view-startup');
assert.throws(()=>startup.createTimelineViewport(3,true,.5),/requires/);assert.throws(()=>startup.timelineViewportBackend(),/requires/);installRustTimelineViewport(backend);assert.equal(timelineViewportBackend(),'rust');
const a=createTimelineViewport(3,true,.5),b=backend.create(1,false,.3);try{
 a.resize(800,400);a.advance(.016,32,20,true,-Infinity,false,false);const before=b.snapshot();
 core.memory.grow(1);a.pan(30);assert.deepEqual(b.snapshot(),before);a.setSplit(.7);assert.equal(b.split,.3);
 const calls=Object.values(report.operations).reduce((a,b)=>a+b,0);for(let i=0;i<10000;i++){void a.zoom;void a.scroll;void a.pixelsPerBeat;}
 assert.equal(Object.values(report.operations).reduce((a,b)=>a+b,0),calls,'paint getters do not cross native command ABI');
 a.dispose();a.dispose();assert.throws(()=>a.pan(0),/disposed/);assert.throws(()=>a.scaleAt(1),/disposed/);assert.equal(a.snapshot()[0],a.zoom,'last read-only state survives disposal');
 report.lifetimeCases+=5;
}finally{a.dispose();b.dispose();}clean();
// Callback-capable ABI instrumentation must not turn disposal into stale success.
for(const key of ['note_timeline_view_input','note_timeline_view_command','note_timeline_view_output','note_timeline_view_lane_count','note_timeline_view_lanes','note_timeline_view_scale']){
 let target,armed=false;const injected={...core,[key](...args){const result=core[key](...args);if(armed)target.dispose();return result;}};
 target=createRustTimelineViewportBackend(injected).create(3,true,.5);armed=true;
 assert.throws(()=>key.endsWith('_scale')?target.scaleAt(1):target.resize(200,100),/disposed/);target.dispose();clean();report.lifetimeCases++;
}
{let grow=false;const injected={...core,note_timeline_view_output(id){const p=core.note_timeline_view_output(id);if(grow){core.memory.grow(1);grow=false;}return p;}};
 const v=createRustTimelineViewportBackend(injected).create(2,true,.5);try{grow=true;v.resize(320,201);assert.equal(v.snapshot()[10],320);assert.deepEqual(v.laneBox(),{h:[79,78],top:[36,123]});report.lifetimeCases++;}finally{v.dispose();}clean();}
// Execute the entire promoted factory with test-only DOM resources. Its imports are the real modules but for the
// DOM, the deal, Edit's grid and the lane check (which follows the band's lane count, timeline-edit.ts lanes()). This is
// lifetime/callback proof, not a browser pixel or trusted-input acceptance gate.
// Edit offers the one Rust grid the lanes draw (timeline_edit::grid_step).
function factory(fault=null){
 const log=[],held=new Set(),raf=new Map(),listeners=new Map();let next=1,removed=false,observer=null,view=null;
 const hit=name=>{log.push(name);if(name===fault)throw failure;};
 function target(name){return {addEventListener(type,f){held.add(f);listeners.set(name+':'+type,f);hit(name+':add:'+type);},removeEventListener(type,f){held.delete(f);listeners.delete(name+':'+type);hit(name+':remove:'+type);}};}
 const ctx=new Proxy({measureText:()=>({width:10})},{get(o,k){return k in o?o[k]:(()=>{});},set(o,k,v){o[k]=v;return true;}});
 const canvas={...target('canvas'),style:{},setAttribute(){},getContext:()=>ctx,getBoundingClientRect:()=>({left:0,top:0,width:320,height:200}),remove(){removed=true;hit('canvas:remove');}};
 Object.defineProperties(canvas,{width:{set(){hit('canvas:width');}},height:{set(){hit('canvas:height');}}});
 const root={...target('root'),devicePixelRatio:1},motion={...target('motion'),matches:false};
 const element={classList:{add(){},remove(){hit('class:remove');}},appendChild(){},getBoundingClientRect:()=>({width:320,height:200}),hasAttribute:()=>false,contains:()=>false,focus(){}};
 const deal={get tracks(){hit('deal:tracks');return Array.from({length:3},()=>({bg:'#123456',fg:'#abcdef'}));},ink:()=> '#123456'};
 const NoteDeal={INK:{cream:'#eeeeee',vermilion:'#ff0000',sunny:'#ffff00',white:'#ffffff'},current:deal,subscribe(f){held.add(f);return()=>{held.delete(f);};}};
 class ResizeObserver {constructor(f){observer=f;}observe(){hit('observer:observe');}disconnect(){observer=null;hit('observer:disconnect');}}
 const requestAnimationFrame=f=>{const n=next++;raf.set(n,f);return n;},cancelAnimationFrame=n=>{raf.delete(n);hit('raf:cancel');};
 const source=actual.replace(/^import .*;\n/gm,'').replace('export const NoteTimeline','const NoteTimeline');
 const NoteTimeline=new Function('NoteDeal','Edit','LANES','lane','clamp','fn','EPS','createTimelineViewport','createTimelineNotes','createNoteAudition','inPass','phaseOf','canvasScale','canvasSide','LIMITS','laneCount','setLanes','ENGINE_TRACKS','tracksShown','trackLabel','waveformColumns','takeEnd','desktopCapabilities','createFrameCap','globalThis','document','matchMedia','ResizeObserver','requestAnimationFrame','cancelAnimationFrame','getComputedStyle',...Object.keys(noteRoll),source+';return NoteTimeline;')(
  NoteDeal,{gridStep:(pixelsPerBeat,bar,beat=1)=>core.note_timeline_edit_grid_step(pixelsPerBeat,bar,beat)},3,t=>Number.isInteger(t)&&t>0&&t<laneCount()?t:0,new Function('return '+clamp)(),(o,k)=>!!o&&typeof o[k]==='function',1e-3,createTimelineViewport,createTimelineNotes,createNoteAudition,inPass,phaseOf,canvasScale,canvasSide,LIMITS,laneCount,setLanes,ENGINE_TRACKS,tracksShown,trackLabel,waveformColumns,takeEnd,desktopCapabilities,createFrameCap,root,{createElement:()=>canvas},()=>motion,ResizeObserver,requestAnimationFrame,cancelAnimationFrame,()=>({getPropertyValue:()=>''}),...Object.values(noteRoll));
 const options={looper:{state:'empty',length:0,beat:null,position:0,notes:()=>[],regions:()=>[]},meter:()=>4};
 return {log,held,raf,canvas,options,create(){view=NoteTimeline.create(element,options);return view;},dispatch(type,event={},target='canvas'){listeners.get(target+':'+type)?.({preventDefault(){},pointerId:1,pointerType:'mouse',button:0,shiftKey:false,altKey:false,...event});},frame(){const [id,frame]=raf.entries().next().value;raf.delete(id);frame();},setFault(v){fault=v;},get removed(){return removed;},get observer(){return observer;},get view(){return view;}};
}
for(const fault of ['motion:add:change','deal:tracks','canvas:add:pointermove','observer:observe','canvas:width']){
 const f=factory(fault);assert.throws(()=>f.create(),e=>e===failure);assert.equal(f.held.size,0);assert.equal(f.observer,null);assert(f.removed);clean();report.lifetimeCases++;
}
for(const fault of [null,'canvas:remove:wheel','observer:disconnect','canvas:remove','class:remove']){
 const f=factory(),v=f.create();v.zoomTo(2,50);v.setSplit(.7);const last=[v.zoom,v.follow,v.split];f.setFault(fault);
 if(fault)assert.throws(()=>v.destroy(),e=>e===failure);else v.destroy();
 assert.equal(f.held.size,0);assert.equal(f.observer,null);assert(f.removed);assert.deepEqual([v.zoom,v.follow,v.split],last);v.destroy();v.setActive(true);assert.equal(f.raf.size,0);clean();report.lifetimeCases++;
}
{const f=factory();let v;f.options.meter=()=>{v.destroy();return 7;};v=f.create();v.setActive(true);
 const [id,frame]=f.raf.entries().next().value;f.raf.delete(id);assert.doesNotThrow(()=>frame());assert.equal(f.held.size,0);clean();report.lifetimeCases++;}
// A native paste receipt must select the new IDs while the band is hidden and
// no animation frame has painted/indexed the new document.
{
 const f=factory();let rows=[{id:1,track:0,layer:0,beat:1,midi:60,duration:.5,velocity:.7}],revision=1,resolve;
 Object.assign(f.options.looper,{state:'paused',length:8,loop:true,armed:0,notes:()=>rows,
  editNotes(){},batch(fn){return fn();},addNote(){},quantized:()=>0,
  commitTimeline:()=>new Promise(yes=>{resolve=yes;})});
 Object.defineProperty(f.options.looper,'revision',{get:()=>revision});
 f.options.onError=error=>{throw Error(error);};
 const v=f.create();v.select({kind:'notes',ids:[1]});assert.deepEqual(v.selection().ids,[1]);
 assert(v.run('copy').done);assert(v.run('paste').done);assert.equal(v.can('delete'),true,'A key during a pending native acknowledgment is taken (it waits its turn)');
 rows=[...rows,{...rows[0],id:23,beat:0}];revision=2;resolve({revision,accepted:true,selection:[23]});
 for(let n=0;n<8;n++)await Promise.resolve();
 assert.deepEqual(v.selection().ids,[23],'Native IDs are selected without a paint');assert(v.can('delete'));
 v.destroy();clean();report.lifetimeCases++;
}
// A queued menu paste retains its own destination and grid, while keyboard
// paste follows the selection. The source survives until a receipt replaces it.
{
 const f=factory(),calls=[];
 const rows=[{id:1,track:0,layer:0,beat:1,midi:60,duration:1,velocity:.7}];
 const clip={kind:'note-regions',version:2,regions:[{track:0,start:0,end:2,notes:[{beat:0,midi:60,duration:1,velocity:.7}]}]};
 Object.assign(f.options.looper,{state:'paused',length:8,loop:true,position:.66,armed:0,revision:1,notes:()=>rows,
  regions:()=>[{layer:0,track:0,key:1,start:1,end:3}],regionsCopy(){},regionsPaste(){},
  editNotes(){},batch(fn){return fn();},quantized:t=>t===0?1:.25,
  async commitTimeline(action,revision){calls.push(action);return {revision,accepted:true,...(action.kind==='regionCopy'?{clipboard:clip}:{})};}});
 const v=f.create();v.setActive(true);f.frame();
 v.select({kind:'notes',ids:[1]});assert(v.run('copy').done);
 assert(v.run('paste').done);assert(v.run('paste',1).done);
 for(let n=0;n<10;n++)await Promise.resolve();
 assert.deepEqual(calls.map(a=>[a.kind,a.track,a.at]),[['place',0,1],['place',1,.75]]);
 assert.deepEqual(v.selection().ids,[1]);
 v.select({kind:'region',layer:0});assert(v.run('copy').done);
 for(let n=0;n<10;n++)await Promise.resolve();
 assert(v.run('paste',1).done);
 for(let n=0;n<10;n++)await Promise.resolve();
 assert.equal(calls.at(-1).kind,'regionPaste');assert.equal(calls.at(-1).track,1);
 assert.equal(v.selection().layer,0);v.destroy();clean();report.lifetimeCases++;
}
// At compact heights, an adjacent note's padding must not win a press
// inside the painted block. Turning a held note into a pinch stops the preview.
{
 const f=factory(),calls=[];
 const rows=Array.from({length:20},(_,i)=>({id:i+1,track:0,layer:0,beat:i<2?1+i*.02:3+(i%8)/2,midi:60+i,duration:1,velocity:.7}));
 Object.assign(f.options.looper,{state:'paused',length:8,loop:true,armed:0,revision:1,notes:()=>rows,
  editNotes(){},batch(fn){return fn();},quantized:()=>0,commitTimeline(){assert.fail('a pinch submitted an edit');}});
 f.options.audition={on:(t,m)=>calls.push(['on',t,m]),off:(t,m)=>calls.push(['off',t,m])};
 const v=f.create();v.setActive(true);f.frame();
 const r=v.noteRect(1),clientX=(r.left+r.right)/2,clientY=(r.top+r.bottom)/2;
 assert.equal(v.hit(clientX,clientY).note.id,1);
 const first={pointerType:'touch',pointerId:1,clientX,clientY},second={...first,pointerId:2,clientX:clientX+40};
 f.dispatch('pointerdown',first);
 assert.deepEqual(v.selection().ids,[1]);assert.equal(v.auditioning.midi,60);
 f.dispatch('pointerdown',second);assert.equal(v.auditioning,null);
 f.dispatch('pointermove',{...second,clientX:clientX+80});
 f.dispatch('pointerup',second);f.dispatch('pointerup',first);
 assert.deepEqual(calls,[['on',0,60],['off',0,60]]);
 assert.equal(v.auditioning,null);v.destroy();clean();report.lifetimeCases++;
}
// Pointer release ends the local drag before a native edit receipt arrives.
// Keep painting that pending preview without dereferencing the cleared drag.
for(const resize of [false,true]) {
 const f=factory();let rows=[{id:1,track:0,layer:0,beat:1,midi:60,duration:1,velocity:.7}],revision=1,resolve,submitted;
 Object.assign(f.options.looper,{state:'paused',length:8,loop:true,armed:0,notes:()=>rows,
  editNotes(){},batch(fn){return fn();},quantized:()=>0,
  commitTimeline:(action,expected)=>{assert.equal(expected,revision);submitted=action;return new Promise(yes=>{resolve=yes;});}});
 Object.defineProperty(f.options.looper,'revision',{get:()=>revision});
 f.options.onError=error=>{throw Error(error);};
 const v=f.create();v.setActive(true);f.frame();
 const hits=[];for(let y=36;y<200;y++)for(let x=0;x<320;x++)if(v.hit(x,y)?.note?.id===1)hits.push({x,y});
 assert(hits.length,'Painted note has pointer geometry');
 const y=hits[Math.floor(hits.length/2)].y,band=hits.filter(p=>p.y===y);
 const x=resize?band.at(-1).x:band[0].x+3;
 f.dispatch('pointerdown',{clientX:x,clientY:y});
 f.dispatch('pointermove',{clientX:x+30,clientY:y});
 f.dispatch('pointerup',{clientX:x+30,clientY:y});
 assert.equal(submitted.kind,'edit');assert.equal(v.can('delete'),true,'a key during the pending drag commit is taken and waits');
 for(let i=0;i<3;i++){v.refresh();assert.doesNotThrow(()=>f.frame(),'A pending native receipt must remain paintable');}
 rows=rows.map(n=>({...n,...submitted.edits.find(edit=>edit.id===n.id)}));revision++;
 resolve({accepted:true,revision,selection:[1]});for(let i=0;i<8;i++)await Promise.resolve();
 v.refresh();assert.doesNotThrow(()=>f.frame());assert(v.can('delete'));v.destroy();clean();report.lifetimeCases++;
}
// Native timeline cancellation must never enqueue the prepared edit, even if
// the platform delivers pointerup after capture loss, blur or Escape.
for(const reason of ['pointercancel','lostpointercapture','blur','escape']) {
 const f=factory(),rows=[{id:1,track:0,layer:0,beat:1,midi:60,duration:1,velocity:.7}];let submissions=0;
 Object.assign(f.options.looper,{state:'paused',length:8,loop:true,armed:0,revision:1,notes:()=>rows,
  editNotes(){},batch(fn){return fn();},quantized:()=>0,commitTimeline(){submissions++;throw Error('A cancelled edit reached Rust');}});
 const v=f.create();v.setActive(true);f.frame();
 let point;outer:for(let y=36;y<200;y++)for(let x=0;x<320;x++)if(v.hit(x,y)?.note?.id===1){point={x:x+3,y:y+1};break outer;}
 assert(point);const {x,y}=point;
 f.dispatch('pointerdown',{clientX:x,clientY:y});f.dispatch('pointermove',{clientX:x+30,clientY:y});
 if(reason==='escape')assert(v.cancel());else f.dispatch(reason,{},reason==='blur'?'root':'canvas');
 f.dispatch('pointerup',{clientX:x+30,clientY:y});v.refresh();assert.doesNotThrow(()=>f.frame());
 assert.equal(submissions,0,reason);assert(v.can('delete'));v.destroy();clean();report.lifetimeCases++;
}
for(let op=1;op<=11;op++)assert(report.operations[op]>0,'actual native operation '+op);
report.complete=true;console.log(JSON.stringify(report,null,2));
