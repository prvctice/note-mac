/* Beat-based phrase looper. Only player notes are captured; playback owns its notes.
   With lookahead>0 playback is scheduled on the audio clock: each tick emits the events due
   before now+lookahead with their exact time; whatever has not sounded is cancelled on pause,
   undo and finish. lead: how far ahead of the clock a (re)started loop puts its downbeat.
   Tracks 0 … tracks-1 (create({tracks}); the instrument's two, src/core/tracks.ts) share one length; each layer
   belongs to the track armed when it was committed.
   A muted track is not scheduled but can still be overdubbed silently; arming or recording unmutes.
   The first take sets the length in whole bars (rounded up; at least one): meter() gives the beats per
   bar (default 4).
   loop (default true): playback repeats. Off, playback plays through once and stops at the end of the
   length (setLoop(on) changes it at any time), and an overdub is linear, like tape: running past the end
   extends the length (rounded up to whole bars when the pass is committed). On, overdubs wrap.
   stop() pauses where the loop stands and play() goes on from there (from 0 at the end with loop off, and
   after clear or load); locate(beat) moves it. setLength(beats) changes the length in whole bars; notes at
   or past it are kept but silent, so lengthening again brings them back.
   quantize(track, division): note starts snap to a 1/4, 1/8 or 1/16 grid or its triplets (division 1, .5, .25,
   2/3, 1/3, 1/6 beats; 0 is off), setQuantizeStrength(track, 0–1) of the way there (1, the whole way, by
   default), keeping durations; each note keeps its played beat as raw, so off restores it and a new grid snaps
   from it. A quantized track snaps the passes recorded into it too.
   Every committed note has an id (unique in this looper, saved): editNote, deleteNote and addNote change single
   notes (batch(fn) and editNotes make many changes one step). undo/redo step through a history (not saved) of
   passes, note edits, deletes and adds, quantize, clearTrack and setLength, up to HISTORY.steps steps and
   HISTORY.notes notes kept across them (the oldest steps go first); mutes and solos are not part of it.
   solo(track): while any track is soloed, the others are silent (kept apart from mute).
   While an overdub records, deleting every committed note keeps the loop and the pass running (silent until the
   pass is kept); it empties when that pass ends with no notes. Every change publishes (onState), setLoop too.
   Cycle recording (loop on): each time an overdub wraps, the pass so far is kept as a take and the next pass
   begins on the same track. The takes of one recording form a group ({group, take} on each layer, saved); only
   its active take plays and is drawn (the newest when the recording ends; chooseTake picks another). While the
   group records, its takes are silent. A pass with no notes is not kept, and a recording that keeps one pass
   is a plain layer. Undo takes the whole recording back in one step.
   Host callbacks carry the track: noteOn(midi, velocity, when, track), noteOff(midi, when, track); the loop's
   sounding notes are counted per track and pitch, so two tracks on one pitch never cut each other off.
   setInstrument(track, id) keeps a per-track instrument id for the host (null: the global one), saved.
   The click: click(when, accent, beat) is called for every whole beat the transport runs through (playing,
   recording, overdubbing; never stopped or waiting), handed over on the same look-ahead as the notes and
   cancelled with them (cancel). Bar lines are the loop's: position 0 is bar 1's downbeat, accent on each bar's
   first beat (meter()), across wraps, locates, resumes and tempo changes. countIn() -> bars: a first take on an
   empty looper starts at once, that many bars before bar 1 (clicks only; notes played then start on bar 1), instead
   of waiting for the first note; 0 (the default) waits as before. The publish says countIn while it runs.
   Any record() from a stopped transport counts in the same way: an overdub from a paused loop starts that many
   bars before the record position, with clicks only (no notes) until it; from a running loop it punches in at
   once. click(when, accent, beat, count): count is true for the count-in's clicks (the host sounds them even
   with its click off); beat is the song beat (below the record position in a count-in).
   The cycle: setCycle(start, end) in whole bars (null: follow the song, {0, length}, the default). With the loop
   on, playback, overdubs and their takes run inside it and wrap its end to its start (locate and play outside it
   go to its start); off, playback runs to the song end (length). length grows to cover the cycle; a shorter
   setLength pulls the cycle in. position, regions, takes and the click are in song beats; the beat getter counts
   from the cycle start.
   Regions: each layer is a region (regions() index). regionMove, regionDelete, regionDuplicate, regionSplit,
   regionLoop, regionsCopy/regionsPaste and deleteNotes are one history step each (batch-friendly). A take's
   region stands for its whole group: move, split, loop and delete act on every take; duplicate and copy take
   the active one. Placing notes past the song end extends it in whole bars.

   An ES module (src/record/looper-host.ts creates the app's looper), over the transport's timing (audio-transport.js)
   and the track count (src/core/tracks.ts). The stored format (sanitize) is loop-format.ts and the autosave (persist)
   loop-autosave.ts; NoteLooper bundles the three. */
import type {TransportIntent, TransportPhase, EditGate} from './transport-phase.js';
import type {TimerId} from '../audio/audio-transport.js';
import type {AudioClip, TimelineAction,EditReceipt} from '../platform/protocol.generated.js';
// The stored format (sanitize, its limits and grids) and the autosave are their own modules; NoteLooper bundles them.
import type {LoopNote, Layer, Cycle, LoopData, StoredLoop} from './loop-format.js';
import {LIMITS, sanitize} from './loop-format.js';
import {persist, LOOP_TOO_LARGE} from './loop-autosave.js';
export type {LoopNote, Layer, Cycle, LoopData, StoredLoop} from './loop-format.js';
export type {LoopStorage, PersistOptions} from './loop-autosave.js';

export interface TrackInfo { notes: number; layers: number; muted: boolean; soloed: boolean; /** Its own name (desktop); absent: "Track N". */ name?: string | null }
/** What every publish hands onState. */
export interface LooperState {
  state: string; layers: number; beats: number; beat: number; cycle: Cycle; waiting: boolean; countIn: boolean;
  /** While counting in: the count-in's length in beats, as the engine counts it (an audio take's floor included). */
  countBeats?: number;
  /** The song's time signature (absent: 4/4). */
  meter?: string;
  /** The engine's one transport phase (src/record/transport-phase.ts reads it; state, waiting and countIn are its views). */
  phase?: TransportPhase;
  message: string; armed: number; loop: boolean; tracks: TrackInfo[];
  /** How many tracks the song uses (1 up to tracks.length): the desktop's songs choose it (addTrack, removeTrack);
      the website's always use every track. */
  tracksInUse?: number;
  /** The audio track recording alongside the armed MIDI track (a two-target pass; the desktop host only). */
  withAudio?: number;
  /** Play has something to play: notes, or drums with a beat (the engine's one answer, rust/src/looper.rs playable). */
  playable?: boolean;
}
/** A note as notes() draws it: committed (with its id), or of the pass (draft) or still held (open). */
export interface DrawnNote {
  id?: number; beat: number; duration: number; midi: number; velocity: number; track: number; layer: number; raw?: number;
  group?: number; take?: number; active?: boolean; draft?: boolean; open?: boolean;
}
/** A region as regions() lists it (live: the pass being recorded). */
export interface Region {
  track: number; layer: number; start: number; end: number; group: number | null; take: number | null | undefined;
  takeCount: number; active: boolean; live?: boolean; moveLimits: [number,number]; reach: number; bar: number; repeatLimit: number;
  /** The part's name while the song is open: it follows the part through edits of others and undo (0: live). */
  key: number;
  /** A live loop: the part repeats from `end` to here. */
  loopEnd?: number;
  /** An audio part: its take, the song beat of its first sample and the tempo it is counted at. */
  audio?: AudioClip;
  /** Its knob movement was recorded with it. */
  movement?: boolean;
}
export interface TakeGroup { group: number; takes: {take: number | undefined; layer: number; notes: number; active: boolean}[] }
/** A note change: any of beat, midi, duration. */
export interface NoteChange { beat?: number; midi?: number; duration?: number; /** 0–1 */ velocity?: number }
interface ClipNote { beat: number; duration: number; midi: number; velocity: number; raw?: number }
/** regionsCopy's clipboard: plain data, beats from the earliest region's start. */
export interface Clip { kind: 'note-regions'; version: 2; regions: {track: number; start: number; end: number; group?:number;take?:number;active?:boolean;notes: ClipNote[];
  /** An audio part (no notes): the same take, its first sample relative like the part. */
  audio?: AudioClip;
  /** A live loop's end, relative like the part. */
  loopEnd?: number}[] }
/** A clipboard as pasted (from anywhere): regionsPaste checks it. */
export interface PastedClip { kind?: string; version?:number;regions?: ({group?:number;take?:number;active?:boolean;track?: number; start?: number; end?: number; notes?: (ClipNote | null)[];audio?:unknown;loopEnd?:number} | null)[] }
export interface LooperOptions {
  clock(): number;
  tempo(): number;
  noteOn(midi: number, velocity: number, when: number | undefined, track: number): void;
  noteOff(midi: number, when: number | undefined, track: number): void;
  onState(state: LooperState): void;
  onChange?(): void;
  cancel?(now: number): void;
  meter?(): number;
  lookahead?: number;
  lead?: number;
  loop?: boolean;
  interval?: number;
  /** Every whole beat the transport runs through: when, accent, the song beat, and whether it is a count-in's. */
  click?: ((when: number, accent: boolean, beat: number, count: boolean) => void) | null;
  countIn?(): number;
  setTimer?(run: () => void, ms: number): TimerId;
  clearTimer?(id: TimerId): void;
  /** How many tracks (default the instrument's: src/core/tracks.ts TRACK_COUNT; trackCount()). */
  tracks?: number;
  /** Each song uses its own number of tracks, 1 up to `tracks` (a test desktop host, as the native one does: a new song
      has one, addTrack/removeTrack change it). Without it (the website) every song uses all `tracks`. */
  variableTracks?: boolean;
  /** A host that records and plays audio tracks (a test desktop host; the website has none): record(track, beat, when)
      starts a take and answers its number (the file take-<n>; 0: none could start), stop(when) ends it, clip plays a
      stretch of a take's file. Without it audio parts load and draw but never record or play. */
  audio?: {record(track: number, beat: number, when: number): number; stop(when: number): void;
    clip?(track: number, id: string, when: number, offset: number, until: number): void} | null;
  /** A song's drum hit (a test desktop host): the voice (0–11), its General MIDI pad, velocity (accent applied), the
      audio-clock moment, the song beat, the lane step and the hit's sound (JSON). One-shot; a later cancel(now)
      withdraws hits not yet started. Without it hits are ignored. */
  hit?: ((voice: number, pad: number, velocity: number, when: number, beat: number, step: number, sound: unknown) => void) | null;
  /** Tracks moved while notes sound (a track before them removed, or its undo): each [from, to] track's held notes are
      `to`'s from now on, sounding on. True when the host re-addressed them; without it (or false) the looper ends them
      on `from` and strikes them on `to`. */
  moveTracks?: ((moves: [number, number][]) => boolean) | null;
}
/** Rust owns all musical state; the host supplies clocks and external effects. */
export interface Looper {
  /** Desktop host only: the position to draw this frame, as heard (desktop/playhead.ts), and whether it is travelling.
      Edits and recording use `position`. */
  readonly playhead?: number;
  readonly moving?: boolean;
  record(): void; finish(message?: string): void; play(): void; stop(message?: string): void;
  undo(): void; redo(): void; clear(): void; capture(on: boolean, midi: number, velocity?: number): void;
  snapshot(): LoopData | null; load(data: StoredLoop | null | undefined, message?: string): boolean;
  /** Native host only: resolves after preparation, commitment and mirror update.
      The synchronous web load contract remains unchanged. */
  loadAsync?(data: StoredLoop, options?: {tempo?: number; signal?: AbortSignal}): Promise<boolean>;
  arm(track: number): void;
  /** Desktop host only: one pass records the keys to the `midi` track and the input to the `audio` track (both armed);
      arm() returns to one target. */
  targets?(midi: number, audio: number): void;
  /** The audio track armed alongside the armed MIDI track, or null (the desktop host only). */
  readonly withAudio?: number | null;
  mute(track: number, on?: boolean): void; solo(track: number, on?: boolean): void; clearTrack(track: number): void;
  /** Desktop host only: the song uses one more track (up to the engine's ENGINE_TRACKS) or one fewer (the last goes,
      with its parts and settings; at least one). Each is one undo step; the engine refuses either while recording.
      tracksInUse says how many the song uses. */
  /** One track more; one fewer: `track` (any of the song's, its later tracks moving up one place), else the last. */
  duplicateTrack?(track: number, content: boolean): void;
  addTrack?(): void; removeTrack?(track?: number): void; readonly tracksInUse?: number;
  /** Give a track its own name (the desktop; one undo step); null or '' gives back "Track N". */
  renameTrack?(track: number, name: string | null): void;
  notes(options?: false | {all?: boolean; pass?: boolean}): readonly DrawnNote[];
  pass(): readonly DrawnNote[]; regions(): Region[]; takes(track: number): TakeGroup[]; chooseTake(group: number, take: number): boolean;
  setInstrument(track: number, id: unknown): void; trackInfo(): TrackInfo[]; setLoop(on: unknown): void;
  quantize(track: number, division: unknown): void;
  /** How far the track's quantize moves a note, 0–1; a drag's changes (gesture) are one undo step. */
  setQuantizeStrength?(track: number, strength: number, gesture?: number): void; setLength(beats: number): void; locate(beat: number): void;
  editNote(id: number, change: NoteChange | null | undefined): boolean;
  editNotes(list: readonly ({id: number} & NoteChange)[] | null | undefined): number;
  deleteNote(id: number): boolean; deleteNotes(ids: readonly number[] | null | undefined): number;
  addNote(track: number, change?: NoteChange & {velocity?: number}): number | null;
  batch<R>(fn: () => R): R; setCycle(start?: number | null, end?: number | null): boolean;
  regionMove(index: number, options?: {dBeat?: number; track?: number}): boolean; regionDelete(index: number): boolean;
  regionDuplicate(index: number, options?: {to?: number; track?: number}): number | null;
  regionClearMovement?(index: number): boolean;
  regionSplit(index: number, at: number): boolean; regionLoop(index: number, times: unknown): boolean;
  /** Trim or extend a part to [start, end) song beats; a MIDI part keeps the notes it hides. */
  regionTrim(index: number, start: number, end: number): boolean;
  /** Remove one take of a take group (undoable); the take before it plays if it was playing. */
  deleteTake(group: number, take: number): boolean;
  /** An audio part's volume (dB) and fade lengths (beats), one undo step per `gesture`. */
  shapeAudio?(layer: number, change: {gain?: number; fadeIn?: number; fadeOut?: number}, gesture?: number): boolean;
  /** The song's time signature (absent: 4/4), and choosing one. */
  readonly meter?: string; setMeter?(signature: string): void;
  /** The cycle range on every track: moved (`to`), duplicated, opened as empty bars or deleted, as one step. */
  section?(op: 'move' | 'duplicate' | 'insert' | 'delete', to?: number): boolean;
  /** Recorded knob movement off the part that owns `layer`. */
  clearMovement?(layer: number): boolean | void;
  regionsCopy(indexes: readonly number[] | null | undefined): Clip | null;
  regionsPaste(clip: PastedClip | null | undefined, options?: {track?: number; beat?: number}): number[] | null;
  readonly cycle: Cycle; muted(track: number): boolean; soloed(track: number): boolean;
  quantized(track: number): number; quantizeStrength?(track: number): number; instrument(track: number): string | null;
  readonly canUndo: boolean; readonly canRedo: boolean; readonly loop: boolean; readonly position: number;
  readonly state: string; readonly tracks: number; readonly layerCount: number; readonly length: number;
  /** Play has something to play (notes, or drums with a beat): the engine's answer, never worked out from layerCount. */
  readonly playable: boolean;
  readonly armed: number; readonly countIn: boolean; readonly beat: number | null;
  readonly backend?: 'rust'; dispose?(): void;
  readonly revision?: number;
  /** Transport requests sent and not yet answered by the engine (the desktop host; the website answers at once). */
  pending?(): readonly TransportIntent[];
  /** What a timeline edit may do now, by the engine's rule (the desktop host; the website's looper edits at any time). */
  readonly editGate?: EditGate;
  commitTimeline?(action:TimelineAction,revision:number):Promise<EditReceipt>;
}
export type LooperFactory = (options: LooperOptions) => Looper;
let factory: LooperFactory | undefined, started=false;
export function installRustLooper(next: LooperFactory): void {
  if (started) throw new Error('Install the Rust looper before creating a looper.');
  factory=next;
}
function create(options: LooperOptions): Looper {
  if (!factory) throw new Error('The Rust looper is not installed. Load the Rust core before creating a looper.');
  started=true;
  return factory(options);
}
const HISTORY=Object.freeze({steps:100,notes:200000});
const NoteLooper={create,sanitize,persist,LIMITS,HISTORY,LOOP_TOO_LARGE};
export type NoteLooperApi = typeof NoteLooper;
export {create, sanitize, persist, LIMITS, HISTORY, NoteLooper};
