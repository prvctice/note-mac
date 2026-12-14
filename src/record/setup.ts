/* Setups: the instrument as it is now, captured to be opened again (session-ui.js saves them in the Library as
   personal setups): the settings (sound, mixer, scene, key, tempo, click), mute and the loop. A setup saved by an
   older version may also carry an `accompaniment`; it is ignored.

   Opening is all or nothing. A setup whose instrument cannot load (the piano samples) stops before sound or click
   change, and the previous setup is put back exactly (settings, saved settings, loop and the
   tracks' instruments, click, sound settings); ?mute=1 stays silent through both. A setup with a loop plays its
   armed track's instrument live (the loop's own wins over the saved selection); without one the setup's selection
   goes live and onto the armed track, and the current loop's tracks keep what they play. Import-only. */
import type {Looper} from './note-looper.js';

export interface Setup {
  version: 1;
  muted: boolean;
  settings: SetupSettings;
  loop?: unknown;
}
export interface SetupSettings { instrument: string; metronomeOn?: unknown; [key: string]: unknown }

/** Opt-in native owner. Resolve only after complete guarded application or
    refusal with prior music/presentation intact. The host owns preparation,
    cancellation and rollback; false must not cause a frontend rollback. */
export interface SetupTransaction {apply(setup: Setup, open: boolean, signal: AbortSignal): Promise<boolean>}

export interface SetupHost {
  settings(): SetupSettings;
  /** Loads a setup's settings through the schema (as a fresh load: the click off) and makes them the live settings. */
  adopt(saved: SetupSettings): SetupSettings;
  muted(): boolean;
  /** ?mute=1. */
  hardMuted(): boolean;
  setMuted(muted: boolean): void;
  /** A take is starting or recording. */
  recording(): boolean;
  looper(): Partial<Looper> | null | undefined;
  /** Every note off, the loop stopped. */
  releaseAll(): void;
  click: {stop(): void; start(): void; sync(): void; showTempo(): void};
  instruments: {keepTrackInstruments(outgoing: string): void; select(id: string): Promise<boolean>; armedInstrument(): string | null};
  /** The views a setup refreshes, in this order after its settings are in: */
  save(): void;
  applyGround(): void;
  buildKeyboard(): void;
  applyKeyboardMin(): void;
  /** The engine's sound settings (reverb, volume, rotary, organ chorus, the mixer). */
  applySound(): void;
  /** Announces every mixer strip. */
  publishMixer(): void;
  refreshControls(): void;
}
export interface Setups {
  readonly backend?: 'rust';
  /** Ends only this controller and its pending continuations, never shared audio resources. */
  dispose?(): void;
  capture(): Setup;
  /** Opens a setup; rejects (with everything as it was) when it cannot. */
  restore(setup: Setup): Promise<void>;
  /** Applies a setup. open: stop at an instrument that cannot load (resolves false) before sound or click
      change; otherwise apply everything and never play. */
  apply(setup: Setup, open: boolean): Promise<boolean>;
}

export interface SetupBackend {
  readonly backend: 'rust';
  create(host: SetupHost): Setups;
  createTransactional?(host: SetupHost, transaction: SetupTransaction): Setups;
}
let installed: SetupBackend | undefined;
export function installRustSetups(backend: SetupBackend): void {
  if (!backend || backend.backend !== 'rust' || typeof backend.create !== 'function') throw new Error('The Rust setup backend is required.');
  installed = backend;
}
export function setupsBackend(): 'rust' {
  if (!installed) throw new Error('Rust setups are not initialized.');
  return 'rust';
}
export function createSetups(host: SetupHost): Setups {
  if (!installed) throw new Error('Rust setups are not initialized.');
  return installed.create(host);
}
/** Explicit composition prevents a legacy host from silently ignoring async
    transaction semantics. Existing website creation performs no extra probes. */
export function createTransactionalSetups(host: SetupHost, transaction: SetupTransaction): Setups {
  if (!installed?.createTransactional) throw new Error('Rust setup transactions are not initialized.');
  return installed.createTransactional(host, transaction);
}
