import * as T from './vendor/three.module.js';

// Keep the original 50 / 320 spacing throughout the simulated field. Outside
// that field the height texture clamps to its zero boundary, so the flat skirt
// needs just one strip per side, not thousands of identical flat quads.
export function createWaterGeometry(fieldSize: number) {
 const spacing=50/320,halfSteps=Math.ceil((fieldSize/2+spacing)/spacing);
 const axis=[-25];
 for(let i=-halfSteps;i<=halfSteps;i++)axis.push(i*spacing);
 axis.push(25);
 const segments=axis.length-1,geometry=new T.PlaneGeometry(50,50,segments,segments);
 const positions=geometry.attributes.position;
 for(let y=0;y<axis.length;y++)for(let x=0;x<axis.length;x++)positions.setXYZ(y*axis.length+x,axis[x],-axis[y],0);
 positions.needsUpdate=true;
 geometry.computeBoundingBox();geometry.computeBoundingSphere();
 return geometry;
}
