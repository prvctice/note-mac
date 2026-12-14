// Real native QA files -> current web owner, with the frozen legacy schema as
// an independent oracle for the fields it supports. This does not test file UI.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import crypto from 'node:crypto';
import {browserLoopFormat} from './reference/loop-format.mjs';
import {createRustLoopFormatBackend} from '../src/record/rust-loop-format.js';
import {installRustLoopFormat} from '../src/record/loop-format.js';
import {createRustLooperBackend} from '../src/record/rust-looper.js';
const {exports}=new WebAssembly.Instance(new WebAssembly.Module(fs.readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url))));
const format=createRustLoopFormatBackend(exports),create=createRustLooperBackend(exports);installRustLoopFormat(format);
const base='tests/fixtures/native-loops/';
const files=process.argv.slice(2).length?process.argv.slice(2):[
 base+'midi-recorded.json',base+'cycle-recorded.json',base+'timeline-edited.json',
];
const provenance=process.argv.slice(2).length?null:JSON.parse(fs.readFileSync(base+'provenance.json'));
const common=document=>({...document,layers:document.layers.map(({span,...layer})=>layer)}),cases=[];
for(const file of files){
 const bytes=fs.readFileSync(file),document=JSON.parse(bytes),current=format.sanitize(document,2),legacy=browserLoopFormat.sanitize(document,2);
 if(provenance)assert.equal(crypto.createHash('sha256').update(bytes).digest('hex'),provenance.files.find(entry=>file===base+entry.name).sha256,'Native fixture provenance');
 assert(current&&legacy,file+': valid native loop');assert.deepEqual(common(current),legacy,file+': original musical fields');
 const spans=document.layers.filter(layer=>layer.span).map(layer=>layer.span);
 assert.deepEqual(current.layers.filter(layer=>layer.span).map(layer=>layer.span),spans,file+': authored spans remain intact');
 const loop=create({tracks:2,clock:()=>0,tempo:()=>document.bpm||120,noteOn(){},noteOff(){},onState(){},onChange(){},setTimer(){throw Error('Imported loop must stay paused');},clearTimer(){}});
 try{
  assert.equal(loop.load(document),true);assert.equal(loop.state,'paused');
  // D5: a layer with no authored span gets its derived (bar-rounded) span on load; the rest round-trips unchanged.
  const snapshot=loop.snapshot(),authored=i=>!!document.layers[i].span;
  const unauthored=doc=>({...doc,layers:doc.layers.map((layer,i)=>{if(authored(i))return layer;const {span,...rest}=layer;return rest;})});
  assert.deepEqual(unauthored(snapshot),unauthored(current),file+': current web owner round trip');
  for(const [i,layer] of snapshot.layers.entries())if(!authored(i)){
   const [from,to]=layer.span,bar=4;
   assert.ok(Number.isInteger(from/bar)&&Number.isInteger(to/bar)&&to>from,file+': derived span '+JSON.stringify(layer.span)+' is whole bars');
  }
 }finally{loop.dispose();}
 assert.equal(exports.note_loop_format_live_buffers(),0);assert.equal(exports.note_looper_live_loopers(),0);assert.equal(exports.note_looper_live_operations(),0);
 cases.push({file,sha256:crypto.createHash('sha256').update(bytes).digest('hex'),notes:current.layers.reduce((n,layer)=>n+layer.notes.length,0),authoredSpans:spans.length,currentWebRoundTrip:true,legacyCommonFields:true,legacyDropsSpanMetadata:!!spans.length});
}
console.log(JSON.stringify({success:true,cases,scope:'Native files reopen losslessly in the compiled web owner. Legacy schema matches common fields and ignores authored spans. Import UI remains pending.'},null,2));
