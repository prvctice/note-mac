/* Optional Pool ducks for Galaxy's simple Pool view (?sharedPool=0): imported by scenes/galaxy/app-scene.ts only when
   that view shows a toy. Live Blender mesh lighting and continuous rotation;
   motion and buoyancy sample the live GPU fields. Pointer picking reads only on grab. */
import type {DoubleFBO, FBO, Program} from './gl.js';
import type {PoolDuckApi, PoolDucks} from './types.js';
export function createPoolDucks(api: PoolDuckApi): PoolDucks {
  'use strict';
  var koi = api.kind === 'koi';
  function petShader(source: string): string{return source.replace('precision highp float;', 'precision highp float;\nconst float KOI = '+(koi ? '1.0' : '0.0')+';');}
  var petCount = koi ? 2 : 1, tileSize = koi ? 640 : 768, surfaceTiles = koi ? 2 : 3;
  var drag: {x: number; y: number; offsetX: number; offsetY: number} | null = null, renderTime = 0, frameDt = 1/60, buoyancy: DoubleFBO | undefined, buoyancyProgram: Program;
  var gl = api.gl, state: DoubleFBO, surface: FBO, depth: WebGLRenderbuffer | null, meshVAO: WebGLVertexArrayObject | null, meshCount: number, meshProgram: Program, update: Program, draw: Program, ready = false, loading: Promise<void> | null = null;
  var vert = '#version 300 es\nlayout(location=0) in vec2 aPosition;out vec2 vUv;void main(){vUv=aPosition*.5+.5;gl_Position=vec4(aPosition,0,1);}';
  var updateFrag = `#version 300 es
precision highp float;precision highp int;precision highp sampler2D;
uniform sampler2D uState,uVelocity;uniform vec2 uVelocityTexel;uniform float uDt,uTime;uniform vec3 uDrag;
in vec2 vUv;out vec4 fragColor;
void main(){
 vec4 s=texture(uState,vUv);vec2 flow=texture(uVelocity,s.xy).xy*uVelocityTexel;
 // Koi follow the current; the duck has independent, unhurried drift.
 vec2 drift=clamp(flow*.16,vec2(-.028),vec2(.028));
 if(KOI>.5){
  // Self-propelled swimming, with soft steering away from the pool edges.
  vec2 avoid=vec2((1.-smoothstep(.22,.38,s.x))-smoothstep(.62,.78,s.x),(1.-smoothstep(.25,.40,s.y))-smoothstep(.60,.75,s.y));
  float course=s.z+sin(uTime*.27+s.w*9.)*.32;
  vec2 other=texelFetch(uState,ivec2(1-min(int(gl_FragCoord.x),1),0),0).xy;
  vec2 apart=s.xy-other;float distance=length(apart);
  drift+=vec2(sin(course),cos(course))*.018+avoid*.032;
  drift+=apart/max(distance,.001)*(1.-smoothstep(.12,.38,distance))*.03;
 }
 if(KOI<.5)drift=vec2(cos(uTime*.055+s.w*6.),sin(uTime*.043+s.w*4.))*.003;
 vec2 next=s.xy+drift*uDt;
 if(KOI>.5)next=clamp(next,vec2(.22,.25),vec2(.78,.75));
 float speed=length(drift),target=atan(drift.x,drift.y);
 float turn=atan(sin(target-s.z),cos(target-s.z));
 float yaw=s.z+clamp(turn,-.65,.65)*uDt*smoothstep(.0003,.006,speed);
 if(KOI<.5)yaw=s.z;
 if(KOI<.5 && uDrag.z>.5){next=mix(s.xy,uDrag.xy,1.-exp(-24.*uDt));yaw=s.z;}
 fragColor=vec4(next,yaw,s.w);
}`;
  var buoyancyFrag = `#version 300 es
precision highp float;precision highp int;precision highp sampler2D;
uniform sampler2D uPose,uState,uRipple;uniform float uDt,uAspect;
in vec2 vUv;out vec4 fragColor;
void main(){
 vec2 s=texelFetch(uState,ivec2(0),0).xy;
 float projection=.6/max(.55,1.-s.y*.38);
 vec2 uv=vec2((s.x-.5)*projection+.5,s.y*projection);
 // Average across a footprint instead of following individual sharp crests.
 vec2 reach=vec2(.045/uAspect,.045);
 float l=texture(uRipple,uv-vec2(reach.x,0.)).x;
 float r=texture(uRipple,uv+vec2(reach.x,0.)).x;
 float b=texture(uRipple,uv-vec2(0.,reach.y)).x;
 float t=texture(uRipple,uv+vec2(0.,reach.y)).x;
 int axis=int(gl_FragCoord.x);
 float target=axis==0 ? clamp((l+r+b+t)*.03,-.025,.025) :
  (axis==1 ? clamp((t-b)*.65,-.07,.07) : clamp((l-r)*.65,-.07,.07));
 vec2 pose=texture(uPose,vUv).xy;
 float omega=axis==0 ? 5. : 4.;
 // Exact critically damped spring step: stable even at uneven frame rates.
 float error=pose.x-target,rate=pose.y+omega*error,decay=exp(-omega*uDt);
 fragColor=vec4(target+(error+rate*uDt)*decay,(pose.y-omega*rate*uDt)*decay,0.,1.);
}`;
  var drawVert = `#version 300 es
precision highp float;precision highp int;precision highp sampler2D;
layout(location=0) in vec2 aPosition;
uniform sampler2D uState,uRipple;uniform vec2 uRippleTexel;uniform float uAspect,uTime,uPass;
out vec2 vUv,vScreen;flat out int vDuck;out float vPass;
vec2 surface(vec2 uv){float p=.6/max(.55,1.-uv.y*.38);return vec2((uv.x-.5)*p+.5,uv.y*p);}
void main(){
 vec4 s=texelFetch(uState,ivec2(gl_InstanceID,0),0);vec2 uv=surface(s.xy);
 float h=texture(uRipple,uv).x;
 float dx=texture(uRipple,uv+vec2(uRippleTexel.x,0)).x-texture(uRipple,uv-vec2(uRippleTexel.x,0)).x;
 float dy=texture(uRipple,uv+vec2(0,uRippleTexel.y)).x-texture(uRipple,uv-vec2(0,uRippleTexel.y)).x;
 if(KOI<.5){h=0.;dx=0.;dy=0.;}
 float scale=mix(min(.3456,uAspect*.3968),min(.50,uAspect*.48),KOI)*(1.-clamp(s.y,0.,1.)*.38)*mix(.88,1.08,s.w);
 float tilt=KOI>.5 ? clamp(dx*2.5,-.13,.13)+sin(uTime*.8+s.w*8.)*.012 : 0.;
 vec2 q=aPosition;vUv=q*.5+.5;vPass=uPass;
 vec2 center=s.xy;
 if(uPass<.5){
  if(KOI>.5){q*=vec2(.80,.32);center.y-=.001;}
  else{q*=1.6/.875;center.y-=scale*.59801;}
 }
 else if(uPass<1.5){q=mat2(cos(tilt),-sin(tilt),sin(tilt),cos(tilt))*q;center.y-=scale*.258598+clamp(h*.025,-.006,.006);q.y*=1.+clamp(dy,-.05,.05);}

 else{q=mat2(cos(tilt),sin(tilt),-sin(tilt),cos(tilt))*q;center.y+=scale*mix(.258598,0.,KOI)+clamp(h*.025,-.006,.006);q.y*=1.+clamp(dy,-.05,.05);}
 vec2 offset=q*scale*vec2(1./uAspect,1.);
 vScreen=center+offset;gl_Position=vec4(vScreen*2.-1.,0,1);
 vDuck=gl_InstanceID;
}`;
  var drawFrag = `#version 300 es
precision highp float;precision highp int;precision highp sampler2D;
uniform sampler2D uSurface,uRipple;uniform vec2 uRippleTexel;
in vec2 vUv,vScreen;flat in int vDuck;in float vPass;out vec4 fragColor;
void main(){
 vec2 lookup=vUv;
 float p=.6/max(.55,1.-vScreen.y*.38);vec2 water=vec2((vScreen.x-.5)*p+.5,vScreen.y*p);
 float h=texture(uRipple,water).x;
 vec2 slope=vec2(texture(uRipple,water+vec2(uRippleTexel.x,0)).x-texture(uRipple,water-vec2(uRippleTexel.x,0)).x,texture(uRipple,water+vec2(0,uRippleTexel.y)).x-texture(uRipple,water-vec2(0,uRippleTexel.y)).x);
 if(vPass<1.5 || KOI>.5)lookup+=clamp(slope*.25,vec2(-.02),vec2(.02));
 if(vPass<.5){
  if(KOI>.5){float a=exp(-dot((vUv-.5)*3.,(vUv-.5)*3.))*.18;fragColor=vec4(.025,.09,.085,a);return;}
  float shadow=0.;
  for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){
   vec2 tap=clamp(lookup+vec2(float(x),float(y))*.025,vec2(.002),vec2(.998));
   shadow+=texture(uSurface,vec2((tap.x+2.)/3.,tap.y)).a;
  }
  fragColor=vec4(.10,.23,.23,shadow/9.*.085);return;
 }
 float tile=KOI>.5 ? float(vDuck) : (vPass<1.5 ? 1. : 0.);
 vec4 c=texture(uSurface,vec2((clamp(lookup.x,.002,.998)+tile)/mix(3.,2.,KOI),clamp(lookup.y,.002,.998)));
 vec3 color=c.rgb;float alpha=c.a;
 if(vPass<1.5){float fresnel=.035+.12*pow(1.-clamp(.7071068-slope.y*2.,.1,.95),5.);alpha*=fresnel;
  color=mix(color,vec3(.20,.40,.39),.08);}
 else if(KOI>.5){color=mix(color*vec3(.78,.96,.91),vec3(.24,.49,.49),.08);color*=1.+clamp(h*.08,-.05,.05);alpha*=.96;}

 fragColor=vec4(color,alpha);
}`;
  var meshVert = `#version 300 es
precision highp float;precision highp int;precision highp sampler2D;
layout(location=0) in vec3 aPosition;layout(location=1) in vec3 aNormal;
layout(location=2) in vec3 aColor;layout(location=3) in float aRoughness;
uniform sampler2D uState,uPose;uniform int uDuck;uniform float uMeshPass;
out vec3 vNormal,vColor,vLocal,vWorld;out float vRoughness,vHeight;uniform float uTime;
void main(){
 float yaw=texelFetch(uState,ivec2(uDuck,0),0).z;
 if(KOI>.5)yaw=3.14159265-yaw;
 mat3 turn=mat3(cos(yaw),sin(yaw),0.,-sin(yaw),cos(yaw),0.,0.,0.,1.);
 vec3 local=aPosition;vec3 normal=aNormal;
 if(KOI>.5){float w=(1.-smoothstep(-.85,.15,local.y));float swing=sin(uTime*3.8+local.y*4.+float(uDuck))*w*.18;local.x+=swing;normal=normalize(normal+vec3(0.,swing*.3,0.));}
 vec3 p=turn*local;vec3 n=turn*normal;
 if(KOI<.5){
  float pitch=texelFetch(uPose,ivec2(1,0),0).x,roll=texelFetch(uPose,ivec2(2,0),0).x;
  mat3 rx=mat3(1.,0.,0.,0.,cos(pitch),sin(pitch),0.,-sin(pitch),cos(pitch));
  mat3 ry=mat3(cos(roll),0.,-sin(roll),0.,1.,0.,sin(roll),0.,cos(roll));
  p=ry*rx*(p-vec3(0.,0.,.24))+vec3(0.,0.,.24+texelFetch(uPose,ivec2(0),0).x);
  n=ry*rx*n;
 }
 vLocal=aPosition;vWorld=p;vNormal=n;vHeight=p.z;vColor=aColor;vRoughness=aRoughness;
 float framing=mix(.875,1.12,KOI);
 float viewSin=mix(.7071068,.54,KOI),viewCos=mix(.7071068,.84,KOI);
 float mirror=uMeshPass>.5 && uMeshPass<1.5 ? -1. : 1.;
 if(uMeshPass>1.5){
  vec3 L=normalize(vec3(-.55+.08*sin(uTime*.16),.45,.95));
  vec2 floorPoint=p.xy-(p.z+.5)*L.xy/L.z;
  gl_Position=vec4(-floorPoint.x/1.6,-viewSin*floorPoint.y/1.6,0.,1.);
 }else gl_Position=vec4(-p.x/framing,(mirror*viewCos*(p.z-mix(.56,.32,KOI))-viewSin*p.y)/framing,-(p.y*viewCos+mirror*p.z*viewSin-.3)*.5,1.);
}`;
  var meshFrag = `#version 300 es
precision highp float;precision highp int;precision highp sampler2D;
uniform sampler2D uState,uCloud;uniform int uDuck;uniform float uMeshPass;uniform float uTime;
in vec3 vNormal,vColor,vLocal,vWorld;in float vRoughness,vHeight;out vec4 fragColor;
const float PI=3.14159265;
vec3 light(vec3 N,vec3 V,vec3 L,vec3 radiance,vec3 base,float rough){
 vec3 H=normalize(V+L);float nl=max(dot(N,L),0.),nv=max(dot(N,V),.001),nh=max(dot(N,H),0.);
 float a=rough*rough,a2=a*a,d=nh*nh*(a2-1.)+1.;float D=a2/(PI*d*d);
 float k=(rough+1.)*(rough+1.)/8.;float G=nv/(nv*(1.-k)+k)*nl/(nl*(1.-k)+k);
 vec3 F=vec3(.035)+(1.-.035)*pow(1.-max(dot(V,H),0.),5.);
 return (base/PI+D*G*F/max(4.*nv*nl,.001))*radiance*nl;
}
void main(){
 if(uMeshPass>1.5){fragColor=vec4(1.);return;}
 if(KOI<.5 && vHeight<.24)discard;
 vec3 N=normalize(vNormal),V=normalize(vec3(0.,mix(.7071068,.84,KOI),(uMeshPass>.5 ? -1. : 1.)*mix(.7071068,.54,KOI)));
 // Denser golden rubber, emerald shadow bounce, restrained warm tube highlights.
 vec3 base=vColor*mix(vec3(1.,.92,.80),vec3(1.),KOI);float rough=max(.25,vRoughness);
 // Material detail follows the fish surface, so it moves with the body.
 if(KOI>.5 && vRoughness>.30 && vRoughness<.35){
  float angle=atan(vLocal.z-.32,vLocal.x);
  vec2 uv=vec2(vLocal.y*23.,angle*5.4);
  float row=floor(uv.y);vec2 cell=vec2(fract(uv.x+mod(row,2.)*.5),fract(uv.y))-.5;
  float edge=length(cell*vec2(1.,1.15));
  float seam=smoothstep(.38,.48,edge);
  float body=1.-smoothstep(.30,.48,vLocal.y);
  float relief=(1.-seam)*.0018*body;
  vec3 dp1=dFdx(vWorld),dp2=dFdy(vWorld);
  vec3 r1=cross(dp2,N),r2=cross(N,dp1);
  float det=dot(dp1,r1);
  N=normalize(abs(det)*N-sign(det)*(dFdx(relief)*r1+dFdy(relief)*r2));
  float marking=sin(vLocal.y*9.+sin(angle*3.)*1.4)+.55*cos(angle*4.-vLocal.y*5.);
  float red=smoothstep(.25,.55,marking);
  base=mix(vec3(.86,.84,.74),vec3(.65,.065,.022),red);
  base*=1.-seam*body*.13;
  rough=mix(.28,.38,seam*body);
 }else if(KOI>.5 && vRoughness>.60){
  float ray=atan(vLocal.x,abs(vLocal.y+.62)+.02);
  if(vLocal.y>-.6)ray=atan(vLocal.y-.28,abs(vLocal.x)-.13);
  float ribs=pow(.5+.5*cos(ray*43.),10.);
  base=mix(vec3(.38,.43,.36),vec3(.77,.78,.62),ribs*.55+.25);
  rough=.38;
 }
 vec3 hdr=base*mix(vec3(.09,.15,.10),vec3(.23,.28,.21),N.z*.5+.5);
 vec3 L=normalize(vec3(-.55+.08*sin(uTime*.16),.45,.95));
 hdr+=light(N,V,L,vec3(3.0,2.9,2.2),base,rough);
 hdr+=light(N,V,normalize(vec3(.7,-.6,.55)),vec3(.44,1.02,.88),base,rough);
 vec2 pos=texelFetch(uState,ivec2(uDuck,0),0).xy;
 vec3 glow=texture(uCloud,pos).rgb;
 if(KOI>.5)hdr+=light(N,V,normalize(vec3(.15,.3,-.7)),min(glow,vec3(2.))*1.4,base,rough);
 // The same strip, softbox and overhead panel reflected by the Pool surface.
 if(KOI<.5){
  vec3 R=reflect(-V,N);vec2 env=R.xy/max(R.z+.65,.2);
  float strip=exp(-pow((env.x+env.y*.42+.12)/.045,2.))*exp(-pow((env.y-.06)/.55,6.));
  float box=exp(-pow((env.x-env.y*.35-.26)/.16,4.)-pow((env.y+.12)/.38,4.));
  float panel=exp(-pow((env.x+.06)/.44,4.)-pow((env.y+.20)/.23,2.));
  vec3 reflectedLight=vec3(1.,.94,.84)*strip*1.1+vec3(.72,.85,1.)*box*2.2+vec3(.78,1.,.94)*panel*7.;
  float fresnel=.035+.965*pow(1.-max(dot(N,V),0.),5.);
  hdr+=reflectedLight*min(fresnel,.12);
 }
 if(KOI<.5){float wet=1.-smoothstep(.24,.29,vHeight);hdr=mix(hdr,hdr*.68+vec3(.025,.055,.045),wet);}
 vec3 mapped=hdr/(1.+hdr);fragColor=vec4(pow(mapped,vec3(1./2.2)),1.);
}`;
  function load(): Promise<void> {
    if (loading) return loading;
    loading = fetch('assets/ducks/'+(api.kind === 'ball' ? 'beach-ball' : 'duck-v2')+'-mesh.json?v=2').then(function(response){
      if(!response.ok)throw new Error('Duck model could not load');return response.json();
    }).then(function(mesh: {vertices: number[]; indices: number[]}){
      update = api.createProgram(vert, petShader(updateFrag), 'duck drift');
      draw = api.createProgram(petShader(drawVert), petShader(drawFrag), 'duck optics');
      meshProgram = api.createProgram(petShader(meshVert),petShader(meshFrag),'duck material');
      if(!koi){buoyancy=api.createDoubleFBO(3,1,gl.RGBA32F,gl.RGBA,gl.FLOAT,gl.NEAREST);buoyancyProgram=api.createProgram(vert,buoyancyFrag,'duck buoyancy');}
      state = api.createDoubleFBO(3, 1, gl.RGBA32F, gl.RGBA, gl.FLOAT, gl.NEAREST);
      gl.bindTexture(gl.TEXTURE_2D, state.read.texture);
      gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,3,1,gl.RGBA,gl.FLOAT,new Float32Array(koi ? [.68,.65,.8,.2,.32,.34,-1.1,.8,.60,.27,2.1,.5] : [.50,.22,1.1,.5,.30,.49,-1.1,.8,.60,.27,2.1,.5]));
      surface=api.createFBO(tileSize*surfaceTiles,tileSize,gl.RGBA8,gl.RGBA,gl.UNSIGNED_BYTE,gl.LINEAR);
      depth=gl.createRenderbuffer();gl.bindRenderbuffer(gl.RENDERBUFFER,depth);
      gl.renderbufferStorage(gl.RENDERBUFFER,gl.DEPTH_COMPONENT16,tileSize*surfaceTiles,tileSize);
      gl.bindFramebuffer(gl.FRAMEBUFFER,surface.fbo);
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER,gl.DEPTH_ATTACHMENT,gl.RENDERBUFFER,depth);
      if(gl.checkFramebufferStatus(gl.FRAMEBUFFER)!==gl.FRAMEBUFFER_COMPLETE)throw new Error('Duck depth buffer unavailable');
      meshVAO=gl.createVertexArray();gl.bindVertexArray(meshVAO);
      var vertices=gl.createBuffer();gl.bindBuffer(gl.ARRAY_BUFFER,vertices);
      gl.bufferData(gl.ARRAY_BUFFER,new Float32Array(mesh.vertices),gl.STATIC_DRAW);
      [3,3,3,1].forEach(function(size,i){gl.enableVertexAttribArray(i);gl.vertexAttribPointer(i,size,gl.FLOAT,false,40,[0,12,24,36][i]);});
      var indices=gl.createBuffer();gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,indices);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,new Uint16Array(mesh.indices),gl.STATIC_DRAW);meshCount=mesh.indices.length;
      gl.bindVertexArray(api.quadVAO);
      ready=true;
    });
    return loading;
  }
  function step(dt: number,time: number,velocity: DoubleFBO) {
    if(!ready)return;
    frameDt=Math.min(dt,.05);
    api.useProgram(update);
    gl.uniform1i(update.uniforms.uState,state.read.attach(0));
    gl.uniform1i(update.uniforms.uVelocity,velocity.read.attach(1));
    gl.uniform2f(update.uniforms.uVelocityTexel,velocity.texelSizeX,velocity.texelSizeY);
    gl.uniform3f(update.uniforms.uDrag,drag ? drag.x : 0,drag ? drag.y : 0,drag ? 1 : 0);
    gl.uniform1f(update.uniforms.uDt,dt);gl.uniform1f(update.uniforms.uTime,time);
    api.blit(state.write);state.swap();
  }
  function render(time: number,ripple: DoubleFBO,aspect: number,cloud: FBO) {
    if(!ready)return;
    renderTime=time;
    if(!koi){
      api.useProgram(buoyancyProgram);
      gl.uniform1i(buoyancyProgram.uniforms.uPose,buoyancy!.read.attach(0));
      gl.uniform1i(buoyancyProgram.uniforms.uState,state.read.attach(1));
      gl.uniform1i(buoyancyProgram.uniforms.uRipple,ripple.read.attach(2));
      gl.uniform1f(buoyancyProgram.uniforms.uDt,frameDt);gl.uniform1f(buoyancyProgram.uniforms.uAspect,aspect);
      api.blit(buoyancy!.write);buoyancy!.swap();
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER,surface.fbo);
    gl.clearColor(0,0,0,0);gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.DEPTH_TEST);gl.depthFunc(gl.LESS);gl.bindVertexArray(meshVAO);
    api.useProgram(meshProgram);
    gl.uniform1i(meshProgram.uniforms.uState,state.read.attach(0));
    gl.uniform1i(meshProgram.uniforms.uCloud,cloud.attach(1));
    gl.uniform1f(meshProgram.uniforms.uTime,time);
    gl.uniform1i(meshProgram.uniforms.uPose,(buoyancy ? buoyancy.read : state.read).attach(2));
    for(var i=0;i<surfaceTiles;i++){
      gl.viewport(i*tileSize,0,tileSize,tileSize);gl.uniform1i(meshProgram.uniforms.uDuck,koi ? i : 0);
      gl.uniform1f(meshProgram.uniforms.uMeshPass,koi ? 0 : i);
      gl.drawElements(gl.TRIANGLES,meshCount,gl.UNSIGNED_SHORT,0);
    }
    gl.disable(gl.DEPTH_TEST);gl.bindVertexArray(api.quadVAO);
    gl.bindFramebuffer(gl.FRAMEBUFFER,null);gl.viewport(0,0,api.canvas.width,api.canvas.height);
    api.useProgram(draw);
    gl.uniform1i(draw.uniforms.uState,state.read.attach(0));
    gl.uniform1i(draw.uniforms.uRipple,ripple.read.attach(1));
    gl.uniform2f(draw.uniforms.uRippleTexel,ripple.texelSizeX,ripple.texelSizeY);
    gl.uniform1i(draw.uniforms.uSurface,surface.attach(2));
    gl.uniform1f(draw.uniforms.uAspect,aspect);gl.uniform1f(draw.uniforms.uTime,time);
    gl.enable(gl.BLEND);gl.blendFunc(gl.SRC_ALPHA,gl.ONE_MINUS_SRC_ALPHA);
    for(var order=0;order<3;order++){var pass=[0,1,2][order];if(koi && (pass===1 || pass===3))continue;gl.uniform1f(draw.uniforms.uPass,pass);gl.drawArraysInstanced(gl.TRIANGLE_STRIP,0,4,petCount);}
    gl.disable(gl.BLEND);
  }
  function beginDrag(x: number,y: number) {
    if(koi || !ready || drag)return false;
    // Read once at pointer-down, never in the animation loop. Alpha picking keeps
    // the surrounding water playable even inside the duck's rectangular target.
    var previous: WebGLFramebuffer | null=gl.getParameter(gl.FRAMEBUFFER_BINDING),s=new Float32Array(4),pixel=new Uint8Array(4);
    try {
      gl.bindFramebuffer(gl.FRAMEBUFFER,state.read.fbo);
      gl.readPixels(0,0,1,1,gl.RGBA,gl.FLOAT,s);
      var aspect=api.canvas.width/api.canvas.height;
      var scale=Math.min(.3456,aspect*.3968)*(1-Math.max(0,Math.min(1,s[1]))*.38)*(.88+.20*s[3]);
      var tilt=0; // Picking omits the small damped 3D tilt at the silhouette edge.
      var qx=(x-s[0])*aspect/scale,qy=(y-s[1]-scale*.258598)/scale;
      var u=(Math.cos(tilt)*qx+Math.sin(tilt)*qy)*.5+.5;
      var v=(-Math.sin(tilt)*qx+Math.cos(tilt)*qy)*.5+.5;
      if(u<0 || u>=1 || v<0 || v>=1)return false;
      gl.bindFramebuffer(gl.FRAMEBUFFER,surface.fbo);
      gl.readPixels(Math.floor(u*tileSize),Math.floor(v*tileSize),1,1,gl.RGBA,gl.UNSIGNED_BYTE,pixel);
      if(pixel[3]<128)return false;
      drag={x:s[0],y:s[1],offsetX:x-s[0],offsetY:y-s[1]};
      return true;
    }finally{gl.bindFramebuffer(gl.FRAMEBUFFER,previous);}
  }
  function moveDrag(x: number,y: number){
    if(!drag)return;
    drag.x=x-drag.offsetX;
    drag.y=y-drag.offsetY;
  }
  function endDrag(){drag=null;}
  return {kind:api.kind === 'ball' ? 'ball' : 'ducks',load:load,step:step,render:render,beginDrag:beginDrag,moveDrag:moveDrag,endDrag:endDrag,get surfaceState(){return ready ? state.read : null;}};
}
