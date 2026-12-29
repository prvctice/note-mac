/* The screen. A diagonal grid of white light spots: the cat is only ever how large each spot is.
   White here is three beams, red, green and blue, landing on the same spot. A note pulls them off it, and the color that
   bleeds out around the name is those three beams reaching the wrong stripes. */
const head = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 color;
`;
/* What each spot remembers. Red light is gone by the next frame. Green and blue leave a short trail behind a quick eye. */
export const GLOW = head + `
uniform sampler2D tone, last;
uniform vec3 keep;
void main(){
  float now=texture(tone,v_uv).r; vec3 was=texture(last,v_uv).rgb;
  color=vec4(min(vec3(now),mix(vec3(now),was,keep)),1.);
}`;
export const PANEL = head + `
uniform sampler2D tone, names;
uniform vec2 surface;      // pixels
uniform float pitch;       // pixels between spots, along the diagonal
uniform float tick;
uniform float stain;       // how far a chord has pulled the whole picture
uniform vec4 slots[8];     // each name: left, top, width, height, in letter dots
uniform vec4 states[8];    // each name: where it starts in the letters, how far apart its three beams are, how strong
uniform vec4 pulls[8];     // each note: where it is, in pixels from the top left, how hard it pulls, which way
const float whole=.6;      // 1: each spot is one size all over. 0: a spot can be cut by an edge
const vec2 GUNS[3]=vec2[3](vec2(-.045,-.03),vec2(0.),vec2(.045,.07));
float spot(vec2 l){return .5+.25*(cos(6.28318530718*l.x)+cos(6.28318530718*l.y));}
float hash(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
void main(){
  vec2 here=vec2(gl_FragCoord.x,surface.y-gl_FragCoord.y), middle=here-.5*surface;
  // How far off its stripe each beam lands. It dies away with distance, so the far side of the picture never changes.
  float landing=0.;
  for(int i=0;i<8;i++){
    vec4 m=pulls[i]; if(m.z==0.)continue;
    vec2 r=here-m.xy; float reach=(.085+.150*abs(m.z))*surface.y, near=pow(1.+dot(r,r)/(reach*reach),-1.4);
    landing+=m.z*near*3.5*dot(r,vec2(cos(m.w),sin(m.w)))/(length(r)+.45*reach);
  }
  vec2 o=middle/(.5*surface.x);
  landing+=stain*1.15*(o.x*1.3+o.y*.8+.45*sin(o.x*4.+o.y*3.));
  float soft=1.7/pitch; vec3 beam;
  for(int g=0;g<3;g++){
    vec2 p=middle-GUNS[g]*pitch;
    vec2 l=vec2(p.x-p.y,p.x+p.y)*.70710678/pitch, n=floor(l+.5), c=(vec2(n.x+n.y,n.x-n.y)*.70710678*pitch+.5*surface)/surface;
    float ink=mix(texture(tone,v_uv)[g],texture(tone,c)[g],whole), s=spot(l);
    // Bright fur opens the spots until they nearly touch. Dark closes them, and the pupils and nostrils are simply off.
    float edge=.56+.21*smoothstep(.22,.62,ink)+.45*smoothstep(.62,.86,ink);
    float on=smoothstep(edge-soft,edge+soft,s);
    beam[g]=on*mix(.45,1.9,smoothstep(edge,1.,s))*mix(1.,.75,smoothstep(.2,.6,ink))*(.965+.07*hash(n+floor(tick)*vec2(17.,31.)));
  }
  // Names are written with the same three beams, driven hard. They arrive apart and close up into white.
  float d=pitch*.70710678, hot=0.; vec2 q=here/d; vec3 word=vec3(0.);
  for(int i=0;i<8;i++){
    vec4 b=slots[i],e=states[i]; if(e.z<=0.)continue;
    vec2 u=q-b.xy, away=max(max(-u,u-b.zw),0.);
    float hush=e.z*smoothstep(2.6,.2,length(away*vec2(1./(1.+abs(e.y)*.35),1.)));
    beam*=1.-.97*hush; landing*=1.-hush;
    for(int g=0;g<3;g++){
      vec2 a=u-vec2(float(g-1)*e.y,0.);
      if(a.x<0.||a.y<0.||a.x>=b.z||a.y>=b.w)continue;
      vec2 f=abs(fract(a)-.5); word[g]=max(word[g],texelFetch(names,ivec2(floor(a)+vec2(e.x,0.)),0).r*smoothstep(.5,.5-1.2/d,max(f.x,f.y)-.04)*e.z);
    }
  }
  // Each beam should reach only its own stripes. Pulled, it spills onto the next one along.
  vec3 light=vec3(0.);
  for(int g=0;g<3;g++){
    float slip=landing*(1.+.55*(float(g)-1.));
    for(int c=0;c<3;c++)light[c]+=beam[g]*max(0.,1.-abs(mod(slip-float(c-g)+1.5,3.)-1.5));
  }
  color=vec4(light+word*2.1,1.);
}`;
export const SCATTER = head + `
uniform sampler2D picture;
uniform vec2 stride;
void main(){
  vec2 d=stride/vec2(textureSize(picture,0));
  vec3 sum=texture(picture,v_uv).rgb*.16;
  for(int i=0;i<12;i++){float a=float(i)*2.39996,r=sqrt((float(i)+.5)/12.); sum+=.07*texture(picture,v_uv+vec2(cos(a),sin(a))*r*d).rgb;}
  color=vec4(sum,1.);
}`;
export const FILM = head + `
uniform sampler2D picture, near, far;
uniform float tick;
float hash(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
void main(){
  vec3 light=texture(picture,v_uv).rgb*.94+texture(near,v_uv).rgb*.05+texture(far,v_uv).rgb*.035;
  vec2 q=v_uv-.5;
  light*=1.10-.80*smoothstep(.04,.50,dot(q,q));
  // The tube as a camera sees it: a cool white, and strong green leaking into the other two.
  vec3 seen=light.r*vec3(.86,.040,.025)+light.g*vec3(.115,.96,.200)+light.b*vec3(.030,.012,1.02);
  vec3 c=1.-exp(-seen*1.15);
  c=max(pow(max(c,0.),vec3(1./2.05))-.034,0.)/.966;
  color=vec4(c+(1./255.)*(hash(gl_FragCoord.xy+tick)-.5),1.);
}`;
