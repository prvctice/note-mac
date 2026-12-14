import assert from 'node:assert/strict';
import {createWaterGeometry} from './water-geometry.js';

const geometry=createWaterGeometry(14),p=geometry.attributes.position,index=geometry.index;
assert.equal(index.count/3,17672);
assert.deepEqual(geometry.boundingBox.min.toArray(),[-25,-25,0]);
assert.deepEqual(geometry.boundingBox.max.toArray(),[25,25,0]);
// Every original vertex in the ripple field survives at exactly its old location.
const vertices=new Set();
for(let i=0;i<p.count;i++)vertices.add(`${p.getX(i)},${p.getY(i)}`);
for(let y=-45;y<=45;y++)for(let x=-45;x<=45;x++)assert(vertices.has(`${x*50/320},${y*50/320}`));
// Same winding, no holes or overlapping skirt faces: total area is still 50².
let area=0;
for(let i=0;i<index.count;i+=3){
 const a=index.getX(i),b=index.getX(i+1),c=index.getX(i+2);
 const twice=(p.getX(b)-p.getX(a))*(p.getY(c)-p.getY(a))-(p.getY(b)-p.getY(a))*(p.getX(c)-p.getX(a));
 assert(twice>0);area+=twice/2;
}
assert.equal(area,2500);
geometry.dispose();
console.log('Water geometry: original ripple lattice, flat skirt coverage, and winding passed');
