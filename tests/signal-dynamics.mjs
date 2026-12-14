import assert from 'node:assert/strict';
import {shotExposure,noteExposure,createRhythm} from '../scenes/signal/app-scene.js';
for(const fps of [30,60,120]){
 const values=[];
 for(let i=0;i<fps*8;i++){
  const age=i/fps,gain=shotExposure(age,true);values.push(gain);
  assert.equal(shotExposure(age),1,'Initial/fixed footage never blocks note input');
  assert.equal(noteExposure(gain,0),1,'Fresh notes respond at every point of the transition');
  assert.equal(noteExposure(gain,.1),1,'Initial attack is fully visible');
  if(age>1.7)assert.equal(gain,1,'Sensitivity stays fully available after the glimpse');
 }
 const clear=values.filter(v=>v===0).length/fps;
 assert(clear>=.23&&clear<=.28,'The incoming image gets only a quarter-second glimpse');
 assert(values.filter(v=>v>.95).length/fps>7,'The scene remains reactive most of the time');
 assert(Math.max(...values.slice(1).map((v,i)=>Math.abs(v-values[i])))<.21,'Transition fades smoothly');
 assert.equal(noteExposure(0,.3),0,'A released attack yields to the brief glimpse');
}
console.log('PASS immediate key response throughout cuts, quarter-second glimpse, full responsiveness afterward, 30/60/120 fps');

for(const fps of [30,60,120]){
 const r=createRhythm(),peaks=[],troughs=[];
 for(let beat=0;beat<8;beat++){
  r.hit(.55);peaks.push(r.step(1/fps));
  for(let i=1;i<fps*.5;i++)r.step(1/fps);
  troughs.push(r.step(1/fps));
 }
 assert.equal(peaks[3],1.5,'Fourth musical attack reaches full mosh');
 assert.equal(peaks[7],1.5,'Later phrases can reach full mosh again');
 assert(peaks[0]>.6&&peaks[0]<peaks[1]&&peaks[2]<peaks[3],'Accents carry different weights');
 assert(troughs.every(v=>v<.36),'Strength falls between beats');
 const chord=createRhythm();assert(chord.hit(.6));for(let i=0;i<10;i++)assert(!chord.hit(.6),'Simultaneous notes do not count as separate beats');
 const steady=createRhythm();let hits=0;for(let i=0;i<200;i++){hits+=steady.hit(.4,true)?1:0;steady.step(.12);}
 assert.equal(hits,1,'Steady meter updates cannot create artificial beats');
 const song=createRhythm();let accents=0,max=0;
 for(let beat=0;beat<8;beat++)for(const v of [.45,.38,.28,.22]){accents+=song.hit(v,true)?1:0;max=Math.max(max,song.step(.03));for(let i=0;i<3;i++)song.step(.03);}
 assert(accents>=4&&max>1.4,'Quiet rising audio attacks still reach maximum');
 r.reset();assert.equal(r.step(.1),0,'Reset clears rhythmic memory');
}
console.log('PASS rhythmic maximum accents, varied weights, decay, chord grouping, actual audio rises, no constant-meter oscillator');
