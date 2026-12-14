import assert from 'node:assert/strict';
import {Waves,spring,driftTurn} from './waves.js';
const wave=new Waves(80,14);wave.impulse(0,0,.14,.3);
let maximum=0,late=0;
for(let i=0;i<1800;i++){wave.step(1/60);for(const h of wave.height){assert.ok(Number.isFinite(h));maximum=Math.max(maximum,Math.abs(h));if(i===1799)late=Math.max(late,Math.abs(h));}}
assert.ok(maximum<1,'a single musical impulse remains bounded');assert.ok(late<.02,'waves dissipate after an impulse');
assert.ok(Number.isFinite(wave.sample(-100,100)),'off-screen buoyancy sampling stays finite');
const a={x:0,v:0},b={x:0,v:0};for(let i=0;i<60;i++)spring(a,1,1/60);for(let i=0;i<120;i++)spring(b,1,1/120);assert.ok(Math.abs(a.x-b.x)<1e-10,'buoyancy response does not depend on frame partition');
assert.ok(a.x>0&&a.x<1,'damping approaches the target without overshooting');
console.log(JSON.stringify({passed:true,maximum,settledAmplitude:late,frameIndependentBuoyancy:true}));
const calm=new Waves(80,14),stirred=new Waves(80,14);
calm.impulse(0,0,.12,.4);stirred.impulse(0,0,.12,.4);
stirred.stir(0,0,.18,0);
for(let i=0;i<45;i++){calm.step(1/60);stirred.step(1/60);}
assert.ok(stirred.currents.sampleX(0,0)>0,'drag momentum persists after release');
let difference=0;for(let i=0;i<calm.height.length;i++)difference+=Math.abs(calm.height[i]-stirred.height[i]);
assert.ok(difference>.01,'currents change propagation of existing waves');
for(let i=0;i<600;i++)stirred.step(1/60);
assert.ok(stirred.height.every(Number.isFinite),'coupled surface stays finite');
assert.ok(Math.max(...stirred.currents.x.map(Math.abs))<.01,'released current decays');

const turnA={x:2.3,v:0},turnB={x:2.3,v:0};
for(let i=0;i<600;i++)driftTurn(turnA,.04,1/60);
for(let i=0;i<1200;i++)driftTurn(turnB,.04,1/120);
assert.ok(Math.abs(turnA.x-turnB.x)<1e-10,'rotation is independent of frame partition');
assert.ok(turnA.x>2.6,'gentle current produces visible rotation');
const prior=turnA.v;driftTurn(turnA,-10,1/60);
assert.ok(turnA.v>0&&turnA.v<prior,'reversing force brakes before reversing yaw');
for(let i=0;i<3000;i++)driftTurn(turnA,100,.05);
assert.ok(Number.isFinite(turnA.x)&&Math.abs(turnA.v)<=.12,'large disturbances cannot cause a spin');
