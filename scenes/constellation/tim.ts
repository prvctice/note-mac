import * as T from '../shared-pool/vendor/three.module.js';
import {orbLightGLSL,LIGHTS} from './orb-light.js';
import type {OrbLight} from './orb-light.js';

// Tim, small, hovering weightless at the globe's centre. The rigged cast
// model (assets/walk/cast/human.glb, shared with the Dance Floor) is loaded
// lazily and once; the scene keeps rendering while it loads, and a failed
// load simply leaves the centre empty.
//
// Light: ONLY the orb (orb-light.js). His own texture is kept, but lit by
// the band colours around him -- pole colour from above and below, the
// bands wrapping his sides, a rim in the colour of whatever part of the
// globe is behind each edge -- and a tint pulse in the played notes'
// colour. Held a little dark overall so the beads passing in front of him
// stay the brightest thing on screen.
//
// Clips (the exported labels are shuffled; roles verified by eye and in
// overflow-scene.js's CAST table): 'Wave_One_Hand' is a slow arms-out
// sway that reads as floating; 'FunnyDancing_03' is the calm standing idle.
// Tim asked for "just that floating animation": the arms-out drift is his
// only loop (the standing idle is kept as a fallback), and he no longer
// changes pose with notes.
const FLOAT_CLIP='Wave_One_Hand',FALLBACK_CLIP='FunnyDancing_03';
const HEIGHT=0.34; // standing height, in globe radii
/** What GLTFLoader's loadAsync resolves to, as used here (the vendored loader types it only as `unknown`). */
interface GLTFResult{scene:T.Group;animations:T.AnimationClip[]}
/** A node of the cast model: a skinned or plain mesh (glTF materials are MeshStandardMaterial), or a group/bone. */
type CastMaterials=T.MeshStandardMaterial|T.MeshStandardMaterial[];
type CastNode=T.SkinnedMesh<T.BufferGeometry,CastMaterials>|(T.Mesh<T.BufferGeometry,CastMaterials>&{isSkinnedMesh?:undefined})|(T.Object3D&{isMesh?:undefined;isSkinnedMesh?:undefined});

function orbLit(material:T.MeshStandardMaterial){
 material.emissive?.set(0);material.emissiveMap=null;
 material.metalness=0;material.roughness=1;material.envMap=null;
 material.onBeforeCompile=shader=>{
  Object.assign(shader.uniforms,material.userData.orbUniforms);
  shader.vertexShader='varying vec3 vTimWorld;\n'+shader.vertexShader.replace('#include <worldpos_vertex>','#include <worldpos_vertex>\nvTimWorld=(modelMatrix*vec4(transformed,1.0)).xyz;');
  shader.fragmentShader='varying vec3 vTimWorld;\n'+orbLightGLSL+'\n'+shader.fragmentShader.replace('#include <opaque_fragment>',`
   {
    vec3 n=normalize(inverseTransformDirection(normal,viewMatrix));
    vec3 v=normalize(cameraPosition-vTimWorld);
    float ndv=clamp(dot(n,v),0.0,1.0);
    // Key: the orb's average glow (all eight bands), soft and even, so his
    // own texture still reads; pole colour from above and below; a little
    // of the band colour each side of him faces; the note lights.
    vec3 avg=vec3(0.0);
    for(int i=0;i<8;i++)avg+=uOrbBand[i];
    avg*=0.125;
    vec3 g=orbToGlobe(n);
    vec3 irr=avg*0.30
     +uOrbPole*(smoothstep(0.15,1.0,g.y)*0.55+smoothstep(0.15,1.0,-g.y)*0.40)
     +orbBand(abs(g.y))*0.10+vec3(0.02);
    for(int i=0;i<${LIGHTS};i++){float k=max(dot(g,uOrbLightDir[i]),0.0);irr+=uOrbLightCol[i]*(k*0.25+0.05);}
    // Rim: the colour of the globe behind each edge, strongest at grazing.
    float rim=pow(1.0-ndv,2.0);
    vec3 lit=diffuseColor.rgb*irr+orbEnv(normalize(n-v*0.6),0.35)*rim*0.8;
    // Note pulse: only a faint hint of the played notes' colour on his
    // edges (Tim: he "reacts too much to the light").
    lit+=diffuseColor.rgb*uOrbPulse*0.12+uOrbPulse*rim*0.2;
    outgoingLight=orbSoftCap(lit*0.9,0.7);
   }
   #include <opaque_fragment>`);
 };
 material.customProgramCacheKey=()=>'constellation-tim-orb-1';
 material.needsUpdate=true;
}

export function createConstellationTim(scene:T.Scene,orb:OrbLight){
 const root=new T.Group();root.visible=false;root.rotation.order='YXZ';scene.add(root);
 const api={root,ready:false,failed:false,step,dispose};
 let model:T.Group|null=null,mixer:T.AnimationMixer|null=null,idle:T.AnimationAction|null=null,disposed=false;
 const materials=new Set<T.MeshStandardMaterial>();
 (async()=>{
  try{
   const {GLTFLoader}=await import('../../assets/walk/vendor/GLTFLoader.js');
   const gltf=await new GLTFLoader().loadAsync(new URL('../../assets/walk/cast/human.glb',import.meta.url).href) as GLTFResult;
   if(disposed){disposeModel(gltf.scene);return;}
   const idleClip=gltf.animations.find(a=>a.name===FLOAT_CLIP)||gltf.animations.find(a=>a.name===FALLBACK_CLIP);
   if(!idleClip)throw Error('Tim: missing '+FLOAT_CLIP);
   model=gltf.scene;
   model.traverse((o:CastNode)=>{
    if(!o.isMesh)return;
    o.frustumCulled=false;
    for(const m of Array.isArray(o.material)?o.material:[o.material]){
     m.userData.orbUniforms=orb.uniforms;orbLit(m);materials.add(m);
     if(m.map){m.map.generateMipmaps=true;m.map.minFilter=T.LinearMipmapLinearFilter;m.map.anisotropy=4;m.map.needsUpdate=true;}
    }
   });
   // Scale to HEIGHT and centre his body (not his feet) on the globe centre.
   mixer=new T.AnimationMixer(model);
   idle=mixer.clipAction(idleClip);idle.play();
   mixer.update(0);
   const box=new T.Box3().setFromObject(model),h=box.max.y-box.min.y,scale=HEIGHT/h;
   const c=box.getCenter(new T.Vector3());
   model.scale.setScalar(scale);model.position.set(-c.x*scale,-c.y*scale,-c.z*scale);
   root.add(model);
   api.ready=true;
  }catch(e){
   api.failed=true;console.warn('Constellation: Tim failed to load; centre left empty.',e);
  }
 })();
 function disposeModel(m:T.Object3D){
  m.traverse((o:CastNode)=>{
   if(o.isSkinnedMesh)o.skeleton.dispose();
   if(o.isMesh){o.geometry.dispose();for(const mat of Array.isArray(o.material)?o.material:[o.material]){for(const v of Object.values(mat) as Array<T.Texture|{isTexture?:undefined}|null>)if(v&&v.isTexture)v.dispose();mat.dispose();}}
  });
 }
 // Weightless: the floating loop at a slowed, dreamy pace, a slow bob, and a
 // continuous slow turn all the way around (a full revolution every ~24 s)
 // with a gentle drifting tilt, like someone suspended in zero gravity.
 // Notes don't change his pose; only a faint nod as a wave crest passes.
 function step(time:number,dt:number,heldCount:number){
  if(!api.ready)return;
  const s=orb.state;
  mixer!.update(Math.min(Math.max(dt,0),0.05)*0.7);
  root.position.set(Math.sin(time*0.19+0.4)*0.008,Math.sin(time*0.43)*0.014+Math.sin(time*0.27+1.3)*0.007+s.nod*0.008,0);
  root.rotation.y=time*0.26+0.1*Math.sin(time*0.23+0.8);
  root.rotation.x=0.12*Math.sin(time*0.17+0.6)-s.nod*0.04;
  root.rotation.z=0.10*Math.sin(time*0.13+2.1);
 }
 function dispose(){
  disposed=true;
  if(mixer){mixer.stopAllAction();if(model)mixer.uncacheRoot(model);}
  if(model)disposeModel(model);
  scene.remove(root);
 }
 return api;
}
