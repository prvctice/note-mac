import * as T from './vendor/three.module.js';
import type {Waves} from '../systems/water.js';

/** A held note as the app's activeNotes map holds it (pitch -> note): its velocity and screen position, 0..1. */
export interface BeamNote { vel: number; x: number; y: number }
type GlowMaterial = T.ShaderMaterial<{strength: {value: number}}>;
/** One reusable beam: core, glow and impact meshes, the note it shows (midi), and its envelope. width is set when it is first held. */
interface BeamSlot {
 root: T.Group; core: T.Mesh<T.CylinderGeometry, T.MeshBasicMaterial>; glow: T.Mesh<T.CylinderGeometry, GlowMaterial>; impact: T.Mesh<T.PlaneGeometry, GlowMaterial>;
 midi: number | null; level: number; clock: number; held: boolean; width: number; velocity?: number;
}

// Reusable columns extend far above the camera; notes control their lifetime.
export function createPoolBeams(scene: T.Object3D,waves: Waves){
 const group=new T.Group();group.visible=false;scene.add(group);
 const column=new T.CylinderGeometry(1,1,40,16,1,true);column.translate(0,20,0);
 const disk=new T.PlaneGeometry(1,1);
 const slots=Array.from({length:24},()=>{
  const coreMaterial=new T.MeshBasicMaterial({color:new T.Color(1.8,.002,.009),transparent:true,depthWrite:false,toneMapped:false,blending:T.AdditiveBlending});
  const core=new T.Mesh(column,coreMaterial);
  const glowMaterial=new T.ShaderMaterial({transparent:true,depthWrite:false,side:T.DoubleSide,blending:T.AdditiveBlending,
   uniforms:{strength:{value:0}},
   vertexShader:'varying vec3 N;varying vec3 V;void main(){vec4 p=modelViewMatrix*vec4(position,1.);N=normalize(normalMatrix*normal);V=normalize(-p.xyz);gl_Position=projectionMatrix*p;}',
   fragmentShader:'varying vec3 N;varying vec3 V;uniform float strength;void main(){float feather=pow(abs(dot(normalize(N),normalize(V))),1.8);gl_FragColor=vec4(1.,.008,.018,feather*strength*.19);}' });
  const glow=new T.Mesh(column,glowMaterial);
  const impactMaterial=new T.ShaderMaterial({transparent:true,depthWrite:false,blending:T.AdditiveBlending,side:T.DoubleSide,
   uniforms:{strength:{value:0}},vertexShader:'varying vec2 v;void main(){v=uv*2.-1.;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}',
   fragmentShader:'varying vec2 v;uniform float strength;void main(){float r=length(v);float halo=exp(-r*r*5.)*(1.-smoothstep(.65,1.,r));float hot=exp(-r*r*110.);gl_FragColor=vec4(vec3(1.,.008,.025)*halo+vec3(1.8,.04,.02)*hot,halo*strength);}' });
  const impact=new T.Mesh(disk,impactMaterial);impact.rotation.x=-Math.PI/2;
  const root=new T.Group();root.add(core,glow,impact);root.visible=false;group.add(root);
  return {root,core,glow,impact,midi:null,level:0,clock:0,held:false} as BeamSlot;
 });
 // A fixed light budget lights actual tiles/water without multiplying with polyphony.
 const lights=Array.from({length:4},()=>{const l=new T.PointLight('#ff1732',0,7,2);scene.add(l);return l;});
 let enabled=false;
 function update(dt: number,notes: ReadonlyMap<number, BeamNote> | null | undefined,active: boolean,project: (n: BeamNote) => {x: number; z: number} | null){
  enabled=active;group.visible=active;
  for(const s of slots)s.held=false;
  if(active)for(const [midi,n] of notes||[]){
   let s=slots.find(s=>s.midi===midi);
   if(!s)s=slots.find(s=>s.midi===null)||slots.filter(s=>!s.held&&!notes!.has(s.midi!)).sort((a,b)=>a.level-b.level)[0];
   if(!s)continue;
   if(s.midi!==midi){s.midi=midi;s.level=0;s.clock=0;}
   const p=project(n);if(!p)continue;
   s.held=true;s.root.position.set(p.x,waves.sample(p.x,p.z)+.012,p.z);
   s.width=T.MathUtils.clamp(.048-(midi-36)*.00055,.017,.052)*( .7+n.vel*.5);
   s.velocity=n.vel;
  }
  let heldCount=slots.filter(s=>s.held).length;const budget=1/Math.sqrt(Math.max(1,heldCount*.45));
  for(const s of slots){
   if(!active){s.level=0;s.midi=null;s.root.visible=false;continue;}
   s.level=s.held?Math.min(1,s.level+dt*18):s.level*Math.exp(-dt*8);
   s.root.visible=s.level>.008;
   if(!s.root.visible){s.midi=null;continue;}
   const strength=s.level*(.6+(s.velocity||.7)*.4)*budget;
   s.core.scale.set(s.width,1,s.width);s.glow.scale.set(s.width*5.5,1,s.width*5.5);
   s.core.material.opacity=strength*(s.held?1:.18);
   s.glow.material.uniforms.strength.value=strength;
   s.impact.scale.setScalar(.9+s.width*8);s.impact.material.uniforms.strength.value=strength;
   s.clock-=dt;if(s.held&&s.clock<=0){waves.impulse(s.root.position.x,s.root.position.z,.024*(s.velocity||.7),.18);s.clock=.18;}
  }
  const bright=slots.filter(s=>s.root.visible).sort((a,b)=>b.level-a.level);
  lights.forEach((l,i)=>{const s=bright[i];l.intensity=active&&s?18*s.level/Math.max(1,Math.min(4,bright.length)) :0;if(s){l.position.copy(s.root.position);l.position.y+=.45;}});
 }
 function beforePass(pass: string){group.visible=enabled&&pass!=='refraction';}
 return {update,beforePass};
}
