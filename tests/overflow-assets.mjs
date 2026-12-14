import fs from 'node:fs';
import assert from 'node:assert/strict';
import {CAST} from '../scenes/overflow/overflow-scene.js';
for(const c of CAST){
 const b=fs.readFileSync('assets/walk/cast/'+c.id+'.glb'),length=b.readUInt32LE(12),g=JSON.parse(b.subarray(20,20+length));
 const names=g.animations.map(a=>a.name);
 assert.equal(names.length,{human:13,artist:10,business:9,cat:9,strong:10}[c.id],'only this model’s actions may be exported');
 for(const clip of [c.walk,c.idle,c.dance,c.wave,c.fall,...c.recover].filter(Boolean))assert(names.includes(clip),c.id+' missing '+clip);
 for(const a of g.accessors){if(a.componentType!==5126||!a.bufferView&&a.bufferView!==0)continue;
  const view=g.bufferViews[a.bufferView],components={SCALAR:1,VEC2:2,VEC3:3,VEC4:4,MAT4:16}[a.type],offset=28+length+(view.byteOffset||0)+(a.byteOffset||0),stride=view.byteStride||components*4;
  for(let i=0;i<a.count;i++)for(let j=0;j<components;j++)assert(Number.isFinite(b.readFloatLE(offset+i*stride+j*4)),c.id+' non-finite accessor');
 }
 console.log('PASS',c.id,names.length,'mapped animations, finite geometry and weights');
}
