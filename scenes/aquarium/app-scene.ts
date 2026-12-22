import * as T from '../shared-pool/vendor/three.module.js';
import {createAquariumLogo} from './logo.js?v=opal61';
import {createFish} from './fish.js?v=opal61';
import {createOptics} from './optics.js?v=opal61';
import {createWater} from './water.js?v=opal61';
import {createPerformanceLights} from './performance.js?v=opal61';
import {createLightRig} from './light-rig.js?v=opal61';
import type {AquariumSettings} from './optics.js';
import {currentExpression} from '../../src/input/note-expression.js';

// Several fish share the same body and fin geometries. A material can also
// appear on more than one mesh (eyes, the metal outlines of the badge).
function disposeMeshes(root:T.Scene){
  const resources=new Set<T.BufferGeometry|T.Material>();
  root.traverse(object=>{
    if(!(object instanceof T.Mesh || object instanceof T.Points))return;
    resources.add(object.geometry);
    const material=object.material;
    if(Array.isArray(material))for(const item of material)resources.add(item);
    else resources.add(material);
  });
  for(const resource of resources)resource.dispose();
  root.clear();
}

export function create(canvas:HTMLCanvasElement,getSettings:()=>AquariumSettings){
  canvas.dataset.revision='opal61';
  const renderer=new T.WebGLRenderer({canvas,antialias:false,alpha:false});
  renderer.setPixelRatio(Math.min(devicePixelRatio,1.5));
  // The picture governor's scale (setRenderScale): multiplies the pixel ratio resize() chooses; at 1 it is exactly that.
  let renderScale=1;
  const scene=new T.Scene(),camera=new T.PerspectiveCamera(36.87,1,.1,40);camera.position.set(0,0,15);
  let disposed=false,geometryReady=false,texturesReady=false;
  const markReady=()=>{if(!disposed&&geometryReady&&texturesReady&&!canvas.dataset.error)canvas.dataset.ready='true';};
  const loading=new T.LoadingManager();
  loading.onLoad=()=>{texturesReady=true;markReady();};
  loading.onError=url=>{if(disposed)return;canvas.dataset.error='Aquarium asset could not load: '+url;canvas.dataset.ready='false';};
  const loader=new T.TextureLoader(loading);
  const atlas=loader.load(new URL('./assets/fish-atlas.png',import.meta.url).href,()=>{if(!disposed)canvas.dataset.loaded='true';});atlas.colorSpace=T.SRGBColorSpace;
  const tank=loader.load(new URL('./assets/tank-photo.png',import.meta.url).href);tank.colorSpace=T.SRGBColorSpace;

  const glass=loader.load(new URL('./assets/glass-surface.png',import.meta.url).href);glass.colorSpace=T.SRGBColorSpace;
  const performance=createPerformanceLights(),lightRig=createLightRig(renderer,scene,performance.uniforms);
  const school=createFish(scene,atlas,{lightRig}),water=createWater(performance.uniforms),optics=createOptics(renderer,scene,camera,tank,lightRig,glass,water);
  const logo=createAquariumLogo(scene);
  const room=loader.load(new URL('./assets/room-reflection.png',import.meta.url).href,texture=>{if(disposed)return;optics.loadEnvironment(texture);scene.environment=texture;});room.colorSpace=T.SRGBColorSpace;
  school.ready.then(()=>{geometryReady=true;markReady();}).catch(error=>{if(disposed)return;canvas.dataset.error=error.message;console.error(error);});
  const held=new Map<number,number>(),noteWaves=new Map<number,number>();
  let active=false,time=0,energy=0,impulse=0,width=0,height=0,waveIndex=0,frames=0,elapsedTotal=0;
  function resize(){const rect=canvas.getBoundingClientRect();const w=Math.max(1,Math.round(rect.width)),h=Math.max(1,Math.round(rect.height));if(w===width&&h===height)return;
    width=w;height=h;renderer.setPixelRatio(Math.min(devicePixelRatio,1.5,Math.sqrt(1600000/(w*h)))*renderScale);renderer.setSize(w,h,false);camera.aspect=w/h;camera.updateProjectionMatrix();
    const size=renderer.getDrawingBufferSize(new T.Vector2());optics.resize(size.x,size.y);
  }
  function noteOn(note:number,velocity=.7,x=.5,y=.5,positioned=false){if(!active)return;
    const v=T.MathUtils.clamp(Number(velocity)||.7,0,1);held.set(note,v);impulse=Math.min(1.8,impulse+v*.75);
    // A positioned note's (x, y) are fractions of the scene's opening, which this canvas fills (bottom up).
    if(!positioned){x=.15+(Math.abs(Number(note)||60)%12)/12*.7;y=.35+(Math.abs(Number(note)||60)%5)*.08;}
    x=T.MathUtils.clamp(x,0,1);y=T.MathUtils.clamp(y,0,1);
    performance.noteOn(note,v,x,y);
    const slot=waveIndex++%8;
    for(const [oldNote,oldSlot] of noteWaves)if(oldSlot===slot)noteWaves.delete(oldNote);
    noteWaves.set(note,slot);
    optics.waves[slot].set(T.MathUtils.clamp(x,0,1),T.MathUtils.clamp(y,0,1),0,v);
  }
  return {
    // The registry retires a scene before losing its context. A normal switch
    // only hides it, keeping the renderer, assets and history available.
    dispose(){
      if(disposed)return;
      disposed=true;
      active=false;
      held.clear();
      noteWaves.clear();
      try{
        school.dispose();
        optics.dispose();
        lightRig.dispose();
        disposeMeshes(scene);
        disposeMeshes(water.scene);
        scene.environment=null;
        for(const texture of [atlas,tank,glass,room])texture.dispose();
      }finally{
        // Unregister Three's context handlers even if a resource failed to release.
        renderer.dispose();
      }
    },
    setActive(value:boolean){if(disposed||active===value)return;active=value;canvas.style.display=value?'block':'none';if(value){resize();optics.reset();}else{held.clear();noteWaves.clear();performance.reset();energy=impulse=0;optics.waves.forEach(w=>w.w=0);renderer.setSize(1,1,false);width=height=0;}},
    noteOn,
    // The picture governor (src/core/scene-quality.ts): the canvas and the optics targets follow (resize()).
    setRenderScale(scale:number){const next=Math.min(1,Math.max(.25,Number(scale)||1));if(next===renderScale)return;renderScale=next;if(active){width=height=0;resize();}},
    noteOff(note:number){performance.noteOff(note);held.delete(note);noteWaves.delete(note);},
    move(note:number,x:number,y:number){if(!held.has(note))return;impulse=Math.min(1.2,impulse+.018);
      // A held note whose wave slot a later note took has none: the index is undefined, and so is w.
      const w:T.Vector4|undefined=optics.waves[noteWaves.get(note) as number];if(!w)return;
      const px=T.MathUtils.clamp(x,0,1),py=T.MathUtils.clamp(y,0,1);
      performance.move(note,px,py);w.x+=(px-w.x)*.12;w.y+=(py-w.y)*.12;w.z=Math.min(w.z,.8);
    },
    frame(elapsed:number){if(!active)return;resize();const dt=Math.max(0,Math.min(elapsed,.05)),settings=getSettings();time+=dt;camera.position.x=Math.sin(time*.037)*.065;camera.position.y=Math.sin(time*.023)*.022;camera.lookAt(0,0,0);camera.updateMatrixWorld();
      impulse*=Math.exp(-dt*1.9);let sustain=0;for(const v of held.values())sustain+=v*.15;
      const music=currentExpression();const target=Math.min(1.4,impulse+Math.min(.55,sustain)+(music?.energy||0)*.28);
      energy+=(target-energy)*(1-Math.exp(-dt*(target>energy?8:1.9)));
      optics.waves.forEach(w=>{w.z+=dt;});
      performance.step(dt,width/height,settings.aquariumPrism??.65,settings.aquariumLook==='opal');
      logo.step(time,dt,width/height,energy,settings.aquariumLook==='opal');
      school.step(time,dt,width/height,energy,settings.aquariumPace??.65,settings.aquariumWarmth??.18,.25+(settings.aquariumLight??.8)*.95,settings.aquariumDepth??.95,settings.aquariumLook==='opal'?1:0);water.step(time,energy,renderer.getPixelRatio(),settings.aquariumDepth??.95);optics.render(time,energy,settings);
      frames++;elapsedTotal+=elapsed;if(elapsedTotal>1.5){canvas.dataset.fps=(frames/elapsedTotal).toFixed(1);frames=0;elapsedTotal=0;}
      canvas.dataset.look=settings.aquariumLook==='opal'?'opal':'original';canvas.dataset.neon=performance.level.toFixed(3);canvas.dataset.film=String(settings.aquariumFilm??0);canvas.dataset.prism=String(settings.aquariumPrism??0);canvas.dataset.time=time.toFixed(2);canvas.dataset.energy=energy.toFixed(3);canvas.dataset.held=String(held.size);canvas.dataset.fish=String(school.fish.length);
    }
  };
}
