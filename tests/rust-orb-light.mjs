// Shared analytical centre-light state against the exact old CPU implementation.
// Transcendental f64 results permit 2e-11 absolute error; f32 ranking, selected
// colors/directions, callback order, identities and cleanup remain explicit.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import * as T from '../scenes/shared-pool/vendor/three.module.js';
import {createOrbLight as reference,fitCentreCamera as fitReference,orbLightGLSL as referenceGLSL,LIGHTS} from './reference/orb-light.mjs';
import {createRustOrbLightBackend,readRustOrbLightCore} from '../scenes/constellation/rust-orb-light.js';
import {createRustConstellationVoicesBackend} from '../scenes/constellation/rust-voices.js';
const {instance}=await WebAssembly.instantiate(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)));
const core=instance.exports,backend=createRustOrbLightBackend(core);
assert.throws(()=>readRustOrbLightCore({}),/missing/);
assert.throws(()=>readRustOrbLightCore({...core,note_orb_light_version:()=>99}),/unsupported/);
assert.throws(()=>readRustOrbLightCore({...core,note_orb_light_packet_len:()=>1}),/unsupported/);
const facade=await import('../scenes/constellation/orb-light.js?orb-light-differential-startup');
assert.equal(facade.orbLightGLSL,referenceGLSL,'the complete GPU shader remains unchanged');
assert.equal(facade.LIGHTS,LIGHTS);
assert.throws(()=>facade.createOrbLight(T.Vector3),/not been initialized/);
assert.throws(()=>facade.fitCentreCamera({},1,1,1,1),/not been initialized/);
facade.installRustOrbLight(backend);facade.installRustOrbLight(backend);
const startup=facade.createOrbLight(T.Vector3);assert.equal(startup.backend,'rust');startup.dispose();
assert.throws(()=>facade.installRustOrbLight(backend),/already in use/);
// Injected renderer construction and initial uniform writes must release the
// native owner even before a scene can receive the returned OrbLight object.
for(const failAt of [1,8,12,19]){
 const failure=Error('vector construction failed');let created=0;
 class FailingVector extends T.Vector3{constructor(){super();if(++created===failAt)throw failure;}}
 assert.throws(()=>backend.create(FailingVector),error=>error===failure);
 assert.equal(core.note_orb_light_live(),0,'failed vector construction frees its native owner');
}
{
 const failure=Error('initial vector write failed');
 class FailingWrite extends T.Vector3{set(){throw failure;}}
 assert.throws(()=>backend.create(FailingWrite),error=>error===failure);
 assert.equal(core.note_orb_light_live(),0,'failed initial uniform write frees its native owner');
}
let comparisons=0,maximumError=0;
function near(a,e,label){
 if(Object.is(a,e))return;
 if(Number.isFinite(a)&&Number.isFinite(e)){
  const error=Math.abs(a-e);maximumError=Math.max(maximumError,error);
  assert(error<=2e-11,label+': '+a+' vs '+e+' ('+error+')');
 }else assert.equal(a,e,label);
}
function flatten(orb){return Object.fromEntries(Object.entries(orb.uniforms).map(([key,{value}])=>[key,Array.isArray(value)?value.map(v=>[v.x,v.y,v.z]):value instanceof T.Vector3?[value.x,value.y,value.z]:value]));}
function compare(a,e,label){
 const actual=flatten(a),expected=flatten(e);
 function values(a,e,path){if(Array.isArray(e)){assert.equal(a.length,e.length);e.forEach((v,i)=>values(a[i],v,path+'.'+i));}else near(a,e,path);}
 for(const key of Object.keys(expected))values(actual[key],expected[key],label+'.'+key);
 for(const key of ['nod','turn','pulse'])near(a.state[key],e.state[key],label+'.'+key);
 comparisons++;
}
function identities(orb){return{uniforms:orb.uniforms,state:orb.state,entries:Object.values(orb.uniforms),values:Object.values(orb.uniforms).map(u=>u.value).filter(v=>typeof v==='object'),vectors:Object.values(orb.uniforms).flatMap(u=>Array.isArray(u.value)?u.value:[])};}
function sameIdentities(orb,ids){assert.equal(orb.uniforms,ids.uniforms);assert.equal(orb.state,ids.state);ids.entries.forEach((v,i)=>assert.equal(Object.values(orb.uniforms)[i],v));const now=identities(orb);now.values.forEach((v,i)=>assert.equal(v,ids.values[i]));now.vectors.forEach((v,i)=>assert.equal(v,ids.vectors[i]));}
function pair(run){const a=backend.create(T.Vector3),e=reference(),ids=identities(a);try{compare(a,e,'initial');run(a,e);sameIdentities(a,ids);}finally{a.dispose();assert.equal(core.note_orb_light_live(),0);}}
function voices(){return{uVoiceDir:Array.from({length:16},()=>new T.Vector3(0,1,0)),uVoiceOnset:Array(16).fill(-10),uVoiceRelease:Array(16).fill(-10),uVoiceAmp:Array(16).fill(0),uWaveSpeed:Array(16).fill(Math.PI/2),uWaveWidth:Array(16).fill(.26),uWaveAmp:Array(16).fill(.1)};}
function clone(v){return Object.fromEntries(Object.entries(v).map(([key,value])=>[key,value.map(v=>v instanceof T.Vector3?v.clone():v)]));}
const palette=Array.from({length:16},(_,i)=>[(i%3+1)/3,(i%5+1)/5,(i%7+1)/7]);
function step(a,e,source,time,dt=1/60,yaw=0,tilt=0,configure){
 const av=clone(source),ev=clone(source),ac=[],ec=[];
 const color=(orb,v,log)=>(i)=>{log.push(i);configure?.(orb,v,log,i);return palette[i];};
 e.step(time,dt,yaw,tilt,ev,color(e,ev,ec));a.step(time,dt,yaw,tilt,av,color(a,av,ac));
 assert.deepEqual(ac,ec,'eligible input colors followed by ranked colors');compare(a,e,'frame '+time);
 return ac;
}
pair((a,e)=>{
 const colors=palette.slice(0,8);
 for(const pole of [undefined,[.2,.4,.7],[NaN,Infinity,-0]]){a.setPalette(colors,pole);e.setPalette(colors,pole);compare(a,e,'palette');}
 for(const tint of [undefined,null,[.3,.8,1],[-0,NaN,Infinity]]){a.setTint(tint);e.setTint(tint);compare(a,e,'tint');}
 for(const from of [-0,0,1,5,NaN])for(const to of [0,1,5,NaN])for(const morph of [-Infinity,-1,-0,0,.001,.5,.999,1,2,Infinity,NaN]){a.setPattern(from,to,morph);e.setPattern(from,to,morph);compare(a,e,'pattern');}
});
pair((a,e)=>{
 const v=voices();for(let i=0;i<16;i++){v.uVoiceOnset[i]=0;v.uVoiceRelease[i]=1;v.uVoiceAmp[i]=.5;v.uVoiceDir[i].set(0,0,1);}
 assert.deepEqual(step(a,e,v,0),[...Array(16).keys(),0,1,2,3],'exact ties keep earliest input slots');
 const directions=a.uniforms.uOrbLightDir.value.map(v=>v.clone());step(a,e,v,4);
 assert.deepEqual(a.uniforms.uOrbLightDir.value.map(v=>v.toArray()),directions.map(v=>v.toArray()),'empty slots retain their last direction');
 assert.deepEqual(a.uniforms.uOrbLightCol.value.map(v=>v.toArray()),Array.from({length:4},()=>[0,0,0]));
});
// Eligibility, release fade, strict f32 selection threshold, cap and frame clamp.
pair((a,e)=>{
 const v=voices();for(const i of [0,1]){v.uVoiceOnset[i]=0;v.uVoiceRelease[i]=1;v.uVoiceDir[i].set(0,0,1);}
 v.uVoiceAmp[0]=.3;v.uVoiceAmp[1]=.3+1e-10;
 assert.deepEqual(step(a,e,v,0),[0,1,0,1],'f32-rounded energies tie even when the second f64 energy is higher');
 v.uVoiceAmp[0]=.002/1.38;v.uVoiceAmp[1]=0;
 assert.deepEqual(step(a,e,v,0),[0,0],'f32-rounded 0.002 energy is just above the strict light threshold');
});
for(const age of [-1,-Number.EPSILON,-0,0,1,1.5,3.2,3.200000000000001,Infinity,NaN])pair((a,e)=>{
 const v=voices();for(let i=0;i<16;i++){v.uVoiceOnset[i]=0;v.uVoiceRelease[i]=i%2?.5:Infinity;v.uVoiceAmp[i]=[0,-0,-1,NaN,Infinity,.002/1.38,.002,.25,1][i%9];v.uVoiceDir[i].set(i%3-1,(i%5-2)/2,(i%7-3)/3);}
 for(const dt of [-1,-0,0,.001,.05,.5,NaN])step(a,e,v,age,dt,.13,-.27);
});
// Color callbacks may change later voice values/theme state. Read each input
// only when reached; selected directions are read after their color callback.
pair((a,e)=>{
 const v=voices();v.uVoiceOnset[0]=0;v.uVoiceAmp[0]=.4;v.uVoiceRelease[0]=1;
 step(a,e,v,.4,.016,.2,.1,(orb,values,calls,i)=>{
  if(calls.length===1){values.uVoiceOnset[3]=0;values.uVoiceAmp[3]=.9;values.uVoiceRelease[3]=1;orb.setTint([.4,.8,.1]);}
  if(calls.length>2)values.uVoiceDir[i].set(.1,.2,.3);
 });
});
// Real shared voice-bank input, including wrapped slots and old-key releases.
{
 const bank=createRustConstellationVoicesBackend(core)(),bands=Array(16).fill(0),v=voices();
 for(const name of ['uVoiceFootprint','uVoiceSwirl','uVoiceOnsetEase','uVoiceReleaseEase'])v[name]=Array(16).fill(0);
 v.uVoiceShellSpin=Array.from({length:16},()=>new T.Vector3());
 try{pair((a,e)=>{
  for(let i=0;i<24;i++){bank.noteOn(40+i,.2+(i%7)/10,i*.05,.2,{x:0,y:0,z:0});bank.writeTo(v,bands);step(a,e,v,i*.05,.016,.2,.1);}
  for(let i=0;i<24;i++){bank.noteOff(40+i,1.3+i*.02);bank.writeTo(v,bands);step(a,e,v,1.3+i*.02,.016,.3,.2);}
  for(let i=0;i<180;i++)step(a,e,v,1.8+i/60,1/60,.3+i*.01,.2);
 });}finally{bank.dispose();}
}
let seed=0x1ac04b;const random=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/4294967296);
for(let trace=0;trace<12;trace++)pair((a,e)=>{
 const v=voices();
 for(let frame=0;frame<180;frame++){
  const time=frame/48,i=Math.floor(random()*16);
  if(random()<.6){v.uVoiceOnset[i]=time;v.uVoiceRelease[i]=time+random()*2;v.uVoiceAmp[i]=random();v.uVoiceDir[i].set(random()*2-1,random()*2-1,random()*2-1).normalize();v.uWaveWidth[i]=.05+random()*.5;v.uWaveSpeed[i]=.4+random()*3;v.uWaveAmp[i]=random()*.2;}
  step(a,e,v,time,random()*.08,random()*6-3,random()*.8-.4);
 }
});
// Callback failure preserves committed visible fields; next frame can recover.
for(const failureAt of [1,3,5])pair((a,e)=>{
 const v=voices();for(let i=0;i<4;i++){v.uVoiceOnset[i]=0;v.uVoiceRelease[i]=1;v.uVoiceAmp[i]=1;}
 for(const orb of [e,a]){let n=0;assert.throws(()=>orb.step(.1,.016,.5,.2,v,i=>{if(++n===failureAt)throw Error('color failed');return palette[i];}),/color failed/);}
 compare(a,e,'failed color partial frame');step(a,e,v,.2);
});
// Host memory growth during a color read cannot leave a detached output view.
pair((a,e)=>{const v=voices();v.uVoiceOnset[0]=0;v.uVoiceRelease[0]=1;v.uVoiceAmp[0]=.8;let grown=false;
 const colors=i=>{if(!grown){grown=true;core.memory.grow(1);}return palette[i];};
 e.step(.1,.016,0,0,v,i=>palette[i]);a.step(.1,.016,0,0,v,colors);compare(a,e,'memory growth');
});
{
 const orb=backend.create(T.Vector3),v=voices();v.uVoiceOnset[0]=0;v.uVoiceRelease[0]=1;v.uVoiceAmp[0]=1;
 orb.step(0,.016,0,0,v,()=>{orb.dispose();return[1,1,1];});assert.equal(core.note_orb_light_live(),0);orb.dispose();assert.throws(()=>orb.step(0,0,0,0,v,()=>[]),/disposed/);
}
for(const values of [[400,200,100,1],[1440,900,330,2.6],[390,844,160,2.6],[0,0,0,0],[1,0,1,2],[1,1,-0,1],[Infinity,2,1,3],[1,NaN,1,1]]){
 const calls=[];const camera=()=>({aspect:0,fov:0,updateProjectionMatrix(){calls.push([this.aspect,this.fov]);}}),a=camera(),e=camera();
 fitReference(e,...values);backend.fitCamera(a,...values);near(a.aspect,e.aspect,'camera aspect');near(a.fov,e.fov,'camera fov');assert.equal(calls.length,2);comparisons++;
}
assert.equal(core.note_orb_light_live(),0);
console.log('PASS Rust orb light: '+comparisons+' uniform/state/camera comparisons; maximum f64 difference '+maximumError+' (limit 2e-11), color ordering, stable identities and native cleanup');
