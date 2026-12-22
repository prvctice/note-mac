/* WebGL 2 composite receiver. Adapted from the Halation tape study's
   quadrature and line-comb signal path and Sunburn Tube's beam loading.
   The input is a moving RGB source. Only the active picture is modeled.
   No clock pulses or blanking intervals are stored. */
export const SAMPLES = 756, LINES = 486;

const common = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
in vec2 v_uv;
out vec4 color;
uniform float time;
uniform vec4 drive;
const vec3 Y=vec3(.299,.587,.114);
const vec3 I=vec3(.596,-.274,-.322);
const vec3 Q=vec3(.211,-.523,.312);
const vec2 pitch=1./vec2(${SAMPLES}.,${LINES}.);
float field(){return floor(time*60000./1001.);}
vec2 carrier(ivec2 ij){
  int phase=(ij.x+ij.y*2+int(field()))&3;
  return vec2(phase==0?1.:(phase==2?-1.:0.),phase==1?1.:(phase==3?-1.:0.));
}
float hash(uvec3 v){
  v=v*1664525u+1013904223u;
  v.x+=v.y*v.z; v.y+=v.z*v.x; v.z+=v.x*v.y;
  v^=v>>16u;
  return float((v.x+v.y*v.z)>>8u)/16777216.-.5;
}
float noise(vec2 p,float tick){return hash(uvec3(ivec3(floor(p),int(tick))));}
`;

// Storage at the camera target, before the encoder. A hot site
// temporarily exceeds the available charge. The excess falls along
// the readout direction. Falling channels empty at different rates.
export const PICKUP=common+`
uniform sampler2D dots, previous;
uniform bool first;
uniform float dt, overload;
void main(){
  vec2 p=v_uv;
  vec3 source=texture(dots,p).rgb;
  vec3 nearby=texture(dots,p+vec2(pitch.x,0.)).rgb+texture(dots,p-vec2(pitch.x,0.)).rgb;
  vec3 target=.76*source+.12*nearby;
  vec3 memory=first?vec3(0.):texture(previous,p).rgb;
  float driveIn=overload*(.5+.5*overload);
  float local=dot(target,Y);
  float hot=smoothstep(.185,.59,local+.07*dot(memory,Y));
  float surplus=driveIn*hot;
  vec3 wake=first?vec3(0.):texture(previous,p-vec2(pitch.x*3.1,0.)).rgb;
  vec3 inputLight=target*(1.+driveIn*(.68+.84*hot));
  inputLight+=surplus*vec3(.32,.23,.14);
  inputLight+=driveIn*.23*max(wake-.48,0.);
  float charge=smoothstep(.24,.89,max(memory.r,max(memory.g,memory.b)));
  vec3 tau=vec3(.007)+charge*vec3(.191,.107,.061)*(.055+.72*overload);
  vec3 residual=memory*exp(-dt/tau);
  vec3 stored=max(inputLight,residual);
  color=vec4(min(vec3(1.),stored),surplus);
}`;

// Each line contributes only gain and phase. Both signal and history
// stay registered to the original phosphor sites, even in overload.
export const LEVELS=common+`
uniform sampler2D dots;
uniform float overload;
void main(){
  float n=field(), row=gl_FragCoord.y;
  float load=0.;
  for(int i=0;i<48;i++){
    load+=dot(texture(dots,vec2((float(i)+.5)/48.,v_uv.y)).rgb,Y);
  }
  load/=48.;
  float exposure=drive.x;
  float grain=noise(vec2(row,5.),n);
  float gain=.498+.068*grain+exposure*(.083-.17*load+.058*grain);
  float phase=.50+.042*noise(vec2(row,1.),n)+drive.y*.31*noise(vec2(row,9.),n);
  gain+=overload*(.054-.29*load);
  phase+=overload*(.15*grain+.18*(load-.16));
  color=vec4(gain,phase,load,1.);
}`;

// A narrower channel for the color differences. Record Y and IQ
// onto one voltage with four samples per subcarrier cycle.
export const COMPOSITE=common+`
uniform sampler2D dots,lines;
uniform float overload;
void main(){
  vec4 line=texture(lines,vec2(.5,v_uv.y));
  vec2 p=v_uv, dx=vec2(pitch.x,0.);
  vec4 sampleIn=texture(dots,p);
  vec3 mid=sampleIn.rgb;
  float stress=overload*(.45+.55*overload);
  float sag=stress*smoothstep(.07,.54,line.b);
  vec3 side=texture(dots,p-dx).rgb+texture(dots,p+dx).rgb;
  vec3 base=.6*mid+.2*side;
  float luma=dot(base,Y);
  luma+=.11*dot(mid-texture(dots,p-4.*dx).rgb,Y);
  vec2 q=p-(1.4+drive.x*2.1+drive.y*1.5+stress*(4.+8.*line.b))*dx;
  vec3 band=texture(dots,q).rgb*.24;
  band+=.22*(texture(dots,q-1.5*dx).rgb+texture(dots,q+1.5*dx).rgb);
  band+=.115*(texture(dots,q-3.4*dx).rgb+texture(dots,q+3.4*dx).rgb);
  band+=.045*(texture(dots,q-6.*dx).rgb+texture(dots,q+6.*dx).rgb);
  vec2 iq=vec2(dot(band,I),dot(band,Q));
  // Luma arrives before the delayed, bandwidth-limited color.
  // Large excursions eat into the available chroma headroom.
  iq*=1.+stress*.66-.49*sampleIn.a;
  float angle=(line.g-.5)*(1.92+stress*2.3)+.73*sampleIn.a;
  iq=mat2(cos(angle),sin(angle),-sin(angle),cos(angle))*iq;
  ivec2 ij=ivec2(gl_FragCoord.xy);
  float f=field();
  float burst=noise(gl_FragCoord.xy/vec2(23.,3.),floor(f/5.));
  float snow=noise(gl_FragCoord.xy,f)+.62*noise(gl_FragCoord.xy*vec2(.5,1.),f+117.);
  float drop=smoothstep(.31,.48,burst);
  float rf=drive.y*(.45+.55*drop)+stress*(.046+.31*drop);
  float v=luma+dot(iq,carrier(ij))*(1.27-.98*rf);
  v=mix(v,.18+.41*burst,rf);
  v+=snow*(.095+.038*drop+1.25*rf);
  // A finite composite rail clips the modulated voltage, which
  // then produces false color in the comb decoder, before phosphor.
  v+=stress*(.35+.24*sag)*snow;
  v=mix(v,clamp(v,-.21,1.16-.31*sag),stress);
  color=vec4(.25+.5*v,0.,0.,1.);
}`;

// Separate luminance and chroma using opposite carrier phases on
// adjacent lines. Unequal bandwidth leaves color in the moving snow.
export const DECODE=common+`
uniform sampler2D composite;
void main(){
  vec2 axis=carrier(ivec2(gl_FragCoord.xy));
  float luma=0.;
  vec2 iq=vec2(0.);
  for(int k=-3;k<=3;k++){
    vec2 p=v_uv+vec2(float(k)*pitch.x,0.);
    vec2 dy=vec2(0.,pitch.y);
    float v=texture(composite,p).r*2.-.5;
    float adjacent=texture(composite,p+dy).r+texture(composite,p-dy).r-.5;
    float w=float(4-abs(k))*.0625;
    luma+=w*(.64*v+.36*adjacent);
    // The first tap is -3, a quarter cycle ahead of the center.
    iq+=w*(v-adjacent)*vec2(-axis.y,axis.x);
    axis=vec2(-axis.y,axis.x);
  }
  vec3 rgb=(luma-.018)*1.075+vec3(.956*iq.x+.621*iq.y,-.272*iq.x-.647*iq.y,-1.106*iq.x+1.703*iq.y);
  color=vec4(max(rgb,0.),1.);
}`;

// The dots and the electrical signal have the same scan address. The
// high frequency part of the source drives local phosphor brightness.
// A color keyer folds hot contours. Regeneration only feeds back during
// that particular fault, never when the picture is at rest.
export const RECEIVE=common+`
uniform sampler2D dots,lines,decoded,previous;
uniform float dt, energy;
uniform sampler2D motion;
uniform vec3 bias, highlight;
uniform bool first;
void main(){
  vec4 line=texture(lines,vec2(.5,v_uv.y));
  vec2 p=v_uv;
  vec3 src=texture(dots,p).rgb;
  vec3 tv=texture(decoded,v_uv).rgb;
  float overload=drive.x, snow=drive.y, key=drive.z, echo=drive.w;
  float gain=line.r*2.;
  vec3 c=mix(src,tv,min(.94,.29+.28*overload+.44*snow+.042*key+.54*energy));
  // Cross-color on overdriven highlights bleeds into nearby dots.
  // The luminance and the positions of the dots stay local.
  vec2 dx=vec2(pitch.x*2.5,0.);
  c=mix(c,vec3(texture(dots,p+dx).r,c.g,texture(dots,p-dx).b),.39*overload);
  // Pigment and exposure develop locally as the signal changes.
  // Use the fluid as a brightness mask, never as a screen offset.
  vec3 flow=texture(motion,p).rgb-.5;
  float charge=dot(flow,vec3(.62,.59,.44));
  float hot=smoothstep(-.17,.23,charge);
  float mixLight=clamp(overload*1.48+echo*1.19+snow*.62,0.,1.);
  c*=mix(1.,.20+1.66*hot,mixLight);
  if(key>.006){
    // Key from broad areas of light rather than from single snow samples.
    float y=dot(texture(decoded,v_uv+pitch*2.).rgb+texture(decoded,v_uv-pitch*2.).rgb+tv,Y)/3.;
    // Key the changing shape of the current, with the live signal
    // modulating the edge of the cut the way noise trips a comparator.
    y=y*.56+.06+.59*flow.x+.48*flow.y+.34*flow.z;
    float a=smoothstep(.11,.15,y), b=smoothstep(.25,.31,y), f=smoothstep(.38,.43,y);
    vec3 plate=vec3(.021,.005,.046)+a*bias;
    plate=mix(plate,vec3(.032,.009,.075),b);
    plate=mix(plate,highlight,f);
    plate+=smoothstep(.51,.61,y)*vec3(.93,.62,.43);
    c=mix(c,plate*(.30+1.13*src),min(1.,key*1.29));
  }
  // Use the loaded line and the local pickup to open up the
  // deepest clipped highlights while retaining the dark intervals.
  c*=1.+energy*(-.42+1.14*hot);
  c=max(vec3(0.),c-energy*(.104+.065*line.b));
  c*=gain;
  c=max(c-.11*max(overload,snow),0.);
  c*=1.-.18*echo;

  if(!first){
    vec3 old=texture(previous,v_uv).rgb;
    float trail=echo*2.6+overload+energy*.51;
    vec3 decay=exp(-dt*vec3(251.,292.,232.)/(1.+3.2*trail));
    c=mix(c,old,decay)+min(.80,.38*overload+.74*echo)*smoothstep(.2,.54,old)*old*(1.-decay);
  }
  color=vec4(c,1.);
}`;
