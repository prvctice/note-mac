import * as T from '../shared-pool/vendor/three.module.js';

// Constellation's optical vocabulary, applied to an exposed city negative:
// HDR dyed beads, displaced impressions, two scales of halation and a finite
// persistence buffer. Keeping the emission HDR prevents early white clipping.
const vertex=`varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}`;
const pointVertex=`attribute vec3 dye,hotColor;attribute float radius,opacity;varying vec3 vDye,vHot;varying float vAlpha,vFocus;varying vec2 vField;
void main(){gl_Position=vec4(position.xy,0.,1.);gl_PointSize=radius;vDye=dye;vHot=hotColor;vAlpha=opacity;
 vField=position.xy;vFocus=clamp(radius*.013+length(position.xy)*.13,0.,.85);}`;
const pointFragment=`precision highp float;varying vec3 vDye,vHot;varying float vAlpha,vFocus;varying vec2 vField;
void main(){
 vec2 p=gl_PointCoord*2.-1.;
 // A lens footprint has a concentrated filament and long scattering tails.
 // Field curvature and coma soften nearby/off-axis lamps differently.
 vec2 axis=normalize(vField+vec2(.001,.002));
 p-=axis*(.075+.12*vFocus)*dot(p,p);
 p*=vec2(1.,1.08);
 float d2=dot(p,p),edge=1.-smoothstep(.76,1.,length(gl_PointCoord*2.-1.));
 float body=exp(-d2/(.10+.12*vFocus));
 float filament=exp(-d2/(.006+.018*vFocus));
 float scatter=exp(-d2/.43);
 vec2 ghost=p+axis*.23+vec2(.035,-.06);
 float impression=exp(-dot(ghost,ghost)/(.055+.12*vFocus));
 vec3 hot=mix(vHot*1.65,vec3(1.75,1.87,1.80),.72);
 vec3 radiance=vDye*(body*1.35+scatter*.22+impression*.16)+hot*filament*.95;
 gl_FragColor=vec4(radiance*vAlpha*1.55*edge,edge*vAlpha);
}`;
const blurFragment=`varying vec2 vUv;uniform sampler2D uMap;uniform vec2 uStep;uniform float uThreshold;
vec3 sampleAt(vec2 p){return max(texture2D(uMap,p).rgb-uThreshold,0.);}
void main(){vec3 c=sampleAt(vUv)*.227027;
c+=(sampleAt(vUv+uStep)+sampleAt(vUv-uStep))*.1945946;
c+=(sampleAt(vUv+uStep*2.)+sampleAt(vUv-uStep*2.))*.1216216;
c+=(sampleAt(vUv+uStep*3.)+sampleAt(vUv-uStep*3.))*.054054;
c+=(sampleAt(vUv+uStep*4.)+sampleAt(vUv-uStep*4.))*.016216;gl_FragColor=vec4(c,1.);}`;
const persistFragment=`varying vec2 vUv;uniform sampler2D uScene,uHistory;uniform float uDecay;
void main(){gl_FragColor=vec4(mix(texture2D(uScene,vUv).rgb,texture2D(uHistory,vUv).rgb,uDecay),1.);}`;
const printFragment=`precision highp float;varying vec2 vUv;uniform sampler2D uScene,uTight,uWide,uVeil,uBase;
uniform vec2 uSize;uniform float uTime,uFilm,uBuild,uEnergy;
float hash(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(hash(i),hash(i+vec2(1.,0.)),f.x),mix(hash(i+vec2(0.,1.)),hash(i+1.),f.x),f.y);}
void main(){
 float tick=floor(uTime*24.);vec2 px=1./uSize;
 vec2 uv=vUv+vec2(sin(tick*1.71),cos(tick*2.33))*px*(.18+uFilm*.35);
 vec2 shift=vec2(.65,0.)*px;
 vec3 c=vec3(texture2D(uScene,uv+shift).r,texture2D(uScene,uv).g,texture2D(uScene,uv-shift).b);
 vec3 tight=texture2D(uTight,uv).rgb;
 vec3 wide=texture2D(uWide,uv+px*2.4).rgb;
 // Light exposes the emulsion before the print curve, so texture lives
 // inside the luminous body as well as in the dark background.
 float exposureTexture=.86+.28*noise(uv*uSize*.32+tick*vec2(7.,13.));
 c*=exposureTexture;
 float merge=smoothstep(.65,2.4,max(tight.r,max(tight.g,tight.b)))*.42;
 c=mix(c,tight,merge);
 vec3 veil=texture2D(uVeil,uv).rgb;
 float air=.70+.30*noise(uv*vec2(7.,5.)+vec2(uTime*.018,0.));
 c+=tight*(.43+uFilm*.25)+wide*vec3(.94,1.02,1.)*(.38+uFilm*.44+uBuild*.20)+veil*air*(.24+uBuild*.12)+wide*merge*.40;
 // Compress brightness as one value, preserving dye ratios. Independent
 // channel compression made every dense exposure converge to pastel white.
 float peak=max(c.r,max(c.g,c.b));
 // Only exceptional accumulated exposure loses dye saturation. This leaves
 // colored shoulders around small pale cores rather than whitening the frame.
 float burn=smoothstep(3.4,9.,peak)*.34;
 c=mix(c,vec3(peak)*vec3(.94,1.,.96),burn);
 c*=((pow(1.-exp(-peak*1.60),.94))/max(peak,.0001));
 float luma=dot(c,vec3(.28,.60,.12));c=mix(vec3(luma),c,1.22);
 vec3 base=texture2D(uBase,uv).rgb;
 c=base+c*(1.-base);
 float grain=hash(floor(uv*uSize*1.05)+tick*vec2(17.,31.))-.5;
 float fine=hash(floor(uv*uSize*1.7)+tick*vec2(23.,7.))-.5;
 float clump=noise(uv*uSize*.23+tick*vec2(9.,23.))-.5;
 c+=(grain*.032+fine*.013+clump*.018)*(.30+uFilm)*(.48+sqrt(max(luma,0.)));
 // Dye density is uneven in the dark emulsion too, rather than a clean fill.
 float density=noise(uv*vec2(8.,13.)+tick*.003)*.7+noise(uv*vec2(21.,29.)-tick*.002)*.3-.5;
 c+=density*vec3(.021,.026,.019);
 float speck=hash(floor(uv*vec2(150.,105.))+floor(tick/9.));
 float dust=step(.9985,speck)*(1.-smoothstep(.05,.42,length(fract(uv*vec2(150.,105.))-.5)));
 c+=dust*.13*uFilm;
 c*=1.+(.008*sin(uTime*7.3)+.004*sin(uTime*3.1))*uFilm;
 c*=1.-smoothstep(.28,.78,length((uv-.5)*vec2(.86,1.)))*.15;
 gl_FragColor=vec4(clamp(c,0.,1.),1.);
}`;

/** One film dye: its emission colour and the colour of its hot core (HDR). */
export interface FilmDye{color:number[];hot:number[]}

export function createFilmOptics(renderer:T.WebGLRenderer,baseTexture:T.Texture,colors:FilmDye[]){
 const capacity=220000,positions=new Float32Array(capacity*3),dyes=new Float32Array(capacity*3),hots=new Float32Array(capacity*3),radii=new Float32Array(capacity),alphas=new Float32Array(capacity);
 const palette=colors;
 const geometry=new T.BufferGeometry();
 for(const [name,array,size] of [['position',positions,3],['dye',dyes,3],['hotColor',hots,3],['radius',radii,1],['opacity',alphas,1]] as Array<[string,Float32Array,number]>)geometry.setAttribute(name,new T.BufferAttribute(array,size).setUsage(T.DynamicDrawUsage));
 const pointsMaterial=new T.ShaderMaterial({vertexShader:pointVertex,fragmentShader:pointFragment,transparent:true,depthTest:false,depthWrite:false,blending:T.CustomBlending,blendSrc:T.OneFactor,blendDst:T.OneFactor,blendEquation:T.AddEquation});
 const particles=new T.Points(geometry,pointsMaterial);particles.frustumCulled=false;
 const scene=new T.Scene();scene.add(particles);const camera=new T.Camera();
 const target=()=>new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:false,stencilBuffer:false});
 const printed=new T.WebGLRenderTarget(1,1,{depthBuffer:false,stencilBuffer:false});
 const copy=new T.ShaderMaterial({vertexShader:vertex,fragmentShader:`varying vec2 vUv;uniform sampler2D uMap;void main(){gl_FragColor=texture2D(uMap,vUv);}`,uniforms:{uMap:{value:printed.texture}},depthTest:false,depthWrite:false});
 const main=target(),history=[target(),target()],a=target(),b=target(),c=target(),d=target(),e=target(),f=target();
 const blur=new T.ShaderMaterial({vertexShader:vertex,fragmentShader:blurFragment,uniforms:{uMap:{value:null as T.Texture|null},uStep:{value:new T.Vector2()},uThreshold:{value:0}},depthTest:false,depthWrite:false});
 const persistence=new T.ShaderMaterial({vertexShader:vertex,fragmentShader:persistFragment,uniforms:{uScene:{value:main.texture},uHistory:{value:null as T.Texture|null},uDecay:{value:0}},depthTest:false,depthWrite:false});
 const uniforms={uScene:{value:null as T.Texture|null},uTight:{value:b.texture},uWide:{value:d.texture},uVeil:{value:f.texture},uBase:{value:baseTexture},uSize:{value:new T.Vector2()},uTime:{value:0},uFilm:{value:.58},uEnergy:{value:0},uBuild:{value:0}};
 const print=new T.ShaderMaterial({vertexShader:vertex,fragmentShader:printFragment,uniforms,depthTest:false,depthWrite:false});
 const post=new T.Scene(),quad=new T.Mesh<T.PlaneGeometry,T.Material>(new T.PlaneGeometry(2,2),print);post.add(quad);
 let count=0,historyIndex=0,initialized=false,printDirty=true;
 function pass(mat:T.Material,rt:T.WebGLRenderTarget|null){quad.material=mat;renderer.setRenderTarget(rt);renderer.render(post,camera);}
 function blurPass(map:T.Texture,rt:T.WebGLRenderTarget,x:number,y:number,threshold=0){blur.uniforms.uMap.value=map;blur.uniforms.uStep.value.set(x,y);blur.uniforms.uThreshold.value=threshold;pass(blur,rt);}
 return {
  resize(w:number,h:number,texture:T.Texture){printed.setSize(w,h);printDirty=true;for(const rt of [main,...history])rt.setSize(w,h);for(const rt of [a,b])rt.setSize(Math.max(1,Math.round(w/2.2)),Math.max(1,Math.round(h/2.2)));for(const rt of [c,d])rt.setSize(Math.max(1,Math.round(w/7)),Math.max(1,Math.round(h/7)));for(const rt of [e,f])rt.setSize(Math.max(1,Math.round(w/28)),Math.max(1,Math.round(h/28)));uniforms.uSize.value.set(w,h);uniforms.uBase.value=texture;initialized=false;},
  begin(){count=0;},
  bead(x:number,y:number,r:number,color:number,alpha:number){if(count===capacity)return;const i=count++,j=i*3,p=palette[(color%palette.length+palette.length)%palette.length];positions[j]=x*2-1;positions[j+1]=1-y*2;positions[j+2]=0;dyes[j]=p.color[0];dyes[j+1]=p.color[1];dyes[j+2]=p.color[2];hots[j]=p.hot[0];hots[j+1]=p.hot[1];hots[j+2]=p.hot[2];radii[i]=Math.max(1,r*4.1);alphas[i]=alpha*.70;},
  expose(dt:number){printDirty=true;geometry.setDrawRange(0,count);for(const attribute of Object.values(geometry.attributes)){attribute.clearUpdateRanges();attribute.addUpdateRange(0,count*attribute.itemSize);attribute.needsUpdate=true;}
   renderer.setRenderTarget(main);renderer.setClearColor(0,1);renderer.clear();renderer.render(scene,camera);
   persistence.uniforms.uHistory.value=history[historyIndex].texture;persistence.uniforms.uDecay.value=initialized?Math.exp(-dt/.085):0;
   historyIndex=1-historyIndex;pass(persistence,history[historyIndex]);initialized=true;
   blurPass(history[historyIndex].texture,a,1/a.width,0,.18);blurPass(a.texture,b,0,1/b.height);
   blurPass(b.texture,c,1.8/c.width,0);blurPass(c.texture,d,0,1.8/d.height);blurPass(d.texture,e,1.5/e.width,0);blurPass(e.texture,f,0,1.5/f.height);uniforms.uScene.value=history[historyIndex].texture;
  },
  render(time:number,film:number,energy:number,build:number){if(printDirty){uniforms.uTime.value=time;uniforms.uFilm.value=film;uniforms.uEnergy.value=energy;uniforms.uBuild.value=build;pass(print,printed);printDirty=false;}pass(copy,null);},
  reset(){initialized=false;printDirty=true;},
  dispose(){printed.dispose();copy.dispose();for(const rt of [main,...history,a,b,c,d,e,f])rt.dispose();geometry.dispose();pointsMaterial.dispose();blur.dispose();persistence.dispose();print.dispose();quad.geometry.dispose();}
 };
}
