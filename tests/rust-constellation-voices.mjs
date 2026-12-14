// The renderer's frozen voice algorithm versus typed Rust; no Three/WebGL or
// browser clock is needed. Tolerance applies only to transcendental direction
// components, not event times, slot decisions, bands or other uniform fields.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createReferenceVoices} from './reference/constellation-voices.mjs';
import {createRustConstellationVoicesBackend,readRustConstellationVoicesCore} from '../scenes/constellation/rust-voices.js';
const wasm=new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)));
assert.deepEqual(WebAssembly.Module.imports(wasm),[]);
const {exports}=new WebAssembly.Instance(wasm),factory=createRustConstellationVoicesBackend(exports);
const spin={x:.1,y:.2,z:.3};let checkpoints=0,maximumDirectionError=0;
function packetEqual(actual,expected,label){
  assert.equal(actual.length,275);
  for(let i=0;i<expected.length;i++){
    const a=actual[i],e=expected[i];
    if(Object.is(a,e))continue;
    if(i<272&&i%17<3&&Number.isFinite(a)&&Number.isFinite(e)){
      const error=Math.abs(a-e);maximumDirectionError=Math.max(maximumDirectionError,error);
      assert(error<=2e-12,label+' direction '+i+': '+a+' vs '+e);
    }else assert.equal(a,e,label+' field '+i);
  }
  checkpoints++;
}
function compare(a,e,label){packetEqual(a.packet(),e.packet(),label);assert.equal(a.heldCount,e.heldCount);}
// The frozen reference with this pass's two intentional ring fixes applied,
// so every other field is still compared exactly: a release reaches its slot
// only while its note still owns it (an old key no longer cuts the newer note
// in its reused slot), and a repeated ID releases the slot it held before.
function fixedReference(){
  const e=createReferenceVoices(),owner=new Array(16).fill(0),mine=new Map(),release=e.uniforms.uVoiceRelease;let generation=0;
  const {noteOn,noteOff,reset}=e;
  e.noteOn=(id,velocity,time,yaw,spin)=>{
    const previous=mine.get(id),slot=noteOn(id,velocity,time,yaw,spin);owner[slot]=++generation;
    if(previous&&owner[previous.slot]===previous.generation)release[previous.slot]=time;
    mine.set(id,{slot,generation});return slot;
  };
  e.noteOff=(id,time)=>{
    const previous=mine.get(id),before=previous&&release[previous.slot],slot=noteOff(id,time);
    if(previous){mine.delete(id);if(owner[previous.slot]!==previous.generation)release[previous.slot]=before;}
    return slot;
  };
  e.reset=()=>{reset();owner.fill(0);mine.clear();};
  return e;
}
function pair(run){const a=factory(),e=fixedReference();try{compare(a,e,'initial');run(a,e);}finally{a.dispose();assert.equal(exports.note_constellation_voices_live(),0);}}
function on(a,e,id,velocity,time=0,yaw=0,s=spin){assert.equal(a.noteOn(id,velocity,time,yaw,s),e.noteOn(id,velocity,time,yaw,s));compare(a,e,'note on '+String(id));assert.equal(a.has(id),e.has(id));}
function off(a,e,id,time){assert.equal(a.noteOff(id,time),e.noteOff(id,time));compare(a,e,'note off '+String(id));assert.equal(a.has(id),e.has(id));}
const pitches=[-Infinity,-1e200,-128,-12,-1,-.5,-0,0,.5,1,12,23.999999,24,36,48,60,60.5,61,72,84,100,100.00001,128,1e200,Infinity,NaN];
for(const velocity of[undefined,NaN,-Infinity,-1,-0,0,.001,.7,1,2,Infinity])pair((a,e)=>{
  for(let i=0;i<pitches.length;i++)on(a,e,pitches[i],velocity,i*.125,(i-12)*.37,{x:i*.1,y:-i*.02,z:i*.03});
  for(let i=pitches.length-1;i>=0;i--)off(a,e,pitches[i],20+i*.125);
});
// Threshold sides and exact authored pitch-to-band thresholds: bands remain
// exact even though Rust and JavaScript sin/cos can differ by a few ULPs.
pair((a,e)=>{
  for(const distance of[.9,.8,.66,.52,.38,.24,.05])for(const side of[-1,1]){
    const pitch=24+76*(1-(.5+distance*.5*side));
    for(const delta of[-1e-12,0,1e-12])on(a,e,pitch+delta,.7,1,.3);
  }
});
pair((a,e)=>{
  for(let i=0;i<48;i++)on(a,e,40+i,.8,i/10,i/20);
  assert.equal(a.heldCount,48);const before=Array.from(a.packet());
  off(a,e,40,99);assert.equal(a.packet()[4],before[4],'an old key release leaves the newer note in its wrapped slot');
  assert.equal(a.packet()[5],before[5],'wrapped release does not replace the new amplitude');assert(a.has(72));
  on(a,e,60,.2,100,.1);const oldSlot=e.nextSlot===0?15:e.nextSlot-1;
  on(a,e,60,.9,101,.1);off(a,e,60,102);
  assert.equal(a.packet()[oldSlot*17+4],101,'a duplicate ID releases its previous visual slot');
});
pair((a,e)=>{
  on(a,e,NaN,.7,1);on(a,e,NaN,.3,2);assert.equal(a.heldCount,1);off(a,e,NaN,3);
  on(a,e,-0,.7,4);on(a,e,0,.8,5);assert.equal(a.heldCount,1);off(a,e,-0,6);off(a,e,999,7);
});
pair((a,e)=>{
  on(a,e,72,.9,5,.4);const before=Array.from(a.packet());a.resetShellSpins();e.resetShellSpins();compare(a,e,'shells disappear');assert(a.has(72));
  for(let i=0;i<16;i++)assert.deepEqual(Array.from(a.packet().slice(i*17+13,i*17+16)),[0,0,0]);
  a.reset();e.reset();compare(a,e,'scene reset');assert.equal(a.packet()[273],0);assert.equal(a.packet()[274],1,'note order is not reset');
  for(const offset of[0,1,2,6,7,8,9,10,11,12,16])assert.equal(a.packet()[offset],before[offset],'reset retains old field '+offset);
  on(a,e,64,.5,8,.7);assert.equal(a.packet()[274],2);
});
// The bank never advances a clock or reads randomness. Every onset keeps the
// supplied time and pose, including backwards/frozen time and invalid pose data.
pair((a,e)=>{
  for(const time of[2,2,1,-1,NaN,Infinity,-Infinity])for(const yaw of[0,-0,-4,7,1e9,NaN,Infinity])on(a,e,63,.6,time,yaw,{x:time,y:yaw,z:-0});
});
pair((a,e)=>{
  const random=Math.random;Math.random=()=>{throw Error('voice bank must not consume pattern randomness');};
  try{on(a,e,64,.8,9,.3);off(a,e,64,9.5);a.reset();e.reset();compare(a,e,'no random inputs');}finally{Math.random=random;}
});
// Reusing the renderer's exact array and Vector3 identities is part of the
// contract: the point material, both sim materials and orb share these values.
pair((a,e)=>{
  const target=createReferenceVoices(),uniforms=target.uniforms,bands=target.bands;
  const arrays=Object.values(uniforms),directions=uniforms.uVoiceDir.slice(),spins=uniforms.uVoiceShellSpin.slice();
  for(let i=0;i<30;i++){
    on(a,e,50+i,.1+i/40,i/10,.2+i/100);a.writeTo(uniforms,bands);
    packetEqual(target.packet().slice(0,272).concat(Array.from(a.packet().slice(272))),e.packet(),'renderer uniform copy');
    Object.values(uniforms).forEach((array,index)=>assert.equal(array,arrays[index]));for(let v=0;v<16;v++){assert.equal(uniforms.uVoiceDir[v],directions[v]);assert.equal(uniforms.uVoiceShellSpin[v],spins[v]);}
  }
  const view=a.packet(),FloatArray=globalThis.Float64Array;let allocations=0;
  globalThis.Float64Array=class extends FloatArray{constructor(...args){super(...args);allocations++;}};
  try{for(let i=0;i<1000;i++){assert.equal(a.packet(),view);a.writeTo(uniforms,bands);}assert.equal(allocations,0,'steady bulk reads allocate no typed-array views');
    exports.memory.grow(1);assert.notEqual(a.packet(),view);assert.equal(allocations,1,'a grown WASM memory creates one replacement view');const replacement=a.packet();assert.equal(a.packet(),replacement);
  }finally{globalThis.Float64Array=FloatArray;}
  compare(a,e,'memory growth retains model and packet');
});
// Packet memory is output only: a caller changing its borrowed view cannot
// corrupt the Rust-owned simulation state or a later renderer update.
pair((a,e)=>{on(a,e,60,.6,1);const packet=a.packet();packet[0]=999;packet[5]=123;compare(a,e,'borrowed output cannot change state');});
let seed=0x73ca8421;const random=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/2**32;};
for(let trace=0;trace<8;trace++)pair((a,e)=>{
  let time=0;for(let step=0;step<400;step++){
    time+=random()*.05;const id=Math.floor(random()*150)-10,choice=random();
    if(choice<.55)on(a,e,id,random()*1.5-.2,time,random()*20-10,{x:random()*3,y:random()*-4,z:random()*5});
    else if(choice<.93)off(a,e,id,time);
    else if(choice<.97){a.resetShellSpins();e.resetShellSpins();compare(a,e,'generated shell reset');}
    else{a.reset();e.reset();compare(a,e,'generated scene reset');}
  }
});
assert.throws(()=>readRustConstellationVoicesCore({}),/missing/);assert.throws(()=>readRustConstellationVoicesCore({...exports,note_constellation_voices_version:()=>2}),/unsupported/);
const dead=factory();dead.dispose();dead.dispose();assert.throws(()=>dead.packet(),/disposed/);assert.throws(()=>dead.noteOn(60,.7,0,0,spin),/disposed/);assert.equal(exports.note_constellation_voices_live(),0);
const startup=await import('../scenes/constellation/rust-voices.js?constellation-voices-startup');assert.throws(()=>startup.createConstellationVoices(),/not been initialized/);startup.installRustConstellationVoices(factory);startup.installRustConstellationVoices(factory);const installed=startup.createConstellationVoices();assert.equal(installed.backend,'rust');assert.throws(()=>startup.installRustConstellationVoices(factory),/already in use/);installed.dispose();
console.log(`PASS Rust Constellation voices: ${checkpoints} uniform/event checkpoints; maximum direction error ${maximumDirectionError} (absolute tolerance 2e-12); exact slots, bands, times and scalar envelopes`);
