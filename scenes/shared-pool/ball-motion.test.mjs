import assert from 'node:assert/strict';
import {createBallMotion,pushBall,stepBall} from './ball-motion.js';
function run(dt){const m=createBallMotion();pushBall(m,.12,.04,.04,1.482);let x=0,z=0,rx=0,rz=0;for(let i=0;i<Math.round(2/dt);i++){stepBall(m,dt);x+=m.dx;z+=m.dz;rx+=m.rx;rz+=m.rz;}return {x,z,rx,rz,m};}
const a=run(1/60),b=run(1/120);for(const k of ['x','z','rx','rz'])assert(Math.abs(a[k]-b[k])<1e-9,k);
assert(a.x>0&&a.rz<0);assert(a.m.wx/a.m.vz>.85/1.482,'Spin must outlast travel');
const held=createBallMotion();pushBall(held,.2,0,.02,1.482);stepBall(held,.016,true);assert.equal(held.dx,0);assert(held.rz<0);
for(let i=0;i<300;i++)stepBall(held,.016,true,true);assert(Math.abs(held.wz)<1e-15);
console.log('Ball inertia: frame independent, rolls while held, coasts on release, settles when held still.');
