/* The live audio: the AudioContext and graph (audio-engine.js), the transport every scheduled note and click runs on
   (audio-transport.js), mute, the taps a take records (preMaster, recordingInput) and the external bus, the output
   level the Display breathes with, and the one place a voice is built.

   ?mute=1 is hard silence: the engine is built silent (the mix is never connected to the speakers) and starts muted.
   preMaster (before mute and volume) is what takes record; recordingInput carries a connected audio input.

   The loop and the metronome schedule on one transport. A note handed over ahead gets its voice built at once,
   starting on its exact sample; the rest of the note (light, scenes, take log) runs on the note bus as it sounds. A
   transport's cancel drops whatever has not started. Every voice is built here: its owner ('player' or a loop
   track 'loop:t') decides its instrument (host.instrumentFor) and its mixer channel (the armed track's strip for
   live play). Import-only (main.js creates it). */
import {statusLine} from '../ui/message-line.js';
import type {SessionStore} from '../core/host.js';
import type {NoteBus} from '../core/note-bus.js';
import {playbackOf} from '../core/note-bus.js';
import type {AudioEngine, EngineSettings, EngineVoice, NoteAudioEngineApi as EngineModule} from './audio-engine.js';
import type {Transport, NoteTransportApi as TransportModule} from './audio-transport.js';
import type {Looper} from '../record/note-looper.js';

interface StatusElement { textContent: string | null }
interface ToggleElement { setAttribute(name: string, value: string): void; title: string }

export interface LiveAudioHost {
  Engine: EngineModule;
  Transport: TransportModule;
  /** How many loop tracks (each its own owner and mixer strip; default src/core/tracks.ts TRACK_COUNT). */
  tracks?: number;
  /** The live settings (read on every use: opening a setup replaces the object). */
  settings(): EngineSettings & {bpm: number};
  /** The one tempo the page shows (the click's: on the desktop the engine's, or a request it has not answered). The
      desktop's transport reads it; absent, settings.bpm. */
  tempo?(): number;
  /** ?mute=1: hard silence, and the session starts muted. */
  hardMute: boolean;
  /** Optional recordings for the legacy Web Audio sampler. */
  sampleBase?: URL;
  /** Every instrument that can sound now (the engine builds and prepares each). */
  instrumentsInUse(): (string | null | undefined)[];
  /** The instrument a voice of `owner` plays. */
  instrumentFor(owner: string): string;
  looper(): Pick<Looper, 'armed'> | null | undefined;
  /** The playable range as sounded (the normalizer's): what the first build prepares. */
  range(): {low: number; high: number};
  /** The note bus (created after this module): playback sounds through it. */
  bus(): NoteBus;
  document: {getElementById(id: string): unknown};
  store: SessionStore;
  /** The context exists (the take's PCM recorder loads its worklet on it). */
  contextCreated(ctx: BaseAudioContext): void;
  /** The context stopped running (suspended, interrupted or closed): a take and the loop stop. */
  interrupted(): void;
  /** The graph was built (the first ensure): the click starts when it is enabled. */
  started(): void;
  /** The legacy panel's controls follow mute. */
  refreshControls(): void;
}

export interface LiveAudio {
  readonly engine: AudioEngine;
  readonly transport: Transport;
  /** null until the first ensure(). */
  readonly ctx: BaseAudioContext | null;
  readonly muted: boolean;
  /** The desktop sends MIDI with local monitoring and Link Audio both off. */
  readonly midiOnly?: boolean;
  readonly preMaster: AudioNode | undefined;
  readonly recordingInput: AudioNode | undefined;
  readonly externalBus: AudioNode | undefined;
  /** Creates or resumes the context; the first time, builds the graph, meters it, prepares the range, starts the click. */
  ensure(): void;
  setMuted(muted: boolean): void;
  /** The Sound control's name, state and title. */
  refreshSoundControl(): void;
  /** The instrument's status line (#instrument-status, #audio-status). */
  status(text: string): void;
  /** The output level, 0–1 (RMS of preMaster, scaled), for the Display's mark. A fan-out tap: changes nothing heard. */
  outputLevel(): number;
  /** Full-range meter for visuals following dynamics above the display ceiling. */
  visualLevel?(): number;
  /** A voice of `owner` at `midi`; at: an exact audio-clock start (look-ahead), otherwise a hair from now. */
  voice(midi: number, velocity: number, owner: string, at?: number): EngineVoice;
  /** A loop track's notes: each track plays as its own owner ('loop:0', 'loop:1', …). */
  loopNoteOn(midi: number, velocity: number, at: number, track: number): void;
  loopNoteOff(midi: number, at: number, track: number): void;
  /** The note editor's audition: one note now through `track`'s instrument, as its loop owner plays it (the player
      never: no take hears it). A new one ends the one before; auditionOff ends it. */
  auditionOn(track: number, midi: number, velocity: number): void;
  auditionOff(track: number, midi: number): void;
  /** Running, with every voice's samples ready (24..96): the harnesses' one call before they play. */
  preparePlaying(): Promise<void>;
}

export function createLiveAudio(host: LiveAudioHost): LiveAudio {
  let muted = host.hardMute;
  let preMaster: AudioNode | undefined, recordingInput: AudioNode | undefined, externalBus: AudioNode | undefined;
  let levelMeter: AnalyserNode | null = null, levelSamples: Float32Array<ArrayBuffer> | null = null;
  // The note editor's audition sounding (one at a time).
  let audition: {track: number; midi: number} | null = null;
  const el = (id: string): unknown => host.document.getElementById(id);

  const engine = host.Engine.create({
    settings: host.settings, muted: host.hardMute, silent: host.hardMute, tracks: host.tracks,
    sampleBase: host.sampleBase,
    instruments: () => host.instrumentsInUse(),
    onStatus: text => { status(text); },
    onCreate: ctx => { host.contextCreated(ctx); },
    onState: () => {
      refreshSoundControl();
      const state = engine.ctx ? engine.ctx.state as string : '';
      if (state === 'suspended' || state === 'interrupted' || state === 'closed') host.interrupted();
    },
  });
  const transport = host.Transport.create<EngineVoice>({
    clock: () => engine.ctx ? engine.ctx.currentTime : 0,
    ready: () => { ensure(); },
    voice: (owner, midi, velocity, at) => voice(midi, velocity, owner, at),
    start: (owner, midi, velocity, built) => {
      const bus = host.bus();
      bus.on({...playbackOf(owner), midi, velocity, voice: built});
      const n = bus.held.get(midi);
      return !built || (!!n && n.voices.get(owner) === built);
    },
    stop: (owner, midi, at) => { host.bus().off({...playbackOf(owner), midi, at}); },
    tempo: () => host.settings().bpm,
  });

  // The audio engine's state line: held while it lasts (an empty text releases it); notices pass over it.
  function status(text: string): void {
    statusLine().hold('audio', text);
  }
  function refreshSoundControl(): void {
    const button = el('sound-toggle') as ToggleElement | null;
    if (!button) return;
    const ready = !!engine.ctx && engine.ctx.state === 'running';
    // The name matches the visible word ("Sound off" / "Sound on"); aria-pressed carries the state.
    button.setAttribute('aria-label', 'Sound');
    button.setAttribute('aria-pressed', String(ready && !muted));
    button.title = muted ? 'Sound off · Enable sound' : ready ? 'Sound on · Mute sound' : 'Enable sound';
  }
  function setMuted(m: boolean): void {
    muted = !!m;
    host.store.setSession({muted});
    refreshSoundControl();
    engine.setMuted(muted);
    host.refreshControls();
  }
  function outputLevel(): number {
    const ctx = engine.ctx;
    if (!levelMeter || !levelSamples || !ctx || ctx.state !== 'running') return 0;
    levelMeter.getFloatTimeDomainData(levelSamples);
    let sum = 0;
    for (let i = 0; i < levelSamples.length; i++) sum += levelSamples[i] * levelSamples[i];
    return Math.min(1, Math.sqrt(sum / levelSamples.length) * 5);
  }
  function ensure(): void {
    if (!engine.ensure()) return;
    const taps = engine.taps!;
    preMaster = taps.preMaster; recordingInput = taps.recordingInput; externalBus = taps.externalBus;
    if (!levelMeter) {
      levelMeter = engine.ctx!.createAnalyser(); levelMeter.fftSize = 512;
      levelSamples = new Float32Array(levelMeter.fftSize); preMaster.connect(levelMeter);
    }
    const {low, high} = host.range();
    engine.prepare(low, high);
    host.started();
  }
  function voice(midi: number, velocity: number, owner: string, at?: number): EngineVoice {
    ensure();
    const looper = host.looper(), channel = engine.mixer.channelFor(owner, looper ? looper.armed : 0);
    return engine.voice(midi, velocity, {owner, at, instrument: host.instrumentFor(owner), channel});
  }

  return {
    engine, transport,
    get ctx() { return engine.ctx; },
    get muted() { return muted; },
    get preMaster() { return preMaster; },
    get recordingInput() { return recordingInput; },
    get externalBus() { return externalBus; },
    ensure, setMuted, refreshSoundControl, status, outputLevel, voice,
    loopNoteOn(midi, velocity, at, track) { transport.noteOn(host.Transport.owner('loop', track), midi, velocity, at); },
    loopNoteOff(midi, at, track) { transport.noteOff(host.Transport.owner('loop', track), midi, at); },
    auditionOn(track, midi, velocity) {
      if (audition) transport.noteOff(host.Transport.owner('loop', audition.track), audition.midi);
      audition = {track, midi};
      transport.noteOn(host.Transport.owner('loop', track), midi, velocity);
    },
    auditionOff(track, midi) {
      if (!audition || audition.track !== track || audition.midi !== midi) return;
      audition = null;
      transport.noteOff(host.Transport.owner('loop', track), midi);
    },
    async preparePlaying() { ensure(); await (engine.ctx as AudioContext).resume(); await engine.prepare(24, 96, {quiet: true}); },
  };
}
