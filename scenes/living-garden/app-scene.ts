import * as T from '../shared-pool/vendor/three.module.js';
import {createGarden} from './botany.js';
import {createRain} from './rain.js';
import {createGrass} from './grass.js';
import {createOptics} from './optics.js';
import {createQuality} from './quality.js';
import {createMusicalResponse} from './response.js';
import type {Petal} from './botany.js';
import {currentExpression} from '../../src/input/note-expression.js';
/** The garden's look settings (the scene host's settings(); a look sets them, scene-catalog.js). */
interface GardenSettings { gardenBreeze?: number; gardenRain?: number; gardenSoftness?: number }

// The app owns audio, input, recording and the animation clock.
export function create(canvas: HTMLCanvasElement,getSettings: () => GardenSettings){
  const renderer=new T.WebGLRenderer({canvas,antialias:false}); // Output is one full-screen quad; the scene renders offscreen.
  let ownedQuality: ReturnType<typeof createQuality> | undefined;
  try {
  const quality=ownedQuality=createQuality(Math.min(devicePixelRatio,1.25));
  renderer.setPixelRatio(quality.ratio);
  const scene=new T.Scene(),camera=new T.PerspectiveCamera(34,1,.1,50);
  scene.add(new T.HemisphereLight('#dce9f4','#40512c',1.5));
  const sun=new T.DirectionalLight('#fff0c3',3.2);sun.position.set(3.5,6,-1.5);scene.add(sun);
  const fill=new T.DirectionalLight('#bdd9ff',1.2);fill.position.set(-3,3,5);scene.add(fill);
  const tissue=new T.TextureLoader().load(new URL('./assets/poppy-tissue.png',import.meta.url).href);
  tissue.anisotropy=Math.min(8,renderer.capabilities.getMaxAnisotropy());
  const grass=createGrass(scene),garden=createGarden(scene,tissue),rain=createRain(scene,garden),optics=createOptics(renderer,scene,camera),response=createMusicalResponse();
  let disposed=false,active=false,time=0,width=0,height=0,measureFrames=0,measureTime=0,measureCPU=0;
  const gaze=new T.Vector2(),aim=new T.Vector2(),projection=new T.Vector3();
  const held=new Set(),hitRay=new T.Raycaster(),hitPointer=new T.Vector2();
  function resize(){const rect=canvas.getBoundingClientRect();const w=Math.max(1,Math.round(rect.width)),h=Math.max(1,Math.round(rect.height));if(width===w&&height===h)return;
    width=w;height=h;renderer.setSize(width,height,false);camera.aspect=width/height;
    camera.position.set(.15,2.7,width<700?12.8:9.6);camera.lookAt(.15,1,0);camera.updateProjectionMatrix();
    const size=renderer.getDrawingBufferSize(new T.Vector2());optics.resize(size.x,size.y);
  }
  function noteOn(note: number,velocity: number,x: number,y: number,positioned=false){if(disposed||!active)return;
    let flower=garden.flowers[Math.floor(Math.abs(note))%garden.flowers.length];
    if(positioned){
      // (x, y) are fractions of the scene's opening, which this canvas fills (bottom up).
      const localX=x,localY=y;
      hitPointer.set(localX*2-1,localY*2-1);hitRay.setFromCamera(hitPointer,camera);
      const hit=hitRay.intersectObjects(garden.colliders,false)[0];if(hit)flower=(hit.object.userData.petal as Petal).flower;
    }
    projection.copy(flower.center).project(camera);
    response.press(note,note,velocity,positioned?x:T.MathUtils.clamp(projection.x*.5+.5,.1,.9),positioned?y:T.MathUtils.clamp(projection.y*.5+.5,.1,.9));
    held.add(note);const touch=.03+Math.pow(velocity,1.5)*.97;flower.velocity+=touch*.22;for(const petal of flower.petals)petal.velocity+=touch*.28;
    rain.shower(flower.center.x,flower.center.z,flower.center.y,velocity,flower);optics.splash(velocity);
  }
  return {
    setActive(value: boolean){if(disposed)return;active=value;canvas.style.display=value?'block':'none';if(!value){held.clear();response.releaseAll();aim.set(0,0);optics.release();renderer.setSize(1,1,false);width=height=0;}else resize();},
    noteOn,
    noteOff(note: number){if(disposed)return;held.delete(note);response.release(note);if(!held.size)aim.set(0,0);},
    move(note: number,x: number,y: number){if(!disposed&&active&&held.has(note))aim.set(x*2-1,y*2-1);},
    frame(elapsed: number){if(disposed||!active)return;const cpuStart=performance.now(),changed=quality.step(elapsed);if(disposed)return;if(changed){renderer.setPixelRatio(quality.ratio);width=0;}resize();const dt=Math.max(0,Math.min(elapsed,.035)),settings=getSettings();if(disposed)return;time+=dt;
      gaze.lerp(aim,1-Math.exp(-dt*3.5));camera.position.x=.15+gaze.x*.24;camera.position.y=2.7+gaze.y*.12;camera.lookAt(.15+gaze.x*.06,1+gaze.y*.03,0);
      const gesture=response.step(dt),musical=currentExpression();
      if(musical)gesture.energy=musical.energy;
      const breeze=(settings.gardenBreeze??.75)*(1+(musical?.sustain||0)*.22);garden.step(dt,time,breeze,0);grass.step(time,breeze);rain.step(dt,time,settings.gardenRain??.16,breeze);
      optics.render(time,settings.gardenSoftness??.14,gesture,settings.gardenRain??.16);
      measureFrames++;measureTime+=elapsed;measureCPU+=performance.now()-cpuStart;
      if(measureTime>=2){canvas.dataset.pixelRatio=quality.ratio.toFixed(2);canvas.dataset.fps=(measureFrames/measureTime).toFixed(1);canvas.dataset.cpuMs=(measureCPU/measureFrames).toFixed(1);measureFrames=0;measureTime=0;measureCPU=0;}
      canvas.dataset.energy=gesture.energy.toFixed(3);canvas.dataset.impacts=String(rain.totalImpacts);canvas.dataset.held=String(held.size);
    },
    dispose(){if(disposed)return;disposed=true;active=false;try{quality.dispose?.();}finally{renderer.dispose();}}
  };
  } catch(error) {
    try{ownedQuality?.dispose?.();}catch{}
    try{renderer.dispose();}catch{}
    throw error;
  }
}
