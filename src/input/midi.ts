/* A MIDI keyboard (Web MIDI). Connecting asks for permission once; every hot-plug refreshes the device list without a
   reload. The keyboard the player chose is remembered (NoteStorage 'midiDevice', by id and by name for ports that come
   back with a new id); when it vanishes NOTE waits for it rather than switching to another keyboard on its own, and
   whatever it held stops sounding, its pedal lifts and its wheel centres.

   Messages: running status (in and across packets), real-time bytes anywhere skipped, system messages cancel running
   status; the channel selector filters by channel. Note-on plays (velocity 0 is a note-off), CC64 is the sustain pedal
   (a released key keeps ringing until the pedal lifts; the finger lift is logged), the 14-bit wheel bends the held notes
   on the canvas drag-bend range (±2 semitones; a note struck with the wheel bent starts bent), CC120/123 release
   everything, CC121 centres the wheel and lifts the pedal; other controllers and program changes go to the bus as
   controls (main.js announces them as 'note-midi-control').

   Talks only to the note bus for notes, and to the DOM's MIDI controls (#midi-connect, #midi-device, #midi-device-row,
   #midi-channel, #midi-status, #midi-ind). Import-only (main.js creates it). */
import type {NoteBus} from '../core/note-bus.js';
import type {MidiDeviceChoice} from '../core/storage.js';

export interface MidiPort {
  readonly id: string;
  readonly name?: string | null;
  readonly state?: string;
  onmidimessage: ((e: {data: ArrayLike<number>}) => void) | null;
  close?(): Promise<unknown>;
}
export interface MidiAccessLike {
  readonly inputs: {get(id: string): MidiPort | undefined; values(): IterableIterator<MidiPort>};
  onstatechange: ((e?: unknown) => void) | null;
}
export interface MidiNavigator { requestMIDIAccess?(options: {sysex: boolean}): Promise<MidiAccessLike> }
interface ElementLike {
  textContent: string | null;
  hidden: boolean;
  disabled?: boolean;
  value?: string;
  classList: {add(name: string): void; remove(name: string): void};
  replaceChildren(...nodes: unknown[]): void;
  appendChild(node: unknown): unknown;
}
export interface MidiHost {
  bus: NoteBus;
  document: {getElementById(id: string): unknown; createElement(tag: string): unknown};
  navigator: MidiNavigator;
  storage: {read(key: 'midiDevice'): MidiDeviceChoice | null; write(key: 'midiDevice', value: {id: string; name: string}): unknown};
  /** The MIDI status line is also the session's midi state (NoteStore). */
  session(midi: {status: string; device: string | null}): void;
  ensureAudio(): void;
  timers?: {setTimeout(fn: () => void, ms: number): unknown; clearTimeout(id: unknown): void};
}
export type MidiMessage = [number, number, number];

export interface MidiInput {
  readonly backend?: 'rust';
  dispose?(): void;
  /** Connect (asks for permission the first time), or refresh the devices once connected. */
  connect(): void;
  refresh(): void;
  select(id: string): void;
  disconnect(): void;
  /** Releases every note this keyboard holds and lifts its pedal (also CC120/123). */
  panic(): void;
  /** Forgets the held and pedalled notes (main.js's releaseAllNotes has already released them). */
  reset(): void;
  /** Wires the page's MIDI controls; says so when the browser has no Web MIDI. */
  attach(): void;
  setStatus(text: string): void;
  /** The port's message handler. */
  readonly onMessage: (e: {data: ArrayLike<number>}) => void;
  handle(status: number, d1: number, d2: number): void;
  readonly input: MidiPort | null;
  readonly access: MidiAccessLike | null;
  /** Lets tests stand in a MIDIAccess without the permission prompt. */
  setAccess(access: MidiAccessLike | null): void;
  readonly sustain: boolean;
  readonly wheel: number;
  /** incoming note -> the (possibly scale-snapped) pitch it plays */
  readonly held: ReadonlyMap<number, number>;
  readonly pedalled: ReadonlySet<number>;
}

export interface MidiBackend {
  readonly backend: 'rust';
  parseMIDI(data: ArrayLike<number>, running?: number): {messages: MidiMessage[]; running: number};
  bendSemitones(lsb: number, msb: number): number;
  createMidiInput(host: MidiHost): MidiInput;
}
let backend: MidiBackend | undefined, used = false;
export function installRustMidiInput(next: MidiBackend): void {
  if (used) throw new Error('The Rust MIDI input is already in use.');
  if (!next || next.backend !== 'rust' || typeof next.parseMIDI !== 'function' || typeof next.bendSemitones !== 'function' || typeof next.createMidiInput !== 'function') throw new Error('A Rust MIDI input backend is required.');
  backend = next;
}
function required(): MidiBackend {
  if (!backend) throw new Error('The Rust MIDI input has not been initialized.');
  used = true; return backend;
}
export function midiInputBackend(): 'rust' { return required().backend; }
export function parseMIDI(data: ArrayLike<number>, running?: number): {messages: MidiMessage[]; running: number} { return required().parseMIDI(data, running); }
export function bendSemitones(lsb: number, msb: number): number { return required().bendSemitones(lsb, msb); }
export function createMidiInput(host: MidiHost): MidiInput { return required().createMidiInput(host); }
