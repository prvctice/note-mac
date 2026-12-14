import * as T from './vendor/three.module.js';

type LampMesh = T.Mesh<T.PlaneGeometry, T.MeshBasicMaterial>;
/** Pool's room as Dreams lights it: the scene (its fog and background are Pool's FogExp2 and Color), the floor, lights, lamps (meshes), toys' root, the post and water uniforms, camera and its aim. */
export interface DreamsRoom {
 scene: T.Scene; floor: T.Mesh; tileMaterial: T.MeshStandardMaterial; key: T.Light; fill: T.Light; warm: T.Light; lamps: T.Group; duckRoot: T.Object3D;
 postUniforms: {exposure: {value: number}}; waterUniforms: {waterTint: {value: T.Vector3}; absorption: {value: T.Vector3}};
 camera: T.PerspectiveCamera; aim: T.Vector3;
}
/** Pool's settings as Dreams reads them (the instrument's sharedPoolSettings; the study passes {active, ducks, exposure}; active is not read here). */
export interface DreamsSettings { active?: boolean; roomLight?: number; exposure: number; ducks: boolean; pet?: string }

// Small places behind the same touchable water. Geometry, illumination and motion
// share the pool's world coordinates and render through its refraction passes.
export function createDreams({scene,floor,tileMaterial,key,fill,warm,lamps,duckRoot,postUniforms,waterUniforms,camera,aim}: DreamsRoom) {
 const lampColors=(lamps.children as LampMesh[]).map(m=>m.material.color.clone());
 const hemisphere=scene.children.find(o=>(o as Partial<T.HemisphereLight>).isHemisphereLight) as T.HemisphereLight;
 // Cool passing light and a lingering warm counterlight share the same geometry.
 // The counterlight stays nearby so contrast survives between passing sweeps.
 const lightPalettes=[['#00baff','#08b9ab','#28bd79','#2675dc'],['#ed386e','#f16b46','#dd9345','#de476a']].map(colors=>colors.map(c=>new T.Color(c)));
 function passingColor(light: T.Light,index: number,time: number){const palette=lightPalettes[index],phase=time/(index===0?22:28),i=Math.floor(phase)%palette.length,f=phase-Math.floor(phase),blend=f*f*(3-2*f);light.color.copy(palette[i]).lerp(palette[(i+1)%palette.length],blend);}

 const mode='midnight' as 'day' | 'midnight';
 const glow=(color: string,intensity=1)=>new T.MeshBasicMaterial({color:new T.Color(color).multiplyScalar(intensity),side:T.DoubleSide});
 const ready=Promise.resolve();
 // Paired passing headlights: physical lights plus visible elongated emitters.
 const diffuserCanvas=document.createElement('canvas');diffuserCanvas.width=diffuserCanvas.height=128;const dc=diffuserCanvas.getContext('2d')!;const dg=dc.createRadialGradient(64,64,0,64,64,64);dg.addColorStop(0,'white');dg.addColorStop(.35,'#aaaaaa');dg.addColorStop(1,'black');dc.fillStyle=dg;dc.fillRect(0,0,128,128);const diffuser=new T.CanvasTexture(diffuserCanvas);
 const cars=new T.Group();scene.add(cars);const headlights: {light: T.PointLight; emitter: T.Mesh<T.PlaneGeometry, T.MeshBasicMaterial>}[]=[];
 for(let i=0;i<2;i++){
  const light=new T.PointLight(i===0?'#00baff':'#ff0068',0,18,2);cars.add(light);
  const emitterMaterial=glow(i===0?'#00baff':'#ff0068',5);emitterMaterial.alphaMap=diffuser;emitterMaterial.transparent=true;emitterMaterial.depthWrite=false;const emitter=new T.Mesh(new T.PlaneGeometry(.65,10),emitterMaterial);emitter.rotation.x=Math.PI/2;cars.add(emitter);headlights.push({light,emitter});
 }
 // A broad neutral pool of light preserves form when the room lights are lowered.
 const duckSpot=new T.SpotLight('#e4eddf',0,14,.62,1,2);
 duckSpot.castShadow=true;duckSpot.shadow.mapSize.set(512,512);
 duckSpot.shadow.bias=-.0002;duckSpot.shadow.normalBias=.018;
 duckSpot.shadow.autoUpdate=false;
 scene.add(duckSpot,duckSpot.target);
 const atmosphere={time:0,density:0,lights:headlights,tint:new T.Color('#75948b')};
 function beforePass(pass: string){headlights.forEach(({emitter})=>emitter.visible=pass==='reflection'&&mode!=='day');}
 // One pool scene; legacy scene query parameters now resolve here too.
 key.intensity=1.75;fill.intensity=30;warm.intensity=10;hemisphere.intensity=.48;
 tileMaterial.color.set('#ffffff');scene.fog!.color.set('#173332');(scene.background as T.Color).set('#173332');
 waterUniforms.waterTint.value.set(.035,.15,.125);waterUniforms.absorption.value.set(.65,.23,.15);
 // Keep the captured soft studio illumination, without visible ceiling strips in the water.
 scene.environmentIntensity=1;lamps.visible=false;(lamps.children as LampMesh[]).forEach((m,i)=>m.material.color.copy(lampColors[i]));
 floor.material=tileMaterial;floor.visible=true;floor.position.y=-1.25;
 camera.position.set(0,5.6,4.9);aim.set(0,-.12,0);camera.lookAt(aim);camera.updateMatrixWorld();
 let lastRoomLight=-1;
 function update(time: number,settings: DreamsSettings){
  const roomLight=Number.isFinite(settings.roomLight)?Math.max(0,Math.min(1,settings.roomLight!)):0.8;
  if(roomLight!==lastRoomLight){
   // Dim the room's illumination, not the camera or the moving colored lights.
   const power=roomLight*roomLight;
   key.intensity=1.75*power;fill.intensity=30*power;warm.intensity=10*power;hemisphere.intensity=.48*(.10+.90*power);
   scene.environmentIntensity=.06+.94*power;
   waterUniforms.waterTint.value.set(.035,.15,.125).multiplyScalar(.08+.92*power);
   scene.fog!.color.set('#173332').multiplyScalar(.15+.85*power);
   (scene.background as T.Color).copy(scene.fog!.color);
   lastRoomLight=roomLight;
  }
 postUniforms.exposure.value=settings.exposure/2.6*1.12;duckRoot.visible=settings.ducks&&(mode==='day'||mode==='midnight');
  duckSpot.intensity=settings.ducks&&settings.pet!=='beams'?65*(1-roomLight)*(1-roomLight):0;
  duckSpot.position.set(duckRoot.position.x-1.8,4.2,duckRoot.position.z+1.2);
  duckSpot.target.position.set(duckRoot.position.x,-.3,duckRoot.position.z);
  duckSpot.target.updateMatrixWorld();
  duckSpot.shadow.needsUpdate=duckSpot.intensity>0;
  const travel=((time*.025+.43)%1-.5)*26,envelope=Math.exp(-travel*travel/20),passing=mode!=='day';
  headlights.forEach(({light,emitter},i)=>{passingColor(light,i,time);emitter.material.color.copy(light.color).multiplyScalar(5);const x=i===0?travel:Math.sin(time*.11+.65)*3.2;light.position.set(x,2.1,i===0?-1.4:1.1);emitter.position.set(x,3.8,i===0?-1.4:1.1);light.intensity=passing?(i===0?65*envelope:14+28*envelope):0;});
  atmosphere.time=time;atmosphere.density=mode==='day'?0:.065+.008*Math.sin(time*.09);atmosphere.tint.set('#638e80');
 }
 return {update,beforePass,ready,atmosphere,get mode(){return mode;}};
}
