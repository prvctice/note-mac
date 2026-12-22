import * as T from '../shared-pool/vendor/three.module.js';
import {THEMES,createThemeDirector} from './themes.js';
import {createConstellationLogo} from './logo.js?v=drift2';
import {createConstellationTim} from './tim.js';
import {createOrbLight,fitCentreCamera} from './orb-light.js';
import {NoteSceneQuality} from '../../src/core/scene-quality.js';
import {createConstellationVoices} from './rust-voices.js';

// Constellation: a reactive 3D globe of dotted lines built from "pure light
// particles" -- soft discs with saturated rims and white-hot cores, additive
// into a half-float HDR target, phosphor persistence, heavy tight+wide
// bloom, a colour-reversal tone curve, fine grain, CRT beam/scanline/
// misconvergence character, on a deep violet-navy ground.
//
// Geometry/patterns: each bead has a STABLE identity -- (lineIdx, t),
// assigned once at init -- and its PATTERN (home) position under any of six
// arrangements (meridians, latitude rings, loxodromes, wavy meridians,
// nested shells, harmonic curves) is a pure function of that identity.
// Morphing between two patterns is a per-bead blend, staggered by `t` so a
// change ripples pole-to-pole. Colour is assigned once per bead and never
// changes, so identity reads consistently as the globe reshapes.
//
// Reactivity: every note stirs a smooth FLOW FIELD on the sphere surface --
// a tangential vortex (swirl) plus a gentle convergence toward the note's
// point -- that ADVECTS each bead away from its pattern position. Beads are
// individually, continuously carried by the field (GPU ping-pong state
// textures, one texel per bead: offset xyz + energy, and a low-pass-
// filtered flow velocity xyz), then pulled back to their pattern position
// by a soft, over-damped (non-oscillating) return. The field's strength
// eases in over ~150-250ms and eases out over 1.5-3s after release, never a
// position jump. There is no global whole-globe bounce/lobe deformation --
// activity stays local and granular, and motion stays smooth (no per-bead
// white noise, no fast trembles): neighbouring beads move coherently, like
// a current in water, not like independent agitated points.
//
// `frame()` never allocates and never loops over beads -- the sim pass
// (GPU) does all per-bead work; the only per-frame CPU loop is over
// currently-held notes (bounded by polyphony, not bead count).

const clamp=(v:number,a=0,b=1)=>Math.max(a,Math.min(b,v));
const damp=(a:number,b:number,k:number,dt:number)=>a+(b-a)*(1-Math.exp(-k*dt));
const rand=(seed:number)=>{const x=Math.sin(seed*127.1+311.7)*43758.5453;return x-Math.floor(x);};

const BEADS_PER_LINE=120,NUM_LINES=40; // state texture is BEADS_PER_LINE x NUM_LINES: one texel per bead
const STATE_W=BEADS_PER_LINE,STATE_H=NUM_LINES;
const BAND_COUNT=8;
const VOICE_COUNT=16;
const REF_RADIUS=340; // bead sizes authored in px at this reference sphere radius
const PATTERN_NAMES=['meridians','latitude','loxodrome','wavy','shells','harmonic'];
const MORPH_DURATION=1.7,MORPH_STAGGER=0.6; // seconds; stagger is the pole-to-pole ripple portion
const SIM_HZ=90,SIM_MAX_SUBSTEPS=4;

// Pole -> equator colour bands (mirrored), stable per bead by its own `t`.
// The vermilion (equator) band is kept intentionally THIN/sparse -- a
// heavy solid block there reads as a dominating stripe, not the target's
// scattered overexposed highlight.
const BAND_DEFS=[
 {key:'pinkwhite', color:[1.45,0.55,0.85], hot:[1.75,1.62,1.68], sizePx:6.5, bright:1.05},
 {key:'lilac',     color:[0.60,0.56,1.28], hot:[1.65,1.60,1.75], sizePx:4.8, bright:0.85},
 {key:'cobalt',    color:[0.22,0.30,1.35], hot:[1.35,1.42,1.75], sizePx:5.5, bright:0.78},
 {key:'turquoise', color:[0.22,0.85,1.05], hot:[1.55,1.68,1.72], sizePx:5.2, bright:0.75},
 {key:'palecyan',  color:[0.55,1.05,1.10], hot:[1.65,1.70,1.72], sizePx:5.0, bright:0.75},
 {key:'gold',      color:[1.30,0.95,0.22], hot:[1.70,1.55,1.10], sizePx:3.8, bright:0.70},
 {key:'yellowgrn', color:[0.72,1.25,0.18], hot:[1.55,1.78,1.10], sizePx:3.6, bright:0.68},
 {key:'vermilion', color:[1.55,0.30,0.08], hot:[1.75,1.15,0.30], sizePx:5.3, bright:0.82},
];
function bandForT(t:number){
 const d=Math.abs(t-0.5)*2; // 0 at equator, 1 at poles
 if(d>0.90)return 0; if(d>0.80)return 1; if(d>0.66)return 2; if(d>0.52)return 3;
 if(d>0.38)return 4; if(d>0.24)return 5; if(d>0.05)return 6; return 7; // vermilion: narrow band (d<=0.05)
}

// Colourways ("stocks": band colours, hot cores, ground, halation tint,
// pole, logo tint) live in ./themes.js; BAND_DEFS above keeps only the
// per-band bead SIZE/brightness (its colours are 1972's, mirrored there).
// Deep violet-navy ground, measured off the target's edges (1972's).
const BASE_COLOR=THEMES['1972'].ground;

// ---- shared GLSL: pattern geometry, used by the sim pass and the render
// vertex shader alike, so a bead's "home" position is computed identically
// in both places. ----
const patternGLSL=`
// Gyroscope shells: each of the three nested 'shells' spheres (inner,
// middle, outer = mod(lineIdx,3) 0/1/2) carries its own orientation,
// integrated on the CPU (identity while aligned). Column 1 of each matrix is
// that shell's pole axis; uShellSpin holds each shell's accumulated spin
// angle about it (used to carry note eddies/waves along with the shell).
uniform mat3 uShellRot[3];
uniform vec3 uShellSpin;
// Set by homeDir() for the bead being shaded: how much of it is currently
// a 'shells' bead (0..1 through a morph) and which shell it belongs to.
float gShellW=0.0,gShellIdx=0.0;
mat3 shellRot(float g){return g<0.5?uShellRot[0]:(g<1.5?uShellRot[1]:uShellRot[2]);}
vec3 sphDir(float theta,float phi){return vec3(sin(theta)*cos(phi),cos(theta),sin(theta)*sin(phi));}
vec3 patternDir(int pat,float lineIdx,float t){
 float az=lineIdx/float(${NUM_LINES})*6.28318530718;
 if(pat==0){ return sphDir(t*3.14159265359,az); }
 else if(pat==1){ float theta=az*0.5; float phi=t*6.28318530718; return sphDir(theta,phi); }
 else if(pat==2){ float theta=t*3.14159265359; float phi=az+t*2.6*6.28318530718; return sphDir(theta,phi); }
 else if(pat==3){ float theta=t*3.14159265359; float phi=az+0.34*sin(6.0*theta+lineIdx*0.35); return sphDir(theta,phi); }
 else if(pat==4){ return shellRot(mod(lineIdx,3.0))*sphDir(t*3.14159265359,az); }
 else { float theta=1.5707963+0.56*sin(t*6.28318530718*2.0+lineIdx*0.35); float phi=az+t*1.35*6.28318530718; return sphDir(theta,phi); }
}
float patternRadiusMul(int pat,float lineIdx){
 if(pat==4){ float g=mod(lineIdx,3.0); return g<0.5?0.68:(g<1.5?0.84:1.0); }
 return 1.0;
}
vec3 homeDir(float lineIdx,float t,float patFromF,float patToF,float morphProgress,out float radMul){
 int patFrom=int(patFromF+0.5),patTo=int(patToF+0.5);
 float localProgress=clamp((morphProgress-t*${MORPH_STAGGER.toFixed(3)})/(1.0-${MORPH_STAGGER.toFixed(3)}),0.0,1.0);
 float w=smoothstep(0.0,1.0,localProgress);
 vec3 dirFrom=patternDir(patFrom,lineIdx,t);
 vec3 dirTo=patFrom==patTo?dirFrom:patternDir(patTo,lineIdx,t);
 radMul=mix(patternRadiusMul(patFrom,lineIdx),patternRadiusMul(patTo,lineIdx),w);
 gShellW=(patFrom==4?1.0-w:0.0)+(patTo==4?w:0.0);
 gShellIdx=mod(lineIdx,3.0);
 return normalize(mix(dirFrom,dirTo,w));
}`;
// A note's eddy/wave centre as seen by the current bead: on a spinning
// shell it rides along with that shell's own spin (rotated about the
// shell's pole axis by however far the shell has turned since the note
// began), so a wave still reads as a ring sweeping over THAT sphere.
// Needs patternGLSL + voiceUniformsGLSL declared first.
const shellVoiceGLSL=`
vec3 voiceDirAt(int i){
 vec3 v=uVoiceDir[i];
 if(gShellW<=0.0)return v;
 vec3 a;float d;
 if(gShellIdx<0.5){a=uShellRot[0][1];d=uShellSpin.x-uVoiceShellSpin[i].x;}
 else if(gShellIdx<1.5){a=uShellRot[1][1];d=uShellSpin.y-uVoiceShellSpin[i].y;}
 else{a=uShellRot[2][1];d=uShellSpin.z-uVoiceShellSpin[i].z;}
 d*=gShellW;
 float c=cos(d),s=sin(d);
 return v*c+cross(a,v)*s+a*dot(a,v)*(1.0-c);
}`;

// ---- shared GLSL: the voice uniform arrays, declared identically (and
// only once each) wherever they're needed -- the sim passes (for the flow
// field) and the render vertex shader (for the instant onset flash). ----
const voiceUniformsGLSL=`
uniform vec3 uVoiceDir[${VOICE_COUNT}];
uniform float uVoiceOnset[${VOICE_COUNT}],uVoiceRelease[${VOICE_COUNT}],uVoiceAmp[${VOICE_COUNT}],uVoiceFootprint[${VOICE_COUNT}],uVoiceSwirl[${VOICE_COUNT}],uVoiceOnsetEase[${VOICE_COUNT}],uVoiceReleaseEase[${VOICE_COUNT}];
// Stadium-wave ripple params (onset-only, independent of hold/release):
// per-voice travel speed (rad/s), crest width (rad) and peak radial lift
// (fraction of R), set once at allocateVoice() time from pitch+velocity.
uniform float uWaveSpeed[${VOICE_COUNT}],uWaveWidth[${VOICE_COUNT}],uWaveAmp[${VOICE_COUNT}];
// Each gyroscope shell's spin angle at the note's onset (see shellVoiceGLSL).
uniform vec3 uVoiceShellSpin[${VOICE_COUNT}];
`;

// ---- shared GLSL: the flow field a bead feels at position `p` (its own
// home direction), summed over the idle ambient current and up to
// VOICE_COUNT note-driven vortices. Every term is a smooth, continuous
// function of position and time -- no per-bead hashing -- so neighbouring
// beads always feel nearly identical field values and move coherently. ----
const flowFieldGLSL=`
uniform float uTime;
${voiceUniformsGLSL}
${shellVoiceGLSL}
vec3 idleField(vec3 p,float t){
 vec3 axis=normalize(vec3(sin(t*0.031),cos(t*0.026)*0.8+0.3,sin(t*0.021+1.7)));
 vec3 tangent=cross(axis,p);
 return tangent*0.028;
}
vec3 voiceField(vec3 p,int i,float t){
 float age=t-uVoiceOnset[i];
 if(age<0.0)return vec3(0.0);
 float attack=smoothstep(0.0,uVoiceOnsetEase[i],age);
 float relAge=t-uVoiceRelease[i];
 float rel=clamp(1.0-relAge/uVoiceReleaseEase[i],0.0,1.0);
 float envelope=attack*rel;
 if(envelope<=0.0008)return vec3(0.0);
 vec3 v=voiceDirAt(i);
 float ang=acos(clamp(dot(p,v),-1.0,1.0));
 float fp=uVoiceFootprint[i];
 float spatial=exp(-(ang*ang)/(2.0*fp*fp));
 vec3 swirl=cross(v,p); float sl=length(swirl); swirl=sl>1e-4?swirl/sl:vec3(0.0);
 vec3 conv=v-p*dot(v,p); float cl=length(conv); conv=cl>1e-4?conv/cl:vec3(0.0);
 float amp=uVoiceAmp[i];
 return envelope*spatial*amp*(uVoiceSwirl[i]*swirl+0.38*conv);
}
vec3 flowField(vec3 p,float t){
 vec3 f=idleField(p,t);
 for(int i=0;i<${VOICE_COUNT};i++)f+=voiceField(p,i,t);
 return f;
}`;

// ---- GPU simulation: two tiny full-screen passes (one bead per texel,
// STATE_W x STATE_H) advance (a) offset+energy and (b) a low-pass-filtered
// flow velocity, by a FIXED substep dt. Both read the same pre-update
// state, so order between the two passes doesn't matter. ----
const simVertex=`varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}`;
const simOffsetFragment=`
precision highp float;
varying vec2 vUv;
uniform sampler2D uOffsetTex,uVelTex;
uniform float uDt,uPatternFrom,uPatternTo,uMorphProgress;
${patternGLSL}
${flowFieldGLSL}
void main(){
 vec4 prevO=texture2D(uOffsetTex,vUv);
 vec4 prevV=texture2D(uVelTex,vUv);
 float b=floor(vUv.x*${STATE_W.toFixed(1)});
 float lineIdx=floor(vUv.y*${STATE_H.toFixed(1)});
 float t=b/(${STATE_W.toFixed(1)}-1.0);
 float radMul;
 vec3 home=homeDir(lineIdx,t,uPatternFrom,uPatternTo,uMorphProgress,radMul);
 // Smooth (low-frequency, NOT per-bead hash) variation so neighbours ease
 // back at very slightly different -- but continuously varying -- rates.
 float smoothVar=0.9+0.1*sin(lineIdx*0.17)*cos(t*2.4);
 float returnTau=1.15*smoothVar;
 vec3 newOffset=prevO.xyz+(prevV.xyz-prevO.xyz/returnTau)*uDt;
 // Keep the offset purely TANGENTIAL to the bead's home direction (flow
 // only ever moves a bead ALONG the surface, never off it) and soft-cap
 // its magnitude (tanh saturation, never a hard clamp) so stacking several
 // voices can never tear the lines apart or bulge the silhouette -- it
 // just makes richer interacting eddies. maxOffset=0.55 caps the geodesic
 // deviation at ~0.5 rad once the render pass re-projects onto the sphere.
 newOffset-=home*dot(newOffset,home);
 float offMag=length(newOffset);
 float maxOffset=0.72;
 float cappedMag=maxOffset*tanh(offMag/maxOffset);
 newOffset*=offMag>1e-5?(cappedMag/offMag):1.0;
 float activity=length(prevV.xyz);
 float newEnergy=max(prevO.a*exp(-uDt*2.6),clamp(activity*1.8,0.0,1.0));
 gl_FragColor=vec4(newOffset,newEnergy);
}`;
const simVelFragment=`
precision highp float;
varying vec2 vUv;
uniform sampler2D uOffsetTex,uVelTex;
uniform float uDt,uPatternFrom,uPatternTo,uMorphProgress;
${patternGLSL}
${flowFieldGLSL}
void main(){
 vec4 prevV=texture2D(uVelTex,vUv);
 float b=floor(vUv.x*${STATE_W.toFixed(1)});
 float lineIdx=floor(vUv.y*${STATE_H.toFixed(1)});
 float t=b/(${STATE_W.toFixed(1)}-1.0);
 float radMul;
 vec3 home=homeDir(lineIdx,t,uPatternFrom,uPatternTo,uMorphProgress,radMul);
 vec3 field=flowField(home,uTime);
 // Low-pass filter the field into a "current velocity" -- this is what
 // keeps onset/offset smooth (no per-frame jumps) on top of the field's
 // own eased envelope.
 float velTau=0.16;
 vec3 newVel=prevV.xyz+(field-prevV.xyz)/velTau*uDt;
 gl_FragColor=vec4(newVel,0.0);
}`;

const pointVertex=`
attribute float aLineIdx,aT,aBand,aSeed,aExpo;
attribute vec2 aStateUV;
uniform sampler2D uOffsetTex;
uniform float uTime,uSizeScale,uDensity;
uniform vec2 uResolution;
uniform float uSphereRadiusPx,uYaw,uTilt;
uniform float uPatternFrom,uPatternTo,uMorphProgress;
uniform vec3 uBandColor[${BAND_COUNT}];
uniform vec3 uBandHot[${BAND_COUNT}];
uniform float uBandSize[${BAND_COUNT}];
uniform float uBandBright[${BAND_COUNT}];
uniform float uDoubletAngle,uDoubletWeight2,uDoubletOffsetMul;
uniform float uProjA,uProjB;
${voiceUniformsGLSL}
varying vec3 vColor,vHot;
varying float vAlpha,vFlash;
${patternGLSL}
${shellVoiceGLSL}
// Instant onset light: on noteOn, beads within the voice's footprint flare
// on the VERY FIRST FRAME (a leading edge already covers nearby beads at
// age=0) and the glow visibly spreads outward over ~150-225ms, decaying
// over ~1s -- independent of (much slower) flow-field motion, so the note
// is seen immediately even before anything has had time to move. Kept
// deliberately gentle (see main()) so it reads as the bead's own colour
// deepening, not a wash of white -- only the pre-existing hot cores clip
// to white.
float flashAt(vec3 p){
 float total=0.0;
 for(int i=0;i<${VOICE_COUNT};i++){
  float age=uTime-uVoiceOnset[i];
  if(age<0.0||age>1.3)continue;
  float ang=acos(clamp(dot(p,voiceDirAt(i)),-1.0,1.0));
  // Spread radius trimmed ~25% from its original reach.
  float spread=uVoiceFootprint[i]*0.75*clamp(age/0.22,0.0,1.35);
  float reach=smoothstep(spread+0.24,spread-0.06,ang);
  float decay=exp(-age*3.2);
  total+=uVoiceAmp[i]*reach*decay;
 }
 return clamp(total,0.0,1.0);
}
// Stadium wave: each note-on launches a ring that expands outward from the
// voice's point across the WHOLE globe (all the way to the antipode) over
// ~1.5-2.5s (pitch sets speed/width/height). As the ring's crest crosses a
// bead, that bead lifts radially outward then settles back -- a smooth
// raised-cosine profile in ANGLE from the travelling ring position, which
// is inherently a smooth up-then-down bump in TIME too (no separate
// attack/decay envelope needed, and no snapping: the cosine's derivative is
// exactly zero at both edges of the crest). Onset-only: unaffected by
// uVoiceRelease, so it plays out once regardless of how long the note is
// held. A tiny per-(bead,voice) timing jitter keeps it reading as
// individual particles rather than one rigid ring.
float hash1(float n){return fract(sin(n)*43758.5453123);}
void waveAt(vec3 p,float seed,out float radialFrac,out float crestGlow){
 float totalRad=0.0,totalGlow=0.0;
 for(int i=0;i<${VOICE_COUNT};i++){
  float age=uTime-uVoiceOnset[i];
  if(age<0.0||age>3.0)continue;
  float jitter=(hash1(seed*131.0+float(i)*17.7)-0.5)*0.04; // +/-20ms
  float effAge=max(age+jitter,0.0);
  float ang=acos(clamp(dot(p,voiceDirAt(i)),-1.0,1.0));
  float width=uWaveWidth[i];
  float half1=width*0.5;
  float travel=uWaveSpeed[i]*effAge;
  float d1=abs(ang-travel);
  float main=d1<half1?0.5*(1.0+cos(d1/half1*3.14159265)):0.0;
  // Optional faint second crest trailing behind the main one.
  float travel2=travel-1.6*width;
  float half2=half1*0.85;
  float d2=abs(ang-travel2);
  float trail=(travel2>0.0&&d2<half2)?0.5*(1.0+cos(d2/half2*3.14159265))*0.35:0.0;
  float distFade=exp(-ang*0.55); // gentle fade with distance from the note
  float shape=(main+trail)*distFade;
  totalRad+=uWaveAmp[i]*shape;
  totalGlow+=shape;
 }
 // Soft cap (tanh, not a hard clamp) so several overlapping rings interfere
 // richly instead of ever tearing the silhouette.
 radialFrac=0.12*tanh(totalRad/0.12);
 crestGlow=clamp(totalGlow,0.0,1.0);
}
void main(){
 if(aSeed>uDensity){gl_Position=vec4(2.0,2.0,0.0,1.0);gl_PointSize=0.0;vAlpha=0.0;vColor=vec3(0.0);return;}
 int band=int(aBand+0.5);
 float radMul;
 vec3 dirBlend=homeDir(aLineIdx,aT,uPatternFrom,uPatternTo,uMorphProgress,radMul);
 vec4 state=texture2D(uOffsetTex,aStateUV);
 // Re-project onto the sphere surface (radius radMul), allowing at most
 // +/-3% radial variation -- flow only ever bends a bead ALONG the
 // surface, it never lets it drift off the globe or bulge the silhouette.
 vec3 rawWorld=dirBlend*radMul+state.xyz;
 float rawLen=length(rawWorld);
 float targetLen=clamp(rawLen,radMul*0.97,radMul*1.03);
 vec3 world=rawLen>1e-5?rawWorld*(targetLen/rawLen):dirBlend*radMul;
 float energy=clamp(state.a,0.0,1.0);
 float flash=flashAt(dirBlend);
 // Stadium wave: an independent radial lift, layered on AFTER the flow
 // offset's own +/-3% clamp above (relaxed only for this term -- the flow
 // offset itself stays tangential and clamped as before).
 float waveRad,waveGlow;
 waveAt(dirBlend,aSeed,waveRad,waveGlow);
 world*=(1.0+waveRad);

 float cy=cos(uYaw),sy=sin(uYaw);
 vec3 p1=vec3(world.x*cy-world.z*sy,world.y,world.x*sy+world.z*cy);
 float ct=cos(uTilt),st=sin(uTilt);
 vec3 p2=vec3(p1.x,p1.y*ct-p1.z*st,p1.y*st+p1.z*ct);

 float camDist=2.6;
 float viewZ=max(0.35,camDist-p2.z);
 float persp=camDist/viewZ;
 float pxPixels=p2.x*persp*uSphereRadiusPx;
 float pyPixels=p2.y*persp*uSphereRadiusPx;

 // Depth cue relative to the bead's OWN sphere (radMul is 1 except for the
 // nested shells), so each shell's back half dims as the whole globe's does.
 float depthCue=clamp((p2.z/radMul*0.5)+0.5,0.0,1.0);
 // Note response is a gentle lift, capped so stacked voices never wash the
 // bead's colour out to white or swell it past its line. The wave's crest
 // folds into the SAME capped sum (waveGlow term) rather than adding a new
 // uncapped boost, so the user-tuned 0.75/0.25 ceilings still hold exactly.
 float lift=min(energy*0.6+flash*0.45+waveGlow*0.5,0.75);
 float brightMul=mix(0.38,1.0,depthCue)*(1.0+lift);
 float sizeMul=mix(0.58,1.0,depthCue)*clamp(persp,0.7,1.55)*(1.0+min(energy*0.2+flash*0.08+waveGlow*0.1,0.25));

 float offPx=uBandSize[band]*uDoubletOffsetMul*step(0.5,aExpo);
 float ndcX=pxPixels*(2.0/uResolution.x)+cos(uDoubletAngle)*offPx*(2.0/uResolution.x);
 float ndcY=pyPixels*(2.0/uResolution.y)+sin(uDoubletAngle)*offPx*(2.0/uResolution.y);
 // Real hardware depth, matching the centre badge's camera (uProjA/uProjB
 // come from its projection matrix), so the depth test against the badge
 // is exact. x/y are the same final NDC as before, pre-multiplied by viewZ
 // so the GPU's own divide by w=viewZ restores them; only z is new.
 gl_Position=vec4(ndcX*viewZ,ndcY*viewZ,-uProjA*viewZ+uProjB,viewZ);
 gl_PointSize=max(1.5,uBandSize[band]*uSizeScale*sizeMul);

 float expoW=aExpo<0.5?1.0:uDoubletWeight2;
 float twinkle=0.90+0.10*sin(aSeed*97.0+uTime*2.0);
 vAlpha=expoW*uBandBright[band]*brightMul*twinkle;
 vColor=uBandColor[band];
 vHot=uBandHot[band];
 vFlash=flash;
}`;
const pointFragment=`
precision highp float;
varying vec3 vColor,vHot;varying float vAlpha,vFlash;
void main(){
 if(vAlpha<=0.0)discard;
 vec2 p=gl_PointCoord*2.0-1.0;
 float d=length(p);
 if(d>1.3)discard;
 // Fuzzier optical disc: broad soft shoulder (allows dense beads to
 // partially merge) but still a flat-ish bright core.
 float body=smoothstep(1.20,0.14,d);
 float core=smoothstep(0.50,0.0,d);
 // Flash deepens/intensifies the bead's OWN colour (a pure scalar multiply
 // preserves hue) instead of pushing it toward white -- only the existing
 // hot-core mix (unaffected by vFlash) ever clips to white.
 vec3 richColor=vColor*(1.0+vFlash*0.5);
 vec3 hot=mix(richColor,vHot,core*core*1.1);
 float a=body*vAlpha;
 gl_FragColor=vec4(hot*a,a);
}`;
const quadVertex=`varying vec2 vUv;void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}`;
const bloomBlurFragment=`
precision highp float;varying vec2 vUv;uniform sampler2D uMap;uniform vec2 uStep;uniform float uThreshold;
void main(){
 vec3 sum=vec3(0.0);
 float weights[5];weights[0]=0.227027;weights[1]=0.1945946;weights[2]=0.1216216;weights[3]=0.054054;weights[4]=0.016216;
 for(int i=-4;i<=4;i++){
  float wgt=weights[i<0?-i:i];
  vec3 c=texture2D(uMap,vUv+uStep*float(i)).rgb;
  sum+=max(c-vec3(uThreshold),vec3(0.0))*wgt;
 }
 gl_FragColor=vec4(sum,1.0);
}`;
const blurFragment=`
precision highp float;varying vec2 vUv;uniform sampler2D uMap;uniform vec2 uStep;
void main(){
 vec3 sum=texture2D(uMap,vUv).rgb*0.227027;
 float weights[4];weights[0]=0.1945946;weights[1]=0.1216216;weights[2]=0.054054;weights[3]=0.016216;
 for(int i=1;i<=4;i++){vec2 d=uStep*float(i);sum+=(texture2D(uMap,vUv+d).rgb+texture2D(uMap,vUv-d).rgb)*weights[i-1];}
 gl_FragColor=vec4(sum,1.0);
}`;
// Phosphor persistence: exponential moving average of the raw scene into a
// history buffer, so static content keeps its own brightness (no
// unbounded build-up) while moving beads leave a smooth, continuous trail.
const persistFragment=`
precision highp float;varying vec2 vUv;
uniform sampler2D uScene,uHistory;uniform float uDecay;
void main(){
 vec3 s=texture2D(uScene,vUv).rgb;
 vec3 h=texture2D(uHistory,vUv).rgb;
 gl_FragColor=vec4(mix(s,h,uDecay),1.0);
}`;
const compositeFragment=`
precision highp float;varying vec2 vUv;
uniform sampler2D uScene,uBloomTight,uBloomWide;uniform float uGlow,uFilm,uTime,uClean;uniform vec2 uResolution,uSoftStep;uniform vec3 uBloomTint;
float hash(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}
vec3 softScene(vec2 uv){
 // Anisotropic (beam-spread) blur: wider horizontally than vertically.
 vec2 stepX=vec2(uSoftStep.x*1.3,0.0),stepY=vec2(0.0,uSoftStep.y);
 vec3 s=texture2D(uScene,uv).rgb*0.4;
 s+=texture2D(uScene,uv+stepX).rgb*0.15;
 s+=texture2D(uScene,uv-stepX).rgb*0.15;
 s+=texture2D(uScene,uv+stepY).rgb*0.15;
 s+=texture2D(uScene,uv-stepY).rgb*0.15;
 return s;
}
void main(){
 float tick=uTime*20.0;
 vec2 weave=vec2(sin(tick*1.71),cos(tick*2.33))*0.0005*(0.3+uFilm)*uClean;
 vec2 uv=vUv+weave;
 // Faint RGB convergence misregistration (a CRT beam alignment artefact).
 vec2 caPx=vec2(0.8,0.0)/uResolution;
 vec3 scene;
 scene.r=softScene(uv+caPx).r;
 scene.g=softScene(uv).g;
 scene.b=softScene(uv-caPx).b;
 vec3 bloomT=texture2D(uBloomTight,uv).rgb;
 vec2 caOff=uSoftStep*2.4;
 vec3 bloomW=vec3(texture2D(uBloomWide,uv+caOff).r,texture2D(uBloomWide,uv).g,texture2D(uBloomWide,uv-caOff).b);
 // The wide bloom carries the theme's halation fringe tint (1972: white,
 // i.e. unchanged); the tight bloom stays neutral so it never double-tints.
 vec3 c=scene+bloomT*uGlow*0.80+bloomW*uGlow*1.15*uBloomTint;
 c=1.0-exp(-c*1.75);
 c=pow(max(c,vec3(0.0)),vec3(0.92));
 float g=dot(c,vec3(0.28,0.60,0.12));
 c=mix(vec3(g),c,1.22);
 // Subtle scanline + shadow-mask, visible only where the image is already
 // bright (never lifts the dark ground between lines).
 float brightWeight=smoothstep(0.12,0.55,g);
 float scan=0.5+0.5*sin(gl_FragCoord.y*3.14159265*0.9);
 float maskX=mod(gl_FragCoord.x,3.0);
 float mask=0.88+0.12*step(1.5,maskX);
 c*=1.0-brightWeight*0.10*(1.0-scan);
 c*=mix(1.0,mask,brightWeight*0.5);
 vec2 grainCell=floor(gl_FragCoord.xy/1.05);
 float grain=hash(grainCell+tick*vec2(13.0,71.0))-0.5;
 float fine=hash(grainCell*1.7-tick*vec2(31.0,17.0))-0.5;
 c+=(grain*0.028+fine*0.012)*(0.30+uFilm)*(0.4+sqrt(max(g,0.0)))*uClean;
 vec2 speckGrid=uv*vec2(150.0,105.0);
 vec2 sc=floor(speckGrid);
 vec2 scf=fract(speckGrid)-0.5;
 float speckSeed=hash(sc+floor(tick/9.0)*vec2(41.3,7.7));
 float speckOn=step(0.9975,speckSeed);
 float speckShape=smoothstep(0.42,0.0,length(scf));
 c+=speckOn*speckShape*0.5*(0.25+uFilm)*uClean;
 // Gentle curvature vignette.
 vec2 dd=(vUv-0.5)*vec2(0.90,1.0);
 float vig=dot(dd,dd);
 c*=1.0-pow(vig,1.15)*0.30;
 // Very slight smooth flicker (<=2%).
 float flicker=1.0+(0.012*sin(uTime*7.3)+0.008*sin(uTime*3.1+1.3))*uClean;
 c*=flicker;
 gl_FragColor=vec4(clamp(c,0.0,1.0),1.0);
}`;

function buildAttributes(){
 const total=NUM_LINES*BEADS_PER_LINE;
 const exposures=2;
 const count=total*exposures;
 const aLineIdx=new Float32Array(count),aT=new Float32Array(count),aBand=new Float32Array(count),
  aSeed=new Float32Array(count),aExpo=new Float32Array(count),position=new Float32Array(count*3),
  aStateUV=new Float32Array(count*2);
 let i=0;
 for(let li=0;li<NUM_LINES;li++){
  for(let b=0;b<BEADS_PER_LINE;b++){
   const t=b/(BEADS_PER_LINE-1);
   const band=bandForT(t);
   const seed=rand(li*911+b*7.3+1);
   const u=(b+0.5)/STATE_W,v=(li+0.5)/STATE_H;
   for(let e=0;e<exposures;e++){
    aLineIdx[i]=li;aT[i]=t;aBand[i]=band;aSeed[i]=seed;aExpo[i]=e;
    aStateUV[i*2]=u;aStateUV[i*2+1]=v;i++;
   }
  }
 }
 return{aLineIdx,aT,aBand,aSeed,aExpo,aStateUV,position,count};
}

/** The settings this scene reads (getSettings() may return nothing before the store is ready). */
interface ConstellationSettings{
 constellationPattern?:string;constellationStock?:string;constellationCenter?:string;
 constellationGlow?:number;constellationExposures?:number;constellationRotation?:number;constellationDensity?:number;constellationFilm?:number;
 constellationFreeze?:boolean;constellationClean?:boolean;
 /** Test-only (deterministic captures). */
 constellationDriftSeed?:number|string|null;constellationDriftHold?:number|string|null;
}

export function create(canvas:HTMLCanvasElement,getSettings:()=>ConstellationSettings|null|undefined){
 const voices=createConstellationVoices();
 let ownedOrb:ReturnType<typeof createOrbLight>|undefined;
 try{
 canvas.dataset.voiceBackend=voices.backend;
 canvas.dataset.revision='constellation-flow-1';
 const renderer=new T.WebGLRenderer({canvas,antialias:false,alpha:false});
 renderer.autoClear=false;renderer.outputColorSpace=T.LinearSRGBColorSpace;
 const scene=new T.Scene(),camera=new T.Camera();
 // The centre NOTE badge has its own scene + perspective camera, fitted in
 // resize() to the points' hand-rolled projection, and is drawn into `main`
 // first each frame so it writes real depth; the (additive, depth-write-off)
 // points are then depth-tested against it. near/far are fixed, so the
 // uProjA/uProjB depth constants below never change.
 const logoScene=new T.Scene();
 const logoCamera=new T.PerspectiveCamera(40,1,0.5,10);
 logoCamera.position.set(0,0,2.6);logoCamera.lookAt(0,0,0);logoCamera.updateProjectionMatrix();
 // What floats at the centre (setting `constellationCenter`: 'logo' default,
 // 'tim', 'none'); each is created lazily on first use and lit only by
 // the shared orb light.
 const orb=createOrbLight(T.Vector3);ownedOrb=orb;
 canvas.dataset.orbLightBackend=orb.backend;
 let logo:ReturnType<typeof createConstellationLogo>|null=null,tim:ReturnType<typeof createConstellationTim>|null=null;
 const postScene=new T.Scene(),postCamera=new T.Camera(),quad=new T.Mesh(new T.PlaneGeometry(2,2));postScene.add(quad);
 const target=(w=1,h=1)=>new T.WebGLRenderTarget(w,h,{type:T.HalfFloatType,depthBuffer:false,stencilBuffer:false});
 const stateTarget=()=>new T.WebGLRenderTarget(STATE_W,STATE_H,{type:T.HalfFloatType,depthBuffer:false,stencilBuffer:false,minFilter:T.NearestFilter,magFilter:T.NearestFilter,wrapS:T.ClampToEdgeWrapping,wrapT:T.ClampToEdgeWrapping});
 const main=new T.WebGLRenderTarget(1,1,{type:T.HalfFloatType,depthBuffer:true,stencilBuffer:false});
 const bloomA=target(),bloomB=target(),bloomC=target(),bloomD=target();
 const history=[target(),target()];
 const offsetState=[stateTarget(),stateTarget()],velState=[stateTarget(),stateTarget()];
 let simRead=0;
 const clearColor=new T.Color(BASE_COLOR[0],BASE_COLOR[1],BASE_COLOR[2]);

 const attrs=buildAttributes();
 const geometry=new T.BufferGeometry();
 geometry.setAttribute('position',new T.BufferAttribute(attrs.position,3));
 geometry.setAttribute('aLineIdx',new T.BufferAttribute(attrs.aLineIdx,1));
 geometry.setAttribute('aT',new T.BufferAttribute(attrs.aT,1));
 geometry.setAttribute('aBand',new T.BufferAttribute(attrs.aBand,1));
 geometry.setAttribute('aSeed',new T.BufferAttribute(attrs.aSeed,1));
 geometry.setAttribute('aExpo',new T.BufferAttribute(attrs.aExpo,1));
 geometry.setAttribute('aStateUV',new T.BufferAttribute(attrs.aStateUV,2));

 const bandSize=new Float32Array(BAND_COUNT),bandBright=new Float32Array(BAND_COUNT);
 BAND_DEFS.forEach((b,i)=>{bandSize[i]=b.sizePx;bandBright[i]=b.bright;});

 // Voice state lives in ONE set of plain arrays/Vector3s, shared by
 // reference across the render material and both sim materials' uniform
 // entries. Rust owns the voice state and writes these in place on note edges;
 // every shader that reads them (the sim passes' flow field, the render
 // pass's instant flash) sees the same values with no per-material sync.
 const voiceShared={
  uVoiceDir:Array.from({length:VOICE_COUNT},()=>new T.Vector3()),
  uVoiceOnset:new Array<number>(VOICE_COUNT).fill(0),
  uVoiceRelease:new Array<number>(VOICE_COUNT).fill(0),
  uVoiceAmp:new Array<number>(VOICE_COUNT).fill(0),
  uVoiceFootprint:new Array<number>(VOICE_COUNT).fill(0),
  uVoiceSwirl:new Array<number>(VOICE_COUNT).fill(0),
  uVoiceOnsetEase:new Array<number>(VOICE_COUNT).fill(0),
  uVoiceReleaseEase:new Array<number>(VOICE_COUNT).fill(0),
  uWaveSpeed:new Array<number>(VOICE_COUNT).fill(0),
  uWaveWidth:new Array<number>(VOICE_COUNT).fill(0),
  uWaveAmp:new Array<number>(VOICE_COUNT).fill(0),
  uVoiceShellSpin:Array.from({length:VOICE_COUNT},()=>new T.Vector3()),
 };
 // CPU-only: the band a voice's pitch lights (its latitude), so the centre
 // badge is lit in the colour of the notes being played.
 const voiceBand=new Array<number>(VOICE_COUNT).fill(0);
 voices.writeTo(voiceShared,voiceBand);
 const logoVoiceColor=(i:number)=>liveTheme.colors[voiceBand[i]];
 function voiceUniformEntries(){
  const o:Record<string,T.IUniform>={};
  for(const k in voiceShared)o[k]={value:voiceShared[k as keyof typeof voiceShared]};
  return o;
 }

 // -- gyroscope shells --
 // When 'shells' begins its three nested spheres share one vertical axis.
 // After ~5.5s each shell's pole axis tilts away to its own orientation
 // (eased by a critically damped spring, ~5s, no snap), then each shell
 // spins about that axis at its own rate/direction while the axis slowly
 // precesses, so the stacked poles separate and orbit like armillary
 // rings. Leaving 'shells' keeps them turning (easing down) through the
 // morph; once no bead is a shells bead any more the state resets unseen.
 // Order: inner, middle, outer (mod(lineIdx,3) = 0/1/2).
 const SHELL_GYRO=[
  {tilt:1.45,az:4.2,spin:0.30,prec:0.070},  // inner: near-horizontal axis, tumbling
  {tilt:1.22,az:2.3,spin:-0.19,prec:-0.050}, // middle: ~70deg the other way, counter-rotating
  {tilt:0.61,az:0.3,spin:0.11,prec:0.035},   // outer: ~35deg, slow
 ];
 const SHELL_DELAY=5.5,SHELL_EASE_W=1.1; // s before tilting; spring rate (~5s to settle)
 const shellRot=[new T.Matrix3(),new T.Matrix3(),new T.Matrix3()],shellSpin=new T.Vector3();
 const gyroPrec=[0,0,0],gyroSpin=[0,0,0];
 let gyroAmt=0,gyroVel=0,shellsSince=-1;
 const gyroAxis=new T.Vector3(),gyroTiltM=new T.Matrix4(),gyroSpinM=new T.Matrix4();
 function resetGyro(){
  gyroAmt=gyroVel=0;shellsSince=-1;
  for(let g=0;g<3;g++){gyroPrec[g]=gyroSpin[g]=0;shellRot[g].identity();}
  shellSpin.set(0,0,0);
  voices.resetShellSpins();voices.writeTo(voiceShared,voiceBand);
 }
 function updateGyro(dt:number){
  const target=morphing?nextPattern===4:currentPattern===4;
  const visible=target||(morphing&&currentPattern===4);
  if(!visible){if(shellsSince>=0||gyroAmt!==0)resetGyro();return;}
  if(target&&shellsSince<0)shellsSince=time;
  const aim=target&&time-shellsSince>=SHELL_DELAY?1:0;
  // Critically damped: starts and lands with zero velocity.
  const k=SHELL_EASE_W*SHELL_EASE_W,c=2*SHELL_EASE_W;
  gyroVel+=(k*(aim-gyroAmt)-c*gyroVel)*dt;gyroAmt=clamp(gyroAmt+gyroVel*dt,0,1.2);
  for(let g=0;g<3;g++){
   const G=SHELL_GYRO[g];
   gyroSpin[g]+=dt*G.spin*gyroAmt;gyroPrec[g]+=dt*G.prec*gyroAmt;
   // Tilt the pole axis away from vertical toward azimuth az+precession,
   // about the horizontal axis perpendicular to it (identity at amt 0),
   // then spin the shell about its own (tilted) pole.
   const beta=G.az+gyroPrec[g];
   gyroAxis.set(Math.sin(beta),0,-Math.cos(beta));
   gyroTiltM.makeRotationAxis(gyroAxis,G.tilt*gyroAmt);
   gyroSpinM.makeRotationY(gyroSpin[g]);
   gyroTiltM.multiply(gyroSpinM);
   shellRot[g].setFromMatrix4(gyroTiltM);
  }
  shellSpin.set(gyroSpin[0],gyroSpin[1],gyroSpin[2]);
 }

 // -- render (points) uniforms --
 const uniforms={
  uTime:{value:0},uSizeScale:{value:1},uDensity:{value:1.0},
  uResolution:{value:new T.Vector2(1,1)},
  uSphereRadiusPx:{value:200},uYaw:{value:0},uTilt:{value:0},
  uPatternFrom:{value:0},uPatternTo:{value:0},uMorphProgress:{value:1},
  uOffsetTex:{value:offsetState[0].texture},
  uBandColor:{value:BAND_DEFS.map(b=>new T.Vector3(...b.color))},
  uBandHot:{value:BAND_DEFS.map(b=>new T.Vector3(...b.hot))},
  uBandSize:{value:Array.from(bandSize)},
  uBandBright:{value:Array.from(bandBright)},
  uDoubletAngle:{value:-50*Math.PI/180},uDoubletWeight2:{value:0.55},uDoubletOffsetMul:{value:0.7},
  uProjA:{value:logoCamera.projectionMatrix.elements[10]},uProjB:{value:logoCamera.projectionMatrix.elements[14]},
  uShellRot:{value:shellRot},uShellSpin:{value:shellSpin},
  ...voiceUniformEntries(),
 };
 // -- colourway: the live (already crossfaded) theme from ./themes.js. A
 // stock change fades over ~1.5s; 'drift' cycles every theme on its own
 // clock. `liveTheme` is read-only here: band colours + hot cores go to the
 // bead shader, ground to the clear colour, halation tint to the wide
 // bloom; liveTheme.pole / .logoTint are there for the centre logo.
 // constellationDriftSeed/DriftHold are test-only (deterministic captures).
 const initSettings=getSettings()||{};
 const themeDirector=createThemeDirector({seed:initSettings.constellationDriftSeed,hold:initSettings.constellationDriftHold});
 let liveTheme=THEMES['1972'];
 function applyTheme(stock:string){
  liveTheme=themeDirector.update(time,stock);
  for(let i=0;i<BAND_COUNT;i++){
   const c=liveTheme.colors[i],h=liveTheme.hot[i];
   uniforms.uBandColor.value[i].set(c[0],c[1],c[2]);
   uniforms.uBandHot.value[i].set(h[0],h[1],h[2]);
  }
  clearColor.setRGB(liveTheme.ground[0],liveTheme.ground[1],liveTheme.ground[2]);
  compositeUniforms.uBloomTint.value.set(liveTheme.bloomTint[0],liveTheme.bloomTint[1],liveTheme.bloomTint[2]);
 }

 const material=new T.ShaderMaterial({
  uniforms,vertexShader:pointVertex,fragmentShader:pointFragment,
  // Depth-tested against the centre badge only; beads never write depth,
  // so they stay mutually additive and order-independent.
  transparent:true,depthTest:true,depthWrite:false,
  blending:T.CustomBlending,blendSrc:T.OneFactor,blendDst:T.OneFactor,blendEquation:T.AddEquation,
 });
 const points=new T.Points(geometry,material);points.frustumCulled=false;scene.add(points);

 // -- simulation (ping-pong state) materials --
 const simUniformsBase=()=>({
  uOffsetTex:{value:null as T.Texture|null},uVelTex:{value:null as T.Texture|null},uDt:{value:1/SIM_HZ},uTime:{value:0},
  uPatternFrom:{value:0},uPatternTo:{value:0},uMorphProgress:{value:1},
  uShellRot:{value:shellRot},uShellSpin:{value:shellSpin},
  ...voiceUniformEntries(),
 });
 const simOffsetUniforms=simUniformsBase();
 const simVelUniforms=simUniformsBase();
 const simOffsetMat=new T.ShaderMaterial({depthTest:false,depthWrite:false,uniforms:simOffsetUniforms,vertexShader:simVertex,fragmentShader:simOffsetFragment});
 const simVelMat=new T.ShaderMaterial({depthTest:false,depthWrite:false,uniforms:simVelUniforms,vertexShader:simVertex,fragmentShader:simVelFragment});

 // -- post chain materials --
 const bloomThresholdMat=new T.ShaderMaterial({depthTest:false,depthWrite:false,uniforms:{uMap:{value:main.texture},uStep:{value:new T.Vector2()},uThreshold:{value:0.40}},vertexShader:quadVertex,fragmentShader:bloomBlurFragment});
 const blurMat=new T.ShaderMaterial({depthTest:false,depthWrite:false,uniforms:{uMap:{value:bloomA.texture},uStep:{value:new T.Vector2()}},vertexShader:quadVertex,fragmentShader:blurFragment});
 const persistUniforms={uScene:{value:main.texture},uHistory:{value:history[0].texture},uDecay:{value:0.7}};
 const persistMat=new T.ShaderMaterial({depthTest:false,depthWrite:false,uniforms:persistUniforms,vertexShader:quadVertex,fragmentShader:persistFragment});
 const compositeUniforms={uScene:{value:history[0].texture},uBloomTight:{value:bloomB.texture},uBloomWide:{value:bloomD.texture},uGlow:{value:0.75},uFilm:{value:0.5},uTime:{value:0},uClean:{value:1},uResolution:{value:new T.Vector2(1,1)},uSoftStep:{value:new T.Vector2()},uBloomTint:{value:new T.Vector3(1,1,1)}};
 const compositeMat=new T.ShaderMaterial({depthTest:false,depthWrite:false,uniforms:compositeUniforms,vertexShader:quadVertex,fragmentShader:compositeFragment});

 let width=0,height=0,active=false,time=0,historyIdx=0,simAccum=0;
 let stateInitialized=false,disposed=false;

 // -- reactive state (all fixed-size / scalar; no per-frame allocation) --
 let yaw=0,tilt=0,aimTilt=0,aimSteer=0,steer=0;
 let currentPattern=0,nextPattern=0,morphStart=-10,morphing=false;
 let lastPatternChange=0,lastActivityEnd=0;
 // Auto pattern advance runs on its OWN steady clock -- ~18s +/-3s of scene
 // time, whether or not notes are playing -- entirely decoupled from note
 // events (see frame()). A shuffle-bag guarantees all six patterns are
 // visited once, in shuffled order, before any repeat, with no immediate
 // repeat even across a bag refill.
 let nextAutoChangeAt=18+(Math.random()*6-3),patternBag:number[]=[];
 function shuffle(arr:number[]){
  const a=arr.slice();
  for(let i=a.length-1;i>0;i--){const j=Math.floor(Math.random()*(i+1));[a[i],a[j]]=[a[j],a[i]];}
  return a;
 }
 function pickNextAutoPattern(){
  if(patternBag.length===0){
   let order=shuffle(PATTERN_NAMES.map((_,i)=>i));
   if(order[0]===currentPattern&&order.length>1){
    const j=1+Math.floor(Math.random()*(order.length-1));
    [order[0],order[j]]=[order[j],order[0]];
   }
   patternBag=order;
  }
  return patternBag.shift()!;
 }
 function scheduleNextAutoChange(){nextAutoChangeAt=time+18+(Math.random()*6-3);}
 let frames=0,total=0;

 function resize(){
  const r=canvas.getBoundingClientRect();
  const dpr=Math.min(devicePixelRatio||1,1.75);
  const scale=Math.min(dpr,Math.sqrt(1700000/Math.max(1,r.width*r.height*dpr*dpr))*dpr)*NoteSceneQuality.scale;
  const w=Math.max(1,Math.round(r.width*scale)),h=Math.max(1,Math.round(r.height*scale));
  if(w===width&&h===height)return;
  width=w;height=h;renderer.setPixelRatio(1);renderer.setSize(w,h,false);
  main.setSize(w,h);history[0].setSize(w,h);history[1].setSize(w,h);
  const bw=Math.max(1,Math.round(w/2.2)),bh=Math.max(1,Math.round(h/2.2));
  bloomA.setSize(bw,bh);bloomB.setSize(bw,bh);
  const ww=Math.max(1,Math.round(bw/3.2)),wh=Math.max(1,Math.round(bh/3.2));
  bloomC.setSize(ww,wh);bloomD.setSize(ww,wh);
  compositeUniforms.uResolution.value.set(w,h);
  uniforms.uResolution.value.set(w,h);
  const radiusPx=0.40*Math.min(w,h);
  uniforms.uSphereRadiusPx.value=radiusPx;
  // Strictly proportional to the sphere's actual on-screen radius -- no
  // scale-factor floor here (a floor on the MULTIPLIER inflates beads and
  // blur on small canvases instead of shrinking them proportionally, which
  // is what made the globe read as fat blobs/streaks when embedded smaller
  // than the study page). A tiny absolute pixel floor is applied instead,
  // in the vertex shader itself, only to stop beads vanishing entirely.
  uniforms.uSizeScale.value=radiusPx/REF_RADIUS;
  const softPx=1.3*(radiusPx/REF_RADIUS);
  compositeUniforms.uSoftStep.value.set(softPx/w,softPx/h);
  fitCentreCamera(logoCamera,w,h,radiusPx,2.6);
 }

 function clearStateTextures(){
  for(const rt of [...offsetState,...velState]){renderer.setRenderTarget(rt);renderer.setClearColor(0x000000,0);renderer.clear();}
  for(const rt of history){renderer.setRenderTarget(rt);renderer.setClearColor(clearColor,1);renderer.clear();}
  renderer.setRenderTarget(null);
  stateInitialized=true;
 }

 function startMorph(toPattern:number){
  if(morphing?toPattern===nextPattern:toPattern===currentPattern)return;
  currentPattern=morphing?nextPattern:currentPattern;
  nextPattern=toPattern;morphStart=time;morphing=true;lastPatternChange=time;
 }

 function noteOn(id:number,velocity=0.7,x=0.5,y=0.5,positioned=false){
  if(!active)return;
  voices.noteOn(id,velocity,time,yaw,shellSpin);voices.writeTo(voiceShared,voiceBand);
  // Pattern changes are decoupled from individual notes: a note-on NEVER
  // triggers a morph, even an accented one. In auto mode, advancing is
  // entirely frame()'s job, gated on time-in-pattern + being at rest (see
  // there). Only an explicit fixed-pattern setting is applied immediately
  // here, so dialling a specific pattern still feels responsive.
  const s=getSettings()||{};
  const auto=!s.constellationPattern||s.constellationPattern==='auto';
  if(!auto){
   const idx=PATTERN_NAMES.indexOf(s.constellationPattern!);
   if(idx>=0)startMorph(idx);
  }
 }
 function noteOff(id:number){
  const slot=voices.noteOff(id,time);
  if(voices.heldCount===0)lastActivityEnd=time;
  if(slot!==undefined)voices.writeTo(voiceShared,voiceBand);
 }
 function move(id:number,x:number,y:number){
  if(!voices.has(id))return;
  aimSteer=(clamp(x)-0.5)*0.5;
  aimTilt=(clamp(y)-0.5)*0.4; // gentle drag-steer; eases back to upright via the exp decay below once released
 }
 function reset(){
  voices.reset();yaw=tilt=aimTilt=aimSteer=steer=0;voices.writeTo(voiceShared,voiceBand);
  lastPatternChange=lastActivityEnd=time;morphing=false;currentPattern=nextPattern=0;
  patternBag=[];scheduleNextAutoChange();
  simRead=0;stateInitialized=false;
  resetGyro();
 }

 function runSimSubstep(dt:number){
  const readOffset=offsetState[simRead],readVel=velState[simRead];
  const writeIdx=1-simRead;
  const writeOffset=offsetState[writeIdx],writeVel=velState[writeIdx];
  for(const u of [simOffsetUniforms,simVelUniforms]){
   u.uOffsetTex.value=readOffset.texture;u.uVelTex.value=readVel.texture;u.uDt.value=dt;u.uTime.value=time;
   u.uPatternFrom.value=currentPattern;u.uPatternTo.value=morphing?nextPattern:currentPattern;
   u.uMorphProgress.value=uniforms.uMorphProgress.value;
  }
  quad.material=simOffsetMat;renderer.setRenderTarget(writeOffset);renderer.render(postScene,postCamera);
  quad.material=simVelMat;renderer.setRenderTarget(writeVel);renderer.render(postScene,postCamera);
  simRead=writeIdx;
 }

 function frame(elapsed:number){
  if(!active)return;
  resize();
  if(!stateInitialized)clearStateTextures();
  const s=getSettings()||{};
  // Freeze: for deterministic gate/comparison screenshots only. Time simply
  // stops advancing -- there is no film-cadence position quantization to
  // disable, motion is continuous at display rate everywhere else.
  const dt=s.constellationFreeze?0:clamp(elapsed,0,0.05);
  time+=dt;
  const stock=s.constellationStock||'1972';
  applyTheme(stock);
  const glow=clamp(s.constellationGlow??0.75);
  const exposures=clamp(s.constellationExposures??0.6);
  const rotationSetting=clamp(s.constellationRotation??0.5);
  const density=clamp(s.constellationDensity??1.0,0.05,1);
  const film=clamp(s.constellationFilm??0.5);
  const clean=s.constellationClean?0:1;

  const auto=!s.constellationPattern||s.constellationPattern==='auto';
  // Auto advances on its OWN steady clock (~18s +/-3s of scene time),
  // whether or not notes are playing -- read here in frame(), never from
  // noteOn, so a keypress can never coincide with (let alone cause) a
  // change. Cycles through all six patterns in shuffled order (the
  // shuffle-bag in pickNextAutoPattern) with no immediate repeat, and never
  // snaps -- startMorph always runs the existing ~1.7s staggered morph.
  if(auto){
   if(time>=nextAutoChangeAt){
    startMorph(pickNextAutoPattern());
    scheduleNextAutoChange();
   }
  } else {
   const idx=PATTERN_NAMES.indexOf(s.constellationPattern!);
   if(idx>=0)startMorph(idx);
  }

  // Rotation: continuous yaw + drag-steered tilt, always present (idle spin).
  yaw+=dt*(0.045+rotationSetting*0.05);
  aimSteer*=Math.exp(-dt*0.6);aimTilt*=Math.exp(-dt*0.6);
  steer=damp(steer,aimSteer,2.0,dt);yaw+=steer*dt;
  tilt=damp(tilt,aimTilt,2.0,dt);

  // Pattern morph progress.
  if(morphing){
   const age=time-morphStart;
   if(age>=MORPH_DURATION){morphing=false;currentPattern=nextPattern;uniforms.uMorphProgress.value=1;}
   else uniforms.uMorphProgress.value=age/MORPH_DURATION;
  } else uniforms.uMorphProgress.value=1;
  uniforms.uPatternFrom.value=currentPattern;
  uniforms.uPatternTo.value=morphing?nextPattern:currentPattern;
  updateGyro(dt);
  canvas.dataset.gyro=gyroAmt.toFixed(2);

  // -- GPU physics sim: fixed substeps, dt clamped, never more than
  // SIM_MAX_SUBSTEPS per frame (avoids a spiral of death on a stall). --
  if(!s.constellationFreeze){
   simAccum+=dt;
   const substepDt=1/SIM_HZ;
   let steps=Math.min(SIM_MAX_SUBSTEPS,Math.floor(simAccum*SIM_HZ));
   while(steps-->0){simAccum-=substepDt;runSimSubstep(substepDt);}
  }
  uniforms.uOffsetTex.value=offsetState[simRead].texture;

  uniforms.uTime.value=time;
  uniforms.uYaw.value=yaw;
  uniforms.uTilt.value=tilt;
  uniforms.uDensity.value=density;
  uniforms.uDoubletWeight2.value=0.30+exposures*0.5;

  // Centre object (the figure / NOTE badge / none), lit only by the orb: palette
  // and tint from the live theme, the current pattern, the notes. Drawn
  // first so it writes depth; the additive points then test against it.
  let center=s.constellationCenter||'logo';
  if(center==='tim'&&!tim)tim=createConstellationTim(logoScene,orb);
  if(center==='tim'&&tim!.failed)center='none';
  if(center==='logo'&&!logo)logo=createConstellationLogo(logoScene,orb);
  orb.setPalette(liveTheme.colors,liveTheme.pole);orb.setTint(liveTheme.logoTint);
  orb.setPattern(uniforms.uPatternFrom.value,uniforms.uPatternTo.value,uniforms.uMorphProgress.value);
  orb.step(time,dt,yaw,tilt,voiceShared,logoVoiceColor);
  if(logo){logo.root.visible=center==='logo';if(center==='logo')logo.step(time);}
  if(tim){tim.root.visible=center==='tim'&&tim.ready;if(center==='tim')tim.step(time,dt,voices.heldCount);}
  renderer.setRenderTarget(main);renderer.setClearColor(clearColor,1);renderer.clear();
  if(center!=='none')renderer.render(logoScene,logoCamera);
  renderer.render(scene,camera);

  // Phosphor persistence: EMA of the raw scene into the history buffer.
  const tau=0.08+0.07*exposures; // 80-150ms
  const decay=s.constellationFreeze?persistUniforms.uDecay.value:Math.exp(-Math.max(dt,1e-4)/tau);
  persistUniforms.uScene.value=main.texture;
  persistUniforms.uHistory.value=history[historyIdx].texture;
  persistUniforms.uDecay.value=decay;
  const nextHistoryIdx=1-historyIdx;
  quad.material=persistMat;renderer.setRenderTarget(history[nextHistoryIdx]);renderer.render(postScene,postCamera);
  historyIdx=nextHistoryIdx;

  // Tight bloom.
  bloomThresholdMat.uniforms.uMap.value=history[historyIdx].texture;
  bloomThresholdMat.uniforms.uStep.value.set(1/bloomA.width,0);
  quad.material=bloomThresholdMat;renderer.setRenderTarget(bloomA);renderer.clear();renderer.render(postScene,postCamera);
  blurMat.uniforms.uMap.value=bloomA.texture;blurMat.uniforms.uStep.value.set(0,1/bloomB.height);
  quad.material=blurMat;renderer.setRenderTarget(bloomB);renderer.clear();renderer.render(postScene,postCamera);
  // Wide bloom: blur the tight bloom further into a much smaller target,
  // with an extra-wide tap step so the halation genuinely spreads (not just
  // a scaled-down copy of the tight bloom).
  blurMat.uniforms.uMap.value=bloomB.texture;blurMat.uniforms.uStep.value.set(1.8/bloomC.width,0);
  quad.material=blurMat;renderer.setRenderTarget(bloomC);renderer.clear();renderer.render(postScene,postCamera);
  blurMat.uniforms.uMap.value=bloomC.texture;blurMat.uniforms.uStep.value.set(0,1.8/bloomD.height);
  quad.material=blurMat;renderer.setRenderTarget(bloomD);renderer.clear();renderer.render(postScene,postCamera);

  compositeUniforms.uScene.value=history[historyIdx].texture;
  compositeUniforms.uGlow.value=glow;
  compositeUniforms.uFilm.value=film;
  compositeUniforms.uTime.value=time;
  compositeUniforms.uClean.value=clean;
  quad.material=compositeMat;renderer.setRenderTarget(null);renderer.clear();renderer.render(postScene,postCamera);

  frames++;total+=elapsed;
  if(total>=1.5){canvas.dataset.fps=(frames/total).toFixed(1);frames=0;total=0;}
  canvas.dataset.held=String(voices.heldCount);canvas.dataset.time=time.toFixed(2);canvas.dataset.stock=stock;canvas.dataset.theme=themeDirector.describe();
  canvas.dataset.pattern=PATTERN_NAMES[currentPattern]+(morphing?('->'+PATTERN_NAMES[nextPattern]):'');
 }

 canvas.dataset.ready='true';
 return{
  ready:Promise.resolve(),
  frame,noteOn,noteOff,move,
  setActive(value:boolean){
   if(value===active)return false;
   active=value;canvas.style.display=value?'block':'none';reset();
   if(value)resize();else{renderer.setSize(1,1,false);main.setSize(1,1);bloomA.setSize(1,1);bloomB.setSize(1,1);bloomC.setSize(1,1);bloomD.setSize(1,1);history[0].setSize(1,1);history[1].setSize(1,1);width=height=0;}
   return value;
  },
  resize,
  dispose(){
   if(disposed)return;disposed=true;
   try{reset();}finally{active=false;try{orb.dispose();}finally{voices.dispose();}}
   geometry.dispose();material.dispose();main.dispose();bloomA.dispose();bloomB.dispose();bloomC.dispose();bloomD.dispose();
   history[0].dispose();history[1].dispose();offsetState[0].dispose();offsetState[1].dispose();velState[0].dispose();velState[1].dispose();
   bloomThresholdMat.dispose();blurMat.dispose();persistMat.dispose();compositeMat.dispose();simOffsetMat.dispose();simVelMat.dispose();
   quad.geometry.dispose();if(logo)logo.dispose();if(tim)tim.dispose();renderer.dispose();
  },
 };
 }catch(error){try{ownedOrb?.dispose();}finally{voices.dispose();}throw error;}
}
