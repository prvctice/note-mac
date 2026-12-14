import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import * as T from '../scenes/shared-pool/vendor/three.module.js';
import {createFish} from '../scenes/aquarium/fish.js';

const models=JSON.parse(await readFile(new URL('../scenes/aquarium/assets/anatomy.json',import.meta.url),'utf8'));
const originalFetch=globalThis.fetch;
let school;
try {
  globalThis.fetch=async url=>{
    assert.match(String(url),/\/assets\/anatomy\.json$/);
    return {ok:true,json:async()=>models};
  };
  school=createFish(new T.Scene(),new T.Texture());
  await school.ready;
} finally { globalThis.fetch=originalFetch; }

assert.equal(school.fish.length,14);
const previous=[],start=[],box=new T.Box3();
let largestStep=0,nearestGeometry=-Infinity;
for(let frame=0;frame<18000;frame++){
  const aspect=frame<9000?16/9:9/16;
  school.step(frame/60,1/60,aspect,.8,1.5,.18,1.2,1);
  for(const [i,fish] of school.fish.entries()){
    assert.ok(fish.position.toArray().every(Number.isFinite),'Swimming positions stay finite');
    if(previous[i]&&frame!==9000)largestStep=Math.max(largestStep,fish.position.distanceTo(previous[i]));
    if(!start[i])start[i]=fish.position.clone();
    previous[i]=fish.position.clone();
    if(frame%15===0){box.setFromObject(fish.mesh);nearestGeometry=Math.max(nearestGeometry,box.max.z);}
  }
}
assert.ok(largestStep<.04,`A turn moved a fish too abruptly: ${largestStep}`);
assert.ok(nearestGeometry<4.15,`Geometry entered the front pane: ${nearestGeometry}`);
assert.ok(school.fish.every((fish,i)=>fish.position.distanceTo(start[i])>.25),'Each fish follows its own swimming path');
assert.ok(school.fish.some(fish=>Math.abs(fish.pitch)>.4),'The school includes rising or diving fish');
console.log(`Aquarium motion passed: five minutes, landscape/portrait, maximum swim; largest step ${largestStep.toFixed(4)}.`);
