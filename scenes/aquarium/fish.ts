import * as T from '../shared-pool/vendor/three.module.js';
import {lighting,shadowLighting} from './lighting.js?v=optical40';
import {performanceLighting} from './performance.js?v=optical40';
import {opalLighting} from './opal.js?v=opal61';
import {waterProjection} from './refraction.js?v=optical40';
import type {LightRig} from './light-rig.js';

/** A body profile row in anatomy.json: [u, top, bottom, width], as tools/model-fish.py writes it. */
type ProfileRow=number[];
/** One fitted specimen in assets/anatomy.json. */
interface FishModel {positions:number[];normals:number[];uv:number[];indices:number[];profile:ProfileRow[]}
/** createFish's options: the light rig's shadows, or one specimen of a kind (specimen.html). */
export interface FishOptions {lightRig?:LightRig;specimen?:boolean;kind?:number}
/** The per-fish uniforms step() and specimen.html drive (the material has more). */
interface FishUniforms {beat:T.IUniform<number>;thrust:T.IUniform<number>;time:T.IUniform<number>;lightPower:T.IUniform<number>;
  energy:T.IUniform<number>;warmth:T.IUniform<number>;opticalDepth:T.IUniform<number>;opal:T.IUniform<number>}
/** One swimming fish: its mesh and its motion state. */
export interface Fish {mesh:T.Group;uniforms:FishUniforms;nx:number;y:number;z:number;size:number;kind:number;dir:number;heading:number;
  phase:number;seed:number;age:number;wait:number;target:T.Vector3;position:T.Vector3;initialized:boolean;speed:number;turn:number;
  pitch:number;diver:boolean}

// Closed bodies fitted to the photographic silhouettes in Blender. Fins use
// the same UV tissue, so their attachment, colour and scale stay continuous.
const vertex=`
  varying vec2 vUv;varying vec3 vWorld,vNormal,vLocal;
  uniform float beat,thrust,fin,tailSide;
  ${waterProjection}
  void main(){vUv=uv;vLocal=position;vec3 p=position,n=normal;
    float tail=smoothstep(-.26,2.7,p.x),phase=beat-p.x*3.4;
    float amplitude=(.12+thrust*.18)*tail*tail;
    p.z+=sin(phase)*amplitude;
    float slope=-3.4*cos(phase)*amplitude;
    n=normalize(vec3(n.x-slope*n.z,n.y,n.z));
    if(fin>.5){
      p.z+=tailSide*smoothstep(.75,2.4,p.x)*.24;
      float web=abs(p.y)*smoothstep(.08,.45,abs(p.y));
      float pectoral=(1.-smoothstep(-.3,.25,p.x))*step(p.y,-.08);
      p.z+=sin(beat*.73-p.x*4.+p.y*5.)*web*.15;
      p.z+=sin(beat*1.35)*pectoral*.14;
      p.y+=sin(phase*.81)*tail*tail*.022;
    }
    vWorld=(modelMatrix*vec4(p,1.)).xyz;
    vNormal=normalize(mat3(modelMatrix)*n);
    gl_Position=aquariumProject(vWorld);
  }`;
const fragment=`
  varying vec2 vUv;varying vec3 vWorld,vNormal,vLocal;
  uniform sampler2D map,mask;uniform vec2 cell;
  uniform float time,lightPower,energy,warmth,fin,variant,kind;
  ${lighting}${performanceLighting}${opalLighting}
  SHADOW_CHUNK
  void main(){
    vec4 tex=texture2D(map,(clamp(vUv,.002,.998)+cell)/vec2(2.,3.));
    if(tex.a<.04)discard;
    vec2 profile=texture2D(mask,vec2(vUv.x,.5)).rg;
    // Omit the flat photographic body; only the closed volume renders it.
    if(fin>.5){
      if(vUv.x<.23 || (fin>1.5 && vUv.x<.56))discard;
      if(vUv.y>profile.r && vUv.y<profile.g)discard;
    }
    vec3 n=normalize(vNormal);if(!gl_FrontFacing)n=-n;
    vec3 view=normalize(cameraPosition-vWorld);
    vec3 l=normalize(vec3(-2.8,6.8,5.4)-vWorld);
    float visibility=aquariumShadow(vWorld+normalize(vNormal)*.018);
    float key=aquariumLight(vWorld,time)*lightPower*(.08+visibility*.92)*(1.+energy*.28);
    float diffuse=max(0.,dot(n,l));
    vec3 backDirection=normalize(vec3(-.6,6.2,-3.4)-vWorld);
    float backIllumination=aquariumBacklight(vWorld,time)*lightPower*aquariumBackShadow(vWorld+n*.018);
    vec3 backColor=mix(vec3(3.2,2.2,.18),vec3(2.1,2.2,.25),warmth);
    float backSpecular=pow(max(0.,dot(n,normalize(backDirection+view))),24.);
    float backDiffuse=max(0.,dot(n,backDirection));
    float rim=pow(1.-max(0.,dot(n,view)),3.);
    float spec=pow(max(0.,dot(n,normalize(l+view))),38.);
    float pale=(1.-smoothstep(.06,.48,tex.r-tex.b))*smoothstep(.08,.55,tex.r);
    vec3 pigment=tex.rgb;
    // Neutral silver scales pick up the amber lamp; pigment remains deep red.
    pigment*=mix(vec3(1.35,.82,.35),vec3(.95,.66,.24),pale*.45);
    if(variant>.5)pigment*=vec3(1.18,.24,.17);
    if(kind>2.5&&kind<3.5){
      // Calico: retain opal silver and ink backIllumination alongside the copper patches.
      pigment=tex.rgb*mix(vec3(1.2,.77,.45),vec3(.58,.92,1.35),pale);
    }
    if(kind>3.5&&kind<4.5)pigment=tex.rgb*vec3(.58,.76,1.0);
    if(kind>4.5)pigment=mix(tex.rgb*vec3(1.0,.92,.40),vec3(dot(tex.rgb,vec3(.3,.59,.11)))*vec3(1.0,.88,.35),.30);
    float upper=smoothstep(-.29,.30,vLocal.y);
    float exposure=.085+diffuse*.070;
    vec3 c=pigment*exposure+pigment*vec3(1.,.73,.36)*key*(.10+pow(diffuse,1.7)*3.8);
    // Scale highlights retain the pigment beneath them. A tiny neutral glint
    // sits inside a larger amber reflection, rather than bleaching the body.
    c+=mix(vec3(1.8,1.15,.30),pigment*vec3(2.4,1.6,.75),.45)*spec*key*.55;
    c+=vec3(2.0,1.6,.55)*spec*spec*key*.55;
    c+=pigment*rim*key*.08;
    c+=backColor*backIllumination*(pigment*(.02+backDiffuse*.30)+backSpecular*.20+rim*.22);
    c+=pigment*vec3(.025,.065,.17)*(1.-diffuse)*(.25+rim);
    vec3 neon=aquariumNeon(vWorld,time)*lightPower;
    // Colored practical sources reach the curved scales, with a neutral
    // reflection component so green neon can catch a red fish's wet surface.
    float topLight=.16+max(0.,n.y)*.75+rim*.20;
    c+=neon*(pigment*.62+sqrt(max(pigment,vec3(0.)))*.12)*topLight;
    c+=neon*(.16+spec*.65)*(.35+upper*.65);
    float alpha=1.;
    if(fin>.5){
      float chroma=max(tex.r-max(tex.g,tex.b),0.);
      float root=exp(-pow((vUv.x-.56)/.095,2.))*exp(-pow((vUv.y-.52)/.16,2.));
      float membrane=.25+chroma*.42+root*.50;
      c=pigment*vec3(1.,.48,.07)*(.22+key*(1.10+abs(dot(n,l))*1.1));
      c*=1.+root*1.5;
      c+=backColor*backIllumination*(.12+pow(max(0.,dot(-n,backDirection)),2.)*1.7)*tex.rgb;alpha=tex.a*min(1.,membrane);
      c+=neon*(tex.rgb*.42+vec3(.15))*(.35+abs(n.y)*.75);
    }
    if(opal>.001){
      float backVisibility=aquariumBackShadow(vWorld+n*.018);
      vec3 source=opalLight(vWorld,time)*lightPower*(.12+.88*backVisibility);
      float transmission=pow(1.-abs(dot(n,view)),2.);
      float facing=pow(backDiffuse,1.4);
      // Preserve the unlit side of the curved body instead of filling every
      // normal with the same colored ambient light.
      vec3 lit=pigment*(.095+diffuse*.16)+source*pigment*(.10+facing*1.65);
      lit+=source*(rim*.14+backSpecular*.65);
      vec3 strike=opalFishNeon(vWorld,n,view,time,fin>.5?1.:0.)*lightPower*(.15+.85*visibility);
      float exposure=max(strike.r,max(strike.g,strike.b));
      float density=dot(pigment,vec3(.30,.59,.11));
      vec3 rich=max(vec3(0.),mix(vec3(density),pigment,1.65));
      // The pigment clips into vivid scarlet/gold where a source catches it;
      // a smaller clear reflection lets cyan and green skim the wet scales.
      lit+=rich*exposure*1.35+strike*(sqrt(max(pigment,vec3(0.)))*.32+vec3(.13));
      if(fin>.5){
        lit=source*sqrt(max(tex.rgb,vec3(0.)))*(.12+transmission*.7)+pigment*.08;
        lit+=rich*exposure*.85+strike*.36;
        alpha*=.74;
      }
      vec3 sideDirection=normalize(vec3(-6.,2.,-3.5)-vWorld);
      vec3 sideLight=opalSideGreen(vWorld,time)*lightPower;
      float sideFacing=max(0.,dot(n,sideDirection));
      float sideGlint=pow(max(0.,dot(n,normalize(sideDirection+view))),18.);
      float sideThrough=fin>.5?pow(max(0.,dot(-n,sideDirection)),1.5)*.45:0.;
      lit+=sideLight*(pigment*sideFacing*.65+vec3(sideFacing*.07+sideGlint*.52+sideThrough));
      vec3 warmDirection=normalize(vec3(6.,2.2,-4.)-vWorld);
      vec3 warmLight=opalRightWarm(vWorld)*lightPower;
      float warmFacing=max(0.,dot(n,warmDirection));
      float warmGlint=pow(max(0.,dot(n,normalize(warmDirection+view))),18.);
      float warmThrough=fin>.5?pow(max(0.,dot(-n,warmDirection)),1.5)*.55:0.;
      lit+=warmLight*(pigment*warmFacing*.75+vec3(warmFacing*.06+warmGlint*.48+warmThrough));
      // Artistic color overexposure belongs to the illuminated material,
      // never to the whole water image. Retain luminance while deepening dye.
      float peak=max(lit.r,max(lit.g,lit.b));
      lit=pow(max(lit/(peak+.0001),vec3(0.)),vec3(1.+smoothstep(.2,1.8,exposure)*.85))*peak;
      c=mix(c,lit+c*.12,opal);
    }
    float distance=max(0.,2.-vWorld.z);
    c*=exp(-distance*vec3(.10,.045,.022));
    c+=vec3(.001,.005,.007)*distance*.04;
    c=mix(c,c*vec3(.94,1.06,.65),warmth);
    gl_FragColor=vec4(c,alpha);
  }`;
function profileMask(profile:ProfileRow[]){
  const pixels=new Float32Array(512*4);
  for(let i=0;i<512;i++){
    const u=i/511;let top=0,bottom=0;
    if(u>=profile[0][0]&&u<=profile.at(-1)![0]){
      for(let j=1;j<profile.length;j++)if(u<=profile[j][0]){
        const a=profile[j-1],b=profile[j];let t=(u-a[0])/(b[0]-a[0]);t=t*t*(3-2*t);
        top=1-(a[2]+(b[2]-a[2])*t);bottom=1-(a[1]+(b[1]-a[1])*t);break;
      }
    }
    pixels.set([top+.004,bottom-.004,0,1],i*4);
  }
  const texture=new T.DataTexture(pixels,512,1,T.RGBAFormat,T.FloatType);texture.minFilter=texture.magFilter=T.LinearFilter;texture.needsUpdate=true;return texture;
}
export function createFish(scene:T.Scene,texture:T.Texture,options:FishOptions={}){
  const fish:Fish[]=[];let seed=47219,lastSpan=0;
  const fragmentShader=fragment.replace('SHADOW_CHUNK',options.lightRig?shadowLighting:'float aquariumShadow(vec3 p){return 1.;}float aquariumBackShadow(vec3 p){return 1.;}');
  const rand=()=>{seed=(seed*1664525+1013904223)>>>0;return seed/4294967296;};
  const controller=new AbortController();
  let masks:T.DataTexture[]=[];
  const ready=fetch(new URL('./assets/anatomy.json',import.meta.url),{signal:controller.signal}).then(r=>{if(!r.ok)throw Error('Fish anatomy could not load');return r.json();}).then((models:FishModel[])=>{
    // Fetch may have finished while JSON decoding was still pending.
    if(controller.signal.aborted)return;
    const geometry=models.map(data=>{
      const g=new T.BufferGeometry();g.setAttribute('position',new T.Float32BufferAttribute(data.positions,3));g.setAttribute('normal',new T.Float32BufferAttribute(data.normals,3));g.setAttribute('uv',new T.Float32BufferAttribute(data.uv,2));g.setIndex(data.indices);return g;
    });
    masks=models.map(m=>profileMask(m.profile));
    const finGeometry=new T.PlaneGeometry(4.2,1.866667,82,40);finGeometry.translate(.63,0,0);
    // Composition is deliberately asymmetrical: a few near cropped subjects,
    // quiet dark water, smaller fish behind, and varied colour/fin anatomy.
    const setup=[
      [-.28,3.4,2.2,1.30,2,.3],[-.13,1.1,-.8,.88,1,0],[-.10,-1.8,-2.5,.66,0,Math.PI],
      [.12,-.5,.5,.80,4,.3],[.27,-1.8,2.1,1.10,3,.35],[.25,3.2,-1.4,.95,2,2.9],
      [.10,1.3,-1.5,.92,5,1.25],[-.34,-.2,-2.0,.82,0,2.7],[.29,-3.0,-1.8,.80,5,.3],
      [.02,-2.0,-.7,.86,2,3.4],
      [-.3,2.6,-4.5,.40,5,2.8],[.20,.3,-3.5,.53,3,.2],[.05,-2.7,-4.7,.50,4,2.9],[.43,2.5,-3.9,.44,3,2.9]
    ];
    (options.specimen ? [[0,0,0,1,options.kind??0,0]] : setup).forEach(([nx,y,z,size,cell,heading],i)=>{
      const uniforms={...options.lightRig?.uniforms,map:{value:texture},mask:{value:masks[cell]},cell:{value:new T.Vector2(cell%2,2-Math.floor(cell/2))},beat:{value:i*2.4},thrust:{value:.5},time:{value:0},lightPower:{value:1},energy:{value:0},warmth:{value:0},opal:{value:0},opticalDepth:{value:1},fin:{value:0},tailSide:{value:0},variant:{value:cell===2?1:0},kind:{value:cell}};
      const bodyMaterial=new T.ShaderMaterial({uniforms,vertexShader:vertex,fragmentShader,side:T.DoubleSide});
      const fancy=cell===1||cell===2||cell===5;
      const finUniforms={...uniforms,fin:{value:1},tailSide:{value:fancy?1:0}};
      const finMaterial=new T.ShaderMaterial({uniforms:finUniforms,vertexShader:vertex,fragmentShader,side:T.DoubleSide,transparent:true,depthWrite:true});
      const mesh=new T.Group();mesh.scale.setScalar(size);mesh.add(new T.Mesh(geometry[cell],bodyMaterial));mesh.add(new T.Mesh(finGeometry,finMaterial));
      if(fancy){const second=new T.ShaderMaterial({uniforms:{...uniforms,fin:{value:2},tailSide:{value:-1}},vertexShader:vertex,fragmentShader,side:T.DoubleSide,transparent:true,depthWrite:true});mesh.add(new T.Mesh(finGeometry,second));}
      const anatomy=models[cell].profile;
      const eyeUV=[[.139,.525],[.208,.546],[.168,.587],[.170,.566],[.172,.569],[.221,.613]][cell];
      let section=anatomy[1];for(let j=1;j<anatomy.length;j++){if(eyeUV[0]<anatomy[j][0]){const a=anatomy[j-1],b=anatomy[j],t=(eyeUV[0]-a[0])/(b[0]-a[0]);section=a.map((v,k)=>v+(b[k]-v)*t);break;}}
      const center=1-(section[1]+section[2])*.5,half=(section[2]-section[1])*.5;
      const eyey=(eyeUV[1]-.5)*1.866667,eyex=(eyeUV[0]-.35)*4.2;
      const eyez=section[3]*4.2*Math.sqrt(Math.max(.1,1-((eyeUV[1]-center)/half)**2));
      const eyeMaterial=new T.ShaderMaterial({uniforms,vertexShader:`varying vec3 n,p;${waterProjection}
void main(){n=normalize(mat3(modelMatrix)*normal);p=(modelMatrix*vec4(position,1.)).xyz;gl_Position=aquariumProject(p);}`,fragmentShader:`varying vec3 n,p;uniform float time,lightPower;${lighting}${performanceLighting}
void main(){vec3 N=normalize(n),V=normalize(cameraPosition-p),L=normalize(vec3(-2.8,6.8,5.4)-p);float key=aquariumLight(p,time)*lightPower;float rim=pow(1.-abs(dot(N,V)),3.);float glint=pow(max(0.,dot(N,normalize(L+V))),85.);vec3 c=vec3(.003,.005,.004)+vec3(.34,.16,.025)*rim*key+vec3(1.6,1.8,1.5)*glint*key;c+=aquariumNeon(p,time)*(glint*.65+rim*.014);gl_FragColor=vec4(c,1.);}`});
      for(const side of [-1,1]){const eye=new T.Mesh(new T.SphereGeometry(.060,20,14),eyeMaterial);eye.scale.z=.50;eye.position.set(eyex,eyey,side*(eyez+.010));mesh.add(eye);}
      const mouthY=(1-(anatomy[0][1]+anatomy[0][2])*.5-.5)*1.866667;
      const mouth=new T.Mesh(new T.SphereGeometry(.025,16,10),eyeMaterial);mouth.scale.set(.25,1,1.2);mouth.position.set((anatomy[0][0]-.35)*4.2-.008,mouthY,0);mesh.add(mouth);
      scene.add(mesh);
      fish.push({mesh,uniforms,nx,y,z,size,kind:cell,dir:Math.cos(heading)>=0?-1:1,heading,phase:i*2.4,seed:i*1.731,age:0,wait:5+i,target:new T.Vector3(),position:new T.Vector3(),initialized:false,speed:0,turn:0,pitch:0,diver:[3,6,9].includes(i)});
    });
  });
  function choose(f:Fish,span:number){
    if(f.diver){f.target.set((rand()-.5)*span*.26,-2.5+rand()*5.2,T.MathUtils.clamp(f.z+(rand()-.5)*1.3,-4.7,3.8));f.wait=18+rand()*18;return;}
    f.target.set(f.dir*span*(f.z>2.?.37:.48),T.MathUtils.clamp(f.position.y+(rand()-.5)*2.2,-3.8,4.5),T.MathUtils.clamp(f.z+(rand()-.5)*1.3,-4.7,3.8));f.wait=28+rand()*24;
  }
  return {fish,ready,
    dispose(){
      controller.abort();
      for(const mask of masks)mask.dispose();
      masks.length=fish.length=0;
    },
    step(time:number,dt:number,aspect:number,energy:number,pace=1,warmth=0,lightPower=1,opticalDepth=1,opal=0){
      const span=10*aspect;
      if(lastSpan&&Math.abs(span-lastSpan)>.001){const ratio=span/lastSpan;for(const f of fish){if(f.initialized){f.position.x*=ratio;f.target.x*=ratio;}}}
      lastSpan=span;
      const neighborhood=fish.map(f=>f.initialized?f.position.clone():null);
      for(const f of fish){
        if(!f.initialized){f.position.set(f.nx*span,f.y,f.z);choose(f,span);f.initialized=true;}
        f.age+=dt*pace;f.wait-=dt*pace;
        const delta=f.target.clone().sub(f.position);
        if(delta.length()<.65||(!f.diver&&f.position.x*f.dir>span*(f.z>2.?.37:.48))||f.wait<0){f.dir=-f.dir;choose(f,span);delta.copy(f.target).sub(f.position);}
        // Steer before contact rather than letting photographed bodies slide
        // through one another. Their vertical and depth lanes stay independent.
        const steering=delta.clone().normalize();
        for(let j=0;j<fish.length;j++){
          if(fish[j]===f||!neighborhood[j])continue;
          const away=f.position.clone().sub(neighborhood[j]!),distance=away.length();
          const clearance=(f.size+fish[j].size)*.72;
          if(distance>.001&&distance<clearance){const pressure=1.-distance/clearance;steering.addScaledVector(away,pressure*pressure*2.2/distance);}
        }
        steering.z-=Math.max(0.,f.position.z-2.2)*1.6;
        const desired=Math.atan2(steering.z,-steering.x),turn=Math.atan2(Math.sin(desired-f.heading),Math.cos(desired-f.heading));
        f.heading+=T.MathUtils.clamp(turn,-.30*dt*pace,.30*dt*pace);f.turn+=(turn-f.turn)*(1.-Math.exp(-dt*2.));
        const stroke=T.MathUtils.smoothstep(Math.sin(f.age*.82+f.seed),-.55,.75);
        const breedPace=(f.kind===1||f.kind===5)?.74:1.08;
        const turnLoad=Math.min(1,Math.abs(turn)/1.6);
        const cruise=(.24+f.size*.06)*(.55+stroke*.80)*pace*breedPace*(1.-turnLoad*.55);
        f.speed+=(cruise-f.speed)*(1.-Math.exp(-dt*1.6));f.phase+=dt*(2.3+stroke*3.4)*Math.max(.1,pace)*breedPace;
        const desiredPitch=T.MathUtils.clamp(Math.atan2(steering.y,Math.hypot(steering.x,steering.z)),f.diver?-1.15:-.35,f.diver?1.15:.35);
        f.pitch+=(desiredPitch-f.pitch)*(1.-Math.exp(-dt*.7));
        const planar=f.speed*Math.cos(f.pitch);
        f.position.x-=Math.cos(f.heading)*planar*dt;f.position.z+=Math.sin(f.heading)*planar*dt;
        f.position.y+=Math.sin(f.pitch)*f.speed*dt;
        // Reserve room for the entire trailing fin while turning near the pane.
        const depthExtent=(Math.abs(Math.sin(f.heading))*2.7+.45*Math.abs(Math.cos(f.heading)))*f.size;
        f.position.z=T.MathUtils.clamp(f.position.z,-5.3+depthExtent*.35,4.0-depthExtent);
        const pitch=f.pitch;
        f.mesh.position.copy(f.position);f.mesh.rotation.set(0,f.heading,-pitch);f.mesh.rotateX(T.MathUtils.clamp(f.turn*.07,-.14,.14));
        const u=f.uniforms;u.beat.value=f.phase;u.thrust.value=stroke;u.time.value=time;u.lightPower.value=lightPower;u.energy.value=energy;u.warmth.value=warmth;u.opticalDepth.value=opticalDepth;u.opal.value=opal;
      }
    }
  };
}
