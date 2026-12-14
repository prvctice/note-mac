/* Rhodes electric piano voice, moved verbatim from main.js. Same shape as the NoteAudioSuite voices:
   NoteRhodesVoice.create(ctx, destination, onEnded).voice(midi, velocity, now, {release, brightness, volume, destination})
   (a voice's destination overrides the one given at create: audio-engine.js routes each mixer channel's Rhodes)
   returns {release(at), stop(), setPitchBend(semitones), setVolume(value), ended, released}.
   Four sources per note, all velocity-shaped:
     tonebar  — pure fundamental with a long ring (longer in the bass)
     tine     — FM pair (mod 14:1) whose index rings down fast; velocity = bite
     bell     — slightly inharmonic 3.98x partial, brief, brighter when hit hard
     hammer   — a filtered noise thump
   The sum runs through velocity-driven soft saturation (the "bark" of a hard
   hit), a velocity-tracking lowpass, and the suitcase-amp stereo tremolo.
   The tremolo/chorus LFOs, hammer noise and saturation curve are shared by every voice of one context
   and made on its first note, as before.

   An ES module (audio-engine.js imports it). */

import {requireRustRhodesControl} from './rust-rhodes-control.js';

/** A Rhodes voice. release(at) schedules the damper (now when omitted); stop() is a few-ms fade for stealing. */
export interface RhodesVoice {
  readonly ended: boolean;
  readonly released: boolean;
  setPitchBend(semitones: number): void;
  setVolume(value: number): void;
  release(at?: number): void;
  stop(): void;
}
export interface RhodesVoiceOptions { release: number; brightness: number; volume?: number; destination?: AudioNode | null }
export interface RhodesVoices { voice(midi: number, velocity: number, now: number, options: RhodesVoiceOptions): RhodesVoice }
/** A node a voice keeps: its sources (stopped at the end) and its output gain (whose stop() throws, caught). */
type VoiceNode = AudioNode & {stop?(when?: number): void; frequency?: AudioParam; detune?: AudioParam};

function create(ctx: BaseAudioContext, destination: AudioNode | null, onEnded?: (voice: RhodesVoice) => void): RhodesVoices {
  var audioCtx = ctx, voiceBus = destination, dropReleasing = onEnded || function () {};
  var clamp = function (v: number, lo: number, hi: number) { return Math.min(hi, Math.max(lo, v)); };
  var lerp = function (a: number, b: number, t: number) { return a + (b - a) * t; };
  var rhodesNoise: AudioBuffer | null = null, rhodesCurve: Float32Array<ArrayBuffer> | null = null, tremLfo: OscillatorNode | null = null, tremDepth: GainNode | null = null;
  function getRhodesNoise() {
    if (rhodesNoise) return rhodesNoise;
    var len = Math.floor(audioCtx.sampleRate * 0.06);
    var b = audioCtx.createBuffer(1, len, audioCtx.sampleRate);
    var d = b.getChannelData(0);
    for (var i = 0; i < len; i++) d[i] = (Math.random() * 2 - 1) * Math.pow(1 - i / len, 1.6);
    rhodesNoise = b;
    return b;
  }
  // Tube-style curve: gently asymmetric so hard hits add even harmonics
  // (warmth) before odd ones (bark) — the Billy Preston suitcase-through-a-
  // Twin sound rather than a modern DI.
  function getRhodesCurve() {
    if (rhodesCurve) return rhodesCurve;
    var n = 2049, c = new Float32Array(n), k = 1.8;
    for (var i = 0; i < n; i++) {
      var x = (i / (n - 1)) * 2 - 1;
      var xa = x + 0.14 * x * x;   // asymmetric, with an exact zero-input center
      c[i] = Math.tanh(k * xa) / Math.tanh(k);
    }
    rhodesCurve = c;
    return c;
  }
  var chorusLfo: OscillatorNode | null = null, chorusDepth: GainNode | null = null;
  function ensureTremolo() {
    if (tremLfo) return;
    tremLfo = audioCtx.createOscillator();
    tremLfo.type = 'sine';
    tremLfo.frequency.value = 3.9;          // slower, lusher suitcase pan
    tremDepth = audioCtx.createGain();
    tremDepth.gain.value = 0.62;
    tremLfo.connect(tremDepth);
    tremLfo.start();
    // shared slow chorus LFO for the 70s shimmer
    chorusLfo = audioCtx.createOscillator();
    chorusLfo.type = 'sine';
    chorusLfo.frequency.value = 0.38;
    chorusDepth = audioCtx.createGain();
    chorusDepth.gain.value = 0.0016;
    chorusLfo.connect(chorusDepth);
    chorusLfo.start();
  }
  function createRhodesVoice(midi: number, velocity: number, now: number, freq: number, rel: number, brightMul: number, volume: number, destination: AudioNode | null | undefined): RhodesVoice {
    ensureTremolo(); // tremDepth and chorusDepth exist from here on
    var v = clamp(velocity, 0, 1);
    var v2 = v * v;
    var pitchT = clamp((midi - 36) / 48, 0, 1);
    var decayT = lerp(8.5, 2.4, pitchT);
    var mix = audioCtx.createGain();
    var nodes: VoiceNode[] = [];
    function osc(type: OscillatorType, f: number) { var o = audioCtx.createOscillator(); o.type = type; o.frequency.value = f; o.start(now); nodes.push(o); return o; }

    var tone = osc('sine', freq);
    var toneG = audioCtx.createGain();
    toneG.gain.setValueAtTime(0.0001, now);
    toneG.gain.exponentialRampToValueAtTime(1.0, now + 0.005);
    toneG.gain.exponentialRampToValueAtTime(0.36, now + decayT * 0.35);
    toneG.gain.exponentialRampToValueAtTime(0.05, now + decayT);
    tone.connect(toneG); toneG.connect(mix);

    var car = osc('sine', freq);
    var mod = osc('sine', freq * 14.02);
    var modG = audioCtx.createGain();
    var index = freq * (0.3 + v2 * 3.2);
    modG.gain.setValueAtTime(index, now);
    modG.gain.exponentialRampToValueAtTime(Math.max(index * 0.03, 0.01), now + 0.14 + v * 0.22);
    mod.connect(modG); modG.connect(car.frequency);
    var carG = audioCtx.createGain();
    carG.gain.setValueAtTime(0.0001, now);
    carG.gain.exponentialRampToValueAtTime(0.26 + v * 0.3, now + 0.004);
    carG.gain.exponentialRampToValueAtTime(0.12, now + 0.5);
    carG.gain.exponentialRampToValueAtTime(0.008, now + decayT * 0.8);
    car.connect(carG); carG.connect(mix);

    var bell = osc('sine', freq * 3.98);
    var bellG = audioCtx.createGain();
    bellG.gain.setValueAtTime(0.0001, now);
    bellG.gain.exponentialRampToValueAtTime(0.03 + v2 * 0.2, now + 0.002);
    bellG.gain.exponentialRampToValueAtTime(0.0005, now + 0.5 + (1 - pitchT) * 0.6);
    bell.connect(bellG); bellG.connect(mix);

    var hammer = audioCtx.createBufferSource();
    hammer.buffer = getRhodesNoise();
    var hbp = audioCtx.createBiquadFilter();
    hbp.type = 'bandpass'; hbp.frequency.value = 1500 + v * 1800; hbp.Q.value = 1.0;
    var hG = audioCtx.createGain();
    hG.gain.value = (0.08 + v2 * 0.42) * 0.4;
    hammer.connect(hbp); hbp.connect(hG); hG.connect(mix);
    hammer.start(now);
    nodes.push(hammer);

    var drive = audioCtx.createGain();
    // Keep the fundamental inside the shaper's input range, especially in the
    // bass. Add bite with velocity without flattening every low-note peak.
    drive.gain.value = lerp(.18 + v2 * .18, .32 + v2 * .55, pitchT);
    var shaper = audioCtx.createWaveShaper();
    shaper.curve = getRhodesCurve();
    shaper.oversample = '2x';
    // Asymmetry generates signal-dependent DC even with a zero-centered curve.
    // Remove it before the amp and compressor without thinning the played bass.
    var dcBlock = audioCtx.createBiquadFilter();
    dcBlock.type = 'highpass';
    dcBlock.frequency.value = 12;
    dcBlock.Q.value = Math.SQRT1_2;
    // the saturator flattens peaks, so only mild compensation — a hard hit must
    // still be LOUDER than a soft one, not just brighter
    var post = audioCtx.createGain();
    post.gain.value = .55 * (.35 + v * .65);
    // darker, rounder: the amp's tone stack — body around 180 Hz, a tape-like
    // roll-off up top, and a velocity-tracking lowpass that stays warm
    var body = audioCtx.createBiquadFilter();
    body.type = 'lowshelf'; body.frequency.value = 180; body.gain.value = .5;
    var air = audioCtx.createBiquadFilter();
    air.type = 'highshelf'; air.frequency.value = 4600; air.gain.value = -6.5;
    var filter = audioCtx.createBiquadFilter();
    filter.type = 'lowpass'; filter.Q.value = 0.9;
    filter.frequency.value = clamp((1000 + v2 * 3800) * brightMul, 400, 12000);
    // 70s shimmer: one short modulated delay, mixed under the dry signal
    var chorus = audioCtx.createDelay(0.05);
    chorus.delayTime.value = 0.011;
    chorusDepth!.connect(chorus.delayTime);
    var chorusG = audioCtx.createGain();
    chorusG.gain.value = 0.28;
    var pan = audioCtx.createStereoPanner();
    tremDepth!.connect(pan.pan);
    var out = audioCtx.createGain();
    requireRustRhodesControl().initialize(out,now);
    mix.connect(drive); drive.connect(shaper); shaper.connect(dcBlock); dcBlock.connect(post);
    post.connect(body); body.connect(air); air.connect(filter);
    filter.connect(pan);
    filter.connect(chorus); chorus.connect(chorusG); chorusG.connect(pan);
    pan.connect(out);
    var noteVolume = audioCtx.createGain(); noteVolume.gain.value = volume;
    // With neither a voice nor a create destination, connect throws, as it always did.
    out.connect(noteVolume); noteVolume.connect((destination || voiceBus)!); nodes.push(noteVolume);

    return requireRustRhodesControl().voice({start:now,release:rel,ctx:audioCtx,output:out,volume:noteVolume,nodes,
      // The original detach calls share one catch scope; a thrown first call
      // must skip the later calls while still allowing the final notification.
      detach:()=>{tremDepth!.disconnect(pan.pan);chorusDepth!.disconnect(chorus.delayTime);out.disconnect();},
      onEnded:dropReleasing,setTimer:(callback,milliseconds)=>setTimeout(callback,milliseconds)});
  }
  return {
    voice: function (midi: number, velocity: number, now: number, options: RhodesVoiceOptions) {
      return createRhodesVoice(midi, velocity, now, 440 * Math.pow(2, (midi - 69) / 12), options.release, options.brightness, options.volume === undefined ? 1 : options.volume, options.destination);
    }
  };
}

const NoteRhodesVoice = {create: create};
export type NoteRhodesVoiceApi = typeof NoteRhodesVoice;

export {create, NoteRhodesVoice};
