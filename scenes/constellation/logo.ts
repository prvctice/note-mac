import * as T from '../shared-pool/vendor/three.module.js';
import {createFloatingLogo} from '../shared-pool/logo.js';
import {orbLightGLSL} from './orb-light.js';
import type {OrbLight} from './orb-light.js';

// The NOTE badge at the globe's true centre, recast for this CRT light
// world. The outlines and their placement come from the shared Pool/
// Aquarium factory (untouched); this wrapper rebuilds each extrusion ONCE
// from the same outer outlines with bolder bands, a deeper body and rounded
// shoulders (the factory's thin band and hairline bevel read as wire at
// this size), swaps in its own shader, and drives its own slow drift.
//
// Look: polished dark metal lit ONLY by the orb (see orb-light.js). Flat
// faces hold a blurred, coloured mirror of the globe in front of them; the
// rounded shoulders and side walls catch the brighter latitudes -- pole
// colour on the upper and lower edges, band colours round the sides -- with
// the current pattern's line structure sliding through the sheen as the
// globe turns, and every played note washing over it in its own colour.
/** A node under the badge's face: one of the factory's extrusions (ExtrudeGeometry keeps its `parameters`), or a group. */
type BadgeNode=T.Mesh<T.BufferGeometry&{parameters?:{shapes?:T.Shape|T.Shape[]}},T.Material>|(T.Object3D&{isMesh?:undefined});

const BAND=7.0;   // band width in outline units (the factory's is 4)
const DEPTH=9.0;  // extrusion depth (factory: 4)
const EXTENT=0.19; // largest dimension, in globe radii
const vertexShader=`
varying vec3 vW,vN;
void main(){
 vec4 w=modelMatrix*vec4(position,1.0);
 vW=w.xyz;
 vN=mat3(modelMatrix)*normal;
 gl_Position=projectionMatrix*viewMatrix*w;
}`;
const fragmentShader=`
precision highp float;
varying vec3 vW,vN;
${orbLightGLSL}
const float ENV_R=0.13;
void main(){
 // (Guarded: a degenerate bevel sliver's zero normal would otherwise make
 // a NaN that smears through the persistence buffer.)
 float nl=length(vN);
 vec3 N=nl>1e-6?vN/nl:vec3(0.0,0.0,1.0);
 if(!gl_FrontFacing)N=-N;
 vec3 V=normalize(cameraPosition-vW);
 vec3 R=reflect(-V,N);
 // Parallax against a deliberately CLOSE sphere (radius ENV_R, just
 // outside the badge) rather than the real unit globe: an exaggerated
 // nearby-environment reflection, so each face sweeps through the globe's
 // latitudes -- pole colour at its top and bottom, the bands between --
 // instead of mirroring only the equator straight ahead.
 float b=dot(vW,R),c=dot(vW,vW)-ENV_R*ENV_R;
 vec3 hit=normalize(vW+R*(-b+sqrt(max(b*b-c,0.0))));
 float ndv=clamp(dot(N,V),0.0,1.0);
 float shoulder=smoothstep(0.985,0.55,ndv);
 float fres=pow(max(1.0-ndv,1e-4),3.0);
 vec3 metal=vec3(0.75)+uOrbTint*0.18;
 vec3 face=orbEnv(hit,0.25)*0.30;
 vec3 edge=orbEnv(hit,1.0)*(0.95*shoulder+0.6*fres);
 vec3 col=(face+edge)*metal;
 // Note pulse: the whole badge takes on the played notes' colour, strongest
 // on the shoulders.
 col+=uOrbPulse*(0.15+0.50*shoulder);
 col+=uOrbTint*0.012;
 gl_FragColor=vec4(orbSoftCap(col,0.85),1.0);
}`;

export function createConstellationLogo(scene:T.Scene,orb:OrbLight){
 // The factory expects Pool's water: stub the waves (its own update() is
 // never called -- motion is driven here) and give it a throwaway material,
 // replaced below.
 const waves={currents:{sampleX:()=>0,sampleZ:()=>0},sample:()=>0};
 const stand=new T.MeshPhysicalMaterial();
 const badge=createFloatingLogo(scene,waves,stand);
 badge.pickTarget.visible=false;
 const face=badge.root.children[0];
 face.rotation.x=0; // confront the camera (the factory lays it flat on water)
 const material=new T.ShaderMaterial({uniforms:orb.uniforms,vertexShader,fragmentShader,depthTest:true,depthWrite:true});
 let cloned=null as T.Material|null;
 face.traverse((mesh:BadgeNode)=>{
  if(!mesh.isMesh)return;
  const g=mesh.geometry,p=g.parameters;
  if(p&&p.shapes){
   const src=Array.isArray(p.shapes)?p.shapes[0]:p.shapes;
   const box=new T.Box2().setFromPoints(src.getPoints());
   const cx=(box.min.x+box.max.x)/2,cy=(box.min.y+box.max.y)/2;
   const rx=(box.max.x-box.min.x)/2,ry=(box.max.y-box.min.y)/2;
   const shape=new T.Shape(),hole=new T.Path();
   if(src.curves.some((k:T.Curve<T.Vector2>&{isEllipseCurve?:true})=>k.isEllipseCurve)){
    shape.absellipse(cx,cy,rx,ry,0,Math.PI*2,false,0);
    hole.absellipse(cx,cy,rx-BAND,ry-BAND,0,Math.PI*2,true,0);
   } else {
    shape.moveTo(cx-rx,cy-ry);shape.lineTo(cx+rx,cy-ry);shape.lineTo(cx+rx,cy+ry);shape.lineTo(cx-rx,cy+ry);shape.closePath();
    hole.moveTo(cx-rx+BAND,cy-ry+BAND);hole.lineTo(cx+rx-BAND,cy-ry+BAND);hole.lineTo(cx+rx-BAND,cy+ry-BAND);hole.lineTo(cx-rx+BAND,cy+ry-BAND);hole.closePath();
   }
   shape.holes.push(hole);
   // Rounded shoulders pulled INSIDE the outline (bevelOffset), so the
   // silhouette keeps the badge's proportions.
   const bold=new T.ExtrudeGeometry(shape,{depth:DEPTH,steps:1,curveSegments:48,bevelEnabled:true,bevelThickness:2.0,bevelSize:1.9,bevelOffset:-1.9,bevelSegments:5});
   const sc=.0076;bold.scale(sc,sc,sc);
   mesh.geometry=bold;g.dispose();
  }
  cloned=mesh.material;mesh.material=material;
 });
 if(cloned)cloned.dispose();
 stand.dispose();
 // Centre the outlines on the root so it floats and turns about its own
 // middle, at the globe's true centre.
 const box=new T.Box3().setFromObject(face);
 const centre=box.getCenter(new T.Vector3()),size=box.getSize(new T.Vector3());
 face.position.sub(centre);
 badge.root.scale.setScalar(EXTENT/Math.max(size.x,size.y));
 badge.root.rotation.order='YXZ';

 // Weightless drift: a steady turn about its own vertical (about twenty
 // seconds per revolution, independent of the globe's yaw) while it tips
 // and rolls on slower, unrelated periods, and wanders a slow loop around
 // the globe's centre, like something adrift in space. The stadium wave's
 // crest still gives it a soft nod/lift as it passes the front.
 function step(time:number){
  const s=orb.state,root=badge.root;
  root.position.set(
   Math.sin(time*0.21)*0.045,
   Math.sin(time*0.27+0.7)*0.028+Math.sin(time*0.53)*0.006+s.nod*0.012,
   Math.cos(time*0.21)*0.035);
  root.rotation.y=time*0.31+0.15*Math.sin(time*0.23+1.0)+s.turn*0.07;
  root.rotation.x=0.36*Math.sin(time*0.17+1.1)-s.nod*0.09;
  root.rotation.z=0.22*Math.sin(time*0.11+2.4);
 }
 return {root:badge.root,step,dispose(){
  face.traverse((o:BadgeNode)=>{if(o.isMesh)o.geometry.dispose();});
  badge.pickTarget.geometry.dispose();(badge.pickTarget.material as T.Material).dispose();
  material.dispose();scene.remove(badge.root);
 }};
}
