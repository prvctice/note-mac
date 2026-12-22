import * as T from '../shared-pool/vendor/three.module.js';
import {createFilmOptics} from './film-optics.js';
import {NoteSceneQuality} from '../../src/core/scene-quality.js';

// A moving optical exposure: each bead is a discrete sample of a travelling
// lamp. No photograph is displayed, and no trails are accumulated indefinitely.
const clamp=(v:number,a=0,b=1)=>Math.max(a,Math.min(b,v));
const damp=(a:number,b:number,k:number,dt:number)=>a+(b-a)*(1-Math.exp(-k*dt));
const fract=(x:number)=>x-Math.floor(x);
const noise=(n:number)=>fract(Math.sin(n*127.1+311.7)*43758.5453);
// Dense photographed-night dyes: emerald, bottle green and blue-green lead;
// indigo and restrained dark red provide contrast. No orange/pastel sources.
const COLORS=[
 {color:[.62,.015,.030],hot:[.86,.07,.08]},   // dark red
 {color:[.010,.45,.070],hot:[.08,.69,.17]},   // forest green
 {color:[.018,.53,.30],hot:[.09,.79,.48]},    // deep blue-green
 {color:[.025,.62,.12],hot:[.12,.86,.27]},    // emerald
 {color:[.35,.57,.37],hot:[.60,.83,.64]},     // green fluorescent highlight
 {color:[.72,.015,.028],hot:[.96,.08,.10]},   // restrained crimson
 {color:[.018,.26,.38],hot:[.09,.47,.62]},    // petrol blue
 {color:[.009,.63,.16],hot:[.08,.88,.32]},    // rich bottle green
 {color:[.018,.50,.29],hot:[.09,.75,.47]},    // jade
 {color:[.025,.060,.45],hot:[.11,.18,.69]},   // indigo
 {color:[.13,.44,.025],hot:[.27,.66,.10]},    // leaf green
 {color:[.020,.11,.55],hot:[.11,.26,.80]},    // cobalt
 {color:[.24,.025,.42],hot:[.42,.10,.66]},    // deep violet
 {color:[.42,.57,.50],hot:[.75,.88,.81]},    // silver-green highlight
];
/** The settings this scene reads. */
interface PassageSettings{passageStock?:string;passageShutter?:number;passagePace?:number;passageFilm?:number}
/** The camera state an exposure is drawn from: live, or frozen at a release (capturePose). The unwarped base pass
    sets only the path terms, so development and energy are optional (readers fall back to the live values). */
interface Pose{time:number;travel:number;bend:number;shutter:number;steer:number;development?:number;energy?:number}
/** One played lamp of a note's family; once released its pose is frozen and its samples cached. */
interface Burst{note:number;pose:Pose|null;birth:number;released:number|null;velocity:number;end:number;pattern:number;color:number;width:number;seed:number;cache?:Float32Array;cacheKey?:string}
/** What trail() draws along a road: a lane, a burst, or a roadside light. */
interface TrailSource{seed:number;end:number;width:number;color:number;pattern?:number}
interface CityLight{x:number;y:number;r:number;color:number;seed:number}

export function create(canvas:HTMLCanvasElement,getSettings:()=>PassageSettings){
 const renderer=new T.WebGLRenderer({canvas,alpha:false,antialias:false});
 renderer.setPixelRatio(1);renderer.outputColorSpace=T.LinearSRGBColorSpace;
 const plate=document.createElement('canvas'),ctx=plate.getContext('2d',{alpha:false})!;
 function makeTexture(){const t=new T.CanvasTexture(plate);t.minFilter=T.LinearFilter;t.magFilter=T.LinearFilter;t.generateMipmaps=false;return t;}
 let texture=makeTexture();
 const optics=createFilmOptics(renderer,texture,COLORS);
 let width=0,height=0,active=false,time=0,travel=0,energy=0,impulse=0,lastStamp=-1,filmFrame=0,frames=0,total=0,aim=0,steer=0,development=0,attack=0,pressure=0,rush=0,shutter=0,bend=0,lastNote=-100;
 const held=new Map<number,{velocity:number;pitch:number}>(),bursts:Burst[]=[];
 let lampCache:number[]|null=null,pose:Pose|null=null,releasePose:Pose|null=null,releaseTime=-100,sceneExposure=0;
 function capturePose(){return {time,travel,bend,shutter,development,steer,energy};}
 function releaseBurst(b:Burst){if(b.released===null){b.released=time;b.pose=capturePose();}}
 function noteOff(note:number){held.delete(note);for(const b of bursts)if(b.note===note)releaseBurst(b);if(!held.size&&!releasePose){releasePose=capturePose();releaseTime=time;}}

 const lanes=Array.from({length:40},(_,i)=>({
  seed:i+11,end:.085+Math.pow(i/39,1.36)*1.25+(noise(i+81)-.5)*.037,
  start:.015+noise(i+92)*.17,length:.40+noise(i+54)*.69,
  color:i<13?[4,3,0,1,0,10,0,2,0,8,0,1,4][i]:[4,5,6,4,8,2,9,4,6,1,4,9,8,10,7][i%15],
  pattern:i%5,width:(.85+noise(i+431)*1.0)*[.50,.85,1.6,.65,1.0][i%5],rate:.022+noise(i+7)*.040
 }));
 const towers=[{x:.29,y:.345,w:.038,h:.083},{x:.37,y:.321,w:.025,h:.091},{x:.563,y:.276,w:.046,h:.155},{x:.663,y:.316,w:.039,h:.105},{x:.767,y:.334,w:.027,h:.141},{x:.854,y:.346,w:.024,h:.120}];
 const city:CityLight[]=[];towers.forEach((b,k)=>{for(let j=0;j<(k===2?76:42);j++){if(noise(j+k*101)<.23)continue;city.push({x:b.x+(Math.floor(noise(j+76*k)*5)/4-.5)*b.w,y:b.y+noise(j+78+k*33)*b.h,r:1.0+noise(j+44)*1.5,color:[4,7,2,6,8,11][Math.floor(noise(j+53+k*50)*6)],seed:j+k*100});}});
 const lamps=[{x:.044,y:.263,r:5.0},{x:.149,y:.314,r:4.1},{x:.224,y:.333,r:2.5},{x:.289,y:.35,r:2.8},{x:.361,y:.359,r:2.5},{x:.501,y:.60,r:3},{x:.536,y:.62,r:2.6},{x:.761,y:.716,r:2.8}];
 function resize(){
  const r=canvas.getBoundingClientRect(),scale=Math.min(devicePixelRatio||1,1.5,Math.sqrt(1500000/Math.max(1,r.width*r.height)))*NoteSceneQuality.scale;
  const w=Math.max(1,Math.round(r.width*scale)),h=Math.max(1,Math.round(r.height*scale));if(w===width&&h===height)return;
  width=w;height=h;plate.width=w;plate.height=h;
  texture.dispose();texture=makeTexture();renderer.setSize(w,h,false);optics.resize(w,h,texture);paintPlate();lastStamp=-1;
 }
 // One continuous lens path bends both the city and the moving exposures.
 // A little curvature arrives early; broad camera loops arrive only as a
 // sustained performance develops. All offsets vanish with the shutter.
 const lensTable=new Float64Array(2049*4);
 let lensTime=-1,lensBend=-1;
 function opticalPoint(x:number,y:number,age=0){
  const localBend=pose?.bend??bend,phase=(pose?.time??time)*.14,wide=localBend*localBend;
  if(phase!==lensTime||localBend!==lensBend){
   lensTime=phase;lensBend=localBend;
   const rollScale=.72+.28*Math.sin(phase*.63),phaseSin=Math.sin(phase);
   for(let i=0;i<=2048;i++){
    const a=i/2048,roll=(a*(.20*localBend+wide*2.65)+wide*.55*Math.sin(a*Math.PI*2))*rollScale,j=i*4;
    lensTable[j]=Math.cos(roll);lensTable[j+1]=Math.sin(roll);
    lensTable[j+2]=localBend*.055*Math.sin(a*3.8+phase)*a+wide*.25*(Math.sin(a*4.2+phase)-phaseSin);
    lensTable[j+3]=-localBend*.065*Math.sin(a*Math.PI)-wide*.26*Math.sin(a*3.6+phase*.4)*a;
   }
  }
  const lift=clamp((.52-y)/.40);
  x+=localBend*.055*Math.sin(lift*3.5+phase)*lift;
  y+=localBend*.035*Math.sin(x*5.+phase*.73)*lift;
  if(age>0){
   // A dense lens lookup shares the same camera trajectory across lamps.
   // Interpolation error is below a hundredth of a pixel at this resolution.
   const at=clamp(age)*2048,index=Math.min(2047,Math.floor(at)),f=at-index,j=index*4;
   const co=lensTable[j]+(lensTable[j+4]-lensTable[j])*f,si=lensTable[j+1]+(lensTable[j+5]-lensTable[j+1])*f;
   const xx=x-.48,yy=(y-.49)*height/width;
   x=.48+xx*co-yy*si+lensTable[j+2]+(lensTable[j+6]-lensTable[j+2])*f;
   y=.49+(xx*si+yy*co)*width/height+lensTable[j+3]+(lensTable[j+7]-lensTable[j+3])*f;
  }
  return [x,y];
 }
 function lamp(x:number,y:number,r:number,color:number,alpha=1,exposureAge=0){
  if(exposureAge>=0)[x,y]=opticalPoint(x,y,exposureAge);
  if(x<-.04||x>1.04||y<-.05||y>1.07)return;
  if(lampCache)lampCache.push(x,y,r*height/589,color,clamp(alpha));
  else optics.bead(x,y,r*height/589,color,clamp(alpha));
 }
 function cityExposure(x:number,y:number,r:number,color:number,alpha:number){
  const seed=x*971+y*337,life=.48+noise(seed)*.52;
  const localBend=pose?.bend??bend;
  const amount=Math.min(1,(pose?.shutter??shutter)/3)*localBend*(.55+life*.45);
  const continuous=noise(seed+91)<.32;
  const samples=amount>.008?Math.max(2,Math.ceil(amount*(40+localBend*210)*(continuous?2:1))):1;
  if(samples===1){lamp(x,y,r,color,alpha,-1);return;}
  // The skyline itself opens into long curved exposures. Its static primary
  // softens as the shutter develops, leaving a faint city bearing beneath the light.
  lamp(x,y,r,color,alpha,-1);
  for(let i=1;i<samples;i++){
   const age=clamp((i+(noise(seed+i*7)-.5)*.32)/(samples-1));
   const pulse=(.40+.60*noise(seed+i*11))*(1.-age*.35);
   lamp(x,y,r*(.68+noise(seed+i*19)*.32),color,alpha*pulse*(.14+localBend*.10)*(continuous?.62:1)*(releasePose?Math.exp(-(time-releaseTime)*.85):1),age*amount);
  }
 }
 function grade(color:number,seed:number){
  const stock=getSettings().passageStock||'metro';
  if(stock==='sodium')return [5,3,2,3,4,8][(color+seed)%6];
  if(stock==='nocturne')return [4,7,6,9,10,9,11][(color+seed)%7];
  return color;
 }
 function roadParameters(end:number,seed:number){
  const localBend=pose?.bend??bend,localTime=pose?.time??time,localSteer=pose?.steer??steer;
  const vx=.207+(end>.44?.032+noise(seed+8)*.057:(noise(seed+8)-.5)*.018)+localSteer*.034+Math.sin(localTime*.031)*.006;
  const vy=.478+(end>.44?noise(seed+14)*.037:noise(seed+14)*.009)+Math.sin(localTime*.043)*.002;
  return {localBend,localTime,vx,vy,jitter:(noise(seed+13)-.5)*.012};
 }
 function roadPoint(q:number,end:number,seed:number,parameters?:ReturnType<typeof roadParameters>){
  const {localBend,localTime,vx,vy,jitter}=parameters||roadParameters(end,seed);
  const depth=q*q*.22+q*.78;
  const curve=(.035+localBend*.13)*Math.sin(q*Math.PI*1.35)*(1.-q*.22);
  const wave=localBend*localBend*.085*Math.sin(q*6.2+localTime*.16+end*.7)*q;
  return [vx+(end-vx)*depth+curve+wave+jitter*(1-depth),
   vy+.60*depth-localBend*.095*Math.sin(q*Math.PI*1.6)+wave*.35];
 }
 function trail(lane:TrailSource,start:number,length:number,alpha:number){
  const end=Math.min(1.24,start+length),first=Math.max(.007,start),seed=lane.seed;
  const stockColor=grade(lane.color,seed),color=stockColor;
  const pattern=lane.pattern??seed%5;
  const density=lane.width>3?.32:lane.width>2.2?.50:lane.width>1.65?.72:1;
  const road=roadParameters(lane.end,seed),gapRate=2+noise(seed)*3,gapPhase=noise(seed+21),tailLength=.035+noise(seed+28)*.055,headLength=.008+noise(seed+29)*.018;
  const exposureScale=Math.min(1,(pose?.shutter??shutter)/4)/Math.max(.01,end-first),localTravel=(pose?.travel??travel)*.085,pulsePhase=seed+Math.floor((pose?.time??time)*24)*.25;
  let q=first,step=0,pixelSpeed=height;
  const continuous=pattern===0||pattern===4,stepLimit=continuous?1600:700;
  while(q<end&&step<stepLimit){
   const [x,y]=roadPoint(q,lane.end,seed,road);
   const focus=1+1.25*Math.pow(.5+.5*Math.sin(q*9+seed*.73),4);
   const r=lane.width*(.65+q*1.55)*(stockColor===4?.78:1.)*focus;
   const exposureAge=exposureScale*(q-first);
   if(continuous&&step%12===0){
    const p0=opticalPoint(x,y,exposureAge),p1=roadPoint(q+.002,lane.end,seed,road);
    const p2=opticalPoint(p1[0],p1[1],exposureScale*(q+.002-first));
    pixelSpeed=Math.max(height*.2,Math.hypot((p2[0]-p0[0])*width,(p2[1]-p0[1])*height)/.002);
   }
   const pulse=.87+.13*Math.sin(step*2.14+pulsePhase);
   const gap=fract(q*gapRate-localTravel+gapPhase);
   const patternPhase=fract(q*[2,4,18,6,3][pattern]+gapPhase);
   const visible=pattern===0||pattern===4?true:pattern===2?patternPhase<.40:pattern===3?patternPhase<.68:gap>.07;
   const shape=.81+noise(step+seed*39)*.39;
   const tail=clamp((end-q)/tailLength);
   const head=clamp((q-first)/headLength);
   const edge=head*head*(3-2*head)*tail*tail*(3-2*tail);
   const exposed=.26+.74*Math.pow(.5+.5*Math.sin(q*8+seed*.41),3);
   // Separate exposures form soft irregular beads, growing toward the lens.
   if(visible)lamp(x+(noise(step+seed*99)-.5)*.00065,y,r*shape,color,alpha*pulse*density*edge*exposed/Math.sqrt(focus)*(stockColor===4?.84:1),exposureAge);
   const spacing=pattern===0?.48+r*.21:pattern===1?1.2+r*1.35:pattern===4?.7+r*.35:1.2+r*.70;
   const increment=continuous?Math.max(.75,r*.55*height/589)/pixelSpeed:spacing/height/.60*(.85+noise(step+seed*37)*.30);
   q+=Math.max(increment,(end-q)/Math.max(1,stepLimit-step));step++;
  }
 }
 function paintPlate(){
  ctx.globalAlpha=1;ctx.globalCompositeOperation='source-over';
  // Restore the original lifted film negative. City masses remain within the
  // same exposure range rather than appearing as black rectangles.
  const sky=ctx.createLinearGradient(0,0,0,height);sky.addColorStop(0,'#1d201b');sky.addColorStop(.48,'#171a17');sky.addColorStop(1,'#20221c');ctx.fillStyle=sky;ctx.fillRect(0,0,width,height);
  ctx.filter=`blur(${Math.max(2,height*.006)}px)`;
  for(const b of towers){
   const haze=ctx.createLinearGradient(0,(b.y-.02)*height,0,.55*height);
   haze.addColorStop(0,'rgba(35,42,36,0.18)');haze.addColorStop(1,'rgba(35,42,36,0)');
   ctx.fillStyle=haze;ctx.fillRect((b.x-b.w*.70)*width,(b.y-.02)*height,b.w*1.4*width,(.57-b.y)*height);
  }
  ctx.filter='none';
  texture.needsUpdate=true;
 }
 function expose(dt:number){
  const cpuStart=performance.now();
  optics.begin();pose=releasePose;
  for(const p of city)cityExposure(p.x+Math.sin(time*.03+p.seed)*.00055,p.y,p.r,p.color,.70+.12*Math.sin(time*.7+p.seed));
  for(let i=0;i<38;i++){const x=.29+noise(i+321)*.71,y=.418+noise(i+677)*.072;cityExposure(x,y,.7+noise(i+91)*1.6,[4,4,2,0,7,11][i%6],.48+noise(i+823)*.25);}
  for(const p of lamps)cityExposure(p.x,p.y,p.r,2,.82);
  // Quiet traffic is only moving lamps. A shutter trail belongs to a played note.
  const settingShutter=clamp(getSettings().passageShutter??.64);
  const exposing=shutter>.001||bursts.length>0||held.size>0;
  const ambientEnergy=pose?.energy??energy,ambientDevelopment=pose?.development??development;
  const exposureFade=releasePose?Math.exp(-(time-releaseTime)*.85):1;
  for(const lane of lanes){
   const q=.025+fract((pose?.travel??travel)*lane.rate+noise(lane.seed+82))*.94;
   const [x,y]=roadPoint(q,lane.end,lane.seed);
   if(exposing){const length=Math.min(.40,(.06+ambientEnergy*.20+ambientDevelopment*.20)*(.65+noise(lane.seed)*.50));trail(lane,q-length*.55,length,(.22+ambientEnergy*.33+ambientDevelopment*.22)*exposureFade);}

  }
  // Peripheral roadside lights retain isolated pools of darkness.
  for(let i=0;i<29;i++){
   const q=fract(noise(i+61)+(pose?.travel??travel)*(.018+noise(i+66)*.014));
   const end=i%2?1.64:-.23;const [x,y]=roadPoint(q,end,i+88);
   if(exposing)trail({end,seed:i+88,width:.80,color:[4,2,4,6,7][i%5]},q-.03,.035+ambientEnergy*.05+ambientDevelopment*.04,.32*exposureFade);

  }
  // A continuous, unwarped city pass remains underneath every exposure.
  // Its traffic is lightly smeared while playing, then resolves gradually;
  // it never waits for all seven-second exposure tails to be removed.
  const exposurePose=pose;
  pose={time,travel,bend:0,shutter:0,steer:0};
  const baseAlpha=.28+.72*(1-sceneExposure);
  for(const lane of lanes){
   const q=.025+fract(travel*lane.rate+noise(lane.seed+82))*.94;
   const [x,y]=roadPoint(q,lane.end,lane.seed);
   lamp(x,y,lane.width*(.7+q*1.2),grade(lane.color,lane.seed),.64*baseAlpha,-1);
   if(sceneExposure>.01){const [tx,ty]=roadPoint(q-.006*sceneExposure,lane.end,lane.seed);lamp(tx,ty,lane.width*(.6+q),grade(lane.color,lane.seed),.25*sceneExposure,-1);}
  }
  for(let i=0;i<29;i++){
   const q=fract(noise(i+61)+travel*(.018+noise(i+66)*.014));
   const [x,y]=roadPoint(q,i%2?1.64:-.23,i+88);
   lamp(x,y,1.1+q*2.5,[4,2,4,6,7][i%5],.62*baseAlpha,-1);
  }
  pose=exposurePose;
  for(const b of bursts){
   const cacheKey=width+':'+height+':'+(getSettings().passageStock||'metro')+':'+settingShutter;
   const fade=b.released===null?1:Math.exp(-(time-b.released)*.80);
   if(b.pose&&b.cacheKey===cacheKey&&b.cache){
    const data=b.cache;for(let i=0;i<data.length;i+=5)optics.bead(data[i],data[i+1],data[i+2],data[i+3],data[i+4]*fade);
    continue;
   }
   // Released paths no longer move. Keep their exact samples and only fade
   // emission, avoiding thousands of repeated trigonometric evaluations.
   if(b.pose)lampCache=[];
   pose=b.pose||null;
   const localDevelopment=pose?.development??development;
   const age=(b.released??time)-b.birth,attack=1-Math.exp(-age*14);
   const extension=attack*(.30+b.velocity*.43+settingShutter*.35+localDevelopment*.35)*(.62+noise(b.seed+71)*.60)*[.92,.74,1,.50,.84][b.pattern??0];
   const offset=.012+noise(b.seed+55)*.15+Math.sin((pose?.travel??travel)*.33+b.seed)*.018;
   trail(b,offset,extension,Math.min(1,b.velocity*1.20+localDevelopment*.22)*(lampCache?1:fade));
   if(b.velocity>.77)trail({...b,end:b.end+.007,width:b.width*.60,seed:b.seed+1},offset+.045,extension*.74,(lampCache?1:fade)*.68);
   if(lampCache){b.cache=new Float32Array(lampCache);b.cacheKey=cacheKey;lampCache=null;const data=b.cache;for(let i=0;i<data.length;i+=5)optics.bead(data[i],data[i+1],data[i+2],data[i+3],data[i+4]*fade);}
  }
  pose=null;
  canvas.dataset.geometryMs=(performance.now()-cpuStart).toFixed(1);
  optics.expose(dt);
 }
 function noteOn(note:number,velocity=.7,x=.5,y=.5,positioned=false){
  if(!active)return;
  const v=clamp(Number.isFinite(velocity)?velocity:.7),n=Number(note)||60;
  releasePose=null;held.set(note,{velocity:v,pitch:n});lastNote=time;development=Math.min(1,development+.010+v*v*.027);attack=Math.max(attack,v);pressure=Math.min(3.5,pressure+v*v*.44);impulse=Math.min(1.6,impulse+v*.6);
  const pitch=clamp((n-42)/42),end=positioned?clamp(x,-.1,1.3):.09+pitch*1.19;
  const color=pitch<.32?[0,1,0,2][Math.round(n)%4]:[4,4,8,4,6,1,9,3,7,4,8,6][((Math.round(n)%12)+12)%12];
  for(const b of bursts)if(b.note===note)releaseBurst(b);
  const seed=Math.round(n)*7+bursts.length;
  // A note exposes a small family of neighbouring lights, like paired traffic
  // lamps and their reflections, with independent starts and film dyes.
  for(let j=0;j<5;j++)bursts.push({note,pose:null,birth:time-j*.025,released:null,velocity:v*(j===0?1:.66+noise(seed+j)*.3),end:end+(j-2)*(.014+noise(seed+j)*.018),pattern:j,color:pitch<.32?[color,7,5,11,13][j]:[color,[7,2,8][(Math.round(n)%3+3)%3],[5,11,12][(Math.round(n)%3+3)%3],6,[9,13,10][(Math.round(n)%3+3)%3]][j],width:(.67+noise(seed+j+7)*.68+v*.62)*[.24,3.8,.80,1.65,.38][j],seed:seed+j});
  while(bursts.length>96)bursts.shift();aim=positioned?(x-.5)*.7:0;
 }
 function reset(){sceneExposure=0;pose=releasePose=null;releaseTime=-100;optics.reset();held.clear();bursts.length=0;energy=impulse=aim=steer=development=attack=pressure=rush=shutter=bend=0;lastNote=-100;lastStamp=-1;}
 function frame(elapsed:number){
  if(!active)return;resize();const dt=clamp(elapsed,0,.08),s=getSettings();time+=dt;
  let sustain=0,force=0;for(const n of held.values()){sustain+=n.velocity*.065;force+=n.velocity*n.velocity*.10;}
  const sustaining=held.size>0||time-lastNote<.75;
  if(held.size)development=Math.min(1,development+dt*(.012+Math.min(.8,force)*.035));
  development*=Math.exp(-dt*(sustaining?.006:.21));attack*=Math.exp(-dt*5.5);
  pressure*=Math.exp(-dt*1.1);rush=damp(rush,clamp(development*.79+pressure*.19+force*.24),sustaining?1.3:1.9,dt);
  impulse*=Math.exp(-dt*1.55);energy=damp(energy,Math.min(.9,impulse+Math.min(.5,sustain)),impulse+sustain>energy?14:2.2,dt);steer=damp(steer,aim,1.1,dt);
  travel+=dt*(.32+clamp(s.passagePace??.45)*.75)/(1.+development*.35);
  for(let i=bursts.length-1;i>=0;i--)if(bursts[i].released!==null&&time-bursts[i].released!>7)bursts.splice(i,1);
  const opened=bursts.length>0||held.size>0;
  const exposureTarget=held.size?1:releasePose?Math.exp(-(time-releaseTime)*.9):0;
  sceneExposure=damp(sceneExposure,exposureTarget,exposureTarget>sceneExposure?12:3,dt);
  const requested=opened?(.30+clamp(s.passageShutter??.64)*3.1)*(clamp(energy*4)+development*2.7+attack*.32):0;
  shutter=damp(shutter,requested,requested>shutter?7:(opened?.85:3),dt);if(shutter<.025&&!opened)shutter=0;
  const bendTarget=opened?clamp(.12+development*.55+rush*.48):0;
  bend=damp(bend,bendTarget,bendTarget>bend?1.5:.85,dt);if(!opened&&shutter===0){bend=0;releasePose=null;}
  const stamp=Math.floor(time*24);if(stamp!==lastStamp){expose(lastStamp<0?1/24:(stamp-lastStamp)/24);lastStamp=stamp;canvas.dataset.filmFrame=String(++filmFrame);}
  optics.render(time,clamp(s.passageFilm??.58),energy,development);
  frames++;total+=elapsed;if(total>=1.5){canvas.dataset.fps=(frames/total).toFixed(1);frames=0;total=0;}
  canvas.dataset.held=String(held.size);canvas.dataset.energy=energy.toFixed(3);canvas.dataset.time=time.toFixed(2);canvas.dataset.trails=String(bursts.length);canvas.dataset.stock=s.passageStock||'metro';Object.assign(canvas.dataset,{build:development.toFixed(3),attack:attack.toFixed(3),shutter:shutter.toFixed(3),rush:rush.toFixed(3),bend:bend.toFixed(3),releasePose:releasePose?'held':'live',releaseClock:releasePose?releasePose.time.toFixed(4):'',frozenTrails:String(bursts.filter(b=>b.pose).length),sharpTraffic:shutter>.001||opened?'exposed':'visible',baseVisibility:(.28+.72*(1-sceneExposure)).toFixed(3),exposureMix:sceneExposure.toFixed(3),composition:'original-cityscape',lightSources:String(lanes.length+29)});
 }
 canvas.dataset.ready='true';canvas.dataset.revision='night-passage-performance-3';
 return{ready:Promise.resolve(),frame,noteOn,noteOff,move(note:number,x:number){if(held.has(note)){aim=(clamp(x)-.5)*1.5;impulse=Math.min(1.,impulse+.015);}},
  setActive(value:boolean){
   if(value===active)return false;
   active=value;canvas.style.display=value?'block':'none';reset();
   if(value)resize();
   else{
    // Shrink the optical passes along with the hidden plate. resize() repaints it on return.
    renderer.setSize(1,1,false);optics.resize(1,1,texture);
    plate.width=plate.height=1;width=height=0;
   }
   return value;
  },
  dispose(){reset();active=false;optics.dispose();texture.dispose();renderer.dispose();}};
}
