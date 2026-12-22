import {createDisco} from './overflow-disco.js';
import type * as THREE from '../shared-pool/vendor/three.module.js';
import type {OverflowStage,Note,OverflowStats} from './overflow-scene.js';
import {currentExpression} from '../../src/input/note-expression.js';
/** A mirror ball: its mesh and contact shadow, size and inverse mass, velocity and tumble, age (seconds) and landing state. */
interface Ball {mesh:THREE.Mesh<THREE.BufferGeometry,THREE.MeshStandardMaterial>;shadow:THREE.Mesh<THREE.PlaneGeometry,THREE.MeshBasicMaterial>;radius:number;inverseMass:number;v:THREE.Vector3;spin:THREE.Vector3;age:number;squash:number;grounded:boolean;leaving:number}
// Note-triggered balls share the Overflow scene's lit, yielding cushion.
export function buildOverflowBalls(T:typeof THREE,renderer:THREE.WebGLRenderer,getNotes:()=>Map<number,Note>,stats:OverflowStats,stage:OverflowStage){
  const {scene,camera,cushion,hits,time,energy,hue,targetHue,shadowMap,shadowGeo,followSphere}=stage;
  const colors=['#f20b12','#ffdc00','#0048f5','#08b52c'];
  const disco=createDisco(T,renderer,stage);
  const geometry=disco.geometry;
  const bodies:Ball[]=[],held=new Map<number,Note>();let serial=0,width=0,height=0,landings=0,rolledAway=0;
  const normal=new T.Vector3(),delta=new T.Vector3(),relative=new T.Vector3(),rollAxis=new T.Vector3();
  // The floor holds 128 balls. A note past that still drops its ball (every note shows): the oldest one on the floor
  // leaves, shrinking away over LEAVE seconds, and at most 16 are leaving at once (the oldest leaver goes at once).
  const CAP=128,LEAVE=.35,LEAVERS=16;
  const drop=(i:number)=>{const b=bodies[i];scene.remove(b.mesh,b.shadow);b.shadow.material.dispose();bodies.splice(i,1);rolledAway++;};
  function makeRoom(){
    let live=0,leavers=0,oldest=-1,oldestLeaver=-1;
    bodies.forEach((b,i)=>{if(b.leaving>0){leavers++;if(oldestLeaver<0||b.leaving<bodies[oldestLeaver].leaving)oldestLeaver=i;}else{live++;if(oldest<0||b.age>bodies[oldest].age)oldest=i;}});
    if(live>=CAP&&oldest>=0){bodies[oldest].leaving=LEAVE;leavers++;}
    if(leavers>LEAVERS&&oldestLeaver>=0)drop(oldestLeaver);
  }
  function spawn(midi=60,velocity=.6){
    makeRoom();
    const id=serial++,radius=.65+Math.pow((id*.381966+.32)%1,.8)*1.55;
    const mesh=new T.Mesh(geometry,disco.material);
    const x=Math.sin(id*2.399)*7.5,z=Math.cos(id*2.399)*4.5-3;
    mesh.position.set(x,13+(id%3)*1.8,z);mesh.scale.setScalar(radius);mesh.rotation.set(id*.7,id*1.3,id*.4);mesh.castShadow=true;mesh.receiveShadow=true;scene.add(mesh);
    const shadow=new T.Mesh(shadowGeo,new T.MeshBasicMaterial({map:shadowMap,transparent:true,depthWrite:false}));
    followSphere(shadow.material);shadow.rotation.x=-Math.PI/2;scene.add(shadow);
    bodies.push({mesh,shadow,radius,inverseMass:1/(radius*radius*radius),v:new T.Vector3(Math.sin(id*1.7)*.6,-3.5,Math.cos(id*.9)*.3),spin:new T.Vector3(Math.sin(id+1),Math.cos(id),.7),age:0,squash:0,grounded:false,leaving:0});
    energy.value=Math.min(1,energy.value+velocity*.12);targetHue.set(colors[id%colors.length]);
  }
  function noteOn(midi:number,note:Note){if(held.get(midi)===note)return;held.set(midi,note);spawn(midi,Number(note?.vel??note?.velocity)||.8);stats.attacks=(stats.attacks||0)+1;}
  function release(){for(const b of bodies){scene.remove(b.mesh,b.shadow);b.shadow.material.dispose();}bodies.length=0;held.clear();cushion.clear();energy.value=0;}
  function activate(){renderer.shadowMap.enabled=true;renderer.shadowMap.type=T.PCFSoftShadowMap;renderer.toneMapping=T.ACESFilmicToneMapping;renderer.toneMappingExposure=1.05;renderer.setPixelRatio(Math.min(devicePixelRatio||1,1.5));}
  return {activate,release,noteOn,frame(dt:number){
    time.value+=dt;
    const notes=getNotes();notes.forEach((n,m)=>{if(held.get(m)!==n)noteOn(m,n);});held.forEach((n,m)=>{if(!notes.has(m))held.delete(m);});
    energy.value=Math.max(energy.value*Math.exp(-dt*1.4),(currentExpression()?.sustain||0)*.6);hue.value.lerp(targetHue,1-Math.exp(-dt*1.6));cushion.update(dt);
    // Small steps keep fast rebounds and toy-to-toy contact stable.
    const steps=Math.max(1,Math.ceil(dt/.012)),step=dt/steps;
    for(let s=0;s<steps;s++){
      for(const b of bodies){
        b.v.y-=22*step;b.mesh.position.addScaledVector(b.v,step);
        const p=b.mesh.position,ground=cushion.height(p.x,p.z)+b.radius;
        if(Math.hypot(p.x,p.z)<23&&p.y<ground){
          p.y=ground;b.grounded=true;
          normal.set((cushion.height(p.x-.1,p.z)-cushion.height(p.x+.1,p.z))/.2,1,(cushion.height(p.x,p.z-.1)-cushion.height(p.x,p.z+.1))/.2).normalize();
          const speed=b.v.dot(normal);
          if(speed<0){b.v.addScaledVector(normal,-speed*(speed< -2?1.62:1.));if(speed< -1.8){cushion.hit(p.x,p.z,Math.min(1.4,-speed*.08));b.squash=0;landings++;}}
          const friction=Math.exp(-step*.45);b.v.x*=friction;b.v.z*=friction;
        }
      }
      for(let iteration=0;iteration<3;iteration++){
      for(let i=0;i<bodies.length;i++)for(let j=i+1;j<bodies.length;j++){
        const a=bodies[i],b=bodies[j];delta.subVectors(b.mesh.position,a.mesh.position);const distanceSq=delta.lengthSq(),r=a.radius+b.radius;
        if(distanceSq>0.000001&&distanceSq<r*r){
          const d=Math.sqrt(distanceSq);delta.divideScalar(d);const mass=a.inverseMass+b.inverseMass,wa=a.inverseMass/mass,wb=b.inverseMass/mass;
          a.mesh.position.addScaledVector(delta,-(r-d)*wa);b.mesh.position.addScaledVector(delta,(r-d)*wb);
          const v=relative.subVectors(b.v,a.v).dot(delta);
          if(v<0){a.v.addScaledVector(delta,v*1.48*wa);b.v.addScaledVector(delta,-v*1.48*wb);}
        }
      }
      // Resolve floor contact after ball collisions, so a pile cannot push through it.
      for(const b of bodies){const p=b.mesh.position;if(Math.hypot(p.x,p.z)<23)p.y=Math.max(p.y,cushion.height(p.x,p.z)+b.radius);}
      }
    }
    for(let i=bodies.length-1;i>=0;i--){const b=bodies[i];b.age+=dt;b.squash*=Math.exp(-dt*10);
      if(b.leaving>0){b.leaving-=dt;if(b.leaving<=0){drop(i);continue;}}
      if(b.age>60||b.mesh.position.y< -15){drop(i);continue;}
      const fade=b.leaving>0?b.leaving/LEAVE:1,r=b.radius*(b.leaving>0?Math.max(.001,fade*fade):1);
      b.mesh.scale.set(r*(1+b.squash*.5),r*(1-b.squash),r*(1+b.squash*.5));
      const speed=Math.hypot(b.v.x,b.v.z);
      if(b.grounded&&speed>.001){rollAxis.set(b.v.z,0,-b.v.x).normalize();b.mesh.rotateOnWorldAxis(rollAxis,speed*dt/b.radius);}
      else if(!b.grounded){b.mesh.rotation.x+=b.spin.x*dt;b.mesh.rotation.y+=b.spin.y*dt;}
      const p=b.mesh.position,g=cushion.height(p.x,p.z),alt=Math.max(0,p.y-g-b.radius);
      b.shadow.position.set(p.x,g+.02,p.z);b.shadow.scale.setScalar(b.radius*(.9+alt*.08));b.shadow.material.opacity=Math.max(.025,.95*Math.exp(-alt*.48))*fade;b.shadow.visible=Math.hypot(p.x,p.z)<23;
    }
    for(let i=0;i<8;i++){const p=cushion.impacts[i];hits.value[i].set(p?.x||0,p?.z||0,p?.age??100,p?.strength||0);}
    const nw=renderer.domElement.clientWidth||innerWidth,nh=renderer.domElement.clientHeight||innerHeight;
    if(width!==nw||height!==nh){width=nw;height=nh;renderer.setSize(width,height,false);camera.aspect=width/height;camera.fov=width<height?68:48;camera.position.z=width<height?27:21;camera.lookAt(0,2,-2);camera.updateProjectionMatrix();}
    disco.update(bodies);const draws=disco.render();Object.assign(stats,{mode:'overflow',overflowContent:'balls',spawned:serial,objects:bodies.length,leaving:bodies.filter(b=>b.leaving>0).length,held:notes.size,landings,rolledAway,draws,geometries:renderer.info.memory.geometries,seconds:time.value});
  }};
}
