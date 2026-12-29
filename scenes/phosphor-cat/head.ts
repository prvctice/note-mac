/* The cat: a solid head, lit and looked at, worked out once per dot of the screen. No photograph and no drawing is
   involved. One unit is the distance between the eyes; x is the viewer's right, y up, z out of the glass. */
export const HEAD = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 color;
uniform vec2 frame;                 // width and height of the view, in units, at the face
uniform vec2 aim;                   // where the middle of the frame falls, from the middle of the eyes
uniform vec3 turn;                  // yaw, pitch, roll of the head
uniform vec3 shift;                 // breathing and leaning
uniform vec4 gaze;                  // each eye: left x y, right x y
uniform vec2 open;                  // each eye, 0 shut to 1 wide
uniform float pupil;                // 0 slit to 1 full
uniform vec2 ears;                  // each ear, turned back
uniform float sniff, jaw;
uniform vec3 whisker[60];           // ten whiskers of six points: x y on the glass, and how solid
uniform vec4 touch[8];              // where notes land: x y, how far the ring has gone, how strong

const float FAR=9.;
float smin(float a,float b,float k){float h=max(k-abs(a-b),0.)/k;return min(a,b)-h*h*h*k*(1./6.);}
float ell(vec3 p,vec3 r){float a=length(p/r),b=length(p/(r*r));return a*(a-1.)/b;}
float cap(vec3 p,vec3 a,vec3 b,float r,float s){vec3 q=p-a,d=b-a;float h=clamp(dot(q,d)/dot(d,d),0.,1.);return length(q-d*h)-mix(r,s,h);}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
float hash(vec3 p){p=fract(p*vec3(.1031,.1030,.0973));p+=dot(p,p.yxz+33.33);return fract((p.x+p.y)*p.z);}
float noise(vec3 p){
  vec3 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
  return mix(mix(mix(hash(i),hash(i+vec3(1,0,0)),f.x),mix(hash(i+vec3(0,1,0)),hash(i+vec3(1,1,0)),f.x),f.y),
             mix(mix(hash(i+vec3(0,0,1)),hash(i+vec3(1,0,1)),f.x),mix(hash(i+vec3(0,1,1)),hash(i+1.),f.x),f.y),f.z);
}

const vec3 EYE=vec3(.515,0.,-.300);
const float BALL=.255;

float ear(vec3 q,float back){
  // A thin leaf standing on the corner of the skull, hollow at the front.
  q-=vec3(.80,.52,-.92);
  q.xz=rot(-.30-back*.9)*q.xz; q.xy=rot(.42+back*.45)*q.xy; q.yz=rot(-.12)*q.yz;
  float h=clamp(q.y/.88,0.,1.), w=.43*(1.-pow(h,1.35))+.015;
  float bowl=.20*(1.-min(pow(abs(q.x)/(w+.05),2.),1.))*(1.-h*.7);
  // A curved sheet: its edges stand forward of its middle.
  vec3 o=vec3(max(abs(q.x)-w,0.),max(max(-q.y-.1,q.y-.88),0.),max(abs(q.z+bowl)-.010,0.));
  return (length(o)-.045*(1.-.6*h))*.55;
}
float map(vec3 p){
  vec3 q=vec3(abs(p.x),p.yz);
  float d=ell(p-vec3(0.,.06,-1.12),vec3(1.12,.88,1.02));
  d=smin(d,ell(q-vec3(.60,-.38,-.92),vec3(.58,.46,.52)),.40);              // cheeks and jaw
  d=smin(d,cap(p,vec3(0.,.30,-.36),vec3(0.,-.30,.02),.215,.130),.26);        // bridge of the nose
  d=smin(d,ell(q-vec3(.42,.27,-.33),vec3(.26,.10,.14)),.18);               // brow
  d=smin(d,length(q-EYE)-BALL-.012,.07);                                    // lids over the eyeballs
  d=smin(d,ell(q-vec3(.145,-.545-.012*jaw,-.045),vec3(.215,.150,.215)),.17); // whisker pads
  d=smin(d,ell(p-vec3(0.,-.745-.12*jaw,-.115),vec3(.185,.110,.19)),.15);   // chin
  d=smin(d,ell(p-vec3(0.,-.385+.012*sniff,.105),vec3(.120,.070,.075)),.05); // nose
  d=smin(d,ear(q,p.x<0.?ears.x:ears.y),.14);
  return d;
}
vec3 normal(vec3 p){
  vec2 e=vec2(.006,-.006);
  return normalize(e.xyy*map(p+e.xyy)+e.yyx*map(p+e.yyx)+e.yxy*map(p+e.yxy)+e.xxx*map(p+e.xxx));
}

// Where the lids are. x runs from the inner corner to the outer, both -1 to 1. Positive inside the opening.
vec4 lid(vec3 p,float side,float wide){
  vec3 a=normalize(vec3(side*.05,.02,1.)), ex=normalize(cross(vec3(0,1,0),a))*side, ey=cross(a,ex*side);
  vec3 d=normalize(p-vec3(side*EYE.x,EYE.yz));
  vec2 e=vec2(dot(d,ex)-.03,dot(d,ey)); e=rot(.20)*e;
  float x=e.x/.74;
  // Nearly round, a little fuller above, drawn in slightly at the nose.
  float arch=pow(max(1.-pow(abs(x),2.2),0.),.56), sag=pow(max(1.-pow(abs(x),2.1),0.),.56);
  float top=mix(-.40,.60,wide)*arch, low=-mix(.42,.60,smoothstep(0.,.8,wide))*sag;
  float in_=min(min(top-e.y,e.y-low),(1.-abs(x))*.8);
  if(dot(d,a)<0.)in_=-1.;
  return vec4(in_,e.y-top,e);
}

float fur(vec3 p,vec3 n,out float glint){
  // Hair grows away from the nose, over the skull and down the cheeks. The noise is drawn out along it.
  vec3 from=vec3(0.,-.34,.18), g=p-from; g+=vec3(0.,.10,-.3); g=normalize(g-n*dot(g,n));
  float s=0.,w=0.,tuft=0.,line=0.;
  for(int i=-4;i<=4;i++){
    float k=1.-abs(float(i))/5.; w+=k;
    s+=k*noise((p+g*float(i)*.030)*44.);
    tuft+=k*noise((p+g*float(i)*.060)*15.+7.);
    line+=k*noise((p+g*float(i)*.075)*31.+19.);
  }
  glint=smoothstep(.60,.70,line/w);
  return (s/w-.5)*2.+(tuft/w-.5)*1.8;
}

const vec3 LIGHT=normalize(vec3(.35,.75,.62));
float eye(vec3 rd,float side,vec3 p,float wide,vec2 inside,vec2 at){
  vec3 c=vec3(side*EYE.x,EYE.yz), n=normalize(p-c); p=c+n*BALL;
  vec2 g=side<0.?gaze.xy:gaze.zw;
  vec3 f=normalize(vec3(g.x+side*.13,g.y,1.)), u=normalize(cross(vec3(0,1,0),f)), v=cross(f,u);
  // Through the cornea to the iris, a flat disc some way behind it: that depth is what makes the eye look wet and alive.
  vec3 r=refract(rd,n,1./1.34); float t=(dot(c+f*BALL*.62-p,f))/dot(r,f); vec3 q=p+r*max(t,0.)-c;
  vec2 i=vec2(dot(q,u),dot(q,v))/(BALL*.80); float rad=length(i), ang=atan(i.y,i.x);
  float slit=mix(.08,.70,pupil), tall=mix(.62,.70,pupil), y=clamp(abs(i.y-.04)/tall,0.,1.);
  float edge=slit*pow(max(1.-pow(y,mix(1.5,2.,pupil)),0.),mix(1.,.5,pupil));
  float fibre=noise(vec3(cos(ang)*2.6,sin(ang)*2.6,rad*1.5+side*4.))*.6+noise(vec3(cos(ang)*7.,sin(ang)*7.,rad*2.+side*9.))*.4;
  // The edge of the pupil is ragged, with fibres of the iris reaching into it.
  float hole=smoothstep(.20,-.05,abs(i.x)-edge+(fibre-.5)*.22)*smoothstep(tall+.14,tall-.08,abs(i.y-.04)+(fibre-.5)*.12);
  float ink=.47+.26*(fibre-.5)-.10*smoothstep(.45,-.85,i.y);               // light gathers in the lower half
  ink+=.16*smoothstep(.72,1.05,rad);                                        // darker outer ring
  ink=mix(ink,1.1,hole);
  // The brow keeps the light off the near eye, from the nose side. The far one is out in the open.
  float shade=smoothstep(mix(.40,1.05,step(0.,side)),.05,-inside.y)*smoothstep(.15,.7,wide);
  ink+=shade*(side<0.?.20:mix(.10,.66,smoothstep(.55,-.35,at.x)));
  // The wet rim: heavy above and on the shaded side, almost nothing where the light comes in.
  float turnAt=side<0.?clamp(.30+.9*at.x-.60*at.y,0.,1.):clamp(.62-.35*at.x+.30*at.y,0.,1.);
  float rim=smoothstep(.115,.015,inside.x);
  ink=mix(ink,.98,rim*mix(.10,.95,turnAt));
  // It dissolves into the fur instead of being cut out of it.
  ink=mix(ink,.56,smoothstep(.034,-.01,inside.x));
  vec3 m=reflect(rd,n);
  float window=smoothstep(.15,.08,length((m.xy-vec2(.10,.70))*vec2(.60,1.)));
  float ring=length(m.xy-vec2(.38,-.02));
  float sheet=smoothstep(.76,.86,ring)*smoothstep(1.06,.94,ring)*smoothstep(-.05,-.35,m.x)*smoothstep(-.80,-.30,m.y)*smoothstep(.80,.30,m.y);
  ink=mix(ink,.40,sheet*.8); ink=mix(ink,.14,window);
  // On the far eye the same window is a broad pale patch.
  if(side<0.)ink=mix(ink,.16,.85*smoothstep(.30,.12,length((at-vec2(.34,.14))*vec2(1.6,.85))));
  return ink;
}

const float FUR=.10;
void main(){
  vec2 s=(v_uv-.5)*frame+aim;
  vec3 ro=vec3(aim*.4,5.6), rd=normalize(vec3(s,0.)-ro);
  ro-=shift;
  // The head turns about the top of the neck.
  mat2 Y=rot(turn.x),P=rot(turn.y),R=rot(turn.z); const vec3 NECK=vec3(0.,-.25,-1.15);
  ro-=NECK;
  ro.xy=R*ro.xy;rd.xy=R*rd.xy; ro.xz=Y*ro.xz;rd.xz=Y*rd.xz; ro.yz=P*ro.yz;rd.yz=P*rd.yz;
  ro+=NECK;
  float t=3.6,d=1.; bool hit=false;
  for(int i=0;i<72;i++){d=map(ro+rd*t); if(d<.0012*t){hit=true;break;} t+=d*.86; if(t>FAR)break;}
  float ink=.24, eyes=0.;
  // Behind the head is more cat, out of focus.
  float behind=ink;
  if(hit){
    vec3 p=ro+rd*t,n=normal(p);
    float side=p.x<0.?-1.:1.,wide=side<0.?open.x:open.y;
    vec4 l=lid(p,side,wide); float ball=length(p-vec3(side*EYE.x,EYE.yz)), face=max(-dot(n,rd),0.);
    if(l.x>0.&&ball<BALL+.20){ink=eye(rd,side,p,wide,l.xy,l.zw);eyes=1.;}
    else {
      float glint,hair=fur(p,n,glint);
      float ao=clamp(.30+.70*map(p+n*.10)/.10,0.,1.)*clamp(.45+.55*map(p+n*.28)/.28,0.,1.);
      float key=max(dot(n,LIGHT),0.), lit=(.62*key+.38*face)*mix(.45,1.,ao);
      // White fur in a great deal of light. Shape is only ever hinted at.
      float form=(.78-.86*lit)*(1.-.45*smoothstep(-.64,-.72,p.y)*smoothstep(.34,.2,abs(p.x)));
      ink=.17+.22*smoothstep(.02,.95,form)+hair*(.07+.06*smoothstep(.1,.6,form));
      ink=mix(ink,.05,glint*smoothstep(.15,.30,ink)*.8);
      // In white every shade of it would show. The fur is a flat field and the face is left to the eyes, nostrils and mouth.
      ink=behind+FUR*(mix(behind,ink,smoothstep(.10,.60,face))-behind);
      // The skin at the edge of each lid, heavier above and toward the nose.
      float edge=exp(-pow(max(-l.x,0.)/.075,1.2))*step(ball,BALL+.12);
      ink+=edge*mix(.04,.22,clamp(.45-.55*l.z*side+.45*l.w,0.,1.));
      vec3 q=vec3(abs(p.x),p.yz);
      vec2 nose=vec2(q.x,p.y+.385-.012*sniff);
      // The nostrils, each with a soft wing; the shade under the nose drawing in to the line below it; the mouth, which is
      // no more than a shadow.
      vec2 hole=nose-vec2(.074,-.010); hole=rot(.30)*hole;
      float thin=mix(.95,2.6,smoothstep(-.02,.085,hole.x));
      float nostril=smoothstep(.046,.008,length(hole*vec2(mix(1.15,.50,step(0.,hole.x)),thin)))*step(0.,p.z)*smoothstep(.10,.65,face);
      float vee=smoothstep(.05,-.04,q.x-.024-.56*max(p.y+.565,0.))*smoothstep(-.37,-.43,p.y)*smoothstep(-.66,-.56,p.y)*step(-.1,p.z);
      ink+=.12*vee; ink=mix(ink,1.02,nostril);
      float smile=-.632-.02*jaw-.085*smoothstep(0.,.22,q.x)+.022*exp(-pow(q.x/.05,2.));
      ink+=(.20*exp(-pow((p.y-smile)/.022,2.))+.11*smoothstep(-.12,0.,p.y-smile)*smoothstep(.02,-.01,p.y-smile))*smoothstep(.27,.03,q.x)*step(-.4,p.z);
      ink=clamp(ink,0.,1.1);
    }
  }
  // Whiskers are the brightest thing on a cat: a sliver with no gaps in it, and a thin shade along its underside.
  for(int w=0;w<10;w++){
    float near=9.,under=9.,solid=0.;
    for(int k=0;k<5;k++){
      vec3 a=whisker[w*6+k],b=whisker[w*6+k+1]; vec2 g=b.xy-a.xy,o=s-a.xy;
      float h=clamp(dot(o,g)/dot(g,g),0.,1.),d=length(o-g*h);
      if(d<near){near=d;solid=mix(a.z,b.z,h);}
      under=min(under,length(o+vec2(0.,.017)-g*h));
    }
    float thin=mix(.0035,.0085,solid);
    ink+=.105*solid*smoothstep(thin*2.4,thin*.5,under)*(1.-eyes);
    ink=mix(ink,.205,smoothstep(thin*1.9,thin*.6,near)*min(1.,solid*1.5)*(1.-eyes));
  }
  // A note lands on the fur like a fingertip: the hair parts, and a ring runs out from it and dies within reach.
  for(int i=0;i<8;i++){
    vec4 m=touch[i]; if(m.w<=0.)continue;
    float d=length(s-m.xy)+.05*(noise(vec3(s*9.,float(i)))-.5), ring=exp(-pow((d-m.z)/.055,2.))-.6*exp(-pow((d-m.z+.10)/.06,2.));
    ink+=m.w*ring*(1.-.75*eyes);
  }
  ink=clamp(ink,0.,1.1);
  color=vec4(ink,eyes,t,1.);
}`;
