import * as T from '../../scenes/shared-pool/vendor/three.module.js';
// The orb's own light, shared by whatever floats at the globe's centre (the
// NOTE badge, or the face). Nothing at the centre is lit by anything else: its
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
export const LIGHTS = 4;
export const orbLightGLSL = `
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
export function createOrbLight() {
    const uniforms = {
        uOrbBand: { value: Array.from({ length: 8 }, () => new T.Vector3(1, 1, 1)) },
        uOrbPole: { value: new T.Vector3(1, .6, .9) }, uOrbTint: { value: new T.Vector3(1, 1, 1) },
        uOrbPulse: { value: new T.Vector3() },
        uOrbYaw: { value: 0 }, uOrbTilt: { value: 0 }, uOrbPatFrom: { value: 0 }, uOrbPatTo: { value: 0 }, uOrbMorph: { value: 1 },
        uOrbLightDir: { value: Array.from({ length: LIGHTS }, () => new T.Vector3(0, 1, 0)) },
        uOrbLightCol: { value: Array.from({ length: LIGHTS }, () => new T.Vector3()) },
    };
    const energy = new Float32Array(16), lightIdx = new Int32Array(LIGHTS);
    const view = new T.Vector3();
    const nod = { x: 0, v: 0 }, turn = { x: 0, v: 0 };
    const state = { nod: 0, turn: 0, pulse: 0 };
    function spring(s, target, dt, k) {
        const c = 2 * Math.sqrt(k);
        s.v += (k * (target - s.x) - c * s.v) * dt;
        s.x += s.v * dt;
        return s.x;
    }
    function setPalette(colors, pole) {
        for (let i = 0; i < 8; i++) {
            const c = colors[i];
            uniforms.uOrbBand.value[i].set(c[0], c[1], c[2]);
        }
        const p = pole || colors[0];
        uniforms.uOrbPole.value.set(p[0], p[1], p[2]);
    }
    function setTint(t) { if (t)
        uniforms.uOrbTint.value.set(t[0], t[1], t[2]); }
    function setPattern(from, to, morph) {
        uniforms.uOrbPatFrom.value = from;
        uniforms.uOrbPatTo.value = to;
        // The same eased blend the beads use (averaged over the stagger).
        const m = Math.min(Math.max(morph, 0), 1);
        uniforms.uOrbMorph.value = from === to ? 0 : m * m * (3 - 2 * m);
    }
    // voices: the scene's shared voice arrays (read only); colorOf(i): the
    // theme colour of voice i (the band its pitch lights).
    function step(time, dt, yaw, tilt, voices, colorOf) {
        uniforms.uOrbYaw.value = yaw;
        uniforms.uOrbTilt.value = tilt;
        const cy = Math.cos(yaw), sy = Math.sin(yaw), ct = Math.cos(tilt), st = Math.sin(tilt);
        let nodDrive = 0, turnDrive = 0, total = 0, pr = 0, pg = 0, pb = 0;
        for (let i = 0; i < 16; i++) {
            energy[i] = 0;
            const age = time - voices.uVoiceOnset[i];
            if (age < 0 || age > 3.2)
                continue;
            const amp = voices.uVoiceAmp[i];
            if (amp <= 0)
                continue;
            const v = voices.uVoiceDir[i];
            const x1 = v.x * cy - v.z * sy, z1 = v.x * sy + v.z * cy;
            view.set(x1, v.y * ct - z1 * st, v.y * st + z1 * ct);
            const toFront = Math.acos(Math.max(-1, Math.min(1, view.z)));
            // The wave's raised-cosine crest crossing the front centre (the point
            // on the globe directly in front of the centre object).
            const half = voices.uWaveWidth[i] * 0.8;
            const dist = Math.abs(voices.uWaveSpeed[i] * age - toFront);
            const crest = dist < half ? 0.5 * (1 + Math.cos(dist / half * Math.PI)) : 0;
            // Held notes keep a low glow; the flash and the passing crest pulse it.
            const held = time < voices.uVoiceRelease[i] ? 1 : Math.max(0, 1 - (time - voices.uVoiceRelease[i]) / 1.5);
            const e = amp * (0.65 * Math.exp(-age * 1.6) + 0.55 * crest + 0.18 * held);
            energy[i] = e;
            total += e;
            const c = colorOf(i);
            pr += c[0] * e;
            pg += c[1] * e;
            pb += c[2] * e;
            const lift = amp * crest * voices.uWaveAmp[i] * 12;
            const len = Math.hypot(view.x, view.y) || 1;
            nodDrive += lift * (0.5 - view.y / len * 0.5);
            turnDrive += lift * (view.x / len);
        }
        for (let k = 0; k < LIGHTS; k++) {
            let best = -1, bv = 0.002;
            for (let i = 0; i < 16; i++) {
                if (energy[i] <= bv)
                    continue;
                let used = false;
                for (let j = 0; j < k; j++)
                    if (lightIdx[j] === i)
                        used = true;
                if (!used) {
                    best = i;
                    bv = energy[i];
                }
            }
            lightIdx[k] = best;
        }
        const cap = total > 0.75 ? 0.75 / total : 1;
        for (let k = 0; k < LIGHTS; k++) {
            const i = lightIdx[k];
            if (i < 0) {
                uniforms.uOrbLightCol.value[k].set(0, 0, 0);
                continue;
            }
            const c = colorOf(i), e = energy[i] * cap;
            uniforms.uOrbLightCol.value[k].set(c[0] * e, c[1] * e, c[2] * e);
            uniforms.uOrbLightDir.value[k].copy(voices.uVoiceDir[i]);
        }
        // Overall note-colour pulse (weighted mean colour x capped energy).
        const pulse = Math.min(total, 0.75);
        if (total > 0) {
            const n = pulse / total;
            uniforms.uOrbPulse.value.set(pr * n, pg * n, pb * n);
        }
        else
            uniforms.uOrbPulse.value.set(0, 0, 0);
        const h = Math.min(Math.max(dt, 0), 0.05);
        state.nod = spring(nod, Math.tanh(nodDrive), h, 24);
        state.turn = spring(turn, Math.tanh(turnDrive), h, 18);
        state.pulse = pulse;
    }
    return { uniforms, state, setPalette, setTint, setPattern, step };
}
// Fit a PerspectiveCamera to the points' hand-rolled projection: a world
// unit at the globe's centre spans radiusPx pixels, seen from camDist.
export function fitCentreCamera(camera, w, h, radiusPx, camDist) {
    camera.aspect = w / h;
    camera.fov = 2 * Math.atan(h / (2 * camDist * radiusPx)) * 180 / Math.PI;
    camera.updateProjectionMatrix();
}
