import * as T from '../shared-pool/vendor/three.module.js';
import {lighting,shadowLighting,volumeShadowLighting} from './lighting.js?v=optical40';
import {createGlassOptics} from './glass-optics.js?v=opal61';
import {createGlare} from './glare.js?v=opal61';
import {performanceLighting} from './performance.js?v=optical40';
import {opalLighting,opalBackground} from './opal.js?v=opal61';
import {filmFinish,filmDiffusion} from './film.js?v=opal61';
import type {LightRig} from './light-rig.js';
import type {Water} from './water.js';
/** The settings Aquarium reads: the app's settings (scene-catalog.js's aquarium entry), or the study page's own.
    aquariumOpticalGlass is the study's ?glass=legacy switch; the app never sets it. */
export interface AquariumSettings {
  aquariumLook?:'original'|'opal';aquariumFilm?:number;aquariumPrism?:number;aquariumDepth?:number;aquariumGlass?:number;
  aquariumLight?:number;aquariumPace?:number;aquariumSoftness?:number;aquariumStretch?:number;aquariumWarmth?:number;
  aquariumOpticalGlass?:boolean;
}
const vertex=`varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}`;
const noise=`float hash(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+1.),f.x),f.y);}`;
export function createOptics(renderer:T.WebGLRenderer,scene:T.Scene,camera:T.PerspectiveCamera,tank:T.Texture,lightRig:LightRig,glassTexture:T.Texture,water:Water){
  const target=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthTexture:new T.DepthTexture(1,1)});
  const backdrop=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false});
  const diffusionBuffer=backdrop.clone();
  let backdropScale=1;
  const volumeBuffer=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false});
  const atmosphere=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false});
  const a=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false}),b=a.clone();
  let historyA=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false}),historyB=historyA.clone(),previousTime=0;
  const lensBuffer=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false});
  const solidGlass=createGlassOptics(renderer,camera,lensBuffer.texture,glassTexture);
  let renderWidth=1,renderHeight=1,lensScale=.75;
  function resizeLens(){
    const w=Math.max(1,Math.round(renderWidth*lensScale)),h=Math.max(1,Math.round(renderHeight*lensScale));
    lensBuffer.setSize(w,h);water.depth(target.depthTexture,w,h,lensScale);
  }
  const screen=new T.Scene(),quad=new T.Mesh(new T.PlaneGeometry(2,2)),ortho=new T.OrthographicCamera(-1,1,1,-1,0,1);screen.add(quad);
  const back=new T.ShaderMaterial({vertexShader:vertex,depthTest:false,depthWrite:false,uniforms:{...lightRig.uniforms,inverseProjection:{value:camera.projectionMatrixInverse},cameraWorld:{value:camera.matrixWorld},lightPower:{value:1},opal:{value:0},map:{value:tank},time:{value:0},energy:{value:0},warmth:{value:0},aspect:{value:1}},fragmentShader:`
    varying vec2 vUv;uniform sampler2D map;uniform float time,energy,warmth,aspect,lightPower;uniform mat4 inverseProjection,cameraWorld;${noise}${lighting}${performanceLighting}${shadowLighting}${opalLighting}${opalBackground}
    void main(){if(opal>.5){gl_FragColor=vec4(opalTank(vUv,time,aspect),0.);return;}vec2 u=vUv;u.x=.5+(u.x-.5)*min(1.,aspect/1.5);u.y=u.y;

      vec3 c=texture2D(map,u).rgb;
      c*=mix(vec3(.80,.82,.87),vec3(.88,.79,.41),warmth);
      vec4 cp=inverseProjection*vec4(vUv*2.-1.,1.,1.);vec3 ray=normalize(mat3(cameraWorld)*(cp.xyz/cp.w));
      vec3 origin=cameraWorld[3].xyz;
      vec3 entry=origin+ray*((4.6-origin.z)/ray.z);
      vec3 waterRay=refract(ray,vec3(0.,0.,1.),1./1.333);
      vec3 floorPoint=entry+waterRay*((-4.85-entry.y)/min(-.0001,waterRay.y));
      float floorMask=(1.-smoothstep(.060,.115,vUv.y))*step(-7.,floorPoint.z);
      float floorLight=aquariumLight(floorPoint,time)*aquariumShadow(floorPoint+vec3(0.,.03,0.))*lightPower;
      c*=mix(1.,.65+floorLight*2.8,floorMask);
      c+=c*aquariumNeon(floorPoint,time)*floorMask*1.8;
      c+=c*vec3(.95,.55,.09)*aquariumBacklight(floorPoint,time)*aquariumBackShadow(floorPoint+vec3(0.,.03,0.))*floorMask*2.;
      if(waterRay.y>.001){
        float surfaceDistance=(5.12-entry.y)/waterRay.y;
        vec3 surfacePoint=entry+waterRay*surfaceDistance;
        surfacePoint+=waterRay*(aquariumSurfaceHeight(surfacePoint.xz,time)/waterRay.y);
        float surfaceMask=(1.-smoothstep(3.8,4.5,surfacePoint.z))*smoothstep(-8.,-6.6,surfacePoint.z)*step(0.,surfaceDistance);
        vec2 slope=aquariumSurfaceSlope(surfacePoint.xz,time);
        vec3 normal=normalize(vec3(-slope.x,1.,-slope.y));
        vec3 toEye=normalize(entry-surfacePoint);
        vec3 reflected=reflect(-toEye,-normal);
        float sourceReflection=pow(max(0.,dot(reflected,normalize(vec3(-.28,-.32,.9)))),26.);
        float ripple=pow(.5+.5*sin(surfacePoint.x*4.4+surfacePoint.z*3.+time*.9+aquariumSurfaceHeight(surfacePoint.xz,time)*28.),7.);
        float fresnel=pow(1.-abs(dot(toEye,normal)),3.);
        vec3 surfaceColor=vec3(.012,.045,.049)*(fresnel*.7+ripple*.4);
        surfaceColor+=vec3(.42,.35,.13)*sourceReflection*(.2+ripple)*lightPower;
        surfaceColor+=aquariumNeon(surfacePoint,time)*(.012+ripple*.028+sourceReflection*.08);
        c+=surfaceColor*surfaceMask;
      }
      gl_FragColor=vec4(c,0.);
    }`});
  const volume=new T.ShaderMaterial({vertexShader:vertex,uniforms:{...lightRig.uniforms,map:{value:target.texture},depth:{value:target.depthTexture},inverseProjection:{value:camera.projectionMatrixInverse},cameraWorld:{value:camera.matrixWorld},time:{value:0},energy:{value:0},warmth:{value:0},lightPower:{value:1},opal:{value:0}},fragmentShader:`
    varying vec2 vUv;uniform sampler2D map,depth;uniform mat4 inverseProjection,cameraWorld;uniform float time,energy,warmth,lightPower;
    ${noise}${lighting}${performanceLighting}${volumeShadowLighting}${opalLighting}
    void main(){
      vec4 scene=texture2D(map,vUv);float z=4./(40.-texture2D(depth,vUv).r*39.9);
      float hitPath=clamp(z-10.4,.3,12.);float ds=12./24.;
      vec4 unproject=inverseProjection*vec4(vUv*2.-1.,1.,1.);
      vec3 ray=normalize(mat3(cameraWorld)*(unproject.xyz/unproject.w));vec3 origin=cameraWorld[3].xyz;
      vec3 entry=origin+ray*((4.6-origin.z)/ray.z);
      vec3 waterRay=refract(ray,vec3(0.,0.,1.),1./1.333);
      vec3 scatter=vec3(0.);float transmission=1.;
      for(int i=0;i<24;i++){
        float distance=(float(i)+.5)*ds;
        vec3 pos=entry+waterRay*(-distance/waterRay.z);
        float mask=1.-scene.a*smoothstep(hitPath-.12,hitPath+.12,distance);
        mask*=1.-smoothstep(5.02,5.20,pos.y);
        float density=(.0006+.0016*noise(pos.xy*.85+vec2(pos.z*.22,time*.018)))*mask;
        float lit=pow(max(0.,aquariumLight(pos,time)-.40),1.3)*.42*aquariumShadow(pos);
        vec3 tint=mix(vec3(.95,.69,.28),vec3(.53,.77,.24),warmth);
        float backIllumination=max(0.,aquariumBacklight(pos,time)-.42)*.24*aquariumBackShadow(pos);
        vec3 backTint=mix(vec3(.75,.34,.055),vec3(.45,.43,.08),warmth);
        float caustic=shopCaustic(pos,time);
        float shaft=exp(-pow((pos.x+1.8-(5.2-pos.y)*.08)/.24,2.));
        lit+=opal*(caustic*.8+shaft*2.4)*aquariumShadow(pos);
        vec3 neon=mix(aquariumNeon(pos,time)*.80,opalNeon(pos,time)*1.15*aquariumBackShadow(pos),opal);
        neon+=(opalSideGreen(pos,time)*.45+opalRightWarm(pos)*.55)*opal*aquariumBackShadow(pos);
        scatter+=transmission*(tint*lit+backTint*backIllumination+neon)*density*mix(1.,3.2,opal)*ds*lightPower*(1.1+energy*.25);
        transmission*=exp(-density*ds*1.7);
      }
      gl_FragColor=vec4(scatter,transmission);
    }`});
  const copyBackground=new T.ShaderMaterial({vertexShader:vertex,depthTest:false,depthWrite:false,uniforms:{map:{value:backdrop.texture}},fragmentShader:'varying vec2 vUv;uniform sampler2D map;void main(){gl_FragColor=texture2D(map,vUv);}'});
  const compose=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:target.texture},volume:{value:volumeBuffer.texture}},fragmentShader:`varying vec2 vUv;uniform sampler2D map,volume;void main(){vec4 s=texture2D(map,vUv),v=texture2D(volume,vUv);gl_FragColor=vec4(s.rgb*v.a+v.rgb,s.a);}`});
  const accumulate=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:atmosphere.texture},history:{value:historyA.texture},delta:{value:1/60},decay:{value:.95},time:{value:0},energy:{value:0},opal:{value:0}},fragmentShader:`
    varying vec2 vUv;uniform sampler2D map,history;uniform float decay,time,energy,delta,opal;
    void main(){vec3 current=texture2D(map,vUv).rgb;current*=smoothstep(.20,1.2,max(current.r,max(current.g,current.b)));
    vec2 drift=mix(vec2(.028+energy*.075,.010*sin(vUv.x*6.+time*.3)),vec2(.002*sin(vUv.y*6.+time*.3),-.028-energy*.075),opal)*delta;
    vec3 previous=texture2D(history,clamp(vUv-drift,.001,.999)).rgb;
    gl_FragColor=vec4(mix(current,previous,decay),1.);}`});
  const bright=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:atmosphere.texture},opal:{value:0}},fragmentShader:`varying vec2 vUv;uniform sampler2D map;uniform float opal;void main(){vec3 c=texture2D(map,vUv).rgb;float peak=max(c.r,max(c.g,c.b));gl_FragColor=vec4(c*smoothstep(mix(.18,.75,opal),mix(.9,1.8,opal),peak),1.);}`});
  const blur=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:a.texture},direction:{value:new T.Vector2()},sigma:{value:3}},fragmentShader:`varying vec2 vUv;uniform sampler2D map;uniform vec2 direction;uniform float sigma;
    void main(){vec3 c=vec3(0.);float total=0.;
    for(int i=-16;i<=16;i++){float t=float(i);float w=exp(-t*t/(2.*sigma*sigma));c+=texture2D(map,clamp(vUv+direction*t,.001,.999)).rgb*w;total+=w;}
    gl_FragColor=vec4(c/total,1.);}`});
  const glare=createGlare(pass);
  const final=new T.ShaderMaterial({vertexShader:vertex,uniforms:{...lightRig.uniforms,backdrop:{value:backdrop.texture},streakMap:{value:glare.texture},glassMap:{value:glassTexture},waterVolume:{value:volumeBuffer.texture},map:{value:atmosphere.texture},depth:{value:target.depthTexture},bloom:{value:a.texture},history:{value:historyA.texture},resolution:{value:new T.Vector2()},opal:{value:0},time:{value:0},energy:{value:0},glass:{value:0},softness:{value:.4},stretch:{value:.5},warmth:{value:0},thickness:{value:1},lightPower:{value:1},solid:{value:0},linearOutput:{value:0},inverseProjection:{value:camera.projectionMatrixInverse},cameraWorld:{value:camera.matrixWorld},viewProjection:{value:new T.Matrix4()},waves:{value:Array.from({length:8},()=>new T.Vector4(.5,.5,10,0))}},fragmentShader:`
    varying vec2 vUv;uniform sampler2D map,depth,bloom,history,glassMap,waterVolume,streakMap,backdrop;uniform vec2 resolution;
    uniform float time,energy,glass,softness,stretch,warmth,thickness,lightPower,solid,linearOutput;uniform mat4 inverseProjection,cameraWorld,viewProjection;uniform vec4 waves[8];${noise}${lighting}${performanceLighting}${shadowLighting}${opalLighting}
    void main(){
      vec2 aspect=vec2(resolution.x/resolution.y,1.);vec2 u=vUv;vec2 displacement=vec2(0.);float localEnergy=0.;
      for(int i=0;i<8;i++){
        vec4 w=waves[i];vec2 d=(u-w.xy)*aspect;
        float veil=exp(-dot(d,d)*3.2)*exp(-w.z*.7)*w.w;
        localEnergy+=veil;
        displacement+=vec2(sin(d.y*9.+w.z*.5)*.0025,cos(d.x*7.-w.z*.3)*.0006)*veil;
      }
      vec2 glassUV=vec2(.5+(u.x-.5)*min(1.,aspect.x/1.5),u.y);
      vec3 glassPhoto=texture2D(glassMap,glassUV).rgb;
      float deposit=dot(texture2D(glassMap,glassUV,5.).rgb,vec3(.3,.5,.2));
      float flow=noise(u*vec2(3.,5.));
      vec2 glassNormal=vec2(noise(u*vec2(5.,3.)),noise(u*vec2(3.,6.)))-.5;
      displacement+=glassNormal*.008*thickness;
      displacement+=vec2(sin(u.y*14.+flow*5.),sin(u.x*11.))*.003;
      displacement+=(u-.5)*pow(length(u-.5),2.)*.035;
      // Alternating fluted glass blocks refract the live tank, including fish.
      vec2 tile=u*vec2(aspect.x*5.2,5.2);vec2 cell=floor(tile);vec2 p=fract(tile)-.5;
      float vertical=step(.5,mod(cell.x+cell.y,2.));
      float ridge=sin(mix(p.y,p.x,vertical)*275.+noise(tile*28.)*.65);
      vec2 flute=mix(vec2(0.,ridge),vec2(ridge,0.),vertical);
      vec2 edge=pow(abs(p)*2.,vec2(12.))*sign(p);
      displacement+=(flute*.0023+edge*.018)*glass;
      vec2 border=min(u,1.-u);
      displacement*=smoothstep(vec2(0.),vec2(.06),border);
      vec2 uv=clamp(u+displacement,.002,.998);
      // Trace air -> front glass -> rear glass -> water. The two uneven
      // faces produce parallax and differential magnification at each depth.
      vec4 cameraPoint=inverseProjection*vec4(uv*2.-1.,1.,1.);
      vec3 eye=cameraWorld[3].xyz;
      vec3 incident=normalize(mat3(cameraWorld)*(cameraPoint.xyz/cameraPoint.w));
      vec2 face=uv*vec2(aspect.x*4.3,5.1);
      float h=noise(face),hx=noise(face+vec2(.018,0.)),hy=noise(face+vec2(0.,.018));
      vec3 frontNormal=normalize(vec3((hx-h)*4.,(hy-h)*4.,1.));
      vec3 backNormal=normalize(vec3((hx-h)*3.4+sin(face.y*3.)*.012,(hy-h)*3.2,1.));
      vec3 entry=eye+incident*((5.2-eye.z)/incident.z);
      vec3 throughGlass=refract(incident,frontNormal,1./1.52);
      float paneDepth=.08+thickness*.28;
      vec3 exitPoint=entry+throughGlass*(-paneDepth/throughGlass.z);
      vec3 throughWater=refract(throughGlass,backNormal,1.52/1.333);
      if(solid<.5){
      float lensDepth=0.;
      for(int sampleIndex=0;sampleIndex<12;sampleIndex++){
        float a=float(sampleIndex)*2.399963;vec2 o=vec2(cos(a),sin(a))*.018;
        float rd=texture2D(depth,clamp(uv+o,.002,.998)).r;
        lensDepth+=min(22.,4./(40.-rd*39.9))/12.;
      }
      vec3 intercept=exitPoint+throughWater*((15.-lensDepth-exitPoint.z)/throughWater.z);
      vec4 clip=viewProjection*vec4(intercept,1.);
      vec2 refractedUV=clamp(clip.xy/clip.w*.5+.5,.002,.998);
      uv=mix(uv,refractedUV,smoothstep(.0,.09,min(min(u.x,1.-u.x),min(u.y,1.-u.y))));
      }
      float rawDepth=texture2D(depth,uv).r;float z=4./(40.-rawDepth*39.9);
      float pathLength=clamp(z-10.4,.25,12.);
      float coc=z<14.3?min(1.65,(14.3-z)*.60):min(1.1,(z-14.3)*.28);
      if(z>30.)coc=.15;
      // A changing optical footprint through several layers of water. The
      // centre ray stays stable: this changes focus and refraction, not the
      // position of the entire image. Fish retain independent propulsion.
      vec2 bent=vec2(0.);float aberration=0.;
      for(int layer=0;layer<4;layer++){
        float d=(float(layer)+.5)*pathLength/4.;
        vec2 q=uv*vec2(3.7,6.4)+vec2(d*.31,-d*.23);
        float drift=time*(.06+float(layer)*.013);
        float n0=noise(q+vec2(drift,-drift*.37));
        float n1=noise(q+vec2(drift+.03,-drift*.37));
        float n2=noise(q+vec2(drift,-drift*.37+.03));
        bent+=vec2(n1-n0,n2-n0)*(.6+d*.11);
        aberration+=n0*.25;
      }
      float lens=(.35+aberration*.65+deposit*5.)*thickness;
      float radius=(2.5+softness*7.+coc*coc*5.+localEnergy*3.)/resolution.y;
      radius*=mix(1.,.36,opal);
      vec2 axis=normalize(mix(vec2(1.,bent.y*4.+sin(uv.y*4.+time*.07)*.09),vec2(bent.x*.6,1.),opal));
      vec2 perpendicular=vec2(-axis.y,axis.x);
      float amount=clamp(.15+energy*.55+localEnergy*.46,0.,1.)*stretch;
      float lengthening=(.007+softness*.009+lens*.008)*(.60+min(pathLength,9.)*.07)*mix(1.,.24,opal);
      vec3 c=vec3(0.);float total=0.;
      for(int i=0;i<40;i++){
        float angle=float(i)*2.399963;
        float r=sqrt((float(i)+.5)/40.);
        float shutter=(float(i)+.5)/40.-.5;
        // The uneven pane admits a tighter bundle within the broad scattered
        // footprint. Both remain defocused; this preserves internal light and
        // dark structure without restoring an unfiltered image of the fish.
        float core=1.-step(10.,float(i));
        shutter=mix(shutter,(float(i)+.5)/10.-.5,core);
        r=mix(r,sqrt((float(i)+.5)/10.),core);
        float weight=mix(exp(-shutter*shutter*12.),.65,core);
        vec2 offset=vec2(cos(angle),sin(angle))*r*radius*mix(1.,.42,core);
        offset+=axis*shutter*lengthening*mix(1.,.28,core);
        offset+=perpendicular*shutter*shutter*bent.x*.05*thickness;
        c+=texture2D(map,clamp(uv+offset,.001,.999)).rgb*weight;
        total+=weight;
      }
      c/=total;
      if(opal>.5){
        float waterline=.77+sin(uv.x*11.+time*.38)*.004+sin(uv.x*29.-time*.51)*.0015;
        if(uv.y>waterline){
          float d=uv.y-waterline;
          vec2 reflected=vec2(uv.x+sin(d*83.+uv.x*17.+time*.6)*(.003+d*.045),waterline-d*.85);
          vec4 reflectedFish=texture2D(map,clamp(reflected,.002,.998));
          c=mix(texture2D(backdrop,uv).rgb,reflectedFish.rgb*.80,clamp(reflectedFish.a*.55,0.,.55));
        }
      }

      vec4 suspended=texture2D(waterVolume,uv);
      c=c*suspended.a+suspended.rgb;
      // The two glass faces contribute a weak separated image with a small
      // wavelength-dependent displacement. This remains soft in silence.
      vec2 dispersion=axis*(.0008+thickness*.0012)*(1.+coc*.35);
      vec3 fringe=vec3(texture2D(map,clamp(uv+dispersion,.001,.999)).r,
                       texture2D(map,uv).g,
                       texture2D(map,clamp(uv-dispersion,.001,.999)).b);
      c=mix(c,fringe,.045*(1.-solid));
      vec3 glow=texture2D(bloom,uv).rgb;
      c+=glow*(mix(.24,.95,opal)+softness*mix(.40,.65,opal)+energy*mix(.55,.30,opal));
      // Long exposure light has a broad smooth footprint, separate from anatomy.
      vec3 streak=texture2D(streakMap,uv).rgb;
      float performed=mix(min(1.25,energy),.10+min(1.25,energy)*.4,opal)*stretch;
      c+=streak*performed*(2.8+stretch*2.2);
      c+=texture2D(streakMap,clamp(uv+mix(vec2(.005,-.002),vec2(.001,.005),opal),.001,.999)).rgb*vec3(.32,.065,.012)*performed;
      // Red halation and the weaker second reflection inside the thick pane.
      vec3 memory=texture2D(history,clamp(uv+glassNormal*.015,.001,.999)).rgb;
      vec3 redGhost=texture2D(bloom,clamp(uv+vec2(.007,-.003),.001,.999)).rgb;
      c+=memory*vec3(.46,.075,.014)*(.28);
      c+=redGhost*vec3(.52,.075,.008)*thickness;
      c+=texture2D(map,clamp(uv+vec2(.013,-.006)+glassNormal*.01,.001,.999)).rgb*.042;
      // The overhead source grazes the water line, blooming beyond the frame.
      float lampX=.5-2./(aspect.x*10.);
      float surfaceDrift=aquariumSurfaceHeight(vec2(u.x*8.,2.),time);
      float overheadGlow=exp(-pow((u.y-1.025-surfaceDrift*.18)/.075,2.))*exp(-pow((u.x-lampX-surfaceDrift*.35)/.16,2.));
      overheadGlow*=.65+.35*sin(time*.72+u.x*13.)*sin(time*.72+u.x*13.);
      c+=mix(vec3(1.8,1.45,.55),vec3(.95,1.8,.35),warmth)*overheadGlow*(.07+energy*.15)*lightPower;
      if(solid<.5){
      // The front face catches a different light from the water behind it.
      // Fresnel reflection, ghosting between faces, and illuminated deposits
      // make the physical pane legible without adding an opaque fog layer.
      vec3 reflected=reflect(incident,frontNormal);
      float fresnel=.043+(1.-.043)*pow(1.-abs(dot(-incident,frontNormal)),5.);
      float lampReflection=pow(max(0.,dot(reflected,normalize(vec3(-.36,.22,1.)))),110.);
      float softReflection=pow(max(0.,dot(reflected,normalize(vec3(.50,.48,1.)))),30.);
      float glassFog=noise(u*vec2(4.,7.))*noise(u*vec2(7.,3.)+.7);
      float bloomOnPane=dot(glow,vec3(.3,.5,.2));
      float fineDirt=pow(noise(u*vec2(aspect.x,1.)*840.),15.);
      float streak=pow(noise(vec2(u.x*180.,u.y*3.)),9.)*noise(u*vec2(9.,6.));
      float scuff=pow(noise(u*vec2(aspect.x,1.)*105.),6.)*glassFog;
      vec3 paneTint=mix(vec3(.16,.27,.28),vec3(.24,.26,.11),warmth);
      c+=paneTint*fresnel*(lampReflection*1.6+softReflection*.18)*(1.+energy*.5);
      c+=glassPhoto*(.08+min(.40,bloomOnPane)*.48)*(.4+thickness*.6)*lightPower;
      c+=paneTint*(fineDirt*.08+streak*.01+scuff*.03)*(bloomOnPane*.8+.035+u.y*.035)*thickness;

      c*=1.-glassFog*.06*thickness;
      float grazing=pow(abs(u.x-.5)*2.,18.);
      float glassEdge=exp(-pow((abs(u.x-.5)-.487)/.003,2.));
      float paneEdge=.978+sin(u.y*3.8)*.003;
      float firstFace=exp(-pow((u.x-paneEdge)/.0017,2.));
      float secondFace=exp(-pow((u.x-paneEdge+.008*thickness)/.0033,2.));
      float edgeLightOnGlass=.1+.9*pow(.5+.5*sin(u.y*4.8+1.),2.);
      c+=vec3(.018,.10,.11)*(firstFace*.5+secondFace*.35)*edgeLightOnGlass;
      c+=texture2D(map,vec2(clamp(1.-abs(u.x-paneEdge)*2.,.02,.98),uv.y)).rgb*(firstFace+secondFace)*.07;
      c*=1.-grazing*.3;
      c+=vec3(.001,.002,.002)*glassEdge*pow(u.y,.7);
      }
      float seam=max(smoothstep(.455,.499,abs(p.x)),smoothstep(.455,.499,abs(p.y)));
      float bevel=exp(-pow((abs(p.x)-.459)/.018,2.))+exp(-pow((abs(p.y)-.459)/.018,2.));
      float edgeLight=pow(abs(p.x)*2.,22.)+pow(abs(p.y)*2.,22.);
      float glassTexture=.65+noise(tile*68.)*.7;
      c=mix(c,c*.30+vec3(.042,.071,.039)*edgeLight*glassTexture,glass*seam*.85);
      c+=glass*vec3(.053,.074,.042)*bevel*glassTexture;
      c+=glass*vec3(.054,.078,.051)*pow(.5+.5*ridge,10.)*(.55+noise(tile*2.)*.65)*glassTexture;
      if(linearOutput>.5){gl_FragColor=vec4(c,1.);return;}
      // Film halation, gently lifted green shadows, and fine moving grain.
      c=c*1.20/(1.+max(c.r,max(c.g,c.b))*1.05);
      c=pow(max(c,vec3(0.)),vec3(.454545));
      c*=1.-.36*pow(length((u-.5)*vec2(1.1,.9)),1.5);
      float grain=hash(gl_FragCoord.xy+floor(time*24.)*vec2(17.13,9.71))-.5;
      c+=grain*(.040+.035*sqrt(max(c.r,max(c.g,c.b))));
      gl_FragColor=vec4(c,1.);
    }`});
  const diffuse=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:null as T.Texture|null},time:{value:0},film:{value:.85},softness:{value:.7},resolution:{value:new T.Vector2()}},fragmentShader:`varying vec2 vUv;uniform sampler2D map;uniform float time,film,softness;uniform vec2 resolution;void main(){${filmDiffusion}}`});
  const finish=new T.ShaderMaterial({vertexShader:vertex,uniforms:{map:{value:solidGlass.texture},bloom:{value:a.texture},time:{value:0},film:{value:0},opal:{value:0},softness:{value:.7},resolution:{value:new T.Vector2()}},fragmentShader:`varying vec2 vUv;uniform sampler2D map,bloom;uniform float time,film,opal,softness;uniform vec2 resolution;${noise}
    void main(){${filmFinish}}`});
  function pass(material:T.ShaderMaterial,dest:T.WebGLRenderTarget|null){quad.material=material;renderer.setRenderTarget(dest);renderer.render(screen,ortho);}
  return {
    waves:final.uniforms.waves.value,
    dispose(){
      glare.dispose();
      solidGlass.dispose();
      for(const rt of [target,backdrop,diffusionBuffer,volumeBuffer,atmosphere,a,b,historyA,historyB,lensBuffer])rt.dispose();
      for(const material of [back,volume,copyBackground,compose,accumulate,bright,blur,final,diffuse,finish])material.dispose();
      quad.geometry.dispose();
      screen.clear();
    },
    reset(){for(const rt of [historyA,historyB]){renderer.setRenderTarget(rt);renderer.clear();}renderer.setRenderTarget(null);previousTime=0;},
    loadEnvironment(texture:T.Texture){solidGlass.loadEnvironment(texture);},
    resize(w:number,h:number){backdrop.setSize(Math.max(1,Math.round(w*backdropScale)),Math.max(1,Math.round(h*backdropScale)));diffusionBuffer.setSize(Math.max(1,w>>1),Math.max(1,h>>1));diffuse.uniforms.resolution.value.set(w,h);glare.resize(w,h);finish.uniforms.resolution.value.set(w,h);renderWidth=w;renderHeight=h;resizeLens();solidGlass.resize(w,h);target.setSize(w,h);atmosphere.setSize(w,h);volumeBuffer.setSize(Math.max(1,w>>1),Math.max(1,h>>1));a.setSize(Math.max(1,w>>3),Math.max(1,h>>3));b.setSize(Math.max(1,w>>3),Math.max(1,h>>3));historyA.setSize(Math.max(1,w>>2),Math.max(1,h>>2));historyB.setSize(Math.max(1,w>>2),Math.max(1,h>>2));final.uniforms.resolution.value.set(w,h);back.uniforms.aspect.value=w/h;},
    render(time:number,energy:number,settings:AquariumSettings){
      const opal=settings.aquariumLook==='opal';
      const nextBackdropScale=opal?.75:1;
      if(nextBackdropScale!==backdropScale){backdropScale=nextBackdropScale;backdrop.setSize(Math.max(1,Math.round(renderWidth*backdropScale)),Math.max(1,Math.round(renderHeight*backdropScale)));}
      bright.uniforms.opal.value=opal?1:0;back.uniforms.opal.value=opal?1:0;final.uniforms.opal.value=opal?1:0;
      const requestedScale=(settings.aquariumGlass??0)>.5?1:.75;
      if(requestedScale!==lensScale){lensScale=requestedScale;resizeLens();}
      lightRig.render();
      back.uniforms.time.value=time;back.uniforms.energy.value=energy;back.uniforms.warmth.value=settings.aquariumWarmth??.18;back.uniforms.lightPower.value=.25+(settings.aquariumLight??.8)*.95;
      renderer.autoClear=true;
      if(opal){pass(back,backdrop);pass(copyBackground,target);}else pass(back,target);
      renderer.autoClear=false;renderer.render(scene,camera);renderer.autoClear=true;
      const vu=volume.uniforms;vu.opal.value=opal?1:0;vu.time.value=time;vu.energy.value=energy;vu.warmth.value=settings.aquariumWarmth??.18;vu.lightPower.value=.25+(settings.aquariumLight??.8)*.95;pass(volume,volumeBuffer);pass(compose,atmosphere);glare.render(atmosphere.texture,energy,settings.aquariumStretch??.78,opal);
      const solid=settings.aquariumOpticalGlass!==false && (settings.aquariumGlass??0)<.5;
      const glassOutput=atmosphere.texture;
      for(const m of [accumulate,bright,final])m.uniforms.map.value=glassOutput;
      final.uniforms.map.value=target.texture;
      final.uniforms.solid.value=solid?1:0;
      accumulate.uniforms.opal.value=opal?1:0;accumulate.uniforms.history.value=historyA.texture;accumulate.uniforms.time.value=time;accumulate.uniforms.energy.value=energy;accumulate.uniforms.delta.value=Math.min(.05,Math.max(.001,time-previousTime));accumulate.uniforms.decay.value=Math.exp(-accumulate.uniforms.delta.value/.46);previousTime=time;pass(accumulate,historyB);
      [historyA,historyB]=[historyB,historyA];final.uniforms.history.value=historyA.texture;
      pass(bright,a);blur.uniforms.map.value=a.texture;blur.uniforms.direction.value.set(opal?0:1/a.width,opal?1/a.height:0);blur.uniforms.sigma.value=2.+energy*(settings.aquariumStretch??.65)*10.;pass(blur,b);
      blur.uniforms.map.value=b.texture;blur.uniforms.direction.value.set(opal?1/a.width:0,opal?0:1/a.height);blur.uniforms.sigma.value=1.2;pass(blur,a);
      camera.updateMatrixWorld();
      const u=final.uniforms;u.viewProjection.value.multiplyMatrices(camera.projectionMatrix,camera.matrixWorldInverse);u.time.value=time;u.energy.value=energy;u.glass.value=settings.aquariumGlass??0;u.softness.value=(settings.aquariumSoftness??.42)*(opal?.75:1);u.stretch.value=settings.aquariumStretch??.65;u.warmth.value=settings.aquariumWarmth??.18;u.thickness.value=(.3+(settings.aquariumDepth??.75))*(opal?.6:1);u.lightPower.value=.25+(settings.aquariumLight??.8)*.95;
      u.linearOutput.value=1;
      pass(final,lensBuffer);
      // Fine illuminated matter is nearer the focus plane than the fish.
      // Its depth test samples the fish pass, so it still vanishes behind bodies.
      renderer.autoClear=false;renderer.setRenderTarget(lensBuffer);renderer.render(water.scene,camera);renderer.autoClear=true;
      if(solid)solidGlass.render(settings,time);
      const exposed=solid?solidGlass.texture:lensBuffer.texture;
      if(opal){diffuse.uniforms.map.value=exposed;diffuse.uniforms.time.value=time;diffuse.uniforms.softness.value=settings.aquariumSoftness??.7;diffuse.uniforms.film.value=settings.aquariumFilm??0;pass(diffuse,diffusionBuffer);}
      finish.uniforms.map.value=opal?diffusionBuffer.texture:exposed;
      finish.uniforms.softness.value=settings.aquariumSoftness??.7;finish.uniforms.opal.value=opal?1:0;finish.uniforms.film.value=settings.aquariumFilm??0;finish.uniforms.time.value=time;pass(finish,null);
    }
  };
}
