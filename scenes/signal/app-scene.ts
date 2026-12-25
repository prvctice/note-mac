import {SHOTS} from './shots.js';
import {createPlaylist} from './playlist.js';
import {COLLECTION} from './collection.js';
import type {SignalSource} from './collection.js';
import type {ShimmerCamera} from '../../src/input/shimmer-camera.js';
import type {WebStorageLike} from '../../src/core/storage.js';
import {NoteStorage} from '../../src/core/storage.js';
import {NoteSceneQuality} from '../../src/core/scene-quality.js';
import {createVideoFrameGate} from '../gl/video-frames.js';
import {closeClip, COLLECTION_FPS, filming, holdAt, openClip} from '../../src/core/film-media.js';
import type {FilmFeed} from '../../src/input/video-folder.js';
/** The settings Signal reads (the app's live settings object, through a getter). */
export interface SignalSettings {signalSource: string; signalMode?: string; signalBreakup?: number; signalMemory?: number; signalMotion?: number; signalTape?: number}
export interface SignalOptions {
 /** Only the interactive scene host supplies a camera, folder or streaming input. */
 camera?: ShimmerCamera;
 storage?: Pick<WebStorageLike, 'getItem' | 'setItem'> | null;
 random?: () => number;
}
interface Pass {p: WebGLProgram; uniforms: Record<string, [WebGLUniformLocation | null, number]>}
interface Target {tex: WebGLTexture; fbo: WebGLFramebuffer}
interface Voice {id: number; x: number; y: number; v: number; pitch: number; age: number}
type Media = HTMLImageElement | HTMLVideoElement;
// Signal: the app owns audio, input and recording. All image processing stays local.
const vertex=`#version 300 es
precision highp float;
out vec2 uv;
void main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);uv=p;gl_Position=vec4(p*2.-1.,0,1);}`;
const header=`#version 300 es
precision highp float;
precision highp int;
in vec2 uv;out vec4 color;
float hash(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}
float lum(vec3 c){return dot(c,vec3(.2126,.7152,.0722));}
`;
const SOURCES: Record<string, SignalSource>={...COLLECTION};
const sourceShader=header+`
uniform sampler2D image,footage;uniform vec2 size;uniform float aspect,footageAspect,focus,cut,frameScale;uniform int mirror;
vec2 cover(float sourceAspect){
 float a=size.x/size.y;vec2 crop=vec2(min(1.,a/sourceAspect),min(1.,sourceAspect/a));
 // Keep the source's focus in view when a clip fills a stage of another shape.
 return (uv-.5)*crop+vec2(.5,clamp(1.-focus,crop.y*.5,1.-crop.y*.5));
}
void main(){
 vec2 coord=(cover(aspect)-.5)*frameScale+.5;
 if(mirror!=0)coord.x=1.-coord.x;
 vec3 still=texture(image,coord).rgb;
 vec3 film=texture(footage,cover(footageAspect)).rgb;
 color=vec4(mix(still,film,cut),1.);
}`;
const sortShader=header+`
uniform sampler2D image;uniform int stage, stride;
void main(){
 ivec2 p=ivec2(gl_FragCoord.xy),s=textureSize(image,0);
 int offset=int(hash(vec2(0,p.y))*127.);
 int x=(p.x+offset)%s.x,partner=x^stride;
 ivec2 q=ivec2((partner-offset+s.x)%s.x,p.y);
 vec4 a=texelFetch(image,p,0),b=texelFetch(image,q,0);
 bool ascending=(x & stage)==0;bool first=(x & stride)==0;
 bool lower=lum(a.rgb)<lum(b.rgb);
 color=(ascending==first)==lower?a:b;
}`;
const effectShader=header+`
uniform sampler2D image,sorted,history,previous;
uniform vec2 size;uniform vec4 notes[12];uniform float time,energy,attack,low,high,amount,memory,motion,mode,dt,seed,reveal,corruption;
vec3 imagePalette(float tone){
 // Broad, fixed samples follow the current shot (and its bridge), not the feedback.
 // Weight real chromatic midtones; white sky and black borders cannot choose a hue.
 vec3 shadows=vec3(0),lights=vec3(0);float sw=0.,lw=0.;
 for(int y=0;y<3;y++)for(int x=0;x<3;x++){
  vec3 sampleColor=texture(image,(vec2(float(x),float(y))+.5)/3.).rgb;
  float l=lum(sampleColor);
  float chroma=length(sampleColor-vec3(l));
  float weight=(.025+chroma)*smoothstep(.025,.16,l)*(1.-smoothstep(.82,1.,l));
  float light=smoothstep(.18,.72,l);
  shadows+=sampleColor*weight*(1.-light);sw+=weight*(1.-light);
  lights+=sampleColor*weight*light;lw+=weight*light;
 }
 vec3 a=shadows/max(sw,.0001),b=lights/max(lw,.0001);
 vec3 palette=mix(a,b,smoothstep(.15,.8,tone));
 // Turn sampled hues into luminous accents, even when the source is muted.
 // Near-neutral footage stays neutral; deep blacks and whites retain detail.
 vec3 chroma=palette-vec3(lum(palette));
 float colorfulness=length(chroma);
 float confidence=smoothstep(.008,.065,colorfulness);
 float midtones=smoothstep(.035,.24,tone)*(1.-smoothstep(.72,.99,tone));
 float brightness=tone+.045*midtones*confidence;
 float richness=mix(colorfulness,min(.48,colorfulness*2.6+.15),confidence);
 vec3 accent=chroma/max(colorfulness,.0001)*richness;
 return clamp(vec3(brightness)+accent*(.35+.65*midtones),0.,1.);
}
void main(){
 vec2 p=uv;float field=0.;float drift=0.;
 for(int i=0;i<12;i++){
  vec4 n=notes[i];float band=exp(-pow((p.y-n.y)/(.07+n.w*.16),2.));
  float reach=.28+.72*exp(-pow((p.x-n.x)/.42,2.));
  field+=band*reach*n.z;drift+=band*n.z*(n.w-.38);
 }
 field=min(field,1.5);float power=amount*(.09+energy*.92+field*.65);
 float row=floor(p.y*size.y);float line=hash(vec2(row,floor(time*9.)));
 float broad=hash(vec2(floor(p.y*29.),floor(time*3.)));
 float tear=step(.73,broad)*max(attack,energy*.42)*amount;
 vec2 q=p;
 vec2 packetGrid=vec2(64.+high*96.,42.+high*60.);
 vec2 packetCell=floor(p*packetGrid);
 float packet=hash(packetCell+floor(time*2.5));
 float fracture=step(.68,packet)*smoothstep(.18,.8,energy)*amount;
 q+=vec2((packet-.57)*.23,sin(packet*49.)*.055)*fracture;
 if(mode>.5&&mode<1.5){vec2 tile=floor(p*vec2(40.,28.));float shard=hash(tile+floor(time*3.));q+=vec2((shard-.5)*.24,sin(shard*40.)*.045)*step(.52,shard)*energy*amount;}
 q.x+=(broad-.5)*tear*.32+sin(p.y*12.+time*.5)*low*.012*amount;
 q.x+=drift*.033*amount;
 vec3 base=texture(image,clamp(q,.001,.999)).rgb;
 float edge=abs(lum(base)-lum(texture(image,clamp(q+vec2(.004,0),0.,1.)).rgb));
 float threshold=.045+.20*max(0.,1.-power);
 float mask=smoothstep(threshold,threshold+.18,lum(base)+field*.28+energy*.18);
 mask*=smoothstep(.08,.48,line+field*.22);
 // Quiet passages should resolve into the footage, not permanent sorting bars.
 mask=clamp(mask*power*2.15,0.,.98)*smoothstep(.025,.24,energy+field*.3);
 vec2 sp=q;
 // Each note pulls a different band of ordered pixels across the frame.
 float span=.12+power*.55+low*.22;
 float anchor=floor(q.x/span)*span;
 sp.x=anchor+pow(fract(q.x/span),4.2)*span;
 sp.x+=sin(row*1.73+seed)*power*.12;
 sp.y+=step(.5,mode)*sin(floor(q.x*70.)+time)*high*.012;
 vec3 ribbon=texture(sorted,clamp(sp,.001,.999)).rgb;
 // The accent lives in the reacting ribbons; quiet footage keeps its own color.
 float paletteAmount=(.08+.10*smoothstep(.25,.9,line))*smoothstep(.10,.8,energy+field*.25);
 ribbon=mix(ribbon,imagePalette(lum(ribbon)),paletteAmount);
 vec3 current=mix(base,ribbon,mask);
 // Coarse motion search transports the previous composite with source movement.
 vec2 block=(floor(q*vec2(64.,36.))+.5)/vec2(64.,36.);
 vec3 now=texture(image,block).rgb;
 float best=10.;vec2 flow=vec2(0);
 for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){
  vec2 stepUV=vec2(float(x),float(y))*.006;
  vec3 old=texture(previous,clamp(block+stepUV,0.,1.)).rgb;
  float error=dot(now-old,now-old)+length(stepUV)*.025;
  if(error<best){best=error;flow=stepUV;}
 }
 float blocks=hash(floor(q*vec2(81.,47.))+floor(time*5.));
 vec2 advect=flow+vec2((blocks-.46)*(.007+low*.038),sin(block.x*27.+time)*.002)*motion;
 advect+=vec2(drift*.006,high*.002)*amount;
 vec2 memoryUV=q+advect*dt*60.;
 vec2 mosaic=(floor(memoryUV*packetGrid)+.5)/packetGrid;
 memoryUV=mix(memoryUV,mosaic,fracture*.86);
 vec3 ghost=texture(history,clamp(memoryUV,.001,.999)).rgb;
 float hold=mix(.02,.972,smoothstep(.04,.75,energy+field*.3))*(.76+.24*memory)*(.92+.08*step(.32,blocks));
 hold=min(.955,hold);hold=pow(max(.001,hold),dt*60.);
 current=mix(current,ghost,hold);
 current=mix(current,ribbon,mask*.25*attack);

 // Broken color packets become unmistakable at the peak, then resolve with the shot.
 // Channel loss exaggerates the sampled shot's own dominant RGB components.
 // Spatial randomness chooses where a packet breaks, never which hue it receives.
 // Small, irregular subdivisions stay fixed as intensity rises: no swelling grid.
 vec2 codecPixel=q*size;
 vec2 codecRegion=floor(codecPixel/24.);
 float shapeX=hash(codecRegion+vec2(17.3,41.7));
 float shapeY=hash(codecRegion+vec2(83.1,12.9));
 vec2 codecSize=vec2(shapeX<.34?6.:shapeX<.75?8.:12.,shapeY<.35?4.:shapeY<.75?6.:12.);
 vec2 codecOrigin=codecRegion*24.+floor(mod(codecPixel,24.)/codecSize)*codecSize;
 vec2 codecCell=codecOrigin+codecSize*.5;
 vec2 codecUV=codecCell/size;
 vec3 packetColor=texture(image,clamp(codecUV,.001,.999)).rgb;
 vec3 oldPacket=texture(previous,clamp(codecUV+flow,.001,.999)).rgb;
 float chroma=max(packetColor.r,max(packetColor.g,packetColor.b))-min(packetColor.r,min(packetColor.g,packetColor.b));
 float signalConfidence=smoothstep(.012,.10,chroma);
 float difference=length(packetColor-oldPacket);
 float damageSite=smoothstep(.006,.075,difference+edge*.35);
 // Independent packet clocks break up the synchronized, repeating refresh.
 float packetRate=mix(3.5,8.5,hash(codecCell+vec2(29.1,71.3)));
 float packetPhase=hash(codecCell+vec2(53.7,19.1));
 float packetEpoch=floor(time*packetRate+packetPhase);
 float packetGate=step(mix(.976,.888,corruption),hash(codecCell+packetEpoch*vec2(13.7,37.1)));
 float packetDamage=packetGate*corruption*amount*signalConfidence*(.72+.28*damageSite);
 float strongest=max(packetColor.r,max(packetColor.g,packetColor.b));
 vec3 channelKeep=smoothstep(vec3(strongest*.62),vec3(strongest*.96+.001),packetColor);
 vec3 failedColor=packetColor/max(strongest,.001)*mix(vec3(.025),vec3(.70+.30*strongest),channelKeep);
 failedColor*=smoothstep(.025,.12,strongest);
 // Coarse quantization still carries picture texture inside each broken packet.
 vec3 decoded=floor(clamp(failedColor,0.,1.)*7.+.5)/7.;
 vec3 damaged=mix(decoded,current,.06);
 current=mix(current,damaged,clamp(packetDamage*1.35,0.,.98));

 // Fine horizontal filaments use real source highlights rather than white noise.
 float filament=step(.958,line)*power*mask;
 current+=ribbon*filament*.42;
 if(mode>1.5){current*=.88+.24*smoothstep(.15,.8,lum(current));}
 // Restore the undistorted source during recovery, flushing old mosh history.
 current=mix(current,texture(image,p).rgb,reveal);
 color=vec4(clamp(current,0.,1.),1.);
}`;
const copyShader=header+`uniform sampler2D image;void main(){color=texture(image,uv);}`;
const displayShader=header+`
uniform sampler2D image,sourceImage;uniform vec2 size;uniform float time,energy,amount,tape,seed;
vec3 sourceColor(vec2 p){return texture(sourceImage,clamp(p,.001,.999)).rgb;}
vec3 tapeColor(vec2 p){
 // Pull a chromatic highlight from this part of the actual shot. No hue rotation,
 // complementary swatches, or randomly assigned colors: color follows the image.
 vec3 selected=sourceColor(p);float best=0.;
 for(int i=-2;i<=2;i++){
  vec3 sampleColor=sourceColor(p+vec2(float(i)*.012,0.));
  float l=lum(sampleColor);
  float score=length(sampleColor-vec3(l))*smoothstep(.06,.4,l);
  if(score>best){best=score;selected=sampleColor;}
 }
 float l=lum(selected);vec3 chroma=selected-vec3(l);
 // Luminous dye color without inventing a different hue for neutral footage.
 float richness=1.5+smoothstep(.02,.18,length(chroma));
 return clamp(vec3(l+.08*smoothstep(.12,.6,l))+chroma*richness,0.,1.);
}
vec3 picture(vec2 p){return texture(image,clamp(p,.001,.999)).rgb;}
// Smooth grain at a stable film-sized scale, refreshed with each 24 fps exposure.
float grainNoise(vec2 p,float frame){
 vec2 cell=floor(p),f=fract(p);f=f*f*(3.-2.*f);
 return mix(mix(hash(cell+frame),hash(cell+vec2(1,0)+frame),f.x),mix(hash(cell+vec2(0,1)+frame),hash(cell+1.+frame),f.x),f.y)-.5;
}
void main(){
 vec2 pixel=1./vec2(textureSize(image,0));
 float frame=floor(time*24.);
 // Overscan leaves room for gate weave without exposing any frame edges.
 vec2 p=.5+(uv-.5)*(1.-tape*.014);
 p+=tape*vec2(sin(time*1.7)*.0006+(hash(vec2(frame,4.))-.5)*.0006,
              sin(time*1.13)*.0005+(hash(vec2(frame,8.))-.5)*.00045);
 vec3 sharp=picture(p);
 vec3 soft=sharp*.52+(picture(p+vec2(pixel.x,0))+picture(p-vec2(pixel.x,0)))*.16
                        +(picture(p+vec2(0,pixel.y))+picture(p-vec2(0,pixel.y)))*.08;
 vec3 c=mix(sharp,soft,tape*.8);
 // Broken chroma trails cling to the mosh's edges instead of a screen-space grid.
 float scanRow=floor(p.y*420.);
 float driftFrame=floor(time*12.);
 float rowGate=smoothstep(.91,.985,hash(vec2(scanRow,driftFrame)));
 float stretch=hash(vec2(scanRow,seed));
 vec2 noiseCell=vec2(floor(p.x*(32.+stretch*40.)),scanRow);
 float dropout=smoothstep(.56,.90,hash(noiseCell+driftFrame));
 vec3 trailing=picture(p-vec2(pixel.x*3.,0.));
 float contour=smoothstep(.018,.13,abs(lum(sharp)-lum(trailing)));
 float signalEnergy=smoothstep(.10,.75,energy)*amount;
 float mark=rowGate*dropout*contour*signalEnergy;
 vec3 dye=tapeColor(p-vec2(.004+stretch*.012,0.));
 c=mix(c,dye,mark*.70);
 // A very small same-palette color bleed softens the digital edges.
 vec3 bleed=tapeColor(p-vec2(.004,0.));
 c+=max(bleed-c,0.)*contour*signalEnergy*.025;
 // Halation follows the source highlight colors, including the mosh itself.
 vec3 halo=vec3(0);
 for(int i=0;i<8;i++){
  float angle=float(i)*.785398;
  vec2 offset=vec2(cos(angle),sin(angle))*pixel*4.;
  vec3 sampleColor=picture(p+offset);
  halo+=sampleColor*smoothstep(.52,.94,lum(sampleColor));
 }
 halo*=.125;
 c+=max(halo-c*.55,0.)*.12*tape;
 // Dense video color: deepen the picture instead of lifting it into pastel.
 // Saturation expands the existing hue, capped before any channel can clip.
 c=clamp(c,0.,1.);
 c=mix(c,c*c*(3.-2.*c),tape*.55);
 float peak=max(c.r,max(c.g,c.b)),floorColor=min(c.r,min(c.g,c.b));
 float saturation=1.+tape*(1.65+signalEnergy*.55);
 saturation=min(saturation,peak/max(peak-floorColor,.0001));
 c=vec3(peak)-(vec3(peak)-c)*saturation;
 c=pow(max(c,0.),vec3(1.+tape*.045));
 c*=1.+tape*(hash(vec2(frame,17.))-.5)*.012;
 vec2 grainUV=uv*vec2(650.*size.x/max(size.y,1.),650.);
 float grain=grainNoise(grainUV,frame*19.)*.72+grainNoise(grainUV*.47,frame*31.)*.28;
 float density=.05+.09*sqrt(max(0.,lum(c)*(1.-lum(c))));
 c+=grain*tape*density;

 float vignette=1.-tape*.25*pow(length((uv-.5)*vec2(1.,.8)),1.7);
 color=vec4(clamp(c*vignette,0.,1.),1.);
}`;

// A brief glimpse belongs to the cut, never a long lockout during playing.
const smooth=(x: number)=>{x=Math.max(0,Math.min(1,x));return x*x*(3-2*x);};
export function shotExposure(age: number,hasBridge=false){
 if(!hasBridge)return 1;
 if(age<1.2)return 1-smooth((age-.75)/.45);
 return smooth((age-1.45)/.25);
}
export function noteExposure(shotGain: number,strikeAge: number){
 // A fresh key press always interrupts the glimpse and responds immediately.
 return Math.max(shotGain,1-smooth((strikeAge-.12)/.16));
}

// Follow musical attacks, not meter polling or a free-running oscillator.
export function createRhythm(){
 let clock=0,lastHit=-99,lastMeter=-99,floor=0,count=0,period=.5,peak=0;
 return {
  hit(level: number,continuous=false){
   if(continuous){
    const gap=clock-lastMeter;lastMeter=clock;
    if(gap>.4)floor=0;
    floor=Math.min(level,floor+Math.min(gap,.2)*.12);
    if(level<.08||level-floor<Math.max(.025,floor*.12))return false;
    if(clock-lastHit<Math.max(.2,period*.45))return false;
    floor=level;
   }else if(clock-lastHit<.085)return false; // One chord is one accent.
   const gap=clock-lastHit;
   if(gap>2){count=0;period=.5;}else if(gap>.18)period=period*.6+Math.max(.25,Math.min(1.2,gap))*.4;
   count++;lastHit=clock;
   const weight=[.74,1.04,.88,1.5][(count-1)%4];
   peak=weight===1.5||level>.94?1.5:weight*(.75+.25*level);
   return true;
  },
  step(dt: number){
   clock+=dt;
   const age=clock-lastHit;
   return peak*Math.exp(-Math.max(0,age-.09)/(.12+period*.28));
  },
  reset(){clock=0;lastHit=lastMeter=-99;floor=count=peak=0;period=.5;}
 };
}

export function create(canvas: HTMLCanvasElement,getSettings: () => SignalSettings,options: SignalOptions={}){
 const camera=options.camera;
 // While a video export films (src/core/film.ts) every clip is held, and prepareFilmFrame moves it to each frame's picture.
 // The live source it hides stays open meanwhile, to come back to; a video folder is filmed from its files.
 const play=(v: HTMLVideoElement)=>{if(!filming())v.play().catch(()=>{});};
 const holdCamera=(on: boolean)=>{if(!filming())camera?.setActive(on);};
 let filmFeed: FilmFeed | null=null,filmed=false,filmedTo=0;
 const feedNow=()=>filming()?filmFeed?.feed??null:camera?.feed??null;
 let storage=options.storage;
 // The app's storage layer (storage.ts: signalMix), unless the caller gives its own.
 if(storage===undefined)storage=NoteStorage.webStorage('signalMix');
 const playlist=createPlaylist({storage,random:options.random});
 const gl=canvas.getContext('webgl2',{alpha:false,antialias:false,preserveDrawingBuffer:true})!; // ! for the closures below: the next line throws without a context
 if(!gl)throw new Error('Signal requires WebGL 2.');
 const programs: Pass[]=[];
 function program(fragment: string): Pass{
  const p=gl.createProgram();for(const [type,code] of [[gl.VERTEX_SHADER,vertex],[gl.FRAGMENT_SHADER,fragment]] as [number, string][]){
   const s=gl.createShader(type)!;gl.shaderSource(s,code);gl.compileShader(s);
   if(!gl.getShaderParameter(s,gl.COMPILE_STATUS))throw new Error(gl.getShaderInfoLog(s)!);
   gl.attachShader(p,s);gl.deleteShader(s);
  }gl.linkProgram(p);if(!gl.getProgramParameter(p,gl.LINK_STATUS))throw new Error(gl.getProgramInfoLog(p)!);
  const uniforms: Pass['uniforms']={};for(let i=0;i<gl.getProgramParameter(p,gl.ACTIVE_UNIFORMS);i++){const u=gl.getActiveUniform(p,i)!;uniforms[u.name.replace('[0]','')]=[gl.getUniformLocation(p,u.name),u.type];}
  const result={p,uniforms};programs.push(result);return result;
 }
 const copyPass=program(copyShader),sourcePass=program(sourceShader),sortPass=program(sortShader),effectPass=program(effectShader),displayPass=program(displayShader);
 function texture(){const t=gl.createTexture();gl.bindTexture(gl.TEXTURE_2D,t);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.LINEAR);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,1,1,0,gl.RGBA,gl.UNSIGNED_BYTE,new Uint8Array([4,12,18,255]));return t;}
 const sourceTexture=texture(),footageTexture=texture(),bridgeTexture=texture();
 // A video is copied into its texture only when it has a picture the texture does not hold (scenes/gl/video-frames.ts):
 // the same frames reach the textures, without re-copying one 2.5 times a second at 24 fps, or every frame while paused.
 const footageFrames=createVideoFrameGate(),mediaFrames=createVideoFrameGate();
 function makeVideo(): HTMLVideoElement{const v=document.createElement('video');v.muted=true;v.playsInline=true;v.preload='auto';return v;}
 function discardVideo(v: HTMLVideoElement | undefined){if(!v)return;v.onloadedmetadata=v.onerror=null;closeClip(v);}
 let builtInVideo=makeVideo(),pending: {index: number; video: HTMLVideoElement} | null=null,requested: number | null=null,requestedDirection=1,selection: string | null=null,shotIndex=playlist.current(),shotAge=0,shotHasBridge=false,bridgeAge=99,bridgeAspect=16/9,cut=0;
 function sourceKey(): string{const key=getSettings().signalSource;return key==='portfolio'||Object.hasOwn(SOURCES,key)?key:'portfolio';}
 function currentSource(): SignalSource{return SOURCES[sourceKey()==='portfolio'?SHOTS[shotIndex].film:sourceKey()];}
 function openVideo(v: HTMLVideoElement,source: SignalSource,start=0){
  v.onloadedmetadata=()=>{if(start>0)v.currentTime=start;};
  openClip(v,new URL('./assets/'+source.file+'.mp4',import.meta.url).href);
 }
 // A next shot whose video cannot load is stepped over for the one after (docs/architecture.md, "State and phases"), at most
 // SKIP_LIMIT in a row: past that the footage is missing as a whole and the current shot stays on screen, as before.
 // `skipped` counts them (canvas.dataset.skipped); a shot that comes in resets the run (`missed`).
 const SKIP_LIMIT=3;let skipped=0,missed=0;
 function skipShot(video: HTMLVideoElement){
  if(pending?.video!==video||missed>=SKIP_LIMIT)return;
  missed++;skipped++;canvas.dataset.skipped=String(skipped);
  discardVideo(video);pending=null;
  // The failed shot's place in the mix is passed (the playlist moves on as if it had shown), then the one after is asked for.
  playlist.advance(requested!==null?requestedDirection:1);
  if(requested!==null){requested=playlist.peek(requestedDirection);prepareShot(requested);}else prepareShot(playlist.peek());
 }
 function prepareShot(index: number){
  if(pending?.index===index)return;
  discardVideo(pending?.video);
  const shot=SHOTS[index],video=makeVideo();pending={index,video};
  video.onerror=()=>{canvas.dataset.mediaError='Next shot unavailable. The current shot stays on screen.';skipShot(video);};
  openVideo(video,SOURCES[shot.film],shot.start);
 }
 function shotReady(){return pending&&pending.video.readyState>=2&&!pending.video.seeking&&Math.abs(pending.video.currentTime-SHOTS[pending.index].start)<.4;}
 function startFootage(){
  const selected=sourceKey();
  if(selection!==selected){
   selection=selected;shotIndex=playlist.current();if(selected==='portfolio')playlist.remember();shotAge=0;shotHasBridge=false;strikeAge=99;rhythm.reset();requested=null;bridgeAge=99;
   discardVideo(pending?.video);pending=null;discardVideo(builtInVideo);builtInVideo=makeVideo();
   cut=0;uploaded=false;needsReset=true;sortAge=1;
   const source=currentSource();builtIn.src=new URL('./assets/'+source.file+'.jpg',import.meta.url).href;
   builtInVideo.loop=selected!=='portfolio';
   builtInVideo.onerror=()=>{canvas.dataset.mediaError='Video unavailable. Showing its still image.';};
   openVideo(builtInVideo,source,selected==='portfolio'?SHOTS[shotIndex].start:0);
   delete canvas.dataset.mediaError;
  }
  if(active&&requested===null&&builtInVideo.paused&&!builtInVideo.ended&&!builtInVideo.error)play(builtInVideo);
  if(selected==='portfolio'&&!pending)prepareShot(playlist.peek());
 }
 function advanceSource(direction=1){
  if(feedNow()||sourceKey()!=='portfolio'||media!==builtIn||requested!==null)return false;
  requestedDirection=direction<0?-1:1;requested=playlist.peek(requestedDirection);prepareShot(requested);
  // Break the old picture before bringing the new one through it. This does not play a note.
  energy=Math.max(energy,1.35);attack=1;low=Math.max(low,.75);high=Math.max(high,.85);seed+=.73;
  return true;
 }
 function enterShot(){
  if(requested===null||!shotReady()||builtInVideo.readyState<2)return;
  // Preserve both the outgoing pixels and the feedback history across the cut.
  gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,bridgeTexture);gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,true);
  gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,builtInVideo);gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,false);
  newPixels=true;
  bridgeAspect=builtInVideo.videoWidth/builtInVideo.videoHeight||16/9;bridgeAge=0;shotHasBridge=true;cut=0;
  discardVideo(builtInVideo);builtInVideo=pending!.video;shotIndex=playlist.advance(requestedDirection);pending=null;requested=null;shotAge=0;sortAge=1;missed=0;
  builtInVideo.loop=false;if(active)play(builtInVideo);
  canvas.dataset.source=sourceLabel();delete canvas.dataset.mediaError;
  prepareShot(playlist.peek());
 }
 function target(): Target{const tex=texture(),fbo=gl.createFramebuffer();gl.bindFramebuffer(gl.FRAMEBUFFER,fbo);gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,tex,0);return {tex,fbo};}
 const raw=[target(),target()],sort=[target(),target()],feedback=[target(),target()];
 const targets=[...raw,...sort,...feedback];
 // Raw projection and the 28-pass sort depend only on the source pixels and
 // projection uniforms. Music, time and feedback enter downstream every frame.
 let newPixels=true,sortDirty=true;
 let projection: {image: WebGLTexture; aspect:number; mirror:number; frameScale:number; footageAspect:number; focus:number; cut:number}|null=null;
 const vao=gl.createVertexArray();gl.bindVertexArray(vao);
 let width=0,height=0,rw=1024,rh=512,active=false,time=0,energy=0,attack=0,low=0,high=0,seed=0,sortAge=1,sorted=sort[0],ri=0,fi=0,needsReset=true;
 let media: Media | null=null,mediaURL: string | null=null,sourceKind='image',mediaAspect=16/9,loadToken=0,uploaded=false,frames=0,measureTime=0,measureCPU=0;
 const held=new Map<number, Voice>(),impulses: Voice[]=[],rhythm=createRhythm();let strikeAge=99;
 const builtIn=new Image();builtIn.onload=()=>{if(media===builtIn){mediaAspect=builtIn.naturalWidth/builtIn.naturalHeight;uploaded=false;}};builtIn.src=new URL('./assets/'+currentSource().file+'.jpg',import.meta.url).href;
 const ready=builtIn.decode().then(()=>{if(!media){media=builtIn;mediaAspect=builtIn.naturalWidth/builtIn.naturalHeight;uploaded=false;}});
 function draw(pass: Pass,target: Target | null,textures: Record<string, WebGLTexture>,values: Record<string, number | number[] | Float32Array>={}){
  gl.useProgram(pass.p);gl.bindFramebuffer(gl.FRAMEBUFFER,target?.fbo||null);gl.viewport(0,0,target?rw:width,target?rh:height);
  let unit=0;for(const [name,tex] of Object.entries(textures)){const u=pass.uniforms[name];if(!u)continue;gl.activeTexture(gl.TEXTURE0+unit);gl.bindTexture(gl.TEXTURE_2D,tex);gl.uniform1i(u[0],unit++);}
  for(const [name,value] of Object.entries(values)){const u=pass.uniforms[name];if(!u)continue;if(u[1]===gl.INT)gl.uniform1i(u[0],value as number);else if(u[1]===gl.FLOAT_VEC2)gl.uniform2fv(u[0],value as Float32List);else if(u[1]===gl.FLOAT_VEC4)gl.uniform4fv(u[0],value as Float32List);else gl.uniform1f(u[0],value as number);}
  gl.drawArrays(gl.TRIANGLES,0,3);
 }
 function sizeTargets(w:number,h:number){
  for(const t of targets){
   gl.bindTexture(gl.TEXTURE_2D,t.tex);
   gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,w,h,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
  }
 }
 function resize(){const rect=canvas.getBoundingClientRect();const ratio=Math.min(devicePixelRatio,1.5)*NoteSceneQuality.scale;const w=Math.max(1,Math.round(rect.width*ratio)),h=Math.max(1,Math.round(rect.height*ratio));if(w===width&&h===height)return;
  if(canvas.width!==w||canvas.height!==h){canvas.width=w;canvas.height=h;}
  width=w;height=h;rw=w<650?512:1024;rh=Math.max(128,Math.min(1024,Math.round(rw*h/w)));
  sizeTargets(rw,rh);needsReset=true;sortAge=1;
 }
 function upload(){if(!media)return false;if(sourceKind==='video'&&(media as HTMLVideoElement).readyState<2)return false;if(sourceKind==='image'&&(!(media as HTMLImageElement).complete||!(media as HTMLImageElement).naturalWidth))return false;if(sourceKind==='image'&&uploaded)return true;
  if(sourceKind==='video'&&uploaded&&!mediaFrames.fresh(media as HTMLVideoElement))return true;
  gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,sourceTexture);gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,true);gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,media);gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,false);uploaded=true;newPixels=true;
  if(sourceKind==='video')mediaFrames.copied(media as HTMLVideoElement);return true;
 }
 // Borrow the controller's presented frames. Keep the local deck and its textures
 // paused in place so ending capture can resume even in the middle of a cut.
 let fileName='';
 let borrowed: {video: HTMLVideoElement | HTMLCanvasElement; tex: WebGLTexture; stamp: number; aspect: number; mirror: boolean} | null=null;
 function releaseFeed(){
  if(!borrowed)return;
  gl.deleteTexture(borrowed.tex);
  borrowed=null;
  needsReset=true;
  // A preserved drawing buffer can otherwise expose the last camera frame on
  // reactivation, or while waiting for the regular footage to become ready.
  gl.bindFramebuffer(gl.FRAMEBUFFER,null);
  gl.clear(gl.COLOR_BUFFER_BIT);
  canvas.dataset.source=media===builtIn?sourceLabel():fileName;
  if(active&&sourceKind==='video')play(media as HTMLVideoElement);
 }
 function presentFeed(){
  const feed=feedNow();
  if(!camera||!feed){releaseFeed();return null;}
  const {video,frames}=feed;
  const mirror=camera.mirror;
  if('videoWidth' in video&&(video.readyState<2||video.seeking||!video.videoWidth||!video.videoHeight)){
   if(borrowed?.video!==video)releaseFeed();
   return borrowed;
  }
  if(!borrowed){
   builtInVideo.pause();
   if(sourceKind==='video')(media as HTMLVideoElement).pause();
   borrowed={video,tex:texture(),stamp:NaN,aspect:1,mirror};
   needsReset=true;
  }
  if(borrowed.mirror!==mirror){borrowed.mirror=mirror;needsReset=true;}
  // The controller already counts requestVideoFrameCallback presentations.
  const stamp=frames<0&&'currentTime' in video?video.currentTime:frames;
  if(borrowed.video===video&&borrowed.stamp===stamp)return borrowed;
  const aspect='videoWidth' in video?video.videoWidth/video.videoHeight:video.width/video.height;
  if(borrowed.video!==video||borrowed.aspect!==aspect)needsReset=true;
  gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,borrowed.tex);
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,true);
  try{
   gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,video);
  }catch(error){
   if(!(error instanceof DOMException&&error.name==='SecurityError'))throw error;
   camera.stop('This feed can’t be used for visuals. Playing clips.');
   releaseFeed();
   return null;
  }finally{gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,false);}
  newPixels=true;
  borrowed.video=video;borrowed.stamp=stamp;borrowed.aspect=aspect;
  canvas.dataset.source=camera.sourceId;
  return borrowed;
 }
 function releaseMedia(){if(sourceKind==='video'&&media){(media as HTMLVideoElement).pause();media.removeAttribute('src');(media as HTMLVideoElement).load();}if(mediaURL)URL.revokeObjectURL(mediaURL);mediaURL=null;}
 async function loadFile(file: File){
  if(!file||(!file.type.startsWith('video/')&&!file.type.startsWith('image/')))throw new Error('Choose a video or image file.');
  const token=++loadToken,url=URL.createObjectURL(file),video=file.type.startsWith('video/'),candidate=document.createElement(video?'video':'img');
  if(video){(candidate as HTMLVideoElement).muted=true;(candidate as HTMLVideoElement).loop=true;(candidate as HTMLVideoElement).playsInline=true;(candidate as HTMLVideoElement).preload='auto';}
  try{await new Promise<void>((resolve,reject)=>{const timer=setTimeout(()=>reject(new Error('This media took too long to open. Try a smaller file.')),20000);candidate[video?'onloadeddata':'onload']=()=>{clearTimeout(timer);resolve();};candidate.onerror=()=>{clearTimeout(timer);reject(new Error('This file could not be decoded. Try MP4, WebM, JPG or PNG.'));};candidate.src=url;});
   if(token!==loadToken){URL.revokeObjectURL(url);if(video){candidate.removeAttribute('src');(candidate as HTMLVideoElement).load();}return;}
   camera?.stop();fileName=file.name;
   releaseMedia();builtInVideo.pause();bridgeAge=99;requested=null;cut=0;media=candidate;mediaURL=url;sourceKind=video?'video':'image';mediaAspect=video?(candidate as HTMLVideoElement).videoWidth/(candidate as HTMLVideoElement).videoHeight:(candidate as HTMLImageElement).naturalWidth/(candidate as HTMLImageElement).naturalHeight;uploaded=false;needsReset=true;sortAge=1;
   if(video&&active)await (candidate as HTMLVideoElement).play().catch(()=>{});
   canvas.dataset.source=file.name;return file.name;
  }catch(error){URL.revokeObjectURL(url);if(video){candidate.removeAttribute('src');(candidate as HTMLVideoElement).load();}throw error;}
 }
 function sourceLabel(){return sourceKey()==='portfolio'?'Mosh mix · shot '+(playlist.position()+1)+' of '+SHOTS.length:currentSource().label;}
 function resetSource(){loadToken++;camera?.stop();releaseMedia();media=builtIn;sourceKind='image';mediaAspect=builtIn.naturalWidth/builtIn.naturalHeight||16/9;uploaded=false;needsReset=true;sortAge=1;canvas.dataset.source=sourceLabel();if(active)startFootage();}
 function noteOn(note: number,velocity?: number,x?: number,y?: number,positioned=false,continuous=false){if(!active)return;const pitch=typeof note==='number'?note:60;const input=Math.max(.05,Math.min(1,velocity||.6));const v=continuous?Math.pow(input,1.15):input;
  // App note coordinates are fractions of the scene's opening, which this canvas fills, bottom-up; keyboard notes spread
  // across the picture too.
  const nx=Number.isFinite(x)?Math.max(0,Math.min(1,x!)):.5;
  const ny=positioned&&Number.isFinite(y)?Math.max(.04,Math.min(.96,y!)):.14+((pitch*7)%19)/19*.72;
  rhythm.hit(input,continuous);
  const n={id:note,x:nx,y:ny,v,pitch:Math.max(0,Math.min(1,(pitch-36)/60)),age:0};held.set(note,n);if(!continuous){impulses.push({...n});if(impulses.length>20)impulses.shift();}
  if(continuous){
   // Meter updates describe sustained sound; they are not eight new attacks a second.
   attack=Math.max(attack,v*.5);energy=Math.max(energy,v*1.1);
   low=Math.max(low,v*(1-n.pitch)*.55);high=Math.max(high,v*n.pitch*.55);
  }else{
  strikeAge=0;
  attack=Math.min(1,attack+v*.7);energy=Math.min(1.5,energy+v*.32);low=Math.min(1,low+v*(1-n.pitch)*.55);high=Math.min(1,high+v*n.pitch*.55);seed+=.73;sortAge=1;
  }
  if(feedNow())return;
  if(sourceKind==='video'&&(media as HTMLVideoElement | null)?.paused)play(media as HTMLVideoElement);if(media===builtIn){startFootage();if(sourceKey()==='portfolio'&&builtInVideo.currentTime-SHOTS[shotIndex].start>=SHOTS[shotIndex].minHold&&energy>.95&&attack>.72)advanceSource();}
 }
 // A video export's next frame, `step` seconds after the last one. The shot on screen moves on, or waits at its end for the
 // cut; the next shot waits on its first picture, so a cut never waits for the decoder.
 let shotVideo: HTMLVideoElement | null=null,shotTime=0;
 async function prepareFilmFrame(seconds: number): Promise<void>{
  const step=Math.max(0,seconds-filmedTo);filmedTo=seconds;
  if(!filmed){filmed=true;filmFeed=camera?.filmFeed()??null;}
  if(filmFeed&&await filmFeed.prepare(step))return;
  if(media!==builtIn){await ready;}
  startFootage();
  const mix=sourceKey()==='portfolio',shot=SHOTS[shotIndex],video=builtInVideo;
  if(shotVideo!==video){shotVideo=video;shotTime=mix?shot.start:0;}
  shotTime+=step;
  if(mix)shotTime=Math.min(shotTime,shot.end);
  else if(video.duration>0)shotTime%=video.duration;
  if(!await holdAt(video,shotTime,COLLECTION_FPS))throw Error('Signal could not read its footage ('+currentSource().label+').');
  // A next shot that cannot load is stepped over (skipShot), as live.
  while(mix&&pending){
   const next: HTMLVideoElement=pending.video;
   if(await holdAt(next,SHOTS[pending.index].start,COLLECTION_FPS)||pending?.video===next)break;
  }
 }
 /** The film is over: its folder decoder goes, and the live shot or source plays on. */
 function endFilm(){filmed=false;filmedTo=0;shotVideo=null;filmFeed?.close();filmFeed=null;releaseFeed();}
 function frame(elapsed: number){if(!active)return;const start=performance.now();const dt=Math.max(.001,Math.min(.05,elapsed||1/60));time+=dt;resize();
  if(filmed&&!filming())endFilm();
  const live=presentFeed();
  const useFootage=!live&&media===builtIn;
  if(useFootage){startFootage();if(builtInVideo.readyState>=2&&!builtInVideo.seeking)shotAge+=dt;bridgeAge+=dt;if(sourceKey()==='portfolio'){if(builtInVideo.readyState>=2&&builtInVideo.currentTime>=SHOTS[shotIndex].end-.08){builtInVideo.pause();advanceSource();}enterShot();}}
  if(!live&&!upload())return;
  const s=getSettings();const amount=Math.max(0,Math.min(1,s.signalBreakup??.78)),memory=Math.max(0,Math.min(1,s.signalMemory??.78)),motion=Math.max(0,Math.min(1,s.signalMotion??.65));
  const mode=['flow','rupture','terminal'].indexOf(s.signalMode||'flow');
  if(useFootage)canvas.dataset.source=sourceLabel();
  let desiredCut=0;
  if(useFootage){startFootage();if(builtInVideo.readyState>=2){if(footageFrames.fresh(builtInVideo)){gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,footageTexture);gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,true);gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,builtInVideo);gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,false);footageFrames.copied(builtInVideo);newPixels=true;}desiredCut=1;}}
  else if(!builtInVideo.paused)builtInVideo.pause();
  const bridging=useFootage&&bridgeAge<1.35;
  if(bridging){const progress=Math.min(1,bridgeAge/1.2);cut=progress*progress*(3-2*progress);}else if(!live)cut+=(desiredCut-cut)*(1-Math.exp(-dt*(energy>.2?8:2.5)));
  if(useFootage&&requested!==null){energy=Math.max(energy,.95);attack=Math.max(attack,.4);}
  energy*=Math.exp(-dt*2.2);attack*=Math.exp(-dt*5);low*=Math.exp(-dt*1.8);high*=Math.exp(-dt*2.4);
  const heldVoices=[...held.values()];heldVoices.forEach(n=>{n.age+=dt;});
  const sustained=Math.min(.12,heldVoices.reduce((a,n)=>a+n.v*.025,0));energy=Math.max(energy,sustained);
  // Briefly reveal the incoming shot; key attacks always take priority.
  const establish=useFootage?shotExposure(shotAge,shotHasBridge):1;
  strikeAge+=dt;
  const visualGain=noteExposure(establish,strikeAge);
  const pulse=rhythm.step(dt);
  if(useFootage&&sourceKey()==='portfolio'&&!bridging&&pulse>=1.4){
   const shot=SHOTS[shotIndex],progress=builtInVideo.currentTime-shot.start;
   if(progress>=Math.max(shot.minHold,(shot.end-shot.start)*.75))advanceSource();
  }
  const visualEnergy=Math.max(energy,pulse)*visualGain;
  const visualAttack=Math.max(attack,pulse/1.5)*visualGain;
  const visualLow=Math.max(low,pulse*.5)*visualGain;
  const visualHigh=Math.max(high,pulse*.6)*visualGain;
  // A short color-packet flare crests during the bridge, before its clean glimpse.
  const corruption=Math.min(1,Math.max(bridging?Math.pow(Math.sin(Math.PI*Math.min(1,bridgeAge/.92)),.45):0,smooth((visualEnergy-.35)/.65)*visualAttack*1.35))*visualGain;
  const values=new Float32Array(48);const voices=heldVoices.map(n=>({...n,v:n.v*(.06+.94*Math.exp(-n.age*2.2))}));
  for(let i=impulses.length-1;i>=0;i--){const n=impulses[i];n.age+=dt;if(n.age>2.8){impulses.splice(i,1);continue;}if(!held.has(n.id))voices.push({...n,v:n.v*Math.exp(-n.age*1.4)});}
  voices.sort((a,b)=>b.v-a.v);voices.slice(0,12).forEach((n,i)=>values.set([n.x,n.y,n.v*visualGain,n.pitch],i*4));
  const image=live?.tex??(bridging?bridgeTexture:sourceTexture),aspect=live?.aspect??(bridging?bridgeAspect:mediaAspect);
  const mirror=live?.mirror?1:0,frameScale=live?(camera?.frameScale??1):1;
  const footageAspect=builtInVideo.videoWidth/builtInVideo.videoHeight||mediaAspect,focus=useFootage?currentSource().focus:.5;
  const blend=Math.fround(live?0:cut); // WebGL receives a float, even after a long dissolve.
  const previous=raw[1-ri];
  if(needsReset||newPixels||!projection||projection.image!==image||projection.aspect!==aspect||
     projection.mirror!==mirror||projection.frameScale!==frameScale||projection.footageAspect!==footageAspect||
     projection.focus!==focus||projection.cut!==blend){
   draw(sourcePass,raw[ri],{image,footage:footageTexture},{size:[rw,rh],aspect,mirror,frameScale,footageAspect,focus,cut:blend});
   projection={image,aspect,mirror,frameScale,footageAspect,focus,cut:blend};
   ri=1-ri;newPixels=false;sortDirty=true;
  }
  // Keep the original cadence even on repeated input. A fresh frame can arrive
  // between scheduled sorts. A strike still brings the next sort forward.
  const current=raw[1-ri].tex;
  sortAge+=dt;
  if(sortAge>1/12||needsReset){
   if(sortDirty){
    let input=current,index=0;
    for(let stage=2;stage<=128;stage*=2)for(let stride=stage/2;stride>=1;stride/=2){
     draw(sortPass,sort[index],{image:input},{stage,stride});
     input=sort[index].tex;sorted=sort[index];index=1-index;
    }
    sortDirty=false;
   }
   sortAge=0;
  }
  if(needsReset){
   for(const t of [...feedback,previous])draw(copyPass,t,{image:current},{size:[rw,rh],time:0,energy:0,amount:0});
   needsReset=false;
  }
  draw(effectPass,feedback[fi],{image:current,sorted:sorted.tex,history:feedback[1-fi].tex,previous:previous.tex},{size:[rw,rh],notes:values,time,energy:visualEnergy,attack:visualAttack,low:visualLow,high:visualHigh,amount,memory,motion,mode,dt,seed,corruption,reveal:1-visualGain});
  draw(displayPass,null,{image:feedback[fi].tex,sourceImage:current},{size:[width,height],time,energy:visualEnergy,amount,seed,tape:Math.max(0,Math.min(1,s.signalTape??.6))});fi=1-fi;
  frames++;measureTime+=elapsed||dt;measureCPU+=performance.now()-start;
  if(measureTime>1){canvas.dataset.fps=(frames/measureTime).toFixed(1);canvas.dataset.cpuMs=(measureCPU/frames).toFixed(1);frames=0;measureTime=measureCPU=0;}
  canvas.dataset.corruption=corruption.toFixed(3);canvas.dataset.tape=String(s.signalTape??.6);canvas.dataset.shotLabel=currentSource().label;canvas.dataset.minHold=String(SHOTS[shotIndex].minHold);canvas.dataset.transition=bridging?'moshing':'steady';canvas.dataset.shot=String(playlist.position());canvas.dataset.shotId=SHOTS[shotIndex].film;canvas.dataset.shotTime=(builtInVideo.currentTime-SHOTS[shotIndex].start).toFixed(3);canvas.dataset.shotCount=String(SHOTS.length);canvas.dataset.energy=energy.toFixed(3);canvas.dataset.visualEnergy=visualEnergy.toFixed(3);canvas.dataset.pulse=pulse.toFixed(3);canvas.dataset.exposure=visualGain.toFixed(3);canvas.dataset.shotAge=shotAge.toFixed(3);canvas.dataset.establish=establish.toFixed(3);canvas.dataset.held=String(held.size);canvas.dataset.mode=s.signalMode||'flow';canvas.dataset.footage=String(!!live||useFootage&&builtInVideo.readyState>=2);
  canvas.dataset.mediaTime=(live?('currentTime' in live.video?live.video.currentTime:live.stamp):useFootage?builtInVideo.currentTime:sourceKind==='video'?(media as HTMLVideoElement).currentTime:0).toFixed(3);
  canvas.dataset.cut=(live?0:cut).toFixed(2);
 }
 canvas.dataset.source=sourceLabel();
 return {ready,frame,prepareFilmFrame,noteOn,loadFile,resetSource,advanceSource,
  noteOff(note: number){held.delete(note);},
  move(note: number,x: number,y: number){const n=held.get(note);if(!n)return;n.x=Math.max(0,Math.min(1,x));n.y=Math.max(0,Math.min(1,y));},
  setActive(value: boolean){
   if(value===active)return false;
   active=value;canvas.style.display=value?'block':'none';
   holdCamera(value);
   if(value){
    resize();needsReset=true;
    if(media===builtIn)startFootage();
    if(sourceKind==='video'&&media)play(media as HTMLVideoElement);
   }else{
    releaseFeed();
    // Re-entry resets feedback from the source. Leave the paused deck and
    // the preserved canvas intact, reclaim the six transient textures.
    if(width&&!gl.isContextLost())sizeTargets(1,1);
    width=height=0;projection=null;
    held.clear();impulses.length=0;strikeAge=99;rhythm.reset();energy=attack=low=high=0;
    builtInVideo.pause();
    if(sourceKind==='video')(media as HTMLVideoElement | null)?.pause();
   }
   return value;
  },
  dispose(){active=false;holdCamera(false);filmFeed?.close();filmFeed=null;releaseFeed();loadToken++;releaseMedia();discardVideo(builtInVideo);discardVideo(pending?.video);gl.deleteTexture(bridgeTexture);gl.deleteTexture(footageTexture);for(const t of targets){gl.deleteTexture(t.tex);gl.deleteFramebuffer(t.fbo);}gl.deleteTexture(sourceTexture);programs.forEach(p=>gl.deleteProgram(p.p));gl.deleteVertexArray(vao);}
 };
}
