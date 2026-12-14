import * as T from '../shared-pool/vendor/three.module.js';
import {createFloatingLogo} from '../shared-pool/logo.js';
import {shopLighting} from './shop-light.js?v=opal61';

/** A part of the badge: one of its meshes (the outlines are physical metal; the hidden pick target is not), or a group. */
type BadgePart=(T.Object3D&{isMesh?:undefined})|T.Mesh<T.BufferGeometry,T.MeshPhysicalMaterial|(T.Material&{isMeshPhysicalMaterial?:undefined})>;

// The same beveled metal outlines as Pool, suspended just below the surface.
export function createAquariumLogo(scene:T.Scene){
  let time=0;
  const uniforms={badgeTime:{value:0},badgeEnergy:{value:0},badgeOpal:{value:1}};
  const silver=new T.MeshPhysicalMaterial({color:0xdde5df,metalness:1,roughness:.23});
  silver.onBeforeCompile=shader=>{
    Object.assign(shader.uniforms,uniforms);
    shader.vertexShader='varying vec3 badgeWorld;\n'+shader.vertexShader;
    shader.vertexShader=shader.vertexShader.replace('#include <worldpos_vertex>','#include <worldpos_vertex>\nbadgeWorld=(modelMatrix*vec4(transformed,1.)).xyz;');
    shader.fragmentShader='varying vec3 badgeWorld;uniform float badgeTime,badgeEnergy,badgeOpal;\n'+shopLighting+shader.fragmentShader;
    shader.fragmentShader=shader.fragmentShader.replace('#include <opaque_fragment>',`
      vec3 n=inverseTransformDirection(geometryNormal,viewMatrix);
      vec3 eye=normalize(cameraPosition-badgeWorld);
      vec3 reflected=reflect(-eye,n);
      vec3 street=shopRay(badgeWorld,reflected,badgeTime);
      vec3 left=normalize(vec3(-6.,2.,-3.5)-badgeWorld);
      vec3 right=normalize(vec3(6.,2.2,-4.)-badgeWorld);
      float green=pow(max(0.,dot(n,normalize(left+eye))),12.);
      float gold=pow(max(0.,dot(n,normalize(right+eye))),12.);
      outgoingLight+=badgeOpal*(street*.48+vec3(.16,1.3,.22)*green+vec3(2.4,1.55,.32)*gold*(1.-exp(-badgeEnergy*2.4)));
      #include <opaque_fragment>
    `);
  };
  const waves={currents:{sampleX:()=>0,sampleZ:()=>0},sample:(x:number,z:number)=>Math.sin(time*.65+x*1.1)*.045+Math.cos(time*.47+z)*.035};
  const badge=createFloatingLogo(scene,waves,silver);
  badge.root.traverse((mesh:BadgePart)=>{if(mesh.isMesh && mesh.material.isMeshPhysicalMaterial){mesh.material.envMapIntensity=2.4;mesh.material.roughness=.18;}});
  badge.root.scale.setScalar(2.1);
  badge.root.children[0].rotation.x=-.40;
  const fill=new T.HemisphereLight(0xc9e2dc,0x233b38,1.4);scene.add(fill);
  const highlight=new T.DirectionalLight(0xffe5ad,2.1);highlight.position.set(-2,6,8);scene.add(highlight);
  return {step(t:number,dt:number,aspect:number,energy:number,opal:boolean){
    time=t;badge.update(dt);uniforms.badgeTime.value=t;uniforms.badgeEnergy.value=energy;uniforms.badgeOpal.value=opal?1:0;
    badge.root.position.set(Math.min(1.1,aspect*1.7)+Math.sin(t*.12)*.18,2.25+Math.sin(t*.65)*.055,1.6+Math.sin(t*.17)*.16);
    badge.root.rotation.y=-.26+Math.sin(t*.19)*.22;
    badge.root.rotation.z=.10+Math.sin(t*.27)*.075;
  }};
}
