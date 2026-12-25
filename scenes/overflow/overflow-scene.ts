import {buildOverflowBalls} from './overflow-balls.js';
import {createCushion,stepRoll,cushionGLSL,MOUND_RADIUS} from './overflow-physics.js?v=2';
import {GLTFLoader} from '../../assets/walk/vendor/GLTFLoader.js';
import {clone} from '../../assets/walk/vendor/SkeletonUtils.js';
import type * as THREE from '../shared-pool/vendor/three.module.js';
import type {Cushion,RollBody} from './overflow-physics.js';
import {currentExpression} from '../../src/input/note-expression.js';
/** A held note as the stage reads it (its velocity, as vel or velocity). */
export interface Note {vel?:number;velocity?:number}
/** The scene's stats object (skate-scene.js makes it; the stages add their fields). */
export interface OverflowStats {attacks?:number;[key:string]:unknown}
/** A loaded glTF as the stage uses it (the vendored GLTFLoader's loadAsync infers Promise<any>). */
interface GLTF {scene:THREE.Group;animations:THREE.AnimationClip[]}
type CastMember=(typeof CAST)[number];
interface Template extends GLTF {scale:number;offset:number}
type RippleMaterial=THREE.MeshBasicMaterial&{userData:{age:THREE.IUniform<number>}};
/** What a traversal meets, told apart by three's isMesh/isSkinnedMesh flags. */
type SceneNode<M extends THREE.Material=THREE.Material>=THREE.SkinnedMesh<THREE.BufferGeometry,M|M[]>|(THREE.Mesh<THREE.BufferGeometry,M|M[]>&{isSkinnedMesh?:undefined})|(THREE.Object3D&{isMesh?:undefined;isSkinnedMesh?:undefined});
/** A dancer: its nodes, cast entry and clip state, and where it is in its fall, roll or walk. */
interface Actor {group:THREE.Group;model:THREE.Object3D;pivot:THREE.Group;shadow:THREE.Mesh<THREE.PlaneGeometry,THREE.MeshBasicMaterial>;ring:THREE.Mesh<THREE.PlaneGeometry,RippleMaterial>;template:Template;config:CastMember;id:number;landed:boolean;rolling:(RollBody&{age:number})|null;walking:{x:number;z:number}|null;nextWalk:number;walkCount:number;mixer:THREE.AnimationMixer;action:THREE.AnimationAction|null;age:number;ground:number;falling:boolean;sequence:string[];clip:string}
/** What the ball stage (overflow-balls.js, overflow-disco.js) shares with the dance floor. */
export interface OverflowStage {scene:THREE.Scene;camera:THREE.PerspectiveCamera;cushion:Cushion;hits:THREE.IUniform<THREE.Vector4[]>;time:THREE.IUniform<number>;energy:THREE.IUniform<number>;hue:THREE.IUniform<THREE.Color>;targetHue:THREE.Color;shadowMap:THREE.CanvasTexture;shadowGeo:THREE.PlaneGeometry;followSphere:(material:THREE.Material)=>void;floorMat:THREE.MeshPhysicalMaterial;sky:THREE.Mesh<THREE.SphereGeometry,THREE.ShaderMaterial>;floor:THREE.Mesh;sun:THREE.DirectionalLight}

// These names are the verified action mappings in the portfolio's Character.tsx.
export const CAST=[
  {id:'human',walk:'falling_down',label:'Human',idle:'FunnyDancing_03',dance:'Fast_Lightning',wave:'Stand_Up1',fall:'Stand_and_Chat',recover:['Run_to_Walk_Transition']},
  {id:'artist',walk:'Idle_6',label:'Artist',idle:'Fall4',dance:'Call_Gesture',wave:'Running',fall:'falling_down',recover:['Fast_Lightning']},
  {id:'business',walk:'Swim_Forward',label:'Business',idle:'Walking',dance:'Running',wave:'Idle_9',fall:'Swim_Idle',recover:['falling_down']},
  {id:'cat',walk:'Joyful_Dance_with_Hand_Sway',label:'Cat',idle:'Swim_Forward',dance:'Fall4',wave:'Funky_Walk',fall:'Jump_with_Arms_and_Legs_Open',recover:[]},
  {id:'strong',walk:'Hip_Hop_Dance_2',label:'Strong',idle:'push_up_to_idle',dance:'Look_Around_Dumbfounded',wave:'push_up',fall:'Idle_02',recover:['Walking','Swim_Idle']},
];
export function buildOverflow(T:typeof THREE,renderer:THREE.WebGLRenderer,getNotes:()=>Map<number,Note>,stats:OverflowStats,getSettings?:()=>unknown,balls=false){
  const scene=new T.Scene(),camera=new T.PerspectiveCamera(48,1,.1,200);
  camera.position.set(0,6.2,21);camera.lookAt(0,1.1,-2);
  const time={value:0},energy={value:0},hue={value:new T.Color('#566fae')},targetHue=new T.Color('#566fae');
  const palette=['#b74339','#e5a066','#83a8c5','#675a94','#314c87','#b2c8d7'];
  const sky=new T.Mesh(new T.SphereGeometry(140,32,20),new T.ShaderMaterial({side:T.BackSide,depthWrite:false,
    uniforms:{time,energy,hue},vertexShader:'varying vec3 direction;void main(){direction=position;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}',
    fragmentShader:`varying vec3 direction;uniform float time,energy;uniform vec3 hue;
      void main(){vec3 d=normalize(direction);float t=time*.055;
        float flow=sin(d.x*2.+sin(d.y*3.-t)*.65+t)+cos(d.y*2.+d.z-t*.6);
        vec3 midnight=vec3(.012,.018,.055),blue=vec3(.08,.29,.62),violet=vec3(.16,.025,.29),red=vec3(.78,.018,.055);
        float horizon=exp(-pow((d.y+.015+sin(d.x*2.+t)*.028)*9.,2.));
        vec3 color=mix(midnight,blue,smoothstep(-.1,.7,d.y)*.78);
        color=mix(color,violet,(.5+.5*sin(flow))* .32);
        color=mix(color,red,horizon*.64);
        float rose=pow(.5+.5*sin(d.x*2.4-d.y*3.+t*.7),3.)*.24;
        color=mix(color,vec3(.49,.014,.22),rose);
        // Notes change chroma without lifting the brightness of the whole void.
        float luminance=dot(color,vec3(.2126,.7152,.0722));
        vec3 noteColor=mix(color,hue,energy*.10);
        color=noteColor*luminance/max(.001,dot(noteColor,vec3(.2126,.7152,.0722)));
        gl_FragColor=vec4(color,1.);
        #include <colorspace_fragment>
      }`}));scene.add(sky);
  scene.add(new T.HemisphereLight('#fff3e9','#a7a1d0',2.0));
  const sun=new T.DirectionalLight('#fff7df',3);sun.position.set(-8,15,8);scene.add(sun);
  const fill=new T.DirectionalLight('#9bbfff',1);fill.position.set(12,5,-9);scene.add(fill);
  const cushion=createCushion(),hits={value:Array.from({length:8},()=>new T.Vector4(0,0,100,0))};
  const floorY=cushion.height;
  const floorMat=new T.MeshPhysicalMaterial({color:'#fffdf5',roughness:1,sheen:.65,sheenColor:new T.Color('#dce6f3'),sheenRoughness:1});
  // Radial topology makes a broad, shallow cushion rather than a large sphere.
  const vertices:number[]=[],indices:number[]=[],rings=48,sectors=128;
  for(let r=0;r<=rings;r++)for(let j=0;j<=sectors;j++){
    const radius=MOUND_RADIUS*r/rings,angle=j/sectors*Math.PI*2,x=Math.cos(angle)*radius,z=Math.sin(angle)*radius;
    vertices.push(x,floorY(x,z),z);
    if(r<rings&&j<sectors){const a=r*(sectors+1)+j,b=a+sectors+1;indices.push(a,a+1,b,a+1,b+1,b);}
  }
  const floorGeo=new T.BufferGeometry();floorGeo.setAttribute('position',new T.Float32BufferAttribute(vertices,3));floorGeo.setIndex(indices);floorGeo.computeVertexNormals();
  floorMat.onBeforeCompile=shader=>{
    shader.uniforms.cushionHits=hits;shader.vertexShader=cushionGLSL+shader.vertexShader;
    shader.vertexShader=shader.vertexShader.replace('#include <beginnormal_vertex>',`vec3 objectNormal=normalize(vec3(cushionHeight(position.xz-vec2(.08,0.))-cushionHeight(position.xz+vec2(.08,0.)),.16,cushionHeight(position.xz-vec2(0.,.08))-cushionHeight(position.xz+vec2(0.,.08))));`);
    shader.vertexShader=shader.vertexShader.replace('#include <begin_vertex>','vec3 transformed=vec3(position.x,cushionHeight(position.xz),position.z);');
    shader.fragmentShader=shader.fragmentShader.replace('#include <roughnessmap_fragment>',`#include <roughnessmap_fragment>
      float fiber=fract(sin(dot(gl_FragCoord.xy,vec2(12.9898,78.233)))*43758.5453);
      diffuseColor.rgb*=.983+.017*fiber;`);
  };floorMat.customProgramCacheKey=()=> 'overflow-cushion-1';
  const floor=new T.Mesh(floorGeo,floorMat);scene.add(floor);
  function cel(material:THREE.MeshStandardMaterial){
    material.emissive?.set(0);material.emissiveMap=null;material.roughness=1;material.metalness=0;
    if(material.map){material.map.generateMipmaps=false;material.map.minFilter=T.LinearFilter;material.map.magFilter=T.LinearFilter;material.map.needsUpdate=true;}
    material.onBeforeCompile=shader=>{
      shader.fragmentShader=shader.fragmentShader.replace('#include <opaque_fragment>',`
        float illumination=dot(outgoingLight,vec3(.2126,.7152,.0722))/max(.035,dot(diffuseColor.rgb,vec3(.2126,.7152,.0722)));
        float band=illumination<.7?.48:(illumination<1.25?.85:1.2);
        vec3 shade=band<.6?vec3(.61,.78,.91):vec3(1.05,1.04,.96);
        outgoingLight=diffuseColor.rgb*shade*band;
        float rim=abs(dot(normal,normalize(vViewPosition)));outgoingLight*=mix(.48,1.,smoothstep(.025,.085,rim));
        #include <opaque_fragment>`);
    };material.customProgramCacheKey=()=> 'overflow-cel-1';material.needsUpdate=true;
  }
  const shadowCanvas=document.createElement('canvas');shadowCanvas.width=shadowCanvas.height=64;
  const ctx=shadowCanvas.getContext('2d')!,gradient=ctx.createRadialGradient(32,32,2,32,32,30);
  gradient.addColorStop(0,'rgba(43,28,73,.35)');gradient.addColorStop(1,'rgba(43,28,73,0)');ctx.fillStyle=gradient;ctx.fillRect(0,0,64,64);
  const shadowMap=new T.CanvasTexture(shadowCanvas),shadowGeo=new T.PlaneGeometry(2,2,8,8),ringGeo=new T.PlaneGeometry(2,2,24,24);
  function followSphere(material:THREE.Material){
    material.onBeforeCompile=shader=>{shader.uniforms.cushionHits=hits;shader.vertexShader=cushionGLSL+shader.vertexShader;shader.vertexShader=shader.vertexShader.replace('#include <project_vertex>',`#include <project_vertex>
      vec4 surface=modelMatrix*vec4(transformed,1.);
      surface.y=cushionHeight(surface.xz)+.025;
      gl_Position=projectionMatrix*viewMatrix*surface;`);};
    material.customProgramCacheKey=()=> 'overflow-surface-2';
  }
  function rippleMaterial(color:string,seed:number){
    const material=new T.MeshBasicMaterial({color,transparent:true,opacity:.36,depthWrite:false,side:T.DoubleSide});
    const age={value:0};followSphere(material);const project=material.onBeforeCompile as (shader:THREE.ShaderSource)=>void;
    material.onBeforeCompile=shader=>{
      project(shader);shader.uniforms.rippleAge=age;shader.uniforms.rippleSeed={value:seed};
      shader.vertexShader='varying vec2 rippleUv;\n'+shader.vertexShader;
      shader.vertexShader=shader.vertexShader.replace('#include <begin_vertex>','#include <begin_vertex>\nrippleUv=uv*2.-1.;');
      shader.fragmentShader='varying vec2 rippleUv; uniform float rippleAge; uniform float rippleSeed;\n'+shader.fragmentShader;
      shader.fragmentShader=shader.fragmentShader.replace('#include <color_fragment>',`#include <color_fragment>
        vec2 p=rippleUv;float theta=atan(p.y,p.x),t=rippleAge;
        float warp=.028*sin(theta*3.+rippleSeed+t*.7)+.017*sin(theta*5.-t*.9+rippleSeed*2.);
        float r=length(p)+warp;
        float radius=.16+.48*(1.-exp(-t*2.));
        float width=.038+t*.016;
        float crest=exp(-pow((r-radius)/width,2.));
        float echo=exp(-pow((r-radius+.14)/(.055+t*.02),2.))*.28;
        float uneven=.68+.18*sin(theta*4.+rippleSeed)+.14*sin(theta*7.-t);
        diffuseColor.a*=(crest+echo)*uneven*smoothstep(0.,.12,t)*exp(-t*1.6)*(1.-smoothstep(.82,.98,r));
      `);
    };
    material.customProgramCacheKey=()=> 'overflow-organic-ripple-1';material.userData.age=age;return material as RippleMaterial;
  }
  if(balls)return buildOverflowBalls(T,renderer,getNotes,stats,{scene,camera,cushion,hits,time,energy,hue,targetHue,shadowMap,shadowGeo,followSphere,floorMat,sky,floor,sun});
  const templates=new Map<string,Template>(),actors:Actor[]=[],pending:[number,number][]=[],held=new Map<number,Note>();let serial=0,width=0,height=0,loaded=false;
  const totals:Record<string,number>={};
  const cast=Promise.all(CAST.map(async config=>{
    const gltf=await new GLTFLoader().loadAsync('assets/walk/cast/'+config.id+'.glb') as GLTF;
    for(const name of [config.walk,config.idle,config.dance,config.wave,config.fall,...config.recover])if(!gltf.animations.some(c=>c.name===name))throw Error(config.id+': missing '+name);
    if(config.id==='strong'){
      // The airborne pose keeps its hips at standing height. Ground its prone
      // body at the first push-up pose so the physical drop reaches the cushion.
      const fall=gltf.animations.find(c=>c.name===config.fall)!;
      const recovery=gltf.animations.find(c=>c.name===config.recover[0])!;
      const hips=fall.tracks.find(t=>t.name==='Hips.position')!;
      const groundedHips=recovery.tracks.find(t=>t.name==='Hips.position')!;
      const offset=hips.values[1]-groundedHips.values[1];
      for(let i=1;i<hips.values.length;i+=3)hips.values[i]-=offset;
    }
    gltf.scene.traverse((o:SceneNode<THREE.MeshStandardMaterial>)=>{if(o.isMesh){o.frustumCulled=false;for(const m of Array.isArray(o.material)?o.material:[o.material])cel(m);}});
    const bounds=new T.Box3().setFromObject(gltf.scene),scale=2.5/(bounds.max.y-bounds.min.y);
    templates.set(config.id,{...gltf,scale,offset:-bounds.min.y*scale});
    stats.castLoaded=templates.size;
  })).then(()=>{loaded=true;stats.castReady=true;}).catch(e=>{stats.castError=String(e);console.error('Tim Overflow cast',e);});
  function remove(actor:Actor){
    actor.mixer.stopAllAction();actor.mixer.uncacheRoot(actor.model);
    actor.model.traverse((o:SceneNode)=>{if(o.isSkinnedMesh)o.skeleton.dispose();});
    scene.remove(actor.group,actor.shadow,actor.ring);actor.shadow.material.dispose();actor.ring.material.dispose();
  }
  function play(actor:Actor,name:string,once=false){
    const clip=actor.template.animations.find(c=>c.name===name),action=actor.mixer.clipAction(clip!);
    const previous=actor.action;action.reset();action.enabled=true;action.setEffectiveWeight(1);action.setEffectiveTimeScale(1);
    action.setLoop(once?T.LoopOnce:T.LoopRepeat,once?1:Infinity);action.clampWhenFinished=once;
    if(once&&actor.config.id==='strong'&&name===actor.config.fall)action.setDuration(.95);
    action.play();if(previous&&previous!==action){previous.fadeOut(.18);action.fadeIn(.18);}actor.action=action;actor.clip=name;
  }
  function spawn(midi:number,velocity:number){
    const id=serial++,config=CAST[id%CAST.length],template=templates.get(config.id)!,model=clone(template.scene);
    // Well-spaced points across the near hemisphere; the silhouette stays legible.
    const angle=id*2.399963,radius=id%5===0?2.2:4+Math.sqrt((id*.618033)%1)*8.8;
    const x=Math.cos(angle)*radius,z=Math.sin(angle)*radius*.68-1.5;
    const group=new T.Group();group.position.set(x,floorY(x,z),z);scene.add(group);
    model.scale.setScalar(template.scale);model.position.y=template.offset;model.rotation.y=Math.atan2(-x,24-z)*.35;const pivot=new T.Group();pivot.position.y=1.15;model.position.y-=1.15;pivot.add(model);group.add(pivot);
    const shadow=new T.Mesh(shadowGeo,new T.MeshBasicMaterial({map:shadowMap,transparent:true,depthWrite:false}));
    followSphere(shadow.material);shadow.rotation.x=-Math.PI/2;shadow.position.set(x,floorY(x,z)+.015,z);scene.add(shadow);
    const ring=new T.Mesh(ringGeo,rippleMaterial(palette[id%palette.length],id*1.73));ring.rotation.x=-Math.PI/2;ring.position.copy(shadow.position);ring.position.y+=.005;scene.add(ring);
    const falling=id%4===3&&config.recover.length>0;
    const actor:Actor={group,model,pivot,shadow,ring,template,config,id,landed:false,rolling:null,walking:null,nextWalk:4+(id%7)*.8,walkCount:0,mixer:new T.AnimationMixer(model),action:null,age:0,ground:group.position.y,falling,sequence:falling?[...config.recover,config.dance]:[],clip:''};
    actor.mixer.addEventListener('finished',(event:{type:string;action?:THREE.AnimationAction})=>{if(actor.rolling||event.action!==actor.action||!actor.sequence.length)return;const next=actor.sequence.shift()!;play(actor,next,actor.sequence.length>0);});
    play(actor,falling?config.fall:(id%3===1?config.wave:config.dance),falling);
    actors.push(actor);totals[config.id]=(totals[config.id]||0)+1;
    stats.attacks=(stats.attacks||0)+1;energy.value=Math.min(1,energy.value+.06+Math.pow(velocity,1.4)*.33);targetHue.set(palette[Math.abs(Math.floor(midi))%palette.length]);
  }
  let rolledAway=0;
  const rollAxis=new T.Vector3(),projected=new T.Vector3();
  function beginRoll(a:Actor){
    if(a.rolling)return;a.sequence.length=0;a.walking=null;
    play(a,a.config.fall,true);
    const side=a.group.position.x===0?(a.id%2?1:-1):Math.sign(a.group.position.x);
    a.rolling={x:a.group.position.x,z:a.group.position.z,vx:side*1.1,vz:.25,side,angle:0,age:0};
  }
  function wander(a:Actor,dt:number){
    // Let the landing and every stand-up clip finish before roaming.
    if(!a.landed||a.sequence.length||a.action!.loop===T.LoopOnce)return;
    if(!a.walking&&a.age>=a.nextWalk){
      const phase=a.id*2.399963+(++a.walkCount)*1.7;
      let x=a.group.position.x+Math.sin(phase)*3.5,z=a.group.position.z+Math.cos(phase)*3.5;
      const radius=Math.hypot(x,z+1.5),limit=12;
      if(radius>limit){x*=limit/radius;z=(z+1.5)*limit/radius-1.5;}
      a.walking={x,z};play(a,a.config.walk);
    }
    if(!a.walking)return;
    const dx=a.walking.x-a.group.position.x,dz=a.walking.z-a.group.position.z,distance=Math.hypot(dx,dz);
    if(distance<.12){
      a.walking=null;a.nextWalk=a.age+4+(a.id%5);play(a,a.id%3===0?a.config.idle:a.config.dance);return;
    }
    const target=Math.atan2(dx,dz),turn=Math.atan2(Math.sin(target-a.model.rotation.y),Math.cos(target-a.model.rotation.y));
    a.model.rotation.y+=turn*(1-Math.exp(-dt*5));
    // Slow through turns and yield to settled neighbors instead of crossing them.
    const step=Math.min(distance,dt*.75*Math.max(0,Math.cos(turn)));
    const x=a.group.position.x+dx/distance*step,z=a.group.position.z+dz/distance*step;
    const blocked=actors.some(other=>other!==a&&other.landed&&!other.rolling&&Math.hypot(other.group.position.x-x,other.group.position.z-z)<1.25);
    if(blocked){a.walking=null;a.nextWalk=a.age+2+(a.id%3);play(a,a.config.idle);return;}
    a.group.position.x=x;a.group.position.z=z;
  }
  function noteOn(midi:number,note:Note){pending.push([midi,Math.max(.2,Math.min(1,Number(note?.vel??note?.velocity)||.8))]);if(pending.length>48)pending.shift();held.set(midi,note);}
  function configure(){renderer.shadowMap.enabled=false;renderer.toneMapping=T.ACESFilmicToneMapping;renderer.toneMappingExposure=1.05;renderer.setPixelRatio(Math.min(window.devicePixelRatio||1,1.5));}
  return {ready:cast,activate:configure,noteOn,release(){held.clear();pending.length=0;actors.forEach(remove);actors.length=0;energy.value=0;cushion.clear();},frame(dt:number){
    time.value+=dt;const notes=getNotes();notes.forEach((n,m)=>{if(held.get(m)!==n)noteOn(m,n);});held.forEach((n,m)=>{if(!notes.has(m))held.delete(m);});
    // The floor holds 36 dancers. A note past that still drops its dancer at once (every note shows): the oldest one
    // standing tumbles off the floor (its roll is its exit), and at most 12 roll away at once (past that the one that
    // has rolled longest goes now).
    if(loaded)while(pending.length){
      const standing=actors.filter(a=>!a.rolling);
      if(standing.length>=36){const oldest=standing.reduce((o,a)=>a.age>o.age?a:o);beginRoll(oldest);}
      const rolling=actors.filter(a=>a.rolling);
      if(rolling.length>12){const gone=rolling.reduce((o,a)=>a.rolling!.age>o.rolling!.age?a:o);remove(gone);actors.splice(actors.indexOf(gone),1);rolledAway++;}
      const [m,v]=pending.shift()!;spawn(m,v);
    }
    energy.value=Math.max(energy.value*Math.exp(-dt*1.4),(currentExpression()?.sustain||0)*.6);hue.value.lerp(targetHue,1-Math.exp(-dt*1.6));
    cushion.update(dt);
    for(let i=0;i<8;i++){const p=cushion.impacts[i];hits.value[i].set(p?.x||0,p?.z||0,p?.age??100,p?.strength||0);}
    for(let i=actors.length-1;i>=0;i--){const a=actors[i];a.age+=dt;
      let scale=1;
      if(a.rolling){
        const r=a.rolling;r.age+=dt;stepRoll(r,dt,floorY);
        a.group.position.set(r.x,floorY(r.x,r.z),r.z);
        rollAxis.set(r.vz,0,-r.vx).normalize();a.pivot.quaternion.setFromAxisAngle(rollAxis,r.angle);
        if(Math.hypot(r.x,r.z)>MOUND_RADIUS)a.group.position.y-=Math.pow(Math.hypot(r.x,r.z)-MOUND_RADIUS,2)*.5;
        projected.copy(a.group.position).project(camera);
        if(r.age>.8&&(Math.abs(projected.x)>1.3||projected.y< -1.4||Math.hypot(r.x,r.z)>MOUND_RADIUS+4)){
          remove(a);actors.splice(i,1);rolledAway++;continue;
        }
      }else{
        wander(a,dt);
        a.ground=floorY(a.group.position.x,a.group.position.z);
        if(a.falling){const t=Math.min(1,a.age/.95);a.group.position.y=a.ground+4.5*(1-t*t);scale=Math.min(1,a.age*6);}
        else {scale=Math.max(.001,1-Math.exp(-a.age*9)*Math.cos(a.age*13));a.group.position.y=a.ground;}
        if(!a.landed&&a.age>(a.falling?.95:.18)){
          a.landed=true;cushion.hit(a.group.position.x,a.group.position.z,a.falling?1.4:.65);
          // A landing topples a nearby settled character; solitary dancers stay.
          const nearby=actors.filter(other=>other!==a&&!other.rolling&&other.landed&&other.age>1&&Math.hypot(other.group.position.x-a.group.position.x,other.group.position.z-a.group.position.z)<2.2);
          if(nearby.length){nearby.sort((a,b)=>b.age-a.age);beginRoll(nearby[0]);}
        }
      }
      a.group.scale.setScalar(Math.max(.001,scale));a.mixer.update(dt);
      const compression=a.landed&&!a.rolling?Math.sin(Math.max(0,a.age-(a.falling?.95:.18))*12)*Math.exp(-Math.max(0,a.age-(a.falling?.95:.18))*5)*.045:0;
      a.group.scale.y*=1-compression;a.group.scale.x*=1+compression*.5;
      a.shadow.position.set(a.group.position.x,floorY(a.group.position.x,a.group.position.z)+.02,a.group.position.z);
      a.shadow.material.opacity=a.falling&&!a.landed?Math.max(.15,1-(a.group.position.y-a.ground)/5):1;
      a.shadow.scale.setScalar(a.rolling?1.2:.85);
      const rippleAge=Math.max(0,a.age-(a.falling?.95:.18));
      a.ring.visible=a.landed&&rippleAge<3.2;a.ring.scale.setScalar(2.4);a.ring.material.userData.age.value=rippleAge;
    }
    const nw=renderer.domElement.clientWidth||innerWidth,nh=renderer.domElement.clientHeight||innerHeight;
    if(width!==nw||height!==nh){width=nw;height=nh;renderer.setSize(width,height,false);camera.aspect=width/height;camera.fov=width<height?68:48;camera.position.z=width<height?27:21;camera.lookAt(0,1.1,-2);camera.updateProjectionMatrix();}
    renderer.render(scene,camera);
    Object.assign(stats,{mode:'overflow',castReady:loaded,castLoaded:templates.size,castKinds:{...totals},population:actors.reduce((p,a)=>(p[a.config.id]=(p[a.config.id]||0)+1,p),{} as Record<string,number>),actions:actors.map(a=>({character:a.config.id,clip:a.clip,falling:a.falling,walking:!!a.walking,x:a.group.position.x,z:a.group.position.z})),rolling:actors.filter(a=>a.rolling).length,rolledAway,cushionImpacts:cushion.impacts.length,objects:actors.length,held:notes.size,queued:pending.length,energy:energy.value,draws:renderer.info.render.calls,geometries:renderer.info.memory.geometries,triangles:renderer.info.render.triangles,seconds:time.value,aspect:camera.aspect});
  }};
}
