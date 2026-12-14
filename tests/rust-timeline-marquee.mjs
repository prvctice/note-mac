// Actual WASM against the unchanged original onMove marquee branch. Geometry is
// supplied by the host; selection threshold, order, union and lifetime are Rust.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import ts from 'typescript';
import {createRustTimelineNotesBackend} from '../src/ui/rust-timeline-notes.js';
const source=readFileSync(new URL('./reference/note-timeline-before-notes.mjs',import.meta.url),'utf8');
const provenance=JSON.parse(readFileSync(new URL('./reference/note-timeline-before-notes.json',import.meta.url),'utf8'));
assert.equal(createHash('sha256').update(source).digest('hex'),provenance.referenceSha256);
const tree=ts.createSourceFile('original.js',source,ts.ScriptTarget.Latest,true,ts.ScriptKind.JS);let onMove,branch;
function find(n){if(ts.isFunctionDeclaration(n)&&n.name?.text==='onMove')onMove=n;ts.forEachChild(n,find);}find(tree);assert(onMove);
function clause(n){if(ts.isIfStatement(n)&&n.expression.getText(tree)==="d.kind === 'marquee'")branch=n.thenStatement.getText(tree);ts.forEachChild(n,clause);}clause(onMove);assert(branch);
const original=new Function('d','p','MOVED','lanes','setSelection','kick',branch);
const {instance}=await WebAssembly.instantiate(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url))),core=instance.exports;
const backend=createRustTimelineNotesBackend(core),report={passed:false,cases:0,frames:0,numericComparisons:0,selectionComparisons:0,lifetimeCases:0,maximumError:0};
let seed=0x672a1f09;const random=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/2**32);
const context={length:8,loop:true,quantize:[0,0],enabled:true};
const data=Array.from({length:16},(_,i)=>({id:i+1,beat:i/4,midi:48+i,duration:.5,velocity:.7,track:i<8?0:1,layer:i<8?0:1}));
const clean=()=>assert.equal(core.note_timeline_notes_live(),0);
const near=(a,b)=>{report.numericComparisons++;if(Object.is(a,b))return;const error=Math.abs(a-b);report.maximumError=Math.max(report.maximumError,error);assert(error<=2e-10+1e-12*Math.abs(b));};
for(let c=0;c<400;c++){
 const e=backend.create();try{
  const width=c%2?228:1146,height=c%2?500:312;
  const boxes=data.map(n=>({id:n.id,x:random()*width,y:random()*height,width:1+random()*width/5,height:2+random()*18}));
  const lanes=[0,1].map(t=>boxes.filter(b=>data[b.id-1].track===t).map(b=>({note:data[b.id-1],x:b.x,y:b.y,w:b.width,h:b.height})));
  const from=[random()*width,random()*height],extend=!!(c%2),initial=[13,2,6],base=extend?initial:[];
  let selected=initial.slice();const d={x0:from[0],y0:from[1],x1:from[0],y1:from[1],moved:false,base:new Set(base)};
  e.sync(data,context);e.select(initial);assert(e.beginMarquee(...from,extend));
  for(const point of [[from[0]+1,from[1]+1],[random()*width,random()*height],[random()*width,random()*height],[from[0]+1,from[1]+1]]){
   original(d,{x:point[0],y:point[1]},3,lanes,next=>{selected=[...next];},()=>{});
   e.marqueeMotion(...point,boxes);report.frames++;
   assert.deepEqual(e.state.ids,selected);report.selectionComparisons++;
   assert.equal(e.state.marquee.moved,d.moved);e.state.marquee.from.forEach((v,i)=>near(v,from[i]));e.state.marquee.to.forEach((v,i)=>near(v,point[i]));
   const revision=e.state.revision;e.sync(data.map(n=>({...n})),context,true);assert.equal(e.state.revision,revision);assert(e.state.marquee);
  }
  if(c%3===0){assert(e.cancel());assert.deepEqual(e.state.ids,base);}
  else if(c%3===1){assert.equal(e.finishMarquee(),d.moved);assert.deepEqual(e.state.ids,selected);}
  else{e.sync(data.map(n=>({...n,velocity:.8})),context);assert.equal(e.state.marquee,null);assert.deepEqual(e.state.ids,base);}
  assert.equal(e.finish(),null);assert.equal(e.state.edits.length,0);report.cases++;
 }finally{e.dispose();}clean();
}
for(const extend of [false,true]){
 const e=backend.create();try{e.sync(data,context);e.select([2,1]);e.beginMarquee(10,10,extend);e.marqueeMotion(11,11,[]);
  assert.deepEqual(e.state.ids,[2,1]);assert.equal(e.finishMarquee(),false);assert.deepEqual(e.state.ids,[]);report.cases++;
 }finally{e.dispose();}clean();
}
for(const boundary of ['input','command','output','output_len']){
 let armed=false;const key='note_timeline_notes_'+boundary;
 const wrapped={...core,[key](...args){const result=core[key](...args);if(armed){armed=false;core.memory.grow(1);}return result;}};
 const e=createRustTimelineNotesBackend(wrapped).create();try{e.sync(data,context);e.beginMarquee(0,0,false);armed=true;
  e.marqueeMotion(20,20,[{id:1,x:10,y:10,width:5,height:5}]);assert.deepEqual(e.state.ids,[1]);report.lifetimeCases++;
 }finally{e.dispose();}clean();
}
for(const dispose of [false,true]){
 const e=backend.create(),failure=Error('geometry projection');try{e.sync(data,context);e.select([2]);e.beginMarquee(0,0,true);
  const before=e.state;assert.throws(()=>e.marqueeMotion(20,20,[{id:1,get x(){if(dispose)e.dispose();throw failure;},y:0,width:10,height:10}]),error=>error===failure);
  assert.equal(e.state,before);report.lifetimeCases++;
 }finally{e.dispose();}clean();
}
{
 const e=backend.create();try{e.sync(data,context);e.select([2]);e.beginMarquee(0,0,true);const before=e.state;
  assert.throws(()=>e.marqueeMotion(20,20,[{id:1,x:0,y:0,width:-1,height:10}]),/command failed/);assert.equal(e.state,before);
  e.sync(data,{...context,enabled:false});assert.equal(e.state.marquee,null);assert.deepEqual(e.state.ids,[2]);assert.equal(e.beginMarquee(0,0,false),false);report.lifetimeCases++;
 }finally{e.dispose();}clean();
}
report.passed=true;console.log(JSON.stringify({...report,owners:core.note_timeline_notes_live()}));
