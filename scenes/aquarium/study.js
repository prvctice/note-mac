import {create} from './app-scene.js?v=opal61';
import {createRustWaterBackend} from '../systems/rust-water.js';
import {installRustWater} from '../systems/water.js';
// This standalone realm does not execute the website's Rust bootstrap.
const waterResponse=await fetch(new URL('../../assets/wasm/note_core.wasm',import.meta.url));
if(!waterResponse.ok)throw new Error('Rust water core could not load (HTTP '+waterResponse.status+').');
const {instance:waterInstance}=await WebAssembly.instantiate(await waterResponse.arrayBuffer());
installRustWater(createRustWaterBackend(waterInstance.exports));
const canvas=document.querySelector('canvas');
const settings={aquariumLook:'opal',aquariumFilm:.85,aquariumPrism:.65,aquariumGlass:0,aquariumSoftness:.70,aquariumStretch:.78,aquariumPace:.85,aquariumWarmth:.18,aquariumDepth:.95,aquariumLight:.8};
try{const saved=new URLSearchParams(location.search).has('glass')?{}:JSON.parse(localStorage.getItem('aquarium-study')||'{}');for(const key of Object.keys(settings))if(Number.isFinite(saved[key]))settings[key]=Math.max(0,Math.min(key==='aquariumPace'?1.5:1,saved[key]));}catch{}
try{const saved=JSON.parse(localStorage.getItem('aquarium-study')||'{}');if(['original','opal'].includes(saved.aquariumLook))settings.aquariumLook=saved.aquariumLook;}catch{}
const requestedLook=new URLSearchParams(location.search).get('look');
if(['original','opal'].includes(requestedLook))settings.aquariumLook=requestedLook;
function remember(){if(new URLSearchParams(location.search).has('glass'))return;localStorage.setItem('aquarium-study',JSON.stringify(settings));}
settings.aquariumOpticalGlass=new URLSearchParams(location.search).get('glass')!=='legacy';
const scene=create(canvas,()=>settings);scene.setActive(true);
let last=performance.now(),sound=true,demoTimer=null;
let audio,engineReady,engine;
const down=new Set(),pointerNotes=new Map(),presses=new Map();
const scale=[48,50,52,55,57,60,62,64,67];

async function loadPiano(ctx){
  const [module]=await Promise.all([
    fetch(new URL('../../assets/wasm/note_engine.wasm',import.meta.url)).then(async response=>{
      if(!response.ok)throw Error('Build the NOTE web engine to play this study.');
      return WebAssembly.compile(await response.arrayBuffer());
    }),
    ctx.audioWorklet.addModule(new URL('../../src/web/engine-processor.js',import.meta.url)),
  ]);
  const node=new AudioWorkletNode(ctx,'note-engine',{numberOfInputs:0,numberOfOutputs:1,outputChannelCount:[2],processorOptions:{module}});
  await new Promise((resolve,reject)=>{
    const fail=message=>{
      node.disconnect();
      node.port.close();
      if(engine===node){
        engine=engineReady=null;
        presses.clear();
        document.querySelector('#status').textContent=message;
      }
      reject(Error(message));
    };
    node.onprocessorerror=()=>fail('The piano engine stopped.');
    node.port.onmessage=({data})=>{
      if(data.type==='error'){fail(data.error);return;}
      if(data.type!=='ready')return;
      const index=data.instruments.findIndex(instrument=>instrument.id==='note-piano');
      if(index<0){fail('The stock piano is missing.');return;}
      node.port.postMessage({type:'select',index});
      resolve();
    };
    node.connect(ctx.destination);
  });
  engine=node;
  return node;
}
async function play(note,velocity=.7,x=.5,y=.5){
  scene.noteOn(note,velocity,x,y,true);
  down.add(note);
  document.querySelector('#status').textContent='Light follows the notes.';
  if(!sound)return;
  releaseVoice(note);
  const press={sounding:false};
  presses.set(note,press);
  try{
    audio??=new AudioContext();
    engineReady??=loadPiano(audio).catch(error=>{engineReady=null;throw error;});
    const [node]=await Promise.all([engineReady,audio.resume()]);
    if(presses.get(note)!==press)return;
    node.port.postMessage({type:'on',key:note,velocity});
    press.sounding=true;
  }catch(error){document.querySelector('#status').textContent=error.message;}
}
function releaseVoice(note){
  if(presses.get(note)?.sounding)engine.port.postMessage({type:'off',key:note});
  presses.delete(note);
}
function release(note){down.delete(note);scene.noteOff(note);releaseVoice(note);}
for(const key of ['softness','stretch','pace','depth','light','film','prism']){
  const input=document.querySelector('#'+key),setting='aquarium'+key[0].toUpperCase()+key.slice(1);input.value=settings[setting];input.oninput=e=>{settings[setting]=+e.target.value;remember();};
}
const look=document.querySelector('#aquarium-look');look.value=settings.aquariumLook;look.onchange=e=>{settings.aquariumLook=e.target.value;remember();};
document.querySelector('#look').onchange=e=>{settings.aquariumGlass=e.target.value==='fluted'?.95:0;settings.aquariumWarmth=e.target.value==='green'?1:.18;remember();};
document.querySelector('#look').value=settings.aquariumGlass>.5?'fluted':settings.aquariumWarmth>.5?'green':'clear';
document.querySelector('#sound').onclick=e=>{sound=!sound;e.target.textContent=sound?'Sound on':'Sound off';e.target.setAttribute('aria-pressed',String(sound));if(!sound)for(const n of down)releaseVoice(n);};
document.querySelector('#reveal').onclick=e=>{document.body.classList.toggle('clean');e.target.textContent=document.body.classList.contains('clean')?'Show controls':'Hide controls';};
function stopDemo(){clearInterval(demoTimer);demoTimer=null;for(const n of down)release(n);document.querySelector('#demo').textContent='Play a little';}
document.querySelector('#demo').onclick=()=>{if(demoTimer){stopDemo();return;}let beat=0;const notes=[48,55,60,64,52,59,62,67,45,52,57,60,43,50,55,62];
  const tick=()=>{const n=notes[beat++%notes.length];play(n,.5+(beat%3)*.13,.2+(beat%7)*.1,.3+(beat%4)*.12);setTimeout(()=>release(n),1100);};tick();demoTimer=setInterval(tick,630);document.querySelector('#demo').textContent='Stop music';};
canvas.onpointerdown=e=>{canvas.setPointerCapture(e.pointerId);const n=scale[Math.min(8,Math.floor(e.clientX/innerWidth*9))];pointerNotes.set(e.pointerId,n);play(n,.8,e.clientX/innerWidth,1-e.clientY/innerHeight);};
canvas.onpointermove=e=>{if(!pointerNotes.has(e.pointerId))return;const n=scale[Math.min(8,Math.floor(e.clientX/innerWidth*9))],old=pointerNotes.get(e.pointerId);if(n!==old){release(old);pointerNotes.set(e.pointerId,n);play(n,.65,e.clientX/innerWidth,1-e.clientY/innerHeight);}else scene.move(n,e.clientX/innerWidth,1-e.clientY/innerHeight);};
function pointerUp(e){if(pointerNotes.has(e.pointerId)){release(pointerNotes.get(e.pointerId));pointerNotes.delete(e.pointerId);}}
canvas.onpointerup=pointerUp;canvas.onpointercancel=pointerUp;
addEventListener('keydown',e=>{if(e.repeat||e.target.matches('input,select,button'))return;const i='asdfghjkl'.indexOf(e.key.toLowerCase());if(i>=0){e.preventDefault();play(scale[i],.78,.15+i*.08,.5);}});
addEventListener('keyup',e=>{const i='asdfghjkl'.indexOf(e.key.toLowerCase());if(i>=0)release(scale[i]);});
addEventListener('blur',()=>{stopDemo();pointerNotes.clear();for(const n of down)release(n);});
function frame(now){scene.frame((now-last)/1000);last=now;requestAnimationFrame(frame);}requestAnimationFrame(frame);
