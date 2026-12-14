import assert from 'node:assert/strict';
import {createPerformanceLights} from '../scenes/aquarium/performance.js';
const lights=createPerformanceLights();
const advance=(seconds,aspect=1.5)=>{for(let i=0;i<seconds*120;i++)lights.step(1/120,aspect,.65);};
const sources=()=>lights.uniforms.neonSources.value;
const amplitudes=()=>sources().map(s=>s.z);
lights.noteOn(60,.85,.5,.5);advance(.15);
assert(lights.level>0&&lights.level<.85,'notes must ease into light, not jump to peak');
advance(5);assert(lights.level>.5,'a held chord must remain illuminated');
lights.noteOff(60);const before=lights.level;advance(.05);assert(lights.level>0&&lights.level<before,'release must decay without a hard cut');
advance(15);assert(lights.level<.001,'released light must settle back to darkness');
lights.reset();
for(let n=60;n<64;n++)lights.noteOn(n,.8,.5,.5);
advance(1);assert.equal(amplitudes().filter(v=>v>.1).length,4,'a four-note chord must keep four lights');
lights.noteOn(72,.9,.5,.5);lights.noteOff(60);advance(.5);
assert.equal(amplitudes().filter(v=>v>.2).length,4,'releasing a stolen voice must not extinguish its replacement');
for(let n=61;n<=72;n++)lights.noteOff(n);advance(15);assert(lights.level<.001);
for(let i=0;i<3600;i++){
  const note=36+(i%64);if(i%3===0)lights.noteOn(note,.2+(i%9)*.09,(i%11)/10,(i%7)/6);
  if(i%2===0)lights.noteOff(note);lights.step(1/60,i<1800?1.7:.6,.9);
  assert.equal(sources().length,4);for(const s of sources())assert([s.x,s.y,s.z,s.w].every(Number.isFinite));
}
lights.reset();assert.equal(lights.level,0);assert(amplitudes().every(v=>v===0));
console.log('PASS Aquarium musical lights: attack, held chords, smooth release, voice stealing, bounded polyphony, resize and reset.');
// Opal sources seep in and retain a film-like afterglow without stuck lights.
const opal=createPerformanceLights();
const stepOpal=seconds=>{for(let i=0;i<seconds*120;i++)opal.step(1/120,1.5,.65,true);};
opal.noteOn(60,.8,.5,.5);stepOpal(.15);
assert(opal.level>0&&opal.level<.3,'Opal must seep in instead of flashing');
stepOpal(3);assert(opal.level>.5,'Opal held notes sustain their light');
opal.noteOff(60);stepOpal(2);assert(opal.level>.15,'Opal leaves a colored afterglow');
stepOpal(24);assert(opal.level<.001,'Opal afterglow settles completely');
opal.reset();assert.equal(opal.level,0);
console.log('PASS Opal: slow attack, sustain, lingering release and complete reset.');
