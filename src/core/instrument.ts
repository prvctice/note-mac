/* The instrument's contracts: the types the boot (src/core/main.ts) and the interface (the surfaces src/app.ts makes after
   it) are wired with. Types only: no state, nothing to evaluate.

   - Instrument: the instrument's API, what the interface and the scenes call and read (scene settings, setups, tempo
     and the click, recording, mute, the audio taps, the note bus's facade, the mixer, each track's instrument, …).
   - Parts: the objects the boot made that the interface wires to (the note bus, the panel system, the Sound controls,
     the takes' batch API and view, the looper and its home).
   - InterfaceLinks: what the interface hands back to the instrument once it is made (main.ts's connectInterface): the
     panel (Esc), the Library's menus, the take player and the chosen audio output, which the instrument's own events use.
   - TestReadings / TestFacade: what only the test harnesses read. Under ?test the page publishes window.__vizi (src/core/
     test-facade.ts): the API, these readings and the parts the harnesses drive. Nothing in the app reads them. */
import type {NoteBus, HeldNote, PulseNote} from './note-bus.js';
import type {SceneHost} from './scenes.js';
import type {Layers} from '../ui/layer.js';
import type {SoundControls} from '../ui/sound-controls.js';
import type {TakeShelf, PCMStats} from '../record/takes.js';
import type {LooperHost} from '../record/looper-host.js';
import type {Setup} from '../record/setup.js';
import type {RecordMode, RecordingState} from '../record/recorder.js';
import type {AudioEngine, EngineVoice} from '../audio/audio-engine.js';
import type {Mixer} from '../audio/mixer.js';
import type {ClickState, LoopTiming} from '../audio/click.js';
import type {NoteExpressionValue} from '../input/note-expression.js';
import type {TakesView} from '../ui/takes-shelf.js';
import type {Display} from '../ui/note-display.js';
import type {TimelineView} from '../ui/note-timeline.js';
import type {NotePlayer} from '../ui/release-ui.js';
import type {NoteShellApi} from '../ui/scene-shell.js';
import type {SidePanelHost} from '../ui/side-panel.js';
import type {AudioOutput} from '../input/device-setup.js';
import type {Galaxy} from '../../scenes/galaxy/app-scene.js';
import type {NoteLibraryApi} from '../record/note-library.js';
import type {AppStore} from './store.js';
import type {NoteStorageApi} from './storage.js';
import type {NoteWelcomeScenesApi} from '../ui/welcome-scenes.js';

/** A scene's settings as a draft (scene-catalog.ts's keys and values). */
export type SceneValues = Record<string, unknown>;
/** What Pool reads of the instrument's settings (sharedPoolSettings). */
export interface PoolSettings { active: boolean; ducks: boolean; weather: string; intensity: number; exposure: number; roomLight: number; pet: string }

/** The instrument's API (main.ts): what the interface and the scenes use. */
export interface Instrument {
  /** The scenes' shared musical envelopes (note-expression.ts), as they stand this frame. */
  readonly expression: NoteExpressionValue | null | undefined;
  /** The scene on screen: its world id ('cloud' for Galaxy). */
  readonly sceneWorld: string;
  getSceneSettings(world: string): SceneValues;
  applySceneSettings(world: string, draft: SceneValues): void;
  captureSetup(): Setup;
  restoreSetup(setup: Setup): Promise<void>;
  readonly recordingActive: boolean;
  readonly tempo: number;
  setMuted(muted: boolean): void;
  outputLevel(): number;
  /** Full-range meter for visuals following dynamics above the display ceiling. */
  visualLevel?(): number;
  get metronomeVolume(): number;
  set metronomeVolume(percent: number);
  onMetronomeVolume(fn: () => void): () => void;
  get countIn(): number;
  set countIn(bars: unknown);
  /** The shown count-in changed where settings.countIn does not say so (the desktop's request); unsubscribe. */
  onCountIn(fn: () => void): () => void;
  readonly clickBeat: number | null;
  readonly readout: {note: string; bpm: number; key: string; sound: string};
  toggleMetronome(): void;
  readonly sharedPoolSettings: PoolSettings;
  tapTempo(): void;
  setTempo(bpm: number): void;
  stopRecording(notice?: string): void;
  startRecording(mode?: RecordMode): Promise<void>;
  readonly muted: boolean;
  /** The desktop sends MIDI with local monitoring and Link Audio both off. */
  readonly midiOnly?: boolean;
  readonly ctx: BaseAudioContext | null;
  readonly masterGain: AudioNode | null | undefined;
  readonly output: AudioNode | null;
  ensureAudio(): void;
  readonly externalBus: AudioNode | undefined;
  readonly recordingInput: AudioNode | undefined;
  disconnectMIDI(): void;
  panicMIDI(): void;
  readonly inputReady: boolean;
  audioPulse(band: number, energy: number, x: number, y: number): void;
  clearAudioPulses(): void;
  trackInstrument(track: number): string;
  setTrackInstrument(track: number, id: string): Promise<boolean>;
  readonly mixer: Mixer;
  readonly loopTiming: LoopTiming;
  preparePlaying(): Promise<void>;
  noteOn(midi: number, velocity: number): void;
  noteOff(midi: number): void;
  /** The note editor's audition (note-audition.ts): `midi` at `velocity` (0–1) through `track`'s own instrument, as
      the track plays it back, never as the player (no take hears it); a new one ends the one before. */
  auditionOn(track: number, midi: number, velocity: number): void;
  auditionOff(track: number, midi: number): void;
  readonly activeNotes: Map<number, HeldNote | PulseNote>;
}
/** What Pool uses of the instrument (main.ts hands it to Pool's entry; the study page uses its iframe's __vizi). */
export type PoolInstrument = Pick<Instrument, 'sharedPoolSettings' | 'noteOn' | 'noteOff' | 'setMuted' | 'activeNotes' | 'expression'>;

/** The objects main.ts made that the interface wires to. */
export interface Parts {
  /** The note bus (release-ui.ts plays a focused key through it). */
  readonly bus: NoteBus;
  /** The one panel system (src/ui/layer.ts): every surface registers with it. */
  readonly layers: Layers;
  /** The Sound panel's controls (sound-controls.ts). */
  readonly soundControls: SoundControls;
  /** The Library's batch operations (src/record/takes.ts). */
  readonly takes: TakeShelf['api'];
  /** The take shelf's actions (src/ui/takes-shelf.ts): the website's Recordings panel draws the takes from them. */
  readonly takesView: TakesView;
  /** The looper and its home (src/record/looper-host.ts): the Tracks band renders it. */
  readonly looper: LooperHost['looper'];
  readonly looperHost: LooperHost;
}

/** The recordings, opened: the website's Recordings panel (src/app.ts). */
export interface NoteMenus { showRecordings(): void }
/** What the interface hands back to the instrument (main.ts's connectInterface); null where a surface is absent. */
export interface InterfaceLinks {
  /** The take view opens the recordings after a take (src/ui/takes-shelf.ts). */
  menus: NoteMenus | null;
  /** The take player tells its layer it opened or closed (src/ui/takes-shelf.ts). */
  player: NotePlayer | null;
  /** The take player plays on the chosen output (device-setup.ts). */
  output: AudioOutput | null;
}

/** What only the harnesses read and call (window.__vizi under ?test, src/core/test-facade.ts). */
export interface TestReadings {
  /** The tempo the scenes and the transport read (each the one the page shows). */
  readonly tempoReaders: {scenes: number; transport: number};
  readonly coreBackends: {rhodesControl: 'rust'; instrumentCatalog: 'rust'; noteBus: 'rust' | 'typescript'; transport: 'rust' | 'typescript'; metronome: 'rust' | 'typescript'; clickController: 'rust'; looper: 'rust' | 'typescript'; expression: 'rust' | 'typescript'; takeLog: 'rust' | 'typescript'; instruments: 'rust' | 'typescript'; mixer: 'rust' | 'typescript'; settings: 'rust' | 'typescript'; setups: 'rust'; sceneQuality: 'rust'; canvasInput: 'rust'; keyboardInput: 'rust'; layers: 'rust'; sceneRegistry: 'rust'; keyActivation: 'rust'; takeShelf: 'rust'; recorder: 'rust' | 'typescript'; store: 'rust' | 'typescript'; settingsModel: 'rust' | 'typescript'; sceneSwitch: 'rust' | 'typescript'; midiInput: 'rust'; sceneCatalog: 'rust' | 'typescript'; keyboardView: 'rust' | 'typescript'; music: 'rust'; readout: 'rust' | 'typescript'; hint: 'rust' | 'typescript'; timelineEdit: 'rust'; timelineNotes:'rust'; loopPersistence: 'rust'; timelineViewport: 'rust'; computerKeys: 'rust' | 'typescript'};
  loadSignalMedia(file: unknown): Promise<unknown>;
  resetSignalMedia(): void;
  advanceSignalMedia(direction: number): unknown;
  /** 'idle', 'starting', 'recording' or 'stopping'. */
  readonly recordingState: RecordingState;
  readonly metronomeOn: boolean;
  /** 'off' | 'armed' | 'sounding' (src/audio/click.ts). */
  readonly metronomeState: ClickState;
  /** preservePlaying === true keeps the loop playing. */
  releaseAllNotes(preservePlaying?: unknown): void;
  readonly audioEngine: AudioEngine;
  readonly preMaster: AudioNode | undefined;
  loopNoteOn(midi: number, velocity: number, at: number, track: number): void;
  loopNoteOff(midi: number, at: number, track: number): void;
  followArmedTrack(): void;
  /** Voices in their release tail. */
  readonly releasing: EngineVoice[];
  sceneStats(id: string): unknown;
  readonly skateStats: unknown;
  readonly prismStats: unknown;
  readonly sceneStatus: ReturnType<SceneHost['state']>;
  readonly renderScale: number;
  /** The picture governor's published state (scene-quality.ts pictureQuality()). */
  readonly pictureQuality: import('./scene-quality.js').PictureQuality;
  readonly audioSuite: unknown;
  readonly lastTakeStats: (PCMStats & {held: number; releasing: number}) | null;
  readonly glStats: Galaxy['glStats'];
}

/** The parts the harnesses drive besides the API and the readings. */
export interface TestParts {
  readonly library: NoteLibraryApi;
  readonly looper: LooperHost['looper'];
  readonly looperHost: LooperHost;
  readonly takes: TakeShelf['api'];
  readonly bus: NoteBus;
  readonly store: AppStore;
  readonly storage: NoteStorageApi;
  readonly welcome: NoteWelcomeScenesApi;
  readonly shell: NoteShellApi | null;
  readonly timeline: TimelineView | null;
  readonly display: Display | null;
  readonly menus: NoteMenus | null;
  /** The split view's host (desktop only). */
  readonly sidePanel: SidePanelHost | null;
}
/** window.__vizi under ?test. */
export type TestFacade = Instrument & TestReadings & TestParts;
