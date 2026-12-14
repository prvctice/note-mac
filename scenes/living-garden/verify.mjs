import assert from 'node:assert/strict';
import * as T from '../shared-pool/vendor/three.module.js';
import {createGarden} from './botany.js';
import {createRain} from './rain.js';
globalThis.devicePixelRatio=1;
// Seed the shower for a repeatable geometry / simulation regression check.
let seed=187;
Math.random=()=>{seed=(1664525*seed+1013904223)>>>0;return seed/4294967296;};
const scene=new T.Scene(),garden=createGarden(scene),rain=createRain(scene,garden);
const initialScale=garden.flowers.map(f=>f.root.scale.x);
let maximumDeflection=0;
for(let i=0;i<1200;i++) {
  garden.step(1/120,i/120,.4,0);rain.step(1/120,i/120,.85,.4);
  maximumDeflection=Math.max(maximumDeflection,...garden.petals.map(p=>Math.abs(p.deflection)));
}
assert(rain.totalImpacts>100,'Rain must intersect modeled petal surfaces.');
assert(maximumDeflection>.015,'Impacts must actually bend petals.');
assert(maximumDeflection<=.22,'Petal springs must stay bounded.');
const hits=rain.totalImpacts;
for(let i=0;i<600;i++){garden.step(1/120,10+i/120,0,0);rain.step(1/120,10+i/120,0,0);}
assert.equal(rain.totalImpacts,hits,'Turning rain off must stop new strikes.');
assert(Math.max(...garden.petals.map(p=>Math.abs(p.deflection)))<.001,'Petals must recover after the shower.');
assert.deepEqual(garden.flowers.map(f=>f.root.scale.x),initialScale,'Established flowers must not shrink or respawn.');
const before=garden.petals.map(p=>p.deflection);
garden.step(0,15,0,0);rain.step(0,15,.85,0);
assert.deepEqual(garden.petals.map(p=>p.deflection),before,'Pause must freeze spring motion.');
assert.equal(rain.totalImpacts,hits,'Pause must stop collisions.');
for(const p of garden.petals)assert(p.mesh.matrixWorld.elements.every(Number.isFinite));
console.log(JSON.stringify({impacts:hits,maxDeflection:maximumDeflection,flowers:garden.flowers.length,petals:garden.petals.length,result:'passed'}));

// Notes are finite showers even when continuous rain is completely off.
const noteScene=new T.Scene(),noteGarden=createGarden(noteScene),noteRain=createRain(noteScene,noteGarden);
for(let i=0;i<120;i++){noteGarden.step(1/120,i/120,.4,0);noteRain.step(1/120,i/120,0,.4);}
assert.equal(noteRain.totalImpacts,0,'The resting garden must be dry.');
assert.equal(noteRain.impactEnergy,0,'No iridescent mist without a petal strike.');
for(const flower of noteGarden.flowers.slice(0,3))noteRain.shower(flower.center.x,flower.center.z,flower.center.y,.8);
assert(noteRain.activeNotes>70,'A chord must keep multiple showers alive at once.');
let maximumAtmosphere=0;
for(let i=0;i<960;i++){
  noteGarden.step(1/120,1+i/120,.4,0);noteRain.step(1/120,1+i/120,0,.4);
  maximumAtmosphere=Math.max(maximumAtmosphere,noteRain.impactEnergy);
}
assert(noteRain.totalImpacts>20,'Notes must strike real petal surfaces without ambient rain.');
assert(maximumAtmosphere>0,'Petal impacts must create the shared atmosphere.');
assert.equal(noteRain.activeNotes,0,'Note showers must finish rather than loop.');
assert(noteRain.impactEnergy<.015,'Impact shimmer must fade back toward the ambient atmosphere.');
const finalHits=noteRain.totalImpacts;
for(let i=0;i<120;i++)noteRain.step(1/120,9+i/120,0,.4);
assert.equal(noteRain.totalImpacts,finalHits,'Rain must stay silent after the notes end.');
console.log(JSON.stringify({noteImpacts:finalHits,maximumAtmosphere,finiteNoteShowers:'passed'}));

// The visual attack must not wait for rain to reach a flower.
const {createMusicalResponse}=await import('./response.js');
const musical=createMusicalResponse();
assert.equal(musical.step(0).energy,0);
musical.press('a',60,.8,.3,.6);
const attack=musical.step(1/120);
assert(attack.energy>.75,'A note must produce an immediate visible attack.');
assert.equal(attack.waves.length,1);
for(let i=0;i<600;i++)musical.step(1/120);
assert(musical.step(0).energy>.2,'A held note must sustain visible movement.');
musical.release('a');
for(let i=0;i<600;i++)musical.step(1/120);
assert(musical.step(0).energy<.001,'Released notes must return to a quiet resting image.');
for(let i=0;i<20;i++)musical.press(i,60+i,.8,.5,.5);
assert.equal(musical.step(0).waves.length,8,'Dense playing must keep a bounded wave pool.');
assert(musical.step(0).energy<=1);
musical.releaseAll();
for(let i=0;i<600;i++)musical.step(1/120);
assert.equal(musical.step(0).energy,0);
console.log('Immediate attack, hold, release, and bounded chord response passed.');

const {createLensRain}=await import('./lens.js');
const lens=createLensRain();
const initialLens=lens.step(0,0).map(d=>({...d}));
for(let i=1;i<=1200;i++){
  const drops=lens.step(1/60,i/60,.4);
  assert.equal(drops.length,12);
  assert(drops.every(d=>[d.x,d.y,d.r,d.speed,d.age].every(Number.isFinite)));
  assert(drops.every(d=>d.y>=-.15&&d.y<=1.4&&d.r>0&&d.r<.09));
}
assert(lens.trails.some(t=>t.width>0&&t.age<t.life),'Connected drainage paths retain water.');
assert(new Set(lens.step(0,20).map(d=>d.kind)).size>1,'Lens water retains multiple behaviors.');
const lensState=lens.step(0,20).map(d=>({...d}));
assert.deepEqual(lens.step(0,20),lensState,'Pausing must freeze lens water.');
assert.notDeepEqual(lensState,initialLens,'Lens droplets must actually move.');
console.log('Lens water motion, recycling, bounds, and pause passed.');

const bass=createMusicalResponse(),treble=createMusicalResponse(),mixed=createMusicalResponse();
bass.press('bass',48,.8);treble.press('treble',84,.8);
assert(bass.step(0).voices[0]>.7&&bass.step(0).voices[2]===0);
assert(treble.step(0).voices[2]>.7&&treble.step(0).voices[0]===0);
mixed.press('bass',48,.8);mixed.press('treble',84,.8);
assert(mixed.step(0).voices[0]>.4&&mixed.step(0).voices[2]>.4,'A chord must blend voices rather than let the last note replace them.');
console.log('Distinct bass/treble motion and blended chord voices passed.');

for(const path of lens.paths){
 assert(path.every(n=>Number.isFinite(n.volume)&&n.volume>=0),'Water volume stays finite and positive.');
}
for(let p=0;p<4;p++)for(let i=0;i<7;i++){
 const a=lens.trails[p*8+i],b=lens.trails[p*8+i+1];
 assert.equal(a.x2,b.x);assert.equal(a.y2,b.y);assert.equal(a.width2,b.width);
}
console.log('Window streams remain connected and water volumes bounded.');

const {lensWash}=await import('./lens.js');
assert.equal(lensWash(3),0,'Flowers start with a clear lens.');
assert.equal(lensWash(18),1,'Water reaches the approved full effect.');
assert.equal(lensWash(40),0,'The wash drains back to a clear lens.');
for(let t=0;t<132;t+=.02){
 const v=lensWash(t);assert(v>=0&&v<=1);
 assert(Math.abs(v-lensWash(t+.02))<.01,'Wash transitions stay smooth.');
}
console.log('Clear, wash, and drain pacing passed.');

const {installRustSceneQuality,sceneQualityBackend}=await import('../../src/core/scene-quality.js');
let qualityInstalled=false;try{qualityInstalled=sceneQualityBackend()==='rust';}catch{}
if(!qualityInstalled){
 const {readFileSync}=await import('node:fs');
 const {createRustSceneQualityBackend}=await import('../../src/core/rust-scene-quality.js');
 const {instance}=await WebAssembly.instantiate(readFileSync(new URL('../../assets/wasm/note_core.wasm',import.meta.url)));
 installRustSceneQuality(createRustSceneQualityBackend(instance.exports));
}
const {createQuality}=await import('./quality.js');
const quality=createQuality(1.25);
try{
for(let i=0;i<600;i++)quality.step(1/25);
assert.equal(quality.ratio,.65,'Sustained overload reaches the bounded low quality tier.');
const low=quality.ratio;
for(let i=0;i<120;i++)quality.step(1/90);
assert.equal(quality.ratio,low,'A short fast burst cannot cause quality oscillation.');
for(let i=0;i<6000;i++)quality.step(1/90);
assert.equal(quality.ratio,1.25,'Sustained headroom restores visual quality.');
quality.step(5);assert.equal(quality.ratio,1.25,'Background-tab stalls do not lower quality.');
console.log('Adaptive quality overload, recovery, and stall handling passed.');
}finally{quality.dispose?.();}

// Every shape must receive its own note shower, including lower and narrow blooms.
const coverageScene=new T.Scene(),coverageGarden=createGarden(coverageScene),coverageRain=createRain(coverageScene,coverageGarden);
let coverageTime=0;
for(const flower of coverageGarden.flowers){
 const before=coverageRain.flowerImpacts[flower.id];
 coverageRain.shower(flower.center.x,flower.center.z,flower.center.y,.8,flower);
 for(let frame=0;frame<120;frame++){
  coverageTime+=1/120;coverageGarden.step(1/120,coverageTime,.75,0);coverageRain.step(1/120,coverageTime,0,.75);
 }
 assert(coverageRain.flowerImpacts[flower.id]>before,`Flower ${flower.id} must receive its own shower.`);
}
console.log('All 17 flowers receive physical note impacts:',coverageRain.flowerImpacts);

// The material study is restricted to three flowers; contact light is transient.
assert.deepEqual(garden.flowers.filter(f=>f.focal).map(f=>f.id),[0,1,12]);
assert(garden.petals.filter(p=>!p.flower.focal).every(p=>p.mesh.material.uniforms.focal.value===0));
const studied=coverageGarden.petals.filter(p=>p.flower.focal);
assert(studied.some(p=>p.contactAge<10),'The study flowers received real rain contacts.');
for(let i=0;i<720;i++)coverageGarden.step(1/120,coverageTime+i/120,0,0);
assert(studied.every(p=>p.mesh.material.uniforms.contact.value<.001),'Contact light fades away.');
assert(coverageGarden.flowers.filter(f=>f.focal).every(f=>Math.abs(f.stemDeflection)<.001),'Stem motion settles after petals.');
console.log('Three-flower scope, contact-light decay and stem recovery passed.');
