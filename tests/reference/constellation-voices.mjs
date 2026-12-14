// Frozen extraction of the voice-only algorithm from Constellation app-scene.js.
// Renderer/pattern/gyro scheduling is intentionally excluded. Existing clock,
// yaw and shell-spin values are supplied as event inputs by this test harness.
class Vector3 {
  constructor(x=0,y=0,z=0){this.x=x;this.y=y;this.z=z;}
  set(x,y,z){this.x=x;this.y=y;this.z=z;return this;}
  copy(v){return this.set(v.x,v.y,v.z);}
}
const T={Vector3},VOICE_COUNT=16,PITCH_LOW=24,PITCH_HIGH=100;
const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
function bandForT(t) {
    const d = Math.abs(t - 0.5) * 2; // 0 at equator, 1 at poles
    if (d > 0.90)
        return 0;
    if (d > 0.80)
        return 1;
    if (d > 0.66)
        return 2;
    if (d > 0.52)
        return 3;
    if (d > 0.38)
        return 4;
    if (d > 0.24)
        return 5;
    if (d > 0.05)
        return 6;
    return 7; // vermilion: narrow band (d<=0.05)
}
function pitchToTheta(pitch) {
    const n = clamp((pitch - PITCH_LOW) / (PITCH_HIGH - PITCH_LOW));
    return Math.PI * (1 - n); // high pitch -> theta~0 (north pole), low -> theta~pi (south)
}
export function createReferenceVoices(){
  let active=true,time=0,yaw=0,nextVoice=0,noteOrder=0,lastActivityEnd=0;
  const shellSpin=new Vector3(),held=new Map(),noteVoiceSlot=new Map();
    const voiceShared = {
        uVoiceDir: Array.from({ length: VOICE_COUNT }, () => new T.Vector3(0, 1, 0)),
        uVoiceOnset: new Array(VOICE_COUNT).fill(-10),
        uVoiceRelease: new Array(VOICE_COUNT).fill(-10),
        uVoiceAmp: new Array(VOICE_COUNT).fill(0),
        uVoiceFootprint: new Array(VOICE_COUNT).fill(0.5),
        uVoiceSwirl: new Array(VOICE_COUNT).fill(0.5),
        uVoiceOnsetEase: new Array(VOICE_COUNT).fill(0.1),
        uVoiceReleaseEase: new Array(VOICE_COUNT).fill(2.0),
        uWaveSpeed: new Array(VOICE_COUNT).fill(Math.PI / 2.0),
        uWaveWidth: new Array(VOICE_COUNT).fill(0.26),
        uWaveAmp: new Array(VOICE_COUNT).fill(0),
        uVoiceShellSpin: Array.from({ length: VOICE_COUNT }, () => new T.Vector3()),
    };
    const voiceBand=new Array(VOICE_COUNT).fill(7);
    function allocateVoice(pitchTheta, spreadRad, vel, pitch) {
        const slot = nextVoice;
        nextVoice = (nextVoice + 1) % VOICE_COUNT;
        const n = clamp((pitch - 36) / (84 - 36));
        const finalPhi = Math.PI / 2 + spreadRad; // pi/2 faces the camera before yaw compensation
        const fx = Math.sin(pitchTheta) * Math.cos(finalPhi), fy = Math.cos(pitchTheta), fz = Math.sin(pitchTheta) * Math.sin(finalPhi);
        const cy = Math.cos(yaw), sy = Math.sin(yaw);
        const dirX = fx * cy + fz * sy, dirY = fy, dirZ = -fx * sy + fz * cy;
        voiceShared.uVoiceDir[slot].set(dirX, dirY, dirZ);
        voiceShared.uVoiceOnset[slot] = time;
        voiceShared.uVoiceShellSpin[slot].copy(shellSpin); // gyroscope shells: spin at onset
        voiceShared.uVoiceRelease[slot] = time + 1e6; // "held" until noteOff moves this near
        voiceShared.uVoiceAmp[slot] = (0.68 + 0.44 * vel) * (1.0 - 0.25 * n);
        voiceShared.uVoiceFootprint[slot] = (0.95 - 0.62 * n) * (0.85 + 0.3 * vel);
        // Handedness alternates by pitch parity (not left to the geometry of
        // where voices happen to land) so neighbouring voices in a chord co- or
        // counter-rotate on purpose instead of incidentally cancelling where
        // their footprints overlap -- which is what was making chords read
        // weaker than a single note despite each voice carrying full amplitude.
        const handedness = (Math.round(pitch) % 2 === 0) ? 1 : -1;
        voiceShared.uVoiceSwirl[slot] = (0.55 + 0.25 * n) * handedness; // high pitch: relatively more swirl (quicker-feeling eddies)
        voiceShared.uVoiceOnsetEase[slot] = 0.08 + 0.04 * (1 - n); // 80-120ms; low pitch eases in slightly slower
        voiceShared.uVoiceReleaseEase[slot] = 2.0 - 0.8 * n; // 1.2-2.0s; low pitch lingers a touch longer
        // Stadium-wave ripple: a ring that sweeps the whole globe (pole to
        // antipode, pi rad) in ~1.5-2.5s. Low notes: slower, broader, taller
        // swell; high notes: quicker, narrower ripple.
        const travelTime = 2.5 - 1.0 * n; // 2.5s (low) -> 1.5s (high) to cross pi rad
        voiceShared.uWaveSpeed[slot] = Math.PI / travelTime;
        voiceShared.uWaveWidth[slot] = 0.30 - 0.08 * n; // 0.30 rad (low) -> 0.22 rad (high)
        voiceShared.uWaveAmp[slot] = (0.09 - 0.03 * n) * vel; // 9% R (low) -> 6% R (high), scaled by velocity
        voiceBand[slot] = bandForT(clamp(pitchTheta / Math.PI)); // the band a bead at this latitude has
        return slot;
    }
    function noteOn(id, velocity = 0.7, x = 0.5, y = 0.5, positioned = false) {
        if (!active)
            return;
        const vel = clamp(Number.isFinite(velocity) ? velocity : 0.7);
        const pitch = Number(id);
        const p = Number.isFinite(pitch) ? pitch : 60;
        const theta = pitchToTheta(p);
        // Spread across ~+/-60 deg of the current view direction by pitch class,
        // so a chord fans out across the visible face instead of stacking.
        const spreadRad = (((((p % 12) + 12) % 12) / 11) - 0.5) * 2 * (60 * Math.PI / 180);
        noteOrder++;
        const slot = allocateVoice(theta, spreadRad, vel, p);
        noteVoiceSlot.set(id, slot);
        held.set(id, { vel, pitch: p, t0: time });
    }
    function noteOff(id) {
        held.delete(id);
        if (held.size === 0)
            lastActivityEnd = time;
        const slot = noteVoiceSlot.get(id);
        if (slot != null) {
            voiceShared.uVoiceRelease[slot] = time;
            noteVoiceSlot.delete(id);
        }
    }

  function reset(){
    held.clear();nextVoice=0;noteVoiceSlot.clear();
    for(let i=0;i<VOICE_COUNT;i++){voiceShared.uVoiceOnset[i]=-10;voiceShared.uVoiceRelease[i]=-10;voiceShared.uVoiceAmp[i]=0;}
    for(const v of voiceShared.uVoiceShellSpin)v.set(0,0,0);
  }
  return {uniforms:voiceShared,bands:voiceBand,
    get heldCount(){return held.size;},get nextSlot(){return nextVoice;},get noteOrder(){return noteOrder;},has:id=>held.has(id),
    noteOn(id,velocity,timeValue,yawValue,spin){time=timeValue;yaw=yawValue;shellSpin.copy(spin);noteOn(id,velocity);return noteVoiceSlot.get(id);},
    noteOff(id,timeValue){time=timeValue;const slot=noteVoiceSlot.get(id);noteOff(id);return slot;},
    reset,resetShellSpins(){for(const v of voiceShared.uVoiceShellSpin)v.set(0,0,0);},
    packet(){const out=[];for(let i=0;i<VOICE_COUNT;i++){const d=voiceShared.uVoiceDir[i],s=voiceShared.uVoiceShellSpin[i];out.push(d.x,d.y,d.z,voiceShared.uVoiceOnset[i],voiceShared.uVoiceRelease[i],voiceShared.uVoiceAmp[i],voiceShared.uVoiceFootprint[i],voiceShared.uVoiceSwirl[i],voiceShared.uVoiceOnsetEase[i],voiceShared.uVoiceReleaseEase[i],voiceShared.uWaveSpeed[i],voiceShared.uWaveWidth[i],voiceShared.uWaveAmp[i],s.x,s.y,s.z,voiceBand[i]);}out.push(held.size,nextVoice,noteOrder);return out;},
  };
}
