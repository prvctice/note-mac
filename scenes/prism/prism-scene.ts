/* Glass and metal forms brought to life by musical light. Render the object once, then refract its image. */
/** What Prism reads from the instrument's settings (main.js's live object, through a getter). */
export interface PrismSettings {prismLighting: string; prismMaterial: string; prismObject: string; prismGlass?: number}
/** The held notes Prism reads (the app's note map: midi -> note). */
export type PrismNotes = ReadonlyMap<number, {vel?: number}>;
// What Prism reads of the instrument: the live expression and the render scale of the scene on screen.
import {currentExpression} from '../../src/input/note-expression.js';
import {NoteSceneQuality} from '../../src/core/scene-quality.js';
interface RenderTarget {texture: WebGLTexture; fbo: WebGLFramebuffer; width: number; height: number}
interface Particle {x: number; y: number; hx: number; hy: number; vx: number; vy: number; z: number; hz: number; vz: number; radius: number; pickRadius: number; scale: number; ax: number; ay: number; wx: number; wy: number}
  const vertex=`attribute vec2 p; varying vec2 uv; void main(){uv=p*.5+.5;gl_Position=vec4(p,0.,1.);}`;
  const daylightSky=`
  uniform float dayMix,nightMix;
  vec3 sunlitSky(vec3 direction){
    float elevation=direction.y;
    vec3 sky=mix(vec3(.86,.89,.86),vec3(.12,.40,.88),smoothstep(-.30,.70,elevation));
    sky=mix(sky,vec3(.88,.75,.56),1.-smoothstep(-.85,-.25,elevation));
    float sun=pow(max(dot(direction,normalize(vec3(-.65,.48,-.8))),0.),18.);
    return sky+vec3(.45,.33,.16)*sun;
  }
  vec3 moonlitSky(vec3 direction){
    vec3 sky=mix(vec3(.032,.048,.080),vec3(.008,.015,.033),smoothstep(-.35,.65,direction.y));
    float moon=max(dot(direction,normalize(vec3(-.55,.65,-.65))),0.);
    return (sky+vec3(.075,.10,.16)*pow(moon,18.)+vec3(.75,.84,1.)*pow(moon,480.))*.45;
  }`;
  const scene=`precision highp float;
  varying vec2 uv; uniform vec2 resolution; uniform float time, energy, objectKind, materialKind; uniform vec4 bodies[10]; uniform vec2 spins[10];
  mat2 rot(float a){return mat2(cos(a),-sin(a),sin(a),cos(a));}
  float form(vec3 p,float kind,vec2 phase){
    // Conservative bounds skip detailed contour work away from each object.
    float bound=length(p)-1.15;if(bound>.12)return bound*.6;
    p.xz=rot(phase.x)*p.xz;
    p.xy=rot(phase.y)*p.xy;
    if(kind>3.5){
      // assets/note-logo.svg: 64px viewBox, 4px strokes, -30 degree rectangle.
      // Work in SVG coordinates so the overlapping outlines keep their proportions.
      vec2 svg=vec2(p.x,-p.y)*32.+32.;
      vec2 r=svg-vec2(36.0461,38.5865);
      r=vec2(.8660254*r.x-.5*r.y,.5*r.x+.8660254*r.y);
      vec2 box=abs(r)-vec2(21.8376,12.447);
      float rectangle=abs(length(max(box,0.))+min(max(box.x,box.y),0.))-2.;
      vec2 c=svg-vec2(29.7266,27.3745);
      c=vec2(.8660254*c.x-.5*c.y,.5*c.x+.8660254*c.y);
      // The source cubic contour is a slightly elliptical circle.
      float ring=abs(length(c/vec2(16.1934,15.9258))-1.)*15.9258-2.;
      float outline=min(rectangle,ring)/32.;
      // Inset before rounding to retain the SVG silhouette and open counters.
      vec2 slab=vec2(outline+.022,abs(p.z)-.105);
      return length(max(slab,0.))+min(max(slab.x,slab.y),0.)-.022;
    }
    if(kind>2.5)return length(p)-.85;
    if(kind>1.5)return length(vec2(length(p.xy)-.57,p.z))-.23;
    if(kind>.5){
      vec2 h=vec2(abs(p.x),p.y+.62)/1.4;
      float heart;
      if(h.x+h.y>1.)heart=length(h-vec2(.25,.75))-.353553;
      else{vec2 a=h-vec2(0.,1.),b=h-.5*max(h.x+h.y,0.);heart=sqrt(min(dot(a,a),dot(b,b)))*sign(h.x-h.y);}
      return (length(vec2(max(heart*1.4+.32,0.),p.z*1.1))-.38)*.60;
    }
    float a=atan(p.y,p.x),radius=.68+.115*cos(5.*a);
    vec2 q=vec2(length(p.xy)-radius,p.z);
    return (length(vec2(max(q.x,0.),q.y)*vec2(1.,1.4))-.17)*.65;
  }

  uniform vec3 palette[8];
  ${daylightSky}
  vec3 environment(vec3 r){
    vec3 c=palette[0]+palette[0]*3.5*pow(max(r.y,0.),2.);
    c+=palette[1]*exp(-pow((r.x+.28)/.16,2.))*smoothstep(-.65,.2,r.y)*1.8;
    c+=palette[2]*exp(-pow((r.x-.65)/.22,2.))*.65;
    c+=palette[3]*pow(max(dot(r,normalize(vec3(-.8,.7,1.))),0.),36.)*(1.2+energy*1.8);
    c+=palette[2]*pow(max(dot(r,normalize(vec3(.7,-.3,.8))),0.),48.)*(.20+energy*.48);
    vec3 natural=sunlitSky(r)*.82;
    natural+=vec3(1.8,1.65,1.32)*pow(max(dot(r,normalize(vec3(-.65,.48,-.8))),0.),160.);
    return mix(c,natural,dayMix);
  }

  vec3 transmittedScene(vec3 ro,vec3 rd,int skip){
    float nearest=100.;vec3 hit=vec3(0.);vec2 phase=vec2(0.);
    for(int body=0;body<10;body++){
      if(body==skip)continue;
      vec4 sphere=bodies[body];vec3 origin=(ro-sphere.xyz)/sphere.w;
      float along=dot(origin,rd),disc=along*along-dot(origin,origin)+1.69;
      if(disc<0.)continue;
      float t=max(0.,-along-sqrt(disc)),end=-along+sqrt(disc),d=1.;
      if(end<0.||t*sphere.w>nearest)continue;
      for(int step=0;step<48;step++){
        d=form(origin+rd*t,objectKind,spins[body]);if(d<.0005||t>end)break;t+=d;
      }
      if(d<.0005&&t<=end&&t*sphere.w<nearest){nearest=t*sphere.w;hit=origin+rd*t;phase=spins[body];}
    }
    if(nearest>=100.)return mix(mix(mix(palette[4],palette[5],.7),moonlitSky(rd),nightMix),sunlitSky(rd),dayMix);
    vec2 e=vec2(.003,0.);
    vec3 n=normalize(vec3(form(hit+e.xyy,objectKind,phase)-form(hit-e.xyy,objectKind,phase),
      form(hit+e.yxy,objectKind,phase)-form(hit-e.yxy,objectKind,phase),
      form(hit+e.yyx,objectKind,phase)-form(hit-e.yyx,objectKind,phase)));
    // One secondary surface keeps glass inexpensive and avoids recursive reflections.
    return mix(mix(mix(palette[4],palette[5],.7),moonlitSky(refract(rd,n,.69)),nightMix),sunlitSky(refract(rd,n,.69)),dayMix)*.7+environment(reflect(rd,n))*.25;
  }

  void main(){
    vec2 q=(uv-.5)*vec2(resolution.x/resolution.y,1.);q.y-=.045;
    vec3 ro=vec3(sin(time*.09)*.32,cos(time*.07)*.16,4.),rd=normalize(vec3(q*5.7,-4.));
    int hitBody=0;float hitScale=1.;
    float nearest=100.;vec3 localHit=vec3(0.);vec2 hitPhase=vec2(0.);float depth=0.;
    // Reject rays outside each bounding sphere before evaluating its smooth surface.
    // Every body uses the selected form, including all distant bodies.
    for(int body=0;body<10;body++){
      vec4 sphere=bodies[body];
      vec3 origin=(ro-sphere.xyz)/sphere.w;
      float along=dot(origin,rd),disc=along*along-dot(origin,origin)+1.69;
      if(disc<0.)continue;
      float entry=max(0.,-along-sqrt(disc)),end=-along+sqrt(disc);
      if(end<0.||entry*sphere.w>nearest)continue;
      float t=entry,d=1.;vec2 phase=spins[body];
      for(int step=0;step<96;step++){
        d=form(origin+rd*t,objectKind,phase);
        if(d<.0002||t>end)break;
        t+=d;
      }
      if(d<.0002&&t<=end&&t*sphere.w<nearest){
        for(int refine=0;refine<5;refine++)t+=form(origin+rd*t,objectKind,phase);
        hitBody=body;hitScale=sphere.w;nearest=t*sphere.w;localHit=origin+rd*t;hitPhase=phase;depth=sphere.z;
      }
    }
    vec3 c=vec3(0.);float coverage=0.;
    if(nearest<100.){
      coverage=1.;
      vec3 p=localHit;vec2 e=vec2(.002,0.);
      vec3 n=normalize(vec3(
        form(p+e.xyy,objectKind,hitPhase)-form(p-e.xyy,objectKind,hitPhase),
        form(p+e.yxy,objectKind,hitPhase)-form(p-e.yxy,objectKind,hitPhase),
        form(p+e.yyx,objectKind,hitPhase)-form(p-e.yyx,objectKind,hitPhase)));
      vec3 reflected=environment(reflect(rd,n));
      float edge=pow(1.-max(dot(n,-rd),0.),4.);
      c=reflected*(.78+.4*edge);
      c+=vec3(.16,.19,.24)*edge;
      if(materialKind>.5&&materialKind<1.5){
        c*=mix(vec3(1.,.64,.22),vec3(1.,.93,.76),edge*.7);
      }else if(materialKind>1.5){
        vec3 bent=refract(rd,n,1./1.46);
        float fresnel=.035+.965*pow(1.-max(dot(n,-rd),0.),5.);
        vec3 through=transmittedScene(ro+rd*nearest+bent*hitScale*.65,bent,hitBody);
        float thickness=hitScale*(.22+.48*(1.-max(dot(n,-rd),0.)));
        vec3 absorption=exp(-vec3(.12,.045,.023)*thickness);
        // A faint internal reflection gives the glass a readable thickness
        // against Night without raising the sky or turning it opaque.
        vec3 internal=environment(reflect(bent,-n));
        c=through*absorption*(1.-fresnel)+reflected*fresnel;
        c+=internal*absorption*(.055+.045*edge)*(1.-fresnel);
        float grazing=pow(1.-max(dot(n,-rd),0.),1.4);
        c+=palette[2]*absorption*(.025+.11*grazing)*(.35+.65*max(n.y,0.));
        c+=palette[1]*pow(max(dot(n,normalize(vec3(-.6,.8,1.))),0.),100.)*.4;
      }
      // The closest form owns the brightest reflection; distant objects recede.
      c*=mix(.42,1.,smoothstep(-20.,0.,depth));
    }


    gl_FragColor=vec4(sqrt(max(c,0.)/4.),coverage);
  }`;
  const optics=`precision highp float;
  varying vec2 uv;uniform sampler2D source;uniform vec2 resolution;uniform float time,energy,dayMix;
  uniform vec4 voices[12];
  vec3 sampleImage(vec2 p){if(min(p.x,p.y)<0.||max(p.x,p.y)>1.)return vec3(0.);vec4 texel=texture2D(source,p);return texel.rgb*texel.rgb*4./max(texel.a,.0001);}
  vec3 prism(vec2 p,vec2 axis,float amount){return vec3(sampleImage(p+axis*amount).r,sampleImage(p).g,sampleImage(p-axis*amount).b);}
  float hash(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}
  void main(){
    vec2 aspect=vec2(resolution.x/resolution.y,1.);vec2 q=(uv-.5)*aspect;
    vec3 c=vec3(0.);
    // Resolve both radiance and coverage from the supersampled object target.
    float coverage=0.;
    for(int tap=0;tap<4;tap++){
      vec2 offset=vec2(mod(float(tap),2.)-.5,floor(float(tap)/2.)-.5)*.7/resolution;
      vec2 p=uv+offset;
      c+=prism(p,vec2(.8,.3),energy*.0021)*.25;
      coverage+=texture2D(source,p).a*.25;
    }
    vec3 displaced=vec3(0.);
    // Each pitch class owns an optical axis; octaves share that axis.
    for(int i=0;i<12;i++){
      vec4 v=voices[i];if(v.z<.001)continue;
      float spread=v.z;vec2 axis=vec2(cos(v.x),sin(v.x));
      for(int j=0;j<3;j++){
        float k=float(j)+1.;float side=mod(float(j),2.)<.5?1.:-1.;
        vec2 shift=axis*side*spread*(.13+k*.12);
        shift+=vec2(-axis.y,axis.x)*sin(spread*2.8+k*.5)*spread*.12;
        vec2 p=(q-shift)/(1.+k*.10*spread);
        p+=p*dot(p,p)*spread*.10;
        vec3 ghost=prism(p/aspect+.5,axis/aspect,.0048*spread*(1.+k));
        // Warm only the displaced light; leave the original metal and sky intact.
        ghost*=mix(vec3(1.),vec3(.88,.59,.36),dayMix);
        ghost*=smoothstep(.12,.6,max(ghost.r,max(ghost.g,ghost.b)));
        displaced+=ghost*spread*(.37/(1.+k*.5))*v.w;
      }
    }
    float displacedLuma=dot(displaced,vec3(.2126,.7152,.0722));
    c+=displaced/(1.+displacedLuma*.65)*(1.-coverage*.82);
    gl_FragColor=vec4(sqrt(max(c,0.)/4.),coverage);
  }`;
  // Fine image-derived filaments: bright pixels stretch vertically, retaining their color.
  const filaments=`precision highp float;
    varying vec2 uv;uniform sampler2D source;uniform vec2 resolution;uniform float energy,time;
    float hash(float p){return fract(sin(p*127.1)*43758.5453);}
    vec3 radiance(vec2 p){
      if(min(p.x,p.y)<0.||max(p.x,p.y)>1.)return vec3(0.);
      vec3 c=texture2D(source,p).rgb;return c*c*4.;
    }
    void main(){
      vec3 original=radiance(uv),c=original;
      if(energy>.002){
        float column=floor(uv.x*resolution.x/1.6);
        float seed=hash(column),thread=.25+.75*pow(seed,1.5);
        float reach=energy*(.015+.12*hash(column+19.));
        float x=(column+.5)*1.6/resolution.x;
        float drift=sin(time*.7+seed*6.28)*.002*energy;
        float row=floor(uv.y*resolution.y/2.);
        vec2 fractured=vec2(x,(row+.5)*2./resolution.y+drift+energy*(seed-.5)*.017);
        c=mix(original,radiance(fractured),energy*.18);
        vec3 strands=vec3(0.);
        for(int i=0;i<18;i++){
          float t=(float(i)+.5)/18.;
          float offset=reach*t;
          vec3 light=radiance(vec2(x,uv.y-offset));
          vec3 lower=radiance(vec2(x,uv.y+offset*.3));
          light*=smoothstep(.12,.65,max(light.r,max(light.g,light.b)));
          lower*=smoothstep(.18,.8,max(lower.r,max(lower.g,lower.b)));
          strands=max(strands,(light+lower*.22)*pow(1.-t,1.3));
        }
        // Uneven two-pixel breaks read as luminous digital fibers, not large tiles.
        float fleck=.76+.24*hash(column+floor(uv.y*resolution.y/3.)*31.);
        c+=strands*energy*thread*fleck*.36*(1.-texture2D(source,uv).a*.7);
        c=mix(original,c,.8);
      }
      gl_FragColor=vec4(sqrt(max(c,0.)/4.),texture2D(source,uv).a);
    }`;
  // Two small separable blur passes produce continuous halation around all ghosts.
  const blur=`precision highp float;
  varying vec2 uv;uniform sampler2D source;uniform vec2 direction;
  vec3 tap(vec2 p){
    if(min(p.x,p.y)<0.||max(p.x,p.y)>1.)return vec3(0.);
    vec3 encoded=texture2D(source,p).rgb;vec3 c=encoded*encoded;
    if(direction.x>0.)c*=smoothstep(.07,.28,max(c.r,max(c.g,c.b)));
    return c;
  }
  void main(){
    vec3 c=vec3(0.);float total=0.;
    for(int i=-12;i<=12;i++){
      float x=float(i),weight=exp(-x*x/32.);
      c+=tap(uv+direction*x)*weight;total+=weight;
    }
    c/=total;
    gl_FragColor=vec4(sqrt(max(c,0.)),1.);
  }`;
  const finish=`precision highp float;
  uniform vec3 palette[8];
  ${daylightSky}
  varying vec2 uv;uniform sampler2D source,bloom;uniform vec2 resolution;uniform float time,energy,glass;
  float hash(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}
  vec3 celestial(vec2 q){
    vec3 light=vec3(0.);
    // Three sparse, jittered depth layers; continuous motion avoids popping stars.
    for(int layer=0;layer<3;layer++){
      float z=float(layer),density=12.+z*7.;
      vec2 drift=vec2(time*.0007,sin(time*.045)*.004)/(1.+z);
      vec2 grid=(q+drift)*density;
      vec2 cell=floor(grid);
      float seed=hash(cell+z*53.);
      float threshold=.87+z*.045;
      if(seed<threshold)continue;
      vec2 center=.2+.6*vec2(hash(cell+17.+z),hash(cell+43.+z));
      vec2 delta=(fract(grid)-center)/density;
      float radius=(.65+hash(cell+81.)*.55)/(resolution.y*(1.+z*.16));
      float point=exp(-dot(delta,delta)/(radius*radius));
      float breathe=.86+.14*sin(time*.5+seed*80.);
      float glint=0.;
      if(layer==0&&seed>.978){
        vec2 axis=vec2(.93,.37);
        float along=dot(delta,axis),across=dot(delta,vec2(-axis.y,axis.x));
        glint=exp(-across*across/(radius*radius*.5))*exp(-abs(along)/.009)*.15;
      }
      vec3 tint=mix(vec3(.75,.82,.90),palette[1],.35);
      light+=tint*(point+glint)*(.12+seed*.15)*breathe/(1.+z*.4);
    }
    return light;
  }
  vec2 lensUV(vec2 p){
    vec2 aspect=vec2(resolution.x/resolution.y,1.);
    vec2 q=(p-.5)*aspect;
    // A broad fixed convex surface, with only a restrained change in optical power.
    float power=glass*(.055+energy*.018);
    float r2=dot(q,q);
    q*=1.+power*r2;
    q+=power*vec2(.025,-.018)*r2;
    return q/aspect+.5;
  }
  vec3 boundedSample(vec2 p){
    if(min(p.x,p.y)<0.||max(p.x,p.y)>1.)return vec3(0.);
    return texture2D(source,p).rgb;
  }
  vec3 glassSample(vec2 p){
    vec2 w=lensUV(p),radial=(w-.5)*glass*.0025*energy;
    vec3 c=vec3(boundedSample(w+radial).r,boundedSample(w).g,boundedSample(w-radial).b);
    return c*c*4.;
  }
  vec3 radiance(vec2 p){return glassSample(p);}
  void main(){
    vec2 aspect=vec2(resolution.x/resolution.y,1.),q=(uv-.5)*aspect;
    vec3 c=radiance(uv);
    vec2 pixel=1./resolution;
    vec3 left=radiance(uv-vec2(pixel.x,0.)),right=radiance(uv+vec2(pixel.x,0.));
    vec3 down=radiance(uv-vec2(0.,pixel.y)),up=radiance(uv+vec2(0.,pixel.y));
    vec3 average=(left+right+down+up)*.25;
    float edge=length(left-right)+length(up-down);
    float edgeBlend=.45*smoothstep(.10,.65,edge);
    c=mix(c,average,edgeBlend);
    vec3 glow=texture2D(bloom,lensUV(uv)).rgb;glow=glow*glow*4.;
    vec3 streak=vec3(0.);
    for(int i=0;i<12;i++){
      float x=(float(i)-5.5)/5.5;
      vec2 p=uv+vec2(x*.13,0.)/aspect;
      if(min(p.x,p.y)>0.&&max(p.x,p.y)<1.){vec3 b=texture2D(bloom,lensUV(p)).rgb;streak+=b*b*4.*pow(1.-abs(x),2.)*.05;}
    }
    // Keep the idle reflection unchanged. Performed halation is soft amber in daylight.
    vec3 playedGlow=mix(vec3(1.),vec3(.52,.35,.22),dayMix);
    vec3 streakTint=mix(vec3(.55,.72,1.1),vec3(.72,.44,.25),dayMix);
    c+=glow*.20+glow*energy*.36*playedGlow+streak*streakTint*energy*.6;
    float bodyMask=texture2D(source,clamp(lensUV(uv),0.,1.)).a;
    float neighborMask=(texture2D(source,clamp(lensUV(uv-vec2(pixel.x,0.)),0.,1.)).a
      +texture2D(source,clamp(lensUV(uv+vec2(pixel.x,0.)),0.,1.)).a
      +texture2D(source,clamp(lensUV(uv-vec2(0.,pixel.y)),0.,1.)).a
      +texture2D(source,clamp(lensUV(uv+vec2(0.,pixel.y)),0.,1.)).a)*.25;
    bodyMask=mix(bodyMask,neighborMask,edgeBlend);
    float falloff=exp(-dot(q*vec2(.7,1.),q*vec2(.7,1.))*1.5);
    vec3 charcoal=mix(palette[4],palette[5],falloff);
    vec3 skyDirection=normalize(vec3((q-vec2(0.,.045))*1.425,-1.));
    vec3 backdrop=mix(mix(charcoal,moonlitSky(skyDirection),nightMix),sunlitSky(skyDirection),dayMix);
    c+=backdrop*(1.-bodyMask*mix(.94,1.,dayMix));
    c+=celestial((lensUV(uv)-.5)*aspect)*(1.-bodyMask)*(.9+energy*.15)*(1.-dayMix);
    // Warmth grows around the performed light, with no permanent background source.
    vec2 aura=q-vec2(.0,.045);
    float warmth=exp(-dot(aura*vec2(1.1,.9),aura*vec2(1.1,.9))*4.2);
    float accent=exp(-dot(aura-vec2(.20,-.08),aura-vec2(.20,-.08))*6.);
    c+=energy*(palette[6]*warmth+palette[7]*accent);
    // Filmic shoulder keeps dense chords luminous while retaining metal detail.
    c*=1.15;
    c=clamp((c*(2.51*c+.03))/(c*(2.43*c+.59)+.14),0.,1.);
    c=pow(c,vec3(.88));
    float luminance=dot(c,vec3(.2126,.7152,.0722));
    float grain=hash(gl_FragCoord.xy+floor(time*24.)*vec2(17.,31.))-.5;
    c+=grain*.019*(.22+sqrt(luminance))*(1.-luminance*.65);
    gl_FragColor=vec4(c,1.);
  }`;
  function create(canvas: HTMLCanvasElement,getNotes: () => PrismNotes,getSettings: () => PrismSettings){
    const gl=canvas.getContext('webgl',{alpha:false,antialias:false,preserveDrawingBuffer:true})!; // ! for the closures below: the next line throws without a context
    if(!gl)throw new Error('Prism requires WebGL.');
    // Linear 8-bit targets produced visible steps in dark metal and ghost gradients.
    const halfFloat=gl.getExtension('OES_texture_half_float');
    const halfLinear=gl.getExtension('OES_texture_half_float_linear');
    gl.getExtension('EXT_color_buffer_half_float');
    let targetType=halfFloat&&halfLinear?halfFloat.HALF_FLOAT_OES:gl.UNSIGNED_BYTE;
    function program(fragment: string){
      function shader(type: number,code: string){const s=gl.createShader(type)!;gl.shaderSource(s,code);gl.compileShader(s);if(!gl.getShaderParameter(s,gl.COMPILE_STATUS))throw Error(gl.getShaderInfoLog(s)!);return s;}
      const p=gl.createProgram(),v=shader(gl.VERTEX_SHADER,vertex),f=shader(gl.FRAGMENT_SHADER,fragment);gl.attachShader(p,v);gl.attachShader(p,f);gl.linkProgram(p);gl.deleteShader(v);gl.deleteShader(f);if(!gl.getProgramParameter(p,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(p)!);
      return {p,materialKind:gl.getUniformLocation(p,'materialKind'),dayMix:gl.getUniformLocation(p,'dayMix'),nightMix:gl.getUniformLocation(p,'nightMix'),palette:gl.getUniformLocation(p,'palette[0]'),spins:gl.getUniformLocation(p,'spins[0]'),bodies:gl.getUniformLocation(p,'bodies[0]'),position:gl.getAttribLocation(p,'p'),resolution:gl.getUniformLocation(p,'resolution'),time:gl.getUniformLocation(p,'time'),energy:gl.getUniformLocation(p,'energy'),voices:gl.getUniformLocation(p,'voices[0]'),direction:gl.getUniformLocation(p,'direction'),objectKind:gl.getUniformLocation(p,'objectKind'),glass:gl.getUniformLocation(p,'glass')};
    }
    const fibers=program(filaments),object=program(scene),lens=program(optics),film=program(finish),halation=program(blur),buffer=gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER,buffer);gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,1,-1,-1,1,-1,1,1,-1,1,1]),gl.STATIC_DRAW);
    // Every program uses the same quad and owns its canvas. Vertex input
    // survives program switches, target changes and canvas resizes.
    for (const p of [fibers,object,lens,film,halation]) {
      gl.enableVertexAttribArray(p.position);
      gl.vertexAttribPointer(p.position,2,gl.FLOAT,false,0,0);
    }
    function renderTarget(): RenderTarget{
      const texture=gl.createTexture(),fbo=gl.createFramebuffer();
      if(!texture||!fbo)throw new Error('Prism could not create an image target.');
      gl.bindTexture(gl.TEXTURE_2D,texture);
      gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.LINEAR);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);
      gl.bindFramebuffer(gl.FRAMEBUFFER,fbo);gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,texture,0);
      return {texture,fbo,width:0,height:0};
    }
    const objectTarget=renderTarget(),blurX=renderTarget(),blurY=renderTarget();
    const opticsTarget=renderTarget(),filamentTarget=renderTarget();
    const targets=[objectTarget,opticsTarget,blurX,blurY,filamentTarget];
    // None of these passes samples the previous frame. Keep the last presented
    // canvas and the body simulation, but release all five offscreen images.
    function releaseTargets(){
      if(!objectTarget.width||gl.isContextLost())return;
      for(const target of targets){
        gl.bindTexture(gl.TEXTURE_2D,target.texture);
        gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,1,1,0,gl.RGBA,targetType,null);
        target.width=target.height=0;
      }
      gl.bindTexture(gl.TEXTURE_2D,null);
    }
    gl.useProgram(film.p);gl.uniform1i(gl.getUniformLocation(film.p,'bloom'),1);
    const voices=new Float32Array(48),levels=new Float32Array(12);let active=false,time=0,energy=0,held=0;
    // Ambient, key, fill, played highlight, outer/inner background, played glows.
    const lighting: Record<string, number[][]>={
      // Original Warm reflections and played amber light, with a separate dark night sky.
      warm:[[.038,.027,.022],[1.,.86,.67],[.55,.62,.72],[1.,.65,.36],[.003,.006,.013],[.012,.019,.033],[.065,.028,.009],[.016,.008,.004]],
      daylight:[[.065,.075,.085],[1.,.97,.87],[.55,.74,.95],[1.,.88,.65],[.050,.060,.072],[.105,.112,.115],[.045,.042,.030],[.018,.023,.030]],
      cool:[[.022,.030,.036],[.78,.92,1.],[.30,.72,.83],[.44,.82,1.],[.019,.023,.027],[.032,.044,.051],[.014,.043,.057],[.026,.013,.004]],
      noir:[[.030,.028,.020],[1.,.66,.28],[.16,.61,.57],[1.,.45,.14],[.016,.022,.023],[.047,.042,.026],[.080,.033,.006],[.006,.030,.025]]
    };
    let dayMix=getSettings().prismLighting==='daylight'?1:0,nightMix=getSettings().prismLighting==='warm'?1:0;
    const palette=new Float32Array((lighting[getSettings().prismLighting]||lighting.daylight).flat());
    const bodies=new Float32Array(40),spins=new Float32Array(20),particles: Particle[]=[];
    let drag: {body: Particle; x: number; y: number; last: number} | null=null,previousStrength=0;
    function populate(aspect: number){
      if(particles.length)return;
      // Comparable world-space radii at deliberately different camera distances.
      const anchors=[[.40,.59,4.8,1.35],[.78,.30,9.,1.4],[.19,.35,14.,1.3],[.82,.79,18.,1.6],[.41,.43,23.,1.5],[1.08,.08,7.,1.2],[.12,.77,10.,1.15],[.55,.17,16.,1.3],[.48,.94,16.,1.2],[.93,.52,22.,1.5]];
      for(let i=0;i<anchors.length;i++){
        const [x,y,distance,size]=anchors[i];
        const radius=size*.85/(distance*5.7/4);
        const prominence=i===0?1.18:i===1?1.32:i===6?1.25:1;
        particles.push({x,y,hx:x,hy:y,vx:Math.sin(i*2.4)*.008,vy:Math.cos(i*2.4)*.008,
          z:distance,hz:distance,vz:0,radius,pickRadius:radius*prominence,scale:size*prominence,
          ax:Math.sin(i*1.7)*.4,ay:Math.cos(i*1.7)*.16,wx:0,wy:0});
      }
    }
    // A note's kick, in full until the body would coast `limit` from home, then only what still fits: chord after
    // chord would otherwise carry every form out of the picture. ahead: where it would coast to, from home.
    const kick=(push: number,ahead: number,limit: number,drag: number)=>
      push>0?Math.min(push,Math.max(0,(limit-ahead)*drag)):Math.max(push,Math.min(0,(-limit-ahead)*drag));
    function updateBodies(dt: number,strength: number){
      const aspect=canvas.width/canvas.height;
      const impulse=Math.max(0,strength-previousStrength);previousStrength=strength;
      for(let i=0;i<particles.length;i++){
        const p=particles[i],phase=i*2.399963;
        // Soft gravity toward a moving equilibrium, with damping and note impulses.
        let fx=(p.hx-p.x)*.035+Math.cos(time*.12+phase)*.0025/aspect;
        let fy=(p.hy-p.y)*.035+Math.sin(time*.10+phase)*.0025;
        for(let j=0;j<particles.length;j++){
          if(i===j)continue;
          const other=particles[j],dx=(other.x-p.x)*aspect,dy=other.y-p.y;
          const distance=Math.max(.001,Math.hypot(dx,dy)),gap=p.radius+other.radius;
          const force=distance<gap?-(gap-distance)*.035:.00008/(.1+distance*distance);
          fx+=dx/distance*force/aspect;fy+=dy/distance*force;
        }
        p.vx+=fx*dt+kick(Math.cos(phase)*impulse*.006/aspect,p.x+p.vx/.28-p.hx,.2/aspect,.28);
        p.vy+=fy*dt+kick(Math.sin(phase)*impulse*.006,p.y+p.vy/.28-p.hy,.2,.28);
        p.vx*=Math.exp(-dt*.28);p.vy*=Math.exp(-dt*.28);
        p.x+=p.vx*dt;p.y+=p.vy*dt;
        p.vz+=((p.hz-p.z)*.06+Math.sin(time*.13+phase)*.03)*dt+kick(-impulse*.10,p.z+p.vz/.35-p.hz,p.hz*.3,.35);
        p.vz*=Math.exp(-dt*.35);p.z+=p.vz*dt;
        p.wx+=impulse*Math.sin(phase+1.)*.18;p.wy+=impulse*Math.cos(phase)*.12;
        p.wx*=Math.exp(-dt*.40);p.wy*=Math.exp(-dt*.40);
        p.ax+=(p.wx+.028*Math.sin(phase+1.))*dt;
        p.ay+=(p.wy+.014*Math.cos(phase))*dt;
        // Preserve physical size as each form travels toward and away from the viewer.
        bodies.set([(p.x-.5)*aspect*p.hz*5.7/4,((p.y-.5)-.045)*p.hz*5.7/4,4-p.z,p.scale],i*4);
        spins.set([p.ax,p.ay],i*2);
      }
    }
    function pointerPoint(x: number,y: number){
      const aspect=canvas.width/canvas.height,glass=getSettings().prismGlass??.45;
      let qx=(x-.5)*aspect,qy=y-.5;
      const power=glass*(.055+energy*.018),r2=qx*qx+qy*qy;
      qx=qx*(1+power*r2)+power*.025*r2;qy=qy*(1+power*r2)-power*.018*r2;
      return {x:qx/aspect+.5,y:qy+.5};
    }
    function beginSpin(x: number,y: number){
      if(!active)return false;
      const q=pointerPoint(x,y),aspect=canvas.width/canvas.height;
      let chosen: Particle | null=null,nearest=Infinity;
      for(const p of particles){
        const radius=p.pickRadius*p.hz/p.z;
        const px=.5+((p.x-.5)*aspect*p.hz*5.7/4-Math.sin(time*.09)*.32)/(p.z*5.7/4)/aspect;
        const py=.545+(((p.y-.545)*p.hz*5.7/4)-Math.cos(time*.07)*.16)/(p.z*5.7/4);
        if(Math.hypot((q.x-px)*aspect,q.y-py)<radius*1.08&&p.z<nearest){chosen=p;nearest=p.z;}
      }
      if(!chosen)return false;
      drag={body:chosen,x,y,last:performance.now()};return true;
    }
    function moveSpin(x: number,y: number){
      if(!drag)return;
      const now=performance.now(),dt=Math.max(.016,Math.min(.1,(now-drag.last)/1000));
      const dx=(x-drag.x)*canvas.width/canvas.height,dy=y-drag.y,p=drag.body;
      p.ax+=dx*7;p.ay-=dy*7;
      p.wx=Math.max(-4,Math.min(4,dx*3/dt));p.wy=Math.max(-4,Math.min(4,-dy*3/dt));
      p.vx+=dx*.08;p.vy+=dy*.08;
      drag.x=x;drag.y=y;drag.last=now;
    }
    function draw(p: ReturnType<typeof program>,target: WebGLFramebuffer | null,settings: PrismSettings){
      gl.bindFramebuffer(gl.FRAMEBUFFER,target);
      gl.useProgram(p.p);
      if(p.resolution)gl.uniform2f(p.resolution,canvas.width,canvas.height);
      if(p.time)gl.uniform1f(p.time,time);
      if(p.dayMix)gl.uniform1f(p.dayMix,dayMix);
      if(p.nightMix)gl.uniform1f(p.nightMix,nightMix);
      if(p.energy)gl.uniform1f(p.energy,energy);
      if(p.materialKind)gl.uniform1f(p.materialKind,Math.max(0,['metal','gold','glass'].indexOf(settings.prismMaterial)));
      if(p.objectKind)gl.uniform1f(p.objectKind,Math.max(0,['star','heart','halo','sphere','logo'].indexOf(settings.prismObject)));
      if(p.glass)gl.uniform1f(p.glass,settings.prismGlass ?? .45);
      if(p.palette)gl.uniform3fv(p.palette,palette);
      if(p.voices)gl.uniform4fv(p.voices,voices);
      if(p.bodies)gl.uniform4fv(p.bodies,bodies);
      if(p.spins)gl.uniform2fv(p.spins,spins);
      gl.drawArrays(gl.TRIANGLES,0,6);
    }
    return {canvas,beginSpin,moveSpin,endSpin(){drag=null;},setActive(value: boolean){active=value;canvas.style.display=value?'block':'none';if(!value){voices.fill(0);energy=0;drag=null;previousStrength=0;releaseTargets();}},
      frame(dt: number){if(!active)return;dt=Math.min(Math.max(dt,0),.05);time+=dt;
        const cw=canvas.clientWidth||innerWidth,ch=canvas.clientHeight||innerHeight; // its own box: the scene's opening
        const scale=Math.min(devicePixelRatio||1,1.25,1400/cw)*NoteSceneQuality.scale;const w=Math.round(cw*scale),h=Math.round(ch*scale);
        if(!objectTarget.width||canvas.width!==w||canvas.height!==h){
          if(canvas.width!==w||canvas.height!==h){canvas.width=w;canvas.height=h;}
          populate(w/h);for(const target of targets){const small=target===blurX||target===blurY;target.width=small?Math.max(1,Math.round(w/4)):target===objectTarget?Math.round(w*1.5):w;target.height=small?Math.max(1,Math.round(h/4)):target===objectTarget?Math.round(h*1.5):h;gl.bindTexture(gl.TEXTURE_2D,target.texture);gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,target.width,target.height,0,gl.RGBA,targetType,null);
          gl.bindFramebuffer(gl.FRAMEBUFFER,target.fbo);
          if(gl.checkFramebufferStatus(gl.FRAMEBUFFER)!==gl.FRAMEBUFFER_COMPLETE){targetType=gl.UNSIGNED_BYTE;gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,target.width,target.height,0,gl.RGBA,targetType,null);}
        }gl.viewport(0,0,w,h);}
        levels.fill(0);const notes=getNotes();held=notes.size;notes.forEach((n,m)=>{const pc=((Math.round(m)%12)+12)%12;levels[pc]=Math.max(levels[pc],n.vel||.5);});
        for(let i=0;i<12;i++){const target=levels[i]>.0?.12+Math.pow(levels[i],1.35)*.83:0;voices[i*4]=i*2.399963;voices[i*4+2]+=(target-voices[i*4+2])*(1-Math.exp(-dt*(target?12:2.2)));voices[i*4+3]=1/Math.max(1,held*.8);}
        let strength=0;for(const level of levels)strength+=level*level;
        const warmthTarget=currentExpression()?.energy ?? 1-Math.exp(-strength*1.4);
        energy+=(warmthTarget-energy)*(1-Math.exp(-dt*(warmthTarget>energy?12:1.8)));
        const settings=getSettings(),mood=lighting[settings.prismLighting]||lighting.daylight;
        const blend=1-Math.exp(-dt*7);
        dayMix+=((settings.prismLighting==='daylight'?1:0)-dayMix)*blend;
        nightMix+=((settings.prismLighting==='warm'?1:0)-nightMix)*blend;
        for(let i=0;i<24;i++)palette[i]+=(mood[Math.floor(i/3)][i%3]-palette[i])*blend;
        updateBodies(dt,strength);
        // Unbind the sampled texture while writing the object pass.
        gl.viewport(0,0,objectTarget.width,objectTarget.height);gl.bindTexture(gl.TEXTURE_2D,null);draw(object,objectTarget.fbo,settings);
        gl.bindTexture(gl.TEXTURE_2D,objectTarget.texture);gl.viewport(0,0,w,h);draw(lens,opticsTarget.fbo,settings);
        gl.bindTexture(gl.TEXTURE_2D,opticsTarget.texture);draw(fibers,filamentTarget.fbo,settings);
        gl.viewport(0,0,blurX.width,blurX.height);
        gl.useProgram(halation.p);gl.uniform2f(halation.direction,1/blurX.width,0);
        gl.bindTexture(gl.TEXTURE_2D,filamentTarget.texture);draw(halation,blurX.fbo,settings);
        gl.uniform2f(halation.direction,0,1/blurX.height);
        gl.bindTexture(gl.TEXTURE_2D,blurX.texture);draw(halation,blurY.fbo,settings);
        gl.viewport(0,0,w,h);
        gl.activeTexture(gl.TEXTURE1);gl.bindTexture(gl.TEXTURE_2D,blurY.texture);
        gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,filamentTarget.texture);draw(film,null,settings);
        gl.activeTexture(gl.TEXTURE1);gl.bindTexture(gl.TEXTURE_2D,null);gl.activeTexture(gl.TEXTURE0);
      },get stats(){return{count:particles.length,dragging:!!drag,motion:particles.map(p=>({x:p.x,y:p.y,z:p.z,spin:p.ax,speed:Math.hypot(p.vx,p.vy)})),held,energy,spread:Math.max(...Array.from({length:12},(_,i)=>voices[i*4+2])),width:canvas.width,height:canvas.height,highPrecision:targetType!==gl.UNSIGNED_BYTE};}
    };
  }
export const NotePrism = {create};
