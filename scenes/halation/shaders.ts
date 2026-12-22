// All colours are accumulated as light before the final lens response.
const common = `#version 300 es
precision highp float;
precision highp int;
uniform vec2 size, span, lamp, secondLamp;
uniform float time, travel, wind, focus, roll, zoom, drive;
uniform vec3 cam;
uniform vec4 sound, colour; // bass, onset, mids, air  /  prism, night, silver, swarm
uniform vec2 gels; // blue and green lamp intensities, mutually exclusive
uniform float tick, heat, flood, impact, hdr, ember;
uniform vec2 flareAt, poolAt;
uniform sampler2D foil, rays, prism, silver, spray;
#define PI 3.14159265
#define tau 6.28318531
#define warmth colour.x
#define night colour.y
#define sea colour.z
#define storm colour.w
#define low sound.x
#define beat sound.y
#define chord sound.z
#define air sound.w
float sat(float v) { return clamp(v,0.,1.); }
float sq(float v) { return v*v; }
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,s,-s,c);}
float rnd(vec2 p) {
  vec3 q=fract(p.xyx*vec3(.1031,.1030,.0973));
  q+=dot(q,q.yzx+33.33);
  return fract((q.x+q.y)*q.z);
}
vec3 spectrum(float f) {
  return .54+.46*cos(tau*(f+vec3(0.,.678,.345)));
}
vec3 lampLight(vec3 original,vec3 blue,vec3 green,vec2 cue){
  return original*(1.-cue.x-cue.y)+blue*cue.x+green*cue.y;
}
`;

export const screenVS = `#version 300 es
precision highp float;
out vec2 uv;
void main(){
  uv=vec2((gl_VertexID<<1)&2,gl_VertexID&2);
  gl_Position=vec4(uv*2.-1.,0.,1.);
}`;

export const airFS = common + `
in vec2 uv;
out vec4 frag;
float halo(vec2 p,vec2 radius){
  p/=radius; return 1./(1.+dot(p,p));
}
float noise(float x) {
  float i=floor(x),f=fract(x);
  return mix(rnd(vec2(i,11)),rnd(vec2(i+1.,11)),f*f*(3.-2.*f));
}
float hex(vec2 p){
  p=abs(p);return max(p.y,dot(p,vec2(.8660254,.5)));
}
// A chain of aperture reflections running across the lens, paired at each interface.
vec3 ghost(vec2 p,float offset,float s,float blur,vec3 tint){
  vec2 v=rot(roll*.3+.13)*(p+lamp*offset)/s;
  float d=hex(v);
  float g=1.-smoothstep(1.-blur,1.+blur,d);
  float edge=1.-smoothstep(0.,blur,abs(1.-d));
  return tint*(.56*g+.55*edge);
}
void main(){
  vec2 p=(uv-.5)*span;
  vec2 q=rot(-roll)*(p-lamp);
  vec2 v=rot(-roll)*(p-secondLamp);
  float r=length(q),t=time;
  float a=atan(q.y,q.x);
  float b=atan(v.y,v.x);
  float light=(1.-.98*night)*(1.-.983*sea)*(1.-.94*storm);
  // The backlight changes first. The flare and its reflection follow at
  // different levels, leaving warm and cool sources in the lens together.
  vec2 beams=gels*(2.-gels),reflected=gels*gels;
  // Near and far smoke follow the camera at different depths.
  vec2 w=rot(-roll)*p+cam.xy*.074;
  vec2 f=w*vec2(.46,.31)+vec2(.4,.56)+cam.xy*.015;
  vec3 haze=textureLod(foil,f,5.8).rgb;
  vec3 vapor=textureLod(spray,w*.38+vec2(.6,.7)+cam.xy*.047,5.25).rgb;
  vec3 oil=textureLod(prism,rot(.26)*w*.31+vec2(.24,.35)+cam.xy*.085,4.7).rgb;
  float fog=.39+.45*haze.r+.54*vapor.b+.18*oil.g;
  vec3 wine=vec3(.22,.012,.089), indigo=vec3(.002,.023,.145);
  vec3 tint=mix(indigo,wine,smoothstep(-.32,.34,-w.y+.15*sin(4.*w.x+t*.38)));
  vec3 c=tint*.55+haze*haze*(.12+.22*chord)*vec3(1.1,.7,.93);
  c+=vec3(.52,.028,.125)*halo(w+vec2(.06,.45),vec2(.84,.18));
  c+=vec3(.13,.033,.54)*halo(w-vec2(.38,.12),vec2(.61,.11));
  // Ribbons of reflected light skim the lower part of the frame.
  float warp=.016*sin(w.x*7.+t*1.1)+.034*sin(w.x*3.4-t*.6);
  float stripeY=w.y+warp+.012*(haze.r-vapor.g);
  float broken=noise(stripeY*39.+haze.g*1.2)*.44+noise(stripeY*151.+vapor.b*2.)*.28+.28;
  c*=.23*(.62+.45*broken);
  c+=vec3(.09,.011,.13)*pow(broken,3.)*haze;
  vec2 reflection=vec2(w.x+.24+.26*cos(.74*t),stripeY+.46+.078*sin(.67*t));
  vec3 honey=mix(vec3(1.14,.38,.19),vec3(.81,.96,.24),.5+.5*sin(t*.54));
  c+=honey*(.57+.73*chord)*halo(reflection,vec2(.27,.099))*(.19+broken)*haze.r;
  vec3 refraction=textureLod(foil,w*vec2(.67,.44)+vec2(.49+.14*sin(t*.51),.52+.04*cos(t*.73)),4.05).rgb;
  c+=(.18+.13*low)*pow(refraction,vec3(3.3))*(.3+1.4*broken);
  c+=vec3(.16,.32,.35)*halo(reflection-vec2(.085,.045),vec2(.66,.015))*broken;
  c=mix(c,vec3(.029,.013,.015)+.04*vapor, warmth);
  c=mix(c,vec3(.004,.003,.009)+oil*oil*.085,night);
  c=mix(c,vec3(.003,.033,.027)+vapor*vec3(.025,.058,.04),sea);
  c=mix(c,vec3(.004,.005,.009)+.027*vapor*vapor,storm);
  // Fan of beams through haze. The narrow ribbons break up near the source.
  float theta=a+.17*sin(.7*t)+roll;
  float line=sin(theta)*r;
  float ribbons=.3+.52*noise(line*41.+r*1.5+oil.g)+.4*noise(line*151.+vapor.g);
  float beam=halo(vec2(q.x,line),vec2(.82,.029+.066*r));
  vec3 blue=lampLight(mix(vec3(.025,1.32,2.36),vec3(1.2,.48,.16),warmth),
                      vec3(.045,.89,3.15),vec3(.035,2.28,.55),beams);
  vec3 rose=lampLight(vec3(1.2,.138,.44),vec3(.4,.09,1.63),vec3(.69,1.04,.08),gels);
  vec3 backlight=blue*beam*ribbons;
  backlight+=rose*halo(rot(-.24+.16*sin(t*.46))*q, vec2(.65,.039))*ribbons;
  backlight+=vec3(.57,.1,.83)*halo(rot(.16+.18*cos(t*.41))*q,vec2(.52,.022));
  float blades=cos(13.*a+.91*sin(3.*a+t*.61)+wind*.8);
  float cuts=pow(.5+.5*blades,10.);
  vec3 hues=spectrum(1.6*sin(a*4.+t*.23)+.67*t*.063+.13*r);
  vec3 diffraction=(.025+hues*hues*2.7)*cuts*exp(-r*2.7)*fog;
  vec2 rayUV=rot(.3*sin(t*.7))*q*vec2(.82,.66)+vec2(.46,.705);
  vec3 lens=textureLod(rays,rayUV,3.6+.6*cos(t*.84)).rgb;
  vec3 transmission=lampLight(vec3(1.),vec3(.12,.97,1.87),vec3(.29,1.31,.74),beams);
  backlight=mix(backlight,(diffraction+1.46*lens*lens*lens)*transmission, .86*warmth);
  backlight+=diffraction*(.09+.08*beat);
  float fine=pow(abs(cos(a*3.+.07)),74.)*(.21+noise(a*53.))+.5*pow(abs(cos(a*7.+.64)),240.);
  vec3 source=lampLight(mix(vec3(.34,.99,1.64),vec3(1.46,.87,.43),warmth),
                        vec3(.08,.48,2.65),vec3(.095,1.59,.55),beams);
  float power=(.75+.41*low+.31*beat+.17*chord)*drive;
  c+=((backlight*(.62+chord*.28)+source*fine*exp(-r*6.))*fog
      +source*(5.3*halo(q,vec2(.049,.043))+1.24*halo(q,vec2(.114,.086)))
      +vec3(.7,.66,1.)*halo(q,vec2(.41,.005)))*power*light;
  vec3 band=mix(rose,vec3(.23,1.,.58),.5+.5*sin(.56*t-.8));
  vec2 stripe=rot(sin(t*.35)*.22)*v;
  vec3 wash=band*(.58*halo(stripe,vec2(.73,.035))+.29*halo(stripe,vec2(.61,.12)));
  wash+=mix(vec3(1.,.87,.5),vec3(.88,.67,1.),warmth)*(
    2.6*halo(v,vec2(.052,.022))+.18*pow(abs(cos(b*4.+t*.3)),74.)*exp(-length(v)*4.));
  c+=wash*power*light*(.82-.44*warmth);
  c+=blue*halo(rot(.06*sin(t*.72))*q-vec2(.0,.06),vec2(.62,.007))*.25*light*ribbons;
  c*=mix(1.,.93,light*(1.-warmth));
  c+=lampLight(vec3(.97,.92,1.3),vec3(.3,.93,2.4),vec3(.2,1.52,.52),beams)
     *(1.26+low)*night*halo(q,vec2(.051));
  c+=lampLight(vec3(.64,.72,.55),vec3(.09,.48,1.4),vec3(.14,.97,.29),beams)
     *sea*.46*halo(q,vec2(.085));
  c+=storm*lampLight(vec3(.36,.12,.56),vec3(.09,.24,.96),vec3(.05,.53,.31),beams)
     *halo(v,vec2(.11,.094))*power;
  // Pale, refracted, offset shapes move opposite the key light.
  vec3 ghosts=ghost(p,.75,.118,.24,vec3(.6,.08,.29))
    +ghost(p,.67,.098,.35,vec3(.11,.4,.35))
    +ghost(p,1.13,.043,.16,vec3(1.,.69,.35))
    +ghost(p,1.23,.06,.29,vec3(.18,.49,.4))
    +ghost(p,-.24,.025,.28,vec3(.76,.82,.41))
    +ghost(p,1.74,.173,.47,vec3(.135,.042,.17));
  c+=ghosts*(.21+warmth*.72)*power*light;
  // An arc lamp sweeping through the pupil, with a hot core, a double
  // reflection in the front element and a fan of light through fingerprints.
  vec2 sun=flareAt+.22*lamp+.049*vec2(cos(wind*1.56),sin(wind*1.2));
  vec2 s=rot(roll*.83-.15)*(p-sun);
  float angle=atan(s.y,s.x);
  vec3 corona=lampLight(vec3(1.78,.85,.26),vec3(.028,.66,3.6),vec3(.034,1.61,.65),gels);
  float ray=noise(angle*43.+sin(t*1.38)*2.);
  float filament=pow(abs(cos(4.*angle+.3+roll)),95.);
  vec3 bulb=lampLight(vec3(1.,.93,.67),vec3(.39,1.06,1.92),vec3(.66,1.2,1.01),gels)
    *(16.*halo(s,vec2(.032,.046))+4.2*halo(s,vec2(.113,.093)));
  bulb+=corona*halo(s,vec2(.38,.22))*(.55+ray*.67+filament*1.1);
  bulb+=lampLight(vec3(1.4,.44,.16),vec3(.12,1.29,2.45),vec3(.24,1.48,.36),beams)
    *halo(s,vec2(.84,.023))*ribbons;
  bulb+=hues*halo(s,vec2(.012,.4));
  // An almost white filament on attack. As it cools, light scatters
  // through a much wider volume, with the longest tail in the red channel.
  float opening=.91+.17*sin(t*.89+sun.x*4.);
  c+=bulb*heat*flood*opening;
  vec2 trail=rot(roll*.55)*(p-poolAt-.22*lamp+.09*vec2(0.,1.-ember));
  float hot=sat(flood*2.3);
  float tail=ember*(1.-.63*hot);
  vec3 copper=mix(vec3(1.28,.138,.019),vec3(1.5,.53+.22*sin(9.*poolAt.x),.10),sat(ember));
  vec3 glow=lampLight(copper,vec3(.025,.22+.37*ember,2.14),vec3(.025,1.12,.26+.32*ember),gels);
  float spread=1.-sat(ember);
  float pool=halo(trail,vec2(.34,.139)+vec2(.41,.27)*spread);
  float spill=halo(trail+vec2(0.,.14),vec2(.73,.17+.19*spread));
  c+=heat*tail*glow*(.48*pool+.22*spill)*fog;
  c+=heat*flood*ghosts*(.52+.81*low);
  c+=light*heat*(power*.41+.77*beat)*(.6*source*halo(q,vec2(.18,.048))+
      .26*blue*beam*ribbons+.42*ghosts);
  // A streak of stray light enters at the gate, offset from the lamp.
  vec2 gate=rot(.07+.24*sin(t*.46))*p;
  float edge=gate.x+.83*cos(t*.93+1.28)+.047*sin(gate.y*7.+wind)+.06*(vapor.r-.4);
  vec3 fringe=lampLight(vec3(1.76,.126,.023),vec3(.17,.075,2.06),vec3(.022,1.07,.53),reflected);
  vec3 leak=fringe*halo(vec2(edge,gate.y-.33),vec2(.21,.64));
  leak+=lampLight(vec3(1.85,.69,.16),vec3(.075,.76,2.84),vec3(.034,1.54,.29),gels)
    *halo(vec2(edge+.05,gate.y-.38),vec2(.118,.53));
  leak+=lampLight(vec3(1.73,1.39,.81),vec3(.69,1.51,2.28),vec3(.96,1.85,.66),gels)
    *halo(vec2(edge+.08,gate.y-.41),vec2(.07,.49));
  float sweep=.5+.5*sin(t*1.74+.8*sin(t*.46));
  c+=heat*leak*(.008+.061*light*sweep*sweep+flood*(.34+.71*sq(sweep))+.14*tail)*fog;
  c+=heat*flood*lampLight(vec3(1.,.39,.084),vec3(.15,.37,1.8),vec3(.06,.88,.46),reflected)
    *halo(w+vec2(.16,.56),vec2(.76,.28))*ribbons;
  frag=vec4(c*hdr,1.);
}`;

// A progressively wider cone of scatter. Resampling each level in two
// dimensions prevents a single pin light from sparkling at mip boundaries.
export const softenFS = common + `
in vec2 uv;
uniform sampler2D src;
uniform vec2 stepUV;
out vec4 frag;
void main(){
  vec2 a=stepUV*vec2(1.,1.);
  vec2 b=stepUV*vec2(1.,-1.);
  vec3 c=texture(src,uv).rgb*.25;
  c+=.125*(texture(src,uv+a).rgb+texture(src,uv-a).rgb+texture(src,uv+b).rgb+texture(src,uv-b).rgb);
  c+=.0625*(texture(src,uv+a+b).rgb+texture(src,uv+a-b).rgb+texture(src,uv-a+b).rgb+texture(src,uv-a-b).rgb);
  frag=vec4(c,1.);
}`;

export const filmFS = common + `
in vec2 uv;
uniform sampler2D src, l1,l2,l3,l4,l5,l6;
uniform float exposure;
out vec4 frag;
void main(){
  vec2 p=(uv-.5)*span;
  float r=length(p);
  vec2 x=uv+(uv-.5)*(.014*r*r-.0035+.021*heat*r*r);
  float fringe=.0017+.0018*low+.0022*beat+.0012*air+heat*(.0036+.005*flood);
  vec2 shift=(p-.48*lamp)*fringe/span;
  vec3 sharp=vec3(texture(src,x+shift).r,texture(src,x).g,texture(src,x-shift).b);
  vec3 soft=vec3(texture(l1,x+shift*1.3).r,texture(l1,x).g,texture(l1,x-shift*1.3).b);
  vec3 c=mix(sharp,soft,.31+.17*beat+.28*heat);
  // Radial shutter drag is most apparent at the edge of the frame.
  vec2 delta=(uv-.5)*(.005+.013*low+.046*beat+heat*(.014+.04*flood));
  vec3 tail=texture(l1,x-delta*.25).rgb+texture(l1,x-delta*.5).rgb
           +texture(l1,x-delta*.75).rgb+texture(l1,x-delta).rgb;
  c=mix(c,tail*.25,(.18+.38*beat)*(1.-storm*.62));
  vec3 near=texture(l2,x).rgb;
  vec3 mid=texture(l3,x).rgb;
  vec3 far=texture(l4,x).rgb;
  vec3 veil=texture(l5,x).rgb*.55+texture(l6,x).rgb*.45;
  vec3 bloom=near*.18+mid*.14+far*.105+veil*.11;
  // The broad red scatter is strongest around clipped highlights.
  vec3 bleed=max(mid+far+veil*.5-.53,vec3(0.))*.11*vec3(1.,.32,.21);
  c=(.85*c+(bloom+bleed)*(.69+.17*low+.17*beat))/hdr;
  // Red and gold re-exposure of the film emulsion around hot whites.
  vec3 white=vec3(.265,.64,.095);
  float hit=dot(white,(near*.36+mid*.31+far*.23+veil*.1)/hdr);
  float flare=dot(white,(far*.42+veil*.58)/hdr);
  vec3 scatter=vec3(1.25,.28,.095)*max(.0,hit-.32)*.48+
               vec3(1.,.68,.34)*max(.0,flare-.45)*.34;
  vec3 fuzz=(near*.24+mid*.17+far*.14+veil*.12)/hdr;
  c+=heat*(scatter+.61*fuzz+flood*fuzz*.56);
  c+=heat*ember*vec3(.18,.048,.012)*min(1.2,flare);
  c*=exposure*(1.16-.58*r*r);
  c=max(vec3(0.),c-.012-heat*.031);
  vec3 film=1.-exp(-c*1.17);
  film=mix(vec3(dot(film,vec3(.24,.61,.15))),film,1.31-.27*storm-.18*sea);
  film=pow(max(film,0.),vec3(.73,.74,.68)+heat*vec3(.069,.1,.044));
  film+=vec3(.023,.019,.032);
  frag=vec4(film,1.);
}`;

// Instanced, camera-facing bounding boxes. Positions are shared by the foil,
// its diffraction spikes and the halo reflected in a defocussed lens.
export const fieldVS = common + `
layout(location=0) in float depthOrder;
out vec2 coord;
flat out vec4 optics, material, framing;
flat out vec3 pigment;
flat out vec2 trails;
uniform float kind;
const vec2 vertices[6]=vec2[6](vec2(-1,-1),vec2(1,-1),vec2(1,1),vec2(-1,-1),vec2(1,1),vec2(-1,1));
vec4 random4(uint seed){
  uvec4 h=seed*1664525u+uvec4(1013904223u,3266489917u,7613931u,1315423911u);
  h=(h^(h>>16u))*2246822519u;
  h=(h^(h>>13u))*3266489917u;
  return vec4(h^(h>>16u))*(1./4294967296.);
}
void main(){
  bool foilStar=kind<1.5;
  uint id=foilStar ? uint(depthOrder) : uint(gl_InstanceID);
  bool dust=kind>2.5;
  vec4 u=random4(id+41u), w=random4(id+88393u), v=random4(id+3212u);
  float t=time;
  // Most stars move freely. The rest turn in strings with a common pivot.
  float layer=mod(13.*u.z-travel,13.);
  float z=layer+.27;
  float fade=smoothstep(.32,1.38,z)*(1.-smoothstep(10.,13.24,z));
  vec2 world=(u.xy-.5)*vec2(15.6,12.4);
  float j=0.;
  vec2 curve=vec2(0.);
  if(foilStar && id>=400u){
    vec4 center=random4(id/9u+9182u);
    j=float(id%9u);
    z=mod(13.*center.z+.069*j-travel,13.)+.27;
    float theta=t*.56+center.w*16.+j*.34;
    world=(center.xy-.5)*vec2(13.,10.)+vec2(.38*sin(theta),(.54*j-2.)+.11*cos(theta));
    fade=smoothstep(.42,1.4,z)*(1.-smoothstep(10.,13.24,z));
  } else if(!foilStar && id>=2500u){
    // Thin curled lengths of glass and tinsel. The field is dense near
    // the fold of each loop, with individual points at varying depths.
    vec4 pivot=random4(id/85u+8366u);
    float k=float(id%85u)/85.-.5;
    float angle=wind*.31+pivot.w*29.+k*3.7;
    float spread=.14+sq(u.w)*.35;
    float radius=1.6*pivot.x+.35;
    vec3 offset=vec3(sin(angle),cos(angle),sin(2.*angle+.19*wind))*radius;
    curve=vec2(cos(angle),-sin(angle));
    world=(pivot.xy-.5)*vec2(13.,9.7)+offset.xy+spread*(u.xy-.5);
    world.y+=k*3.2;
    z=mod(13.*pivot.z+offset.z+spread*(u.z-.5)-travel,13.)+.27;
    fade=smoothstep(.37,1.4,z)*(1.-smoothstep(10.,13.24,z));
  }
  float spin=wind*(.19+.61*v.y)+65.*w.y;
  float angle=sign(v.z-.48)*spin+.54*sin(t*.73+u.x*14.)+roll;
  float flutter=sin(spin*1.13+v.x*24.)*.81+.19*cos(spin*2.+w.x*52.);
  world+=vec2(.22*sin(.71*wind+world.y),.25*cos(.42*wind+world.x));
  if(foilStar)world+=vec2(.26*cos(spin),.26*sin(spin*.76));
  float lens=zoom/z;
  vec2 center=rot(roll)*(world-cam.xy)*lens+cam.z*vec2(.81,-.46);
  float dof=abs(lens-zoom/focus);
  float blur=.0011+dof*(.033+.044*night+.018*warmth);
  float radius=(.093+.171*w.z*w.z+.092*w.x)*lens*(1.+.18*heat);
  float d=length(lamp-center), d2=length(secondLamp-center);
  float shine=pow(sat(.53+.47*cos(spin*2.76+7.*u.y+2.*d)),9.);
  float light=.32+.19*chord+.17*low+.15*beat;
  shine*=.68+.93*tick+.69*air;
  vec3 tint=spectrum(u.x*.68+w.y*1.7+flutter*.14+wind*.023);
  tint=mix(tint,vec3(1.,.84,.63),.52+.24*w.y);
  tint=mix(tint,vec3(.9,.94,1.),sea*.92);
  vec2 trail=(center*impact+rot(roll)*vec2(.009*sin(t*.7),.003*cos(t*.74))*lens);
  trail+=vec2(-center.y,center.x)*(.003*cos(time*.68)+.006*beat);
  if(foilStar)trail+=lens*vec2(-.008*cos(t*.51),.008*sin(t*.58))+center*lens*(.01+.022*beat);
  float energy=0.;
  float side=1.22;
  if(foilStar){
    radius*=1.-.34*sea;
    float bounce=1./(1.+d*d*12.)+.6/(1.+d2*d2*20.);
    energy=light*(.56+1.41*bounce)+shine*(.69+.73*bounce)*1.0;
    energy*=1.+.38*night;
    fade*=1.-.98*sea;
    fade*=1.-.91*storm;
    fade*=1.-.77*warmth;
    fade*=1.-night*smoothstep(2.9,7.6,z);
    fade*=1.-.77*smoothstep(6.3,11.,z);
    fade*=1.-.89*smoothstep(.69,.89,w.w);
    if(kind>.5){
      energy=pow(sat(shine),2.)*fade*1.5;
      radius=.19*radius+.0021;
      center+=rot(angle)*vec2(.5,-.43)*radius*3.2;
      side=7.;
    }
  } else {
    float big=sq(sq(w.x));
    float path=1./(1.+sq((center.x-lamp.x+center.y*.22)*5.5));
    float flash=pow(.5+.5*cos(18.*u.w+wind*(1.4+u.w*1.5)+world.y*1.9),12.);
    float sparks=.03+flash*(.84+air*1.34+tick*1.65);
    energy=light*(.39+4.8*sparks)*(.22+1.65*path);
    float water=sea*path*(.08+flash*1.43);
    float sprayLight=storm*(.26+.44*flash+.75*tick+.52*path);
    energy*=.093+sprayLight*1.28+water;
    energy*=1.-night*.67;
    if(id>=2500u)energy*=.085+1.21*storm+.31*sea;
    radius=(.0048+.034*big)*lens+.00052;
    blur*=(.45+v.w*.5)*(1.-.41*storm);
    if(dust){
      radius=.00029+.0018*big;
      energy*=.36+storm*1.47+sea*.3;
      blur*=.085;
      trail+=curve*(.001+v.z*.009)*storm;
    }else{
      radius*=1.+sea*path*.38;
      radius+=.0022*flash;
      trail+=curve*storm*.005;
    }
    tint=mix(sq(tint.r)*vec3(1.,.16,.04)+tint.g*vec3(.01,.55,.09)+tint.b*vec3(.12,.41,1.),
          vec3(1.,.94,.73), sea*.88);
    tint=mix(tint, pow(spectrum(3.*w.z+flutter*.04),vec3(1.8)),storm*.88);
    energy*=fade;
    side=dust?2.:7.;
  }
  // Discard off-frustum instances before any texture fetch.
  float extent=radius*side+1.72*blur+length(trail);
  if(fade<.001||energy<.004||any(greaterThan(abs(center),.5*span+extent))){
    gl_Position=vec4(-2.,-2.,0,1);return;
  }
  vec2 delta=vertices[gl_VertexID]*extent;
  gl_Position=vec4((center+delta)*2./span,0.,1.);
  coord=delta/radius;
  trails=trail/radius;
  framing=vec4(center,z,radius);
  optics=vec4(blur/radius,angle,flutter,fade);
  material=vec4(energy,w.z,u.w,spin);
  // The facet facing the key catches the gel, while the other lamp can
  // still give a rotating piece a gold edge.
  float facing=sat(.54+.42*flutter+.36*(d2-d));
  vec3 glint=lampLight(vec3(1.),vec3(.12,.71,1.94),vec3(.19,1.51,.61),gels*facing);
  pigment=tint*glint;
}`;

export const fieldFS = common + `
in vec2 coord;
flat in vec4 optics, material, framing;
flat in vec3 pigment;
flat in vec2 trails;
out vec4 frag;
uniform float kind;
float hex(vec2 p){
  p=abs(p);return max(p.y,dot(p,vec2(.8660254,.5)));
}
float aperture(vec2 q,float hollow) {
  // Closest distance to the edge of a single folded point.
  float a=abs(mod(atan(q.x,q.y)+PI*.2,.4*PI)-PI*.2);
  vec2 p=length(q)*vec2(sin(a),cos(a))-vec2(0.,.94);
  vec2 e=vec2(.58778525,.80901699)*hollow-vec2(0.,.94);
  vec2 n=p-e*clamp(dot(p,e)/dot(e,e),0.,1.);
  return length(n)*sign(e.x*p.y-e.y*p.x)-.048;
}
void main(){
  float blur=optics.x;
  float spin=material.w;
  float power=material.x;
  float velocity=length(trails);
  vec3 c;
  if(kind<.5){
    float tilt=.14+.86*abs(optics.z);
    mat2 R=rot(-optics.y);
    vec2 p=R*coord;
    vec2 dir=vec2(cos(spin*.66),sin(spin*.66));
    p+=dir*dot(p,dir)*(1./tilt-1.);
    // Defocus erases the silhouette from the tips inward, then turns each
    // specular reflection into an image of the aperture.
    float defocus=blur+.04+velocity*.11;
    float cone=smoothstep(.24,1.3,defocus);
    vec2 edge=mix(p,R*coord,cone);
    float hollow=mix(.41+.12*material.z,.68,cone);
    float d=aperture(edge,hollow);
    vec2 shutter=R*trails;
    shutter+=dir*dot(shutter,dir)*(1./tilt-1.)*(1.-cone);
    float softness=defocus*(.86+.17/tilt);
    float mask=1.-smoothstep(-softness,softness,d);
    mask=.44*mask+.28*(1.-smoothstep(-softness,softness,aperture(edge-shutter*.34,hollow)))+
                   .28*(1.-smoothstep(-softness,softness,aperture(edge+shutter*.34,hollow)));
    float disk=1.-smoothstep(blur*.45,blur*1.45+.57,length(coord));
    mask=mix(mask,disk,smoothstep(.65,1.92,defocus));
    mask*=1.-smoothstep(.97+.77*blur+.36*velocity,1.17+1.5*blur+.95*velocity,length(coord));
    if(mask<.001)discard;
    float angle=atan(p.x,p.y);
    float facet=abs(sin(2.5*angle));
    float rim=exp(-abs(d+.072)*23.)*(1.-cone)*(1.-night*.83);
    float bend=.15*facet*length(p)+.044*sin(dot(p,vec2(5.,3.))+spin*2.);
    bend+=.017*sin(dot(p,vec2(3.,-28.))+spin)+.011*cos(p.y*36.+p.x*15.);
    vec2 n=vec2(.73*optics.z,.47*sin(spin))+.21*framing.xy+.14*p;
    n+=dir*bend+rim*.36*normalize(p+vec2(.0001));
    float lod=clamp(1.5+defocus*6.7,1.5,7.);
    vec3 film=textureLod(foil,n*.73+vec2(.38,.65),lod).rgb;
    vec3 reflection=textureLod(prism,vec2(.43,.56)+n*.49,lod-.7).rgb;
    vec3 glassRef=textureLod(spray,n*.53,lod-.9).rgb;
    vec3 specular=film*film+reflection*reflection*1.6+glassRef*glassRef*.83;
    vec3 iridescence=spectrum(n.x-n.y+rim*.24+material.y+.13*facet);
    iridescence=mix(iridescence,spectrum(dot(coord,dir)*.24+material.z*2.1),cone);
    specular=mix(specular,pigment,cone);
    c=(specular+.068)*(.51+.62*pigment+.32*iridescence);
    c+=rim*(.31+1.12*iridescence)+.17*pow(facet,9.)*pigment;
    c*=power*(1.36+.63*heat);
    // Spectral spreading when the point catches direct light.
    c+=pow(max(.0,power-.8),1.48)*(.33+pigment*.35);
    c+=vec3(.027,.009,.03);
    c=mix(c,c*(.6+iridescence*.85),.56*night);
    float alpha=mask*optics.a*mix(.84,1.,sat(power));
    c*=1./(1.+.39*sq(blur));
    frag=vec4(c*alpha*hdr,alpha);
  }else{
    vec2 v=coord;
    float smudge=clamp(dot(v,trails)/(.001+dot(trails,trails)),-.5,.5);
    v-=trails*smudge;
    float r=length(v);
    float width=1.+blur;
    float d=mix(r,hex(rot(roll+.3)*v),.44)/width;
    float core=1.-smoothstep(.42,1.16,d);
    float rim=exp(-sq((d-.83)*7.));
    float weight=1./((1.+.26*sq(blur))*(1.+.31*velocity/width));
    float shine=0.;
    if(kind<2.5){
      vec2 p=rot(.27+roll+.065*framing.x)*v;
      float a=atan(p.y,p.x);
      float blades=abs(sin(3.*a))*r;
      shine=exp(-blades/(.21+blur*.27)-.45*r)*1.38/(1.+blur);
      shine+=.17*exp(-.55*r);
    }
    vec3 tint=mix(pigment,vec3(1.,.9,.71),.34*sat(power)*(1.-storm*.55));
    c=weight*power*(tint*(core+.31*rim)+shine*((.46+.85*tint)*mix(1.,.21,storm)));
    frag=vec4(hdr*c,0.);
  }
}`;

// NTSC active picture at 4fsc. Only the field and subcarrier clocks run
// independently of the picture. All persistence belongs to the pickup.
const deck = common + `
in vec2 uv;
out vec4 frag;
uniform highp sampler2D plate, previous, pickup, colourTrack, frequency, composite, decoded;
uniform float counter, elapsed, hasPast;
const vec3 Y=vec3(.299,.587,.114);
const vec3 I=vec3(.596,-.274,-.322);
const vec3 Q=vec3(.211,-.523,.312);
const float sampleMHz=14.3181818;
const float radiansPerY=tau*(4.4-3.4)*100./(140.*sampleMHz);
const float underStep=tau*40.*4./910.; // 40 cycles per full line, colour stored at fsc
const float neutral=128./255.;
vec2 carrier(float x,float y,float tick){
  float a=mod(x+2.*y+2.*tick,4.)*PI*.5;
  return vec2(cos(a),sin(a));
}
vec2 product(vec2 a,vec2 b){return vec2(a.x*b.x-a.y*b.y,a.y*b.x+a.x*b.y);}
vec2 conj(vec2 v){return vec2(v.x,-v.y);}
vec2 oscillator(float a){return vec2(cos(a),sin(a));}
`;

// A bright patch deposits charge locally. The two fields sample the
// changing exposure at different times. Readout never transports charge
// to a neighbour, so a constant image is a fixed point.
export const echoFS =deck+`
void main(){
  vec2 px=1./vec2(textureSize(previous,0));
  vec2 dx=vec2(px.x,0.),dy=vec2(0.,px.y);
  vec3 c=texture(plate,uv).rgb*.3;
  c+=.16*(texture(plate,uv+dx*.78).rgb+texture(plate,uv-dx*.78).rgb);
  c+=.13*(texture(plate,uv+dy*.88).rgb+texture(plate,uv-dy*.88).rgb);
  c+=.06*(texture(plate,uv+dx*1.86).rgb+texture(plate,uv-dx*1.86).rgb);
  vec3 last=texelFetch(previous,ivec2(gl_FragCoord.xy),0).rgb;
  float white=smoothstep(.37,.95,dot(last,Y));
  vec3 delay=vec3(.099,.066,.046)+white*vec3(.083,.08,.073);
  delay+=ember*vec3(.112,.034,.002);
  float early=mod(floor(gl_FragCoord.y)+floor(counter*59.94),2.);
  float readLag=early*min(.5,.00834/max(elapsed,.001));
  vec3 lag=mix(exp(-elapsed/delay),vec3(readLag),step(last,c));
  frag=vec4(mix(c,last,lag*hasPast),1.);
}`;

// Record the luma FM phase increments relative to the mid-grey carrier.
// Sync (-40 IRE) and white (+100 IRE) correspond to 3.4 and 4.4 MHz.
// The luma aperture precedes pre-emphasis and the overmodulation limit.
export const fmFS =deck+`
float level(vec2 p){return dot(texture(pickup,p).rgb,Y);}
void main(){
  vec2 dx=vec2(1./float(textureSize(pickup,0).x),0.);
  float left=level(uv-dx);
  float y=.5*level(uv)+.25*(left+level(uv+dx));
  float past=.5*level(uv-2.*dx)+.25*(left+level(uv-3.*dx));
  float deviation=clamp(y+.30*(y-past),-.12,1.12)-.5;
  vec2 stepIQ=oscillator(radiansPerY*deviation);
  // Split the two components into byte pairs. Even an 8-bit target
  // preserves the small phase changes near black.
  vec2 pair=(.5+.5*stepIQ)*255.;
  frag=vec4(floor(pair)/255.,fract(pair));
}`;

// Down-convert chroma to 40fH. The two channels store real tape voltages
// one line apart with a quarter-turn phase shift. Keep the rows together
// for the delay-line decoder. Limit chroma before subsampling horizontally.
export const chromaFS =deck+`
void main(){
  vec2 d=1./vec2(textureSize(pickup,0));
  vec3 now=vec3(0.),prior=vec3(0.);
  float norm=0.;
  for(int i=-4;i<=4;++i){
    float k=exp(-.22*float(i*i));
    vec2 p=uv+vec2(1.94*float(i)*d.x,0.);
    now+=texture(pickup,p).rgb*k;
    prior+=texture(pickup,p+vec2(0.,d.y)).rgb*k;
    norm+=k;
  }
  float phase=floor(gl_FragCoord.x)*underStep+mod(-floor(gl_FragCoord.y),4.)*PI*.5;
  vec2 a=oscillator(phase);
  vec2 voltage=vec2(dot(now,I*a.x+Q*a.y),dot(prior,I*a.y-Q*a.x))/norm;
  frag=vec4(neutral+.73*voltage,0.,1.);
}`;

export const compositeFS =deck+`
vec2 increment(ivec2 p,int offset){
  p.x=clamp(p.x+offset,0,textureSize(frequency,0).x-1);
  vec4 pair=texelFetch(frequency,p,0);
  return 2.*(pair.rg+pair.ba/255.)-1.;
}
// Reconstruct the local analytic wave around the interval (n-1,n).
// Absolute phase cancels at the discriminator. Filter the actual wave
// before taking phase differences, so head bandwidth acts before limiting.
float demod(vec2 left,vec2 centre,vec2 right){
  vec2 before=vec2(.56,0.)+.22*(conj(left)+centre);
  vec2 after=vec2(.22,0.)+product(centre,vec2(.56,0.)+.22*right);
  vec2 beatIQ=product(conj(before),after);
  return .5+atan(beatIQ.y,beatIQ.x)/radiansPerY;
}
vec2 recoverColour(ivec2 p){
  // A fixed group delay between the Y and C filters gives coloured edges
  // their tail. Reconstruct at the luma clock, compensating each tap's phase.
  float x=(float(p.x)+.5-3.4)*.25-.5;
  int start=int(floor(x))-3;
  vec2 axis=oscillator(float(start)*underStep+mod(-float(p.y),4.)*PI*.5);
  vec2 stepIQ=oscillator(underStep);
  vec2 sum=vec2(0.);
  float weight=0.;
  for(int i=0;i<8;i++){
    int j=start+i;
    if(j>=0 && j<textureSize(colourTrack,0).x){
      vec2 volts=(texelFetch(colourTrack,ivec2(j,p.y),0).rg-neutral)/.73;
      float k=exp(-.61*sq(float(j)-x));
      sum+=k*(axis*volts.x+vec2(axis.y,-axis.x)*volts.y);
      weight+=k;
    }
    axis=product(axis,stepIQ);
  }
  return sum/weight;
}
void main(){
  ivec2 p=ivec2(gl_FragCoord.xy);
  vec2 a=increment(p,1),b=increment(p,0),c=increment(p,-1),d=increment(p,-2);
  vec2 e=increment(p,-3),f=increment(p,-4),g=increment(p,-5);
  // The first three terms of the matching de-emphasis filter, unity DC.
  float luma=.76923*demod(c,b,a)+.17752*demod(e,d,c)+.05325*demod(g,f,e);
  vec2 iq=1.27*recoverColour(p);
  float n=mod(floor(counter*29.97),1024.);
  float voltage=luma+dot(carrier(float(p.x),float(p.y),n),iq);
  frag=vec4(.25+.5*voltage,0.,0.,1.);
}`;

// Recover Y and quadrature colour from the same recorded waveform. A short
// comb filter leaves some moving edge colour and a little luma in the chroma.
export const decodeFS =deck+`
void main(){
  float n=mod(floor(counter*29.97),1024.);
  vec2 pos=floor(gl_FragCoord.xy);
  vec2 pixel=1./vec2(textureSize(composite,0));
  vec2 dy=vec2(0.,pixel.y);
  float luma=0.;
  vec2 iq=vec2(0.);
  vec2 axis=carrier(pos.x,pos.y,n);
  for(int k=-4;k<=4;++k){
    vec2 spot=uv+vec2(pixel.x*float(k),0.);
    float v=texture(composite,spot).r*2.-.5;
    float adj=texture(composite,spot+dy).r+texture(composite,spot-dy).r-.5;
    float y=.59*v+.41*adj;
    float modulated=(v-adj)*.5;
    float wk=float(4-abs(k))*.0625;
    luma+=wk*y;
    iq+=2.*wk*modulated*axis;
    axis=vec2(-axis.y,axis.x);
  }
  vec3 delta=vec3(.956*iq.x+.621*iq.y,-.272*iq.x-.647*iq.y,-1.106*iq.x+1.703*iq.y);
  vec3 c=(luma-.035)*1.094+delta;
  c=max(c,0.);
  c=min(c,.86)+.15*(1.-exp(-max(c-.86,0.)*7.75));
  c=mix(vec3(.026,.019,.033),vec3(1.,.997,.983),c);
  frag=vec4(c,1.);
}`;

export const tapeFS =deck+`
void main(){
  vec2 dx=vec2(1./float(textureSize(decoded,0).x),0.);
  vec2 dy=vec2(0.,.58/480.);
  vec3 c=texture(decoded,uv).rgb*.56;
  c+=.14*(texture(decoded,uv-dy).rgb+texture(decoded,uv+dy).rgb);
  c+=.08*(texture(decoded,uv-dx).rgb+texture(decoded,uv+dx).rgb);
  frag=vec4(mix(texture(plate,uv).rgb,c,smoothstep(.0,.93,heat)),1.);
}`;
