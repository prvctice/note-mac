import * as T from '../shared-pool/vendor/three.module.js';
import {createLensRain,lensWash} from './lens.js';
import type {MusicalGesture} from './response.js';
/** The stage light's uniforms on every petal material (botany.js flowerMaterial). */
interface StageUniforms { stageTime: {value: number}; stageEnergy: {value: number}; stageAim: {value: T.Vector3} }
type StagedObject = T.Object3D & {material?: {uniforms?: Partial<StageUniforms>}};
const vertex=`varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}`;
export function createOptics(renderer: T.WebGLRenderer,scene: T.Scene,camera: T.PerspectiveCamera) {
  const lens=createLensRain();let previousTime=0,focusDistance: number | null=null,reflectionTime=-1;
  const litPetals: StageUniforms[]=[];scene.traverse((object: StagedObject)=>{if(object.material?.uniforms?.stageAim)litPetals.push(object.material.uniforms as StageUniforms);});
  const lightAim=new T.Vector3(0,1,0),lightTarget=new T.Vector3();
  const quadCamera=new T.OrthographicCamera(-1,1,1,-1,0,1);
  const screen=new T.Scene(),quad=new T.Mesh(new T.PlaneGeometry(2,2));screen.add(quad);
  const target=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthTexture:new T.DepthTexture(1,1)});
  const reflectionSource=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType});
  const bloomA=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false});
  const bloomB=bloomA.clone();
  const background=new T.ShaderMaterial({depthWrite:false,vertexShader:vertex,uniforms:{time:{value:0},energy:{value:0},tone:{value:.5},voices:{value:new T.Vector3()},reflection:{value:reflectionSource.texture}},fragmentShader:`
    varying vec2 vUv;uniform float time,energy,tone;uniform vec3 voices;uniform sampler2D reflection;
    // Bounded arithmetic avoids the diagonal precision bands of large sin arguments.
    float hash(vec2 p){
      vec3 q=fract(vec3(mod(p,289.).xyx)*.1031);
      q+=dot(q,q.yzx+33.33);
      return fract((q.x+q.y)*q.z);
    }
    float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+1.),f.x),f.y);}
    void main(){vec2 u=vUv;vec3 c=mix(vec3(.002,.008,.009),vec3(.009,.043,.062),pow(1.-u.y,.8));
    float haze=noise(u*3.+vec2(time*.017,0.))*.65+noise(u*8.-vec2(time*.012,0.))*.35;
    c+=vec3(.012,.037,.039)*haze*exp(-pow((u.y-.3)*2.,2.));
    // A separate rear projection of the actual garden: reflected, dragged and torn.
    // Foreground geometry is drawn over it, so the destruction stays behind petals.
    vec2 field=u*vec2(3.6+voices.z*2.,4.8+voices.z*3.);
    float fold=noise(field+vec2(time*.12,-time*.09));
    float curl=noise(field.yx*1.7+vec2(-time*.2,fold*2.));
    vec2 reflected=vec2(1.-u.x,.13+(1.-u.y)*.64);
    reflected.x+=sin(u.y*8.+fold*5.+time*.5)*(.025+energy*.16);
    reflected.y+=(curl-.5)*(.04+energy*.13);
    float tear=smoothstep(.52,.76,noise(field*2.+vec2(fold,time*.2)));
    reflected.x+=(tear-.5)*(energy*.12+voices.z*.10);
    vec3 ghost=vec3(0.);
    for(int i=0;i<8;i++){
      float t=float(i)/7.-.5;
      vec2 smear=vec2(t*.065*sin(fold*6.),t*(.16+energy*.22+voices.x*.22));
      vec2 sampleUv=clamp(reflected+smear,.015,.985);
      vec3 exposure=texture2D(reflection,sampleUv).rgb;
      exposure.r=texture2D(reflection,clamp(sampleUv+vec2(.012+energy*.025,0.),.015,.985)).r;
      exposure.b=texture2D(reflection,clamp(sampleUv-vec2(.015+energy*.035,0.),.015,.985)).b;
      ghost+=exposure/8.;
    }
    float veil=.45+.55*noise(field*.6+vec2(time*.025,0.));
    ghost*=mix(vec3(.72,.44,.68),vec3(.8,.69,.45),tone);
    c=c*.32+ghost*(.16+energy*.85)*veil;
    gl_FragColor=vec4(c,1.);}`});
  const bright=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:target.texture}},fragmentShader:`
    varying vec2 vUv;uniform sampler2D map;void main(){vec3 c=texture2D(map,vUv).rgb;
    float l=max(c.r,max(c.g,c.b));gl_FragColor=vec4(c*smoothstep(.56,1.5,l),1.);}`});
  const blur=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:bloomA.texture},direction:{value:new T.Vector2()}},fragmentShader:`
    varying vec2 vUv;uniform sampler2D map;uniform vec2 direction;
    void main(){vec3 c=texture2D(map,vUv).rgb*.227027;
    c+=(texture2D(map,vUv+direction*1.384615).rgb+texture2D(map,vUv-direction*1.384615).rgb)*.316216;
    c+=(texture2D(map,vUv+direction*3.230769).rgb+texture2D(map,vUv-direction*3.230769).rgb)*.070270;
    gl_FragColor=vec4(c,1.);}`});
  const final=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:target.texture},depth:{value:target.depthTexture},bloom:{value:bloomA.texture},resolution:{value:new T.Vector2()},filmResolution:{value:new T.Vector2()},voices:{value:new T.Vector3()},waveTypes:{value:new Float32Array(8)},lensWash:{value:new T.Vector4()},dropMotion:{value:Array.from({length:12},()=>new T.Vector4())},dropShape:{value:Array.from({length:12},()=>new T.Vector4(1,0,0,1))},rivulets:{value:Array.from({length:32},()=>new T.Vector4())},rivuletLife:{value:Array.from({length:32},()=>new T.Vector2())},drops:{value:Array.from({length:12},()=>new T.Vector4(-1,-1,.01,0))},waves:{value:Array.from({length:8},()=>new T.Vector4(.5,.5,10,0))},tone:{value:.5},atmosphere:{value:0},focus:{value:12},softness:{value:.5},time:{value:0}},fragmentShader:`
    varying vec2 vUv;uniform sampler2D map,depth,bloom;uniform vec2 resolution,filmResolution;
    uniform float focus,softness,time,atmosphere,tone;uniform vec3 voices;uniform float waveTypes[8];uniform vec4 waves[8];uniform vec4 drops[12];uniform vec4 lensWash;uniform vec4 dropMotion[12];uniform vec4 dropShape[12];uniform vec4 rivulets[32];uniform vec2 rivuletLife[32];
    // Bounded arithmetic avoids the diagonal precision bands of large sin arguments.
    float hash(vec2 p){
      vec3 q=fract(vec3(mod(p,289.).xyx)*.1031);
      q+=dot(q,q.yzx+33.33);
      return fract((q.x+q.y)*q.z);
    }
    float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+1.),f.x),f.y);}
    vec3 spectrum(float t){return .55+.45*cos(6.283185*(vec3(0.,-.33,-.67)+t));}
    float distanceAt(vec2 u){float z=texture2D(depth,u).r;return .1*50./(50.-z*(50.-.1));}
    void main(){
    vec2 aspect=vec2(resolution.x/resolution.y,1.);vec2 shift=vec2(0.);
    // Loop-invariant: the depth under this pixel does not change per wave.
    float depthLayer=smoothstep(focus-.7,focus+1.8,distanceAt(vUv));
    for(int i=0;i<8;i++){
      vec4 note=waves[i];if(note.w<=0.)continue;vec2 delta=(vUv-note.xy)*aspect;float radius=length(delta);
      float front=exp(-pow((radius-note.z*.55)/.28,2.));
      float register=waveTypes[i];
      float ripple=sin(radius*mix(12.,26.,register)-note.z*mix(7.,13.,register))*front*exp(-note.z*1.3)*note.w;
      vec2 radial=normalize(delta+vec2(.0001));vec2 curl=vec2(-radial.y,radial.x);
      float layer=mix(.7+depthLayer*.55,1.2-depthLayer*.5,register);
      shift+=mix(radial,curl,register*.65)*ripple*.028*layer/aspect;
    }
    vec2 turbulence=vec2(noise(vUv*vec2(5.,7.)+vec2(time*.5,tone)),noise(vUv*vec2(7.,4.)-vec2(time*.3,.4)))-.5;
    shift+=turbulence*atmosphere*.037;
    shift*=.16; // A small front response; the large motion lives in the rear projection.
    float water=0.,waterRim=0.,waterGlint=0.,waterCaustic=0.,lensCoverage=0.;
    for(int i=0;i<12;i++){
      vec4 drop=drops[i],motion=dropMotion[i];
      if(drop.w<.002)continue;
      vec2 rel=(vUv-drop.xy)*aspect;
      // The wet trail a running drop leaves above itself, thinning with height.
      float top=motion.w;
      if(top>drop.y+.002&&vUv.y>drop.y&&vUv.y<top){
        float along=(vUv.y-drop.y)/(top-drop.y);
        float trailX=mix(drop.x,motion.z,along)+sin(vUv.y*23.+float(i)*1.7)*.004;
        float halfWidth=drop.z*mix(.42,.16,sqrt(along))*(.75+.25*sin(vUv.y*140.+float(i)));
        float across=(vUv.x-trailX)*aspect.x/halfWidth;
        float film=exp(-across*across*2.)*exp(-(vUv.y-drop.y)*3.)*drop.w;
        shift+=vec2(-across*halfWidth*.9,.004)*film/aspect;
        waterRim+=exp(-pow((abs(across)-1.)*3.,2.))*film*.25;
        waterGlint+=exp(-pow((across+.45)*3.5,2.))*film*.12;
        lensCoverage=max(lensCoverage,film*.6);
      }
      if(dot(rel,rel)>drop.z*drop.z*(2.6+clamp(motion.x*5.,0.,1.)*4.))continue;
      vec4 form=dropShape[i];
      vec2 q=rel/drop.z;
      float lean=form.z;q=vec2(q.x*cos(lean)-q.y*sin(lean),q.x*sin(lean)+q.y*cos(lean));
      q.x*=form.x;
      // Gravity sags the lower half; a running drop pulls into a short streak.
      float running=clamp(motion.x*5.,0.,1.);
      q.y*=q.y<0.?.82:1.08;q.y/=1.+running*1.1;
      float angle=atan(q.y,q.x);
      float irregular=1.+form.y*sin(angle*2.+float(i)*2.3)+form.y*.6*sin(angle*3.+float(i)*4.1);
      float r=length(q)*irregular,mask=(1.-smoothstep(.55,1.05,r))*drop.w;
      float size=smoothstep(.004,.03,drop.z);
      // A drop on glass is a small ball lens: it shows the garden shrunk and upside down.
      shift+=-(1.1+form.w*.8)*q*drop.z*mask/aspect;
      lensCoverage=max(lensCoverage,mask);
      water=max(water,mask*.45);
      waterRim+=exp(-pow((r-.9)*7.,2.))*drop.w*form.w*(.12+.14*size);
      waterGlint+=exp(-length((q-vec2(-.3,.38))*vec2(1.,1.5))*14.)*drop.w*(.12+.18*size);
      // Light focused through the drop gathers in a crescent on its lower edge.
      waterCaustic+=exp(-pow((r-.62)*6.,2.))*smoothstep(.1,-.7,q.y)*mask*form.w*.3;
      float arrival=exp(-motion.y*10.)*drop.w;
      float impact=exp(-pow((r-(1.+motion.y*5.))*12.,2.))*arrival;
      shift+=q*impact*.005/aspect;water=max(water,impact*.35);
    }
    vec2 streamShift=vec2(0.);float streamCoverage=0.,glassLight=0.,glassEdge=0.;
    for(int i=0;i<32;i++){
      if(lensWash[i/8]<=0.)continue;vec4 segment=rivulets[i];vec2 state=rivuletLife[i];
      // Interpolate the drainage path as a continuous cubic, never straight facets.
      vec2 a=segment.xy,b=segment.zw;
      float t=clamp((vUv.y-a.y)/min(-.0001,b.y-a.y),0.,1.);
      vec2 previous=a,next=b;
      if(i%8>0)previous=rivulets[i-1].xy;
      if(i%8<7)next=rivulets[i+1].zw;
      float t2=t*t,t3=t2*t;
      float center=.5*((2.*a.x)+(-previous.x+b.x)*t+(2.*previous.x-5.*a.x+4.*b.x-next.x)*t2+(-previous.x+3.*a.x-3.*b.x+next.x)*t3);
      float width=max(.0001,mix(state.x,state.y,t*t*(3.-2.*t)));
      float lateral=(vUv.x-center)*aspect.x;
      float across=lateral/width;
      float vertical=1.-smoothstep(0.,.025,max(a.y-vUv.y-.15,vUv.y-a.y));
      float profile=exp(-across*across*1.6)*vertical*lensWash[i/8];
      float surge=.5+.5*sin(vUv.y*16.+time*2.5+float(i/8)*2.);
      // A smoothly rounded thickness field bends the underlying photograph.
      // No outline or bevel: wetness is visible in moving magnification.
      vec2 refraction=vec2(-across*width*1.3,.012+.016*surge);
      if(profile>streamCoverage){
        streamCoverage=profile;streamShift=refraction*profile/aspect;
        glassLight=exp(-pow((across+.5)*2.6,2.))*profile*.06;glassEdge=exp(-pow((abs(across)-1.)*2.,2.))*vertical*lensWash[i/8]*.1;
      }
    }
    shift+=streamShift;water=max(water,streamCoverage*.85);
    lensCoverage=max(lensCoverage,streamCoverage);
    float filmFrame=mod(floor(time*18.),4096.);
    vec2 weave=vec2(noise(vec2(filmFrame,.4))-.5,noise(vec2(.7,filmFrame))-.5)*.0015;
    vec2 uv=clamp(vUv+shift+weave,.002,.998);
    float d=distanceAt(uv);float coc=(4.8+min(abs(d-focus)*3.5,18.))*softness+water*(2.+8.*softness);
    vec3 col=texture2D(map,uv).rgb;float weight=1.;
    for(int i=0;i<12;i++){float a=float(i)*2.399963;float r=sqrt((float(i)+.5)/12.);
    vec2 offset=vec2(cos(a),sin(a))*r*(1.+coc*2.)/filmResolution;
    float sd=distanceAt(uv+offset);float w=mix(.45,1.,smoothstep(d-.9,d-.3,sd));
    col+=texture2D(map,uv+offset).rgb*w;weight+=w;}
    col/=weight;
    // Clear water retains an optical image inside the softer film exposure.
    vec2 glassPixel=vec2(1.5)/filmResolution;
    vec3 transmittedImage=texture2D(map,uv).rgb*.4;
    transmittedImage+=(texture2D(map,clamp(uv+glassPixel,.002,.998)).rgb+texture2D(map,clamp(uv-glassPixel,.002,.998)).rgb)*.3;
    col=mix(col,transmittedImage,lensCoverage*.28);
    col*=1.+waterCaustic*.9;
    vec2 smear=vec2(.025*sin(tone*6.+.6)+voices.z*.015,.055+voices.x*.02)*atmosphere*.2;
    vec3 trail=vec3(0.);
    for(int i=1;i<=8;i++)trail+=texture2D(map,clamp(uv-smear*float(i)/8.,.002,.998)).rgb/8.;
    col=mix(col,trail,atmosphere*.10);
    vec2 split=vec2(.018,.006)*atmosphere*.2;
    col.r=mix(col.r,texture2D(map,clamp(uv+split,.002,.998)).r,atmosphere*.10);
    col.b=mix(col.b,texture2D(map,clamp(uv-split,.002,.998)).b,atmosphere*.10);
    vec3 glow=texture2D(bloom,uv).rgb;
    vec2 dispersion=(uv-.5)*(.008*softness+.004*atmosphere);
    glow.r=texture2D(bloom,uv+dispersion).r;glow.b=texture2D(bloom,uv-dispersion).b;
    col+=glow*(.14+softness*.22+atmosphere*.12);
    // Warm emulsion bleed follows lit edges; the dark surround stays dark.
    vec3 halo=max(vec3(0.),glow-texture2D(map,uv).rgb*.2);
    col+=halo*vec3(.34,.105,.025)*.38;
    // One slow, continuous moisture field. Color comes from broad light scatter,
    // not a collection of rainbow particles or a painted arc in the sky.
    vec2 flow=vUv*vec2(resolution.x/resolution.y,1.);
    float drift=noise(flow*2.4+vec2(time*.035,-time*.018));
    float folds=noise(flow*5.+vec2(drift*1.7,time*.035));
    float wave=vUv.y+.13*sin(flow.x*3.+time*.2+drift*2.)+.09*folds;
    float ribbon=noise(flow*vec2(4.,3.)+vec2(drift,time*.04));
    float vapor=smoothstep(.22,.8,drift*.6+folds*.4);
    float light=max(glow.r,max(glow.g,glow.b));
    vec3 silk=mix(vec3(.52,.64,.69),spectrum(wave*.7+drift*.3-time*.025),.46);
    col+=silk*vapor*(.003+.018*atmosphere)*(.4+ribbon)*(.6+light);
    // Wide, wavelength-separated scattering of existing scene highlights.
    vec2 spread=vec2(.055+.018*sin(time*.2),.008*sin(flow.x*3.+time*.4));
    vec3 flare=vec3(texture2D(bloom,vUv+spread).r,texture2D(bloom,vUv).g,texture2D(bloom,vUv-spread).b);
    col+=flare*(.02+atmosphere*.10)*vapor;

    // Broken graphite contours use local color gradients, not depth steps.
    vec2 inkPixel=vec2(1.4)/filmResolution;
    float pencilFrame=mod(floor(time*8.),4096.);
    vec2 pencilMotion=vec2(noise(vec2(pencilFrame,4.)),noise(vec2(7.,pencilFrame)))-.5;
    float jitter=(noise(uv*filmResolution*.05+pencilMotion*atmosphere*.7)-.5)*.8;
    inkPixel*=1.+voices.z*.6;
    vec3 edgeX=texture2D(map,uv+vec2(inkPixel.x*(1.+jitter),0.)).rgb-texture2D(map,uv-vec2(inkPixel.x,0.)).rgb;
    vec3 edgeY=texture2D(map,uv+vec2(0.,inkPixel.y)).rgb-texture2D(map,uv-vec2(0.,inkPixel.y)).rgb;
    float contour=smoothstep(.045,.2,length(edgeX)+length(edgeY));
    col*=1.-contour*(.25+.2*noise(uv*filmResolution*.35+pencilMotion*atmosphere*1.8));
    col*=1.-min(.75,waterRim*.5+glassEdge*.3);
    col+=vec3(.85,.93,1.)*(waterGlint*.75+glassLight);
    // Dense reversal-film color: colored shadows, vivid dyes, coarse moving grain.
    col=vec3(1.)-exp(-col*.95);col=pow(max(col,vec3(0.)),vec3(.50));
    float luma=dot(col,vec3(.2126,.7152,.0722));col=mix(vec3(luma),col,1.14);
    col=max(vec3(0.),(col-.065)*1.13);
    col+=vec3(.004,.015,.012)*(1.-smoothstep(.08,.38,luma));
    col*=1.-.45*pow(length((vUv-.5)*vec2(1.,.85)),1.5);
    vec2 grainCell=floor(vUv*filmResolution/1.6);
    vec2 grainSeed=vec2(mod(filmFrame*17.,251.),mod(filmFrame*31.,241.));
    float grain=hash(grainCell+grainSeed)+hash(grainCell*1.7+grainSeed.yx)+hash(grainCell*.7-grainSeed)-1.5;
    // Preserve the film texture at a stable display size across rendering tiers.
    float grainVisibility=1.;
    col+=grain*(.07+.028*luma)*grainVisibility;
    col+=vec3(grain*.008,0.,-grain*.008)*grainVisibility;gl_FragColor=vec4(clamp(col,0.,1.),1.);}`});
  function resize(w: number,h: number) {reflectionTime=-1;target.setSize(w,h);reflectionSource.setSize(Math.ceil(w/2),Math.ceil(h/2));bloomA.setSize(Math.ceil(w/4),Math.ceil(h/4));bloomB.setSize(Math.ceil(w/4),Math.ceil(h/4));final.uniforms.resolution.value.set(w,h);final.uniforms.filmResolution.value.set(w/renderer.getPixelRatio()*1.25,h/renderer.getPixelRatio()*1.25);}
  // Hidden scenes keep 1×1 buffers; the next resize reallocates full size.
  function release() {for(const t of [target,reflectionSource,bloomA,bloomB])t.setSize(1,1);reflectionTime=-1;}
  function pass(material: T.Material,destination: T.WebGLRenderTarget | null) {quad.material=material;renderer.setRenderTarget(destination);renderer.render(screen,quadCamera);}
  function render(time: number,softness: number,gesture: MusicalGesture={energy:0,tone:.5,waves:[]},rain=.16) {
    const dt=Math.max(0,time-previousTime);
    lightTarget.set(Math.sin(time*.13)*1.15,1.1+Math.sin(time*.11)*.2,.35);
    lightAim.lerp(lightTarget,1-Math.exp(-dt*1.5));
    for(const u of litPetals){u.stageTime.value=time;u.stageEnergy.value=0;u.stageAim.value.copy(lightAim);}
    const washes=[0,1,2,3].map(lane=>lensWash(time,lane));
    final.uniforms.lensWash.value.fromArray(washes);
        const drops=lens.step(Math.max(0,time-previousTime),time,gesture.energy,rain);previousTime=time;
    for(let i=0;i<12;i++){const d=drops[i];final.uniforms.drops.value[i].set(d.x,d.y,d.r,Math.min(1,Math.max(0,d.age)*12)*Math.min(1,Math.max(0,d.life-d.age)*3));final.uniforms.dropShape.value[i].set(d.squash??1,d.lobe??0,d.tilt??0,d.depth??1);final.uniforms.dropMotion.value[i].set(d.speed,Math.max(0,d.age),d.x0,d.kind===1&&d.age>=d.hold?d.top:-1);}
    for(let i=0;i<32;i++){const t=lens.trails[i];final.uniforms.rivulets.value[i].set(t.x,t.y,t.x2,t.y2);final.uniforms.rivuletLife.value[i].set(t.width,t.width2);}
    renderer.autoClear=true;
    // This image is heavily smeared behind the live flowers. Refresh it at 20 Hz.
    if(time-reflectionTime>=.05||reflectionTime<0){renderer.setRenderTarget(reflectionSource);renderer.setClearColor(0x000000,1);renderer.render(scene,camera);reflectionTime=time;}
    background.uniforms.time.value=time;background.uniforms.energy.value=gesture.energy;background.uniforms.tone.value=gesture.tone;background.uniforms.voices.value.fromArray(gesture.voices??[0,0,0]);
    pass(background,target);
    renderer.autoClear=false;renderer.clearDepth();renderer.render(scene,camera);renderer.autoClear=true;
    pass(bright,bloomA);
    for(let i=0;i<2;i++) {
      blur.uniforms.map.value=bloomA.texture;blur.uniforms.direction.value.set((1+i*2)/bloomA.width,0);pass(blur,bloomB);
      blur.uniforms.map.value=bloomB.texture;blur.uniforms.direction.value.set(0,(1+i*2)/bloomA.height);pass(blur,bloomA);
    }
    final.uniforms.time.value=time;final.uniforms.softness.value=softness;final.uniforms.atmosphere.value=gesture.energy;final.uniforms.tone.value=gesture.tone;final.uniforms.voices.value.fromArray(gesture.voices??[0,0,0]);
    for(let i=0;i<8;i++){const w=gesture.waves[i];final.uniforms.waveTypes.value[i]=w?.register??.5;final.uniforms.waves.value[i].set(w?.x??.5,w?.y??.5,w?.age??10,w?.strength??0);}
    const focusTarget=camera.position.distanceTo(new T.Vector3(.45,2.3,1.0))+Math.sin(time*.16)*.48+(gesture.voices?.[0]??0)*.65-(gesture.voices?.[2]??0)*.55;
    focusDistance=focusDistance===null?focusTarget:T.MathUtils.lerp(focusDistance,focusTarget,1-Math.exp(-dt*.9));
    final.uniforms.focus.value=focusDistance;
    pass(final,null);
  }
  return {resize,render,release,splash:lens.splash};
}
