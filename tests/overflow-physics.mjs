import assert from 'node:assert/strict';
import {createCushion,stepRoll} from '../scenes/overflow/overflow-physics.js';
const cushion=createCushion();
assert.equal(cushion.height(0,0),0);assert(cushion.height(12,0)>-1,'broad shallow profile');
cushion.hit(0,0,1);assert(cushion.height(0,0)<-.2,'landing compresses cushion');
cushion.update(.35);assert(cushion.height(0,0)>0,'damped spring rebounds');
cushion.update(3);assert.equal(cushion.height(0,0),0,'surface settles');
for(const side of [-1,1]){
 const body={x:side*3,z:0,vx:side*1.1,vz:.25,side,angle:0};
 for(let i=0;i<360;i++)stepRoll(body,1/60,cushion.height);
 assert(Math.abs(body.x)>24,'old characters roll beyond the mound');assert(body.angle>10);
 assert(Object.values(body).every(Number.isFinite));
}
console.log('PASS shallow cushion compression/rebound and finite downhill rolling exits');
