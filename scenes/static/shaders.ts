import {MAX_NOTES} from './response.js';

// Double-byte pairs keep small displacements and velocities in WebGL 2
// renderable RGBA8 textures, including on hosts without float attachments.
const common = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
uniform float time;
vec2 putPair(float x) {
  float s=clamp(round(x*32767.)+32768.,1.,65535.);
  return vec2(floor(s/256.),mod(s,256.))/255.;
}
float getPair(vec2 x) {
  return (dot(round(x*255.),vec2(256.,1.))-32768.)/32767.;
}
// Use the unrounded (linearly filtered) byte pairs when following
// the dye between cells. Each component stores a signed displacement.
vec2 displacement(vec4 t) {
  vec2 weights=vec2(256.,1.)*255.;
  return (vec2(dot(t.rg,weights),dot(t.ba,weights))-32768.)/32767.;
}
vec3 unpackFlow(vec3 tex) {
  return (tex*255.-128.) * vec3(1.7,1.7,2.6)/127.;
}
vec3 packFlow(vec3 flow) {
  return (clamp(flow/vec3(1.7,1.7,2.6),-1.,1.)*127.+128.)/255.;
}
vec3 dice(vec3 cell) {
  uvec3 v = uvec3(ivec3(cell)) * 1664525u + 1013904223u;
  v.x += v.y*v.z; v.y += v.z*v.x; v.z += v.x*v.y;
  v ^= v >> 16u;
  v.x += v.y*v.z; v.y += v.z*v.x; v.z += v.x*v.y;
  return vec3(v >> 8u) / 16777216.;
}
float noise(vec2 p) {
  vec2 i = floor(p), f = smoothstep(0., 1., fract(p));
  vec2 a = vec2(dice(vec3(i,0)).x, dice(vec3(i+vec2(1,0),0)).x);
  vec2 b = vec2(dice(vec3(i+vec2(0,1),0)).x, dice(vec3(i+1.,0)).x);
  vec2 ab = mix(a,b,f.y);
  return mix(ab.x,ab.y,f.x);
}
float bell(vec2 p){return exp(-dot(p,p));}
`;
const screen = common + `
in vec2 v_uv;
out vec4 color;
`;

// Backtrace through the previous velocity field. Each pressure impulse
// has a direction and a handedness. Low/high notes enter on different sides.
export const CURRENT = screen + `
uniform sampler2D previous;
uniform vec4 notes[${MAX_NOTES}], jets[${MAX_NOTES}];
uniform int count;
uniform float dt, scan, light, kick, aspect;
uniform bool first;
void main(){
  vec2 p=v_uv;
  vec2 ratio=vec2(aspect,1.);
  vec3 speed=vec3(0.);
  float heat=0.;
  if(!first){
    vec2 u=unpackFlow(texture(previous,p).rgb).xy;
    vec4 upstream=texture(previous,p-u*dt/ratio);
    speed=unpackFlow(upstream.rgb)*exp(-dt*2.39);
    heat=upstream.a*exp(-dt*4.8);
  }
  vec2 q=p*ratio;
  vec2 drift=vec2(time*.41,scan*2.);
  vec3 a=vec3(noise(q*5.6+drift),noise(q*6.8-drift.yx+7.),noise(q*4.2-drift-10.))-.5;
  vec3 f=vec3(noise(q*15.-drift*2.),noise(q*18.+drift.yx*1.76),noise(q*12.+drift))-.5;
  vec3 thrust=(a+.53*f)*(.61+2.06*light+9.2*kick);
  // Paired currents moving through the color boundary overturn the cloud.
  vec2 direction=vec2(cos(scan*9.7),sin(scan*9.7));
  float shear=noise(q*2.76+.76*drift)-.5;
  thrust.xy+=direction*19.*shear*kick;
  // Slowly build and shed folds of light in the same fluid that
  // carries the notes. Seed the first field before pressure projection.
  vec2 r=q*3.14+vec2(-.24*time,scan*.92)+vec2(3.28,2.84);
  vec2 curl=vec2(noise(r+3.1),noise(r.yx-5.7+time*.45))-.5;
  vec3 fold=vec3(noise(r+curl*1.45),noise(r.yx-curl*1.59+5.3),noise(r+curl.yx-8.1))-.5;
  vec3 idle=fold*6.1+(a+.31*f)*6.6;
  idle.z+=.56*noise(q*4.8-drift*.69);
  thrust+=idle*(1.-.34*kick);
  if(first) speed+=idle*.24;
  float activity=0.;
  for(int i=0;i<${MAX_NOTES};i++){
    if(i>=count)break;
    vec4 n=notes[i], j=jets[i];
    vec2 d=(p-n.xy)*ratio/n.w;
    vec2 crossflow=vec2(-d.y,d.x)*j.z;
    float core=bell(d*.89);
    float outer=bell(d*.49);
    float onset=j.w;
    float push=n.z*(.74+.26*sin(time*4.+float(i)));
    thrust.xy+=core*((d*9.45+j.xy*7.8)*onset + crossflow*(5.4*push+5.7*onset));
    thrust.xy+=outer*(j.xy+a.xy*2.8)*(1.86*push+3.73*onset);
    thrust.z+=core*(9.8*onset+1.65*push)+outer*(1.86*push+4.6*onset)*(a.z+dot(d,j.xy)*.56);
    activity+=outer*(onset*1.8+.39*push);
  }
  speed+=thrust*dt;
  vec2 fade=smoothstep(vec2(0.),vec2(.046),min(p,1.-p));
  speed.xy*=fade;
  color=vec4(packFlow(speed),max(heat,clamp(activity+.23*kick,0.,1.)));
}`;

// Solve for pressure on the coarse fluid grid before moving the dots.
export const DIVERGENCE=screen+`
uniform sampler2D field;
void main(){
  vec2 d=1./vec2(textureSize(field,0));
  vec2 x=vec2(d.x,0.),y=vec2(0.,d.y);
  float divergence=.5*(unpackFlow(texture(field,v_uv+x).rgb).x-unpackFlow(texture(field,v_uv-x).rgb).x
                     +unpackFlow(texture(field,v_uv+y).rgb).y-unpackFlow(texture(field,v_uv-y).rgb).y);
  color=vec4(putPair(0.),putPair(divergence*.25));
}`;
export const PRESSURE=screen+`
uniform sampler2D previous;
float readAt(vec2 p){return getPair(texture(previous,p).xy);}
void main(){
  vec2 d=1./vec2(textureSize(previous,0));
  vec2 x=vec2(d.x,0.),y=vec2(0.,d.y);
  vec2 divergence=texture(previous,v_uv).zw;
  float sum=readAt(v_uv+x)+readAt(v_uv-x)+readAt(v_uv+y)+readAt(v_uv-y);
  color=vec4(putPair(.25*(sum-getPair(divergence))),divergence);
}`;
export const PROJECT=screen+`
uniform sampler2D pressure, field;
float readAt(vec2 p){return getPair(texture(pressure,p).xy);}
void main(){
  vec2 d=1./vec2(textureSize(pressure,0));
  vec2 x=vec2(d.x,0.),y=vec2(0.,d.y);
  vec4 flow=texture(field,v_uv);
  vec3 velocity=unpackFlow(flow.rgb);
  velocity.xy-=2.*vec2(readAt(v_uv+x)-readAt(v_uv-x), readAt(v_uv+y)-readAt(v_uv-y));
  color=vec4(packFlow(velocity),flow.a);
}`;


// Advect the origin of each patch of dye, before the particle color
// lookup. Only pigment travels across the glass. The picture is never
// stretched, sampled back onto itself or displaced as a single layer.
export const TRANSPORT=screen+`
uniform sampler2D previous, current;
uniform float dt, aspect, drift, bleed;
uniform bool first;
vec2 velocityAt(vec2 p) {
  vec3 u=unpackFlow(texture(current,p).rgb);
  vec2 v=u.xy+vec2(.21,-.14)*u.z;
  return v*inversesqrt(1.+dot(v,v)*.61)*vec2(1./aspect,1.);
}
void main(){
  vec2 p=v_uv;
  float travel=dt*(.42+.61*drift+.72*bleed);
  vec2 mid=p-.5*travel*velocityAt(p);
  vec2 upstream=clamp(p-travel*velocityAt(mid),0.,1.);
  vec2 old=first ? vec2(0.) : displacement(texture(previous,upstream));
  vec2 offset=old+upstream-p;
  offset*=exp(-dt*(1.06+4.6*dot(offset,offset)));
  color=vec4(putPair(offset.x),putPair(offset.y));
}`;

// A site in the upper part of the CRT pattern supplies four particles.
// Their jitter, mass, focus and motion are independent. Positions are
// displacements from home, so resizing preserves the cloud.
const particles=common+`
uniform sampler2D xy, zSpeed, velocity, pigment, transport;
uniform float drift;
const float TAU=6.2831853;
vec3 offsetAt(ivec2 id){
  vec4 plane=texelFetch(xy,id,0);
  return vec3(getPair(plane.xy),getPair(plane.zw),getPair(texelFetch(zSpeed,id,0).xy));
}
vec2 home(ivec2 id,vec2 jitter){
  ivec2 cells=textureSize(xy,0)/2;
  vec2 c=vec2(id%cells)+.5;
  // Four emitters around each staggered site of the phosphor mask.
  vec2 sub=vec2(id/cells)-.5;
  c.x+=.5*mod(floor(c.y),2.);
  c+=sub*vec2(.26,.22)+.33*(jitter-.5);
  return (c/vec2(cells)-.5)*1.105+.5;
}
`;

export const PARTICLES=particles+`
uniform sampler2D current;
uniform vec3 bands[8];
uniform vec4 sources[8], grain, form;
uniform float overload;
uniform float dt, aspect, kick, light;
uniform bool first;
layout(location=0) out vec4 newXY;
layout(location=1) out vec4 newZSpeed;
layout(location=2) out vec4 newVelocity;
layout(location=3) out vec4 newPigment;

// One raster, two control voltages. The first gives the steps their
// edges, the second chooses where a neighboring ink can take over.
// Every terrace meets the next one. No independently placed tiles.
vec2 contours(int mode,vec2 gate,float split,float spread){
  float t=grain.x;
  if(mode==0){
    vec2 center=vec2(.406+.064*cos(.451*(t-9.)),
                     .488+.038*cos(.495*(t-9.)));
    vec2 d=gate-center;
    float line=d.y*(3.+4.*spread);
    float row=floor(line);
    float continuous=line-.5;
    row=mix(continuous,row,split);
    return vec2(d.x+(.071+.096*spread)*row,0.);
  }
  // Two scan counters share a slow bias. Let the line spacing breathe
  // without moving the picture or introducing a regular checkerboard.
  float h=form.w, a=t*.16;
  float scale=mode==1 ? .87 : mode==2 ? 1.15 : mode==4 ? 1.09 : mode==7 ? .83 : 1.;
  vec2 pitch=vec2(8.4+1.7*h,4.8+1.4*grain.z)*scale;
  pitch.x*=clamp(aspect/1.77,.68,1.4);
  vec2 p=gate-.5+vec2(.045*cos(a),.065*sin(a*.73));
  vec2 phase=p*pitch+vec2(.53,.32);
  vec2 k=mix(phase-.5,floor(phase),.37+.63*split);
  vec2 q=(k-vec2(.03,-.18))/pitch;
  float x=q.x,y=q.y;
  if(mode==1){
    // Long overlapping pieces with a softer, wandering registration.
    float cut=.18*sin(6.5*y+a)+.10*cos(10.*y-.8*a);
    float across=.39*sin(9.5*x-a*.67+2.8*y);
    return vec2(.72*x+cut+.09*y,across-y*.29);
  }
  if(mode==2){
    // A broad asymmetric pool, terraced where the contours turn.
    vec2 v=q+vec2(.09*sin(a*.62),.11*cos(a));
    float ridge=length(v*vec2(1.,.83))+.105*sin(9.*v.x+a)*cos(5.*v.y);
    return vec2((ridge-.295)*1.56,.40*sin(7.*x-4.*y-a)+y*.46);
  }
  if(mode==3){
    // Two currents lock together along one horizontal run.
    float channel=sin(x*9.+a*.64)*.21+.08*cos(x*16.-a);
    return vec2(.78*y+channel,.49*sin(7.8*y+4.2*x+a*.43));
  }
  if(mode==4){
    // Wide, staggered runs of color return on the next scan.
    // A different piece of the run is exposed on each line.
    float turn=.175*sin(5.5*y+a*.79)+.26*y;
    float path=mix(x,p.x,.56)+turn;
    float track=sin(8.*path+.35*a);
    return vec2(.218*track+.022*y,.27*sin(5.*y-4.2*path+a*.73));
  }
  if(mode==5){
    // Carry the diagonal back from the other side in wider ribbons.
    float row=mix(p.y,y,.97);
    return vec2(.66*x-.79*row+.11*sin(5.*y+a),.36*cos(5.6*x+4.2*y-a));
  }
  if(mode==6){
    // Warp and weft exchange foreground along a winding seam.
    float v=sin(8.7*y+.93*sin(5.8*x-a)+a*.55);
    float u=sin(7.8*x+1.18*sin(5.4*y+a)-a*.39);
    return vec2(.28*mix(u,v,smoothstep(-.37,.42,u-v+.68*sin(a))),.25*(u+v));
  }
  // A low, broken horizon with a second, slower return above it.
  float ledge=.11*sin(6.3*x-a)+.13*cos(7.9*x+a*.52);
  return vec2((abs(y-ledge)-.19)*1.91,.37*sin(6.5*x+3.*y+a));
}

// The upper colors of the tube. Adjacent dots within a color family
// have different mixes of red, green and blue. No separate picture layer.
vec3 dye(vec2 at,vec3 seeds,vec2 site){
  float y=at.y;
  float x=at.x+(.5-seeds.y)*.042;
  x+=.013*sin(TAU*.39*y)+.022*(noise(at*4.)-.5);
  vec3 c=vec3(.024,.012,.099);
  c=mix(c,bands[0],smoothstep(.065*y,.093+.062*y,x));
  c=mix(c,bands[1],smoothstep(.188,.32,x));
  c=mix(c,bands[2],smoothstep(.34+.067*y,.436+.065*y,x));
  c+=vec3(.014,.039,.103)*bell((at-vec2(.436,.51))/vec2(.103,.4));
  c=mix(c,bands[3],smoothstep(.528,.596,x+.036*y));
  c=mix(c,bands[4],smoothstep(.572+.127*y,.649+.12*y,x));
  c=mix(c,bands[5],smoothstep(.707+.124*y,.767+.119*y,x));
  c=mix(c,bands[6],smoothstep(.825+.054*y,.879+.073*y,x));
  c=mix(c,bands[7],smoothstep(.879+.09*y,.969+.07*y,x));
  // Pick up pigment from two distinct locations for each color.
  // A small amount of overlap lets flecks from either side interleave.
  if(drift>.001){
    vec2 q=at+(.032+.22*overload*overload)*(seeds.xy-.5);
    vec3 ink=vec3(0.);
    float total=0.;
    for(int i=0;i<8;i++){
      vec2 d=(q-sources[i].xy)*vec2(9.6,6.65);
      vec2 e=(q-sources[i].zw)*vec2(9.6,6.65);
      float amount=exp(-dot(d,d))+exp(-dot(e,e));
      ink+=bands[i]*amount;
      total+=amount;
    }
    vec3 pool=ink/max(1.e-8,total);
    float level=dot(pool,vec3(.299,.587,.114));
    pool=max(vec3(0.),pool+.42*(pool-level));
    c=mix(c,pool,.78*smoothstep(.02,.63,drift));
  }
  // Gate pigment at the phosphor sites and keep the overload local.
  if(grain.y>.001){
    float t=grain.x;
    float focus=grain.w;
    float split=.64+.36*focus;
    float spread=.612+.052*grain.z;
    vec2 gate=site+(.011+.031*(1.-focus))*(seeds.xy-.5);
    gate+=.01*(noise(site*vec2(11.,36.))-.5);
    // Vary the threshold slowly. Dissolve into the current without
    // displacing the screen, then let edges collect again.
    float scatter=overload*overload;
    vec2 slip=(at-site);
    gate+=slip*inversesqrt(.10+dot(slip,slip))*(.013*(1.-focus)+.27*scatter);
    gate+=scatter*(seeds.xy-.5)*.20;
    vec2 band=contours(int(form.x),gate,split,spread);
    float fresh=form.x==0. ? 0. : 1.;
    if(form.z>0.){
      vec2 other=contours(int(form.y),gate,split,spread);
      // Interpolate the signal before thresholding so the edges merge
      // and reform in the dye, with no dissolve between two pictures.
      band=mix(band,other,form.z);
      fresh=mix(fresh,form.y==0. ? 0. : 1.,form.z);
    }
    float x=band.x;
    float edge=.009+.018*(1.-focus);
    vec3 base=mix(bands[5],bands[2],smoothstep(-edge,edge,x));
    base=mix(base,bands[4],smoothstep(.21,.23,x));
    base=mix(base,bands[1],smoothstep(.23,.25,-x));
    base=mix(base,bands[3],1.-smoothstep(.052,.064,abs(x-.04)));
    base=mix(base,bands[6],1.-smoothstep(.022,.035,abs(x+.176)));
    if(fresh>.001){
      float y=band.y;
      vec3 ink=mix(bands[0],bands[1],smoothstep(-.22,-.18,y));
      ink=mix(ink,bands[6],smoothstep(.082,.12,y));
      ink=mix(ink,bands[7],smoothstep(.32,.36,y));
      ink=mix(ink,bands[3]*.81,smoothstep(.38,.41,-y));
      float weave=smoothstep(.03,.10,abs(y))*(.30+.65*smoothstep(-.20,.22,x));
      base=mix(base,ink,fresh*weave);
    }
    c=mix(c,base,grain.y*(.71+.22*focus+.115*fresh*(1.-focus))*(1.-.56*scatter));
  }
  c+=.19*(seeds-.5);
  // Adjacent phosphors keep their own primary-color bias in flight.
  c*=.63+.63*seeds;
  return max(c,vec3(.003));
}
void main(){
  ivec2 id=ivec2(gl_FragCoord.xy);
  vec3 seed=dice(vec3(id,5)), inertia=dice(vec3(id,37)), colorKey=dice(vec3(id,85));
  vec2 origin=home(id,seed.xy);
  vec2 ratio=vec2(aspect,1.);
  float free=inertia.z*inertia.z;
  float response=.36+.63*inertia.x;
  vec3 v=vec3(0.);
  vec3 pos=(seed-.5)*vec3(.008,.009,.036)*(.25+free);
  if(!first) {
    pos=offsetAt(id);
    vec4 speed=texelFetch(velocity,id,0);
    v=6.*vec3(getPair(texelFetch(zSpeed,id,0).zw),getPair(speed.xy),getPair(speed.zw));
  }
  vec2 at=origin+pos.xy;
  vec4 adv=texture(current,clamp(at+pos.z*.11*(colorKey.xy-.5),.0,1.));
  vec3 stream=unpackFlow(adv.rgb);
  float energy=adv.a;
  // A particle in front of the focal plane drifts through a different
  // part of the current. A hard attack briefly frees the whole cloud.
  vec3 phase=TAU*seed+time*(vec3(3.9,4.4,5.2)+8.*inertia);
  vec3 thermal=sin(phase)+.49*cos(phase.yzx*1.616);
  vec3 gust=(inertia*2.-1.)+.47*thermal;
  float scatter=kick*(.27+free)+.77*energy;
  float tier=step(.65,seed.z);
  float undertow=smoothstep(.06,.335,seed.z);
  vec3 spin=vec3(stream.y,-stream.x,stream.z)*(.15+seed.y*.53);
  vec3 carried=stream+spin*(tier-.5);
  carried.z*=mix(-.17,.32,tier)+.37*(inertia.y-.5);
  carried.xy*=mix(1.39,2.46,tier)*(.76+free*.6);
  carried.xy*=mix(-.43,1.,undertow);
  vec3 loosen=gust*vec3(.73,.67,1.28)*scatter*(.045+.62*free*free);
  float mobile=smoothstep(.69,.94,inertia.z);
  float damping=5.05-1.3*free-.74*mobile;
  float spring=(36.-13.*free)*(1.-.66*min(1.,energy+.45*light));
  vec3 accel=carried*(6.6*response)+loosen*8.5;
  accel+=thermal*(.118+.37*free);
  accel.xy/=ratio;
  float jump=smoothstep(.88,1.,inertia.x);
  accel.z+=kick*(2.15*free+7.3*jump)+energy*(.19+3.15*jump);
  // Inertia changes color pickup. Keep the pulse local and unbiased.
  vec2 jitter=seed.xy-.5;
  accel.xy+=mobile*(jitter+.15*stream.xy)*(3.1*kick+energy);
  float stretch=length(pos.xy*ratio);
  accel.xy-=pos.xy*max(0.,stretch-.24-.3*mobile)*34.;
  v+=(accel-pos*spring)*dt;
  v*=exp(-damping*dt);
  pos+=v*dt;
  // Soft limits keep a long fortissimo from ejecting the whole field.
  vec3 bound=vec3(.72,.72,.67);
  v-=sign(pos)*max(abs(pos)-bound,vec3(0.))*dt*180.;
  pos=clamp(pos,-.94,.94);
  // Color has a longer memory than position. Neighbours exchange pigment
  // gradually as they pass through a new patch of the signal.
  vec2 trail=displacement(texture(transport,origin+.034*drift*(seed.xy-.5)));
  vec2 atDye=origin+pos.xy*(.21+.27*mobile);
  // The fluid is already moving before the first attack. Let each
  // phosphor pick up a slightly different reach of the same current.
  float pickup=smoothstep(0.,.56,drift);
  atDye+=trail*pickup*(1.22+.35*(seed.z-.5))*inversesqrt(1.+4.2*dot(trail,trail));
  vec3 fresh=dye(atDye,colorKey,origin);
  vec3 tint=fresh;
  if(!first){
    float absorption=mix(3.9,1.11,mobile)+drift*(6.1-3.4*mobile)+7.6*kick*drift;
    tint=mix(texelFetch(pigment,id,0).rgb,fresh,1.-exp(-dt*absorption));
    // Unbiased rounding lets an 8-bit channel approach its target even
    // when the change per frame is much smaller than one code value.
    tint=floor(tint*255.+dice(vec3(id,floor(time*257.))))/255.;
  }
  newXY=vec4(putPair(pos.x),putPair(pos.y));
  newZSpeed=vec4(putPair(pos.z),putPair(v.x/6.));
  newVelocity=vec4(putPair(v.y/6.),putPair(v.z/6.));
  newPigment=vec4(tint,energy);
}`;


// A single camera move uses the permanent depth of each phosphor.
// Loose grains can travel a few cells independently of the camera.
export const DOTS=particles+`
uniform vec2 surface;
uniform float kick, light, bloom, push, bleed, overload;
out vec3 emission;
out float blur;
void main(){
  ivec2 s=textureSize(xy,0);
  ivec2 id=ivec2(gl_VertexID%s.x,gl_VertexID/s.x);
  vec3 seed=dice(vec3(id,5)), inertia=dice(vec3(id,37)), lamp=dice(vec3(id,105));
  vec2 origin=home(id,seed.xy);
  vec3 pos=offsetAt(id);
  vec4 dye=texelFetch(pigment,id,0);
  float lift=smoothstep(.0,.39,light+.76*length(pos));
  vec2 cell=vec2(2.)/vec2(s);
  float phase=TAU*inertia.y;
  mat2 turn=mat2(cos(phase),sin(phase),-sin(phase),cos(phase));
  vec2 local=turn*pos.xy/(.009+.044*length(pos));
  vec2 jitter=local*inversesqrt(1.+dot(local,local));
  vec2 site=origin+cell*(.37+.23*inertia.z)*jitter;
  // The heaviest sites anchor the phosphor bed. A strike lifts
  // the looser grains into small local eddies, with no camera impulse.
  vec2 pull=displacement(texture(transport,origin));
  vec2 eddy=pull*inversesqrt(.018+dot(pull,pull));
  float loose=smoothstep(.18,.99,inertia.z);
  vec2 puff=pos.xy*inversesqrt(.0025+dot(pos.xy,pos.xy));
  site+=cell*loose*puff*(3.1*dye.a*bleed);
  site+=cell*loose*((.83*bleed+.56*drift)*jitter-eddy*(2.3*bleed+.89*drift));
  // A high drive lets individual grains scatter far from their
  // neighbors, with the local flow guiding their path back.
  site+=cell*overload*overload*(.21+.79*loose)*(16.*jitter-10.*eddy+6.*puff);
  // Nearby sites share a plane, with a little variation within each.
  // Keep this depth independent of the transient simulation depth.
  float plane=noise(origin*vec2(4.,3.)+vec2(6.9,3.1));
  float distanceFactor=smoothstep(.17,.82,plane*.82+inertia.y*.18);
  float scale=1.+push*mix(.28,1.,distanceFactor);
  gl_Position=vec4((2.*site-1.)*scale,0.,1.);
  float depth=pos.z;
  float pitch=sqrt(surface.x*surface.y/float(s.x*s.y))*2.21;
  float mass=.47+.58*lamp.z;
  float flare=pow(lamp.y,12.);
  float diameter=pitch*mass*1.56*scale;
  blur=smoothstep(.16,.68,abs(depth));
  float size=clamp(diameter,1.35,56.);
  gl_PointSize=size;
  float beat=sin(time*(3.+lamp.y*10.)+seed.x*TAU);
  float pulse=.87+.21*beat+.58*(dice(vec3(id,floor(time*59.94))).x-.5);
  float snow=dice(vec3(id,floor(time*41.)+181.)).z;
  pulse+=smoothstep(.913,1.,snow)*(.74+.75*dye.a);
  float crosshatch=sin(TAU*(origin.y*28.1+origin.x*42.8+.17*(lamp.x-.5)));
  float interference=mix(.06,.64,1.-smoothstep(.21,.5,origin.x));
  float mask=sin(1.79*floor(origin.x*203.)+2.78*floor(origin.y*123.));
  float gain=(.57+.73*lamp.x)*pulse*(1.+interference*crosshatch);
  gain*=1.+.35*mask;
  gain*=1.+.25*(1.-lift)*smoothstep(.46,.83,origin.x);
  gain*=1.-.1*dye.a-.06*light+.17*bloom;
  gain*=max(.12,1.+overload*(.21+1.06*(pulse-1.)));
  float grain=noise(origin*vec2(8.,5.));
  gain*=.57+.69*smoothstep(.17,.76,grain);
  vec3 lightColor=pow(dye.rgb,vec3(1.-.054*(1.-lift)));
  lightColor+=.29*(lamp-.5)*smoothstep(.11,.55,length(lightColor));
  vec3 sparkle=lightColor*flare*(.038+.24*dye.a+.09*kick);
  float exposure=mix(1.,.5,smoothstep(.18,.64,depth));
  exposure*=1.-.72*smoothstep(.12,.44,-depth);
  exposure+=.33*flare*smoothstep(.065,.32,depth);
  emission=(pow(max(vec3(0.),lightColor),vec3(1.29))*gain+sparkle)*.55*pow(diameter/size,2.)*exposure;
}`;

export const APERTURE=`#version 300 es
precision highp float;
in vec3 emission;
in float blur;
out vec4 color;
void main(){
  vec2 uv=gl_PointCoord*2.-1.;
  uv.x*=1.04; uv.y*=.90;
  vec2 q=uv*uv;
  float r=mix(sqrt(sqrt(dot(q,q))),length(uv),blur);
  float spot=1.-smoothstep(.0,.76,r);
  float bokeh=.56*(1.-smoothstep(.52,.87,r));
  float rim=1.-smoothstep(.05,1.,r);
  color=vec4(emission*(mix(spot,bokeh,blur)+.052*rim),1.);
}`;


// Scatter light over increasing distances.
export const DIFFUSE=screen+`
uniform sampler2D picture;
uniform vec2 stride;
void main(){
  vec2 d=stride/vec2(textureSize(picture,0));
  vec3 glow=texture(picture,v_uv).rgb*.2;
  for(int i=0;i<8;i++){
    float a=(float(i)+.5)*.78539816;
    glow+=.1*texture(picture,v_uv+vec2(cos(a),sin(a))*d).rgb;
  }
  color=vec4(glow,1.);
}`;

export const PRINT=screen+`
uniform sampler2D signal, scatter, glow, halo;
uniform float kick, light, bleed, energy;
uniform vec4 drive, accents;
void main(){
  vec2 p=vec2(v_uv.x,1.-v_uv.y);
  vec2 d=1./vec2(textureSize(signal,0));
  vec3 spot=texture(signal,p).rgb;
  vec3 local=texture(scatter,p).rgb;
  vec3 wash=texture(glow,p).rgb;
  vec3 spill=texture(halo,p).rgb;
  const vec3 Y=vec3(.299,.587,.114);
  // Focus is controlled by current integrated over a neighbourhood.
  // Isolated bright specks and dark regions cannot flood the glass.
  float power=dot(.63*local+.37*wash,Y);
  float current=power*(1.+.78*kick+.33*drive.x);
  float hot=smoothstep(.25,.64,current);
  vec2 dx=vec2(d.x*(.79+2.64*hot),0.);
  vec3 sides=texture(signal,p+dx).rgb+texture(signal,p-dx).rgb;
  vec3 beam=mix(.83*spot+.085*sides,.36*spot+.17*sides+.30*local,hot);
  // A hot beam leaves a short tail of light on the same line.
  vec3 tail=texture(scatter,p-dx*2.).rgb*.71+texture(glow,p-dx*6.).rgb*.29;
  vec3 emission=1.08*beam+.28*local+.24*wash;
  emission+=hot*(.58*local+.41*tail+.19*wash);
  emission+=vec3(.82,.46,.54)*spill*smoothstep(.14,.46,dot(spill,Y));
  emission+=(.22-.19*energy)*hot*hot;
  emission*=1.58+.11*light+.54*drive.x+.22*kick;
  // Drive the same phosphor grain into a wider, slower color signal.
  // Light from a hot band spreads more along the line than across it.
  vec2 reach=vec2(.026+.037*accents.z,0.);
  vec3 left=texture(glow,p-reach).rgb;
  vec3 right=texture(glow,p+.56*reach).rgb;
  vec3 leak=.41*left+.28*right+.31*spill;
  float grey=dot(leak,Y);
  vec3 ink=max(vec3(0.),leak+(leak-grey)*(.82+accents.z));
  float load=smoothstep(.075,.31,grey);
  emission+=bleed*((.91+.92*accents.w)*ink+.32*wash)*(.62+.85*load);
  emission*=1.+bleed*(.22+.38*accents.x+.13*accents.y);
  // Let the brightest channel saturate first, keeping chroma in
  // the weaker channels as the tube runs out of beam current.
  float peak=max(emission.r,max(emission.g,emission.b));
  float knee=energy*smoothstep(.68,2.9,peak);
  emission*=mix(1.,1./(1.+.235*peak),knee);
  float neutral=min(emission.r,min(emission.g,emission.b));
  emission-=.54*knee*neutral;
  emission=max(vec3(0.),emission-.041);
  vec3 c=pow(1.-exp(-emission),vec3(1.26,1.32,1.22));
  c*=1.04-.42*dot(p-.5,p-.5);
  color=vec4(c,1.);
}`;
