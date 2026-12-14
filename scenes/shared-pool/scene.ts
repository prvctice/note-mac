import {createPoolBeams} from './beams.js?v=crimson-1';
import {createBallMotion,pushBall,stepBall} from './ball-motion.js';
import {createFloatingLogo} from './logo.js?v=drag-1';
import {createWaterGeometry} from './water-geometry.js';
import * as T from './vendor/three.module.js';
import {createAtmosphere} from './atmosphere.js?v=steady-air';
import {createDreams} from './dreams.js?v=room-light-2';
import {Waves,spring,driftTurn} from './waves.js?v=rotational-drift';
import type {SpringState, Waves as WaterSurface} from '../systems/water.js';
import type {BeamNote} from './beams.js';
import type {DreamsSettings} from './dreams.js';
import type {SceneRegistryNote} from '../../src/core/scene-registry.js';
import type {PoolInstrument} from '../../src/core/instrument.js';
/** What the scene host (or the study page) hands Pool's create(). */
interface PoolHost { canvas: HTMLCanvasElement; surface?: HTMLElement | null; signal?: AbortSignal | null; standalone?: boolean }
type ToyMesh = T.Mesh<T.BufferGeometry, T.MeshPhysicalMaterial>;
type ScreenQuad = T.Mesh<T.PlaneGeometry, T.ShaderMaterial>;
/** A toy mesh file in assets/ducks: 10 numbers per vertex (position, normal, colour, …) and the triangle indices. */
interface ToyMeshData { vertices: number[]; indices: number[] }
interface OrangeBall { mesh: T.Mesh; bob: SpringState; vx: number; vz: number; phase: number }
/** A toy (or the badge) being dragged on the water: its pointer, object, grab offset and the last move's time. */
interface PoolDrag { id: number; target: T.Object3D; offset: T.Vector3; time: number }
// Pool on the scene-registry contract (src/core/scene-registry.js): create(host) builds the room on host.canvas and
// returns the Scene, which the registry loads only when Pool is the scene shown and then frames while it shows.
// host.surface is the playing surface the toys and the water's wake are dragged on (the app's #light-canvas; Pool's
// own canvas takes no pointer events); host.signal ends its listeners. Its notes arrive through the registry's noteOn,
// as every scene's do (the note bus's 'scenes' destination), and light the water once it has loaded and shows; its
// settings are the instrument's sharedPoolSettings (src/core/instrument.ts).
// host.standalone: the lighting study (index.html here, through study.js), which plays the instrument in an iframe
// instead and reaches it through that page's test facade (window.__vizi, ?test).
export function create(host: PoolHost, instrument: PoolInstrument | null = null){
let ownedWaves: WaterSurface | undefined;
let releaseOwnedWater: (()=>void) | undefined;
try {
const app=!host.standalone,signal=host.signal||undefined;
const canvas=host.canvas,input=host.surface || canvas,status=document.querySelector('#status') || document.createElement('span');
// No multisampling on the canvas: every scene pass draws into its own targets (none multisampled), and the canvas only
// ever receives the one full-screen post quad (frame(), below), whose pixels are all fully covered, so a multisampled
// backbuffer resolved to the same picture while costing 4x its memory and bandwidth.
const renderer=new T.WebGLRenderer({canvas,antialias:false});
// The picture governor's scale (setRenderScale below) multiplies the pixel ratio Pool was made with; at 1 it is exactly that.
const baseRatio=Math.min(devicePixelRatio,1.5);
renderer.setPixelRatio(baseRatio);renderer.outputColorSpace=T.SRGBColorSpace;
renderer.toneMapping=T.NoToneMapping;renderer.shadowMap.enabled=true;renderer.shadowMap.type=T.PCFSoftShadowMap;renderer.shadowMap.autoUpdate=false;
// Optional timing instrumentation is active only in the local validation page.
const profiling=new URLSearchParams(location.search).has('check');
const profile: {wave: number[]; gpu: number[]}={wave:[],gpu:[]};const gpuContext=renderer.getContext();
const timerExtension=profiling?gpuContext.getExtension('EXT_disjoint_timer_query_webgl2'):null;
let pendingTimer: WebGLQuery | null=null,activeTimer: WebGLQuery | null=null;
function beginGpuTiming(){if(!timerExtension)return;if(pendingTimer&&gpuContext.getQueryParameter(pendingTimer,gpuContext.QUERY_RESULT_AVAILABLE)){if(profile.gpu.length<3000&&!gpuContext.getParameter(timerExtension.GPU_DISJOINT_EXT))profile.gpu.push(gpuContext.getQueryParameter(pendingTimer,gpuContext.QUERY_RESULT)/1e6);gpuContext.deleteQuery(pendingTimer);pendingTimer=null;}if(!pendingTimer){activeTimer=gpuContext.createQuery();gpuContext.beginQuery(timerExtension.TIME_ELAPSED_EXT,activeTimer);}}
function endGpuTiming(){if(activeTimer){gpuContext.endQuery(timerExtension!.TIME_ELAPSED_EXT);pendingTimer=activeTimer;activeTimer=null;}}
const scene=new T.Scene();scene.background=new T.Color('#102628');scene.fog=new T.FogExp2('#173332',.018);
const camera=new T.PerspectiveCamera(42,1,.08,60),aim=new T.Vector3(0,-.12,0);
camera.position.set(0,5.6,4.9);camera.lookAt(aim);
const mirror=camera.clone(),waves=ownedWaves=new Waves(),size=waves.size;
canvas.dataset.waterBackend=waves.backend;
let surfaceDisposed=false;
function disposeWater(){if(surfaceDisposed)return;surfaceDisposed=true;waves.dispose();}
releaseOwnedWater=disposeWater;
const waveTexture=new T.DataTexture(waves.height,waves.n,waves.n,T.RedFormat,T.FloatType);
waveTexture.minFilter=waveTexture.magFilter=T.LinearFilter;waveTexture.needsUpdate=true;
// Three's standard light loop evaluates the BRDF even when a light contributes
// exactly zero. Keep fixed light slots (no shader recompiles on note attacks),
// but skip that work for inactive lights and fragments beyond their range.
function skipInactiveLights(shader: T.ShaderSource){
 shader.fragmentShader=shader.fragmentShader.replace('#include <lights_fragment_begin>',T.ShaderChunk.lights_fragment_begin.replaceAll('RE_Direct( directLight,','if ( directLight.visible ) RE_Direct( directLight,'));
}
const materials=[];
function box(w: number,h: number,d: number,material: T.Material,x: number,y: number,z: number){const mesh=new T.Mesh(new T.BoxGeometry(w,h,d),material);mesh.position.set(x,y,z);mesh.receiveShadow=true;scene.add(mesh);return mesh;}
// Recessed ceramic and grout are real pool surfaces, lit by the same lamps as the duck.
const tileCanvas=document.createElement('canvas');tileCanvas.width=tileCanvas.height=1024;
const tc=tileCanvas.getContext('2d')!;tc.fillStyle='#637c78';tc.fillRect(0,0,1024,1024);
for(let y=0;y<8;y++)for(let x=0;x<8;x++){const l=123+((x*7+y*11)%5);tc.fillStyle=`rgb(${l-16},${l+20},${l+15})`;tc.fillRect(x*128+2,y*128+.5,124,127);tc.fillStyle='#b0c1b533';tc.fillRect(x*128+3,y*128+1,122,.3);}
const tileTexture=new T.CanvasTexture(tileCanvas);tileTexture.colorSpace=T.SRGBColorSpace;tileTexture.wrapS=tileTexture.wrapT=T.RepeatWrapping;tileTexture.repeat.set(18,4.7);tileTexture.anisotropy=4;
const tileMaterial=new T.MeshStandardMaterial({map:tileTexture,roughness:.48,metalness:0});
tileMaterial.onBeforeCompile=shader=>{skipInactiveLights(shader);shader.uniforms.waveField={value:waveTexture};shader.uniforms.fieldSize={value:size};
 shader.vertexShader=shader.vertexShader.replace('#include <common>','#include <common>\nvarying vec3 poolWorld;').replace('#include <worldpos_vertex>','#include <worldpos_vertex>\npoolWorld=(modelMatrix*vec4(transformed,1.)).xyz;');
 shader.fragmentShader=shader.fragmentShader.replace('#include <common>','#include <common>\nuniform sampler2D waveField;uniform float fieldSize;varying vec3 poolWorld;');
 shader.fragmentShader=shader.fragmentShader.replace('#include <dithering_fragment>',`vec2 uv=poolWorld.xz/fieldSize+.5;float e=1./160.;float h=texture2D(waveField,uv).r;
 float lap=texture2D(waveField,uv+vec2(e,0)).r+texture2D(waveField,uv-vec2(e,0)).r+texture2D(waveField,uv+vec2(0,e)).r+texture2D(waveField,uv-vec2(0,e)).r-4.*h;
 gl_FragColor.rgb*=clamp(1.-lap*30.,.78,1.6);
 \n#include <dithering_fragment>`);
};
const floor=new T.Mesh(new T.PlaneGeometry(50,50),tileMaterial);floor.rotation.x=-Math.PI/2;floor.position.y=-1.25;floor.receiveShadow=true;scene.add(floor);
const wallMaterial=new T.MeshStandardMaterial({color:'#486763',roughness:.52,map:tileTexture});
// The pool continues beyond the frame; no enclosing walls in this intimate view.
const roomMat=new T.MeshStandardMaterial({color:'#1c302e',roughness:.85,side:T.BackSide});
roomMat.onBeforeCompile=skipInactiveLights;
box(25,13,25,roomMat,0,4,0);
scene.add(new T.HemisphereLight('#adcac1','#112c25',.48));
const key=new T.DirectionalLight('#e0eed6',1.75);key.position.set(-3.5,5.5,-3);key.castShadow=true;
key.shadow.mapSize.set(768,768);key.shadow.camera.left=-6;key.shadow.camera.right=6;key.shadow.camera.top=6;key.shadow.camera.bottom=-6;key.shadow.camera.near=.1;key.shadow.camera.far=18;key.shadow.bias=-.0002;key.shadow.normalBias=.012;key.shadow.radius=4;key.shadow.blurSamples=8;scene.add(key);scene.add(key.target);
const fill=new T.PointLight('#5caaa4',30,14,2);fill.position.set(4,3,-2);scene.add(fill);
const warm=new T.PointLight('#b8c888',10,12,2);warm.position.set(-4,1.8,-5);scene.add(warm);
const lamps=new T.Group();scene.add(lamps);
function lamp(x: number,y: number,z: number,w: number,d: number,color: string,power: number){let m=new T.MeshBasicMaterial({color:new T.Color(color).multiplyScalar(power),side:T.DoubleSide});let light=new T.Mesh(new T.PlaneGeometry(w,d),m);light.rotation.x=Math.PI/2;light.position.set(x,y,z);lamps.add(light);return light;}
lamp(-3.5,5.3,-3,.20,5,'#e5f4d5',7);lamp(-3.1,5.3,-3,.08,5,'#d5ebc5',5);
lamp(3,4.8,-2,3,.25,'#a4e0d5',4);lamp(-1,5,-4,2,1.5,'#b4c5ad',1.2);
// Capture the actual room emitters once; all standard materials share this environment.
const pmrem=new T.PMREMGenerator(renderer);const env=pmrem.fromScene(scene,.025,.1,40);scene.environment=env.texture;pmrem.dispose();
const ballMotion=createBallMotion(),rollAxis=new T.Vector3(),rollDelta=new T.Quaternion(),inverseRoot=new T.Quaternion();let lastBallMove=0;
let floatingLogo: ReturnType<typeof createFloatingLogo> | undefined;
let duck: ToyMesh | undefined;const toys: Record<string, ToyMesh>={};let selectedToy: string | undefined;let toyScale=1;const duckPass={value:0};
const duckRoot=new T.Group();duckRoot.position.set(-.15,-.29,.3);duckRoot.rotation.y=2.3;scene.add(duckRoot);
const orangeRoot=new T.Group();orangeRoot.visible=false;scene.add(orangeRoot);const orangeBalls: OrangeBall[]=[];
const heading={x:2.3,v:0};
const pose=[{x:0,v:0},{x:0,v:0},{x:0,v:0}];
// One small, mipmapped surface texture adds material grain without a screen filter.
const grainBytes=new Uint8Array(128*128*4);let grainSeed=1709;
for(let i=0;i<grainBytes.length;i+=4){grainSeed=(Math.imul(grainSeed,1664525)+1013904223)>>>0;const g=192+(grainSeed>>>27);grainBytes[i]=grainBytes[i+1]=grainBytes[i+2]=g;grainBytes[i+3]=255;}
const rubberGrain=new T.DataTexture(grainBytes,128,128);rubberGrain.wrapS=rubberGrain.wrapT=T.RepeatWrapping;rubberGrain.repeat.set(14,14);rubberGrain.generateMipmaps=true;rubberGrain.minFilter=T.LinearMipmapLinearFilter;rubberGrain.magFilter=T.LinearFilter;rubberGrain.needsUpdate=true;
async function loadToy(kind: string,file: string){const response=await fetch(new URL('../../assets/ducks/'+file,import.meta.url));if(!response.ok)throw Error('Pool toy mesh failed to load');const data: ToyMeshData=await response.json();let p: number[]=[],n: number[]=[],c: number[]=[],uv: number[]=[];
 for(let i=0;i<data.vertices.length;i+=10){let v=data.vertices;p.push(v[i],v[i+2],-v[i+1]);n.push(v[i+3],v[i+5],-v[i+4]);c.push(v[i+6],v[i+7],v[i+8]);uv.push(Math.atan2(v[i],v[i+1])/(2*Math.PI)+.5,v[i+2]/1.5);}
 const geo=new T.BufferGeometry();geo.setAttribute('position',new T.Float32BufferAttribute(p,3));geo.setAttribute('normal',new T.Float32BufferAttribute(n,3));geo.setAttribute('color',new T.Float32BufferAttribute(c,3));geo.setAttribute('uv',new T.Float32BufferAttribute(uv,2));geo.setIndex(data.indices);
 const material=new T.MeshPhysicalMaterial({vertexColors:true,roughness:kind==='ball'?.39:.49,metalness:0,clearcoat:.14,clearcoatRoughness:.3,envMapIntensity:.6,bumpMap:rubberGrain,bumpScale:.002,roughnessMap:rubberGrain});
 material.onBeforeCompile=shader=>{
 skipInactiveLights(shader);
 shader.uniforms.duckPass=duckPass;shader.uniforms.duckWaves={value:waveTexture};
 shader.vertexShader=shader.vertexShader.replace('#include <common>','#include <common>\nvarying vec3 duckWorld;').replace('#include <worldpos_vertex>','#include <worldpos_vertex>\nduckWorld=(modelMatrix*vec4(transformed,1.)).xyz;');
 shader.fragmentShader=shader.fragmentShader.replace('#include <common>','#include <common>\nvarying vec3 duckWorld;uniform float duckPass;uniform sampler2D duckWaves;')
 .replace('#include <clipping_planes_fragment>',`float surfaceHeight=texture2D(duckWaves,duckWorld.xz/14.+.5).r;
 if(duckPass<-.5 && duckWorld.y>surfaceHeight+.002)discard;
 if(duckPass>.5 && duckWorld.y<surfaceHeight-.002)discard;`)
 .replace('#include <color_fragment>','#include <color_fragment>\nfloat wet=1.-smoothstep(-.015,.08,duckWorld.y);diffuseColor.rgb*=mix(1.,.79,wet);');
 };
 if(kind==='ball')geo.translate(0,-.70,0); // Rotate around the inflatable center, not its base.
 const toy=new T.Mesh(geo,material);const scale=kind==='ball'?2.60:1.15;toy.scale.setScalar(scale);toy.position.y=.29*(1-scale)+(kind==='ball'?.70*scale-.70:0);toy.castShadow=toy.receiveShadow=true;toy.visible=false;duckRoot.add(toy);toys[kind]=toy;

}
function selectToy(kind: string){
 kind=['ball','oranges','beams','duck-beams'].includes(kind)?kind:'ducks';if(selectedToy===kind)return;
 if(selectedToy)clearPointers();
 Object.assign(ballMotion,createBallMotion());
 selectedToy=kind;const meshKind=kind==='duck-beams'?'ducks':kind;for(const [name,toy] of Object.entries(toys))toy.visible=name===meshKind;
 orangeRoot.visible=kind==='oranges';duck=toys[meshKind];toyScale=duck?duck.scale.x:.9375;
}
async function loadDuck(){await Promise.all([loadToy('ducks','duck-v2-mesh.json'),loadToy('ball','beach-ball-mesh.json')]);createOrangeBalls();floatingLogo=createFloatingLogo(scene,waves,toys.ball.material);selectToy(app?audio()!.sharedPoolSettings.pet:'ducks');}
function createOrangeBalls(){
 const geo=new T.SphereGeometry(.50625,40,24);
 const mat=toys.ball.material.clone();mat.vertexColors=false;mat.color.set('#eee9db');mat.roughness=.43;mat.clearcoat=.22;
 mat.onBeforeCompile=shader=>{
  (toys.ball.material.onBeforeCompile as (shader: T.ShaderSource) => void)(shader);
  // Measure the wet band from the actual moving surface, not a fixed world height.
  shader.fragmentShader=shader.fragmentShader.replace('float wet=1.-smoothstep(-.015,.08,duckWorld.y);diffuseColor.rgb*=mix(1.,.79,wet);','if(duckPass>-.5 && duckWorld.y<surfaceHeight)discard;float wet=1.-smoothstep(-.015,.028,duckWorld.y-surfaceHeight);diffuseColor.rgb*=mix(1.,.88,wet);if(duckPass<-.5)diffuseColor.rgb*=vec3(.60,.82,.78);');
 };
 const positions=[[-.92,-1.6],[-.15,-1.85],[.74,-1.48],[-1.4,-.8],[-.48,-.91],[.28,-.68],[1.26,-.5],[-1.18,.16],[-.42,-.04],[.53,.24],[1.35,.49],[-.85,1.12],[-.06,.87],[.77,1.31]];
 for(let i=0;i<positions.length;i++){
  const mesh=new T.Mesh(geo,mat);mesh.position.set(positions[i][0]*1.7,-.121875,positions[i][1]*1.7);mesh.castShadow=mesh.receiveShadow=true;orangeRoot.add(mesh);
  orangeBalls.push({mesh,bob:{x:0,v:0},vx:0,vz:0,phase:i*1.7});
 }
}
function updateOrangeBalls(dt: number,time: number){
 orangeRoot.visible=selectedToy==='oranges'&&duckRoot.visible;
 if(!orangeRoot.visible)return;
 for(const ball of orangeBalls){
  const p=ball.mesh.position,grabbed=dragging?.target===ball.mesh;
  if(!grabbed){
   const response=1-Math.exp(-dt*1.8);
   ball.vx+=(waves.currents.sampleX(p.x,p.z)*.32+Math.cos(time*.13+ball.phase)*.018-ball.vx)*response;
   ball.vz+=(waves.currents.sampleZ(p.x,p.z)*.32+Math.sin(time*.11+ball.phase)*.018-ball.vz)*response;
   p.x+=ball.vx*dt;p.z+=ball.vz*dt;
  }
  const h=(waves.sample(p.x-.3375,p.z)+waves.sample(p.x+.3375,p.z)+waves.sample(p.x,p.z-.3375)+waves.sample(p.x,p.z+.3375))*.25;
  p.y=-.121875+spring(ball.bob,h-(grabbed?dip:0),dt,5);
  ball.mesh.rotation.x+=ball.vz*dt/.50625;ball.mesh.rotation.z-=ball.vx*dt/.50625;
  if(Math.abs(ball.bob.v)>.035)waves.impulse(p.x,p.z,T.MathUtils.clamp(-ball.bob.v*dt*.06,-.008,.008),.4125);
 }
 // Soft separation: balls can bump and gather without intersecting or frame bounds.
 for(let i=0;i<orangeBalls.length;i++)for(let j=i+1;j<orangeBalls.length;j++){
  const a=orangeBalls[i],b=orangeBalls[j],dx=b.mesh.position.x-a.mesh.position.x,dz=b.mesh.position.z-a.mesh.position.z,d=Math.hypot(dx,dz);
  if(d>=1.03125)continue;
  const nx=d>1e-5?dx/d:1,nz=d>1e-5?dz/d:0,amount=(1.03125-d)*(1-Math.exp(-dt*12));
  const ga=dragging?.target===a.mesh,gb=dragging?.target===b.mesh;
  if(!ga){a.mesh.position.x-=nx*amount*(gb?1:.5);a.mesh.position.z-=nz*amount*(gb?1:.5);}
  if(!gb){b.mesh.position.x+=nx*amount*(ga?1:.5);b.mesh.position.z+=nz*amount*(ga?1:.5);}
 }
 duckRoot.position.x=orangeBalls.reduce((sum,b)=>sum+b.mesh.position.x,0)/orangeBalls.length;
 duckRoot.position.z=orangeBalls.reduce((sum,b)=>sum+b.mesh.position.z,0)/orangeBalls.length;
}
const reflection=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType});
const refraction=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType});refraction.depthTexture=new T.DepthTexture(1,1,T.UnsignedIntType);
const frameTarget=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType});
const reflectMatrix=new T.Matrix4(),inverseProjection=new T.Matrix4();
const uniforms={waterTint:{value:new T.Vector3(.035,.15,.125)},absorption:{value:new T.Vector3(.65,.23,.15)},waveField:{value:waveTexture},fieldSize:{value:size},reflection:{value:reflection.texture},refraction:{value:refraction.texture},sceneDepth:{value:refraction.depthTexture},reflectMatrix:{value:reflectMatrix},inverseProjection:{value:inverseProjection},viewInverse:{value:camera.matrixWorld},resolution:{value:new T.Vector2()},time:{value:0}};
const waterMaterial=new T.ShaderMaterial({uniforms,vertexShader:`uniform sampler2D waveField;uniform float fieldSize;uniform mat4 reflectMatrix;varying vec3 wPos;varying vec4 reflectionUV;varying vec4 screenPos;
 void main(){vec3 p=position;vec3 flatWorld=(modelMatrix*vec4(p,1.)).xyz;p.z+=texture2D(waveField,flatWorld.xz/fieldSize+.5).r;vec4 w=modelMatrix*vec4(p,1.);wPos=w.xyz;reflectionUV=reflectMatrix*w;screenPos=projectionMatrix*viewMatrix*w;gl_Position=screenPos;}`,
fragmentShader:`precision highp float;uniform sampler2D waveField,reflection,refraction,sceneDepth;uniform float fieldSize,time;uniform mat4 inverseProjection,viewInverse;uniform vec2 resolution;uniform vec3 waterTint,absorption;varying vec3 wPos;varying vec4 reflectionUV;varying vec4 screenPos;
 vec3 scenePosition(vec2 uv){float d=texture2D(sceneDepth,uv).x;vec4 v=inverseProjection*vec4(uv*2.-1.,d*2.-1.,1.);return (viewInverse*vec4(v.xyz/v.w,1.)).xyz;}
 void main(){vec2 uv=wPos.xz/fieldSize+.5;float e=1./160.;float span=fieldSize/160.;
 float dx=(texture2D(waveField,uv+vec2(e,0)).r-texture2D(waveField,uv-vec2(e,0)).r)/(2.*span);
 float dz=(texture2D(waveField,uv+vec2(0,e)).r-texture2D(waveField,uv-vec2(0,e)).r)/(2.*span);
 vec3 N=normalize(vec3(-dx,1.,-dz));vec3 V=normalize(cameraPosition-wPos);
 vec2 screen=screenPos.xy/screenPos.w*.5+.5;
 // Refraction sees only the geometry beneath the water plane, including the duck.
 float nearThickness=length(scenePosition(screen)-wPos);
 vec2 refracted=clamp(screen+vec2(dx,-dz)*.018*clamp(nearThickness,0.,1.5),vec2(.002),vec2(.998));
 vec3 behind=scenePosition(refracted);float thickness=clamp(length(behind-wPos),0.,5.);
 vec3 transmittance=exp(-absorption*thickness);
 vec3 through=texture2D(refraction,refracted).rgb*transmittance+waterTint*(1.-transmittance);
 vec2 reflected=reflectionUV.xy/reflectionUV.w*.5+.5+vec2(dx,dz)*.055;
 vec3 reflectedColor=texture2D(reflection,clamp(reflected,vec2(.002),vec2(.998))).rgb;
 float fresnel=.0204+.9796*pow(1.-max(dot(N,V),0.),5.);
 vec3 color=mix(through,reflectedColor,fresnel);
 // A subtle meniscus picks up the shared light near submerged geometry.
 float contact=1.-smoothstep(.012,.07,thickness);color+=vec3(.12,.18,.14)*contact*.035;
 // Contours are isoheights of the same simulated surface used by refraction
 // and buoyancy. No synthetic terrain or clock-driven contour motion.
 float height=texture2D(waveField,uv).r;
 float level=height*95.;
 float edge=abs(fract(level+.5)-.5);
 float aa=max(fwidth(level),.012);
 float core=1.-smoothstep(.035,.035+aa,edge);
 float glow=exp(-edge*edge/ .035);
 float activity=smoothstep(.0015,.018,length(vec2(dx,dz)));
 float inside=step(0.,uv.x)*step(uv.x,1.)*step(0.,uv.y)*step(uv.y,1.);
 vec3 hologram=mix(vec3(.015,.30,.58),vec3(.025,.48,.32),smoothstep(-.035,.035,height));
 color+=hologram*(core*.055+glow*.10)*activity*inside;
 gl_FragColor=vec4(color,1.);
}`});
const water=new T.Mesh(createWaterGeometry(size),waterMaterial);water.rotation.x=-Math.PI/2;water.renderOrder=1;scene.add(water);
// One final exposure and highlight response, after every material and water pass.
const postScene=new T.Scene(),postCamera=new T.OrthographicCamera(-1,1,1,-1,0,1);
const highlightTarget=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false});
const lightHistory=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false});
const postUniforms={highlights:{value:highlightTarget.texture},historyReady:{value:0},previousImage:{value:lightHistory.texture},grainFrame:{value:0},musicEnergy:{value:0},fogTex:{value:null as T.Texture | null},image:{value:frameTarget.texture},pixel:{value:new T.Vector2()},exposure:{value:1.12}};
postScene.add(new T.Mesh(new T.PlaneGeometry(2,2),new T.ShaderMaterial({uniforms:postUniforms,depthTest:false,depthWrite:false,vertexShader:'varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}',fragmentShader:`uniform sampler2D image,fogTex,previousImage,highlights;uniform vec2 pixel;uniform float exposure,musicEnergy,grainFrame,historyReady;varying vec2 vUv;
vec3 aces(vec3 x){return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.);}
// Preserve the original bright flare; compress only extreme source peaks.
vec3 hot(vec2 uv){return texture2D(highlights,clamp(uv,vec2(.003),vec2(.997))).rgb;}
float grain(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7))+grainFrame*17.13)*43758.5453);}

void main(){vec3 c=texture2D(image,vUv).rgb;vec3 bloom=vec3(0.);
for(int y=-2;y<=2;y++)for(int x=-2;x<=2;x++){bloom+=hot(vUv+vec2(float(x),float(y))*pixel*3.);}
c+=bloom/25.*.13;vec3 halo=vec3(0.);
for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){halo+=hot(vUv+vec2(float(x),float(y))*pixel*(18.+musicEnergy*6.));}
c+=halo/9.*.11;
 // Diffraction follows bright rendered highlights, so sparkles travel with the
 // duck and the light sources instead of appearing at arbitrary screen points.
 vec3 star=vec3(0.);float flareSize=1.+musicEnergy*1.95;
 // Restore the spaced, pixel-like cross and diagonal echoes, slightly wider.
 for(int i=-8;i<=8;i++){float f=float(i),w=exp(-abs(f)*.32);vec2 h=vec2(f*9.,0.)*pixel*flareSize;
 star+=hot(vUv+h)*w*.055;
 star+=hot(vUv+vec2(0.,f*4.)*pixel*flareSize)*w*.04;
 star+=hot(vUv+vec2(f*3.,f*3.)*pixel*flareSize)*w*.022;
 }
 vec3 fringe=vec3(hot(vUv+vec2(2.,0.)*pixel).r,hot(vUv).g,hot(vUv-vec2(2.,0.)*pixel).b);
 c+=star*(.35+musicEnergy*2.5)+fringe*(.08+musicEnergy*.08);vec4 fog=texture2D(fogTex,vUv);c=c*(1.-fog.a)+fog.rgb;c*=1.-.10*dot(vUv-.5,vUv-.5);// Apply the shoulder to luminance as well as channels to retain saturated light.
 vec3 exposed=c*exposure;float peak=max(exposed.r,max(exposed.g,exposed.b));
 vec3 graded=mix(aces(exposed),exposed*(aces(vec3(peak)).r/max(peak,.0001)),.20*smoothstep(2.,7.,peak));
 gl_FragColor=vec4(graded,1.);\n#include <colorspace_fragment>\n
 float luminance=dot(gl_FragColor.rgb,vec3(.2126,.7152,.0722));
 float textureNoise=(grain(floor(gl_FragCoord.xy/1.35))+grain(floor(gl_FragCoord.xy/1.35)+23.7)-1.);
 gl_FragColor.rgb=clamp(gl_FragColor.rgb+textureNoise*.022*(.35+.65*(1.-luminance)),0.,1.);
}` })));
// Compute the six-fetch edge filter once per pixel, not for every flare tap.
const highlightScene=new T.Scene();highlightScene.add(new T.Mesh(new T.PlaneGeometry(2,2),new T.ShaderMaterial({uniforms:postUniforms,depthTest:false,depthWrite:false,vertexShader:'varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}',fragmentShader:`uniform sampler2D image,previousImage;uniform vec2 pixel;uniform float historyReady;varying vec2 vUv;
vec3 hot(vec2 uv){
 uv=clamp(uv,vec2(.003),vec2(.997));vec2 radius=pixel*1.35;
 vec3 source=texture2D(image,uv).rgb*.52;
 source+=(texture2D(image,uv+vec2(radius.x,0.)).rgb+texture2D(image,uv-vec2(radius.x,0.)).rgb+texture2D(image,uv+vec2(0.,radius.y)).rgb+texture2D(image,uv-vec2(0.,radius.y)).rgb)*.12;
 // Only luminous echoes retain a short previous-frame trace; geometry stays crisp.
 vec3 h=max(source-1.25,0.);
 h=mix(h,max(texture2D(previousImage,uv).rgb-1.25,0.),historyReady*.18);
 return h/(1.+max(max(h.r,max(h.g,h.b))-8.,0.)*.06);
}
void main(){gl_FragColor=vec4(hot(vUv),1.);}`})));
// Validation-only A/B switch keeps the previous shader available for timing.
const legacyOptics=profiling&&new URLSearchParams(location.search).has('legacyOptics');
if(legacyOptics){const shader=(highlightScene.children[0] as ScreenQuad).material.fragmentShader;const originalHot=shader.slice(shader.indexOf('vec3 hot('),shader.indexOf('void main()'));(postScene.children[0] as ScreenQuad).material.fragmentShader=(postScene.children[0] as ScreenQuad).material.fragmentShader.replace(/vec3 hot\(vec2 uv\)\{[^}]+\}/,originalHot);}
const historyScene=new T.Scene();historyScene.add(new T.Mesh(new T.PlaneGeometry(2,2),new T.ShaderMaterial({uniforms:{image:{value:frameTarget.texture}},depthTest:false,depthWrite:false,vertexShader:'varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}',fragmentShader:'uniform sampler2D image;varying vec2 vUv;void main(){gl_FragColor=texture2D(image,vUv);}'})));
const dreams=createDreams({scene,floor,tileMaterial,key,fill,warm,lamps,duckRoot,postUniforms,waterUniforms:uniforms,camera,aim});
const beams=createPoolBeams(scene,waves);
const fogPass=createAtmosphere(renderer,camera,frameTarget);postUniforms.fogTex.value=fogPass.texture;
const clipBelow=new T.Plane(new T.Vector3(0,-1,0),.004),clipAbove=new T.Plane(new T.Vector3(0,1,0),.004);
// Sized to its own box, the scene's opening (instrument-frame.css; the split view moves it), not the window; a hidden canvas
// (no box yet) takes the window's. frame() sizes it again whenever its box changes.
let sizedW=0,sizedH=0;
function resize(){let w=canvas.clientWidth||innerWidth,h=canvas.clientHeight||innerHeight;sizedW=canvas.clientWidth;sizedH=canvas.clientHeight;renderer.setSize(w,h,false);camera.aspect=w/h;camera.updateProjectionMatrix();mirror.aspect=camera.aspect;mirror.updateProjectionMatrix();const r=renderer.getPixelRatio();
 frameTarget.setSize(w*r,h*r);lightHistory.setSize(w*r,h*r);highlightTarget.setSize(w*r,h*r);postUniforms.historyReady.value=0;fogPass.resize(w*r,h*r);refraction.setSize(Math.round(w*r*.8),Math.round(h*r*.8));reflection.setSize(Math.round(w*r*.65),Math.round(h*r*.65));postUniforms.pixel.value.set(1/(w*r),1/(h*r));uniforms.resolution.value.set(w*r,h*r);inverseProjection.copy(camera.projectionMatrix).invert();}
// While another scene is showing, the pool keeps 1×1 buffers instead of full-screen ones.
let released=false;
function releaseTargets(){released=true;renderer.setSize(1,1,false);for(const t of [frameTarget,lightHistory,highlightTarget,refraction,reflection])t.setSize(1,1);fogPass.resize(1,1);}
addEventListener('resize',()=>{if(!released)resize();},{signal});resize();
// Pool interaction uses world-space rays and the same wave field as the material.
const raycaster=new T.Raycaster(),pointer=new T.Vector2(),surfacePlane=new T.Plane(new T.Vector3(0,1,0),0),hit=new T.Vector3();let dragging: PoolDrag | null=null,raining=true,sound=false,dip=0;
const noteMap=new Map<string, number>(),noteLights=Array.from({length:8},(): {light: T.PointLight; life: number; strength?: number}=>{const light=new T.PointLight('#b5f0de',0,4,2);scene.add(light);return {light,life:0};});let lightIndex=0,musicAttack=0,musicEnergy=0;
const noteColors=['#16ceb9','#e94770','#167de0','#24be7d','#ee7547','#36a7d8'];
const keys='asdfghjk',notes=[48,50,52,55,57,60,62,64];
// The instrument Pool plays and reads: the app's (handed in by the scene table), or on the study page its iframe's test
// facade. facade(): the test readings (the scene check's draw counts; window.__vizi, under ?test only).
function audio(): PoolInstrument | null | undefined{return app ? instrument : facade();}
function facade(){return app ? window.__vizi : (document.querySelector<HTMLIFrameElement>('#audio')!.contentWindow as (Window & typeof globalThis) | null)?.__vizi;}
function lightImpulse(x: number,z: number,velocity=.68){if(surfaceDisposed)return;velocity=Math.max(0,Math.min(1,velocity));musicAttack=Math.min(1,musicAttack+velocity*.7);waves.impulse(x,z,.14*velocity/.68,.22);if(selectedToy==='beams'||selectedToy==='duck-beams')return;const item=noteLights[lightIndex++%noteLights.length];item.light.position.set(x,.35,z);item.light.color.set(noteColors[(lightIndex-1)%noteColors.length]);item.strength=velocity;item.life=1;}
// A note or an audio pulse from the instrument (the registry's noteOn) lights the water where it sounds, once Pool has
// loaded and shows (a note heard while it loads lights nothing, as before). lit counts them (stats).
let lit=0;
function noteLight(n: SceneRegistryNote){if(!app||!loaded||!active)return;lit++;const p=surfacePoint(n.x!,n.y!);if(p)lightImpulse(p.x,p.z,n.vel);}
function noteOn(id: string,midi: number,x=0,z=0){if(surfaceDisposed||noteMap.has(id))return;noteMap.set(id,midi);try{audio()?.noteOn(midi,.68);}catch(e){console.warn('Audio not ready',e);}
 if(!app)lightImpulse(x,z);document.querySelector(`[data-note="${midi}"]`)?.classList.add('active');}
function noteOff(id: string){const midi=noteMap.get(id);if(midi===undefined)return;noteMap.delete(id);if(![...noteMap.values()].includes(midi)){audio()?.noteOff(midi);document.querySelector(`[data-note="${midi}"]`)?.classList.remove('active');}}
function release(){for(const id of [...noteMap.keys()])noteOff(id);clearPointers();canvas.style.cursor='';}
if(!app){
keys.split('').forEach((k,i)=>{let b=document.createElement('button');b.textContent=k.toUpperCase();(b.dataset as Record<string, unknown>).note=notes[i];b.addEventListener('pointerdown',e=>{b.setPointerCapture(e.pointerId);noteOn('button'+e.pointerId,notes[i],(i-3.5)*.5,0);});for(const type of ['pointerup','pointercancel','lostpointercapture'] as const)b.addEventListener(type,e=>noteOff('button'+e.pointerId));document.querySelector('#keys')!.appendChild(b);});
addEventListener('keydown',e=>{if(e.repeat||e.metaKey||e.ctrlKey||e.altKey)return;let i=keys.indexOf(e.key.toLowerCase());if(i>=0){e.preventDefault();noteOn(e.code,notes[i],(i-3.5)*.5,0);}});addEventListener('keyup',e=>noteOff(e.code));addEventListener('blur',release);document.addEventListener('visibilitychange',()=>{if(document.hidden)release();});
}
// Track water strokes separately from musical notes so host input can keep playing.
const waterPointers=new Map<number, T.Vector3>();
function clearPointers(){if(dragging?.target===floatingLogo?.root)floatingLogo?.anchor();waterPointers.clear();dragging=null;dip=0;input.style.cursor='';}
// A pointer on the page, over the pool's own box; a note's (x, y), fractions of the scene's opening, bottom up.
function worldPoint(e: {clientX: number; clientY: number}){const r=canvas.getBoundingClientRect(),w=r.width||innerWidth,h=r.height||innerHeight;return surfacePoint((e.clientX-r.left)/w,1-(e.clientY-r.top)/h);}
function surfacePoint(x: number,y: number){if(surfaceDisposed)return null;pointer.set(x*2-1,y*2-1);raycaster.setFromCamera(pointer,camera);return raycaster.ray.intersectPlane(surfacePlane,hit);}
input.addEventListener('pointerdown',e=>{if(e.button!==0 || (app&&!audio()!.sharedPoolSettings.active))return;let p=worldPoint(e);if(!p)return;
 const targets: T.Object3D[]=duckRoot.visible?(selectedToy==='oranges'?orangeBalls.map(b=>b.mesh):duck?[duck]:[]):[];
 if(floatingLogo)targets.push(floatingLogo.pickTarget);
 const picked=raycaster.intersectObjects(targets)[0];
 if(picked&&!dragging){const target=picked.object===floatingLogo?.pickTarget?floatingLogo.root:selectedToy==='oranges'?picked.object:duckRoot;input.setPointerCapture(e.pointerId);dragging={id:e.pointerId,target,offset:target.position.clone().sub(p),time:performance.now()};if(selectedToy==='ball'&&target===duckRoot){ballMotion.vx=ballMotion.vz=0;lastBallMove=performance.now();}dip=e.shiftKey&&target!==floatingLogo?.root ? .48 : 0;input.style.cursor='grabbing';e.stopImmediatePropagation();e.preventDefault();}
 else {waterPointers.set(e.pointerId,p.clone());if(!app){input.setPointerCapture(e.pointerId);let i=Math.min(7,Math.floor(e.clientX/innerWidth*8));noteOn('pointer'+e.pointerId,notes[i],p.x,p.z);e.preventDefault();}}
},{capture:true,signal});
input.addEventListener('pointermove',e=>{let p=worldPoint(e);if(!p)return;if(dragging?.id===e.pointerId){const target=dragging.target;dip=e.shiftKey&&target!==floatingLogo?.root ? .48 : 0;const old=target.position.clone();target.position.x=p.x+dragging.offset.x;target.position.z=p.z+dragging.offset.z;let speed=old.distanceTo(target.position);if(selectedToy==='ball'&&target===duckRoot){const now=performance.now();pushBall(ballMotion,target.position.x-old.x,target.position.z-old.z,(now-dragging.time)/1000,.57*toyScale);dragging.time=now;lastBallMove=now;}if(speed>.006){waves.impulse(old.x,old.z,Math.min(.04,speed*.09),.28*toyScale);waves.stir(old.x,old.z,target.position.x-old.x,target.position.z-old.z);}e.stopImmediatePropagation();}else {const last=waterPointers.get(e.pointerId);if(last){const distance=last.distanceTo(p);if(distance>.005){
 // Deposit a continuous wake, with energy based on distance rather than event rate.
 const steps=Math.min(64,Math.ceil(distance/.07));const strength=Math.min(.025,.18*distance/steps);
 for(let i=1;i<=steps;i++){const t=i/steps;const sx=last.x+(p.x-last.x)*t,sz=last.z+(p.z-last.z)*t;waves.impulse(sx,sz,strength*.45,.22);waves.stir(sx,sz,(p.x-last.x)/steps,(p.z-last.z)/steps);}
 last.copy(p);
 }}}},{capture:true,signal});
function up(e: PointerEvent){waterPointers.delete(e.pointerId);if(dragging?.id===e.pointerId){if(dragging.target===floatingLogo?.root)floatingLogo.anchor();dragging=null;dip=0;input.style.cursor='';e.stopImmediatePropagation();}if(!app)noteOff('pointer'+e.pointerId);}
for(const type of ['pointerup','pointercancel','lostpointercapture'] as const)input.addEventListener(type,up,{capture:true,signal});
addEventListener('blur',clearPointers,{signal});
document.addEventListener('visibilitychange',()=>{if(document.hidden)clearPointers();},{signal});
if(!app){
 input.addEventListener('wheel',e=>{e.preventDefault();let distance=camera.position.distanceTo(aim),next=T.MathUtils.clamp(distance+e.deltaY*.004,4,10);camera.position.sub(aim).multiplyScalar(next/distance).add(aim);camera.lookAt(aim);},{passive:false});
 document.querySelector<HTMLElement>('#rain')!.onclick=()=>{raining=!raining;document.querySelector('#rain')!.textContent='Rain · '+(raining?'on':'off');};
 document.querySelector<HTMLElement>('#sound')!.onclick=()=>{if(!audio())return;sound=!sound;audio()!.setMuted(!sound);document.querySelector('#sound')!.textContent='Sound · '+(sound?'on':'off');};
}
let rainAmount=.5;
let previous=0,accum=0,rainClock=0,frames: number[]=[],lastStatus=0,elapsed=0,firstFrame=true,active=false,loaded=false;
// Shown or hidden (the registry, on every scene change). Hidden, the pool keeps 1×1 buffers and its toys and lights
// rest; shown, it appears with its next frame, sized again (it never shows a frame it has not drawn).
function setActive(on: boolean){if(surfaceDisposed)return;active=on;if(!on)canvas.style.display='none';
 if(!on&&app&&loaded){if(!released)releaseTargets();beams.update(0,null,false,()=>null);orangeRoot.visible=false;dreams.update(elapsed,audio()!.sharedPoolSettings);clearPointers();}}
// One frame while Pool shows; seconds since the previous frame (the main loop's clock).
function frame(seconds: number){if(surfaceDisposed||!loaded||!active)return;if(app&&window.NoteRecovery?.active)return;const ms=performance.now();canvas.style.display='block';if(!released&&(canvas.clientWidth!==sizedW||canvas.clientHeight!==sizedH))resize();if(app){const settings=audio()!.sharedPoolSettings;selectToy(settings.pet);if(released){released=false;resize();}duckRoot.visible=settings.ducks;raining=['auto','rain','drizzle'].includes(settings.weather)&&settings.intensity>0;rainAmount=settings.intensity*(settings.weather==='drizzle'?.45:1);postUniforms.exposure.value=settings.exposure*(1.12/2.6);}
 if(document.hidden){previous=ms;return;}const interval=seconds*1000||16.67;const dt=Math.max(0,Math.min(interval/1000,.05));previous=ms;elapsed+=dt;musicAttack*=Math.exp(-dt*2.4);
 let heldEnergy=0;for(const note of audio()?.activeNotes?.values()||[])heldEnergy+=note.vel*.28;
 const targetEnergy=audio()?.expression?.energy ?? Math.min(1,musicAttack+heldEnergy);
 musicEnergy+=(targetEnergy-musicEnergy)*(1.-Math.exp(-dt*(targetEnergy>musicEnergy?18:3.5)));
 postUniforms.musicEnergy.value=musicEnergy;postUniforms.grainFrame.value=Math.floor(elapsed*24);rainClock-=dt;dreams.update(elapsed,app?audio()!.sharedPoolSettings:{active:true,ducks:true,exposure:2.6});
 if(raining&&rainClock<=0){waves.impulse((Math.random()-.5)*9,(Math.random()-.5)*9,.02+Math.random()*.04,.08+Math.random()*.07);rainClock=(.10+Math.random()*.24)/Math.max(.1,rainAmount*2);}
 const toyDragging=!!dragging&&dragging.target!==floatingLogo?.root;
 if(!toyDragging){duckRoot.position.x+=(Math.cos(elapsed*.1)*.015+waves.currents.sampleX(duckRoot.position.x,duckRoot.position.z)*.3)*dt;duckRoot.position.z+=(Math.sin(elapsed*.08)*.012+waves.currents.sampleZ(duckRoot.position.x,duckRoot.position.z)*.3)*dt;}
 const x=duckRoot.position.x,z=duckRoot.position.z;
 // Differential current across the hull supplies yaw; background circulation
 // keeps still water from pinning a toy forever. Musical attacks never steer it.
 const current=waves.currents,r=.42*toyScale;
 const curl=(current.sampleX(x,z+r)-current.sampleX(x,z-r)-current.sampleZ(x+r,z)+current.sampleZ(x-r,z))/(2*r);
 const turnRate=toyDragging?0:.027+.017*Math.sin(elapsed*.065)+curl*.45;
 duckRoot.rotation.y=driftTurn(heading,turnRate,dt,toyDragging?2.5:.7);
 if(selectedToy!=='oranges'&&selectedToy!=='beams'&&duckRoot.visible&&Math.abs(pose[0].v)>.04)waves.impulse(x,z,T.MathUtils.clamp(-pose[0].v*dt*.12,-.015,.015),.38*toyScale);
 accum+=dt;if(accum>.3){if(selectedToy!=='oranges'&&selectedToy!=='beams'&&duckRoot.visible)waves.impulse(x,z,Math.sin(elapsed*1.5)*.006,.32*toyScale);accum=0;}
 const waveStart=profiling?performance.now():0;if(waves.step(dt)){waveTexture.image.data=waves.height;waveTexture.needsUpdate=true;}
 if(profiling&&profile.wave.length<3000)profile.wave.push(performance.now()-waveStart);
 const footprint=.35*toyScale;
 let a=waves.sample(x-footprint,z),b=waves.sample(x+footprint,z),c=waves.sample(x,z-footprint),d=waves.sample(x,z+footprint);
 duckRoot.position.y=-.29+spring(pose[0],(a+b+c+d)*.25-dip,dt,4.5);duckRoot.rotation.x=spring(pose[1],T.MathUtils.clamp((d-c)/(2*footprint),-.10,.10),dt);duckRoot.rotation.z=spring(pose[2],T.MathUtils.clamp((a-b)/(2*footprint),-.10,.10),dt);

 if(selectedToy==='ball'&&duck){
  const motion=stepBall(ballMotion,dt,toyDragging,performance.now()-lastBallMove>100);
  duckRoot.position.x+=motion.dx;duckRoot.position.z+=motion.dz;
  // Convert world-space rolling torque into the toy's parent coordinates.
  rollAxis.set(motion.rx,0,motion.rz);const angle=rollAxis.length();
  if(angle>1e-7){inverseRoot.copy(duckRoot.quaternion).invert();rollAxis.divideScalar(angle).applyQuaternion(inverseRoot);rollDelta.setFromAxisAngle(rollAxis,angle);duck.quaternion.premultiply(rollDelta).normalize();}
  const speed=Math.hypot(motion.dx,motion.dz);
  if(!toyDragging&&speed>.0002)waves.impulse(duckRoot.position.x,duckRoot.position.z,Math.min(.006,speed*.12),.28*toyScale);
 }
 floatingLogo?.update(dt,dragging?.target===floatingLogo?.root);
 updateOrangeBalls(dt,elapsed);
 beams.update(dt,audio()?.activeNotes,(selectedToy==='beams'||selectedToy==='duck-beams')&&duckRoot.visible,n=>surfacePoint(n.x,n.y));

 // Chords share a light budget rather than adding eight full-power sources.
 let totalNotePower=0;
 for(const item of noteLights){item.life=Math.max(0,item.life-dt*.45);item.light.intensity=(7.2+10.8*(item.strength||0))*item.life**2;totalNotePower+=item.light.intensity;}
 const chordGain=18/Math.max(18,totalNotePower);
 for(const item of noteLights)item.light.intensity*=chordGain;
 camera.updateMatrixWorld();mirror.position.copy(camera.position);mirror.position.y*=-1;mirror.up.set(0,-1,0);mirror.lookAt(new T.Vector3(aim.x,-aim.y,aim.z));mirror.updateMatrixWorld();reflectMatrix.multiplyMatrices(mirror.projectionMatrix,mirror.matrixWorldInverse);
 beginGpuTiming();dreams.beforePass('reflection');beams.beforePass('reflection');renderer.shadowMap.needsUpdate=true;water.visible=false;duckPass.value=1;renderer.clippingPlanes=[clipAbove];renderer.setRenderTarget(reflection);renderer.render(scene,mirror);
 beams.beforePass('refraction');duckPass.value=-1;renderer.clippingPlanes=[clipBelow];renderer.setRenderTarget(refraction);renderer.render(scene,camera);
 // The floor is already in refraction; the opaque water composite covers it here.
 floor.visible=false;dreams.beforePass('final');beams.beforePass('final');duckPass.value=0;renderer.clippingPlanes=[];water.visible=true;renderer.setRenderTarget(frameTarget);renderer.render(scene,camera);floor.visible=true;
 fogPass.render(dreams.atmosphere);if(!legacyOptics){renderer.setRenderTarget(highlightTarget);renderer.render(highlightScene,postCamera);}renderer.setRenderTarget(null);renderer.render(postScene,postCamera);renderer.setRenderTarget(lightHistory);renderer.render(historyScene,postCamera);postUniforms.historyReady.value=1;renderer.setRenderTarget(null);endGpuTiming();
 // (The app copies this frame into a take right after it, from the main loop.)
 if(firstFrame){firstFrame=false;requestAnimationFrame(()=>{canvas.dataset.ready='true';});}
 frames.push(interval);if(ms-lastStatus>1500){frames.sort((a,b)=>a-b);status.textContent=`${Math.round(1000/frames[Math.floor(frames.length*.5)])} fps`;frames=[];lastStatus=ms;}
}
// Ready once the toys' meshes are in (the registry attaches Pool then); a rejection is Pool's load failure.
const ready=Promise.all([loadDuck(),dreams.ready]).then(()=>{if(surfaceDisposed)return;loaded=true;previous=performance.now();lastStatus=previous+1500;});
ready.catch((e: Error)=>{disposeWater();active=false;loaded=false;try{release();}catch{}console.error(e);const el=document.querySelector<HTMLElement>('#error');if(el){el.style.display='block';el.textContent=e.message;}status.textContent='Scene could not load';});

// Explicit local validation mode; no hidden production polling or telemetry.
if(new URLSearchParams(location.search).has('check')){
 const button=document.createElement('button');button.textContent='Run scene check';button.style='position:fixed;top:70px;right:24px;z-index:100';document.body.appendChild(button);
 button.onclick=async()=>{button.disabled=true;profile.wave.length=profile.gpu.length=0;const readings: number[]=[],before={...renderer.info.memory},legacyDrawsBefore=facade()?.glStats?.draws;let t=performance.now(),running=true;
 function measure(now: number){readings.push(now-t);t=now;if(running)requestAnimationFrame(measure);}requestAnimationFrame(measure);
 [48,52,55,60,64,67].forEach((n,i)=>noteOn('check'+i,n,(i-2.5)*.5,0));
 await new Promise(r=>setTimeout(r,12000));for(let i=0;i<6;i++)noteOff('check'+i);running=false;dip=.48;await new Promise(r=>setTimeout(r,1500));const dippedY=duckRoot.position.y;dip=0;await new Promise(r=>setTimeout(r,2000));const restoredY=duckRoot.position.y;readings.sort((a,b)=>a-b);
 const report=document.createElement('pre');report.id='check-result';report.style='position:fixed;z-index:100;right:24px;top:110px;background:#102525cc;padding:15px;max-width:400px;white-space:pre-wrap';
 const percentile=(values: number[],p: number)=>values.length?values.slice().sort((a,b)=>a-b)[Math.floor((values.length-1)*p)]:null;
 report.textContent=JSON.stringify({legacyDrawsBefore,legacyDrawsAfter:facade()?.glStats?.draws,viewport:[innerWidth,innerHeight],pixelRatio:renderer.getPixelRatio(),legacyOptics,waveCpuP95:percentile(profile.wave,.95),gpuP50:percentile(profile.gpu,.5),gpuP95:percentile(profile.gpu,.95),p50:readings[Math.floor(readings.length*.5)],p95:readings[Math.floor(readings.length*.95)],before,after:{...renderer.info.memory},heldNotes:noteMap.size,audioHeld:audio()?.activeNotes.size,waveFinite:waves.height.every(Number.isFinite),duckY:duckRoot.position.y,dippedY,restoredY,dipRestored:restoredY-dippedY>.35},null,2);document.body.appendChild(report);button.disabled=false;};
}
// The picture governor (src/core/scene-quality.ts) lowers the resolution under strain: every target follows the pixel
// ratio (resize()); a hidden Pool keeps its 1x1 targets until it shows.
function setRenderScale(scale: number){const ratio=baseRatio*Math.min(1,Math.max(.25,Number(scale)||1));if(surfaceDisposed||renderer.getPixelRatio()===ratio)return;renderer.setPixelRatio(ratio);if(!released)resize();}
return {ready,frame,setActive,setRenderScale,
 // A note lights the water (noteLight, above); its end needs nothing.
 noteOn:noteLight,noteOff(){},
 // Only after a failed load (Pool is kept): the listeners end with host.signal.
 dispose(){try{disposeWater();}finally{renderer.dispose();}},
 get stats(){return {toy:selectedToy,heldNotes:noteMap.size,released,lit};}};
} catch(error) { if(releaseOwnedWater)releaseOwnedWater();else ownedWaves?.dispose();throw error; }
}
