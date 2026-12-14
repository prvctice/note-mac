// Shared CPU water against the frozen production solver. Every Float32 grid,
// accumulator, public buffer identity and operation result is compared. The
// fixed 2e-6 grid/sample gate permits native transcendental rounding only;
// standalone f64 sampling/springs use 2e-11. No visual or speed claim here.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {NoteWater as reference} from './reference/water.mjs';
import {createRustWaterBackend,readRustWaterCore} from '../scenes/systems/rust-water.js';
const {instance}=await WebAssembly.instantiate(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)));
const core=instance.exports,backend=createRustWaterBackend(core);
assert.equal(WebAssembly.Module.imports(await WebAssembly.compile(readFileSync(new URL('../assets/wasm/note_core.wasm',import.meta.url)))).length,0);
assert.throws(()=>readRustWaterCore({}),/missing/);
assert.throws(()=>readRustWaterCore({...core,note_water_version:()=>99}),/unsupported/);
assert.throws(()=>readRustWaterCore({...core,note_water_max_dimension:()=>1}),/unsupported/);
const facade=await import('../scenes/systems/water.js?water-differential-startup');
const captured=facade.NoteWater;
assert.throws(()=>new captured.Waves(),/not been initialized/);
assert.throws(()=>captured.spring({x:0,v:0},1,.01),/not been initialized/);
assert.throws(()=>facade.installRustWater(reference),/required/);
facade.installRustWater(backend);facade.installRustWater(backend);
const startup=new captured.Waves(8,14);
assert(startup instanceof captured.Waves);assert(startup.currents instanceof captured.Currents);
assert.equal(startup.backend,'rust');assert.equal(startup.currents.backend,'rust');
assert.deepEqual(Object.keys(startup),Object.keys(new reference.Waves(8,14)));
assert.deepEqual(Object.keys(startup.currents),Object.keys(new reference.Currents(14)));
startup.dispose();assert.throws(()=>facade.installRustWater(backend),/already in use/);
assert.equal(core.note_water_live(),0);
const CF=['x','z','nextX','nextZ','pressure','nextPressure','divergence'];
const WF=['height','previous','next','advected','advectedPrevious'];
let comparisons=0,gridValues=0,maximumGridError=0,maximumScalarError=0;
function near(a,e,label,limit=2e-11,grid=false){
 if(Object.is(a,e))return;
 if(a===0&&e===0)assert.fail(label+' signed zero differs');
 if(Number.isFinite(a)&&Number.isFinite(e)){
  const error=Math.abs(a-e);if(grid)maximumGridError=Math.max(maximumGridError,error);else maximumScalarError=Math.max(maximumScalarError,error);
  assert(error<=limit,label+': '+a+' vs '+e+' ('+error+')');
 }else assert.equal(a,e,label);
}
function array(a,e,label){assert.equal(a.length,e.length,label+' length');for(let i=0;i<e.length;i++){near(a[i],e[i],label+'['+i+']',2e-6,true);gridValues++;}}
function currents(a,e,label){assert.equal(a.n,e.n);near(a.size,e.size,label+'.size');for(const key of CF)array(a[key],e[key],label+'.'+key);comparisons++;}
function waves(a,e,label){assert.equal(a.n,e.n);near(a.size,e.size,label+'.size');near(a.accumulator,e.accumulator,label+'.accumulator');for(const key of WF)array(a[key],e[key],label+'.'+key);currents(a.currents,e.currents,label+'.currents');comparisons++;}
function pair(kind,n,size,run){
 const a=kind==='wave'?backend.createWaves(n,size):backend.createCurrents(size,n);
 const e=kind==='wave'?new reference.Waves(n,size):new reference.Currents(size,n);
 try{run(a,e);}finally{a.dispose();assert.equal(core.note_water_live(),0);}
}
let seed=0x347a15;const random=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/4294967296);
function operation(a,e,method,args,label){const expected=e[method](...args),actual=a[method](...args);assert.equal(actual,expected,label+' return');}

// All constructor configurations used by current callers, plus small grids
// that expose boundary cells, mixed-step timing and mutable public storage.
for(const n of [2,3,8,17,56])pair('current',n,14,(a,e)=>{
 const ids=Object.fromEntries(CF.map(key=>[key,a[key]]));
 currents(a,e,'current '+n+' initial');
 for(let step=0;step<40;step++){
  const args=[random()*20-10,random()*20-10,random()*.6-.3,random()*.6-.3,.1+random()*1.2];
  operation(a,e,'push',args,'current push');
  if(step%7===0)for(const key of CF){const index=Math.floor(random()*n*n),v=random()*.02-.01;a[key][index]=e[key][index]=v;}
  operation(a,e,'step',[[0,1/120,1/60,.05,-.001][step%5]],'current step');currents(a,e,'current '+n+' frame '+step);
  for(const [x,z] of [[0,0],[-100,100],[7,-7],[random()*14-7,random()*14-7]]){
   near(a.sampleX(x,z),e.sampleX(x,z),'sampleX',2e-6,true);near(a.sampleZ(x,z),e.sampleZ(x,z),'sampleZ',2e-6,true);
  }
 }
 for(const key of CF)assert.equal(a[key],ids[key],'current fixed array '+key);
});
for(const n of [2,3,12,24,80,160])pair('wave',n,14,(a,e)=>{
 const first=a.height,second=a.next,previous=a.previous,advected=a.advected,child=a.currents;
 const firstE=e.height,secondE=e.next;const frames=n>=80?18:65;
 waves(a,e,'wave '+n+' initial');
 for(let frame=0;frame<frames;frame++){
  if(frame%3===0){const args=[random()*16-8,random()*16-8,random()*.22-.11,.12+random()*.6];operation(a,e,'impulse',args,'impulse');}
  if(frame%4===0)operation(a,e,'stir',[random()*12-6,random()*12-6,random()*.1-.05,random()*.1-.05],'stir');
  if(frame%9===0)for(const key of WF){const index=frame%18===0?0:Math.floor(random()*n*n),v=random()*.015;a[key][index]=e[key][index]=v;}
  if(frame%11===0){a.currents.x[57]=e.currents.x[57]=.2;a.currents.pressure[0]=e.currents.pressure[0]=.2;}
  const dt=[0,1/240,1/120,1/60,.016,.033,.05,.3,-.01][frame%9];
  operation(a,e,'step',[dt],'wave step');waves(a,e,'wave '+n+' frame '+frame);
  assert.equal(a.height===first,e.height===firstE,'height ping-pong identity');
  assert.equal(a.next===second,e.next===secondE,'next ping-pong identity');
  assert.equal(a.previous,previous);assert.equal(a.advected,advected);assert.equal(a.currents,child);
  for(const [x,z] of [[0,0],[-100,100],[7,-7],[random()*14-7,random()*14-7]])near(a.sample(x,z),e.sample(x,z),'height sample',2e-6,true);
 }
});

// Pointer wakes can deposit 64 impulse/current pairs between frames. Copy only
// affected cells, while preserving writes outside that rectangle and at edges.
pair('wave',160,14,(a,e)=>{
 const retained=a.height;
 for(let i=0;i<64;i++){
  a.height[0]=e.height[0]=i/128;a.currents.x[0]=e.currents.x[0]=-i/128;
  const args=[-2+i*.07,.13,.006,.22];operation(a,e,'impulse',args,'pointer impulse');
  operation(a,e,'stir',[args[0],args[1],.01,-.003],'pointer stir');
 }
 assert.equal(a.height,retained);waves(a,e,'64 pointer wake deposits');
 operation(a,e,'step',[1/60],'wake step');waves(a,e,'pointer wake advanced');
 // Impulses occurring after step must change the buffer already held by the
 // renderer, without waiting for a later step to copy or swap it.
 const texture=a.height;const before=texture.slice();operation(a,e,'impulse',[0,0,.14,.3],'post-step impulse');
 assert.equal(a.height,texture);assert(texture.some((v,i)=>v!==before[i]));array(texture,e.height,'post-step texture');
});
for(const radius of [0,-.1,NaN,Infinity,-Infinity])for(const point of [[0,0],[.1,.17],[-100,100]]){
 pair('wave',8,14,(a,e)=>{operation(a,e,'impulse',[...point,.1,radius],'edge impulse');waves(a,e,'radius '+radius+' point '+point);});
 pair('current',8,14,(a,e)=>{operation(a,e,'push',[...point,.2,-.1,radius],'edge push');currents(a,e,'radius '+radius+' point '+point);});
}
for(const dt of [NaN,Infinity,-Infinity,-0,-1,0,1/60,.05,3])pair('wave',8,14,(a,e)=>{
 a.impulse(.1,.2,.1,.8);e.impulse(.1,.2,.1,.8);operation(a,e,'step',[dt],'special dt');waves(a,e,'special dt '+dt);
});
// Public size, accumulator and distinct same-shape replacement arrays remain
// supported. Dimensions and parent-current ownership stay fixed after creation.
pair('wave',12,14,(a,e)=>{
 for(const key of WF){a[key]=new Float32Array(144).fill(.02);e[key]=new Float32Array(144).fill(.02);}
 for(const key of CF){a.currents[key]=new Float32Array(56*56).fill(.01);e.currents[key]=new Float32Array(56*56).fill(.01);}
 a.size=e.size=10;a.currents.size=e.currents.size=9;a.accumulator=e.accumulator=.12;
 operation(a,e,'step',[0],'restored accumulator');waves(a,e,'replacement storage');
});

// Scalar samples never ask for a native grid or transfer a grid. External
// writes are observed immediately, including a retained view after memory growth.
{
 let fields=0;const tracked=createRustWaterBackend({...core,note_water_field(...args){fields++;return core.note_water_field(...args);}});
 const w=tracked.createWaves(8,14),c=w.currents;
 try{
  w.height.fill(.25);c.x.fill(.125);c.z.fill(-.125);const ids=[w.height,w.next,w.previous,c.x,c.z];
  for(let i=0;i<100;i++){assert.equal(w.sample(i-50,0),.25);assert.equal(c.sampleX(i-50,0),.125);assert.equal(c.sampleZ(i-50,0),-.125);}
  assert.equal(fields,0,'scalar samples read four JS cells, not a native grid');
  const buffer=core.memory.buffer;core.memory.grow(1);assert.notEqual(core.memory.buffer,buffer);
  assert.equal(ids[0].byteLength,8*8*4);assert.equal(w.sample(0,0),.25);
  w.impulse(0,0,.1,1);w.stir(0,0,.1,.1);w.step(1/60);
  assert([ids[0],ids[1]].includes(w.height));assert.equal(w.previous,ids[2]);assert.equal(c.x,ids[3]);assert.equal(c.z,ids[4]);
  assert(w.height.every(Number.isFinite));assert.equal(core.note_water_live(),1,'nested currents have no separate owner');
  c.dispose();assert.equal(core.note_water_live(),1,'borrowed dispose cannot free parent');assert(Number.isFinite(w.sample(0,0)));
 }finally{w.dispose();w.dispose();}
 assert.equal(core.note_water_live(),0);assert.throws(()=>c.sampleX(0,0),/disposed/);assert.throws(()=>w.step(.01),/disposed/);
}
for(const n of [2,3,8,56]){
 const a=new Float32Array(n*n);for(let i=0;i<a.length;i++)a[i]=random()*2-1;
 for(const x of [-Infinity,-100,-0,0,.25,n-1,n,Infinity,NaN])for(const y of [-100,0,.73,n,NaN])
  near(backend.sampleGrid(a,n,x,y),reference.sampleGrid(a,n,x,y),'standalone sample',2e-11);
}
for(const kind of ['spring','driftTurn'])for(const dt of [-.1,-0,0,.001,1/120,.05,.5,NaN,Infinity]){
 const a={x:.2,v:-.1},e={...a};
 for(let i=0;i<40;i++){
  const rate=kind==='spring'?.3:Math.sin(i)*.4,damping=kind==='spring'?4:.7;
  near(backend[kind](a,rate,dt,damping),reference[kind](e,rate,dt,damping),kind+' result');
  near(a.x,e.x,kind+' x');near(a.v,e.v,kind+' v');comparisons++;
 }
}
// State callbacks preserve the original order and may overwrite scalar scratch
// with another helper before the first helper finishes committing its velocity.
for(const kind of ['spring','driftTurn'])for(const throws of [false,true]){
 const run=api=>{
  const log=[],data={x:.2,v:.1};let nested=false;
  const state=new Proxy(data,{get(target,key){log.push(['get',key,target[key]]);return target[key];},set(target,key,value){
   log.push(['set',key,value]);target[key]=value;
   if(key==='x'&&!nested){nested=true;api.driftTurn({x:2,v:3},.1,.04);target.v=.7;if(throws)throw Error('position setter');}
   return true;
  }});
  let result,error;try{result=api[kind](state,.3,.02);}catch(e){error=e.message;}
  return {log,data,result,error};
 };
 const e=run(reference),a=run(backend);assert.equal(a.error,e.error);assert.equal(a.log.length,e.log.length);
 a.log.forEach((row,i)=>{assert.deepEqual(row.slice(0,2),e.log[i].slice(0,2));near(row[2],e.log[i][2],'state callback value');});
 near(a.data.x,e.data.x,'state callback x');near(a.data.v,e.data.v,'state callback v');if(!a.error)near(a.result,e.result,'state callback result');comparisons++;
}
// Host storage failure after native allocation frees the owner. This exercises
// each phase of constructing the five wave and seven current mirrors.
for(const failAt of [1,3,4,8,12]){
 const Real=globalThis.Float32Array,failure=Error('host mirror allocation'),before=core.note_water_live();let allocations=0;
 class FailingArray extends Real {constructor(...args){if(++allocations===failAt)throw failure;super(...args);}}
 try{globalThis.Float32Array=FailingArray;assert.throws(()=>backend.createWaves(8,14),e=>e===failure);}
 finally{globalThis.Float32Array=Real;}
 assert.equal(core.note_water_live(),before,'failed mirrors do not retain the native surface');
}
for(const [kind,failAt] of [['current',1],['wave',1],['wave',2]]){
 const original=Object.setPrototypeOf,failure=Error('prototype adaptation');let calls=0;
 try{
  Object.setPrototypeOf=(...args)=>{if(++calls===failAt)throw failure;return original(...args);};
  assert.throws(()=>kind==='wave'?new captured.Waves(8,14):new captured.Currents(14,8),e=>e===failure);
 }finally{Object.setPrototypeOf=original;}
 assert.equal(core.note_water_live(),0,'failed facade prototype adaptation frees its owner');
}
for(const [n,size] of [[0,14],[1,14],[-1,14],[2.5,14],[core.note_water_max_dimension()+1,14],[Infinity,14],[8,0],[8,NaN]]){
 assert.throws(()=>backend.createWaves(n,size),/supported grid/);assert.equal(core.note_water_new(1,n,size),0);assert.equal(core.note_water_live(),0);
}
for(let i=0;i<50;i++){
 const a=backend.createCurrents(14,8),b=backend.createWaves(8,14);a.push(0,0,.2,0);b.stir(0,0,.02,.01);
 assert.equal(core.note_water_live(),2);a.dispose();a.dispose();assert.equal(core.note_water_live(),1);b.dispose();assert.equal(core.note_water_live(),0);
}
console.log(JSON.stringify({passed:true,comparisons,gridValues,maximumGridError,maximumScalarError,retainedOwners:core.note_water_live()}));
