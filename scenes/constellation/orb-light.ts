import type * as T from '../shared-pool/vendor/three.module.js';

// The orb's own light, shared by whatever floats at the globe's centre (the
// NOTE badge, or the figure). Nothing at the centre is lit by anything else: its
// "environment" is the globe itself, evaluated analytically in the globe's
// own rotating frame --
//  * the live theme's band colours by latitude (pole colour above and below,
//    mid bands, the equator accent), a dimmer back hemisphere (the beads'
//    own depth cue);
//  * a line structure that follows the CURRENT pattern (meridian comb,
//    latitude rings, spirals, fewer lines for shells...), blended through
//    each morph, so reflections slide as the globe turns and change as the
//    pattern changes;
//  * the bright pole convergence points;
//  * up to four note lights, placed where each note flared on the globe, in
//    that note's band colour, plus the stadium-wave crest as it passes the
//    front centre. Their total is soft-capped at the same 0.75 ceiling the
//    beads use, so nothing ever clips to white.
// It also derives a smooth "nod" (critically damped spring) from wave
// crests crossing the front centre, for the centre object's motion.
export const LIGHTS=4;
export const orbLightGLSL=`
uniform vec3 uOrbBand[8];
uniform vec3 uOrbPole,uOrbTint,uOrbPulse;
uniform float uOrbYaw,uOrbTilt,uOrbPatFrom,uOrbPatTo,uOrbMorph;
uniform vec3 uOrbLightDir[${LIGHTS}];
uniform vec3 uOrbLightCol[${LIGHTS}];
// View space (camera on +z) -> the globe's own frame (inverse of the points'
// yaw-then-tilt), so reflections turn with the globe.
vec3 orbToGlobe(vec3 d){
 float ct=cos(uOrbTilt),st=sin(uOrbTilt);
 vec3 p1=vec3(d.x,d.y*ct+d.z*st,-d.y*st+d.z*ct);
 float cy=cos(uOrbYaw),sy=sin(uOrbYaw);
 return vec3(p1.x*cy+p1.z*sy,p1.y,-p1.x*sy+p1.z*cy);
}
// Same mirrored pole->equator band layout as bandForT() in app-scene.js,
// softened across each boundary. d: 0 equator .. 1 pole.
vec3 orbBand(float d){
 vec3 c=uOrbBand[7];
 c=mix(c,uOrbBand[6],smoothstep(0.02,0.08,d));
 c=mix(c,uOrbBand[5],smoothstep(0.20,0.28,d));
 c=mix(c,uOrbBand[4],smoothstep(0.34,0.42,d));
 c=mix(c,uOrbBand[3],smoothstep(0.48,0.56,d));
 c=mix(c,uOrbBand[2],smoothstep(0.62,0.70,d));
 c=mix(c,uOrbBand[1],smoothstep(0.77,0.83,d));
 c=mix(c,uOrbBand[0],smoothstep(0.87,0.93,d));
 return c;
}
// Line structure of pattern p at globe direction (theta, phi): 0..1.
float orbComb(float p,float th,float ph){
 float s;
 if(p<0.5)s=cos(ph*40.0);                                   // meridians
 else if(p<1.5)s=cos(th*40.0);                              // latitude rings
 else if(p<2.5)s=cos(ph*40.0-th*33.0);                      // loxodromes
 else if(p<3.5)s=cos(40.0*(ph+0.34*sin(6.0*th)));           // wavy meridians
 else if(p<4.5)s=cos(ph*13.0);                              // shells (fewer lines each)
 else s=cos(ph*40.0+14.0*sin(th*2.0));                      // harmonic
 return 0.5+0.5*s;
}
// The globe seen along view-space direction v. sharp: 0 = broad/blurred
// (diffuse or rough reflection), 1 = crisp (polished shoulder).
vec3 orbEnv(vec3 v,float sharp){
 vec3 g=orbToGlobe(v);
 float th=acos(clamp(g.y,-1.0,1.0));
 float d=abs(1.0-2.0*th/3.14159265);
 float ph=atan(g.z,g.x+1e-6);
 float comb=mix(orbComb(uOrbPatFrom,th,ph),orbComb(uOrbPatTo,th,ph),uOrbMorph);
 comb=pow(max(comb,0.0),mix(1.0,4.0,sharp));
 float depth=mix(0.35,1.0,clamp(v.z*0.5+0.5,0.0,1.0));
 vec3 e=orbBand(d)*mix(0.8,0.30+1.25*comb,sharp)*depth;
 e+=uOrbPole*pow(max(d,1e-4),mix(6.0,26.0,sharp))*1.3;
 for(int i=0;i<${LIGHTS};i++){
  float k=max(dot(g,uOrbLightDir[i]),1e-4);
  e+=uOrbLightCol[i]*(pow(k,mix(3.0,9.0,sharp))*1.4+k*0.35);
 }
 return e;
}
// Hue-preserving soft ceiling: bright light saturates instead of clipping
// to white.
vec3 orbSoftCap(vec3 c,float knee){
 float m=max(c.r,max(c.g,c.b));
 return c/(1.0+max(m-knee,0.0)*1.2);
}`;

/** The scene's shared voice arrays, as step() reads them (app-scene.ts's voiceShared). */
export interface OrbVoices{uVoiceDir:T.Vector3[];uVoiceOnset:number[];uVoiceRelease:number[];uVoiceAmp:number[];uWaveSpeed:number[];uWaveWidth:number[];uWaveAmp:number[]}
export interface OrbUniforms extends T.Uniforms {
 uOrbBand:{value:T.Vector3[]};uOrbPole:{value:T.Vector3};uOrbTint:{value:T.Vector3};uOrbPulse:{value:T.Vector3};
 uOrbYaw:{value:number};uOrbTilt:{value:number};uOrbPatFrom:{value:number};uOrbPatTo:{value:number};uOrbMorph:{value:number};
 uOrbLightDir:{value:T.Vector3[]};uOrbLightCol:{value:T.Vector3[]};
}
export interface OrbLight {
 readonly backend:'rust'; readonly uniforms:OrbUniforms; readonly state:{nod:number;turn:number;pulse:number};
 setPalette(colors:number[][],pole?:number[]):void;setTint(t?:number[]|null):void;
 setPattern(from:number,to:number,morph:number):void;
 step(time:number,dt:number,yaw:number,tilt:number,voices:OrbVoices,colorOf:(i:number)=>number[]):void;
 dispose():void;
}
export interface OrbLightBackend {
 create(Vector3:typeof T.Vector3):OrbLight;
 fitCamera(camera:T.PerspectiveCamera,w:number,h:number,radiusPx:number,camDist:number):void;
}
let backend:OrbLightBackend|undefined,used=false;
export function installRustOrbLight(next:OrbLightBackend):void {
 if(used)throw new Error('Rust orb light is already in use.');backend=next;
}
export function createOrbLight(Vector3:typeof T.Vector3):OrbLight {
 if(!backend)throw new Error('Rust orb light has not been initialized.');used=true;return backend.create(Vector3);
}
export function fitCentreCamera(camera:T.PerspectiveCamera,w:number,h:number,radiusPx:number,camDist:number):void {
 if(!backend)throw new Error('Rust orb light has not been initialized.');used=true;backend.fitCamera(camera,w,h,radiusPx,camDist);
}
