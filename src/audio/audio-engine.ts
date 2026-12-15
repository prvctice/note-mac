/* NOTE's audio engine: the graph, the one writer for each mix control, sample preparation and the
   voice API every note source plays through (keys, MIDI, loop; later the note-event bus).

   NoteAudioEngine.create({settings, instruments, onStatus, onState, onCreate, muted, silent, context}) -> engine
     settings()  current app settings (read at graph build and at every voice)
     instruments() the ids of every instrument in use (the selected one and each loop track's; default the selected)
     silent      hard silence (?mute=1): the mix never reaches ctx.destination, whatever setMuted says
     context     an existing (e.g. Offline) AudioContext instead of a new live one
   engine.ensure()             create/resume the context; true the first time the graph is built
   engine.voice(midi, vel, {owner, at, volume, instrument, channel}) -> Voice
     owner 'player' | 'demo' | 'loop:0' | 'loop:1' | ... ('demo' plays at the accompaniment volume)
     at    exact audio-clock start (look-ahead); otherwise NoteTransport.timing.LEAD from now
     instrument  the voice's instrument id (default the selected one); its sound is NoteInstruments.sound(settings, id)
     channel 'track0' | 'track1' | … | 'backing' (default the mixer shape's channelFor(owner): live play on Track 1)
   Voice {owner, instrument, channel, startAt, accompaniment, release(at), stop(), setPitchBend(semitones), setVolume(v), ended, released}
     release(at) schedules the note-off (now when omitted) and moves the voice to the tail FIFO;
     stop() is a few-ms fade for stealing; ended/released are live getters.
   engine.selectInstrument(id), setReverb(r), setVolume(v), setMuted(m), setRotary(v), setOrganChorus(v),
   applySoundSettings(s) (the mixer too), setMixer(channel, values), meter(channel) -> {peak, rms} dBFS,
   prepare(low, high, {quiet}), busFor(id, channel), taps {preMaster, recordingInput, externalBus, monitor, click},
   output (the speaker node), releasing, hardMuted, ctx, suite.
   NoteAudioEngine.mixer: the mixer's shape for the instrument's tracks (src/core/tracks.ts TRACK_COUNT: strips, bands,
   ranges, defaults, values, normalize, channelFor); mixerShape(tracks) is the same for any number of tracks, and
   create({tracks}) / buildGraph(ctx, settings, {tracks}) build that many track strips.

   The mix (buildGraph below): voice -> its track's strip -> its instrument's chain (compressor, trim) -> room ->
   master strip -> output guard -> preMaster. Loop track t plays through strip t, live play through the armed
   track's, the backing through none (straight to its instrument's chain). Each instrument keeps its one
   compressor and trim, as measured (so several instruments are each compressed and levelled on their own, and
   all strips flat render exactly as without the mixer). Reverb is one room (its amount follows the selected
   instrument's setting; a track's strip shapes what it sends there). The click bypasses the master strip.

   An ES module (src/audio/live-audio.ts's host imports it), over the instruments, the suite, the Rhodes and the
   transport, which it imports. */
import type {SoundSettings} from './audio-instruments.js';
import type {AudioSuite} from './audio-suite.js';
import type {RhodesVoices} from './rhodes-voice.js';
import {NoteInstruments} from './audio-instruments.js';
import {NoteAudioSuite} from './audio-suite.js';
import {NoteRhodesVoice} from './rhodes-voice.js';
import {NoteTransport} from './audio-transport.js';
import {TRACK_COUNT, trackChannel} from '../core/tracks.js';
import {createMixerShape as mixerShape} from './mixer-shape.js';
import {DEFAULT_METRONOME_VOLUME} from './click.js';
import type {TrackChannel} from '../core/tracks.js';

// window in the page (the audio context and navigator.audioSession); the context's global in node tests.
const root = (typeof window === 'undefined' ? globalThis : window) as typeof globalThis & Window;

/** The settings the engine reads (main.js's live settings object): at graph build and at every voice. */
export interface EngineSettings extends SoundSettings {
  reverb: number;
  volume: number;
  rotary: string;
  organChorus: string;
  accompanimentVolume: number;
  metronomeVolume?: number;
  mixer?: unknown;
}
/** A mixer strip: each track's ('track0', 'track1', …) and the master. */
export type StripId = TrackChannel | 'master';
/** Where a voice plays: a track's strip, or 'backing' (no strip). */
export type ChannelId = TrackChannel | 'backing';
type StripKey = 'level' | 'pan' | 'low' | 'mid' | 'high';
type Band = 'low' | 'mid' | 'high';
/** A strip's values in dB (pan -1..1); the master strip has no pan. */
export interface StripValues { level: number; pan?: number; low: number; mid: number; high: number }
export type MixerValues = Record<StripId, StripValues>;
interface StripNodes { input: GainNode; pan: StereoPannerNode | null; low: BiquadFilterNode; mid: BiquadFilterNode; high: BiquadFilterNode; level: GainNode }
interface Meter { input?: GainNode; analyser: AnalyserNode; samples: Float32Array<ArrayBuffer> }
interface TrackStrip { values: StripValues; instances: Map<string, StripNodes>; meter: Meter | null }
type MasterStrip = StripNodes & {values: StripValues; meter: Meter | null};
type Strips = Record<TrackChannel, TrackStrip> & {master: MasterStrip};
/** An instrument's chain: its bus, Rhodes' lowpass, the compressor and the measured trim. */
interface Chain { instrument: string; bus: GainNode; lowpass: BiquadFilterNode | null; compressor: DynamicsCompressorNode; trim: GainNode }
/** navigator.audioSession, where the browser has it. */
type SessionNavigator = Navigator & {audioSession?: {type: string}};
interface GraphOptions { sampleBase?: URL; muted?: boolean; silent?: boolean; onEnded?(voice: unknown): void; tracks?: number }
/** A voice as the engine hands it out: a suite or Rhodes voice tagged with where it plays. */
export interface EngineVoice {
  owner: string;
  instrument: string;
  channel: ChannelId;
  accompaniment: boolean;
  startAt: number;
  release(at?: number): void;
  stop(): void;
  setPitchBend(semitones: number): void;
  setVolume(value: number): void;
  readonly ended: boolean;
  readonly released: boolean;
}
export interface VoiceOptions { owner?: string; at?: number; volume?: number; instrument?: string; channel?: string }
export interface EngineOptions {
  settings(): EngineSettings;
  instruments?(): (string | null | undefined)[];
  onStatus?(text: string): void;
  onState?(state: string): void;
  onCreate?(ctx: BaseAudioContext): void;
  muted?: boolean;
  silent?: boolean;
  context?: BaseAudioContext;
  sampleBase?: URL;
  /** How many track strips (default src/core/tracks.ts TRACK_COUNT). */
  tracks?: number;
}
// Live onsets land LEAD ahead of the clock (the transport's), on a sample boundary rather than wherever the frame fell.
const MAX_RELEASING = 32;

function createImpulseResponse(ctx: BaseAudioContext): AudioBuffer {
  // A damped stereo room: short pre-delay, early reflections and a diffuse
  // tail whose high frequencies decay faster than its body.
  var len = Math.floor(ctx.sampleRate * 2.4), buf = ctx.createBuffer(2, len, ctx.sampleRate);
  var seed = 127;
  function noise() { seed = (Math.imul(seed, 1664525) + 1013904223) | 0; return (seed >>> 0) / 2147483648 - 1; }
  for (var ch = 0; ch < 2; ch++) {
    var data = buf.getChannelData(ch), low = 0, dc = 0;
    for (var i = Math.floor(ctx.sampleRate * .016); i < len; i++) {
      var t = i / ctx.sampleRate - .016, n = noise();
      low += .19 * (n - low); dc += .004 * (low - dc);
      data[i] = ((low-dc) * Math.exp(-t*3.6) + (n-low) * .15 * Math.exp(-t*7)) * Math.min(1,t/.03);
    }
    [0.027,0.041,0.067,0.093].forEach(function (t,j) {
      data[Math.floor((t+ch*.003)*ctx.sampleRate)] += .12 / (j+1);
    });
  }
  return buf;
}

// ===== The mixer's shape: the one source for settings.mixer (src/audio/mixer.ts keeps the state and the API, the graph
// applies it). One strip per track, 'track0', 'track1', … (3-band EQ -> pan -> level), and 'master' (3-band EQ ->
// level). EQ bands and level in dB; -60 is the bottom of the fader and means off. All flat at 0 dB is the mix exactly
// as without it. mixerShape(tracks) is the shape for that many tracks; MIXER is the instrument's (TRACK_COUNT).
export type MixerShape = ReturnType<typeof mixerShape>;
const MIXER: MixerShape = mixerShape(TRACK_COUNT);
const BANDS = MIXER.bands, RAMP = MIXER.RAMP, levelGain = MIXER.gain;

// The whole mix. Pure: works on an OfflineAudioContext.
//   voice -> its channel's strip (EQ, pan, level; one per instrument in use on the channel) -> the instrument's
//   chain (compressor, trim) -> room (dry + reverb) -> master strip (EQ, level) -> output guard -> preMaster
//   (recorded) -> masterGain (mute, volume; + the click) -> output
// The backing has no strip: its voices go straight into their instrument's chain. Each instrument has one chain,
// shared by every channel, exactly as the gain staging was measured (docs/gain-staging.md): Rhodes voice bus .6
// -> lowpass -> compressor -> headroom; a suite instrument's bus .8 -> compressor -> its trim. So a track's
// strip is its own path up to its instrument's compressor; a fader move on a loud passage is partly taken up by
// that compressor, and two tracks on one instrument meet there. All flat, the strips are a pass-through.
function buildGraph(audioCtx: BaseAudioContext, settings: EngineSettings, options?: GraphOptions) {
  options = options || {};
  var muted = !!options.muted, onEnded = options.onEnded || function () {};
  var shape = mixerShape(options.tracks), mix = shape.normalize(settings.mixer), CHANNELS = shape.channels;
  var dryGain: GainNode, wetGain: GainNode, convolver: ConvolverNode, masterGain: GainNode, preMaster: GainNode, metroGain: GainNode, audioSuite: AudioSuite, rhodesVoices: RhodesVoices, recordingInput: GainNode, externalBus: GainNode;
  dryGain = audioCtx.createGain();
  dryGain.gain.value = 1 - settings.reverb;
  wetGain = audioCtx.createGain();
  wetGain.gain.value = settings.reverb;
  masterGain = audioCtx.createGain();
  masterGain.gain.value = muted ? 0 : settings.volume;
  convolver = audioCtx.createConvolver();
  convolver.normalize = true;
  convolver.buffer = createImpulseResponse(audioCtx);
  // preMaster sits before mute/volume: recordings tap here, so a muted 2 AM
  // session still records with full sound. The metronome connects only to
  // masterGain — the click is a practice aid, never part of a take (nor of the master strip).
  preMaster = audioCtx.createGain();
  // The instruments' chains, one per instrument, built on first use (engine.warm builds those in use ahead).
  var chains = new Map<string, Chain>();
  function chain(id: unknown): Chain {
    var record = NoteInstruments.resolve(id), c = chains.get(record.id);
    if (c) return c;
    var bus = audioCtx.createGain(), compressor: DynamicsCompressorNode, trim: GainNode, lowpass: BiquadFilterNode | null = null;
    if (record.bus === 'rhodes') {
      // Rhodes' own tone and compression path.
      bus.gain.value = .6;
      lowpass = audioCtx.createBiquadFilter(); lowpass.type = 'lowpass'; lowpass.frequency.value = 8500;
      compressor = audioCtx.createDynamicsCompressor();
      compressor.threshold.value = -12; compressor.knee.value = 12; compressor.ratio.value = 4; compressor.attack.value = .001; compressor.release.value = .15;
      trim = audioCtx.createGain(); trim.gain.value = .6 * NoteAudioSuite.outputTrim('rhodes');
      bus.connect(lowpass); lowpass.connect(compressor); compressor.connect(trim);
    } else {
      // The acoustic and sustained voices: a wider-band, gentler bus with their own chord headroom.
      bus.gain.value = .8;
      compressor = audioCtx.createDynamicsCompressor();
      compressor.threshold.value = -14; compressor.knee.value = 12; compressor.ratio.value = 2; compressor.attack.value = .025; compressor.release.value = .2;
      trim = audioCtx.createGain(); trim.gain.value = NoteAudioSuite.outputTrim(record.id);
      bus.connect(compressor); compressor.connect(trim);
    }
    // The trim sits after the compressor: compression, tone and velocity response are untouched by it.
    trim.connect(dryGain); trim.connect(convolver);
    c = {instrument:record.id, bus:bus, lowpass:lowpass, compressor:compressor, trim:trim};
    chains.set(record.id, c);
    return c;
  }
  // A strip's nodes: stereo from its input on (a mono voice is upmixed exactly as the buses, room and guard always
  // did), so pan 0 is a pass-through rather than an equal-power -3 dB.
  function stripNodes(values: StripValues, destination: AudioNode): StripNodes {
    var input = audioCtx.createGain(), node: AudioNode = input;
    input.channelCount = 2; input.channelCountMode = 'explicit'; input.channelInterpretation = 'speakers';
    // The three bands in BANDS' order (low, mid, high), each into the next.
    var bands = (Object.keys(BANDS) as Band[]).map(function (band) {
      var b = BANDS[band], f = audioCtx.createBiquadFilter();
      f.type = b.type; f.frequency.value = b.frequency; if (b.Q) f.Q.value = b.Q; f.gain.value = values[band];
      node.connect(f); node = f; return f;
    });
    // Tracks pan; the master strip has no panner.
    var pan: StereoPannerNode | null = null;
    if ('pan' in values) { pan = audioCtx.createStereoPanner(); pan.pan.value = values.pan!; node.connect(pan); node = pan; }
    var level = audioCtx.createGain(); level.gain.value = levelGain(values.level); node.connect(level);
    level.connect(destination);
    return {input: input, pan: pan, low: bands[0], mid: bands[1], high: bands[2], level: level};
  }
  // Track strips: their current values, one set of nodes per instrument playing on the track (at most 9), and a
  // meter (made on the first read) that hears them all.
  // The master strip joins below, once the output guard is made.
  var strips = {} as Strips;
  shape.strips.forEach(function (channel) { if (channel !== 'master') strips[channel as TrackChannel] = {values:mix[channel as TrackChannel], instances:new Map(), meter:null}; });
  function trackInput(channel: TrackChannel, id: unknown) {
    var strip = strips[channel], record = NoteInstruments.resolve(id), instance = strip.instances.get(record.id);
    if (!instance) {
      instance = stripNodes(strip.values, chain(record.id).bus);
      if (strip.meter) instance.level.connect(strip.meter.input!);
      strip.instances.set(record.id, instance);
    }
    return instance.input;
  }
  // Where a voice of instrument `id` on `channel` plays: its track's strip, or (the backing) the instrument's chain.
  function input(channel: string, id: unknown): AudioNode {
    if (CHANNELS.indexOf(channel) === -1) throw new Error('Unknown mixer channel: ' + channel);
    return channel === 'backing' ? chain(id).bus : trackInput(channel as TrackChannel, id);
  }
  // Every voice names where it plays (engine.voice); the defaults below are only for callers that do not.
  audioSuite = NoteAudioSuite.create(audioCtx,function (kind: string) { return chain(kind).bus; },onEnded,options?.sampleBase);
  rhodesVoices = NoteRhodesVoice.create(audioCtx,null,onEnded);
  audioSuite.setRotary(settings.rotary);
  audioSuite.setOrganChorus(settings.organChorus);
  metroGain = audioCtx.createGain();
  metroGain.gain.value = 0.5 * (settings.metronomeVolume ?? DEFAULT_METRONOME_VOLUME) / 100;
  var outputGuard = NoteAudioSuite.outputGuard(audioCtx);
  convolver.connect(wetGain);
  recordingInput = audioCtx.createGain();
  externalBus = audioCtx.createGain();
  // The room and the sampler pads / song sum into the master strip, then the output guard.
  strips.master = stripNodes(mix.master, outputGuard) as MasterStrip;
  strips.master.values = mix.master; strips.master.meter = null;
  dryGain.connect(strips.master.input);
  wetGain.connect(strips.master.input);
  externalBus.connect(strips.master.input);
  outputGuard.connect(preMaster);
  preMaster.connect(masterGain);
  metroGain.connect(masterGain);
  // The speaker side. Under hard silence nothing is ever connected to the destination.
  var output = audioCtx.createGain();
  masterGain.connect(output);
  if (!options.silent) output.connect(audioCtx.destination);
  return {
    nodes:{dryGain:dryGain, wetGain:wetGain, convolver:convolver, masterGain:masterGain, preMaster:preMaster, metroGain:metroGain,
      strips:strips, chains:chains, outputGuard:outputGuard, recordingInput:recordingInput, externalBus:externalBus, output:output},
    suite:audioSuite, rhodes:rhodesVoices, chain:chain, input:input, mixer:shape
  };
}

function create(options: EngineOptions) {
  options = options || {} as EngineOptions;
  const settings = options.settings, onStatus = options.onStatus || function () {}, onState = options.onState || function () {};
  const onCreate = options.onCreate || function () {}, silent = !!options.silent;
  const inUse = options.instruments || (() => [settings().instrument]);
  // The mixer's shape for this engine's tracks.
  const shape = mixerShape(options.tracks), STRIPS = shape.strips, CHANNELS = shape.channels, channelFor = shape.channelFor, stripValues = shape.values, normalizeMixer = shape.normalize;
  let ctx: BaseAudioContext | null = null, graph: ReturnType<typeof buildGraph> | null = null, muted = options.muted === undefined ? silent : !!options.muted;
  // Voices in their release tail, oldest first. Held polyphony is bounded by distinct pitches, but a
  // glissando could stack hundreds of live tails inside one long release: cap them, stealing the oldest.
  const releasing: EngineVoice[] = [];
  function trackReleasing(v: EngineVoice) {
    if (v.ended) return;
    releasing.push(v);
    while (releasing.length > MAX_RELEASING) {
      var oldest = releasing.shift()!;
      try { oldest.stop(); } catch (e) {}
    }
  }
  function dropReleasing(v: unknown) {
    var i = releasing.indexOf(v as EngineVoice);
    if (i !== -1) releasing.splice(i, 1);
  }
  // A live context is resumed on use; a supplied (offline) context is driven by its owner.
  // (A live context: the engine made it, an AudioContext.)
  const resumeQuietly = () => { if (!options.context && (ctx!.state === 'suspended' || (ctx!.state as string) === 'interrupted')) (ctx as AudioContext).resume().catch(() => onStatus('Tap a key to enable sound.')); };
  function ensure() {
    if (ctx) { resumeQuietly(); return false; }
    if (options.context) ctx = options.context;
    else {
      // Where supported, treat this instrument as intentional media playback.
      try { if (root.navigator && (root.navigator as SessionNavigator).audioSession) (root.navigator as SessionNavigator).audioSession!.type = 'playback'; } catch (_) {}
      const Ctx = root.AudioContext || (root as {webkitAudioContext?: typeof AudioContext}).webkitAudioContext!;
      ctx = new Ctx({latencyHint:'interactive'});
      ctx.addEventListener('statechange', () => onState(ctx!.state));
    }
    onCreate(ctx);
    graph = buildGraph(ctx, settings(), {muted, silent, onEnded:dropReleasing, tracks:shape.tracks, sampleBase:options.sampleBase});
    warm();
    resumeQuietly();
    return true;
  }
  // Builds every in-use instrument's chain ahead of its first note. A compressor starts from rest and settles
  // over its release time, so a chain made at a note's onset would duck that note slightly; made here (graph
  // build, instrument selection, prepare) it is settled when the note comes. Any other is made on first use.
  function warm() {
    if (!graph) return;
    inUse().forEach(id => { if (id != null) graph!.chain(id); });
  }
  const time = () => ctx!.currentTime;
  function voice(midi: number, velocity: number, opts?: VoiceOptions): EngineVoice {
    opts = opts || {};
    ensure();
    const s = settings(), owner = opts.owner || 'player', at = opts.at;
    // An `at` left out compares false (undefined > n): the voice starts LEAD from now.
    const now = (at as number) > ctx!.currentTime ? at as number : ctx!.currentTime + NoteTransport.timing.LEAD;
    const record = NoteInstruments.resolve(opts.instrument || s.instrument), sound = NoteInstruments.sound(s, record.id);
    const channel = (CHANNELS.indexOf(opts.channel as string) !== -1 ? opts.channel : channelFor(owner)) as ChannelId, destination = graph!.input(channel, record.id);
    const atk = Math.max(0.002, sound.attackMs / 1000), rel = Math.max(0.05, sound.releaseMs / 1000), brightMul = sound.brightness / 8500;
    const level = opts.volume !== undefined ? opts.volume : owner === 'demo' ? s.accompanimentVolume : 1;
    const v = (record.engine === 'rhodes' ? graph!.rhodes.voice(midi, velocity, now, {release:rel, brightness:brightMul, volume:level, destination})
      : graph!.suite.voice(record.id, midi, velocity, now, {attack:atk, release:rel, brightness:brightMul, volume:level, registration:sound.organRegistration, destination})) as EngineVoice;
    v.owner = owner; v.instrument = record.id; v.channel = channel; v.accompaniment = owner === 'demo'; v.startAt = now;
    const release = v.release;
    v.release = function (when?: number) { const first = !v.released; release.call(v, when); if (first) trackReleasing(v); };
    return v;
  }
  // One writer per control; each keeps the time constant it was voiced with.
  function setReverb(reverb: number) {
    if (!graph) return;
    graph.nodes.dryGain.gain.setTargetAtTime(1 - reverb, time(), 0.05);
    graph.nodes.wetGain.gain.setTargetAtTime(reverb, time(), 0.05);
  }
  function setVolume(volume: number) { if (graph && !muted) graph.nodes.masterGain.gain.setTargetAtTime(volume, time(), 0.05); }
  function setMuted(value: unknown) {
    muted = !!value;
    if (graph) graph.nodes.masterGain.gain.setTargetAtTime(muted ? 0 : settings().volume, time(), 0.01);
  }
  function setRotary(speed: string) { if (graph) graph.suite.setRotary(speed); }
  function setOrganChorus(value: string) { if (graph) graph.suite.setOrganChorus(value); }
  // A mixer strip to these values (complete or partial; clamped), each parameter gliding over ~20 ms. The values
  // themselves live in settings.mixer (src/audio/mixer.ts is their one writer); this only moves the graph.
  function setMixer(channel: string, values: unknown) {
    if (!graph) return;
    const v = stripValues(channel, values), strip = graph.nodes.strips[channel as StripId], now = time();
    const keys = (Object.keys(v) as StripKey[]).filter(key => values && typeof (values as Record<string, unknown>)[key] === 'number');
    // The graph's copy, which a track's next instrument starts from; then every live set of nodes glides.
    keys.forEach(key => { strip.values[key] = v[key]!; });
    (channel === 'master' ? [strip as MasterStrip] : Array.from((strip as TrackStrip).instances.values())).forEach(nodes => keys.forEach(key => {
      const param = key === 'level' ? nodes.level.gain : key === 'pan' ? nodes.pan!.pan : nodes[key].gain;
      param.setTargetAtTime(key === 'level' ? levelGain(v.level) : v[key]!, now, RAMP);
    }));
  }
  // A strip's output right now (post-fader; master before the output guard), in dBFS: {peak, rms}. Its analyser is
  // made on the first read (a track's hears every instrument on it), so an unmetered mix carries none.
  function meter(channel: string): {peak: number; rms: number} {
    if (!graph || STRIPS.indexOf(channel) === -1) return {peak:-Infinity, rms:-Infinity};
    const strip = graph.nodes.strips[channel as StripId];
    if (!strip.meter) {
      const analyser = ctx!.createAnalyser(); analyser.fftSize = 2048;
      if (channel === 'master') (strip as MasterStrip).level.connect(analyser);
      // A track's meter first holds only its input (instances made later connect to it), then gets its analyser.
      else { const sum = ctx!.createGain(); sum.connect(analyser); (strip as TrackStrip).instances.forEach(nodes => nodes.level.connect(sum)); strip.meter = {input:sum} as Meter; }
      strip.meter = Object.assign(strip.meter || {}, {analyser, samples:new Float32Array(analyser.fftSize)});
    }
    const m = strip.meter; m.analyser.getFloatTimeDomainData(m.samples);
    let peak = 0, sum = 0;
    for (let i = 0; i < m.samples.length; i++) { const x = Math.abs(m.samples[i]); if (x > peak) peak = x; sum += x * x; }
    const db = (x: number) => x > 0 ? 20 * Math.log10(x) : -Infinity;
    return {peak:db(peak), rms:db(Math.sqrt(sum / m.samples.length))};
  }
  function applySoundSettings(s: EngineSettings) {
    setReverb(s.reverb); setVolume(s.volume); setRotary(s.rotary); setOrganChorus(s.organChorus);
    const mix = normalizeMixer(s.mixer);
    STRIPS.forEach(channel => setMixer(channel, mix[channel as StripId]));
  }
  // The room follows the selected instrument's reverb; each instrument's bus keeps its own fixed trim.
  function selectInstrument(id: unknown) {
    const record = NoteInstruments.resolve(id);
    if (graph) { setReverb(settings().reverb); warm(); }
    return record;
  }
  // Sample voices need their recordings before they sound: loaded when any instrument in use needs them.
  // Quiet: resolve/reject for the caller; otherwise report through onStatus and resolve true/false.
  function prepare(low: number, high: number, opts?: {quiet?: boolean}): Promise<boolean> {
    warm();
    if (!graph || !inUse().some(id => id != null && NoteInstruments.resolve(id).samples)) return Promise.resolve(true);
    if (opts && opts.quiet) return graph.suite.prepare(low, high).then(() => true);
    onStatus('Loading piano…');
    return graph.suite.prepare(low, high).then(() => { onStatus(''); return true; }, () => { onStatus('Piano could not load. Select it again to retry.'); return false; });
  }
  // The node a voice of instrument `id` on `channel` plays into: a track strip's input, or (the backing) the
  // instrument's bus. Built on first use.
  function busFor(id: unknown, channel?: string) { return graph && graph.input(channel || trackChannel(0), id); }
  return {
    ensure, voice, setReverb, setVolume, setMuted, setRotary, setOrganChorus, applySoundSettings, selectInstrument, prepare, busFor,
    setMixer, meter, mixer:shape,
    trackReleasing, releasing, hardMuted:silent,
    get LEAD() { return NoteTransport.timing.LEAD; },
    get ctx() { return ctx; },
    get muted() { return muted; },
    get suite() { return graph && graph.suite; },
    get nodes() { return graph && graph.nodes; },
    get output() { return graph && graph.nodes.output; },
    get taps() {
      if (!graph) return null;
      const n = graph.nodes;
      return {preMaster:n.preMaster, recordingInput:n.recordingInput, externalBus:n.externalBus, monitor:n.masterGain, click:n.metroGain};
    }
  };
}
const NoteAudioEngine = {create, buildGraph, createImpulseResponse, MAX_RELEASING, mixer:MIXER, mixerShape, get LEAD() { return NoteTransport.timing.LEAD; }};
export type NoteAudioEngineApi = typeof NoteAudioEngine;
export type AudioEngine = ReturnType<typeof create>;

// LEAD is a live getter on NoteAudioEngine (the transport's), so it is not a binding of its own.
export {create, buildGraph, createImpulseResponse, MAX_RELEASING, MIXER as mixer, mixerShape, NoteAudioEngine};

