// NTSC receiver for Blue Hour. One row is one complete line at 4fsc.
// The recorder supplies 756 active samples. We transmit the porch, sync
// and reference burst too, so their loss can change the receiver's timing.
const signal = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
uniform sampler2D air;
uniform float field;
in vec2 uv;
out vec4 frag;
const float pi=3.14159265;
vec2 osc(float a){ return vec2(cos(a),sin(a)); }
vec2 carrier(float x,float y){
  return osc(.5*pi*mod(x+2.*y+2.*floor(.5*field),4.));
}
float sampleAt(int x,int y){return 2.*texelFetch(air,ivec2(x,y),0).r-.5;}
`;

// Model two paths to the aerial. The field is weakest where the delayed
// path cancels the direct carrier. An envelope detector sees both paths
// and receiver noise together, before there are any RGB pixels.
export const airFS=signal+`
uniform sampler2D composite;
uniform float interference, elapsed;
uniform vec2 visible;
uniform vec4 breakup[6];
uint hash(uint h){
  h^=h>>16; h*=0x7feb352du; h^=h>>15; h*=0x846ca68bu; return h^(h>>16);
}
float rand(uint n){return (float(hash(n))+.5)*(1./4294967296.);}
float drift(float t,uint seed){
  uint i=uint(floor(t));
  return mix(rand(seed+i),rand(seed+i+1u),smoothstep(0.,1.,fract(t)));
}

// Correlated noise along a scan and across neighbouring scans. The
// slower envelope and the short bursts use different time scales.
float fieldNoise(vec2 p, uint seed){
  ivec2 i=ivec2(floor(p));
  vec2 f=fract(p); f=f*f*(3.-2.*f);
  uint n=uint(i.x)+4099u*uint(i.y)+seed;
  return mix(mix(rand(n),rand(n+1u),f.x),mix(rand(n+4099u),rand(n+4100u),f.x),f.y);
}

// Evolve correlated pockets of loss on successive fields. The large
// lobes outlive individual flecks. There is no translating noise plate.
float evolve(vec2 p, uint seed, float t){
  uint k=seed+uint(t)*32719u;
  return mix(fieldNoise(p,k),fieldNoise(p,k+32719u),
             smoothstep(0.,1.,fract(t)));
}
// Attacks disturb short pieces of the active video. Dropping the sync
// pulse here would drag the whole row, including the intact far side.
void leak(ivec2 p, inout vec2 wave, inout float sigma){
  if(p.x<154)return;
  vec2 raster=vec2(p-ivec2(154,0));
  vec2 view=.5+((raster+.5)/vec2(756.,480.)-.5)/visible;
  if(any(greaterThan(abs(view-.5),vec2(.54))))return;
  for(int i=0;i<6;i++){
    vec4 event=breakup[i];
    float power=event.y;
    if(power<.002)continue;
    uint seed=uint(abs(event.z))*17923u;
    float side=sign(event.z);
    float x=.5+side*(view.x-.5);
    // Strike strength sets the scatter of the damaged scans. Each
    // short packet has its own start, length and falloff along the line.
    // No shared outline. A faint patch can flicker between longer runs.
    float size=event.w*event.w;
    float accent=smoothstep(.62,1.,event.w);
    float reach=(.10+.31*size+.19*accent*size)*(.73+.35*rand(seed+17u));
    float breadth=(.048+.094*size)*(.82+.38*rand(seed+33u));
    float u=x/reach, dy=(view.y-event.x)/breadth;
    if(u>1.4 || abs(dy)>2.55)continue;
    float t=elapsed+rand(seed+53u);
    float cloud=evolve(raster/vec2(118.,25.),seed+71u,4.3*t);
    float y=raster.y+1.76*(cloud-.5);
    float group=y/(4.8+2.8*rand(seed+169u));
    uint lane=uint(floor(group)+1.)*15731u+seed;
    float center=.34+.32*rand(lane+13u);
    float v=(fract(group)-center)/(.188+.154*rand(lane+43u));
    float start=-.35+.91*rand(lane+97u);
    float span=.25+.45*rand(lane+5u);
    float z=(u-start)/span;
    float strand=smoothstep(-.27,.17,z)*(1.-smoothstep(.59,1.27,z));
    // The line carries bright flecks and a softer, interrupted tail.
    // Neighbouring runs fade in and out of phase.
    float density=exp(-.87*dy*dy);
    float life=drift(t*7.7,lane+53u);
    float shape=strand*density*exp(-v*v)*(.94+1.22*life);
    if(shape<.004)continue;
    float scan=rand(uint(p.y)+seed+uint(field)*7919u);
    float tear=evolve(vec2(raster.x/67.,group),seed+741u,9.1*t);
    float gaps=evolve(vec2(raster.x/73.,group*.73),seed+976u,6.4*t);

    // Vary the path length with the local loss. Interpolate two
    // phase-matched taps of this scan so the picture bends into the tear.
    float pull=min(shape*power,1.18);
    float slip=sqrt(shape)*power*(3.+9.*rand(seed+539u))*(.65+.61*cloud+.14*scan);
    int delta=4*int(side), tap=p.x-154+delta*int(slip);
    float a=texelFetch(composite,ivec2(clamp(tap,0,755),p.y),0).r;
    float b=texelFetch(composite,ivec2(clamp(tap+delta,0,755),p.y),0).r;
    float replay=1.02-1.08*mix(a,b,fract(slip));
    // Keep the direct transmission through the strongest echo.
    wave.x=mix(wave.x,replay,.52*pull*(.66+.48*tear));

    // Clusters of subcarrier interference sparkle inside the loss.
    // They break up in place at a slower cadence than the RF snow.
    vec2 pos=raster/vec2(13.,2.15);
    float snow=evolve(pos,seed,19.*t);
    float burst=smoothstep(.32,.77,.69*snow+.31*tear);
    float phase=fieldNoise(pos*.51,seed+557u);
    float violet=smoothstep(.32,.68,.46*phase+.36*cloud+.34*rand(seed));
    vec2 iq=mix(vec2(-.38,-.40),vec2(-.20,.52),violet);
    iq.x+=(phase-.5)*.69;
    float chroma=dot(carrier(raster.x,raster.y),iq);
    // Compress peaks before the envelope detector. Where the sea
    // already drives the carrier hard, leave less room for chroma.
    float headroom=1.-.43*smoothstep(.12,.46,abs(wave.x-.68));
    float energy=pull*(.76+.68*scan)*smoothstep(.02,.58,gaps+.12*tear);
    float excitation=energy*(.23+1.88*burst);
    float impulse=headroom*excitation/(1.+.42*excitation);
    wave.x+=energy*.076-.54*impulse*(chroma+.31*burst*burst);
    sigma+=energy*(.036+.028*burst);
  }
}
float line(int i,int j){
  if(i>=154)return 2.*texelFetch(composite,ivec2(i-154,j),0).r-.5;
  if(i>=22 && i<89)return -.40;
  if(i>=99 && i<135)return .20*carrier(float(i-154),float(j)).x;
  return 0.;
}
void main(){
  ivec2 p=ivec2(gl_FragCoord.xy);
  uint f=uint(field);
  // Keep the slow, full-picture fade under the local bursts.
  float pathPhase=drift(elapsed*.69,83u);
  float fading=.85+.21*drift(elapsed*1.93,391u)+.10*drift(elapsed*.81,613u);
  float loss=min(1.,interference*fading);
  // Limit receiver noise before detection even when the music is
  // continuously loud. The reflected picture remains legible.
  // Leave quiet passages and the last part of recovery alone. Give
  // stronger swells more texture as the receiver loses its lock.
  float gain=mix(.112,0.130,smoothstep(.12,.55,loss));
  float sigma=gain*loss/(1.+.37*loss*loss);
  // A negatively modulated carrier has its highest amplitude at sync.
  // Hold mean input power near the AGC set point as reception fails.
  float direct=.75-.54*line(p.x,p.y);
  // A reflected signal reaches the aerial a little later. The delayed
  // carrier ghosts edges before the picture breaks apart and outlasts
  // the worst of the snow as the signal recovers.
  float delay=12.+15.*drift(elapsed*.43,17u);
  int tap=p.x-int(delay);
  float echo=mix(line(tap,p.y),line(tap-1,p.y),fract(delay));
  vec2 path=osc(2.*pi*pathPhase);
  vec2 wave=vec2(direct,0.)+.21*loss*path*((.75-.54*echo)-direct);
  leak(p,wave,sigma);
  float strength=sqrt(max(.002,1.-2.64*sigma*sigma));
  uint clock=f*436800u+uint(p.y)*910u+uint(p.x);
  vec2 thermal=sqrt(-2.*log(max(1e-8,rand(clock))))*osc(2.*pi*rand(clock+0x29945ab3u));
  float enveloped=length(strength*wave+sigma*thermal);
  // A weak sync tip also drags the receiver's black clamp down.
  float received=clamp((.75-enveloped-.145*sigma)/.54,-.50,1.50);
  frag=vec4(.25+.5*received,0.,0.,1.);
}`;

// A sync separator and a phase detector run once per line. The colour
// oscillator is referenced to the transmitted burst, never the source RGB.
export const detectFS=signal+`
void main(){
  int row=int(gl_FragCoord.y);
  float mass=0.,moment=0.,tip=0.,porch=0.,power=0.;
  for(int i=0;i<98;i++){
    float v=sampleAt(i,row);
    float sync=1.-smoothstep(-.30,-.12,v);
    mass+=sync;
    moment+=sync*(float(i)-55.);
    if(i>=22 && i<89){tip+=v;power+=v*v;}
    else porch+=v;
  }
  vec2 burst=vec2(0.);
  for(int i=99;i<135;i++)burst+=sampleAt(i,row)*carrier(float(i-154),float(row));
  burst/=3.6;
  float variance=max(0.,power/67.-(tip/67.)*(tip/67.));
  float lock=smoothstep(.08,.36,porch/31.-tip/67.)*smoothstep(43.,66.,mass);
  lock*=inversesqrt(1.+15.*variance);
  float error=clamp(moment/max(1.,mass),-20.,20.);
  frag=vec4(.5+error/40.,lock,clamp(.5+.24*burst,0.,1.));
}`;

// The line oscillator coasts through a missing pulse. Once sync comes
// back it takes a few lines to pull the scan and colour phase into lock.
export const timingFS=signal+`
uniform sampler2D detector,prior;
uniform float dt,history;
uniform vec2 visible;
uniform vec4 breakup[6];
// The second column carries the deflection of the two ends of each
// sweep. The scan takes a little time to bow under load and settle.
// Track that motion after the brief grains that gave rise to it have gone.
vec4 deflection(int row){
  float y=.5+((float(row)+.5)/480.-.5)/visible.y;
  vec2 pressure=vec2(0.);
  float total=0., strongest=0.;
  for(int i=0;i<6;i++){
    vec4 hit=breakup[i];
    if(hit.y<.002)continue;
    float d=(y-hit.x)/(.12+.20*hit.w);
    float weight=hit.y*hit.y;
    total+=weight;
    strongest=max(strongest,weight);
    float push=weight*(.44+.56*hit.w)*exp(-d*d);
    pressure+=push*(hit.z>0. ? vec2(1.,0.) : vec2(0.,1.));
  }
  vec4 last=texelFetch(prior,ivec2(1,row),0)*history;
  // One sweep serves the whole picture. Share its deflection across
  // overlapping attacks so alternating chords cannot pump both edges.
  // A single strike keeps its full bend. Only the coil is damped.
  pressure/=1.+2.35*(total-strongest);
  vec2 load=pressure/(.8+.45*pressure);
  vec2 drive=mix(last.rg,load,1.-exp(-dt/.045));
  vec2 lag=mix(last.ba,drive,1.-exp(-dt/.092));
  return vec4(drive,lag);
}
void main(){
  int row=int(gl_FragCoord.y);
  if(gl_FragCoord.x>1.){frag=deflection(row);return;}
  vec4 estimate=vec4(0.);
  float weight=1.,norm=0.;
  for(int k=0;k<16;k++){
    estimate+=weight*texelFetch(detector,ivec2(0,min(479,row+k)),0);
    norm+=weight;
    weight*=.84;
  }
  estimate/=norm;
  vec4 last=texelFetch(prior,ivec2(0,row),0);
  float lock=estimate.y;
  float lost=1.-lock;
  float error=(estimate.x-.5)*40.;
  // Missed pulses let the retrace start early. Integrate pulse
  // errors across the preceding lines to let the next good lines
  // bend back into the picture instead of jumping back at once.
  float offset=clamp(error*(.28+3.7*lost)-3.5*lost*lost,-34.,34.);
  vec2 reference=(estimate.zw-.5)/.24;
  float confidence=lock*smoothstep(.13,.82,length(reference));
  float phase=atan(reference.y,reference.x+.0001);
  // Colour dies before horizontal hold. The oscillator keeps a
  // little of its old timing through the first clean lines.
  float memory=history*exp(-dt/(.103+.043*lost));
  vec4 state=vec4(.5+offset/72.,confidence,.5+phase/(2.*pi),lost);
  frag=mix(state,last,memory);
  // Recover chroma more slowly than horizontal hold. Use the burst's
  // confidence from the previous field to avoid sudden colour switches.
  float timeConstant=confidence>last.y ? .224 : .104;
  frag.y=mix(confidence,last.y,history*exp(-dt/timeConstant));
}`;

// Demodulate the received voltage. A missed sync pulse moves the entire
// scan, including the colour carrier. If the burst is lost the receiver
// suppresses colour. Snow then comes through the monochrome IF bandwidth.
export const receiveFS=signal+`
uniform sampler2D timing;
uniform vec2 visible;
void main(){
  int row=int(gl_FragCoord.y);
  vec4 state=texelFetch(timing,ivec2(0,row),0);
  float offset=(state.x-.5)*72.;
  float phase=(state.z-.5)*(2.*pi);
  float x=floor(gl_FragCoord.x);
  float y=float(row);
  float relock=mix(.86,1.,state.y);
  // The ends of the sweep compress independently. Bend both the
  // picture and its colour reference together, even in a deep sag.
  vec4 bend=texelFetch(timing,ivec2(1,row),0);
  float u=clamp(.5+((x+.5)/756.-.5)/visible.x,0.,1.);
  vec2 path=vec2(1.-u,u);
  float bow=visible.x*37.*dot(path*path,vec2(1.,-1.)*(.44*bend.rg+.56*bend.ba));
  // Linear sampling at 4fsc mixes two carrier phases a quarter cycle
  // apart. Correct both phase and amplitude for the fractional delay
  // so the smooth bow cannot draw repeating stripes through the sky.
  float sampleX=x+bow+offset;
  float f=fract(sampleX);
  vec2 axis=carrier(floor(sampleX)+offset*(relock-1.)+phase*(2./pi),y);
  vec2 interp=vec2(1.-f,f);
  axis=mix(axis,vec2(-axis.y,axis.x),f)/dot(interp,interp);
  vec2 iq=vec2(0.);
  float luma=0.;
  for(int k=-4;k<=4;k++){
    vec2 pos=vec2((154.5+sampleX+float(k))/910.,uv.y);
    vec2 dy=vec2(0.,1./480.);
    float v=texture(air,pos).r*2.-.5;
    float adj=texture(air,pos+dy).r+texture(air,pos-dy).r-.5;
    float wk=float(4-abs(k))*.0625;
    float mono=max(0.,2.-abs(float(k)))*.25;
    luma+=mix(wk*(.59*v+.41*adj),mono*v,state.w*.89);
    iq+=wk*(v-adj)*axis;
    axis=vec2(-axis.y,axis.x);
  }
  iq*=smoothstep(.39,.95,state.y);
  vec3 delta=vec3(.956*iq.x+.621*iq.y,-.272*iq.x-.647*iq.y,-1.106*iq.x+1.703*iq.y);
  vec3 c=max(vec3(0.),(luma-.035)*1.094+delta);
  c=min(c,.86)+.15*(1.-exp(-max(c-.86,0.)*7.75));
  frag=vec4(mix(vec3(.026,.019,.033),vec3(1.,.997,.983),c),1.);
}`;
