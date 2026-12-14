import * as T from '../shared-pool/vendor/three.module.js';
import {createGarden} from './botany.js';
import {createRain} from './rain.js';
import {createGrass} from './grass.js';
import {createOptics} from './optics.js';
import {createMusicalResponse} from './response.js';
const canvas=document.querySelector('canvas');
const renderer=new T.WebGLRenderer({canvas,antialias:true,powerPreference:'high-performance'});
renderer.setPixelRatio(Math.min(devicePixelRatio,1.5));
const scene=new T.Scene(),camera=new T.PerspectiveCamera(34,1,.1,50);
scene.add(new T.HemisphereLight('#dce9f4','#40512c',1.5));
const sun=new T.DirectionalLight('#fff0c3',3.2);sun.position.set(3.5,6,-1.5);scene.add(sun);
const fill=new T.DirectionalLight('#bdd9ff',1.2);fill.position.set(-3,3,5);scene.add(fill);
const tissue=new T.TextureLoader().load('./assets/poppy-tissue.png');tissue.anisotropy=Math.min(8,renderer.capabilities.getMaxAnisotropy());
const grass=createGrass(scene);
const garden=createGarden(scene,tissue),rain=createRain(scene,garden),optics=createOptics(renderer,scene,camera);
const state={rain:.16,breeze:.75,softness:.14,paused:false};
const response=createMusicalResponse();
const gaze=new T.Vector2(),gazeTarget=new T.Vector2();
let time=0,last=performance.now(),frames=0,elapsed=0;
function resize(){renderer.setSize(innerWidth,innerHeight);camera.aspect=innerWidth/innerHeight;
  camera.position.set(.15,2.7,innerWidth<700?12.8:9.6);camera.lookAt(.15,1.0,0);camera.updateProjectionMatrix();
  const size=renderer.getDrawingBufferSize(new T.Vector2());optics.resize(size.x,size.y);}
addEventListener('resize',resize);resize();
for(const name of ['rain','breeze','softness'])document.querySelector('#'+name).oninput=e=>state[name]=+e.target.value;
document.querySelector('#cycle').onclick=e=>{state.paused=!state.paused;e.target.textContent=state.paused?'Resume':'Pause';};
const projection=new T.Vector3();
function play(note=60,velocity=.7,id=note,screenPoint=null){if(state.paused)return;
  const f=garden.flowers[Math.abs(note)%garden.flowers.length];
  projection.copy(f.center).project(camera);
  const x=screenPoint?.x??T.MathUtils.clamp(projection.x*.5+.5,.1,.9);
  const y=screenPoint?.y??T.MathUtils.clamp(projection.y*.5+.5,.1,.9);
  const localInput=String(id).startsWith('key')||String(id).startsWith('pointer');
  response.press(id,localInput?48+Math.min(note,8)*4.5:note,velocity,x,y);
  // A musical breath is immediate; the physical rain follows it onto the petals.
  f.velocity+=velocity*.22;for(const p of f.petals)p.velocity+=velocity*.28;
  rain.shower(f.center.x,f.center.z,f.center.y,velocity,f);optics.splash(velocity);
}
const pointer=new T.Vector2(),ray=new T.Raycaster();
const dragging=new Set();let lastBrushed=-1,lastBrushTime=-1;
function touchFlower(e,force=false){
  pointer.set(e.clientX/innerWidth*2-1,1-e.clientY/innerHeight*2);ray.setFromCamera(pointer,camera);
  const hits=ray.intersectObjects(garden.colliders,false);
  const note=hits.length?hits[0].object.userData.petal.flower.id:Math.floor(e.clientX/innerWidth*12);
  if(force||(note!==lastBrushed&&time-lastBrushTime>.12)){
    play(note,force?.85:.65,'pointer'+e.pointerId,{x:e.clientX/innerWidth,y:1-e.clientY/innerHeight});lastBrushed=note;lastBrushTime=time;
  }
}
canvas.addEventListener('pointerdown',e=>{if(state.paused)return;dragging.add(e.pointerId);canvas.setPointerCapture(e.pointerId);touchFlower(e,true);});
canvas.addEventListener('pointermove',e=>{gazeTarget.set(e.clientX/innerWidth*2-1,1-e.clientY/innerHeight*2);if(dragging.has(e.pointerId)&&!state.paused)touchFlower(e);});
canvas.addEventListener('pointerleave',()=>{if(!dragging.size)gazeTarget.set(0,0);});
function releasePointer(e){response.release('pointer'+e.pointerId);dragging.delete(e.pointerId);if(canvas.hasPointerCapture(e.pointerId))canvas.releasePointerCapture(e.pointerId);gazeTarget.set(0,0);}
addEventListener('pointerup',releasePointer);
addEventListener('pointercancel',releasePointer);
addEventListener('keydown',e=>{if(e.repeat||e.target.matches('textarea,input:not([type="range"]),[contenteditable="true"]'))return;
  const i='asdfghjkl'.indexOf(e.key.toLowerCase());if(i>=0){e.preventDefault();play(i,.8,'key'+e.key.toLowerCase());}});
addEventListener('keyup',e=>response.release('key'+e.key.toLowerCase()));
addEventListener('blur',()=>{response.releaseAll();dragging.clear();gazeTarget.set(0,0);});
addEventListener('vizi-note',e=>play(e.detail?.note??60,e.detail?.velocity??.7,'host'+(e.detail?.note??60)));
addEventListener('vizi-note-off',e=>response.release('host'+(e.detail?.note??60)));
document.querySelector('#midi').onclick=async()=>{const status=document.querySelector('#status');try{
  if(!navigator.requestMIDIAccess)throw Error('MIDI is unavailable in this browser.');
  const access=await navigator.requestMIDIAccess();
  const bind=()=>{for(const input of access.inputs.values())input.onmidimessage=({data:[s,n,v]})=>{
    if((s&240)===144&&v)play(n,v/127,'midi'+n);else if((s&240)===128||((s&240)===144&&!v))response.release('midi'+n);
  };status.textContent=access.inputs.size?'MIDI connected. Hold a note to bend the light.':'Connect a MIDI keyboard to bend the light.';};bind();access.onstatechange=bind;
}catch(e){status.textContent=e.message;}};
// Read-only diagnostics in the page make collision and performance QA repeatable.
const diagnostics={frames:0,impacts:0,fps:0,flowers:garden.flowers.length};
window.gardenDiagnostics=diagnostics;
function frame(now){requestAnimationFrame(frame);const wallDt=Math.max(0,(now-last)/1000);let dt=Math.min(wallDt,.035);last=now;
  if(state.paused)dt=0;time+=dt;const gesture=response.step(dt);
  gaze.lerp(gazeTarget,1-Math.exp(-dt*3.5));camera.position.x=.15+gaze.x*.24;camera.position.y=2.7+gaze.y*.12;
  camera.lookAt(.15+gaze.x*.06,1.0+gaze.y*.03,0);
  garden.step(dt,time,state.breeze,0);grass.step(time,state.breeze);
  rain.step(dt,time,state.rain,state.breeze);
  optics.render(time,state.softness,gesture,state.rain);canvas.dataset.energy=gesture.energy.toFixed(3);
  frames++;elapsed+=wallDt;diagnostics.frames++;diagnostics.impacts=rain.totalImpacts;
  if(elapsed>1){diagnostics.fps=Math.round(frames/elapsed);canvas.dataset.fps=String(diagnostics.fps);canvas.dataset.impacts=String(diagnostics.impacts);canvas.dataset.frames=String(diagnostics.frames);canvas.dataset.noteDrops=String(rain.activeNotes);canvas.dataset.mist=String(rain.impactEnergy.toFixed(3));canvas.dataset.deflection=String(Math.max(...garden.petals.map(p=>Math.abs(p.deflection))));frames=0;elapsed=0;}
}
requestAnimationFrame(frame);
