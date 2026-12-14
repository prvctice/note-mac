import * as T from './vendor/three.module.js';
import {spring} from './waves.js?v=rotational-drift';

/** The water a badge floats on: Pool's Waves, or a host's stub of the members used here. */
export interface LogoWaves {
 currents: {sampleX(x: number, z: number): number; sampleZ(x: number, z: number): number};
 sample(x: number, z: number): number;
}

// A small floating metal badge, drawn from assets/note-logo.svg's outlines.
export function createFloatingLogo(scene: T.Object3D,waves: LogoWaves,waterMaterial: T.MeshPhysicalMaterial){
 const root=new T.Group();root.position.set(.85,0,.6);root.rotation.y=-.25;scene.add(root);
 const face=new T.Group();face.rotation.x=-Math.PI/2;root.add(face);
 const material=waterMaterial.clone();material.vertexColors=false;material.color.set('#e0e5e5');
 material.metalness=1;material.roughness=.23;material.clearcoat=.28;material.envMapIntensity=1.2;
 material.bumpMap=null;material.roughnessMap=null;
 // Use the same moving-water clipping as the other floating objects.
 material.onBeforeCompile=waterMaterial.onBeforeCompile;
 const scale=.0076;
 function rectangle(path: T.Path,x: number,y: number,w: number,h: number){path.moveTo(x,y);path.lineTo(x+w,y);path.lineTo(x+w,y+h);path.lineTo(x,y+h);path.closePath();}
 const frame=new T.Shape();rectangle(frame,-23.8376,-14.447,47.6752,28.894);
 const hole=new T.Path();rectangle(hole,-19.8376,-10.447,39.6752,20.894);frame.holes.push(hole);
 function add(shape: T.Shape,x: number,y: number,angle: number,lift=0){
  const geometry=new T.ExtrudeGeometry(shape,{depth:4,steps:1,bevelEnabled:true,bevelThickness:.55,bevelSize:.4,bevelSegments:3,curveSegments:48});
  geometry.scale(scale,scale,scale);
  const mesh=new T.Mesh(geometry,material);mesh.rotation.z=angle;
  mesh.position.set((x-32)*scale,(32-y)*scale,-.018+lift);
  mesh.castShadow=mesh.receiveShadow=true;face.add(mesh);
 }
 add(frame,36.0461,38.5865,Math.PI/6);
 const ring=new T.Shape();ring.absellipse(0,0,18.1934,17.9258,0,Math.PI*2,false,0);
 const ringHole=new T.Path();ringHole.absellipse(0,0,14.1934,13.9258,0,Math.PI*2,true,0);ring.holes.push(ringHole);
 // A tiny relief separates the two overlapping metal bands cleanly.
 add(ring,29.7266,27.3745,Math.PI/6,.006);
 // Include the open centers of the outlines in the grab area; never render it.
 const pickTarget=new T.Mesh(new T.BoxGeometry(.52,.1,.52));pickTarget.visible=false;root.add(pickTarget);
 const home={x:root.position.x,z:root.position.z};
 const bob={x:0,v:0},pitch={x:0,v:0},roll={x:0,v:0};
 return {root,pickTarget,anchor(){home.x=root.position.x;home.z=root.position.z;},update(dt: number,grabbed=false){
  const p=root.position,current=waves.currents;
  // Gentle current drift with a soft return keeps the Easter egg in view.
  if(grabbed){home.x=p.x;home.z=p.z;}
  else {
   p.x+=(current.sampleX(p.x,p.z)*.23+(home.x-p.x)*.025)*dt;
   p.z+=(current.sampleZ(p.x,p.z)*.23+(home.z-p.z)*.025)*dt;
  }
  const r=.16,a=waves.sample(p.x-r,p.z),b=waves.sample(p.x+r,p.z),c=waves.sample(p.x,p.z-r),d=waves.sample(p.x,p.z+r);
  p.y=spring(bob,(a+b+c+d)*.25,dt,6);
  root.rotation.x=spring(pitch,T.MathUtils.clamp((d-c)/(2*r),-.18,.18),dt,5);
  root.rotation.z=spring(roll,T.MathUtils.clamp((a-b)/(2*r),-.18,.18),dt,5);
  root.rotation.y+=dt*.018;
 }};
}
