const assert=require('node:assert/strict');
const fs=require('node:fs');
for(const name of ['duck-v2','beach-ball']){
 const mesh=JSON.parse(fs.readFileSync(`assets/ducks/${name}-mesh.json`));
 assert.equal(mesh.vertices.length%10,0);assert.equal(mesh.indices.length%3,0);
 assert(mesh.vertices.every(Number.isFinite));
 const count=mesh.vertices.length/10;assert(count<65536);
 assert(mesh.indices.every(i=>Number.isInteger(i)&&i>=0&&i<count));
 // The inflatable's body must face outward, including at panel boundaries.
 if(name==='beach-ball'){
  // First 120 × 60 quads are the spherical panel body; valves are separate closed meshes.
  for(let i=0;i<120*60*2*3;i+=3){
   const ids=mesh.indices.slice(i,i+3).map(v=>v*10);
   const p=ids.map(v=>mesh.vertices.slice(v,v+3));
   const a=p[1].map((v,k)=>v-p[0][k]),b=p[2].map((v,k)=>v-p[0][k]);
   const n=[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
   const center=[p[0][0],p[0][1],p[0][2]-.70];
   assert(n.reduce((sum,v,k)=>sum+v*center[k],0)>=-1e-8,'Inverted beach-ball face');
  }
 }
 console.log(name,count,'vertices: valid');
}
