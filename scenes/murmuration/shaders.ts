/* A wing leaves pigment only where it meets the air. */
export const VERT = `#version 300 es
precision highp float;
layout(location=0) in vec3 rest;
layout(location=1) in vec4 plumage;
layout(location=2) in vec4 centre;   // screen xy, camera distance, light
layout(location=3) in vec4 pose;     // yaw, pitch, bank, wing phase
layout(location=4) in vec4 traits;   // pigment, amplitude, heading, individual seed
layout(location=5) in vec4 previous; // shutter-open position, phase
uniform float aspect,slash,drawing;
out vec4 feather;

out vec4 tint;
out vec2 motion;

vec2 turn(float a, vec2 p) {
  float c = cos(a), s = sin(a);
  return mat2(c,s,-s,c)*p;
}
vec3 orient(vec3 p) {
  p.yz = turn(-pose.z,p.yz);
  p.xy = turn(pose.y,p.xy);
  p.xz = turn(pose.x,p.xz);
  p.xy = turn(traits.z,p.xy);
  return p;
}
// Poses for the shoulder, elbow and wrist. The wrist leads on the
// recovery and the tips drag behind it. A long, bowed hold separates beats.
vec3 stroke(float t) {
  vec3 restPose=vec3(-.22,-.13,.23);
  vec3 reach=vec3(-1.18,-1.04,-.68);
  vec3 drive=vec3(.71,.96,.49);
  vec3 fold=vec3(-.72,.12,1.27);
  if (t<.23) return mix(restPose,reach,smoothstep(.0,.21,t));
  if (t<.53) return mix(reach,drive,smoothstep(.25,.53,t));
  if (t<.79) return mix(drive,fold,smoothstep(.55,.79,t));
  return mix(fold,restPose,smoothstep(.8,1.,t));
}
vec3 bend(float phase) {
  vec3 p=rest;
  float z=abs(p.z);
  if (plumage.z>.5 && plumage.z<1.5) {
    vec3 a=stroke(phase)*traits.y;
    float fold=smoothstep(.54,.81,phase)*(1.-smoothstep(.81,1.,phase));
    float r=max(0.,z-.53);
    vec2 q=turn(a.x,vec2(min(z,.244),0.))
      +turn(a.y,vec2(clamp(z-.244,0.,.286),0.))
      +turn(a.z+.18*r,vec2(r*(1.-.28*fold),0.));
    p.x-=fold*(.11*sin(2.87*z)+.45*r);
    p.y+=q.y+(.085+.14*fold)*(.13-p.x)*smoothstep(.08,.49,z);
    p.z=sign(p.z)*q.x;
    // Drag only the broadside of a wing, preserving the bill, head and body.
    // The trailing edge stretches much further than the leading edge.
    float lead=step(1.5,traits.x);
    float far=smoothstep(.044,.105,1.26/centre.z);
    float yank=slash*(.5+.73*centre.w)*(.22+.78*far)*(.107+1.72*lead);
    float rake=smoothstep(.23,1.01,z)*(.19+.97*(1.-plumage.x));
    float scratch=sin(z*42.+traits.w+1.85*drawing);
    p.x-=rake*yank*(1.41+.31*scratch);
    p.y+=rake*yank*.08*sin(z*17.+traits.w);
    p.z*=1.+.19*slash*lead+.018*sin(traits.w+2.78*drawing)*far;
    p.x+=smoothstep(.28,.98,z)*.014*sin(19.*z+1.29*drawing+traits.w);
  }
  if (plumage.z>1.5) {
    p.z*=1.+.49*sin(6.283*phase);
    p.y+=.077*plumage.y*sin(6.283*phase-.57);
  }
  return orient(p);
}
vec3 projectBird(vec3 shape, vec3 place) {
  float d = max(.58,place.z - shape.z);
  vec2 p = .5 + ((place.xy-.5)*place.z + 1.26*shape.xy/vec2(aspect,1.))/d;
  return vec3(p,d);
}
void main() {
  vec3 point = bend(pose.w);
  vec3 p = projectBird(point,centre.xyz);
  vec3 past = projectBird(bend(previous.w), previous.xyz);
  motion = p.xy-past.xy;
  float size = 1.26/centre.z;
  tint = vec4(traits.x,centre.w,traits.w,size);

  feather = plumage;
  gl_Position = vec4((p.x*2.-1.)*p.z,(1.-p.y*2.)*p.z,p.z*.999-1.,p.z);
}`;

const INKS = `uniform vec3 fromInk[6], toInk[6];
uniform float shift,mode,incoming;
uniform vec2 cobalt;
vec3 ink(int i, float amount) {return mix(fromInk[i],toInk[i],amount);}
`;

// Three fills. No light model or internal feather texture. The only
// second tone is the far wing going briefly into shadow on the bank.
export const FRAG = `#version 300 es
precision highp float;
in vec4 feather, tint;
in vec2 motion;
uniform float slash,drawing;

${INKS}
layout(location=0) out vec4 colour;
layout(location=1) out vec4 velocity;
vec3 celColour(float pressMode,float progress) {
  // Solids only. All the nearest wings take the same deep sumi ink.
  vec3 dark=vec3(.006,.006,.016)+.019*ink(2,progress);
  float lit=smoothstep(.14,.94,tint.y);
  float far=1.-smoothstep(.028,.18,tint.w);
  float side=step(-.5,feather.w);
  float wing=step(.5,feather.z)*(1.-step(1.5,feather.z));
  vec3 cold=vec3(.65,.724,.802);
  vec3 warm=vec3(.919,.862,.762);
  vec3 bone=mix(warm,vec3(.935,.921,.864),lit);
  float opening=mix(cobalt.x,cobalt.y,progress);
  vec3 pollen=mix(ink(1,progress),vec3(.973,.761,.705),opening);
  vec3 body=dark;
  if (tint.x>.5) body=mix(vec3(.13,.151,.186),vec3(.43,.47,.49),.48*far+.21*lit+.16*side);
  if (tint.x>1.5) body=mix(cold,pollen,.21+.21*lit);
  if (tint.x>2.5) body=mix(bone,pollen,.25);
  if (tint.x>1.5) {
    // One shadow cel crossing the far wing on a bank.
    body=mix(body,body*.81+ink(4,progress)*.128,wing*(1.-side));
    body=mix(body,bone,.56*slash);
  }
  body+=.023*far*ink(4,progress);
  if(pressMode>.5 && tint.x>1.5) {
    vec3 ivory=vec3(.993,.968,.902);
    vec3 tintLight=mix(ink(1,progress),ivory,tint.x>2.5?.74:.29);
    vec3 dipped=mix(tintLight,vec3(.45,.51,.62),.215);
    body=mix(tintLight,dipped,wing*(1.-side));
    // Cool cel shadows give light birds a contour on pale papers.
    vec3 ground=ink(0,progress);
    float paper=smoothstep(.47,.8,dot(ground,vec3(.27,.59,.14)));
    vec3 cool=mix(vec3(.23,.289,.389),ink(2,progress),.23);
    vec3 cloud=mix(vec3(.494,.549,.674),ink(1,progress),.19);
    vec3 tintB=mix(cool,cloud,step(2.5,tint.x));
    tintB=mix(tintB,tintB*.66,wing*(1.-side));
    body=mix(body,tintB,paper);
    body=mix(body,ivory,.54*slash);
  }
  return body;
}
void main(){
  vec3 body;
  if (mode==incoming || shift<=0.) body=celColour(mode,shift);
  else if (shift>=1.) body=celColour(incoming,1.);
  else body=mix(celColour(mode,0.),celColour(incoming,1.),smoothstep(.21,.79,shift));
  float lit=smoothstep(.14,.94,tint.y);
  float wing=step(.5,feather.z)*(1.-step(1.5,feather.z));
  float nib=0.;
  if (tint.x>1.5 && wing>.5) {
    float tip=smoothstep(.29,.97,feather.y);
    float cut=1.-smoothstep(.01,.06,abs(feather.y-.845));
    float grain=.5+.5*sin(159.*feather.y+2.*drawing);
    float split=1.-smoothstep(.022,.089,abs(feather.y-.706));
    nib=(.063+.25*tip+.64*cut+.095*grain-.21*split)*(.22+.68*lit+.62*slash);
    nib*=tint.x>2.5 ? 1. : .68;
  }
  colour=vec4(body,1.);
  velocity=vec4(clamp(.5+motion*5.,0.,1.),nib,1.);
}`;

// Three layers of wet paint. The stain floats with the sky. Ochre
// catches on the wing cuts and the broken line of light dries first.
export const WET = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 pigment;
uniform sampler2D ink,velocity;
uniform float time, dt, ratio, lift, attack, slash;
void main() {
  vec2 p=v_uv;
  vec2 q=(p-.5)*vec2(ratio,1.);
  float a=.55+.32*sin(.29*time)-.24*sin(.43*time-.4);
  float u=dot(q,vec2(cos(a),sin(a)));
  float v=dot(q,vec2(-sin(a),cos(a)));
  float arch=v+.19*sin(u*2.45+.57*time);
  float dry=sin(186.*arch+3.6*sin(u*8.+time))*.45+sin(51.*arch)*.55;
  float k=a+atan(-.437*cos(2.45*u+.57*time)+.134*sin(4.8*u-1.11*time));
  vec2 wind=-vec2(cos(k)/ratio,sin(k))*(.231+.091*dry+.28*slash)*min(1.,ratio);
  vec2 from=p-wind*dt;
  vec3 dye=texture(ink,from).rgb;
  vec2 stretch=wind*dt*.42;
  dye.r=mix(dye.r,.5*(texture(ink,from-stretch).r+texture(ink,from+stretch).r),.65);
  dye=max(vec3(0),dye*exp(-dt*vec3(1.91,2.94,5.71)*(1.-.39*lift))-dt*vec3(.071,.077,.17));
  float edge=min(min(p.x,p.y),min(1.-p.x,1.-p.y));
  dye*=smoothstep(0.,.006,edge);
  vec4 now=textureLod(velocity,p,.38);
  float nib=now.z;
  if(nib>0.) {
    float paint=nib*(.85+.33*attack+.39*slash);
    vec3 fresh=vec3(paint,smoothstep(.24,.62,paint),smoothstep(.57,.87,paint));
    dye=max(dye,fresh);
  }
  pigment=vec4(dye,1.);
}`;

export const PRINT = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 outputColour;
uniform sampler2D birds, velocity, wet;
uniform vec3 touch;
uniform highp sampler2D sceneDepth;
${INKS}
uniform vec2 resolution;
uniform float time, energy, attack, current, slash, drawing;
float hash(vec2 p) {
  vec3 a = fract(p.xyx*vec3(.1031,.1030,.0973));
  a += dot(a,a.yzx+33.33);
  return fract((a.x+a.y)*a.z);
}
float noise(vec2 p) {
  vec2 f=fract(p), i=floor(p); f=f*f*(3.-2.*f);
  return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+1.),f.x),f.y);
}
mat2 rotate(float a) {return mat2(cos(a),sin(a),-sin(a),cos(a));}
float paint(float a, float x) {return smoothstep(a-.012,a+.012,x);}

vec3 printCel(float pressMode,float progress,out float relief){
  vec2 uv=v_uv;
  float aspect=resolution.x/resolution.y;
  vec2 xy=(uv-.5)*vec2(aspect,1.);
  // The big shapes travel continuously. Their edges change drawings on threes.
  float t=current, cel=mix(t,floor(8.*t)/8.,.52);
  float grain=hash(gl_FragCoord.xy+floor(time*23.));
  float tooth=hash(gl_FragCoord.xy);
  float angle=.55+.32*sin(.29*t)-.24*sin(.43*t-.4);
  vec2 q=rotate(-angle)*xy;
  vec2 dir=vec2(cos(angle)/aspect,sin(angle));
  vec2 wash=vec2(q.x+t*.149,q.y+.21*sin(t*.55+q.x*2.23)+.072*cos(q.x*4.8-1.11*t));
  vec2 hit=uv-touch.xy;
  float pull=exp(-3.65*dot(hit,hit))*(touch.z*.86+.14*attack);
  wash.y-=.084*pull*sin(3.6*wash.x-2.1*t);
  float large=noise(wash*vec2(1.37,1.9)+vec2(.13*t,.6-.16*t));
  float medium=noise(wash*vec2(2.6,5.8)+vec2(.16*t,large*1.4));
  vec2 brush=vec2(q.x+.48*cel,q.y+.19*sin(2.45*q.x+.57*t)+.06*medium);
  float fibre=noise(brush*vec2(5.,34.)+vec2(0.,large));
  float edge=noise(brush*vec2(16.,149.)+fibre*1.7);
  float bristle=noise(brush*vec2(46.,362.)+edge);
  float dry=.057*(fibre-.5)+.058*(edge-.5)+.037*(bristle-.5)+.025*(tooth-.5);
  float bank=.31*large+.17*medium+.22*sin(4.5*wash.y-.59*t+large*2.2)+dry;
  bank+=.143+.055*energy;
  // The colour first takes in the recesses. The thickest pigment comes
  // through last, so the new colour travels along the actual brushwork.
  relief=clamp(.044+.54*bank+.24*large+.13*medium+.74*dry,.123,.877);
  // Wide cobalt, nearly black pine, then a broken rim of aquamarine.
  vec3 base=mix(vec3(.005,.025,.065),vec3(.004,.122,.108),smoothstep(.08,.31,bank));
  base=mix(base,vec3(.006,.145,.178),paint(.29,bank)*.85);
  base=mix(base,vec3(.018,.105,.352),paint(.34,bank));
  base=mix(base,vec3(.017,.196,.704),paint(.405,bank));
  base=mix(base,vec3(.065,.31,.79),paint(.56,bank)*.66);
  base=mix(base,vec3(.16,.51,.75),paint(.663,bank)*.75);
  // A new pair soaks in along the boundaries of the moving paint. Keep the
  // original cobalt and pine opening exactly as painted on the first sheet.
  float tide=smoothstep(.0,.34,1.01*progress-.65*clamp(bank+.09*large,0.,1.));
  vec3 ground=ink(0,tide), shadow=ink(2,tide), rim=ink(4,tide);
  float open=mix(cobalt.x,cobalt.y,tide);
  vec3 pigment=mix(shadow*.102,shadow*.39,smoothstep(.08,.31,bank));
  pigment=mix(pigment,shadow*.54,paint(.29,bank)*.85);
  pigment=mix(pigment,ground*.57,paint(.34,bank));
  pigment=mix(pigment,ground*1.12,paint(.405,bank));
  pigment=mix(pigment,ground*1.34,paint(.56,bank)*.66);
  pigment=mix(pigment,mix(ground,rim,.42),paint(.663,bank)*.82);
  base=mix(pigment,base,open);
  // Alternate pressings. The same ground, ridges, little dry cuts and
  // grain as One Wind. Pigment changes at existing breaks in the wash.
  if(pressMode>.5){
    float dusk=step(2.5,pressMode);
    float paper=step(1.5,pressMode)-dusk;
    float brass=1.-step(1.5,pressMode);
    float handoff=clamp(.09+.46*bank+.19*large+.16*medium+.43*dry,.117,.88);
    tide=smoothstep(handoff-.098,handoff+.098,progress);
    ground=ink(0,tide); shadow=ink(2,tide); rim=ink(4,tide);
    vec3 lining=ink(3,tide);
    float inversion=brass*smoothstep(.45,.68,shadow.g);
    vec3 counter=shadow;
    vec3 inkBlack=vec3(.018,.014,.059)+.038*shadow;
    vec3 mid=mix(shadow,ground,.28);
    // The night printing saves the high chroma for the edges of the brush.
    vec3 under=mix(shadow,ground,.12);
    vec3 pool=mix(shadow,inkBlack,.26);
    vec3 top=mix(ground,ink(1,tide),.21);
    counter=mix(counter,mix(shadow,ground,.14),dusk);
    pool=mix(pool,ground*.40,dusk);
    pool=mix(pool,shadow*.914,inversion);
    mid=mix(mid,mix(ground,rim,.7),inversion);
    under=mix(under,ground*.67,dusk);
    under=mix(under,shadow,inversion);
    mid=mix(mid,mix(rim,ground,.48),dusk);
    vec3 washInk=mix(pool,under,smoothstep(.08,.31,bank));
    washInk=mix(washInk,counter,paint(.29,bank)*.82);
    washInk=mix(washInk,mix(ground,mid,.54),paint(.34,bank));
    washInk=mix(washInk,ground,paint(.405,bank));
    washInk=mix(washInk,mix(ground,top,.46+.10*paper),paint(.56,bank)*.76);
    washInk=mix(washInk,mix(ground,rim,.36),paint(.663,bank)*.81);
    // On the attack the broken seam catches a harder, third ink. The
    // stroke follows the same marked boundary after the chord releases.
    float seam=abs(bank-.339+dry*.42);
    float press=.30+.46*medium+.21*edge;
    float pickup=smoothstep(.48,.77,press+.41*pull+.25*attack);
    float reach=.004+.011*pickup+.011*pull+.01*slash;
    float proof=1.-smoothstep(reach*.42,reach+.009,seam);
    float lip=1.-smoothstep(.001,.009+.017*slash,abs(bank-.58-.42*dry));
    float flash=lip*smoothstep(.48,.89,fibre+dry)*(.36+.38*attack);
    washInk=mix(washInk,lining,max(.92*proof*pickup,flash));
    base=washInk;
    shadow=mix(shadow,ground*.36,dusk);
  }
  // The light crosses the existing breaks in the ground. A long chord
  // exposes the underpainting. It never outlines a point of impact.
  float drag=1.-smoothstep(.0,.023+.082*pull,abs(bank-.519+dry*.37));
  vec3 sun=mix(rim,ink(1,tide),.33);
  base=mix(base,sun,pull*(.56*drag+.18*smoothstep(.4,.87,bank)));
  base*=.79+.31*medium+dry;
  if(pressMode>.5)base*=(1.055+.033*step(2.5,pressMode));
  // Everything wears the same painted edge. A tiny variation in registration
  // holds for the length of the drawing. Abrasion runs along the stroke.
  float rake=angle+atan(-.437*cos(2.45*q.x+.57*t)+.134*sin(4.8*q.x-1.11*t));
  vec2 grainDir=vec2(cos(rake)/aspect,sin(rake));
  vec2 across=vec2(-sin(rake)/aspect,cos(rake));
  float rub=noise(vec2(brush.x*71.+.29*drawing,brush.y*476.+edge));
  float toothy=.43*(rub-.5)+.34*(edge-.5)+.17*(bristle-.5)+.13*(tooth-.5);
  vec2 p=uv+grainDir*(.0072*toothy+.0033*(fibre-.5))+.0018*across*(bristle-.5);
  vec4 v=textureLod(velocity,p,.55);
  vec4 cv=textureLod(velocity,p,3.);
  if (cv.a>.006) {
    float shade=clamp(cv.z/max(.005,cv.a),.0,1.);
    // Catch the wing as it dries. Break the outline into short streaks
    // on accented drawings, strongest around the outer primaries.
    p+=grainDir*toothy*(.012+.112*slash)*(.092+.908*smoothstep(.019,.32,shade));
  }
  vec4 bird=textureLod(birds,p,.0);
  float depth=2.*(.9995-texture(sceneDepth,p).x);
  float blur=smoothstep(.21,.54,depth);
  if (cv.a>.009 || v.a>.009) {
    vec4 sum=vec4(0.);
    vec2 jitter=vec2(cos(6.283*tooth),sin(6.283*tooth));
    vec2 dragDir=grainDir*(.001+.0035*blur+.0015*slash);
    for(int i=0;i<6;i++){
      float f=(float(i)+.5)/6.;
      vec2 stepUV=jitter*sqrt(f)*(.58+1.82*blur)/resolution;
      sum+=textureLod(birds,p+stepUV+dragDir*(f-.46),.06);
      jitter=mat2(-.7374,.6755,-.6755,-.7374)*jitter;
    }
    bird=sum/6.;
    // Threshold the ink like a print. Keep only the small anti-aliased edge.
    float solid=smoothstep(.122,.82,bird.a);
    bird=vec4(bird.rgb*(solid/max(.001,bird.a)),solid);
  }
  vec2 brushUV=uv+grainDir*(dry*.27+.026*toothy)+across*(.003*toothy);
  vec3 dye=texture(wet,brushUV).rgb;
  float stain=smoothstep(.065,.34,dye.r+dry*.83);
  float trace=smoothstep(.116,.46,dye.g+dry*1.53);
  float light=smoothstep(.102,.50,dye.b+dry*1.53);
  vec3 salt=mix(vec3(.99,.799,.59),ink(1,tide),.39);
  vec3 reflected=mix(rim,salt,.17+fibre*.24);
  if(pressMode>.5) {
    salt=mix(ink(5,tide),vec3(.98,.903,.805),.26);
    reflected=mix(ink(5,tide),rim,.19);
  }
  base=mix(base,reflected,stain*(.28+.38*edge));
  base=mix(base,mix(salt,ink(5,tide),.19),.89*trace);
  base=mix(base,vec3(1.,.949,.852),.98*light);

  // A nearer plane occludes the wet strokes and the distant flock.
  vec2 near=rotate(.21*sin(.26*t))*q;
  near.y+=.12*sin(near.x*2.9+t*.61)+.045*sin(near.x*5.2-t*.97);
  float gust=noise(near*vec2(1.78,3.1)+vec2(.40*t,-t*.33));
  float curl=.5+.36*sin(7.*near.y-t*1.33+gust*2.4)+.27*(gust-.5)+dry;
  float cover=paint(.812,curl);
  vec3 deep=mix(vec3(.003,.071,.106),vec3(.007,.143,.187),medium);
  deep=mix(shadow*(.14+.35*medium),deep,open);
  if(pressMode>.5){
    vec3 second=ink(2,tide);
    float midnight=step(2.5,pressMode);
    vec3 bridge=mix(second,ink(0,tide),.08+.16*(1.-medium));
    bridge=mix(bridge,vec3(.014,.013,.073),.18+.22*(1.-medium));
    float glint=(1.-step(1.5,pressMode))*smoothstep(.45,.68,second.g);
    bridge=mix(bridge,mix(ink(0,tide),vec3(.02,.01,.10),.47),glint);
    deep=mix(bridge,shadow*(.28+.42*medium),midnight);
  }
  base=mix(base,deep,cover);
  float crest=paint(.784,curl)-cover;
  vec3 lip=crest*mix(.39*rim,vec3(.061,.235,.234),open)*smoothstep(.28,.84,edge);
  vec3 patina=vec3(.16,.28,.41);
  if(pressMode>.5)patina=.64*ink(3,tide)+.11*ink(1,tide);
  lip+=patina*paint(.70,curl)*paint(.83,bristle)*paint(.59,fibre);
  base+=lip;

  // Printed planes. At a broken edge one ink completely replaces another.
  // Carry the nearer ridge over the quiet flight, then let the nearest
  // silhouettes pass in front of it.
  float veil=paint(.793+.47*max(.0,depth),curl+.026*toothy);
  float occlude=veil*(1.-smoothstep(.196,.205,depth));
  vec3 inked=bird.rgb*(1.+.048*(fibre-.5)+.043*toothy);
  vec3 col=base*(1.-bird.a)+inked;
  col=mix(col,base,occlude);

  // An independent bank of brushwork slides across the lens. There are
  // gaps between its long bristles and a bright edge where paint runs dry.
  float u=q.x+cel*.61;
  float py=q.y+.172*sin(q.x*2.52+.59*t+.07)+.045*sin(5.33*q.x-.94*t);
  float tear=noise(vec2(2.1*u,10.9*py+.37*t));
  float flax=noise(vec2(8.1*u,114.*py+tear*1.62));
  float cut=noise(vec2(15.6*u,298.*py+flax+1.3*tear));
  float rakeEdge=(tear-.5)*.111+(flax-.5)*.062+(cut-.5)*.053+.014*(tooth-.5);
  float front=.55*sin(.862*t+.31)+.147*cos(.53*t)+.13*sin(q.x*.83+.96*t);
  float width=(.026+.113*smoothstep(.16,.86,noise(vec2(u*.81,1.09*t))))*(.73+.3*energy);
  float dryLine=py-front+rakeEdge;
  float activeBank=smoothstep(.17,.61,noise(vec2(1.42*u,.36*t)));
  float blade=abs(dryLine)+.096*(1.-smoothstep(.20,.69,tear));
  width=width*(.39+.61*activeBank)-.053*(1.-activeBank);
  float sliver=1.-smoothstep(width-.003,width+.003,blade);
  float fleck=(1.-smoothstep(.005,.012,abs(blade-width-.041)))*smoothstep(.6,.83,cut);
  vec3 pigmentNear=mix(shadow*vec3(.097,.139,.22),vec3(.001,.057,.087),open);
  if(pressMode>.5) pigmentNear=mix(vec3(.006,.003,.044),ink(2,tide),pressMode<2.5?.47:.042);
  pigmentNear*=.72+.48*tear+.38*toothy;
  vec3 inkLip=mix(rim,vec3(.09,.42,.47),open);
  float lipLine=1.-smoothstep(.0,.031,abs(blade-width));
  vec3 swipe=pigmentNear+inkLip*lipLine*(.11+.34*smoothstep(.56,.8,flax));
  float stroke=sliver;
  col=mix(col,swipe,stroke);
  col=mix(col,inkLip,.53*fleck*activeBank);
  col=min(col,vec3(.995));
  col*=1.-.42*dot(uv-.5,uv-.5);
  col+=vec3(.01,.012,.019);
  col+=(grain+tooth-1.)*(.025+.018*sqrt(max(0.,col.r)));
  return col;
}
void main(){
  float relief,other;
  vec3 rgb;
  if(mode==incoming || shift<=0.)rgb=printCel(mode,shift,relief);
  else if(shift>=1.)rgb=printCel(incoming,1.,relief);
  else {
    vec3 prior=printCel(mode,0.,relief);
    vec3 fresh=printCel(incoming,1.,other);
    float sweep=smoothstep(relief-.112,relief+.112,shift);
    rgb=mix(prior,fresh,sweep);
  }
  outputColour=vec4(rgb,1.);
}`;
