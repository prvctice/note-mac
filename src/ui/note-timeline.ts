/* NoteTimeline: the Tracks band's lanes, GarageBand-like. Rust owns note
   selection and drag transactions, edit plans and viewport policy; this host supplies Canvas and DOM input.
   One canvas: a ruler with the cycle bar on top, then two piano-roll lanes on a fixed timeline that runs from
   bar 1 left to right. The playhead moves across it; with Follow on, the view follows when the playhead passes 75% of
   the width (pinned there, so it never jitters) and eases back when the loop wraps; a scroll or zoom by hand pauses
   the follow until play starts again. The divider between the lanes drags their split (double-click: even).
   Each recording pass is a region: a rounded block of its track's ink at a low tint with a top strip (its handle: drag
   to move, across to the other track too), its notes inside
   in solid ink with their pair-ink letters. A take group's region shows only its active take, with a "2/3" badge in
   the strip that opens the takes (onTakes): looping passes never pile up. A note is a bar on its pitch row, the bar as
   tall as the row, so a chord reads as separate rows: one row per semitone over the lane's range while rows stay
   ≥11px, else only the rows of the pitches used. Blocks are flat: the track's ink, radius 3.5, a pixel apart on a
   row, 11/600 pair-ink letters. Flat: no gloss, glow or bevel. Styles: note-timeline.css (tokens).

   Selection, one at a time: notes (click, shift-click, a marquee from a region's body or an empty lane), a region
   (click its body or its strip), or a track (select({kind:'track'}), the band's header). Selected things wear the
   ring ink (sunny, or white when a track's block is sunny). view.run(name) applies a command to it.

   NoteTimeline.create(host, {looper, tempo, meter, deal, onTakes, onView, follow, split}) -> view
     looper: a NoteLooper: state, length, position, beat, armed, loop, cycle, notes(false) (the committed notes, with
       ids) and pass(), trackInfo(), regions(), locate, setLength, setCycle, quantized, and for editing editNotes,
       deleteNote(s), addNote, batch, clearTrack, region*, undo/redo. A missing method's feature stays off.
     deal: a NoteDeal deal (default the page's own, followed as it changes): its track pairs ink the notes, regions and badges; its loop ink
       the cycle bar. onTakes({track, group, rect}): a take badge was pressed (rect: its client box). onContext({track,
       layer, group, x, y}): a right-click (or the ContextMenu key) on a lane; a part under it is selected first, and named
       by its layer and take group (null on an empty lane); x, y the client point.
     onView({zoom, follow, split}): the view changed by hand (to sync controls and remember it). onSelect(selection()): the
       selection's kind or track changed (the band's headers show a selected track).
     follow (default true), split (Track 1's share of the lanes' height with two lanes, .2–.8, default .5): the view's
       start. The lanes are the song's tracks (src/core/tracks.ts tracksShown: the looper's tracksInUse on the desktop,
       two on the website), followed live: one lane takes the whole height, two split it at view.split (the divider), three
       or four share it evenly; view.lanes.heights has one per lane.
     view.setActive(on), view.resize(), view.refresh() (call it on the looper's publish), view.destroy()
     view.zoom, view.zoomBy(f, x), view.zoomTo(z, x), view.zoomFit()   x: CSS px in the host (default the playhead)
     view.zoomRange: {min, max}: zoomed all the way out the whole song fills about 90% of the width (16 bars across at
       least; the longest song still fits), zoomed in 4× (zoom 1: four bars across).
   Every drag along time (a part's move, trim or loop, notes moved or resized, a marquee, the cycle or the length, the
   playhead scrubbed) scrolls the view at the lanes' edges (edgeScroll: within 40px or past them, faster the deeper),
   from the song's start to two bars past its end, and the dragged thing keeps the pointer's place in the song; a wheel
   scroll under a held drag does the same. Release, Esc or a lost pointer stop it with the drag.
     view.follow, view.setFollow(on), view.split, view.setSplit(r), view.setRulerInset(px) (the ruler's right px kept clear)
     view.selection() -> {kind: 'notes'|'region'|'track'|null, track, ids, layer, start, end}; view.select(s)
     view.run(name) -> {done, message?}: 'delete', 'selectAll', 'cut', 'copy', 'paste', 'duplicate', 'split', 'nudge:Arrow…'
       (shift: 'nudge:Arrow…:big'), 'cycleToSelection', 'deselect', 'velocity:up' / 'velocity:down' (a step louder or
       softer; ':big' a bigger one), 'velocity:set:<1–127>' (the selection to one value). view.can(name): whether it applies
       now ('velocity:set' for any value).
     onVelocity(reading): the selected notes' velocities changed (a selection, an edit, a velocity drag frame by frame):
       {count, low, high} in 1–127, or null when no notes are selected. view.velocity(): the same, now.
     view.noteRect(id), view.selectionRect(): a note's block, or the selected notes' bounds, as last drawn (client px), or
       null when none is on screen.
     view.cancel() -> true when it dropped a gesture under way (Esc goes there first).
     view.hit(x, y), view.trackInks(), view.ring (the ring ink, css)
   One frame loop: it runs only while active and something moves (time, an easing, a gesture, the empty line's fade)
   and sleeps otherwise; refresh(), input and a resize wake it. No timers.
   Notes may overlap on a row (as in GarageBand): a note starting inside another is set off by a hairline of the casing.
   Audio parts (a host with audio tracks passes `audio`; the website passes none and draws exactly as before): an audio
   track's lane has no piano roll; each of its parts is a flat block of the track's ink with its take's waveform in the
   pair ink (a symmetric min/max shape: audio-waveform.ts), growing live while it records; a take whose file is missing
   is a dotted outline that says "Missing audio". Parts select, move (within lanes of their kind), split, duplicate,
   copy, paste, loop live and delete as note parts do (the editor knows them by their looper key, not their notes); a
   press anywhere on an audio part moves it (it has no notes to marquee).
   Part gestures (Rust's pressRegion: move, loop, trimStart, trimEnd; one Looper call and one undo each): the strip moves
   a part; the loop grip, the top of its visible end (loopEnd ?? end; LOOP_GRIP px wide, the strip and a little more
   tall), repeats it live (its
   repeats draw after it, the ×n label while dragging); either edge below the strip trims it. Every move, trim, loop,
   paste and split lands on the one zoom grid (Edit.gridStep), or a neighbour's edge near it. Pressing ⌥ on a part's
   strip or empty body before dragging copies the part. Pressing ⌥ after starting a move inverts snap.
   Snap (options.snap, view.snap/setSnap, default on; the band's Snap cap remembers it): off, every pointer drag of a
   note or a part (move, resize, trim, loop) lands where it is let go, at the pointer's own resolution, and ⌥ then
   lands it on the grid except during a part copy (NoteTimeline.freeDrag). A quantized track still places its
   notes' starts on its own grid (its Quantize). Keys, paste, split and a double-click's new note stay on the grid.
   Audition (options.audition: the instrument's preview of one note on its own track): pressing a note plays it while
   held (at least MIN_MS, note-audition.ts), a drag that moves it to a new pitch plays the new one (the note under the
   pointer: the anchor), a move in time alone does not. Never while a pass runs; every way a gesture ends stops it.
   One track close up (view.openRoll; note-roll.ts has its geometry, velocity lane and keyboard): this same canvas with
   one "lane", that track's, a row for every pitch, scrolled up and down, the velocity stems under it. Its notes, their
   drawing, selection, drags, commands, snap, auto-scroll, menus and undo are the lanes' own; its parts take no gesture.
   NoteTimeline.Edit: the command layer (planning is pure; the looper makes each change in one call or batch, one undo
   step), shared by pointers, keys and menus. NoteTimeline.RULER, GAP: the ruler's height and the air between the lanes;
   the lanes split the rest by view.split. Align the headers to them. */
import {frameEase} from './frame-motion.js';
import type {ResolvedDeal} from './note-deal.js';
import {NoteDeal} from './note-deal.js';
import {Edit, lanes as laneCount, setLanes, lane, clamp, fn} from './timeline-edit.js';
import {ENGINE_TRACKS, tracksShown, trackLabel} from '../core/tracks.js';
import {createTimelineViewport} from './rust-timeline-view.js';
import {createTimelineNotes,type NoteCommandName,type NoteCommandInput,type NoteAction,type RangeInput,type RegionGesture} from './rust-timeline-notes.js';
import type {EditReceipt} from '../platform/protocol.generated.js';
import type {EditGate} from '../record/transport-phase.js';
import type {PastedClip} from '../record/note-looper.js';
import {inPass,phaseOf,PASS_REFUSAL as PASS} from '../record/transport-phase.js';
import {ROLL,rollLayout,rowHeight,pitchClamp,pitchTop,pitchCenter,pitchReveal,pitchZoom,stemTop,velocityAt,pickStem,crossedStems,groupVelocity,chordBars,chordVelocity,drawStems,quietSpans,type RollFrame,type RollLayout,type Stem,type Bar} from './note-roll.js';
import {createNoteAudition,type AuditionSink,type AuditionNote} from './note-audition.js';
import {waveformColumns, takeEnd, takeClock, followTempo, fadeLengths, envelopeOf, envelopeAt, fadeCurve, type Envelope, type WaveformPeaks, type PartShape, type PartTempo, type TakeTempo} from './audio-waveform.js';
import {canvasScale,canvasSide} from './canvas-size.js';
import {createFrameCap} from '../core/frame-loop.js';
import {LIMITS} from '../record/loop-format.js';
import {desktopCapabilities} from '../desktop/capabilities.js';

// ===== The looper this view reads and edits (a NoteLooper, src/record/note-looper.js): only the members used here.
// Optional ones are checked before use: a missing method's feature stays off.
/** A note as the looper hands it out: committed (with an id) or in the pass being recorded (draft, open: no id). */
export interface TimelineNote {
  id?: number; beat: number; midi: number; duration: number; velocity: number; track: number; layer?: number;
  open?: boolean; draft?: boolean; raw?: number; active?: boolean;
  /** A live loop's repeat of its part's note (1, 2…): drawn as the note sounds there, never edited (no id). */
  repeat?: number;
}
/** A committed note: it has an id. */
export type TimelineCommittedNote = TimelineNote & {id: number};
/** A region (a looper layer): whole bars around its notes; live while its pass records. */
export interface TimelineRegion {
  track: number; layer: number; start: number; end: number; group?: number | null; take?: number | null;
  takeCount?: number; active?: boolean; live?: boolean; moveLimits?: readonly [number,number]; reach?: number; bar?: number; repeatLimit?: number;
  /** An audio part: the take it plays, the song beat of its first sample, the tempo it is counted at, its volume and
      its fades (AudioClip). */
  audio?: {id: string} & PartShape;
  /** The part's name while the song is open (the engine's key): a selection follows it. */
  key?: number;
  /** A live loop: the part repeats from `end` to here. */
  loopEnd?: number;
}
export interface TimelineTrackInfo {notes: number; layers?: number; muted?: boolean; soloed?: boolean; name?: string | null}
export interface TimelineLooper {
  readonly revision?:number;
  commitTimeline?(action:NoteAction,revision:number):Promise<EditReceipt>;
  /** What an edit may do now, by the engine's rule (src/record/transport-phase.ts editGate): absent, every edit. */
  readonly editGate?:EditGate;
  readonly state: string; readonly length: number; readonly position: number; readonly beat: number | null;
  /** See Looper (record/note-looper.ts). */
  readonly playhead?: number; readonly moving?: boolean;
  readonly armed: number; readonly loop: boolean; readonly cycle?: {start: number; end: number} | null;
  notes(opt: false | {all:true;pass:false}): readonly TimelineNote[];
  pass?(): readonly TimelineNote[];
  trackInfo(): TimelineTrackInfo[];
  regions(): readonly TimelineRegion[];
  clearTrack(track: number): void;
  quantized?(track: number): number;
  quantizeStrength?(track: number): number;
  locate?(beat: number): void;
  setLength?(beats: number): void;
  setCycle?(start: number, end: number): boolean;
  chooseTake?(group:number,take:number):boolean;
  editNotes?(changes: readonly {id: number; beat?: number; midi?: number; duration?: number; velocity?: number}[]): number;
  deleteNote?(id: number): boolean;
  deleteNotes?(ids: readonly number[]): number;
  addNote?(track: number, note: {beat: number; midi: number; duration: number; velocity: number}): number | null;
  batch?<R>(fn: () => R): R;
  regionMove?(layer: number, change: {dBeat?: number; track?: number}): boolean;
  regionDelete?(layer: number): boolean;
  regionDuplicate?(layer: number, options?: {to?: number; track?: number}): number | null;
  regionSplit?(layer: number, beat: number): boolean;
  section?(op: 'move' | 'duplicate' | 'insert' | 'delete', to?: number): boolean;
  regionLoop?(layer: number, times: number): boolean;
  /** Trim or extend a part to [start, end) song beats (a MIDI part keeps the notes it hides). */
  regionTrim?(layer: number, start: number, end: number): boolean;
  /** An opaque clipboard of regions, for regionsPaste. */
  regionsCopy?(layers: readonly number[]): unknown;
  regionsPaste?(clip: unknown, at: {track: number; beat: number}): number[] | null;
}

// ===== The view
/** A clip of notes: offsets from the first start (from), and the span to the last end. */
export interface TimelineClipNote {beat: number; midi: number; duration: number; velocity: number}
export interface TimelineClip {notes: TimelineClipNote[]; span: number; from?: number}
export type TimelineCycleZone = 'start' | 'end' | 'body' | 'new' | 'length';
export type TimelineSelection =
  | {kind: 'notes'; track: number | null; ids: number[]; layer: null}
  | {kind: 'region'; track: number; ids: number[]; layer: number; start: number; end: number}
  | {kind: 'track'; track: number; ids: number[]; layer: null}
  | {kind: null; track: null; ids: number[]; layer: null};
/** What select() takes: a selection() result, or {kind:'notes', ids}, {kind:'region', layer}, {kind:'track', track}. */
export interface TimelineSelect {kind?: TimelineSelection['kind']; ids?: Iterable<number>; layer?: number | null; track?: number | null}
export interface TimelineRunResult {done: boolean; message?: string}
/** What hit() finds under a point (see view.hit). */
/** A block of the foot lane (setFoot): song beats [start, end), its label, its flat ink and the label's (pair) ink, and
    the words a hover shows. */
export interface TimelineFootBlock {readonly start: number; readonly end: number; readonly label: string; readonly ink: string; readonly pair: string; readonly title: string}
/** A slim lane of flat blocks under the lanes, on the lanes' time axis (the Tracks band's Drums lane: drum-lane.ts).
    blocks(): read each frame (return the same array while nothing changed); null hides the lane and gives its room
    back to the lanes. pick(block): a block was clicked. pop: the block the playhead is in while it runs takes this ink
    (its label popPair, else the block's pair ink), easing over --note-dur-fade. */
export interface TimelineFoot {blocks(): readonly TimelineFootBlock[] | null; pick(block: TimelineFootBlock): void; readonly pop: string; readonly popPair?: string}
export interface TimelineHit {
  /** The foot lane (setFoot): the block under the point, or null on its bed. */
  foot?: TimelineFootBlock | null;
  ruler?: true; beat?: number; cycle?: TimelineCycleZone | null; divider?: true; track?: number; note?: TimelineNote;
  /** A part: its layer, what the point is on (strip, loop grip, a trim edge), its block (x0–x1, y0–y1) and visible end (x2). */
  region?: number; strip?: boolean; loop?: boolean; edge?: 'start' | 'end' | null; x0?: number; x1?: number; x2?: number; y0?: number; y1?: number;
  /** The ✕ of a file on its way in: the import it stops. */
  cancel?: number;
}
export interface TimelineTakesEvent {track: number; group: number | null; rect: {left: number; top: number; right: number; bottom: number}}
/** notes: the right-click was on a note, which is now in the selection (the Menu offers its velocity). */
export interface TimelineContextEvent {ruler?: boolean; track: number; layer: number | null; group: number | null; x: number; y: number; notes?: boolean}
export interface TimelineViewChange {zoom: number; follow: boolean; split: number}
/** A host's audio tracks, as the lanes read them (src/ui/audio-track-ui.ts AudioTracks). */
export interface TimelineAudio {
  kind(track: number): 'midi' | 'audio';
  take(id: string): {state: 'recording' | 'loading' | 'ready' | 'missing'; seconds: number} & TakeTempo | null;
  peaks(id: string): WaveformPeaks | null;
  /** Files on their way in, drawn on their lanes with a way to stop them, and (matching) parts whose audio is being
      made for the song's tempo; name: the file's, empty for a part that was recorded. */
  state?(): {imports: readonly {id: number; track: number; at: number; name: string; progress: number; matching: boolean}[]} | null;
  cancelImport?(id: number): void;
}
/** Audio files held over the lanes: the pointer (client px), ⌥, and what is held (the first file's name, how many). */
export interface TimelineHeld {x: number; y: number; alt: boolean; name: string; count: number}
export interface TimelineOptions {
  looper: TimelineLooper;
  midiOnly?: () => boolean;
  tempo?: () => number;
  meter?: () => number;
  /** The beats of one felt beat (a dotted quarter in 6/8); absent: 1. */
  felt?: () => number;
  deal?: Pick<ResolvedDeal, 'ink' | 'tracks'> | null;
  onTakes?: ((event: TimelineTakesEvent) => void) | null;
  onContext?: ((event: TimelineContextEvent) => void) | null;
  onView?: ((view: TimelineViewChange) => void) | null;
  onSelect?: ((selection: TimelineSelection) => void) | null;
  /** The cycle bar was clicked: turn the loop on or off. */
  onLoop?: (() => void) | null;
  onError?: (text:string)=>void;
  /** `refused`: why an edit did nothing. */
  onMessage?: (text:string,refused?:boolean)=>void;
  /** Audio tracks (desktop): their parts draw as waveforms and trim at their edges. */
  audio?: TimelineAudio | null;
  follow?: boolean;
  split?: number;
  /** Snap to grid (default true): off, pointer drags land freely; ⌥ inverts it for a drag. onSnap(on): it changed. */
  snap?: boolean;
  onSnap?: ((on: boolean) => void) | null;
  /** A chosen snap grid in beats (a triplet grid: SNAP_GRIDS); 0, the default: the zoom's grid. */
  snapStep?: number;
  onSnapStep?: ((step: number) => void) | null;
  /** Plays a pressed or dragged note on its own track (the instrument's audition); none: silent editing. */
  audition?: AuditionSink | null;
  /** The lanes' scroll changed (they began or stopped scrolling, or moved): the headers follow it. */
  onLanes?: ((lanes: TimelineLanes) => void) | null;
  /** The selected notes' velocities changed (see TimelineVelocity); null: no notes selected. */
  onVelocity?: ((reading: TimelineVelocity | null) => void) | null;
  /** One track close up: what the column beside it shows, after a draw that changed it; null: it closed. */
  onRoll?: ((frame: RollFrame | null) => void) | null;
}
/** The selected notes' velocities in the editor's 1–127: how many, the softest and the hardest (equal: one value). */
export interface TimelineVelocity {count: number; low: number; high: number}
/** A box on screen (client px). */
export interface TimelineRect {left: number; top: number; right: number; bottom: number}
/** The lanes' scroll: offset (px scrolled), max (0: they fit, no scroll), each lane's laid-out height. */
/** The lanes as drawn: their scroll, how far they can scroll, each lane's height; moving while they ease after an add or a remove. */
export interface TimelineLanes {offset: number; max: number; heights: number[]; moving?: boolean}
type SongView = {zoom: number; beat: number};
export interface TimelineView {
  /** Switch the local editing view without moving the playhead. Remember only navigation by hand. */
  setSongView(view: SongView | undefined, remember: (zoom: number, beat: number) => void): void;
  setActive(on: boolean): void;
  resize(): boolean;
  scrollBy(px: number): void;
  setVolumeRows(height: number, offset: number): void;
  zoomBy(f: number, x?: number | null): void;
  zoomTo(z: number, x?: number | null): void;
  zoomFit(): void;
  setFollow(on: boolean): void;
  setSplit(r: number): void;
  setSnap(on: boolean): void;
  setSnapStep(step: number): void; readonly snapStep: number;
  select(s?: TimelineSelect | null): void;
  /** The beat under canvas x (px from the canvas's left), as the pointer gestures read it. */
  beatAt(x: number): number;
  selection(): TimelineSelection;
  /** A track menu edits a selection on its own lane, and pastes onto that lane. */
  run(name: string, menuTrack?: number): TimelineRunResult;
  can(name: string, menuTrack?: number): boolean;
  /** Why an edit does nothing now, in words to say: a pass is running, or what was copied belongs on another kind of
      track. Null when it applies, or when there is nothing it would act on. */
  refusal(name: string, menuTrack?: number): string | null;
  cancel(): boolean;
  setRulerInset(px: number): void;
  /** The slim lane under the lanes (null: none): see TimelineFoot. */
  setFoot(foot: TimelineFoot | null): void;
  /** Its height and the air above it (px) while it shows, else 0. */
  readonly footSpace: number;
  /** The lanes' scroll (see TimelineLanes); scrollLanes(dy) moves it (true when it moved). */
  readonly lanes: TimelineLanes;
  scrollLanes(dy: number): boolean;
  /** Reveal a header and its lane without arming or selecting the track. */
  revealLane(track: number): void;
  readonly zoom: number; readonly follow: boolean; readonly split: number; readonly snap: boolean; readonly ring: string;
  /** How far out the zoom goes now (the song in about 90% of the width; ZOOM.min for a short one) and how far in. */
  readonly zoomRange: {min: number; max: number};
  /** The note the editor is auditioning (held, or sounding out a click), else null. */
  readonly auditioning: AuditionNote | null;
  trackInks(): {bg: string; fg: string}[];
  hit(x: number, y: number): TimelineHit | null;
  /** Show where audio files held over the lanes would land (null: nothing held), as a dragged part shows it, and answer
      that place: the lane under the pointer (null: the engine takes the first empty track) and the beat. Null when the
      pointer is not over the lanes. */
  dropFiles(held: TimelineHeld | null): {lane: number | null; at: number} | null;
  /** A lane's pitch rows as last drawn (top to bottom: high to low), each row's height, and whether letters carry
      the octave; null for a lane with no rows (an audio lane, or nothing to show). */
  rows(track: number): {pitches: number[]; height: number; edit: boolean; octaves: boolean; y(midi: number): number} | null;
  /** The selected notes' velocities now (null: no notes selected). */
  velocity(): TimelineVelocity | null;
  /** The selected audio part's volume (dB) and fade lengths (beats), where they can be changed; else null. */
  /** Duplicate, delete or open empty bars at the cycle range, on every track. A refusal in words, else null. */
  section(op: 'duplicate' | 'insert' | 'delete'): string | null;
  audioPart(): {layer: number; gain: number; fadeIn: number; fadeOut: number; length: number; rect: TimelineRect | null} | null;
  /** A note's block as last drawn (its first appearance, not a loop's repeat), or null off screen. */
  noteRect(id: number): TimelineRect | null;
  /** The selected notes' blocks' bounds as last drawn, or null when none is on screen. */
  selectionRect(): TimelineRect | null;
  /** Show one MIDI track's notes close up, centred on a part (layer; else the selected one). False for an audio
      track or one the song does not show. */
  openRoll(track: number, layer?: number | null): boolean;
  /** Back to the lanes, with the zoom, scroll and selection they had. False when they already show. */
  closeRoll(): boolean;
  /** The track shown close up, else null. */
  readonly rollTrack: number | null;
  /** The close-up's rows: scrolled by dy px; their height times factor, the pitch at y (canvas px) kept in place. */
  rollScroll(dy: number): void;
  rollRows(factor: number, y: number): void;
  /** A key of the close-up's keyboard is held (audition on its track, under the pointer as it slides); null: let go. */
  rollKey(midi: number | null): void;
  /** The close-up's velocity stems as last drawn (client px: each stem's head). */
  rollStems(): {id: number; x: number; y: number; velocity: number; selected: boolean}[];
  refresh(): void;
  destroy(): void;
}
export type TimelineNoteRef = Pick<TimelineCommittedNote, 'id' | 'beat' | 'midi'>;
export interface TimelineEdit {
  grid(looper: TimelineLooper, t: number): number;
  clampMove(notes: readonly {beat: number; midi: number}[], dBeat: number, dPitch: number, length: number): {dBeat: number; dPitch: number};
  dragMove(anchor: {beat: number}, beats: number, rows: number, grid: number, free: boolean): {dBeat: number; dPitch: number};
  dragResize(note: {beat: number; duration: number}, beats: number, grid: number, free: boolean): number;
  dragRegion(start: number, beats: number, step: number, free: boolean): number;
  loopTimes(span: number, beats: number): number;
  cycleBars(a: number, b: number, bar: number): {start: number; end: number};
  move(looper: TimelineLooper, notes: readonly TimelineNoteRef[], dBeat: number, dPitch: number): number;
  resize(looper: TimelineLooper, note: {id: number; duration: number}, duration: number): number;
  remove(looper: TimelineLooper, ids: readonly number[]): number;
  add(looper: TimelineLooper, t: number, beat: number, midi: number | null, grid: number): number | null;
  place(looper: TimelineLooper, t: number, clip: readonly TimelineClipNote[], at: number): number[];
  clip(notes: readonly TimelineClipNote[]): TimelineClip;
  nudge(looper: TimelineLooper, notes: readonly (TimelineNoteRef & {track: number})[], key: string, big: boolean): number;
  clearTrack(looper: TimelineLooper, t: number): boolean;
  regionMove(looper: TimelineLooper, layer: number, dBeat: number, track?: number | null): boolean;
  regionDelete(looper: TimelineLooper, layer: number): boolean;
  regionDuplicate(looper: TimelineLooper, layer: number): number | null;
  regionSplit(looper: TimelineLooper, layer: number, beat: number): boolean;
  regionLoop(looper: TimelineLooper, layer: number, times: number): boolean;
  /** The one editing grid at a zoom (beats): a sixteenth, an eighth, a beat or a bar, the finest whose lines stand
      12 px apart. Notes, parts, trims, loops, paste and split land on it; draw the grid lines from it. */
  gridStep(pixelsPerBeat: number, bar: number, beat?: number): number;
  /** beat on the grid (free: as it is; the ⌥ drag). */
  snapBeat(beat: number, grid: number, free: boolean): number;
}
/** NoteTimeline: the lanes' factory and their edit commands. */
export interface NoteTimelineApi {
  create(host: HTMLElement, options: TimelineOptions): TimelineView;
  /** Whether a pointer drag lands freely: snap off without ⌥, or snap on with ⌥ (⌥ inverts snap). */
  freeDrag(snap: boolean, alt: boolean): boolean;
  Edit: TimelineEdit; SNAP_GRIDS: readonly (readonly [number, string, string])[]; RULER: number; GAP: number; ZOOM: {min: number; max: number}; SPLIT: {min: number; max: number};
}

// ===== Internal shapes
type Rgb = number[];
type Point = {x: number; y: number};
interface Tone {font: string; text: Rgb; muted: Rgb; faint: Rgb; casing: Rgb; mark: Rgb; hot: Rgb; rec: Rgb; loop: Rgb; loopOff: Rgb; lane: Rgb; laneArmed: Rgb; sharp: string; grid(strength: number): string; ruler: string; line: string}
type LaneBox = {h: number[]; top: number[]};
type Rows = {rp: number; rows: number[]; yOf: (m: number) => number};
type RowSpan = {lo: number; hi: number; edit: boolean; used?: undefined};
interface LaneNote {
  x: number; y: number; w: number; h: number; midi: number; note: TimelineNote | null; pop: boolean | undefined; sel: boolean; past: boolean;
  dim: boolean | null; tx?: number; inside?: boolean; font?: string; base?: number; label?: string;
  /** Its velocity, 0–1 (a velocity drag's preview while one runs). */
  vel: number;
}
/** A part as drawn: its block (x0–x1), its visible end (x2: the last repeat's, at `extent` beats), its lane box. */
type Box = {x0: number; x1: number; x2: number; y0: number; y1: number; track: number; layer: number; start: number; end: number; extent: number; audio: boolean;
  /** An audio part's fade lengths in beats, in and out. */
  fades?: [number, number]};
type Badge = {x: number; y: number; w: number; h: number; track: number; group: number | null; live: boolean};
/** Safari's trackpad pinch (not in the DOM lib). */
interface GestureLike extends Event {scale: number}
type Listener = [EventTarget, string, (e: never) => void, AddEventListenerOptions?];
// The gesture under way, by kind. Exclusive: every kind lists the others' fields as absent, so a field reads on any.
type DragKind =
  | {kind: 'locate'; pointer: number; preview: number | null}
  | {kind: 'length'; pointer: number}
  // tap: where a press on the bar's body began, until it travels (a click turns the loop on or off).
  | {kind: 'cycle'; pointer: number; tap?: Point}
  | {kind: 'split'; pointer: number; from: number; moved: boolean}
  // An audio part's fade handle: its side, the fade's length under the pointer, the offset of the press from the handle.
  | {kind: 'fade'; pointer: number; side: 0 | 1; layer: number; beats: number; was: number; off: number; revision: number | undefined; moved: boolean}
  | {kind: 'pan'; pointer: number; x: number; x0: number; tap: boolean; y?: number}
  // The close-up's velocity lane: the pressed bar's loudest note (anchor); the selected notes' values, which move
  // together (from), one chord or note keeping its balance (chord); else the drag sets the bars it passes (sweep), from
  // the beat it was last at. A drag along the time from a single bar sweeps too.
  | {kind: 'velocity'; pointer: number; press: Point; anchor: number | null; from: Map<number, number>; chord: boolean; sweep: boolean; beat: number; revision: number | undefined; moved: boolean}
  | {kind: 'pinch'; dist: number; zoom: number; mid: number}
  | {kind: 'marquee'; pointer: number; region: number | null}
  // ⌥ at pointer-down on a movable part copies it. Pressing ⌥ later still inverts snap during ordinary moves.
  | {kind: 'region'; pointer: number; free: boolean; copy: boolean}
  // ⌥ at the press on a note's body: undecided (`alt`) until the travel shows a direction, clearly vertical a velocity
  // drag, else a move with snap inverted (as ⌥ held during a move or a resize always gives: freeDrag).
  | {kind: 'move' | 'resize'; pointer: number; alt?: {id: number; x: number; y: number; row: number}};
type AllKeys<U> = U extends unknown ? keyof U : never;
type Exclusive<U, K extends PropertyKey = AllKeys<U>> = U extends unknown ? U & {[P in Exclude<K, keyof U>]?: undefined} : never;
type Drag = Exclusive<DragKind>;
/** What begin() takes: a pointer gesture without its pointer. */
type DragStart = Drag extends infer D ? D extends {pointer: number} ? Omit<D, 'pointer'> : never : never;

/** The grids the player may choose over the zoom's own (0): each grid in beats, its short name and its name. */
const SNAP_GRIDS: readonly (readonly [number, string, string])[] = [[0, 'Auto', 'Follow the zoom'],
  [2 / 3, '1/4T', '1/4 triplet'], [1 / 3, '1/8T', '1/8 triplet'], [1 / 6, '1/16T', '1/16 triplet']];
export const NoteTimeline: NoteTimelineApi = (function(root: typeof globalThis){
  // The poster inks and this load's deal (note-deal.js): each track is a curated pair, a block ink and
  // its letter ink; the cycle bar wears the deal's loop ink, as the Display's ↻ does.
  const POSTER=NoteDeal.INK;
  const NAMES=['C','C♯','D','D♯','E','F','F♯','G','G♯','A','A♯','B'],SHARP=[0,1,0,1,0,0,1,0,1,0,1,0];
  const EMPTY=['Record with ● to fill the tracks'],EMPTY_2=['Record with ●','to fill the tracks'];
  const DAW_EMPTY=['Record in your DAW'],DAW_EMPTY_2=['Record in','your DAW'];
  const BAR=4,RULER=36,GAP=8,RADIUS=10,LANE_PAD=4,ROW_MAX=15,ROW_READ=11,TINT=.14,EDGE_INK=.4,STRIP=14,STRIP_INK=.3;
  // ZOOM_MIN: the least zoom-out every song gets (16 bars across); a longer song zooms out until it fills 90% of the
  // width (the viewport's zoomMin, Rust's timeline_view::zoom_min), never past 1/1024 (over an hour at any common tempo).
  const ZOOM_MIN=.25,ZOOM_MAX=4,SPLIT_MIN=.2,SPLIT_MAX=.8;
  // Edge auto-scroll (edgeScroll): within AUTO_EDGE px of the lanes' left or right edge, or past it, a drag scrolls the
  // view that way, faster the deeper the pointer goes (AUTO_SLOW px/s at the zone's start, AUTO_FAST at the edge, up to
  // AUTO_DEEP times deeper past it); it runs to the song's start, and to the document limit for edits.
  const AUTO_EDGE=40,AUTO_SLOW=40,AUTO_FAST=640,AUTO_DEEP=2.5;
  // A part carried to the lanes' top or bottom edge scrolls them too: a narrower zone (a lane is short), and whole lanes
  // a few a second.
  const LANE_EDGE=24,LANE_RATE=2.5;
  // The ruler's bar numbers stand at least this far apart (px); thinned to every 2, 4, 8… bars when zoomed out.
  const LABEL_AIR=14;
  // The foot lane (setFoot): its height (a third of a lane), the corner of its blocks. The highlight
  // follows the playhead directly.
  const FOOT=30,FOOT_RADIUS=4;
  // A note's letter goes beside a note too short to hold it only while a beat is this wide (px).
  const LETTER_BESIDE=16;
  // A lane being edited shows every semitone over its pitches and EDIT_AIR more each side; a take badge answers a
  // BADGE_HIT-wide target along its strip however small it is drawn.
  const EDIT_AIR=3,BADGE_HIT=44;
  // Command keys that may wait for one edit's commit (more are left to the page, as an unhandled key).
  const WAITING=8;
  // A live loop's repeats of a note part: its tints at this share of their strength.
  const REPEAT_INK=.55;
  const UNDO_KEY=/Mac|iP/.test(globalThis.navigator?.platform||'')?'⌘Z':'Ctrl+Z';
  // ⌥-drag from a note's body decides between velocity and a fine move after this much travel.
  const VELOCITY_TRAVEL=5;
  // A lane per track the song uses (the band's count: laneCount(), lane(): timeline-edit.ts; the looper's tracksInUse,
  // src/core/tracks.ts tracksShown); perLane: one slot per track a song can use (ENGINE_TRACKS), so a lane added or
  // removed keeps every other lane's slot. laneBox() divides the height among the lanes in use, laneAt() finds one.
  const isLane=(t:unknown):t is number=>Number.isInteger(t)&&(t as number)>=0&&(t as number)<laneCount();
  const perLane=<V,>(fn:()=>V):V[]=>Array.from({length:Math.max(ENGINE_TRACKS,laneCount())},fn);
  const CYCLE_Y=5,CYCLE_H=8,CYCLE_ZONE=20,GRAB=8,EDGE=7,LOOP_GRIP=16,LOOP_BELOW=7,MOVED=3,EMPTY_ROWS=[62,63,64,65,66,67,68,69];
  // The loop grip's pointer: the loop glyph (cream on the casing), its hot spot at its middle; ew-resize where SVG
  // cursors are not drawn.
  const LOOP_CURSOR=`url("data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><g fill="none" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 6.5a6 6 0 1 0 1 6" stroke="#0d0d0c" stroke-width="4"/><path d="M15.5 3v4h-4" stroke="#0d0d0c" stroke-width="4"/><path d="M14.5 6.5a6 6 0 1 0 1 6" stroke="#f2e9d8" stroke-width="1.75"/><path d="M15.5 3v4h-4" stroke="#f2e9d8" stroke-width="1.75"/></g></svg>')}") 10 10, ew-resize`;
  const mod=(a:number,n:number)=>(a%n+n)%n;
  const OCTAVE=(m:number)=>NAMES[mod(m,12)]+(Math.floor(m/12)-1);
  let probe:CanvasRenderingContext2D|null=null;const rgbs=new Map<string,Rgb>();
  function rgb(css:string):Rgb{
    let v=rgbs.get(css);if(v)return v;
    let s=String(css||'').trim();
    if(!/^#([0-9a-f]{3}){1,2}$/i.test(s)){probe=probe||document.createElement('canvas').getContext('2d')!;probe.fillStyle='#000';probe.fillStyle=s||'#000';s=probe.fillStyle as string;}
    if(s[0]==='#'){if(s.length===4)s='#'+s[1]+s[1]+s[2]+s[2]+s[3]+s[3];const n=parseInt(s.slice(1),16);v=[n>>16&255,n>>8&255,n&255];}
    else{const m=s.match(/[\d.]+/g)||[0,0,0];v=[+m[0],+m[1],+m[2]];}
    rgbs.set(css,v);return v;
  }
  // ⌥ inverts snap for the drag it is held in.
  const freeDrag=(snap:boolean,alt:boolean)=>!!snap===!!alt;
  const css=(c:Rgb,a=1)=>a===1?`rgb(${c[0]|0},${c[1]|0},${c[2]|0})`:`rgba(${c[0]|0},${c[1]|0},${c[2]|0},${a})`;
  const over=(c:Rgb,a:number,b:Rgb):Rgb=>[c[0]*a+b[0]*(1-a),c[1]*a+b[1]*(1-a),c[2]*a+b[2]*(1-a)];

  function create(host:HTMLElement,{looper,midiOnly=()=>false,tempo=()=>120,deal:given=null,meter=()=>BAR,felt=()=>1,onTakes=null,onContext=null,onView=null,onSelect=null,onLoop=null,onError,onMessage,audio=null,follow:followAt=true,split:splitAt=.5,snap:snapAt=true,onSnap=null,snapStep:snapStepAt=0,onSnapStep=null,audition:auditionSink=null,onLanes=null,onVelocity=null,onRoll=null}:TimelineOptions={} as TimelineOptions):TimelineView{
    const canvas=document.createElement('canvas'),ctx=canvas.getContext('2d')!;
    canvas.className='note-timeline-canvas';canvas.setAttribute('aria-hidden','true');
    host.classList.add('note-timeline');host.appendChild(canvas);
    // The band takes the keys from a press on it (onDown): out of the tab order, a target for focus only.
    if(!host.hasAttribute('tabindex'))host.tabIndex=-1;
    const motion=matchMedia('(prefers-reduced-motion: reduce)');
    let reduced=motion.matches;
    let removeMotion=()=>{};
    // dpr: the pixel ratio drawn at (the device's, lowered only past the backing-store cap: canvas-size.ts); ratio: the
    // device's, as last seen.
    // The lanes' scroll (the frame's budget, instrument-tokens.css): while the lanes area is shorter than every lane at
    // --lane-min, the model lays the lanes out at that height and the band shows a window on them, the ruler and the foot
    // pinned. lanesY: how far they are scrolled; lanesMax: how far they can be; 0 and 0 when they fit.
    // Whole lanes (Whole lanes): while they scroll, the lanes share the view so that a
    // whole number of them fills it exactly (each at least --lane-min) and the scroll moves a lane at a time (lanesStep:
    // a lane and its gap); the lanes are even meanwhile (the user's split given back after).
    // The split is the player's only with exactly two lanes (userSplit: Track 1's share, dragged on the divider and
    // remembered); one lane takes the whole height, and three or four share it evenly.
    let lanesStep=0,wheelAt=0,wheelLast=0,wheelSum=0;
    let volumeHeight=0,volumeOffset=0;
    let lanesY=0,lanesMax=0,laneMin=64;
    let W=0,H=0,dpr=0,ratio=0,active=false,raf=0,dead=false,tone:Tone=null!,geo:{lb:LaneBox,L:number,viewBeats:number}|null=null,lastFrame=0,msg:number|null=null;
    // Audio lanes (none without `audio`): a lane's kind.
    const audioLane=(t:number)=>!!audio&&audio.kind(t)==='audio';
    // The view: zoom (1 = VIEW_BARS bars across), scroll (the beat at the left edge), the follow (and its pause by
    // hand), the lanes' split.
    let drag:Drag|null=null,snap=snapAt!==false;
    const snapStepOf=(v:number)=>SNAP_GRIDS.find(([g])=>Math.abs(g-v)<1e-6)?.[0]??0;
    let snapStep=snapStepOf(snapStepAt);
    // The edge auto-scroll of the drag under way (edgeScroll; null for a drag that does not run along time): the pointer
    // as onMove last saw it (CSS px in the canvas) and ⌥, the scroll at the press (a drag's motion is measured from its
    // press, so as the view moves the pointer is moved by as much: vx), how far right it may take the view (beats: the
    // document limit for edits), and its last frame's time.
    const rollSounding=new Set<number>();
    let auto:{x:number;y:number;from:number;alt:boolean;scroll:number;pitch:number;limit:number;t:number}|null=null;
    // One track close up (see the header), else null: its rows' scroll (px), the view's height it was laid out for, what
    // it opened on (until the first draw centres it), and what closing gives back.
    type Roll={track:number;scroll:number;viewH:number;layout:RollLayout;center:{layer:number|null}|null;reveal:boolean;key:number|null;
      saved:{zoom:number;scroll:number;paused:boolean;selection:TimelineSelection}};
    let roll:Roll|null=null,rowH:number=ROLL.ROW,rowsByHand=false,toldRoll='';
    // Its velocity stems as drawn (reused), and a velocity drag's values, kept until the edit lands.
    const stems:Stem[]=[];let bars:Bar[]=[],stemCount=0,velPaint:Map<number,number>|null=null;
    // How far right (beats) an auto-scroll has taken the view: the viewport keeps that room (advance's region end) until
    // the zoom changes, so a drop past the song's end does not snap the view back.
    let reach=-Infinity;
    // The foot lane: its owner, its blocks as last drawn (with their x), the room it takes (FOOT and GAP above it, while
    // it has blocks), and the hit boxes from this frame.
    let foot:TimelineFoot|null=null,footSpace=0;const footDrawn:{b:TimelineFootBlock,x0:number,x1:number}[]=[];
    // Whether a drag with ⌥ held (or not) lands off the grid now.
    const free=(alt:boolean)=>freeDrag(snap,alt);
    let viewport:ReturnType<typeof createTimelineViewport>|undefined;
    let noteOwner:ReturnType<typeof createTimelineNotes>|undefined;
    let ro:ResizeObserver|null=null,listeners:Listener[]=[],unfollow=()=>{};
    try {
    const onMotion=(e:MediaQueryListEvent)=>{reduced=e.matches;kick();};
    removeMotion=()=>motion.removeEventListener('change',onMotion);
    motion.addEventListener('change',onMotion);
    // The lanes in use: the song's tracks (the looper's tracksInUse where songs choose it, else two). The viewport holds
    // its lane count from its making (rust/src/timeline_view.rs), so a new count makes it anew with the view carried over
    // (relane).
    const lanesOf=()=>tracksShown(looper as Parameters<typeof tracksShown>[0]);
    let count=lanesOf();setLanes(count);
    let userSplit=clamp(Number.isFinite(+splitAt)?+splitAt:.5,SPLIT_MIN,SPLIT_MAX);
    const splitFor=(n:number)=>n===2&&!lanesStep?userSplit:n>1?1/n:.5;
    let restore:SongView|undefined,manualView=false,rememberView:((zoom:number,beat:number)=>void)|null=null;
    let model=viewport=createTimelineViewport(count,followAt!==false,splitFor(count));
    const notes=noteOwner=createTimelineNotes();
    // The note being auditioned (note-audition.ts): only while the engine takes edits and no pass runs, so a preview
    // never reaches a take. auditionArmed: the armed track at its press (a track change stops it).
    let auditionArmed=-1;
    const audition=createNoteAudition(auditionSink??{on(){},off(){}},{allowed:()=>!dead&&active&&!!auditionSink&&open()&&
      !inPass(phaseOf(looper as {phase?:string;state?:string;waiting?:boolean;countIn?:boolean}))});
    // While a note drag holds its audition, a new pitch under the pointer (the anchor's, as it would land) plays; a move
    // in time alone keeps the note it has. A velocity drag never changes pitch.
    function followAudition(){
      if(!audition.held||!drag||drag.kind!=='move'||notes.state.velocity)return;
      const id=notes.state.anchor;if(id==null)return;
      const p=notes.preview(id);if(p)audition.pitch(p.midi);
    }
    // An edit sent to the native engine and not yet answered is Rust's: notes.state.committing (its one gesture). Keys
    // pressed meanwhile wait here, in order, and run once it settles (row 23: never swallowed, never lost).
    const waiting:{name:string;menuTrack?:number;cut:boolean}[]=[];
    // The copied parts are audio.
    let clipAudio=false;
    const committing=()=>notes.state.committing;
    // The audio part under the pointer (its fade handles show), and a fade being dragged or awaiting the engine.
    let hoverPart:number|null=null,fadeDraft:{layer:number;side:0|1;beats:number}|null=null;
    // A press that would edit (or select, which ends the commit's preview) while an edit commits waits here too, the
    // newest one: it runs once the commit settles, as the press it is if its button is still held, else as the click it
    // was. A press that edits nothing (the ruler, the divider, a take badge, a touch pan) runs at once.
    type Press={pointerId:number;pointerType:string;button:number;clientX:number;clientY:number;shiftKey:boolean;altKey:boolean;preventDefault():void};
    let deferred:{down:Press;up:Press|null}|null=null;
    // The drag a replayed press began (drain), while it may still need its pointer back once (onLost).
    let replayed:Drag|null=null;
    let inset=0; // inset: the ruler's right px kept clear for the band's tools
    const widths=new Map<string,number>(),cur:(RowSpan|{used:true}|null)[]=perLane(()=>null),lanes:LaneNote[][]=perLane(()=>[]),laneGeo:({y0:number,h:number,r:Rows|null}|null)[]=perLane(()=>null),badges:Badge[]=[],boxes:Box[]=[];
    const told=()=>{if(onView)onView({zoom:model.zoom,follow:model.follow,split:userSplit});};

    function readTokens(){
      const cs=getComputedStyle(host),g=(n:string)=>cs.getPropertyValue(n).trim(),font=g('--note-font')||'Helvetica Neue, Helvetica, Arial, sans-serif';
      const casing=rgb(g('--note-casing')||'#0d0d0c'),text=rgb(g('--note-text')||'#f2efe8'),white:Rgb=[255,255,255],worn=caseOf(),line=(c:Rgb,k:number)=>css(c,k===2?.075:k===1?.035:.018);
      const faces=worn?(() => {const lane=rgb(g('--case-lane')||worn.lane),rule=rgb(g('--note-rule')||worn.text);return {
        mark:text,hot:text,rec:rgb(g('--case-record')||POSTER.vermilion),loop:rgb(worn.on),loopOff:text,lane,laneArmed:lane,sharp:css(text,.05),grid:(k:number)=>css(rule,k===2?1:k===1?.45:.22)};})()
        :{mark:rgb(POSTER.cream),hot:white,rec:rgb(POSTER.vermilion),loop:rgb(deal.ink('loop')||POSTER.sunny),loopOff:white,
          lane:over(white,.03,casing),laneArmed:over(white,.05,casing),sharp:css(casing,.38),grid:(k:number)=>line(text,k)};
      tone={font,text,muted:rgb(g('--note-text-muted')||'#bdbab3'),faint:rgb(g('--note-text-faint')||'#a19e98'),casing,...faces,
        ruler:`400 12px ${font}`,line:`400 14px ${font}`};
      widths.clear();for(const k of tracks)k.paints.clear();
    }
    function width(font:string,text:string){const k=font+text;let w=widths.get(k);if(w===undefined){ctx.font=font;w=ctx.measureText(text).width;if(widths.size>600)widths.clear();widths.set(k,w);}return w;}
    // The deal's track pairs. The selection ring is sunny, or white when a track's block is sunny itself.
    // A sounding note lights in the playhead's cream with its letter in the pair ink. (Swapping to the pair would fill it
    // with the letter ink: every deal's is dark, offblack, navy, royal, forest, and would vanish on the band.)
    // On a colored band each track brings its own part block, pop and mark (cases.ts), and the ring is the case's word color.
    type TrackInk={bg:Rgb;fg:Rgb;pop:Rgb;popText:Rgb;ring:Rgb;mark:Rgb;part:Rgb|null;paints:Map<string,string>};
    let deal!:Pick<ResolvedDeal,'ink'|'tracks'>,named!:{bg:string;fg:string}[],tracks!:TrackInk[],ringHex!:string,ring!:Rgb;
    const caseOf=()=>given?null:NoteDeal.current.band;
    function takeInks(){
      deal=given??NoteDeal.current;named=deal.tracks.map(i=>({bg:i.bg,fg:i.fg}));
      ringHex=caseOf()?.text??(named.some(i=>i.bg.toLowerCase()===POSTER.sunny)?POSTER.white:POSTER.sunny);ring=rgb(ringHex);
      tracks=deal.tracks.map(i=>({bg:rgb(i.bg),fg:rgb(i.fg),pop:rgb(i.pop??POSTER.cream),popText:rgb(i.pop&&i.part?i.part:i.fg),
        ring:i.mark?rgb(i.mark):ring,mark:rgb(i.mark??i.bg),part:i.part?rgb(i.part):null,paints:new Map<string,string>()}));
    }
    takeInks();
    if(!given)unfollow=NoteDeal.subscribe(()=>{takeInks();tone=null!;if(active&&!dead){readTokens();kick();}});
    // A track's ink at a tint over a lane colour, opaque (flat: overlapping regions merge into one block).
    function tint(t:number,a:number,bg:Rgb){const k=tracks[t],key=a+'|'+bg.join();let p=k.paints.get(key);if(!p){p=css(over(k.bg,a,bg));k.paints.set(key,p);}return p;}
    // A part's block and its strip: the ink at a low and a stronger tint; in a colored case the case's own block, its
    // strip that tint of the ink over it. `a` weakens both (muted, a repeat); the block's own tint may be raised.
    function blockOf(t:number,a:number,bg:Rgb,raise=1){const p=tracks[t].part;return p?css(over(p,a,bg)):tint(t,TINT*raise*a,bg);}
    function stripOf(t:number,a:number,bg:Rgb){const p=tracks[t].part;return p?tint(t,STRIP_INK*a,over(p,a,bg)):tint(t,STRIP_INK*a,bg);}
    // A note's velocity, drawn: a level along the foot of its block, in its letter ink
    // (the pair), as long as the block is wide times the velocity (1–127 of 127), never under VELOCITY_LEAST px so the
    // softest note still shows one. Its thickness follows the row (velocityBar): 2 px on a lettered row, 1 on a short one, none under 4. The block
    // keeps its full flat ink, so the lane reads as it always did; the letter stands above the level.
    const VELOCITY_LEAST=2;
    const velocityBar=(h:number)=>h>=10?2:h>=4?1:0;
    // Notes from the looper, per track: committed (sorted and indexed only when the looper's committed array changes)
    // and live (the pass being recorded: draft and open notes, read each frame).
    let src:readonly TimelineNote[]|null=null;const sorted:TimelineNote[][]=perLane(()=>[]),span=perLane(()=>0),live:TimelineNote[][]=perLane(()=>[]),byId=new Map<number,TimelineCommittedNote>();
    // The selection: kind 'notes' (ids), 'region' (a layer) or 'track', or null.
    // Rust's editor owns the note ids and the selected part (sel is the ids as last observed, for painting); the page
    // holds only a selected track header. The kind is read from those, never kept beside them (ts-ui #7).
    let sel:ReadonlySet<number>=new Set<number>();let selTrack:number|null=null;
    let selectedIds:readonly number[]|undefined;
    // The selection last told to onSelect (kind and track): nothing is selected at first.
    let told2='null:null';
    const selKind=():TimelineSelection['kind']=>notes.regions.selection!=null?'region':sel.size?'notes':selTrack!=null?'track':null;
    const NONE:readonly TimelineNote[]=[];
    function index(all:readonly TimelineNote[],pass:readonly TimelineNote[],force=false){
      for(const l of live)l.length=0;
      for(const n of pass)live[lane(n.track)].push(n);
      observeNotes(all,force);
      if(all===src)return;src=all;
      const c:TimelineNote[][]=perLane(()=>[]);
      byId.clear();
      for(const n of all){const t=lane(n.track);if(n.open||n.draft)live[t].push(n);else{c[t].push(n);if(n.id!=null)byId.set(n.id,n as TimelineCommittedNote);}}
      for(const r of looper.regions()||[]){
        if(r.loopEnd!=null&&!r.live&&!r.audio&&r.active!==false)
          appendRepeats(c[lane(r.track)],r,all);
      }
      if(onSelect&&told2!==selKind()+':'+selTrack)queueMicrotask(selChanged);
      for(let t=0;t<count;t++){
        sorted[t]=c[t].sort((x,y)=>x.beat-y.beat);
        let d=0;for(const n of c[t])if(n.duration>d)d=n.duration;
        span[t]=d;
      }
    }
    // Use the same repeat geometry while dragging and after the edit lands.
    function appendRepeats(out:TimelineNote[],r:{layer:number;start:number;end:number;loopEnd?:number|null},source:readonly TimelineNote[]){
      const end=r.loopEnd,width=r.end-r.start;
      if(end==null||!(width>0))return;
      for(const n of source){
        if(n.layer!==r.layer||n.open||n.draft||n.beat<r.start-1e-9||n.beat>=r.end-1e-9)continue;
        for(let k=1;k<=LIMITS.repeats&&n.beat+k*width<end-1e-9;k++){
          const beat=n.beat+k*width;
          out.push({beat,midi:n.midi,duration:Math.min(n.duration,end-beat),velocity:n.velocity,track:n.track,layer:n.layer,repeat:k});
        }
      }
    }
    // The pitches a track uses (committed and live), ascending; cached per notes array.
    const used:(number[]|null)[]=perLane(()=>null);let usedSrc:readonly TimelineNote[]|null=null;
    function pitches(t:number,restored:readonly TimelineNote[]=NONE):number[]{
      const projected=notes.regions.notes.filter(n=>n.track===t&&n.copy===0);
      if(projected.length||restored.length){
        const set=new Set([...sorted[t],...live[t],...projected,...restored].map(n=>n.midi));
        return [...set].sort((a,b)=>a-b);
      }
      if(preview()){
        const set=new Set(pitches0(t));
        for(const n of notes.state.previews){const original=byId.get(n.id);if(original&&lane(original.track)===t)set.add(n.midi);}
        return [...set].sort((a,b)=>a-b);
      }
      return pitches0(t);
    }
    function pitches0(t:number):number[]{
      if(usedSrc!==src){usedSrc=src;used.fill(null);}
      if(!used[t]){const set=new Set<number>();for(const n of sorted[t])set.add(n.midi);used[t]=[...set].sort((a,b)=>a-b);}
      let list=used[t]!;
      // The pass being recorded adds its pitches (a new list only when one is new).
      if(live[t].length&&live[t].some(n=>!list.includes(n.midi))){const set=new Set(list);for(const n of live[t])set.add(n.midi);list=[...set].sort((a,b)=>a-b);}
      return !list.length&&editable()&&looper.length?EMPTY_ROWS:list;
    }
    // A note drag being previewed (a move or resize that has travelled), drawn before the looper commits it.
    const preview=()=>((drag&&(drag.kind==='move'||drag.kind==='resize')&&notes.state.moved)||notes.state.pending)?notes.state:null;
    // The native plan already includes each track's applied quantize setting.
    function shown(n:TimelineNote):{beat:number,midi:number,duration:number}{
      if(n.id!=null){
        if(preview())return notes.preview(n.id)||n;
        if(notes.regions.preview?.repeat)return notes.regionNote(n.id)||n;
      }
      return n;
    }
    // A note's velocity as drawn: a velocity drag's preview while one runs, else its own.
    function velocityOf(n:TimelineNote):number{
      if(velPaint&&n.id!=null){const v=velPaint.get(n.id);if(v!=null)return v;}
      if(n.id!=null&&preview()){const p=notes.preview(n.id);if(p&&p.velocity!=null&&Number.isFinite(p.velocity))return p.velocity;}
      return Number.isFinite(n.velocity)?n.velocity:.7;
    }
    function first(list:readonly {beat:number}[],beat:number){let a=0,b=list.length;while(a<b){const m=(a+b)>>1;if(list[m].beat<beat)a=m+1;else b=m;}return a;}

    function resize(){
      if(dead)return false;
      const r=host.getBoundingClientRect(),w=Math.round(r.width),h=Math.round(r.height),d=root.devicePixelRatio||1;
      if(w===W&&h===H&&d===ratio)return false;
      if(drag&&(drag.kind==='move'||drag.kind==='resize'||drag.kind==='marquee'||drag.kind==='region'||drag.kind==='cycle'||drag.kind==='length'||drag.kind==='velocity'))cancel();
      // The backing store is the band's box on screen, never the song's length, within the cap (canvas-size.ts).
      W=w;H=h;ratio=d;dpr=canvasScale(w,h,d);layLanes();canvas.width=canvasSide(w,dpr,d);canvas.height=canvasSide(h,dpr,d);
      widths.clear();
      if(active)draw();
      return true;
    }
    /** The model's lanes for this box: the lanes area, or every lane at laneMin when that is taller (then they scroll). */
    function layLanes(){
      const m=parseFloat(getComputedStyle(host).getPropertyValue('--lane-min'));if(m>0)laneMin=m;
      // A box not laid out yet (0 tall) has no lanes to scroll.
      const n=count,area=H-footSpace,need=RULER+n*laneMin+(n-1)*GAP,was=lanesMax;
      let h=area>RULER?Math.max(area,need):area;
      const room=area-RULER,k=Math.min(n-1,Math.floor((room+GAP)/(laneMin+GAP)));
      let below=0;
      if(area>RULER&&need>area&&k>=1){
        // k whole lanes fill the view: every lane that tall (all alike, so their headers take one form), and the pixel or
        // two left over below the last, so the scroll still ends on a lane's edge.
        const laneH=Math.floor((room-(k-1)*GAP)/k);
        h=RULER+n*laneH+(n-1)*GAP;below=room-(k*laneH+(k-1)*GAP);lanesStep=laneH+GAP;
      }else lanesStep=0;
      // The split this count and view take (a divider drag under way keeps its own until it ends).
      const want=splitFor(n);if(drag?.kind!=='split'&&Math.abs(model.split-want)>1e-6)model.previewSplit(want);
      model.resize(W,h);lanesMax=Math.max(0,h+below-area);lanesY=snapLanes(clamp(lanesY,0,lanesMax));keptLane=-1;
      // Told on the next frame: this runs inside a ResizeObserver's delivery, where the headers must not change size.
      if(was!==lanesMax)requestAnimationFrame(lanesTold);
    }
    function lanesTold(){if(!dead&&onLanes)onLanes(lanesView());}
    // The armed lane kept in view while the lanes scroll: once each time the armed track changes or the lanes are laid out
    // again (never against a wheel the player gave since).
    let keptLane=-1;
    function keepInView(t:number){
      if(t===keptLane)return;keptLane=t;
      revealLane(t);
    }
    function revealLane(t:number){
      if(dead||!(lanesMax>0)||t<0)return;
      const b=model.laneBox(),top=b.top[t],h=b.h[t],area=H-footSpace;if(top==null||h==null)return;
      let y=lanesY;if(top-y<RULER)y=top-RULER;else if(top+h-y>area)y=top+h-area;
      y=clamp(y,0,lanesMax);if(Math.abs(y-lanesY)>.01){lanesY=y;lanesTold();}
    }
    function lanesView(){const b=lanesNow();return {offset:lanesY,max:lanesMax,heights:b.h.slice(),moving:!!tween};}
    /** A scroll position on a lane's edge (whole lanes), within the range. */
    function snapLanes(y:number){return lanesStep>0?clamp(Math.round(y/lanesStep)*lanesStep,0,lanesMax):y;}
    /** The lanes scrolled by dy px (a wheel, the headers'); true when they moved. With whole lanes, a lane at a time: the
        wheel's travel gathers until it is a sixth of a lane, then the lanes move one lane its way (one step per gesture
        moment, so a trackpad's fling does not run them past). */
    function scrollLanes(dy:number){
      if(lanesStep>0){
        const now=performance.now();if(now-wheelLast>250)wheelSum=0;wheelLast=now;
        wheelSum+=dy;if(Math.abs(wheelSum)<lanesStep/6||now-wheelAt<180&&wheelSum*Math.sign(dy)<lanesStep)return false;
        const y=snapLanes(lanesY+Math.sign(wheelSum)*lanesStep);wheelSum=0;wheelAt=now;
        if(Math.abs(y-lanesY)<.01)return false;
        lanesY=y;kick();lanesTold();return true;
      }
      const y=clamp(lanesY+dy,0,lanesMax);if(Math.abs(y-lanesY)<.01)return false;
      lanesY=y;kick();lanesTold();return true;
    }
    function rrect(x:number,y:number,w:number,h:number,r:number){r=Math.max(0,Math.min(r,w/2,h/2));ctx.beginPath();ctx.moveTo(x+r,y);ctx.arcTo(x+w,y,x+w,y+h,r);ctx.arcTo(x+w,y+h,x,y+h,r);ctx.arcTo(x,y+h,x,y,r);ctx.arcTo(x,y,x+w,y,r);ctx.closePath();}

    // The time axis: pixels per beat from the zoom (about four bars across at 1); x from a beat and back.
    const xOf=(b:number)=>2+(b-model.scroll)*model.pixelsPerBeat,beatOf=(x:number)=>model.scroll+(x-2)/model.pixelsPerBeat;
    // A drag's pointer where its press would see it: moved by as much as the view has scrolled since the press (the
    // gestures measure from the press in px), so the dragged thing keeps the pointer's place in the song.
    const vx=(x:number)=>auto?x+(model.scroll-auto.scroll)*model.pixelsPerBeat:x;
    // The one editing grid (shared with Rust's gestures and commands): the chosen snap grid, else the zoom's.
    const gridStep=()=>snapStep||Edit.gridStep(model.pixelsPerBeat,model.meter,felt());
    // A lane added or removed: the lanes ease from where they were to where they now are over the frame's travel
    // (--note-dur-frame, as the band's height travels with it), the new lane growing from nothing under the last; the model
    // is laid out once, at the new count, and only the drawn boxes move (relane, syncLanes). None under reduced motion.
    let tween:{h:number[];top:number[];t0:number;dur:number}|null=null;
    function lanesNow():LaneBox{
      const b=model.laneBox();if(!tween)return b;
      const k=clamp((performance.now()-tween.t0)/tween.dur,0,1),e=frameEase(k);
      if(k>=1){tween=null;requestAnimationFrame(lanesTold);return b;}
      const t=tween;return {h:b.h.map((v,i)=>(t.h[i]??0)+(v-(t.h[i]??0))*e),top:b.top.map((v,i)=>(t.top[i]??v)+(v-(t.top[i]??v))*e)};
    }
    // Where the lanes are on screen: the model's (or on their way there), moved up by the lanes' scroll.
    const laneBox=():LaneBox=>{const b=lanesNow();return lanesY?{h:b.h,top:b.top.map(v=>v-lanesY)}:b;};
    // Where the music is: to be drawn, so the looper's playhead as heard (a loop's phase, the first take counting up; on a
    // host without one, its position), whether it runs, and whether it is travelling (false while it counts in or waits
    // for a first note: the picture then holds still and no frames are drawn for it). Edits read looper.position.
    function where(){
      const st=looper?looper.state:'empty',L=looper&&looper.length||0,b=looper?looper.beat:null;
      // Desktop publishes beat zero even while paused. Follow needs the actual playback edge.
      const running=st!=='paused'&&st!=='empty'&&b!=null&&Number.isFinite(b);
      let play=looper?.playhead??(looper&&Number.isFinite(looper.position)?looper.position:0);
      if(st==='empty'&&!L)play=0;
      return {st,L,running,play,moving:running&&looper?.moving!==false,recording:st==='recording'||st==='overdubbing',loop:!looper||looper.loop!==false};
    }
    // The cycle: the looper's own range when it has one (it can start anywhere), else the whole length.
    const canCycle=()=>fn(looper,'setCycle')&&!!looper.cycle;
    function cycle(L:number){
      if(canCycle()){const c=looper.cycle!;return {start:Math.max(0,+c.start||0),end:+c.end||L};}
      return {start:0,end:L};
    }
    // ===== Audio files held over the lanes. The preview lands as the engine will place them: the first on the lane
    // under the pointer (else, over notes or the drum lane, the first empty track), the others on the tracks below.
    let held:{x:number;y:number;alt:boolean;name:string;count:number}|null=null;
    // The ✕ of each file coming in, as last drawn.
    const cancels:{id:number;x:number;y:number;w:number;h:number}[]=[];
    function landing(){
      if(!held||!geo||held.x<0||held.x>W||held.y<RULER||held.y>H)return null;
      const hover=laneAt(held.y),parts=looper.regions()||[],info=looper.trackInfo?.()||[];
      const coming=audio?.state?.()?.imports||[];
      const notes=(t:number)=>!!info[t]?.notes;
      const empty=(t:number)=>!info[t]?.layers&&!parts.some(r=>lane(r.track)===t)&&!coming.some(i=>i.track===t);
      let next=hover>=0&&!notes(hover)?hover:-1;
      for(let t=0;next<0&&t<ENGINE_TRACKS;t++)if(empty(t))next=t;
      const tracks:number[]=[];
      for(let t=next;t>=0&&t<ENGINE_TRACKS&&tracks.length<held.count;t++)if(!notes(t))tracks.push(t);
      // As a part lands: a neighbour's edge near the pointer, else the grid; ⌥ (or snap off) where the pointer is.
      const loose=free(held.alt),grid=gridStep(),raw=Math.max(0,beatOf(held.x));
      let at=raw,near=8/model.pixelsPerBeat,edged=false;
      if(!loose){
        for(const r of parts)if(lane(r.track)===tracks[0])for(const edge of [r.start,r.loopEnd??r.end])
          if(Math.abs(edge-raw)<=near){near=Math.abs(edge-raw);at=edge;edged=true;}
        if(!edged)at=Edit.snapBeat(raw,grid,false);
      }
      return {hover,tracks,at:Math.max(0,at),free:loose,grid};
    }
    // A label cut to the room it has.
    function cut(f:string,text:string,room:number){
      if(width(f,text)<=room)return text;
      let n=text.length;while(n>1&&width(f,text.slice(0,n)+'…')>room)n--;
      return text.slice(0,n)+'…';
    }

    // Regions: the looper's own, active takes only (a take group shows the take it plays; the others are not drawn,
    // so looping passes never pile up); the pass being recorded ends at the playhead. loopEnd: a live loop's end (its
    // repeats run from end to it), else null.
    function regions(w:{play:number}){
      const out=[];
      for(const r of looper.regions()||[])if(r.active!==false)out.push({track:lane(r.track),layer:r.layer,start:Math.max(0,+r.start||0),
        end:r.live?Math.max(+r.end||0,w.play):+r.end||0,live:!!r.live,group:r.group||null,take:r.take||1,takes:r.takeCount||1,audio:r.audio||null,
        loopEnd:!r.live&&r.loopEnd!=null&&+r.loopEnd>+r.end?+r.loopEnd:null});
      return out;
    }
    // A trim being dragged, or its commit awaiting the engine (Rust's region preview, pending until the song's revision
    // shows it).
    function trimPreview(){
      const p=notes.regions.preview;
      return p&&p.moved&&(p.gesture==='trimStart'||p.gesture==='trimEnd')?p:null;
    }
    // A MIDI part being trimmed hides, as it will, the notes that start outside its new span (Looper's loop_format::
    // sounds: a note sounds when its start, or its unquantized start, is inside).
    function trimmedAway(n:TimelineNote){
      const trim=trimPreview();
      if(!trim||n.layer!==trim.layer||n.open||n.draft)return false;
      const inside=(b:number)=>b>=trim.trim[0]-1e-9&&b<trim.trim[1]-1e-9;
      return !inside(n.beat)&&!(n.raw!=null&&inside(n.raw));
    }
    // A trim shows its new edges; a live loop keeps its end while its repeats still follow (as the Looper keeps it).
    function trimmedRegions(regs:ReturnType<typeof regions>){
      const trim=trimPreview();
      if(!trim)return regs;
      for(const g of regs)if(g.layer===trim.layer&&!g.live){
        const was=[g.start,g.end] as const;
        g.start=Math.max(0,trim.trim[0]);g.end=trim.trim[1];
        // A fade at an edge being trimmed follows it, keeping its length (as the engine's trim does).
        if(g.audio){
          const [head,tail]=fadeLengths(g.audio,was[0],was[1]),room=g.end-g.start,at=g.audio.at;
          g.audio={...g.audio,...(was[0]!==g.start&&head>0?{fadeIn:[g.start-at,g.start-at+Math.min(head,room)]}:{}),
            ...(was[1]!==g.end&&tail>0?{fadeOut:[g.end-at-Math.min(tail,room),g.end-at]}:{})};
        }
        if(g.loopEnd!=null&&g.loopEnd<=g.end+1e-9)g.loopEnd=null;
      }
      return regs;
    }

    function draw(){
      const rawMeter=+meter();if(dead)return false;syncLanes();model.setMeter(rawMeter);
      if(roll&&audioLane(roll.track))closeRoll();
      if(velPaint&&drag?.kind!=='velocity'&&!committing())velPaint=null;
      if(fadeDraft&&drag?.kind!=='fade'&&!committing())fadeDraft=null;
      if(!W||!H||dead)return false;
      if(!tone)readTokens();
      const now=performance.now(),dt=lastFrame?Math.min(.1,(now-lastFrame)/1000):0;lastFrame=now;
      const w=where(),{L,running,play,moving:travelling,recording}=w;
      index(looper&&looper.notes?looper.notes(false)||NONE:NONE,fn(looper,'pass')?looper.pass()||NONE:NONE);
      if(notes.ranges.preview){notes.observeRange(rangeInput());if(drag&&(drag.kind==='cycle'||drag.kind==='length')&&!notes.ranges.dragging)cancel(false);}
      const info=looper&&looper.trackInfo?looper.trackInfo()||[]:[],armed=looper&&lane(looper.armed);
      const regs=regions(w);
      if(told2!==selKind()+':'+selTrack)queueMicrotask(selChanged);
      trimmedRegions(regs);
      // The normal index contains only sounding notes. During expansion use
      // the selected layer's original notes, including those behind the trim.
      // Other takes have different layer ids and must stay hidden.
      const trimming=trimPreview(),part=trimming&&regs.find(g=>g.layer===trimming.layer&&!g.audio);
      const restored:TimelineNote[]=[];
      if(part){
        const source=looper.notes({all:true,pass:false}).filter(n=>n.layer===part.layer&&!trimmedAway(n));
        for(const n of source)if(n.active===false)restored.push(n);
        appendRepeats(restored,part,source);
      }
      if(dead)return false;
      // The foot lane takes its room from the lanes while it has blocks (before the lanes are laid out).
      const footBlocks=foot&&!roll?foot.blocks():null,fs=footBlocks&&!volumeHeight?FOOT+GAP:0;
      if(fs!==footSpace){footSpace=fs;layLanes();}
      if(!roll)keepInView(typeof armed==='number'?armed:-1);
      let regionEnd=-Infinity;for(const r of regs)regionEnd=Math.max(regionEnd,r.end,r.loopEnd??r.end);
      if(reach>regionEnd)regionEnd=reach;
      // A song can open with Tracks closed. Wait for the first laid-out frame and let the
      // viewport clamp to the actual extent. Follow resumes on the next play, as after a pan.
      if(restore){
        placeView(restore.zoom,restore.beat,L,play,false,regionEnd);
        restore=undefined;queueMicrotask(lanesTold);
      }
      let easing=model.advance(dt,L,play,running,regionEnd,!!drag,reduced);const viewBeats=(W-4)/model.pixelsPerBeat;
      if(manualView){manualView=false;rememberView?.(model.zoom,model.scroll);}
      // Lanes on their way after an add or a remove: the headers follow them each frame.
      if(tween){easing=true;if(onLanes)onLanes(lanesView());}

      // Automation shares the time axis. Paint the clips in the editor's compact,
      // scrolled rows without changing the split or scroll of the normal lanes.
      const lb=roll?{h:Array.from({length:count},(_,t)=>t===roll!.track?rollLayout(H,RULER).bottom-RULER:0),top:Array.from({length:count},(_,t)=>t===roll!.track?RULER:-1e6)}
        : volumeHeight ? {h:Array<number>(count).fill(volumeHeight),
        top:Array.from({length:count+1},(_,t)=>RULER+t*(volumeHeight+GAP)-volumeOffset)} : laneBox();
      // The close-up: its own layout and scroll, settled before anything is drawn.
      if(roll)layRoll(roll,regs,{length:L,play,running,end:regionEnd});
      const top=(t:number)=>lb.top[t],laneH=(t:number)=>lb.h[t];
      geo={lb,L,viewBeats};
      const b0=beatOf(0),b1=beatOf(W);
      const regionPreview=notes.regions.preview;
      const copying=drag?.kind==='region'&&drag.copy;
      const noteLength=regionPreview?.repeat&&regionPreview.times>0?regionPreview.length:L;
      ctx.setTransform(dpr,0,0,dpr,0,0);ctx.clearRect(0,0,W,H);
      const px=(v:number)=>Math.round(v*dpr)/dpr,T=tone.text;

      // The ruler: the cycle bar on top (its ends grips), bar numbers and ticks below it. Bars past the end are fainter.
      // Its right `inset` px are the band's tools'.
      ctx.save();ctx.beginPath();ctx.rect(0,0,Math.max(0,W-inset),RULER);ctx.clip();
      const endBeat=drag?.kind==='length'?notes.ranges.preview?.end??L:L;
      const cy=drag?.kind==='length'&&canCycle()?cycle(L):notes.ranges.preview??cycle(L);
      if(cy.end>cy.start){
        const x0=xOf(cy.start),x1=xOf(cy.end),on=w.loop,ink=on?css(tone.loop):css(tone.loopOff,.2),grip=on?css(tone.loop):css(tone.loopOff,.34);
        ctx.fillStyle=ink;rrect(px(x0),CYCLE_Y,Math.max(4,px(x1)-px(x0)),CYCLE_H,CYCLE_H/2);ctx.fill();
        // The grips: a taller tab at each end that can move (the start only when the cycle can start anywhere).
        ctx.fillStyle=grip;
        if(canCycle()||fn(looper,'setLength')){rrect(px(x1)-5,CYCLE_Y-3,5,CYCLE_H+6,2.5);ctx.fill();}
        if(canCycle()){rrect(px(x0),CYCLE_Y-3,5,CYCLE_H+6,2.5);ctx.fill();}
        ctx.fillStyle=css(tone.casing,on?.55:.6);
        ctx.fillRect(px(x1)-3.5,CYCLE_Y,1,CYCLE_H);if(canCycle())ctx.fillRect(px(x0)+2.5,CYCLE_Y,1,CYCLE_H);
      }
      // A separate song-end grip in the tick row. Keep it reachable even when
      // the loop ends earlier. Dragging a loop still uses only the upper strip.
      if(endBeat>0&&fn(looper,'setLength')){
        const x=px(xOf(endBeat));
        const emphasis=drag?.kind==='length'||endHot;
        ctx.fillStyle=css(emphasis?tone.hot:tone.mark,emphasis?1:.97);
        const stem=emphasis?3:2;
        ctx.fillRect(x-stem,CYCLE_ZONE,stem,RULER-CYCLE_ZONE);
        ctx.fillRect(x-7,CYCLE_ZONE,7,2);ctx.fillRect(x-7,RULER-2,7,2);
        ctx.font=tone.ruler;ctx.fillText('End',x+6,CYCLE_Y+CYCLE_H+1);
      }
      // The grid lines are the editing grid (Edit.gridStep: what moves, trims, loops, paste and split land on): bars
      // strongest, then beats, then the sixteenths or eighths it uses when zoomed in.
      // Zoomed far out, the bars would crowd: the lines thin to every 2, 4, 8… bars (Edit.GRID_PX apart at least; what
      // lands on the grid still lands on a bar), and the numbers to every 1, 2, 4… bars, as far apart as the widest
      // one shown needs.
      const grid:[number,number][]=[],fine=gridStep(),ppb=model.pixelsPerBeat;
      // A triplet grid too fine to draw gives way to beats; quarter triplets, which cross the beats, keep them drawn.
      const triplet=Math.abs(fine*6-Math.round(fine*6))<1e-6&&Math.abs(fine*4-Math.round(fine*4))>1e-6;
      // Coarser lines still fall on bar lines: doubled, or else the bar itself, then bars doubled.
      let step=triplet&&fine*ppb<12?felt():fine;
      while(step*ppb<12&&step<1e9){const next=step*2,bar=model.meter;step=step<bar&&(next>bar||!Number.isInteger(bar/next))?bar:next;}
      let every=1;const labelW=width(tone.ruler,String(Math.max(1,Math.ceil(b1/model.meter)+1)))+LABEL_AIR;
      while(every*model.meter*ppb<labelW&&every<1e9)every*=2;
      const lines:number[]=[];for(let n=Math.max(0,Math.floor(b0/step));n*step<=b1+step;n++)lines.push(n*step);
      if(triplet&&step<1&&Math.abs(1/step-Math.round(1/step))>1e-6){
        for(let i=Math.max(1,Math.floor(b0));i<=b1+1;i+=2)lines.push(i);
        lines.sort((a,b)=>a-b);
      }
      for(const i of lines){
        const x=px(xOf(i));if(x<-1||x>W+1)continue;
        const bar=Math.abs(i/model.meter-Math.round(i/model.meter))<1e-6,into=(i-Math.floor(i/model.meter+1e-6)*model.meter)/felt(),beat=Math.abs(into-Math.round(into))<1e-6,inside=!L||i<L+1e-6;
        grid.push([x,bar?2:beat?1:0]);
        if(beat){ctx.fillStyle=css(T,(bar?.26:.13)*(inside?1:.6));ctx.fillRect(x,RULER-(bar?9:4),1,bar?9:4);}
        if(bar&&Math.round(i/model.meter)%every===0){
          ctx.font=tone.ruler;ctx.fillStyle=css(i===0?T:tone.faint,inside?.85:.45);
          ctx.fillText(String(Math.round(i/model.meter)+1),x+5,RULER-8);
        }
      }
      ctx.restore();

      // The lanes: a faint flat strip each (lifted for the armed track), a piano roll's rows and the grid, then the
      // regions and their notes.
      badges.length=0;boxes.length=0;
      // Below the ruler and above the foot: scrolled lanes pass under both.
      ctx.save();ctx.beginPath();ctx.rect(0,RULER,W,Math.max(0,(roll?roll.layout.bottom:H-footSpace)-RULER));ctx.clip();
      stemCount=0;rollSounding.clear();
      for(let t=0;t<count;t++){
        if(roll&&t!==roll.track){lanes[t].length=0;laneGeo[t]=null;continue;}
        const y0=top(t),lh=laneH(t),laneBg=t===armed?tone.laneArmed:tone.lane,muted=!!(info[t]&&info[t].muted),soloOut=!muted&&info.some((q,i)=>i!==t&&q&&q.soloed)&&!(info[t]&&info[t].soloed);
        ctx.save();rrect(0,y0,W,lh,RADIUS);ctx.clip();
        ctx.fillStyle=css(laneBg);ctx.fillRect(0,y0,W,lh);

        // Rows: one per semitone over the pitches present (a semitone of air each side, rows no taller than ROW_MAX)
        // while that leaves rows tall enough to letter (ROW_READ); a wider range keeps only the rows of the pitches it
        // uses, still in pitch order, so every note keeps a readable height. The regions' strips keep the top.
        // A lane being edited (editing(t)) keeps these rows, letters and note heights: selecting never shrinks a part.
        // It shows every semitone over its pitches and EDIT_AIR more each side only when those rows fit at the lane's
        // own row height (the rows the lane already has, at most ROW_MAX, about 15px), so the rows, and the note under
        // the pointer, never move when a click selects it; it then shades its rows inside its parts for a double-click.
        const pad=2+STRIP+3,inner=lh-pad-LANE_PAD,used=audioLane(t)?[]:pitches(t,part?.track===t?restored:[]);
        let r:Rows|null=null,edit=false;
        // Close up: a row for every pitch, its own bed, and none of the lanes' part blocks.
        if(roll){r=rollRows(roll);laneGeo[t]={y0,h:lh,r};paintRollBed(roll,r,regs,grid,b0,b1,L);}
        else{
        if(used.length&&inner>4){
          const need=Math.ceil(inner/ROW_MAX),span=used[used.length-1]-used[0]+1;
          edit=editing(t)&&span+2*EDIT_AIR<=need;
          const air=edit?EDIT_AIR:1;
          let lo=used[0]-air,hi=used[used.length-1]+air;
          let rows=hi-lo+1;
          if(rows<need){const add=need-rows;lo-=Math.floor(add/2);hi+=Math.ceil(add/2);rows=need;}
          if(inner/rows>=ROW_READ){
            const c=cur[t];
            if(!c||c.used||c.edit!==edit||reduced||!dt||notes.regions.preview?.toTrack===t&&notes.regions.preview.track!==t&&notes.regions.notes.length)cur[t]={lo,hi,edit};
            else{const e=1-Math.exp(-dt/.18);c.lo+=(lo-c.lo)*e;c.hi+=(hi-c.hi)*e;
              if(Math.abs(c.lo-lo)>.01||Math.abs(c.hi-hi)>.01)easing=true;else{c.lo=lo;c.hi=hi;}}
            const k=cur[t] as RowSpan,rp=inner/(k.hi-k.lo+1);
            r={rp,rows:[],yOf:m=>y0+pad+(k.hi-m)*rp};
            for(let m=Math.ceil(k.lo);m<=Math.floor(k.hi);m++)r.rows.push(m);
          }else{
            const rp=Math.min(ROW_MAX,inner/used.length),off=(inner-rp*used.length)/2,at=new Map(used.map((m,i)=>[m,used.length-1-i]));
            cur[t]={used:true};edit=false;
            r={rp,rows:used,yOf:m=>y0+pad+off+at.get(m)!*rp};
          }
        }else cur[t]=null;
        const rp=(r as Rows|null)?.rp??0,yOf=(r as Rows|null)?.yOf??null;
        laneGeo[t]={y0,h:lh,r};

        // Black-key rows a shade darker, as on a piano roll, when the rows are tall enough to tell apart.
        if(r&&rp>=5){
          ctx.fillStyle=tone.sharp;
          for(const m of r.rows)if(SHARP[mod(m,12)])ctx.fillRect(0,px(yOf!(m)),W,px(yOf!(m)+rp)-px(yOf!(m)));
        }
        for(const [x,k] of grid){ctx.fillStyle=tone.grid(k);ctx.fillRect(x,y0,1,lh);}
        if(L>0&&xOf(L)<W){ctx.fillStyle=css(tone.casing,.35);ctx.fillRect(px(xOf(L)),y0,W,lh);}

        // Regions: a rounded block at a low tint of the ink, its top strip (the handle) a stronger tint with its take
        // badge, "2/3", at the left and the loop handle at the right; the region being moved stays, faint, where it was.
        const rTop=y0+2,rH=lh-4,dim=muted?.5:1,regionBg=blockOf(t,dim,laneBg),stripBg=stripOf(t,dim,laneBg),k=tracks[t];
        const repeatBg=blockOf(t,dim*REPEAT_INK,laneBg),repeatStrip=stripOf(t,dim*REPEAT_INK,laneBg);
        for(const g of regs){
          if(g.track!==t)continue;
          // A live loop's repeats follow the part to its loop end (a loop being dragged draws its own, below).
          const looping=regionPreview?.moved&&regionPreview.gesture==='loop'&&regionPreview.layer===g.layer,extent=g.loopEnd!=null&&!looping?g.loopEnd:g.end;
          const x0=xOf(g.start),x1=xOf(g.end),x2=xOf(extent);if(x2<0||x0>W||x1-x0<.5)continue;
          // A pixel of the lane after each block, so parts butted end to start still read as two.
          const rx=px(x0),rw=Math.max(2,px(x1)-px(x0)-1),moving=!copying&&regionPreview?.moved&&regionPreview.gesture==='move'&&regionPreview.layer===g.layer;
          const silent=(b:number)=>soloOut||(noteLength>0&&b>=noteLength-1e-6);
          if(moving)ctx.globalAlpha=.4;
          // An audio part's level and fades as they sound (a fade being dragged, as it would).
          let env:Envelope|null=null,fades:[number,number]|undefined;
          if(g.audio){
            fades=fadeLengths(g.audio,g.start,g.end);
            if(fadeDraft?.layer===g.layer)fades[fadeDraft.side]=fadeDraft.beats;
            env=envelopeOf(g.audio,extent-g.end);
            if(fadeDraft?.layer===g.layer)env={gain:env.gain,head:fades[0]>0?[g.start,g.start+fades[0]]:null,tail:fades[1]>0?[extent-fades[1],extent]:null};
          }
          if(g.audio)paintAudio(t,g.audio,env!,g.start,g.end,rx,rw,rTop,rH,muted,silent(g.start),laneBg);
          else{
            ctx.fillStyle=regionBg;rrect(rx,rTop,rw,rH,6);ctx.fill();
            ctx.save();rrect(rx,rTop,rw,rH,6);ctx.clip();ctx.fillStyle=stripBg;ctx.fillRect(rx,rTop,rw,STRIP);ctx.restore();
          }
          // Each repeat: the part again, a lighter tint of its ink (an audio part's inks turned over: paintAudio), a
          // pixel of the lane between them; the last one stops at the loop's end.
          const span=g.end-g.start;
          for(let n=1;n<=LIMITS.repeats&&span>0&&g.start+n*span<extent-1e-9;n++){
            const a=g.start+n*span,b=Math.min(g.end+n*span,extent),ax=px(xOf(a))+2,aw=Math.max(2,px(xOf(b))-ax);
            if(ax>W||ax+aw<0)continue;
            if(g.audio)paintAudio(t,{...g.audio,at:g.audio.at+n*span},env!,a,b,ax,aw,rTop,rH,muted,silent(a),laneBg,true);
            else{
              ctx.fillStyle=repeatBg;rrect(ax,rTop,aw,rH,6);ctx.fill();
              ctx.save();rrect(ax,rTop,aw,rH,6);ctx.clip();ctx.fillStyle=repeatStrip;ctx.fillRect(ax,rTop,aw,STRIP);ctx.restore();
            }
          }
          ctx.globalAlpha=1;
          if(!g.live)boxes.push({x0,x1,x2,y0:rTop,y1:rTop+rH,track:t,layer:g.layer,start:g.start,end:g.end,extent,audio:!!g.audio,fades});
          let left=x0+5;
          if(g.takes>1){
            // On an audio part's solid ink the badge takes the pair ink, its figures the ink.
            const label=g.take+'/'+g.takes,f=`600 10px ${tone.font}`,bw=Math.round(width(f,label))+10,bx=clamp(Math.max(x0,0)+5,x0+5,x1-bw-5);
            if(bx>=x0+2){
              ctx.fillStyle=css(g.audio?k.fg:k.bg);rrect(bx,rTop+1,bw,STRIP-2,4);ctx.fill();
              ctx.font=f;ctx.fillStyle=css(g.audio?k.bg:k.fg);ctx.fillText(label,bx+5,rTop+STRIP/2+3.6);
              badges.push({x:bx,y:rTop+1,w:bw,h:STRIP-2,track:t,group:g.group,live:g.live});left=bx+bw+5;
            }
          }
          // A part that plays louder or quieter than its take says by how much, in its strip.
          if(g.audio?.gain){
            const said=(g.audio.gain>0?'+':'−')+Math.abs(Math.round(g.audio.gain*10)/10)+' dB',f=`600 10px ${tone.font}`,sx=Math.max(left,5);
            if(sx+width(f,said)<=px(x2)-(canLoop()?24:6)){ctx.font=f;ctx.fillStyle=css(k.fg);ctx.fillText(said,sx,rTop+STRIP/2+3.6);}
          }
          // The loop grip: a loop glyph at the strip's visible end (the last repeat's), in the ink on a note part's strip
          // and an audio repeat's, in the pair ink on an audio part's solid one. Its target is bigger: the strip's end
          // and a little below it (regionAt).
          if(!g.live&&canLoop()&&px(x2)-rx>28){
            const hx=px(x2)-10,hy=rTop+STRIP/2;ctx.strokeStyle=css(g.audio?extent<=g.end?k.fg:k.bg:k.mark);ctx.lineWidth=1.6;
            ctx.beginPath();ctx.arc(hx,hy,3.8,Math.PI*.15,Math.PI*1.85);ctx.stroke();
            ctx.beginPath();ctx.moveTo(hx+3.9,hy-4.5);ctx.lineTo(hx+3.9,hy-.6);ctx.lineTo(hx+.2,hy-1.5);ctx.stroke();
          }
        }

        // The lane being edited shows its rows inside its parts too (black-key rows a flat shade darker, as outside), so
        // a double-click can aim at a pitch.
        if(r&&edit&&rp>=2){
          for(const b of boxes){
            if(b.track!==t||b.audio)continue;
            ctx.save();rrect(px(b.x0),b.y0,Math.max(2,px(b.x1)-px(b.x0)),b.y1-b.y0,6);ctx.clip();ctx.fillStyle=caseOf()?tone.sharp:css(tone.casing,.3);
            for(const m of r.rows)if(SHARP[mod(m,12)])ctx.fillRect(px(b.x0),px(yOf!(m)),px(b.x1)-px(b.x0),px(yOf!(m)+rp)-px(yOf!(m)));
            ctx.restore();
          }
        }
        }
        const rp=r?r.rp:0,yOf=r?r.yOf:null;
        // Notes: a bar on its row, as long as it lasts, one row tall (a hair of air between rows).
        const list=lanes[t];
        // The clip excludes whole lanes when the band scrolls. Their row geometry above is
        // still needed for marquee selection, but none of their blocks can be hit or painted.
        if(r&&y0+lh>RULER&&y0<H-footSpace){
          const h=Math.max(2,rp-(rp>=11?1.5:1)),rad=Math.min(3.5,h/2);
          let visible=0;
          const moving=drag&&(drag.kind==='move'||drag.kind==='resize'?notes.state.moved:drag.kind==='marquee'?notes.state.marquee?.moved:drag.kind==='region'?regionPreview?.moved:drag.moved);
          const put=(n:TimelineNote,b:number,d:number,midi=n.midi,tail=false)=>{
            const x=xOf(b),wd=Math.max(3,d*model.pixelsPerBeat-1); // a pixel of air before the next note on the row
            if(x>W||x+wd<0)return;
            const sounding=(running||n.open)&&!muted&&!soloOut&&play>=b-1e-6&&play<b+d+.02;
            const y=yOf!(midi);if(y==null||Number.isNaN(y))return;
            // Close up: every note in view along the time has its stem; only rows in view are drawn.
            if(roll){if(!tail)addStem(n,b,x,!!sounding);if(sounding)rollSounding.add(midi);if(y+rp<RULER||y>y0+lh)return;}
            // Reuse just the last frame's visible slots. Every block is projected again,
            // including its current voice and selection. A missing tx means no label.
            const e=list[visible]??={x,y,w:wd,h,midi,note:null,pop:false,sel:false,past:false,dim:false,vel:0};
            visible++;
            e.x=x;e.y=y+(rp-h)/2;e.w=wd;e.h=h;e.midi=midi;e.tx=undefined;
            e.note=n.open||n.draft?null:n;e.vel=velocityOf(n);
            e.sel=n.id!=null&&sel.has(n.id);e.pop=sounding&&!(moving&&e.sel);
            e.past=noteLength>0&&!n.open&&!n.draft&&b>=noteLength-1e-6;
            e.dim=!!roll&&!!n.repeat||!copying&&!!regionPreview?.moved&&regionPreview.gesture==='move'&&n.layer===regionPreview.layer;
          };
          const add=(n0:TimelineNote)=>{
            if(trimming&&trimmedAway(n0))return;
            // A loop being dragged draws its own repeats (below); a trim drops the repeats it ends.
            if(n0.repeat&&regionPreview?.moved&&regionPreview.layer===n0.layer&&regionPreview.gesture!=='move')return;
            const n=shown(n0),e=n.beat+n.duration;
            if(noteLength>0&&w.loop&&e>noteLength+1e-6&&n.beat<noteLength){put(n0,n.beat,noteLength-n.beat,n.midi);put(n0,0,e-noteLength,n.midi,true);}else put(n0,n.beat,n.duration,n.midi);
          };
          const s=sorted[t];
          if(regionPreview?.repeat&&regionPreview.times>0)for(const n of s)add(n);
          else{
            // While dragging notes, include their original positions in the sorted window.
            // They may have entered the view from either side. Keep their original paint order.
            const editingNotes=preview();
            let lo=b0-span[t]-1,hi=b1;
            if(editingNotes){
              lo-=3/ppb; // even a very short block is three pixels wide
              for(const p of editingNotes.previews){
                const original=byId.get(p.id);
                if(original&&lane(original.track)===t){
                  lo=Math.min(lo,original.beat);hi=Math.max(hi,original.beat);
                }
              }
            }
            let i=first(s,lo);
            for(;i<s.length&&s[i].beat<=hi;i++)add(s[i]);
            // The old full preview also shows tails crossing the loop end back to beat zero.
            if(editingNotes&&w.loop&&noteLength>0&&b0<=span[t]+3/ppb){
              for(i=Math.max(i,first(s,noteLength-span[t]));i<s.length&&s[i].beat<noteLength;i++)add(s[i]);
            }
          }
          if(part?.track===t)for(const n of restored)put(n,n.beat,n.duration);
          for(const n of live[t])add(n);
          list.length=visible;
          // Letters: inside the bar where they fit; else just after it, on the region, when the row is clear.
          // Letters carry the octave ("C4") when the lane's pitches span an octave or more, so two Cs never read alike.
          const fs=clamp(Math.round(h*.85),8,11),font=`600 ${fs}px ${tone.font}`,base=fs*.36,lettered=h>=7.5,octaves=!!roll||used.length>1&&used[used.length-1]-used[0]>=12;
          const rows=new Map<number,LaneNote[]>();if(!muted)for(const e of list){let a=rows.get(e.midi);if(!a)rows.set(e.midi,a=[]);a.push(e);}
          for(const a of rows.values()){
            // Committed blocks already arrive in time order. Only projections, live
            // passes and loop tails can interleave them.
            for(let i=1;i<a.length;i++)if(a[i].x<a[i-1].x){a.sort((p,q)=>p.x-q.x);break;}
            if(!lettered)continue;
            const name=octaves?OCTAVE(a[0].midi):NAMES[mod(a[0].midi,12)],tw=width(font,name);
            for(let i=0;i<a.length;i++){
              const e=a[i];
              if(e.w>=tw+8){e.tx=e.x+Math.min(5,(e.w-tw)/2);e.inside=true;}
              // Beside a short note only while a beat is wide enough to read them by (zoomed far out, notes are bars).
              else if(model.pixelsPerBeat>=LETTER_BESIDE){const next=i+1<a.length?a[i+1].x:Infinity;if(next-(e.x+e.w)>=tw+6)e.tx=e.x+e.w+3,e.inside=false;}
              if(e.tx!=null){e.font=font;e.base=base;e.label=name;}
            }
          }
          // A block is its ink, flat; the sounding one lights. Letters inside a block are the pair ink; a letter set just
          // after a short note sits on the region, so it takes the block ink.
          paintNotes(t,list,false);
          // Overlapping notes on a row (allowed, as in GarageBand): a note that starts inside the one before it is set
          // off by a hairline of the casing at its start, so the two never read as one bar.
          ctx.fillStyle=css(tone.casing);
          if(!muted)for(const a of rows.values())for(let i=1;i<a.length;i++){const p=a[i-1],e=a[i];if(e.x<p.x+p.w-.5&&e.x>p.x+.5)ctx.fillRect(e.x-.75,e.y,1.5,e.h);}
          // Selected notes: a ring a hair outside the bar (the bar keeps its inks).
          ctx.lineWidth=1.5;ctx.strokeStyle=css(tracks[t].ring);
          for(const e of list)if(e.sel){rrect(e.x-2.25,e.y-2.25,e.w+4.5,e.h+4.5,rad+2);ctx.stroke();}
        }else list.length=0;
        // The selected region wears the ring round its block; the selected track round its lane.
        ctx.lineWidth=1.5;ctx.strokeStyle=css(ring);
        // (Not the faint block a moving part leaves behind: the ring travels with it.)
        const ringed=trimPreview()?.layer??(selKind()==='region'&&!(regionPreview?.moved&&regionPreview.gesture==='move'&&regionPreview.layer===notes.regions.selection)?notes.regions.selection:null);
        // On an audio part's solid ink the ring sits a hair outside the block (as a selected note's does), on the lane.
        if(ringed!=null)for(const b of boxes)if(b.track===t&&b.layer===ringed){const o=b.audio?-1.5:.75;rrect(b.x0+o,b.y0+o,b.x1-b.x0-2*o,b.y1-b.y0-2*o,b.audio?7.5:6);ctx.stroke();}
        // The fade handles of the part under the pointer and of the selected one, at its top corners.
        for(const b of boxes){
          if(b.track!==t||b.layer!==ringed&&b.layer!==hoverPart&&b.layer!==fadeDraft?.layer)continue;
          const at=handlesOf(b);if(!at)continue;
          for(const x of at.x){ctx.fillStyle=css(tracks[t].fg);ctx.strokeStyle=css(tracks[t].bg);ctx.lineWidth=1.5;rrect(x-4,at.y-4,8,8,2);ctx.fill();ctx.stroke();}
        }
        ctx.restore();
        if(selKind()==='track'&&selTrack===t){ctx.lineWidth=1.5;ctx.strokeStyle=css(ring);rrect(.75,y0+.75,W-1.5,lh-1.5,RADIUS);ctx.stroke();}
      }

      // An audio part: a flat block of the track's ink, its strip a deeper shade of it, and its take's waveform in the
      // pair ink (min/max per pixel column, one filled shape about the middle), clipped to the block. Muted: a dotted
      // outline of the ink with the waveform in a faint tint. Silent (another track soloed, or past the song's end): at
      // the faded strength notes take. A missing take: a dotted outline and "Missing audio"; one still loading (or a
      // recording whose first overview has not arrived): a hairline where its waveform will be.
      // A live loop's repeat (repeat): the part's inks turned over, flat: an outline, strip and waveform of the ink on
      // the lane, so it reads as the part again without a second solid block.
      function paintAudio(t:number,clip:{id:string}&PartTempo,env:Envelope,start:number,end:number,rx:number,rw:number,top:number,h:number,muted:boolean,silent:boolean,laneBg:Rgb,repeat=false){
        const k=tracks[t],take=audio?.take(clip.id)??null,missing=!take||take.state==='missing',alpha=ctx.globalAlpha;
        if(silent&&!muted)ctx.globalAlpha=alpha*.38;
        if(missing||muted){
          ctx.lineWidth=1.5;ctx.setLineDash([2,3]);ctx.strokeStyle=missing?css(k.bg):tint(t,.6,laneBg);
          rrect(rx+.75,top+.75,rw-1.5,h-1.5,6);ctx.stroke();ctx.setLineDash([]);
        }else if(repeat){
          ctx.save();rrect(rx,top,rw,h,6);ctx.clip();ctx.fillStyle=tint(t,STRIP_INK,laneBg);ctx.fillRect(rx,top,rw,STRIP);ctx.restore();
          ctx.lineWidth=1.5;ctx.strokeStyle=css(k.bg);rrect(rx+.75,top+.75,rw-1.5,h-1.5,6);ctx.stroke();
        }else{
          ctx.fillStyle=css(k.bg);rrect(rx,top,rw,h,6);ctx.fill();
          ctx.save();rrect(rx,top,rw,h,6);ctx.clip();ctx.fillStyle=css(over(k.bg,.78,tone.casing));ctx.fillRect(rx,top,rw,STRIP);ctx.restore();
        }
        const y0=top+STRIP+3,y1=top+h-3,mid=(y0+y1)/2,amp=Math.max(0,(y1-y0)/2);
        if(missing){
          const label='Missing audio',f=`500 12px ${tone.font}`;
          if(rw>=width(f,label)+16){ctx.font=f;ctx.fillStyle=css(k.bg);ctx.fillText(label,rx+8,Math.min(y1,top+STRIP+18));}
          ctx.globalAlpha=alpha;return;
        }
        const ink=muted?tint(t,.35,laneBg):css(repeat?k.bg:k.fg);
        const peaks=amp>1?audio!.peaks(clip.id):null;
        ctx.save();rrect(rx,top,rw,h,6);ctx.clip();ctx.fillStyle=ink;
        const {bpm,at}=takeClock(clip,start,take,tempo()||120);
        const cols=peaks?waveformColumns(peaks,{start,end,at},bpm,{scroll:model.scroll,pixelsPerBeat:model.pixelsPerBeat,origin:2,width:W}):[];
        if(cols.length){
          // One shape: along the tops left to right, back along the bottoms; a column of silence keeps a 1px line.
          ctx.beginPath();
          // Each column at the part's level and fade there; louder than the block it stops at the block's edges.
          const level=cols.map(c=>envelopeAt(env,model.scroll+(c.x+c.w/2-2)/model.pixelsPerBeat));
          for(let i=0;i<cols.length;i++){const c=cols[i],y=mid-Math.max(Math.min(c.max*level[i],1)*amp,.5);ctx.lineTo(c.x,y);ctx.lineTo(c.x+c.w,y);}
          for(let i=cols.length-1;i>=0;i--){const c=cols[i],y=mid-Math.min(Math.max(c.min*level[i],-1)*amp,-.5);ctx.lineTo(c.x+c.w,y);ctx.lineTo(c.x,y);}
          ctx.closePath();ctx.fill();
        }else if(amp>1){
          // No overview yet: the hairline it will grow from, over the part's sounding span.
          const a=Math.max(xOf(Math.max(start,at)),rx),b=Math.min(xOf(take.seconds>0?Math.min(end,takeEnd(at,take.seconds,bpm)):end),rx+rw);
          if(b>a){ctx.globalAlpha=ctx.globalAlpha*.5;ctx.fillRect(a,mid-.5,b-a,1);}
        }
        // Each fade's curve, from the block's foot to under its strip.
        ctx.lineWidth=1.25;ctx.strokeStyle=ink;
        for(const [span,rising] of [[env.head,true],[env.tail,false]] as const){
          if(!span)continue;
          const a=xOf(span[0]),b=xOf(span[1]);if(b<rx||a>rx+rw||b-a<1)continue;
          ctx.beginPath();
          for(let i=0,n=Math.max(8,Math.min(48,Math.round((b-a)/4)));i<=n;i++){
            const x=a+(b-a)*i/n,y=top+h-1-(h-1-STRIP-1)*fadeCurve(rising?i/n:1-i/n);
            if(i)ctx.lineTo(x,y);else ctx.moveTo(x,y);
          }
          ctx.stroke();
        }
        ctx.restore();ctx.globalAlpha=alpha;
      }
      // Repeated part backgrounds must precede the projected original notes too.
      // Keep their normal ink, mute treatment and labels while deferring their fill.
      function paintNotes(t:number,list:readonly LaneNote[],late:boolean){
        const k=tracks[t],laneBg=t===armed?tone.laneArmed:tone.lane,muted=!!info[t]?.muted,soloOut=!muted&&info.some((q,i)=>i!==t&&q?.soloed)&&!info[t]?.soloed;
        const normal=css(k.bg),sounding=css(k.pop),letter=css(k.fg),litLetter=css(k.popText);
        if(muted){ctx.lineWidth=1;ctx.setLineDash([2,2]);ctx.strokeStyle=tint(t,.6,laneBg);}
        let fill='';
        for(const e of list){
          const deferred=!!(regionPreview?.repeat&&regionPreview.times>0&&e.note?.layer===regionPreview.layer);
          if(deferred!==late)continue;
          rrect(e.x,e.y,e.w,e.h,Math.min(3.5,e.h/2));
          if(muted){ctx.stroke();continue;}
          const faded=e.past||soloOut||e.dim,ink=e.pop?sounding:normal;
          if(faded)ctx.globalAlpha=.38;
          if(fill!==ink)ctx.fillStyle=fill=ink;
          ctx.fill();
          // Its velocity: the level along its foot (velocityBar), on whole device pixels inside the block (a level that
          // straddled two pixel rows would print as two faint ones), clipped to the block's corners.
          const bh=velocityBar(e.h);
          if(bh){const foot=Math.floor((e.y+e.h)*dpr)/dpr;ctx.save();ctx.clip();ctx.fillStyle=e.pop?litLetter:letter;ctx.fillRect(e.x,foot-bh,Math.max(VELOCITY_LEAST,e.w*clamp(e.vel,0,1)),bh);ctx.restore();}
          if(e.tx!=null){ctx.font=e.font!;ctx.fillStyle=fill=e.inside?(e.pop?litLetter:letter):k.part?css(k.mark):ink;ctx.fillText(e.label??NAMES[mod(e.midi,12)],e.tx,e.y+(e.h-(e.inside?bh:0))/2+e.base!);}
          if(faded)ctx.globalAlpha=1;
        }
        if(muted)ctx.setLineDash([]);
      }
      function paintRegionNotes(t:number,copiesOnly:boolean){
        const geo=laneGeo[t]?.r;
        if(geo){
          const nh=Math.max(2,geo.rp-(geo.rp>=11?1.5:1)),length=regionPreview!.length;
          ctx.save();ctx.beginPath();ctx.rect(0,top(t),W,laneH(t));ctx.clip();ctx.fillStyle=css(tracks[t].bg);
          const put=(beat:number,duration:number,midi:number)=>{const y=geo.yOf(midi);if(!Number.isFinite(y))return;rrect(xOf(beat),y+(geo.rp-nh)/2,Math.max(3,duration*model.pixelsPerBeat-1),nh,Math.min(3.5,nh/2));ctx.fill();};
          for(const n of notes.regions.notes){
            if(n.track!==t||copiesOnly&&n.copy===0)continue;
            const end=n.beat+n.duration;
            if(length>0&&w.loop&&end>length+1e-6&&n.beat<length){put(n.beat,length-n.beat,n.midi);put(0,end-length,n.midi);}
            else put(n.beat,n.duration,n.midi);
          }
          ctx.restore();
        }
      }
      // A region being moved: its block where it would land (in the other lane when dragged there), ringed, with its
      // notes in the destination lane. A loop drag shows complete copied parts to the right.
      if(regionPreview?.moved&&regionPreview.gesture==='move'){
        const b=regionPreview,t=regionPreview.toTrack,y0=top(t)+2,h=laneH(t)-4,x0=xOf(b.start+regionPreview.delta),x1=xOf(b.end+regionPreview.delta);
        const source=regs.find(g=>g.layer===b.layer),clip=source?.audio,laneBg=t===armed?tone.laneArmed:tone.lane,span=b.end-b.start;
        ctx.save();ctx.beginPath();ctx.rect(0,top(t),W,laneH(t));ctx.clip();
        // Its repeats travel with it (blocks only: their notes draw where they land).
        for(let n=1;n<=LIMITS.repeats&&source?.loopEnd!=null&&span>0&&b.start+n*span<source.loopEnd-1e-9;n++){
          const a=xOf(b.start+n*span+b.delta),e=xOf(Math.min(b.end+n*span,source.loopEnd)+b.delta);
          ctx.fillStyle=blockOf(t,REPEAT_INK,laneBg,1.6);rrect(px(a)+1,y0,Math.max(2,px(e)-px(a)-1),h,6);ctx.fill();
        }
        if(clip)paintAudio(t,{...clip,at:clip.at+b.delta},envelopeOf({...clip,at:clip.at+b.delta},Math.max(0,(source!.loopEnd??b.end)-b.end)),b.start+b.delta,b.end+b.delta,px(x0),Math.max(2,px(x1)-px(x0)),y0,h,!!info[t]?.muted,false,laneBg);
        else{ctx.fillStyle=blockOf(t,1,laneBg,1.6);rrect(x0,y0,x1-x0,h,6);ctx.fill();}
        ctx.restore();
        const o=clip?-1.5:.75;ctx.lineWidth=1.5;ctx.strokeStyle=css(clip?ring:tracks[t].ring);rrect(x0+o,y0+o,x1-x0-2*o,h-2*o,clip?7.5:6);ctx.stroke();
        if(!clip)paintRegionNotes(t,false);
        // The travel, and how it lands: on the grid (its step), or free (⌥).
        const free=drag?.kind==='region'&&drag.free,label=(copying?'Copy · ':'')+(regionPreview.delta>=0?'+':'−')+fmtBeats(Math.abs(regionPreview.delta))+(t!==b.track?' · '+trackLabel(looper,t):'')+' · '+(free?'free':'grid '+fmtGrid(b.grid));
        const f=`500 12px ${tone.font}`,tw=width(f,label);
        // Kept on screen (a part dragged against an edge, the view scrolling under it, still says it).
        const lx=clamp(x0+6,4,Math.max(4,W-tw-14));
        ctx.fillStyle=css(tone.casing,.85);rrect(lx,y0+STRIP+6,tw+10,16,4);ctx.fill();ctx.font=f;ctx.fillStyle=css(tone.mark);ctx.fillText(label,lx+5,y0+STRIP+18);
      }
      // A loop being dragged: its repeats to where it would end (the last one partly, when it ends inside it), each the
      // part again with a dashed edge, and how many times the part plays (×n: the part and its whole repeats).
      if(regionPreview?.moved&&regionPreview.gesture==='loop'){
        const b=regionPreview,len=b.end-b.start,y0=top(b.track)+2,h=laneH(b.track)-4,end=b.end+b.times*len,laneBg=b.track===armed?tone.laneArmed:tone.lane;
        const clip=regs.find(g=>g.layer===b.layer)?.audio;
        ctx.save();ctx.beginPath();ctx.rect(0,top(b.track),W,laneH(b.track));ctx.clip();
        ctx.setLineDash([3,3]);ctx.lineWidth=1.5;ctx.strokeStyle=css(tracks[b.track].bg,.8);
        for(let i=1;i<=LIMITS.repeats&&len>0&&b.start+i*len<end-1e-9;i++){
          const a=b.start+i*len,e=Math.min(b.end+i*len,end),x0=px(xOf(a)),x1=px(xOf(e));
          if(clip){ctx.setLineDash([]);paintAudio(b.track,{...clip,at:clip.at+i*len},envelopeOf(clip,b.times*len),a,e,x0+1,Math.max(2,x1-x0-1),y0,h,!!info[b.track]?.muted,false,laneBg,true);ctx.setLineDash([3,3]);}
          else{ctx.fillStyle=tint(b.track,TINT*.7,laneBg);rrect(x0+1,y0,Math.max(2,x1-x0-2),h,6);ctx.fill();
            ctx.strokeStyle=css(tracks[b.track].bg,.8);ctx.lineWidth=1.5;rrect(x0+1.75,y0+.75,Math.max(2,x1-x0-3.5),h-1.5,6);ctx.stroke();}
        }
        ctx.setLineDash([]);ctx.restore();
        if(!clip&&b.times>0){paintRegionNotes(b.track,true);ctx.save();ctx.beginPath();ctx.rect(0,top(b.track),W,laneH(b.track));ctx.clip();paintNotes(b.track,lanes[b.track],true);ctx.restore();}
        const label='×'+Math.floor(b.times+1+1e-6),f=`500 12px ${tone.font}`,tw=width(f,label),lx=Math.max(xOf(b.start)+tw+16,xOf(end))-tw-14;
        ctx.fillStyle=css(tone.casing,.85);rrect(lx-5,y0+STRIP+6,tw+10,16,4);ctx.fill();ctx.font=f;ctx.fillStyle=css(tone.mark);ctx.fillText(label,lx,y0+STRIP+18);
      }
      // A part's edge being dragged: the ring round its new span (drawn in its lane above) and the edge's beat.
      const trim=drag?.kind==='region'?trimPreview():null;
      if(trim){
        const b=boxes.find(q=>q.layer===trim.layer),start=trim.gesture==='trimStart';
        if(b){
          const at=start?trim.trim[0]:trim.trim[1],label=(start?'Starts ':'Ends ')+'bar '+(Math.floor(at/model.meter)+1)+' · beat '+(Math.round((at%model.meter+1)*100)/100);
          const f=`500 12px ${tone.font}`,tw=width(f,label),lx=clamp((start?b.x0:b.x1-tw-10)+(start?6:-6),4,W-tw-14);
          ctx.fillStyle=css(tone.casing,.85);rrect(lx,b.y0+STRIP+6,tw+10,16,4);ctx.fill();ctx.font=f;ctx.fillStyle=css(tone.mark);ctx.fillText(label,lx+5,b.y0+STRIP+18);
        }
      }
      // While notes move: the anchor's pitch and octave beside it; while their velocity is dragged, its velocity
      // ("velocity 96", of 127: the ink stays the track's one flat ink). A marquee: a faint cream frame.
      if(preview()&&drag?.kind==='move'){
        const n=byId.get(notes.state.anchor!),t=n&&(lane(n.track)),e=n&&lanes[t!].find(q=>q.note===n);
        const velocity=notes.state.velocity?Math.round((notes.preview(notes.state.anchor!)?.velocity??n?.velocity??0)*127):null;
        if(e){const label=velocity!=null?'velocity '+velocity:OCTAVE(shown(n!).midi),f=`500 12px ${tone.font}`,tw=width(f,label),lx=Math.min(e.x+e.w+8,W-tw-6);
          ctx.fillStyle=css(tone.casing,.85);rrect(lx-4,e.y+e.h/2-8,tw+8,16,4);ctx.fill();
          ctx.font=f;ctx.fillStyle=css(tone.mark);ctx.fillText(label,lx,e.y+e.h/2+4);}
      }
      const marquee=drag?.kind==='marquee'?notes.state.marquee:null;
      if(marquee?.moved){
        // Its corners are where the press saw them (vx): back to the screen, as far as the view has scrolled since.
        const off=auto?(model.scroll-auto.scroll)*model.pixelsPerBeat:0;
        const offY=pitchTravel();
        const [x0,y0]=[marquee.from[0]-off,marquee.from[1]-offY],[x1,y1]=[marquee.to[0]-off,marquee.to[1]-offY],x=Math.min(x0,x1),y=Math.min(y0,y1),mw=Math.abs(x1-x0),mh=Math.abs(y1-y0);
        ctx.fillStyle=css(tone.mark,.07);ctx.fillRect(x,y,mw,mh);ctx.strokeStyle=css(tone.mark,.55);ctx.lineWidth=1;ctx.strokeRect(px(x)+.5,px(y)+.5,px(mw),px(mh));
      }

      // Files held over the lanes: a block where each would start (a bar wide: its length is not known until it is
      // read), ringed as a moved part is, and the first saying what lands where. A track not shown yet (the import adds
      // it) is previewed on the lane under the pointer, named as new.
      const land=roll?null:landing(),spot=(t:number)=>t<count?t:land&&land.hover>=0?land.hover:count-1;
      if(land){
        const x0=xOf(land.at),wide=Math.max(24,model.meter*model.pixelsPerBeat),f=`500 12px ${tone.font}`;
        land.tracks.forEach((t,i)=>{
          if(i&&t>=count)return;
          const v=spot(t),y0=top(v)+2,h=laneH(v)-4;
          ctx.fillStyle=blockOf(t,1,v===armed?tone.laneArmed:tone.lane,1.6);rrect(x0,y0,wide,h,6);ctx.fill();
          ctx.lineWidth=1.5;ctx.strokeStyle=css(tracks[t].ring);rrect(x0+.75,y0+.75,wide-1.5,h-1.5,6);ctx.stroke();
        });
        const first=land.tracks[0],v=first==null?Math.max(0,land.hover>=0?land.hover:count-1):spot(first);
        const bar=Math.floor(land.at/model.meter+1e-9)+1,beat=Math.round((land.at-(bar-1)*model.meter+1)*100)/100;
        const where=first==null?'No empty track':[first>=count?'New '+trackLabel(looper,first):first!==land.hover?trackLabel(looper,first):'',
          'bar '+bar+(beat>1?' · beat '+beat:''),land.free?'free':'grid '+fmtGrid(land.grid)].filter(Boolean).join(' · ');
        const more=held!.count>1?' and '+(held!.count-1)+' more':'',room=W-14;
        const label=cut(f,held!.name,Math.max(40,room-width(f,more+' · '+where)))+more+' · '+where;
        const tw=width(f,label),lx=clamp(x0+6,4,Math.max(4,W-tw-14)),y0=top(v)+2;
        ctx.fillStyle=css(tone.casing,.85);rrect(lx,y0+STRIP+6,tw+10,16,4);ctx.fill();ctx.font=f;ctx.fillStyle=css(tone.mark);ctx.fillText(label,lx+5,y0+STRIP+18);
      }
      // Files coming in, and parts whose audio is being made for the song's tempo: on the lane where they stand, how far
      // along, and for a file ✕ to stop it.
      cancels.length=0;
      const coming=roll?[]:audio?.state?.()?.imports||[],stacked:number[]=[];
      for(const c of coming){
        const v=Math.min(c.track,count-1),k=stacked[v]=(stacked[v]??-1)+1;
        const f=`500 12px ${tone.font}`,ph=Math.min(28,laneH(v)-6),y0=top(v)+3+k*(ph+2),percent=Math.round(clamp(c.progress,0,1)*100)+'%';
        const lead=c.matching?'Matching ':'Importing ',tail=(c.track>=count?' to '+trackLabel(looper,c.track):'')+' · '+percent;
        const name=cut(f,c.name||'tempo',Math.max(48,Math.min(220,W-60-width(f,lead+tail)))),stop=c.matching?12:38;
        const label=lead+name+tail,pw=Math.min(W-8,Math.max(width(f,label)+stop,model.meter*model.pixelsPerBeat)),x0=clamp(xOf(c.at),4,Math.max(4,W-pw-4));
        ctx.fillStyle=css(tone.casing,.92);rrect(x0,y0,pw,ph,6);ctx.fill();
        ctx.lineWidth=1.5;ctx.strokeStyle=css(tracks[c.track].bg);rrect(x0+.75,y0+.75,pw-1.5,ph-1.5,6);ctx.stroke();
        ctx.fillStyle=css(tracks[c.track].bg);ctx.fillRect(x0+6,y0+ph-6,Math.max(0,pw-stop+2)*clamp(c.progress,0,1),2);
        ctx.font=f;ctx.fillStyle=css(tone.mark);ctx.fillText(label,x0+8,y0+ph/2+2);
        if(c.matching)continue;
        const s=Math.min(20,ph-4),sx=x0+pw-s-4,sy=y0+(ph-s)/2,m=sx+s/2,n=sy+s/2;
        ctx.fillStyle=css(tone.mark,.14);rrect(sx,sy,s,s,4);ctx.fill();
        ctx.strokeStyle=css(tone.mark);ctx.lineWidth=1.5;ctx.beginPath();ctx.moveTo(m-4,n-4);ctx.lineTo(m+4,n+4);ctx.moveTo(m+4,n-4);ctx.lineTo(m-4,n+4);ctx.stroke();
        cancels.push({id:c.id,x:sx,y:sy,w:s,h:s});
      }

      ctx.restore();
      if(roll)paintRollVelocity(roll,regs,grid,b0,b1);
      // Scrolled lanes say so: a flat 2px thumb at the lanes' right edge (the panels' body's own), in the faint text ink.
      if(lanesMax>0&&!volumeHeight&&!roll){
        const area=H-footSpace-RULER,th=Math.max(16,area*area/(area+lanesMax)),ty=RULER+(area-th)*lanesY/lanesMax;
        ctx.fillStyle=css(tone.faint,.8);ctx.fillRect(W-2,ty,2,th);
      }
      // The foot lane (setFoot): its bed in the lane ink and a flat block per item on the lanes' time axis, a pixel or two
      // apart, each labelled in its pair ink where the label fits (zoomed far out, the blocks alone). The block the
      // playhead is in while it runs pops to the foot's pop ink. Use the same sampled playhead as the line, with no second clock.
      footDrawn.length=0;
      if(footBlocks){
        ctx.save();ctx.beginPath();ctx.rect(0,RULER,W,H-RULER);ctx.clip();
        const y0=volumeHeight?top(count):H-FOOT,fh=volumeHeight||FOOT,f=`500 12px ${tone.font}`,live=running&&(w.st==='playing'||recording);
        ctx.fillStyle=css(tone.lane);rrect(0,y0,W,fh,FOOT_RADIUS);ctx.fill();
        let at:number|null=null;if(live)for(const b of footBlocks)if(play>=b.start-1e-9&&play<b.end-1e-9){at=b.start;break;}
        ctx.save();ctx.beginPath();ctx.rect(0,y0,W,fh);ctx.clip();ctx.font=f;
        for(const b of footBlocks){
          const x0=xOf(b.start)+1,x1=xOf(b.end)-2;if(x1<0||x0>W)continue;
          const w=Math.max(1,x1-x0);
          footDrawn.push({b,x0,x1:x0+w});
          ctx.fillStyle=b.start===at?foot!.pop:b.ink;rrect(px(x0),y0,Math.max(1,px(x0+w)-px(x0)),fh,Math.min(FOOT_RADIUS,w/2));ctx.fill();
          if(b.label&&w>=width(f,b.label)+16){ctx.fillStyle=b.start===at?foot!.popPair??b.pair:b.pair;ctx.fillText(b.label,px(x0)+8,y0+fh/2+4);}
        }
        ctx.restore();ctx.restore();
      }

      // The playhead: a flat 2px cream line from the ruler down, its disc in the ruler (vermilion while recording)
      // ticking with the beat.
      // Only the marker previews the destination. The sounding notes, clock and
      // transport keep following the music until the pointer is released.
      const X=xOf(drag?.kind==='locate' ? drag.preview ?? play : play);
      if(X>=-6&&X<=W+6&&(L>0||recording)){
        const secs=60/(tempo()||120),tick=running&&!reduced?Math.max(0,1-mod(play,1)*secs/.16)*(mod(play,model.meter)<1?1:.55):0;
        ctx.fillStyle=css(tone.mark);ctx.fillRect(px(X)-1,RULER-6,2,H-footSpace-RULER+6);
        // The disc whole at the song's start too (its centre never nearer the canvas's left edge than its radius), so
        // the head is never cut against the headers' column.
        const r=3+.75*tick;
        ctx.fillStyle=css(recording?tone.rec:tone.mark);ctx.beginPath();ctx.arc(Math.max(px(X),r+.5),RULER-4,r,0,Math.PI*2);ctx.fill();
      }

      // Empty: one quiet line on the armed lane, naming the record key, so only where there is one.
      const want=w.st==='empty'&&desktopCapabilities.recording&&!roll?1:0;
      msg=msg===null||reduced?want:msg+(want-msg)*(1-Math.exp(-dt/.12));if(Math.abs(msg-want)<.01)msg=want;
      if(msg>0){
        const external=midiOnly();
        let copy=external?DAW_EMPTY:EMPTY;
        if(width(tone.line,copy[0])>W-48)copy=external?DAW_EMPTY_2:EMPTY_2;
        const my=Math.min(H-footSpace-8,Math.max(RULER+16,top(armed)+laneH(armed)/2+5));
        ctx.globalAlpha=msg;ctx.font=tone.line;ctx.fillStyle=css(tone.muted);ctx.textAlign='center';
        copy.forEach((l,i)=>ctx.fillText(l,W/2,my+(i-(copy.length-1)/2)*19));ctx.textAlign='left';ctx.globalAlpha=1;
      }
      if(roll)tellRoll(roll);
      // Frames go on only while something moves: time, an easing, a gesture, the empty line's fade.
      return travelling||easing||!!drag||msg!==want;
    }
    // Beats as words for a drag's label: whole bars ("2 bars"), else beats.
    // The grid a move lands on, as the label names it: 1/16, 1/8, beat, bar.
    function fmtGrid(g:number){const chosen=SNAP_GRIDS.find(([v])=>v&&Math.abs(v-g)<1e-9);if(chosen)return chosen[1];return Math.abs(g-.25)<1e-9?'1/16':Math.abs(g-.5)<1e-9?'1/8':Math.abs(g-1)<1e-9?'beat':Math.abs(g-model.meter)<1e-9?'bar':fmtBeats(g);}
    function fmtBeats(b:number){const n=b/model.meter;return Number.isInteger(Math.round(n*1e6)/1e6)?Math.round(n)+(Math.round(n)===1?' bar':' bars'):(Math.round(b*100)/100)+(b===1?' beat':' beats');}

    // About 60 pictures a second on a faster screen (the scene's cap: src/core/frame-loop.ts), except under a gesture,
    // whose feedback follows the pointer at the screen's own rate; a callback the cap skips only asks for the next.
    const cap=createFrameCap();
    function frame(now:number){
      if(active&&!dead&&!cap.due(now,!!drag)){raf=requestAnimationFrame(frame);return;}
      // The edge auto-scroll first, while raf still names this frame: the kicks of the motion it replays are this frame's.
      if(active&&!dead)edgeScroll(performance.now());
      raf=0;if(!active||dead)return;
      if((root.devicePixelRatio||1)!==ratio&&resize())return void(raf=requestAnimationFrame(frame));
      const more=draw();tellVelocity();
      if(more)raf=requestAnimationFrame(frame);else lastFrame=0;
    }
    // The one frame loop: it runs while something moves and sleeps otherwise; refresh() (the looper's publish), input
    // and a resize wake it.
    function kick(){if(!active||dead||raf)return;raf=requestAnimationFrame(frame);}

    // ===== Zoom, scroll, follow and split
    function setSongView(view:SongView|undefined,remember:(zoom:number,beat:number)=>void){
      if(dead)return;
      if(rememberView){
        closeRoll('nothing');
        // Note IDs and track slots may be reused in the next song.
        waiting.length=0;deferred=null;cancel(false);select(null);
        view??={zoom:1,beat:0};
      }
      restore=view;rememberView=remember;manualView=false;reach=-Infinity;kick();
    }
    // An edit gesture under way is dropped by a change of the view (each function
    // keeps the test inline: the viewport parity fixture extracts them one by one).
    function zoomTo(z:number,x?:number|null){
      if(!W)return;
      if(drag&&(drag.kind==='move'||drag.kind==='resize'||drag.kind==='marquee'||drag.kind==='region'||drag.kind==='cycle'||drag.kind==='length'))cancel();
      const old=model.scaleAt(model.zoom);if(!old)return;
      // The scale is captured before where(); current view state is read after it.
      const play=x==null?where().play:0;if(dead)return;
      if(model.zoomTo(z,x,play,old)){reach=-Infinity;manualView=true;kick();told();}
    }
    const zoomBy=(f:number,x?:number|null)=>zoomTo(model.zoom*f,x);
    function zoomFit(){
      if(!W)return;
      if(drag&&(drag.kind==='move'||drag.kind==='resize'||drag.kind==='marquee'||drag.kind==='region'||drag.kind==='cycle'||drag.kind==='length'))cancel();
      let end=looper.length||0;for(const r of looper.regions()||[])end=Math.max(end,+r.end||0,+(r.loopEnd??0)||0);
      if(dead)return;
      if(!end){zoomTo(1,0);if(!dead)model.resetScroll();return;}
      reach=-Infinity;model.fit(end);manualView=true;kick();told();
    }
    // A scroll by hand during a drag that runs along time (a wheel or trackpad under a held part) moves the view under
    // it, and the dragged thing keeps the pointer's place in the song (dragged); any other drag of an edit is dropped.
    function scrollBy(px:number){
      if(drag&&auto){if(model.pan(px)){manualView=true;dragged();kick();}return;}
      if(drag&&(drag.kind==='move'||drag.kind==='resize'||drag.kind==='marquee'||drag.kind==='region'||drag.kind==='cycle'||drag.kind==='length'))cancel();if(model.pan(px)){manualView=true;kick();}}
    function onWheel(e:WheelEvent){
      if(!active)return;
      const r=canvas.getBoundingClientRect(),x=e.clientX-r.left,unit=e.deltaMode===1?16:e.deltaMode===2?W:1;
      if(e.ctrlKey||e.metaKey){e.preventDefault();zoomBy(Math.exp(-e.deltaY*unit*.01),x);return;}
      if(roll){rollWheel(e,e.clientY-r.top,unit);return;}
      // Lanes taller than the band: an up-and-down wheel over them scrolls them (not over the ruler or the foot).
      if(lanesMax>0&&!drag&&!e.shiftKey&&Math.abs(e.deltaY)>Math.abs(e.deltaX)){const y=e.clientY-r.top;if(y>=RULER&&y<H-footSpace){e.preventDefault();scrollLanes(e.deltaY*unit);return;}}
      const d=(Math.abs(e.deltaX)>Math.abs(e.deltaY)?e.deltaX:e.deltaY)*unit;if(!d)return;
      e.preventDefault();scrollBy(d);
    }
    function setFollow(on:boolean){if(model.setFollow(!!on)){kick();told();}}
    function setSplit(v:number){if(drag&&(drag.kind==='move'||drag.kind==='resize'||drag.kind==='marquee'||drag.kind==='region'||drag.kind==='cycle'||drag.kind==='length'))cancel();
      const next=clamp(Number.isFinite(+v)?+v:.5,SPLIT_MIN,SPLIT_MAX);if(Math.abs(next-userSplit)<1e-9)return;userSplit=next;
      if(count===2&&!lanesStep)model.setSplit(next);kick();told();}
    // Set the extent first (the zoom's floor), then the zoom around the left edge, then the beat.
    function placeView(zoom:number,beat:number,length:number,play:number,running:boolean,end:number){
      model.advance(0,length,play,running,end,true,reduced);
      model.zoomTo(zoom,2,play,model.scaleAt(model.zoom));
      model.advance(0,length,play,running,end,true,reduced);
      if(Math.abs(model.scroll-beat)>1e-9)model.pan((beat-model.scroll)*model.pixelsPerBeat);
    }
    // ===== The song's lanes: one more or one fewer (its tracksInUse moved: an add, a remove, an undo, a song opened). The
    // viewport is made anew for the new count with the view as it was (its zoom, scroll and follow, its pause by hand), the
    // gesture under way is dropped, a selected track that went is let go, and the lanes are laid out once at the new count.
    function syncLanes(){
      const n=lanesOf();if(n===count||dead)return false;
      // A track came or went (the ones after it move up): the close-up's may not be the same one.
      if(roll)closeRoll('view');
      if(drag)cancel(false);
      const was=model,paused=!!was.snapshot()[3],zoom=was.zoom,scroll=was.scroll,follow=was.follow,meter=was.meter,from=lanesNow();
      const w=where();let end=w.L;for(const r of looper.regions()||[])end=Math.max(end,+r.end||0,+(r.loopEnd??0)||0);if(reach>end)end=reach;
      count=n;setLanes(n);
      const next=createTimelineViewport(n,follow,splitFor(n));
      model=viewport=next;
      try{was.dispose();}catch{}
      next.setMeter(meter);
      layLanes();
      if(W){
        placeView(zoom,scroll,w.L,w.play,w.running,end);
        if(!paused){next.setFollow(!follow);next.setFollow(follow);}
      }
      // The lanes that stay start where they were; a new one from nothing under the last.
      const dur=reduced?0:parseFloat(getComputedStyle(host).getPropertyValue('--note-dur-frame'))||400;
      if(dur>0&&W&&from.h.length){const end=from.top[from.h.length-1]+from.h[from.h.length-1]+GAP;
        tween={h:Array.from({length:n},(_,i)=>i<from.h.length?from.h[i]:0),top:Array.from({length:n},(_,i)=>i<from.h.length?from.top[i]:end),t0:performance.now(),dur};kick();}
      if(selTrack!=null&&selTrack>=n){selTrack=null;queueMicrotask(selChanged);}
      for(let t=n;t<cur.length;t++){cur[t]=null;lanes[t].length=0;laneGeo[t]=null;}
      src=null;keptLane=-1;
      if(active)lastFrame=0;
      requestAnimationFrame(lanesTold);
      return true;
    }

    // ===== Selection and commands
    const editable=()=>fn(looper,'editNotes')&&fn(looper,'batch');
    // The engine takes edits now (no pass under way: its one rule, editGate). Closed, the editor neither previews nor
    // plans an edit, and a press only selects; what changes nothing in the song (a marquee, ⌘A, ⌘C on notes, Escape)
    // stays (the Rust editor's 'select' access).
    const open=()=>editable()&&(looper.editGate??'open')==='open';
    const access=()=>!editable()?false:open()?true:'select' as const;
    const selected=():TimelineCommittedNote[]=>[...sel].map(id=>byId.get(id)).filter(Boolean) as TimelineCommittedNote[];
    function selChanged(schedule=true){if(dead)return;const k=selKind()+':'+selTrack;if(k!==told2){told2=k;if(onSelect)onSelect(selection());}if(schedule)kick();}
    function observedSelection(){
      if(selectedIds!==notes.state.ids){
        selectedIds=notes.state.ids;
        sel=new Set(selectedIds);
      }
    }
    function observeNotes(all:readonly TimelineNote[],force=false){
      notes.sync(all,{length:looper.length||0,loop:looper.loop!==false,
        quantize:Array.from({length:count},(_,track)=>fn(looper,'quantized')?looper.quantized(track):0),
        strength:Array.from({length:count},(_,track)=>fn(looper,'quantizeStrength')?looper.quantizeStrength!(track):1),snapStep,enabled:access(),revision:looper.revision,
        meter:model.meter,beat:felt(),parts:looper.regions()||[]},force);
      observedSelection();
      if(drag&&(drag.kind==='move'||drag.kind==='resize')&&!notes.state.dragging)cancel(false);
      if(drag?.kind==='marquee'&&!notes.state.marquee)cancel(false);
      if((drag?.kind==='velocity'||drag?.kind==='fade')&&looper.revision!==drag.revision)cancel(false);
      if(drag?.kind==='region'&&!notes.regions.dragging)cancel(false);
      if(notes.ranges.preview)notes.observeRange(rangeInput());
      if(drag&&(drag.kind==='cycle'||drag.kind==='length')&&!notes.ranges.dragging)cancel(false);
    }
    function freshNotes(force=false){
      if(notes.regions.preview){const rawMeter=+meter();if(dead)return;model.setMeter(rawMeter);}
      // Selection/command reads must not wait for a paint. Native receipts can
      // arrive while rAF is suspended or this band is hidden.
      index(looper.notes(false)||NONE,looper.pass?.()||NONE,force);
    }
    function marqueeAt(p:Point){
      freshNotes();if(!notes.state.marquee){cancel();return;}
      notes.marqueeMotion(vx(p.x),vy(p.y),noteBoxes());
      if(notes.state.marquee?.moved){observedSelection();selTrack=null;selChanged();}
    }
    // Every committed note's box as the lanes draw it (its row, its length), on screen or not, where the marquee's press
    // sees it (vx): a marquee that auto-scrolls keeps the notes it passed and takes those it reaches.
    function noteBoxes(){
      const offY=pitchTravel(),off=auto?(model.scroll-auto.scroll)*model.pixelsPerBeat:0,out:{id:number,x:number,y:number,width:number,height:number}[]=[];
      for(let t=0;t<count;t++){
        const g=laneGeo[t];if(!g||!g.r||audioLane(t))continue;
        const rp=g.r.rp,h=Math.max(2,rp-(rp>=11?1.5:1));
        for(const n of sorted[t]){
          if(n.id==null||n.repeat||trimmedAway(n))continue;
          const y=g.r.yOf(n.midi);if(y==null||Number.isNaN(y))continue;
          out.push({id:n.id,x:xOf(n.beat)+off,y:y+(rp-h)/2+offY,width:Math.max(3,n.duration*model.pixelsPerBeat-1),height:h});
        }
      }
      return out;
    }
    function setSelection(ids:Iterable<number>){
      if(dead)return;freshNotes();notes.select(ids);observedSelection();
      selTrack=null;selChanged();
    }
    function select(s?:TimelineSelect|null){
      if(dead)return;
      freshNotes();notes.clear();observedSelection();selTrack=null;
      // Close up, a part or a track selected would not show (and Delete would take it): a part is its notes.
      if(roll&&s&&s.kind==='region')return setSelection([...byId.values()].filter(n=>n.layer===s.layer&&lane(n.track)===roll!.track).map(n=>n.id));
      if(roll&&s&&s.kind==='track')return selChanged();
      if(s&&s.kind==='notes')return setSelection(s.ids||[]);
      if(s&&s.kind==='region'&&s.layer!=null&&notes.selectRegion(s.layer)){/* Rust holds it */}
      else if(s&&s.kind==='track'&&isLane(s.track))selTrack=s.track;
      selChanged();
    }
    function regionOf(layer:number|null){for(const r of looper.regions()||[])if(r.layer===layer&&!r.live)return r;return null;}
    // The lane being edited: its notes, one of its regions or the lane itself is selected, or one of its parts is
    // being trimmed.
    function editing(t:number){
      // A part being moved is edited where it would land (its rows are the ones it will have there); one being trimmed
      // or looped where it is.
      const moving=notes.regions.preview;
      if(moving?.moved)return moving.gesture==='move'?moving.toTrack===t:moving.track===t;
      const kind=selKind();
      if(kind==='track')return selTrack===t;
      if(kind==='region'){const r=regionOf(notes.regions.selection);return !!r&&lane(r.track)===t;}
      if(kind==='notes')for(const id of sel){const n=byId.get(id);if(n&&lane(n.track)===t)return true;}
      return false;
    }
    function selection():TimelineSelection{
      const kind=selKind(),layer=notes.regions.selection;
      if(kind==='notes'){const notes=selected();return {kind:'notes',track:notes.length?(lane(notes[0].track)):null,ids:notes.map(n=>n.id),layer:null};}
      if(kind==='region'){const r=regionOf(layer);return r?{kind:'region',track:lane(r.track),ids:[],layer:layer!,start:r.start,end:r.end}:{kind:null,track:null,ids:[],layer:null};}
      if(kind==='track')return {kind:'track',track:selTrack!,ids:[],layer:null};
      return {kind:null,track:null,ids:[],layer:null};
    }
    // The track a command acts on: the selection's, else the armed one.
    function commandName(name:string):NoteCommandName|null {
      if(name==='cycleToSelection')return 'cycle';
      if(name.startsWith('nudge:'))return ({ArrowLeft:'left',ArrowRight:'right',ArrowUp:'up',ArrowDown:'down'}as const)[name.split(':')[1] as 'ArrowLeft']??null;
      if(name.startsWith('velocity:'))return ({up:'louder',down:'softer',set:'velocity'}as const)[name.split(':')[1] as 'up']??null;
      return (['copy','paste','duplicate','delete','selectAll','split','deselect']as const).includes(name as 'copy')?name as NoteCommandName:null;
    }
    function commandInput(big=false,value?:number,command?:NoteCommandName):NoteCommandInput {
      // Close up, ⌘A and a paste act on the track shown. (Select All only: with nothing selected, a track here would
      // make Delete clear it.)
      const s=selection();return {play:looper.position,meter:model.meter,track:s.track??(command==='selectAll'?roll?.track??null:null),armed:roll?.track??lane(looper.armed),big,
        pixelsPerBeat:model.pixelsPerBeat,...(value!=null?{value}:{})};
    }
    // Host capability checks surround the shared application decisions.
    function can(name:string,menuTrack?:number):boolean{
      if(name==='cut')return selKind()!=='track'&&can('copy',menuTrack)&&can('delete',menuTrack);
      const command=commandName(name);if(!command)return false;
      // A multi-track selection belongs to each lane carrying one of its notes.
      if(menuTrack!=null&&(!isLane(menuTrack)||(command!=='paste'&&!editing(menuTrack))))return false;
      const s=selection(),method=command==='paste'&&notes.commands.clipboardKind==='regions'?'regionsPaste':s.kind==='region'?({copy:'regionsCopy',duplicate:'regionDuplicate',delete:'regionDelete',split:'regionSplit'}as const)[command as 'copy']:null;
      if(method&&!fn(looper,method)||command==='cycle'&&!canCycle()||command==='paste'&&notes.commands.clipboardKind==='notes'&&looper.length===0&&!fn(looper,'setLength'))return false;
      if(command==='paste'&&wrongTrack(menuTrack))return false;
      // While an edit commits, a command that applies to the selection is taken and waits its turn (run() queues it);
      // one that does not is left to the page, as it would be now.
      if(committing())return waiting.length<WAITING&&notes.commandApplies(command,commandInput(false,undefined,command));
      return notes.canCommand(command,commandInput(false,undefined,command));
    }
    // What was copied lands only on a track of its kind (the engine's rule): the words that say so, or null where it can.
    function wrongTrack(menuTrack?:number):string|null{
      const kind=notes.commands.clipboardKind;if(!audio||kind==='none')return null;
      const sound=kind==='regions'&&clipAudio;
      if(audioLane(menuTrack??selection().track??roll?.track??lane(looper.armed))===sound)return null;
      return sound?'Choose an audio track to paste this part.':'Choose a notes track to paste '+(kind==='regions'?'this part.':'these notes.');
    }
    function refusal(name:string,menuTrack?:number):string|null{
      const command=name==='cut'?'delete':commandName(name),kind=selKind();
      if(!command||!editable())return null;
      if(open())return command==='paste'?wrongTrack(menuTrack):null;
      if(command==='selectAll'||command==='deselect'||command==='copy'&&kind!=='region')return null;
      const applies=command==='paste'?notes.commands.clipboardKind!=='none':kind==='notes'||kind==='region'||kind==='track'&&name==='delete';
      return applies?PASS:null;
    }
    function planPaste(track:number){
      // Rust gives selected notes and parts priority over the supplied track. Set them
      // aside just for planning, so the destination's own quantize grid applies. The
      // existing selection survives a refusal and changes only on a successful paste.
      const before=selection(),input=commandInput();
      if(before.kind==='notes'||before.kind==='region')notes.clear();
      try{return notes.planCommand('paste',{...input,track});}
      finally{
        if(before.kind==='notes')notes.select(before.ids);
        else if(before.kind==='region')notes.selectRegion(before.layer);
      }
    }
    function editorCommand(name:NoteCommandName,big=false,value?:number,menuTrack?:number,cut=false):TimelineRunResult{
      const plan=name==='paste'&&menuTrack!=null?planPaste(menuTrack):notes.planCommand(name,commandInput(big,value,name));
      if(roll&&(name==='up'||name==='down'))roll.reveal=true;
      if(!plan||plan.status==='unavailable')return {done:false};
      if(plan.status==='noRoom')return {done:false,message:name==='duplicate'?'No room after the notes':'Not enough room for the notes'};
      if(plan.status==='copied'){
        const count=notes.commands.clipboard;
        return {done:true,...(cut?{}:{message:'Copied '+count+(count===1?' note':' notes')})};
      }
      const action=plan.action;
      if(!action){observedSelection();selTrack=null;selChanged();return {done:true};}
      // A velocity step or value is confirmed where the eye already is: the Display reads the selection (onVelocity).
      return applyEditorAction(action,plan.revision,cut);
    }
    // What a finished edit says: what went, and the key that brings it back. `cut`: the edit is half of a Cut (its copy
    // says nothing by itself).
    function saidOf(action:NoteAction,cut:boolean):string|undefined{
      const gone=(what:string,word=cut?'cut':'deleted')=>what+' '+word+' · '+UNDO_KEY+' to undo';
      switch(action.kind){
        case 'regionCopy':return cut?undefined:'Copied the part';
        case 'regionDelete':return gone('Part');
        case 'section':return {move:'Section moved',duplicate:'Section duplicated',insert:'Empty bars inserted',delete:'Section deleted'}[action.op]+' · '+UNDO_KEY+' to undo';
        case 'delete':return gone(action.ids.length===1?'Note':action.ids.length+' notes');
        case 'clearTrack':return gone(trackLabel(looper,action.track),'cleared');
        default:return undefined;
      }
    }
    // Copied parts are audio (they land on an audio track) or notes.
    function acceptParts(clip:unknown,revision:number):boolean{
      const done=notes.acceptRegionClip(clip,revision);
      if(done)clipAudio=!!(clip as PastedClip).regions?.some(r=>r?.audio);
      return done;
    }
    function applyEditorAction(action:NoteAction,revision=notes.state.revision,cut=false):TimelineRunResult{
      const said=(done:boolean)=>{const message=done?saidOf(action,cut):undefined;return {done,...(message?{message}:{})};};
      if(looper.commitTimeline){
        // A finished gesture is already committing; a key or menu command starts committing here. Anything else under
        // way refuses it.
        if(!committing()&&!notes.submit(revision))return {done:false};
        void looper.commitTimeline(action,revision).then(receipt=>{
          if(dead)return;freshNotes(true);
          if(receipt.clipboard!==undefined){
            if(!acceptParts(receipt.clipboard,revision))throw Error('This part changed while copying. Try copying it again.');
          }
          if('region' in receipt)select(receipt.region==null?null:{kind:'region',layer:receipt.region});
          else if(receipt.selection)setSelection(receipt.selection);
          const words=saidOf(action,cut);if(words)onMessage?.(words);
        }).catch(error=>{
          // A Cut whose copy was refused deletes nothing.
          if(cut)for(let i=waiting.length;i--;)if(waiting[i].cut)waiting.splice(i,1);
          if(!dead)onError?.(error instanceof Error?error.message:String(error));
        }).finally(()=>{
          if(!dead){notes.settle();freshNotes(true);kick();drain();}
        });return {done:true};
      }
      switch(action.kind){
        case 'edit':return {done:!!looper.editNotes!(action.edits)};
        case 'delete':Edit.remove(looper,action.ids);setSelection([]);return said(true);
        case 'cycle':looper.setCycle!(action.start,action.end);return {done:true};
        case 'length':looper.setLength!(action.length);return {done:true};
        case 'locate':looper.locate!(action.at);kick();return {done:true};
        case 'chooseTake':return {done:!!looper.chooseTake?.(action.group,action.take)};
        case 'audioShape':return {done:false}; // only the native host has audio parts
        case 'section':return {done:!!looper.section?.(action.op,action.to)};
        case 'regionMove':return {done:Edit.regionMove(looper,action.layer,action.delta,action.track)};
        case 'regionLoop':return {done:Edit.regionLoop(looper,action.layer,action.times)};
        case 'regionCopy':return said(acceptParts(looper.regionsCopy!([action.layer]),revision));
        case 'regionPaste':{
          const made=looper.regionsPaste!(action.clip,{track:action.track,beat:action.at});
          if(made&&made.length)select({kind:'region',layer:made[0]});return {done:!!made};
        }
        case 'regionDuplicateAt':
        case 'regionDuplicate':{
          const layer=action.kind==='regionDuplicateAt'
            ?looper.regionDuplicate!(action.layer,{to:action.at,track:action.track})
            :Edit.regionDuplicate(looper,action.layer);
          if(Number.isInteger(layer))select({kind:'region',layer});
          return {done:Number.isInteger(layer)};
        }
        case 'regionDelete':{const done=Edit.regionDelete(looper,action.layer);if(done)select(null);return said(done);}
        case 'regionSplit':{const done=Edit.regionSplit(looper,action.layer,action.at);if(done)select(null);return {done};}
        case 'clearTrack':Edit.clearTrack(looper,action.track);return said(true);
        case 'regionTrim':return {done:!!looper.regionTrim?.(action.layer,action.start,action.end)};
        case 'deleteTake':return {done:false}; // the takes menu sends it to the looper itself
        case 'place':{
          const ids=action.initializeLength==null?Edit.place(looper,action.track,action.notes,action.at):looper.batch!(()=>{
            const first=Edit.place(looper,action.track,action.notes.slice(0,1),action.at);
            if(!first.length)return first;
            looper.setLength!(action.initializeLength!);
            return [...first,...Edit.place(looper,action.track,action.notes.slice(1),action.at)];
          });
          setSelection(ids);return {done:ids.length>0};
        }
      }
    }
    // Keys and menus share one Rust planner and clipboard. Hosts execute its
    // document actions and project the acknowledged selection for painting.
    function run(name:string,menuTrack?:number,cut=false):TimelineRunResult{
      if(name==='cut'){
        // Copy, then Delete. The copy changes nothing in the song, so it is one undo step. A part's copy is the engine's
        // to answer: its Delete waits for that (drain), and goes with it if it is refused.
        if(!can('cut',menuTrack))return {done:false};
        const copied=run('copy',menuTrack,true);return copied.done?run('delete',menuTrack,true):copied;
      }
      if(committing()){
        if(!can(name,menuTrack))return {done:false};
        waiting.push({name,menuTrack,cut});return {done:true};
      }
      if(drag||!editable())return {done:false};freshNotes();if(!can(name,menuTrack))return {done:false};
      const command=commandName(name),part=name.split(':')[2];
      if(command==='velocity'&&!Number.isFinite(+part))return {done:false};
      return command?editorCommand(command,part==='big',command==='velocity'?+part:undefined,menuTrack,cut):{done:false};
    }
    // The keys that waited for a commit run in order once it settles; one that starts its own commit leaves the rest
    // waiting for that one. A key that no longer applies (its selection went with the edit) does nothing, as it would
    // have pressed now.
    function drain(){
      while(waiting.length&&!committing()&&!dead){
        const {name,menuTrack,cut}=waiting.shift()!,r=run(name,menuTrack,cut);
        if(r.message)onMessage?.(r.message);
      }
      if(deferred&&!committing()&&!dead){
        const {down,up}=deferred;deferred=null;
        onDown(down as PointerEvent);
        // A drag begun from a replayed press took the pointer outside any pointer event: the browser may let that capture
        // go at the next move (Chrome does) though the button is still held. Such a drag takes it back (onLost).
        if(drag&&!up)replayed=drag;
        // Released meanwhile: the click it was, where it was pressed (the travel it made unseen is not replayed).
        if(up)onUp({...up,clientX:down.clientX,clientY:down.clientY} as PointerEvent);
      }
    }

    // ===== The selected notes' velocities (onVelocity, view.velocity): read from the notes as drawn (a velocity drag's
    // preview while one runs), told only when they change.
    let toldVelocity='';
    function velocityReading():TimelineVelocity|null{
      if(selKind()!=='notes')return null;
      let low=128,high=0,count=0;
      for(const id of sel){const n=byId.get(id);if(!n)continue;const v=clamp(Math.round(velocityOf(n)*127),1,127);count++;if(v<low)low=v;if(v>high)high=v;}
      return count?{count,low,high}:null;
    }
    function tellVelocity(){
      if(dead||!onVelocity)return;
      const r=active?velocityReading():null,key=r?r.count+':'+r.low+':'+r.high:'';
      if(key!==toldVelocity){toldVelocity=key;onVelocity(r);}
    }
    // Blocks as last drawn, in client px.
    function clientRect(e:{x:number;y:number;w:number;h:number}):TimelineRect{const r=canvas.getBoundingClientRect();return {left:r.left+e.x,top:r.top+e.y,right:r.left+e.x+e.w,bottom:r.top+e.y+e.h};}
    function drawnNotes(ids:ReadonlySet<number>){
      const out:LaneNote[]=[];
      for(let t=0;t<lanes.length;t++)for(const e of lanes[t]||[]){const n=e.note;if(n&&n.id!=null&&!n.repeat&&ids.has(n.id)&&e.y+e.h>=RULER&&e.y<=H-footSpace&&e.x+e.w>=0&&e.x<=W)out.push(e);}
      return out;
    }

    // ===== DOM capture and the remaining timeline gestures. Note move/resize
    // lifecycle lives in Rust; its entries here retain only kind and pointer ID.
    // drag is the platform gesture under way, null when idle:
    //   locate (the ruler), cycle (draw, move or resize the cycle; a click on its bar turns the loop on or off), length (the end, with no cycle range), split (the
    //   divider), pan and pinch (touch), marquee (from a region's body or an empty lane), region (a part's gesture:
    //   its strip moves it, its loop grip loops it, an edge trims it; Rust's pressRegion), move and resize (a note). A
    //   press that has not travelled MOVED px only selects.
    // Each holds pointer capture and ends one of two ways: end() commits it (pointerup), cancel() drops it and changes
    // nothing (Esc, pointercancel, lost capture, the window losing focus, the band closing).
    const touches=new Map<number,Point>();
    // A press, while a pass runs, on something a drag would edit: it only selects, and a drag says why nothing moves,
    // once for the press.
    let shut:{pointer:number;x:number;y:number}|null=null;
    const shutAt=(e:PointerEvent,p:Point)=>{if(editable()&&!open())shut={pointer:e.pointerId,x:p.x,y:p.y};};
    const local=(e:MouseEvent):Point=>{const r=canvas.getBoundingClientRect();return {x:e.clientX-r.left,y:e.clientY-r.top};};
    function rangeInput():RangeInput {
      // The engine refuses a cycle or length change while a take records (overdub too: it would misalign the take), so
      // the ruler does not offer one then.
      return {meter:model.meter,cycle:canCycle()?cycle(looper.length||0):null,enabled:open()&&looper.state!=='recording'&&looper.state!=='overdubbing'};
    }
    // The ruler locates whenever the engine takes a locate: outside a pass, and during an overdub (its count-in too: the
    // engine's rule, editGate), never during a first take.
    function locateInput():RangeInput {
      return {...rangeInput(),enabled:editable()&&(looper.editGate??'open')!=='closed'&&looper.state!=='recording'};
    }
    // A locate is the transport's (the looper's locate: on the desktop host the one ticketed transport request, as Return's
    // to the start), never an edit: it takes no turn in the edit lane, waits for no commit and is never refused as stale.
    // The playhead follows the snap key as every pointer gesture does: snap on, it lands on the beat (and the song's start within
    // 24 px of it); snap off (or ⌥ held with snap on, the gestures' own reversal), exactly under the pointer.
    // A live locate restarts held notes and drum hits. Pointer movement and
    // auto-scroll must never audition the beats crossed along the way.
    function locateTarget(x:number,alt:boolean):number|null{
      if(!fn(looper,'locate'))return null;
      const L=looper.length||0;if(!L)return null;
      const beat=beatOf(x);
      freshNotes();const plan=notes.planLocate(beat,model.pixelsPerBeat,locateInput());
      if(plan?.action?.kind!=='locate')return null;
      return free(alt)?Math.min(Math.max(0,beat),L-1e-9):plan.action.at;
    }
    // What the ruler's cycle zone offers under x: 'start'/'end' (a grip), 'body', 'new' (draw one), or 'length'.
    function cycleZone(x:number,y:number):TimelineCycleZone|null{
      if(y<0||y>=RULER||x>W-inset)return null;
      const dx=x-xOf(looper.length||0);
      if(looper.length&&fn(looper,'setLength')&&(y>=CYCLE_ZONE?dx>=-10&&dx<=4:dx>GRAB&&dx<=28))return 'length';
      if(y>=CYCLE_ZONE)return null;
      const L=looper.length||0;if(!L)return canCycle()?'new':null;
      if(!canCycle())return fn(looper,'setLength')&&Math.abs(x-xOf(L))<=GRAB+2?'length':null;
      const c=cycle(L),x0=xOf(c.start),x1=xOf(c.end);
      if(Math.abs(x-x1)<=GRAB)return 'end';if(Math.abs(x-x0)<=GRAB)return 'start';
      return x>x0&&x<x1?'body':'new';
    }
    // Lanes, the divider, regions, notes and rows under a point, from the last frame.
    // The foot lane's block at x, as last drawn (null on its bed).
    function footAt(x:number):TimelineFootBlock|null{for(const d of footDrawn)if(x>=d.x0-1&&x<=d.x1+1)return d.b;return null;}
    function laneAt(y:number){if(!geo||y<RULER||y>=H-footSpace)return -1;const {top,h}=geo.lb;for(let t=0;t<top.length;t++)if(y>=top[t]&&y<top[t]+h[t])return t;return -1;}
    // The divider under Track 1's lane drags the split (none with one lane).
    function onDivider(y:number){if(!geo||count!==2||geo.lb.top.length!==2||lanesStep>0)return false;const {top,h}=geo.lb;return y>=top[0]+h[0]-3&&y<top[1]+3;}
    function noteAt(x:number,y:number){
      const t=laneAt(y);if(t<0)return null;
      // A short row can fit inside its neighbour's hit padding. The topmost
      // painted hit wins, then the nearest block within the old tolerance.
      const list=lanes[t];
      let hit:LaneNote|null=null,best=Infinity;
      for(let i=list.length-1;i>=0;i--){
        const e=list[i];if(e.note?.id==null||x<e.x-1||x>e.x+e.w+1||y<e.y-2||y>e.y+e.h+2)continue;
        const dx=Math.max(e.x-x,x-e.x-e.w,0),dy=Math.max(e.y-y,y-e.y-e.h,0),distance=dx*dx+dy*dy;
        if(distance<best){best=distance;hit=e;if(!distance)break;}
      }
      return hit?{n:hit.note as TimelineCommittedNote,track:t,edge:hit.w>=10&&x>=hit.x+hit.w-EDGE}:null;
    }
    // A take badge answers a target BADGE_HIT wide from its left (it is drawn about 30px wide), only in its own band:
    // the strip it sits on, from the lane's top. Below the strip the part's notes and empty rows keep their presses and
    // double-clicks. Outside the drawn badge, a note under the pointer or a part's trim edge keeps the press (drawn:
    // the drawn box only).
    const badgeAt=(x:number,y:number,drawn=false)=>badges.find(b=>{
      if(drawn)return x>=b.x-2&&x<=b.x+b.w+2&&y>=b.y-3&&y<=b.y+b.h+3;
      return x>=b.x-2&&x<=Math.max(b.x+b.w+2,b.x-2+BADGE_HIT)&&y>=b.y-3&&y<=b.y+b.h+3;
    })||null;
    const badgeHit=(x:number,y:number)=>badgeAt(x,y,true)||(editable()&&(noteAt(x,y)||regionAt(x,y)?.edge)?null:badgeAt(x,y));
    // Where an audio part's two fade handles are: at the ends of its fades, just under its strip; null when the part
    // cannot be shaped here or is too small to hold them.
    function handlesOf(b:Box){
      if(!b.fades||!canShape()||b.x2-b.x0<28||b.y1-b.y0<STRIP+14)return null;
      const room=(x:number)=>clamp(x,b.x0+5,b.x2-5);
      return {x:[room(xOf(b.start+b.fades[0])),room(xOf(b.extent-b.fades[1]))] as const,y:b.y0+STRIP+6};
    }
    const canShape=()=>!!audio&&fn(looper,'commitTimeline')&&open();
    function fadeAt(x:number,y:number){
      for(let i=boxes.length-1;i>=0;i--){
        const b=boxes[i];if(x<b.x0||x>b.x2||y<b.y0||y>b.y1)continue;
        const at=handlesOf(b);if(!at||y<b.y0+STRIP+1||y>at.y+8)return null;
        const near=at.x.map(h=>Math.abs(x-h)),side=near[0]<=near[1]?0 as const:1 as const;
        return near[side]<=8?{box:b,side}:null;
      }
      return null;
    }
    // A region under the point: its box, and whether the point is on its loop grip (its visible end: LOOP_GRIP wide
    // and a hair past it, half the part at most; the strip's height and LOOP_BELOW more), on its strip, or below that
    // on its left edge or its part's right edge, which trim it. The repeats of a live loop are the part's too.
    // Every part trims at its edges below its strip: an audio part on the native host, a MIDI part wherever the looper
    // trims (the native host's edit, or the website looper's regionTrim). A MIDI trim hides notes and keeps them.
    const canTrim=(b:{audio:boolean})=>b.audio?!!audio&&fn(looper,'commitTimeline'):fn(looper,'commitTimeline')||fn(looper,'regionTrim');
    const canLoop=()=>open()&&fn(looper,'regionLoop'),canMove=()=>open()&&fn(looper,'regionMove');
    function regionAt(x:number,y:number){
      for(let i=boxes.length-1;i>=0;i--){
        const b=boxes[i],trims=canTrim(b),grip=Math.min(LOOP_GRIP,(b.x2-b.x0)/2);
        if(canLoop()&&x>=b.x2-grip&&x<=b.x2+3&&y>=b.y0&&y<=b.y0+STRIP+LOOP_BELOW)return {box:b,strip:true,loop:true,edge:null};
        if(x>=b.x0-(trims?2:0)&&x<=b.x2+(trims?2:0)&&y>=b.y0&&y<=b.y1){
          const strip=y<=b.y0+STRIP+1,reach=Math.min(EDGE+1,(b.x1-b.x0)/3);
          const edge=trims&&!strip?(x-b.x0<=reach?'start' as const:Math.abs(b.x1-x)<=reach?'end' as const:null):null;
          return {box:b,strip,loop:false,edge};
        }
      }
      return null;
    }
    // A trim's limits: an audio part, the take's own audio (its first sample to its last) and the song's start; a MIDI
    // part, the song's start to its end (or the part's own end past it), so it can be extended back over what it hides.
    function trimLimits(r:TimelineRegion){
      if(!r.audio)return {lo:0,hi:Math.max(r.end,looper.length||0)};
      const take=audio?.take(r.audio.id),at=r.audio.at;
      return {lo:Math.max(0,at),hi:take&&take.seconds>0?takeEnd(at,take.seconds,followTempo(r.audio,take)??(tempo()||120)):r.end};
    }
    function pitchAt(t:number,y:number){
      const g=laneGeo[t];if(!g||!g.r)return null;
      let best:number|null=null,bd=Infinity;
      for(const m of g.r.rows){const yy=g.r.yOf(m);if(yy==null||Number.isNaN(yy))continue;const d=Math.abs(y-(yy+g.r.rp/2));if(d<bd){bd=d;best=m;}}
      return best;
    }

    function begin(e:PointerEvent,g:DragStart){
      setEndHot(false);
      drag={...g,pointer:e.pointerId};try{canvas.setPointerCapture(e.pointerId);}catch(_){}
      auto=ALONG.has(g.kind)?{...local(e),from:local(e).y,alt:e.altKey,scroll:model.scroll,pitch:roll?.scroll??0,limit:g.kind==='locate'||g.kind==='marquee'?songEnd():LIMITS.beats,t:0}:null;
    }
    // The drags that run along time, and so scroll the view at its edges: the playhead, the cycle or the length, a
    // marquee, a part's move, trim or loop, and notes moved or resized.
    const ALONG=new Set<Drag['kind']>(['locate','cycle','length','marquee','region','move','resize','velocity']);
    // The song's end (beats): its length, or its last part's end or loop end past it.
    function songEnd(){let end=looper.length||0;for(const r of looper.regions()||[])end=Math.max(end,+r.end||0,+(r.loopEnd??0)||0);return end;}
    // ===== Edge auto-scroll: one for every drag in ALONG. Each frame of the drag (the frame loop runs while one is under
    // way), a pointer within AUTO_EDGE px of the lanes' left or right edge, or past it (pointer capture keeps it ours
    // outside the window too), scrolls the view that way at a speed that grows with its depth, and the dragged thing
    // follows the pointer's new place in the song (dragged: snap and the gesture's own rules still apply). It stops at
    // the song's start, and at the document limit for edits; release, Esc or a lost pointer end it
    // with the drag.
    function edgeScroll(now:number){
      const a=auto,d=drag;if(!a||!d||!W)return;
      const dt=a.t?Math.min(.05,(now-a.t)/1000):0;a.t=now;
      // An undecided ⌥ press, or a velocity drag (up and down), stays put.
      if(!dt||(d.kind==='move'||d.kind==='resize')&&(d.alt||notes.state.velocity))return;
      laneEdgeScroll(dt);rollEdgeScroll(dt);
      const depth=a.x<AUTO_EDGE?a.x-AUTO_EDGE:a.x>W-AUTO_EDGE?a.x-(W-AUTO_EDGE):0;if(!depth)return;
      const f=Math.min(AUTO_DEEP,Math.abs(depth)/AUTO_EDGE),speed=f<=1?AUTO_SLOW+(AUTO_FAST-AUTO_SLOW)*f*f:AUTO_FAST*f,ppb=model.pixelsPerBeat;
      let move=Math.sign(depth)*speed*dt;
      if(move>0)move=Math.min(move,Math.max(0,a.limit-beatOf(W))*ppb);else move=Math.max(move,-model.scroll*ppb);
      if(!(Math.abs(move)>1e-3))return;
      if(move>0)reach=Math.max(reach,beatOf(W)+move/ppb);
      if(model.pan(move))dragged();
    }
    // The same for a part being moved, up and down: toward a lane scrolled out of view.
    let lanesDue=0;
    function laneEdgeScroll(dt:number){
      const a=auto,d=drag,p=notes.regions.preview;
      if(!a||d?.kind!=='region'||!(lanesMax>0)||!p?.moved||p.gesture!=='move'){lanesDue=0;return;}
      const depth=a.y<RULER+LANE_EDGE?a.y-(RULER+LANE_EDGE):a.y>H-footSpace-LANE_EDGE?a.y-(H-footSpace-LANE_EDGE):0;
      if(!depth||(depth<0?lanesY<=0:lanesY>=lanesMax)){lanesDue=0;return;}
      const f=Math.min(AUTO_DEEP,Math.abs(depth)/LANE_EDGE),was=lanesY;
      if(lanesStep>0){
        lanesDue+=dt*LANE_RATE*Math.max(.6,f);if(lanesDue<1)return;
        lanesDue=0;lanesY=snapLanes(lanesY+Math.sign(depth)*lanesStep);
      }else lanesY=clamp(lanesY+Math.sign(depth)*(AUTO_SLOW+200*f)*dt,0,lanesMax);
      if(lanesY===was)return;
      // The motion below reads the lanes as last drawn: move them now, so the part lands where it shows.
      if(geo)geo.lb=laneBox();
      lanesTold();dragged();
    }
    // The drag follows the view: its motion again at the pointer's last place.
    function dragged(){const a=auto,d=drag;if(a&&d)motionAt(d,a,a.alt);}
    function cancel(schedule=true){
      audition.stop(); // pointer cancel, lost capture, Escape, blur, the band closing: the preview ends at once
      if(!drag)return false;
      const d=drag;drag=null;auto=null;touches.clear();
      if(d.kind==='locate'){try{canvas.releasePointerCapture(d.pointer);}catch{}}
      if(d.kind==='region')canvas.style.cursor='';
      if(d.kind==='fade'){fadeDraft=null;try{canvas.releasePointerCapture(d.pointer);}catch{}}
      if(d.kind==='velocity'){velPaint=null;try{canvas.releasePointerCapture(d.pointer);}catch{}}
      if(d.kind==='move'||d.kind==='resize'||d.kind==='marquee'||d.kind==='region'||d.kind==='cycle'||d.kind==='length'){
        notes.cancel();
        if(d.kind==='marquee'){observedSelection();selTrack=null;if(schedule)selChanged();else queueMicrotask(()=>selChanged(false));}
        try{canvas.releasePointerCapture(d.pointer);}catch{}
      }
      if(d.kind==='split')model.previewSplit(splitFor(count));
      if(schedule)kick();return true;
    }
    function end(){
      audition.release(); // pointer up: the note sounds out a click's length at most, then stops
      const d=drag;drag=null;if(!d)return;
      auto=null; // onUp gave the gesture its last motion (vx) before this
      if(d.kind==='locate'){
        if(d.preview!=null)looper.locate?.(d.preview);
      }
      else if(d.kind==='fade'){
        // One edit, its preview kept until the engine shows it (draw lets it go).
        if(!d.moved){fadeDraft=null;}
        else{freshNotes(true);if(!applyEditorAction({kind:'audioShape',layer:d.layer,[d.side?'fadeOut':'fadeIn']:d.beats},d.revision).done)fadeDraft=null;}
      }
      else if(d.kind==='length'||d.kind==='cycle'){
        freshNotes(true);notes.observeRange(rangeInput());const plan=notes.finishRange();
        try{if(plan?.action)applyEditorAction(plan.action,plan.revision);else if(d.kind==='cycle'&&d.tap)onLoop?.();}
        finally{if(!dead&&!looper.commitTimeline)notes.settle();}
      }
      else if(d.kind==='split'){if(d.moved){userSplit=model.split;told();}}
      else if(d.kind==='velocity')commitVelocity(d.revision);
      else if(d.kind==='marquee'){
        const moved=notes.finishMarquee();observedSelection();
        if(!moved)select(d.region!=null?{kind:'region',layer:d.region}:null);
        else{selTrack=null;selChanged();}
      }
      else if(d.kind==='move'||d.kind==='resize'){
        freshNotes(true);const commit=notes.finish();observedSelection();
        try{if(commit&&fn(looper,'editNotes'))applyEditorAction({kind:'edit',edits:commit.edits},commit.revision);}
        finally{if(!dead&&!looper.commitTimeline)notes.settle();}
        if(!dead)selChanged();
      }
      else if(d.kind==='region'){
        // A move, a loop or a trim: Rust's plan (one Looper call, one undo), its preview kept until the engine shows it.
        canvas.style.cursor='';
        freshNotes(true);const plan=notes.finishRegion(d.copy);
        try{if(plan?.action)applyEditorAction(plan.action,plan.revision);}finally{if(!dead&&!looper.commitTimeline)notes.settle();}
      }
      else if(d.kind==='pan'&&d.tap)select(null);
      kick();
    }
    // Would a press here edit or select (and so wait for a commit)? The ruler, the divider, a take badge and a touch
    // pan never do.
    function pressEdits(p:Point,touch:boolean){
      if(cycleZone(p.x,p.y))return true;
      if(roll&&roll.layout.velH&&p.y>=roll.layout.velTop)return true;
      if(p.y<RULER||onDivider(p.y)||laneAt(p.y)<0||badgeHit(p.x,p.y))return false;
      return !touch||!!(editable()&&(noteAt(p.x,p.y)||regionAt(p.x,p.y)));
    }
    function onDown(e:PointerEvent){
      if(!active||(e.button!=null&&e.button>0))return;
      // A press anywhere on the band gives it the keys: Delete, the arrows, Esc and the ⌘ chords then act on what it
      // selects. The press's preventDefault keeps the focus where it was otherwise (the docked drums' grid, whose
      // Delete erases a step), so a part selected here could not be deleted from the keyboard.
      if(!host.contains(document.activeElement))host.focus({preventScroll:true});
      const p=local(e),touch=e.pointerType==='touch';shut=null;
      const stop=cancels.find(c=>p.x>=c.x&&p.x<=c.x+c.w&&p.y>=c.y&&p.y<=c.y+c.h);
      if(stop){e.preventDefault();audio?.cancelImport?.(stop.id);return;}
      if(touch){
        touches.set(e.pointerId,p);
        if(touches.size===2){ // a second finger turns the gesture into a pinch; what the first was doing is dropped
          // A pinch ends without end(), so stop the held note and edge scrolling now.
          audition.stop();auto=null;deferred=null;
          velPaint=null;
          if(drag&&(drag.kind==='move'||drag.kind==='resize'||drag.kind==='marquee'||drag.kind==='region'||drag.kind==='cycle'||drag.kind==='length')){
            notes.cancel();observedSelection();
            if(drag.kind==='marquee'){selTrack=null;selChanged();}
          }
          const [a,b]=[...touches.values()];drag={kind:'pinch',dist:Math.hypot(a.x-b.x,a.y-b.y)||1,zoom:model.zoom,mid:(a.x+b.x)/2};
          try{canvas.setPointerCapture(e.pointerId);}catch(_){}
          kick();return;
        }
      }
      if(drag)return;
      // The foot lane: a click on a block is its owner's (pick); nothing there drags.
      if(footSpace&&p.y>=H-FOOT){e.preventDefault();if(touch)touches.delete(e.pointerId);const b=footAt(p.x);if(b&&foot)foot.pick(b);return;}
      if(committing()&&pressEdits(p,touch)){
        e.preventDefault();
        const {pointerId,pointerType,button,clientX,clientY,shiftKey,altKey}=e;
        deferred={down:{pointerId,pointerType,button,clientX,clientY,shiftKey,altKey,preventDefault(){}},up:null};
        try{canvas.setPointerCapture(pointerId);}catch(_){}
        return;
      }
      const zone=cycleZone(p.x,p.y);
      if(zone){
        e.preventDefault();freshNotes(true);
        if(notes.pressRange(zone,p.x,beatOf(p.x),model.pixelsPerBeat,rangeInput()))begin(e,zone==='length'?{kind:'length'}:{kind:'cycle',tap:zone==='body'?p:undefined});
        else shutAt(e,p);
        kick();return;
      }
      if(p.y<RULER){
        if(p.x>W-inset)return;
        e.preventDefault();
        const preview=locateTarget(p.x,e.altKey);
        if(preview!=null&&!dead){begin(e,{kind:'locate',preview});kick();}
        return;
      }
      if(roll&&p.y>=roll.layout.bottom){e.preventDefault();if(roll.layout.velH&&p.y>=roll.layout.velTop)pressVelocity(e,p);return;}
      if(onDivider(p.y)){e.preventDefault();begin(e,{kind:'split',from:model.split,moved:false});return;}
      const t=laneAt(p.y);if(t<0)return;
      // A take badge opens its takes (not the one being recorded): the band's menu, at the badge.
      const badge=badgeHit(p.x,p.y);
      if(badge){e.preventDefault();if(!badge.live&&onTakes){const r=canvas.getBoundingClientRect();onTakes({track:badge.track,group:badge.group,
        rect:{left:r.left+badge.x,top:r.top+badge.y,right:r.left+badge.x+badge.w,bottom:r.top+badge.y+badge.h}});}return;}
      const hit=editable()?noteAt(p.x,p.y):null;
      if(hit){
        e.preventDefault();
        // ⌥ (Option) moves and resizes freely, off the grid (a move from its body, a resize from its right edge), in either order of press
        // and drag. A drag with ⌥ held from a note's body that travels clearly vertically drags the velocity of the note
        // and the selection it is in instead (up louder, down softer): undecided until it travels (onMove).
        const id=hit.n.id,g=laneGeo[t],resize=!!hit.edge&&!touch,row=g&&g.r?g.r.rp:12;freshNotes(true);
        // No edits now (a pass runs): the press selects the note (⇧ adds it), and nothing moves.
        if(!open()){setSelection(e.shiftKey&&!touch?[...sel,id]:[id]);shutAt(e,p);return;}
        // Selecting never changes the lane's rows (above), so the drag measures pitch in the rows the press saw.
        const started=notes.press(id,p.x,p.y,model.pixelsPerBeat,row,resize,e.shiftKey&&!touch,false);
        observedSelection();selTrack=null;selChanged();
        if(dead)return;
        if(started){
          begin(e,{kind:resize?'resize':'move',...(e.altKey&&!e.shiftKey&&!touch&&!resize?{alt:{id:id!,x:p.x,y:p.y,row}}:{})});
          auditionArmed=looper.armed;audition.press(hit.n.track,hit.n.midi,hit.n.velocity);
        }
        return;
      }
      const fade=editable()&&!e.altKey?fadeAt(p.x,p.y):null;
      if(fade){
        const b=fade.box,side=fade.side,beats=b.fades![side],grip=side?b.extent-beats:b.start+beats;
        e.preventDefault();select({kind:'region',layer:b.layer});
        begin(e,{kind:'fade',side,layer:b.layer,beats,was:beats,off:grip-beatOf(p.x),revision:looper.revision,moved:false});kick();return;
      }
      const reg=editable()?regionAt(p.x,p.y):null;
      // A part: select it, and drag what was pressed: an edge trims it, the loop grip repeats it, the strip (or anywhere
      // on an audio part, which has no notes to marquee) moves it. Rust's pressRegion owns the gesture.
      if(reg&&(reg.edge||reg.loop||reg.strip||reg.box.audio||(e.altKey&&!touch))){
        e.preventDefault();select({kind:'region',layer:reg.box.layer});
        if(!open()){shutAt(e,p);return;}
        const source=regionOf(reg.box.layer);
        const gesture:RegionGesture=reg.edge==='start'?'trimStart':reg.edge==='end'?'trimEnd':reg.loop?'loop':'move';
        if(!source||source.active===false||gesture==='move'&&!canMove())return;
        let limits:[number,number]|null=null;
        if(reg.edge){const {lo,hi}=trimLimits(source);limits=[Math.min(lo,source.start),Math.max(hi,source.end)];}
        const copy=gesture==='move'&&e.altKey&&!touch;
        if(copy&&!fn(looper,'regionDuplicate'))return;
        if(notes.pressRegion(source.layer,p.x,p.y,model.pixelsPerBeat,gesture,limits)){
          begin(e,{kind:'region',copy,free:free(!copy&&e.altKey)});
          canvas.style.cursor=copy?'copy':gesture==='move'?'grabbing':gesture==='loop'?LOOP_CURSOR:'ew-resize';
        }
        return;
      }
      if(touch){begin(e,{kind:'pan',x:p.x,x0:p.x,tap:true,...(roll?{y:p.y}:{})});return;}
      if(!editable())return;
      // A region's body or an empty lane: a click selects the region (or nothing), a drag is a marquee over notes (a
      // pass under way too: a marquee only selects).
      e.preventDefault();
      freshNotes(true);
      if(notes.beginMarquee(p.x,p.y,e.shiftKey&&selKind()==='notes'))begin(e,{kind:'marquee',region:reg?reg.box.layer:null});
    }
    // The loop has its own colour. Give just the song-end grip a neutral
    // highlight without scheduling extra frames for each pointer movement.
    let endHot=false;
    function setEndHot(on:boolean){if(endHot!==on){endHot=on;kick();}}
    function hover(p:Point,alt=false){
      const zone=cycleZone(p.x,p.y);
      setEndHot(zone==='length');
      let c='',title='';
      if(footSpace&&p.y>=H-FOOT){const b=footAt(p.x);if(b){c='pointer';title=b.title;}}
      if(canvas.title!==title)canvas.title=title;
      if(title||footSpace&&p.y>=H-FOOT){if(canvas.style.cursor!==c)canvas.style.cursor=c;return;}
      const over=!zone&&p.y>=RULER?boxes.find(b=>b.audio&&p.x>=b.x0&&p.x<=b.x2&&p.y>=b.y0&&p.y<=b.y1)?.layer??null:null;
      if(over!==hoverPart){hoverPart=over;kick();}
      const fade=editable()&&!alt?fadeAt(p.x,p.y):null;
      if(fade){canvas.title=fade.side?'Drag to fade out':'Drag to fade in';canvas.style.cursor='ew-resize';return;}
      if(zone==='length')canvas.title='Drag to set the song end · Undo to restore';
      else if(zone==='body'&&onLoop)canvas.title=`Click to turn the loop ${looper.loop?'off':'on'} · Drag to move it`;
      if(zone)c=zone==='body'?'grab':zone==='new'?'crosshair':'ew-resize';
      else if(p.y<RULER&&fn(looper,'locate'))c='pointer';
      else if(roll&&p.y>=roll.layout.bottom)c=roll.layout.velH&&p.y>=roll.layout.velTop&&open()?'ns-resize':'';
      else if(onDivider(p.y))c='row-resize';
      else if(badgeHit(p.x,p.y))c=badgeHit(p.x,p.y)!.live?'':'pointer';
      // A part says what a press would do: the loop grip loops, an edge trims, the strip (an audio part anywhere) moves
      // when the part can move; a note part's body only selects (or marquees), so it keeps the arrow.
      else if(open()){const h=noteAt(p.x,p.y);if(h)c=alt?'ns-resize':h.edge?'ew-resize':'move';else{const r=regionAt(p.x,p.y);
        if(r?.loop)c=LOOP_CURSOR;else if(r?.edge)c='ew-resize';else if(r&&(r.strip||r.box.audio||alt)&&canMove()){
          c=alt?'copy':'grab';canvas.title=r.strip||r.box.audio?'Drag to move · Option-drag to copy':'Option-drag to copy';
        }}}
      if(canvas.style.cursor!==c)canvas.style.cursor=c;
    }
    function onMove(e:PointerEvent){
      if(dead)return;
      const p=local(e);
      if(touches.has(e.pointerId))touches.set(e.pointerId,p);
      if(shut?.pointer===e.pointerId&&Math.hypot(p.x-shut.x,p.y-shut.y)>MOVED){shut=null;onMessage?.(PASS,true);}
      if(!drag){hover(p,e.altKey);return;}
      const d=drag;
      if(d.kind==='pinch'){if(touches.size===2){const [a,b]=[...touches.values()];zoomBy((d.zoom*(Math.hypot(a.x-b.x,a.y-b.y)||1)/d.dist)/model.zoom,d.mid);}return;}
      if(d.pointer!==e.pointerId)return;
      if(auto){auto.x=p.x;auto.y=p.y;auto.alt=e.altKey;}
      if(d.kind==='split'){const total=Math.max(1,H-footSpace+lanesMax-RULER-GAP);model.previewSplit((p.y+lanesY-RULER-GAP/2)/total);d.moved=true;kick();}
      else if(d.kind==='pan'){if(Math.abs(p.x-d.x0)>MOVED*2)d.tap=false;scrollBy(d.x-p.x);d.x=p.x;if(d.y!=null){rollScroll(d.y-p.y);d.y=p.y;}}
      else motionAt(d,p,e.altKey);
    }
    // A drag along time at a pointer (onMove, and the edge auto-scroll's frames: dragged). The gestures measure from
    // their press: the pointer goes to them where the press would see it (vx); the ruler's beat is the screen's.
    function motionAt(d:Drag,p:Point,alt:boolean){
      if(d.kind==='length'||d.kind==='cycle'){
        if(d.kind==='cycle'&&d.tap&&Math.hypot(p.x-d.tap.x,p.y-d.tap.y)>MOVED)d.tap=undefined;
        freshNotes();notes.observeRange(rangeInput());if(!notes.ranges.dragging){cancel();return;}
        notes.rangeMotion(vx(p.x),beatOf(p.x));kick();
      }
      else if(d.kind==='locate'){d.preview=locateTarget(p.x,alt);kick();}
      else if(d.kind==='region'){
        freshNotes();if(!notes.regions.dragging){cancel();return;}
        d.free=free(!d.copy&&alt);const t=laneAt(p.y);notes.regionMotion(vx(p.x),p.y,regionLane(t),d.free);kick();
      }
      else if(d.kind==='move'||d.kind==='resize'){
        freshNotes();if(!notes.state.dragging){cancel();return;}
        if(d.alt&&!altDecided(d,p,alt))return;
        notes.motion(vx(p.x),vy(p.y),free(alt));followAudition();kick();
      }
      else if(d.kind==='marquee')marqueeAt(p);
      else if(d.kind==='velocity')velocityMotion(d,p);
      else if(d.kind==='fade')fadeMotion(d,p);
    }
    function fadeMotion(d:Extract<Drag,{kind:'fade'}>,p:Point){
      const b=boxes.find(b=>b.layer===d.layer);if(!b){cancel();return;}
      const grip=beatOf(p.x)+d.off;
      d.beats=clamp(d.side?b.extent-grip:grip-b.start,0,b.end-b.start);
      d.moved=d.moved||Math.abs(d.beats-d.was)*model.pixelsPerBeat>MOVED;
      fadeDraft=d.moved?{layer:d.layer,side:d.side,beats:d.beats}:null;kick();
    }
    function onUp(e:PointerEvent){
      if(dead)return;
      touches.delete(e.pointerId);if(shut?.pointer===e.pointerId)shut=null;
      if(deferred&&deferred.down.pointerId===e.pointerId&&!deferred.up){
        const {pointerId,pointerType,button,clientX,clientY,shiftKey,altKey}=e;
        deferred.up={pointerId,pointerType,button,clientX,clientY,shiftKey,altKey,preventDefault(){}};return;
      }
      if(!drag)return;
      if(drag.kind==='pinch'){if(touches.size<2){drag=null;touches.clear();kick();}return;}
      if(drag.pointer!==e.pointerId)return;
      // A quick release can be ahead of the last move. Recheck the recording
      // gate, snap modifier and scroll position at the actual release.
      if(drag.kind==='locate')drag.preview=locateTarget(local(e).x,e.altKey);
      if(drag.kind==='marquee')marqueeAt(local(e));
      if(drag.kind==='velocity')velocityMotion(drag,local(e));
      if(drag.kind==='fade')fadeMotion(drag,local(e));
      if(!drag)return;
      if(drag.kind==='move'||drag.kind==='resize'){const p=local(e);freshNotes();if(!dead&&notes.state.dragging&&(!drag.alt||altDecided(drag,p,e.altKey)))notes.motion(vx(p.x),vy(p.y),free(e.altKey));}
      if(drag&&drag.kind==='region'){const p=local(e),t=laneAt(p.y);freshNotes();if(!dead&&notes.regions.dragging)notes.regionMotion(vx(p.x),p.y,regionLane(t),free(!drag.copy&&e.altKey));}
      if(!dead)end();
    }
    // ⌥ from a note's body: once the pointer has travelled VELOCITY_TRAVEL px, clearly vertical (and ⌥ still held) turns
    // the press into a velocity drag from where it began; anything else stays the free move. False: not yet.
    function altDecided(d:Extract<Drag,{kind:'move'|'resize'}>,p:Point,alt:boolean){
      const a=d.alt!,dx=Math.abs(p.x-a.x),dy=Math.abs(p.y-a.y);
      if(Math.hypot(dx,dy)<VELOCITY_TRAVEL)return false;
      d.alt=undefined;
      if(alt&&dy>=2*dx){
        notes.cancel();
        if(!notes.press(a.id,a.x,a.y,model.pixelsPerBeat,a.row,false,false,true)){cancel();return false;}
        observedSelection();
      }
      return true;
    }
    // The lane a dragged part may land in: one of its own kind (an audio part never lands on a MIDI track, nor notes on
    // an audio one), and only a lane the song shows (a track it uses: never one past its count); null keeps it where it is.
    function regionLane(t:number){
      if(!isLane(t))return null;
      const from=notes.regions.preview?.track;
      return audio&&from!=null&&audioLane(t)!==audioLane(from)?null:t;
    }
    function onCancel(e:PointerEvent){touches.delete(e.pointerId);shut=null;if(deferred?.down.pointerId===e.pointerId)deferred=null;if(drag&&(drag.kind==='pinch'||drag.pointer===e.pointerId))cancel();}
    function onLost(e:PointerEvent){
      if(deferred?.down.pointerId===e.pointerId&&!deferred.up)deferred=null; // gone from us while held: nothing to replay
      if(drag&&drag.kind!=='pinch'&&drag.pointer===e.pointerId){
        // A replayed press's drag whose button is still down keeps going: it takes the pointer back, once.
        if(drag===replayed&&(e.buttons&1)&&canvas.isConnected){replayed=null;try{canvas.setPointerCapture(e.pointerId);return;}catch(_){}}
        cancel();
      }
    }
    // Double-click: on the divider, even lanes; on an empty lane, a new note at the grid step under the pointer, on the
    // row's pitch.
    function onDouble(e:MouseEvent){
      if(!active)return;
      const p=local(e);
      if(onDivider(p.y)){setSplit(.5);return;}
      if(!editable()||!fn(looper,'addNote')||e.altKey&&regionAt(p.x,p.y))return;
      const t=laneAt(p.y);if(t<0||audioLane(t)||noteAt(p.x,p.y)||badgeHit(p.x,p.y))return;
      const r=regionAt(p.x,p.y);if(r&&r.strip||r&&r.edge)return;
      if(!open()){onMessage?.(PASS,true);return;}
      const beat=beatOf(p.x),midi=pitchAt(t,p.y),grid=snapStep||Edit.grid(looper,t);
      if(looper.commitTimeline){
        // The native host: the shared edit model plans the note (its grid step, inside the song) against a looper that
        // only records the call, and it goes to the engine as one placement: one note, one undo step, and its receipt
        // selects it.
        if(committing())return;
        type Planned={beat:number;midi:number;duration:number;velocity:number};
        const planned:{note:Planned|null}={note:null};
        const plan:TimelineLooper=Object.assign(Object.create(looper) as TimelineLooper,{addNote:(_t:number,n:Planned)=>{planned.note=n;return null;}});
        Edit.add(plan,t,beat,midi,grid);
        const n=planned.note;
        if(n)applyEditorAction({kind:'place',track:t,at:n.beat,notes:[{beat:0,midi:n.midi,duration:n.duration,velocity:n.velocity}],initializeLength:null},looper.revision??notes.state.revision);
        return;
      }
      const id=Edit.add(looper,t,beat,midi,grid);
      if(id!=null)setSelection([id]);
    }
    const leaveEnd=()=>{setEndHot(false);if(hoverPart!=null){hoverPart=null;kick();}};
    const onBlur=()=>{leaveEnd();if(deferred&&!deferred.up)deferred=null;cancel();};
    // A right-click on a lane: the part under it is selected (as a click on it selects it), then the band opens its Menu
    // there (onContext). Not during a drag, nor on the ruler, the divider or the foot.
    const onContextMenu=(e:MouseEvent)=>{
      if(dead||!active||!onContext||drag)return;
      const p=local(e);
      // On the ruler: the Menu of its range (sections of the song).
      if(p.y<RULER){if(looper.commitTimeline){e.preventDefault();onContext({ruler:true,track:0,layer:null,group:null,x:e.clientX,y:e.clientY});}return;}
      if(onDivider(p.y)||(footSpace&&p.y>=H-FOOT))return;
      if(roll&&p.y>=roll.layout.bottom){e.preventDefault();return;}
      const t=laneAt(p.y);if(t<0)return;
      e.preventDefault();
      const reg=regionAt(p.x,p.y),source=reg?regionOf(reg.box.layer):null;
      // On a note: it joins the Menu's subject as a click would make it, kept with the selection it is already in (so a
      // right-click on one of several selected notes acts on them all); the Menu then offers its velocity.
      const hit=editable()?noteAt(p.x,p.y):null,id=hit?.n.id;
      if(id!=null){freshNotes(true);if(!sel.has(id))setSelection([id]);}
      else if(source&&editable())select({kind:'region',layer:source.layer});
      onContext({track:t,layer:source?source.layer:null,group:source?.group??null,x:e.clientX,y:e.clientY,...(id!=null?{notes:true}:{})});
    };
    // Safari's trackpad pinch arrives as gesture events.
    let gz=1;
    const onGesture=(e:GestureLike)=>{if(dead)return;e.preventDefault();if(e.type==='gesturestart')gz=1;else{zoomBy(e.scale/gz);gz=e.scale;}};
    listeners=[[canvas,'wheel',onWheel,{passive:false}],[canvas,'pointerdown',onDown],[canvas,'pointermove',onMove],[canvas,'pointerup',onUp],
      [canvas,'pointerleave',leaveEnd],[canvas,'pointercancel',onCancel],[canvas,'lostpointercapture',onLost],[canvas,'dblclick',onDouble],[canvas,'contextmenu',onContextMenu],[canvas,'gesturestart',onGesture],
      [canvas,'gesturechange',onGesture],[root,'blur',onBlur]];
    canvas.style.touchAction='none';
    for(const [target,type,f,o] of listeners)target.addEventListener(type,f as EventListener,o);

    // ===== One track close up (see the header; its arithmetic is note-roll.ts).
    // The part it opens on: the one asked for, else the one holding selected notes, else the one the playhead is in,
    // else the first.
    function rollPart(track:number,layer:number|null){
      const parts=(looper.regions()||[]).filter(r=>lane(r.track)===track&&r.active!==false).sort((a,b)=>a.start-b.start),play=where().play;
      const chosen=selected().find(n=>lane(n.track)===track)?.layer;
      return parts.find(r=>r.layer===layer)??parts.find(r=>r.layer===chosen)??parts.find(r=>play>=r.start&&play<(r.loopEnd??r.end))??parts[0]??null;
    }
    // The view moved for the close-up or back from it, leaving Follow as it was.
    function moveView(zoom:number,beat:number,paused:boolean){
      if(!W)return;
      const w=where();let end=w.L;for(const r of looper.regions()||[])end=Math.max(end,+r.end||0,+(r.loopEnd??0)||0);
      placeView(zoom,beat,w.L,w.play,w.running,end);
      if(!paused){const follow=model.follow;model.setFollow(!follow);model.setFollow(follow);}
    }
    function openRoll(track:number,layer:number|null=null):boolean{
      if(dead||!isLane(track)||audioLane(track)||volumeHeight)return false;
      if(roll?.track===track)return true;
      closeRoll();cancel();freshNotes();
      const before=selection(),on=rollPart(track,layer??(before.kind==='region'?before.layer:null));
      const saved={zoom:model.zoom,scroll:model.scroll,paused:!!model.snapshot()[3],selection:before};
      // What the close-up cannot show is let go (closing gives it back).
      if(before.kind==='notes')setSelection(before.ids.filter(id=>lane(byId.get(id)!.track)===track));
      else if(before.kind)select(null);
      roll={track,scroll:0,viewH:0,layout:rollLayout(H,RULER),center:{layer:on?.layer??null},reveal:false,key:null,saved};
      canvas.style.cursor='';if(active)draw();kick();
      return true;
    }
    function closeRoll(back:'all'|'view'|'nothing'='all'):boolean{
      const r=roll;if(!r)return false;
      cancel(false);audition.stop();
      roll=null;velPaint=null;stemCount=0;stems.length=0;toldRoll='';
      laneGeo[r.track]=null;lanes[r.track].length=0;
      if(back!=='nothing')moveView(r.saved.zoom,r.saved.scroll,r.saved.paused);
      if(back==='all')select(r.saved.selection.kind?r.saved.selection:null);
      else if(back==='view')select(null);
      onRoll?.(null);keptLane=-1;kick();
      return true;
    }
    // Each draw: the close-up laid out for the canvas, its rows kept about their middle as the band grows; on the first,
    // centred on its part's notes, and the view brought to that part.
    function layRoll(R:Roll,regs:ReturnType<typeof regions>,at:{length:number;play:number;running:boolean;end:number}){
      R.layout=rollLayout(H,RULER);
      const viewH=Math.max(0,R.layout.bottom-RULER);
      if(R.center){
        const layer=R.center.layer,all=sorted[R.track],mine=all.filter(n=>n.layer===layer);
        const pitches=(mine.length?mine:all).map(n=>n.midi);
        // Rows as tall as usual, shorter (never under the least) when that shows the whole part; a height set by hand stays.
        if(!rowsByHand&&pitches.length)rowH=rowHeight(Math.min(ROLL.ROW,Math.floor(viewH/(Math.max(...pitches)-Math.min(...pitches)+1))));
        R.scroll=pitchCenter(pitches,rowH,viewH);
        const g=regs.find(r=>r.layer===layer);
        if(g&&!(at.running&&model.follow)){
          const view=(W-4)/model.pixelsPerBeat,len=g.end-g.start;
          moveView(model.zoom,Math.max(0,len<view?g.start-(view-len)/2:g.start),R.saved.paused);
        }
        R.center=null;
      }else if(R.viewH&&viewH!==R.viewH)R.scroll+=(R.viewH-viewH)/2;
      R.viewH=viewH;
      // A nudged pitch stays in view.
      if(R.reveal&&!committing()){
        R.reveal=false;const picked=selected();
        if(picked.length)R.scroll=pitchReveal(R.scroll,rowH,viewH,Math.min(...picked.map(n=>n.midi)),Math.max(...picked.map(n=>n.midi)));
      }
      R.scroll=pitchClamp(R.scroll,rowH,viewH);
    }
    function rollRows(R:Roll):Rows{
      const rows=Array.from({length:128},(_,m)=>m),h=rowH;
      return {rp:h,rows,yOf:m=>RULER+pitchTop(m,h,R.scroll)};
    }
    // The bed: white and black rows, lines where two white keys meet, the time grid, quiet outside the track's parts,
    // and a strip of the track's ink over each part.
    function paintRollBed(R:Roll,r:Rows,regs:ReturnType<typeof regions>,grid:[number,number][],b0:number,b1:number,L:number){
      const bottom=R.layout.bottom,h=bottom-RULER,lightText=tone.text[0]+tone.text[1]+tone.text[2]>tone.casing[0]+tone.casing[1]+tone.casing[2];
      const px=(v:number)=>Math.round(v*dpr)/dpr;
      for(let m=127;m>=0;m--){
        const y=px(r.yOf(m)),y1=px(r.yOf(m)+r.rp);if(y1<RULER||y>bottom)continue;
        // Lighten the white keys' rows, or darken the black keys': whichever way the case is worn.
        if(lightText?!SHARP[m%12]:SHARP[m%12]){ctx.fillStyle=css(tone.text,lightText?.05:.075);ctx.fillRect(0,y,W,y1-y);}
        if(m%12===0||m%12===5){ctx.fillStyle=css(tone.text,m%12===0?.2:.09);ctx.fillRect(0,y1-1,W,1);}
      }
      for(const [x,k] of grid){ctx.fillStyle=tone.grid(k);ctx.fillRect(x,RULER,1,h);}
      const parts=regs.filter(g=>g.track===R.track).map(g=>({start:g.start,end:g.loopEnd??g.end,own:g.end}));
      ctx.fillStyle=css(tone.casing,.55);
      for(const [a,b] of quietSpans(parts,Math.max(0,b0),b1))ctx.fillRect(px(xOf(a)),RULER,px(xOf(b))-px(xOf(a)),h);
      if(L>0&&xOf(L)<W){ctx.fillStyle=css(tone.casing,.35);ctx.fillRect(px(xOf(L)),RULER,W,h);}
      for(const p of parts){
        const x0=px(xOf(p.start)),x1=px(xOf(p.end));if(x1<0||x0>W)continue;
        ctx.fillStyle=css(tracks[R.track].bg,.45);ctx.fillRect(x0,RULER,1,h);ctx.fillRect(x1-1,RULER,1,h);
        ctx.fillStyle=css(tracks[R.track].bg);ctx.fillRect(x0,RULER,Math.max(2,px(xOf(p.own))-x0-1),3);
        if(p.end>p.own){ctx.fillStyle=css(tracks[R.track].bg,.45);ctx.fillRect(px(xOf(p.own)),RULER,x1-px(xOf(p.own)),3);}
      }
    }
    function addStem(n:TimelineNote,beat:number,x:number,lit:boolean){
      const s=stems[stemCount]??={id:null,beat:0,x:0,velocity:0,selected:false,lit:false,faded:false};
      stemCount++;
      s.id=n.id!=null&&!n.open&&!n.draft&&!n.repeat?n.id:null;s.beat=beat;s.x=x+1;s.velocity=clamp(velocityOf(n),0,1);
      s.selected=s.id!=null&&sel.has(s.id);s.lit=lit;s.faded=!!n.repeat;
    }
    function paintRollVelocity(R:Roll,regs:ReturnType<typeof regions>,grid:[number,number][],b0:number,b1:number){
      stems.length=stemCount;bars=velocityBars();
      const l=R.layout;
      if(l.velH){
        const px=(v:number)=>Math.round(v*dpr)/dpr,k=tracks[R.track];
        ctx.save();rrect(0,l.velTop,W,l.velH,6);ctx.clip();
        ctx.fillStyle=css(tone.lane);ctx.fillRect(0,l.velTop,W,l.velH);
        for(const [x,n] of grid){ctx.fillStyle=tone.grid(n);ctx.fillRect(x,l.velTop,1,l.velH);}
        ctx.fillStyle=css(tone.casing,.55);
        for(const [a,b] of quietSpans(regs.filter(g=>g.track===R.track).map(g=>({start:g.start,end:g.loopEnd??g.end})),Math.max(0,b0),b1))ctx.fillRect(px(xOf(a)),l.velTop,px(xOf(b))-px(xOf(a)),l.velH);
        drawStems(ctx,bars,l,{bg:css(k.bg),lit:css(k.pop),ring:css(k.ring)});
        // While stems are dragged: the value under the pointer.
        const d=drag;
        if(d?.kind==='velocity'&&d.moved){
          const s=bars.find(q=>q.id===d.anchor),value=s?Math.round(s.velocity*127):null;
          if(value!=null&&s){const label='velocity '+value,f=`500 12px ${tone.font}`,tw=width(f,label),lx=clamp(s.x+9,4,W-tw-10),ly=clamp(stemTop(s.velocity,l)-8,l.velTop+1,l.velTop+l.velH-17);
            ctx.fillStyle=css(tone.casing,.85);rrect(lx-4,ly,tw+8,16,4);ctx.fill();ctx.font=f;ctx.fillStyle=css(tone.mark);ctx.fillText(label,lx,ly+12);}
        }
        ctx.restore();
      }
      // The rows' place among all the pitches, as scrolled lanes show theirs.
      const h=l.bottom-RULER,all=128*rowH;
      if(all>h&&h>0){const th=Math.max(16,h*h/all),ty=RULER+(h-th)*R.scroll/(all-h);ctx.fillStyle=css(tone.faint,.8);ctx.fillRect(W-2,ty,2,th);}
    }
    function tellRoll(R:Roll){
      if(!onRoll)return;
      const k=named[R.track],frame:RollFrame={...R.layout,track:R.track,rowH,scroll:R.scroll,ink:k.bg,inkText:k.fg,pressed:R.key,sounding:[...rollSounding].sort((a,b)=>a-b)};
      const key=Object.values(frame).join();
      if(key!==toldRoll){toldRoll=key;onRoll(frame);}
    }
    // How far the rows have scrolled since the drag's press: the gestures measure from the press (vy, as vx).
    function pitchTravel(){return roll&&auto?roll.scroll-auto.pitch:0;}
    function vy(y:number){return y+pitchTravel();}
    function setPitch(v:number){
      const R=roll;if(!R)return false;
      const next=pitchClamp(v,rowH,R.viewH);if(Math.abs(next-R.scroll)<.01)return false;
      R.scroll=next;kick();return true;
    }
    function rollScroll(dy:number){
      if(dead||!roll)return;
      if(setPitch(roll.scroll+dy)&&drag&&auto&&(drag.kind==='move'||drag.kind==='marquee'))dragged();
    }
    function zoomRows(factor:number,y:number){
      const R=roll;if(dead||!R||!(factor>0))return;
      const next=rowHeight(rowH*factor);if(next===rowH)return;
      if(drag&&(drag.kind==='move'||drag.kind==='resize'||drag.kind==='marquee'))cancel();
      R.scroll=pitchZoom(R.scroll,rowH,next,clamp(y-RULER,0,R.viewH),R.viewH);rowH=next;rowsByHand=true;kick();
    }
    // Up and down scrolls the pitches, sideways (or ⇧) the time as in the lanes; ⌥ changes the row height.
    function rollWheel(e:WheelEvent,y:number,unit:number){
      e.preventDefault();
      if(e.altKey){zoomRows(Math.exp(-(e.deltaY||e.deltaX)*unit*.01),y);return;}
      let dx=e.deltaX,dy=e.deltaY;
      if(e.shiftKey||y<RULER){dx=dx||dy;dy=0;}
      if(dy)rollScroll(dy*unit);
      if(dx)scrollBy(dx*unit);
    }
    // A note carried, or a marquee drawn, towards the top or bottom of the rows and into its edge scrolls the pitches.
    // (A note pressed at the edge and taken the other way does not.)
    function rollEdgeScroll(dt:number){
      const a=auto,d=drag,R=roll;
      if(!R||!a||!(d?.kind==='move'&&notes.state.moved||d?.kind==='marquee'&&notes.state.marquee?.moved))return;
      const l=R.layout,depth=a.y<l.top+LANE_EDGE?a.y-(l.top+LANE_EDGE):a.y>l.bottom-LANE_EDGE?a.y-(l.bottom-LANE_EDGE):0;
      if(depth&&(a.y-a.from)*depth>0&&setPitch(R.scroll+Math.sign(depth)*(AUTO_SLOW+200*Math.min(AUTO_DEEP,Math.abs(depth)/LANE_EDGE))*dt))dragged();
    }
    // Notes struck by hand as one chord land a few ms apart: up to 35 ms from one to the next, 90 in all.
    function velocityBars(){const ms=tempo()/60000;return chordBars(stems,35*ms,90*ms,sel.size>0);}
    function pressVelocity(e:PointerEvent,p:Point){
      if(!editable())return;
      freshNotes(true);
      const hit=pickStem(bars,p.x,p.y,roll!.layout)as Bar|null,id=hit?.id??null;
      if(hit&&!hit.selected)setSelection(hit.ids);
      if(!open()){shutAt(e,p);kick();return;}
      const from=new Map(hit?selected().map(n=>[n.id,n.velocity]):[]),chord=!!hit&&[...from.keys()].every(q=>hit.ids.includes(q));
      velPaint=null;
      begin(e,{kind:'velocity',press:p,anchor:id,from,chord,sweep:!hit,beat:beatOf(p.x),revision:looper.revision,moved:false});kick();
    }
    function velocityMotion(d:Extract<Drag,{kind:'velocity'}>,p:Point){
      if(!roll||!d.moved&&Math.hypot(p.x-d.press.x,p.y-d.press.y)<MOVED)return;
      if(!d.moved){
        d.moved=true;
        if(d.chord&&Math.abs(p.x-d.press.x)>Math.abs(p.y-d.press.y))d.sweep=true;
        if(d.sweep){if(sel.size)setSelection([]);bars=velocityBars();d.anchor=null;}
      }
      const value=velocityAt(p.y,roll.layout),beat=beatOf(p.x);
      if(!d.sweep)velPaint=d.chord?chordVelocity(d.from,value):groupVelocity(d.from,d.anchor!,value);
      else{
        const paint=velPaint??=new Map<number,number>();
        const set=(b:Bar)=>{for(const [id,v] of chordVelocity(new Map(b.ids.map(id=>[id,byId.get(id)?.velocity??b.velocity])),value))paint.set(id,v);d.anchor=b.id;};
        const crossed=new Set(crossedStems(bars,d.beat,beat));
        for(const b of bars)if(b.id!=null&&crossed.has(b.id))set(b);
        const at=pickStem(bars,p.x,p.y,roll.layout)as Bar|null;
        if(at)set(at);
      }
      d.beat=beat;kick();
    }
    // One edit, one undo step, through the velocity commands' own path.
    function commitVelocity(revision:number|undefined){
      freshNotes(true);
      const edits=[...velPaint??[]].filter(([id,v])=>{const n=byId.get(id);return n&&Math.abs(n.velocity-v)>1e-9;}).map(([id,velocity])=>({id,velocity}));
      if(!edits.length||!open()){velPaint=null;return;}
      try{applyEditorAction({kind:'edit',edits},revision??notes.state.revision);}
      finally{if(!dead&&!looper.commitTimeline){notes.settle();velPaint=null;}}
    }

    function setActive(on:boolean){
      on=!!on;if(dead||on===active)return;active=on;
      if(on){readTokens();if(dead)return;resize();if(dead)return;lastFrame=0;model.activate();kick();}
      else{leaveEnd();cancel();if(raf)cancelAnimationFrame(raf);raf=0;tellVelocity();}
    }
    ro=typeof ResizeObserver==='function'?new ResizeObserver(()=>resize()):null;
    if(ro)ro.observe(host);
    resize();
    return {
      setVolumeRows(height,offset){
        if(volumeHeight===height&&volumeOffset===offset)return;
        volumeHeight=height;volumeOffset=offset;kick();
      },
      openRoll,closeRoll:()=>closeRoll(),get rollTrack(){return roll?.track??null;},rollScroll,rollRows:zoomRows,
      rollKey(midi){
        if(dead||!roll)return;
        roll.key=midi;kick();
        if(midi==null)audition.release();
        else if(audition.held)audition.pitch(midi);
        else{auditionArmed=looper.armed;audition.press(roll.track,midi,.8);}
      },
      rollStems(){
        const R=roll,r=canvas.getBoundingClientRect();if(!R||!R.layout.velH)return [];
        return stems.filter(s=>s.id!=null&&s.x>=0&&s.x<=W).map(s=>({id:s.id!,x:r.left+s.x,y:r.top+stemTop(s.velocity,R.layout),velocity:Math.round(s.velocity*127),selected:s.selected}));
      },
      setActive,resize,setSongView,scrollBy,zoomBy,zoomTo,zoomFit,setFollow,setSplit,select,selection,run:(name,menuTrack)=>run(name,menuTrack),can,refusal,cancel,
      // Snap to grid, the view's own preference (the band remembers it: onSnap).
      setSnap(on){on=!!on;if(dead||on===snap)return;snap=on;kick();onSnap?.(snap);},
      get snap(){return snap;},
      // The snap grid chosen over the zoom's (the band remembers it: onSnapStep).
      setSnapStep(value){const next=snapStepOf(value);if(dead||next===snapStep)return;snapStep=next;kick();onSnapStep?.(snapStep);},
      get snapStep(){return snapStep;},
      // The beat under canvas x, as the pointer gestures read it.
      beatAt(x){return beatOf(+x);},
      get auditioning(){return audition.sounding;},
      // Keeps the ruler's right px clear (the band's tools sit there).
      setRulerInset(px){px=Math.max(0,+px||0);if(px!==inset){inset=px;kick();}},
      setFoot(f){if(dead||f===foot)return;foot=f;kick();},
      get footSpace(){return footSpace;},
      get lanes(){return lanesView();},scrollLanes,
      revealLane(t){const old=lanesY;revealLane(t);if(old!==lanesY)kick();},
      get zoom(){return model.zoom;},get follow(){return model.follow;},get split(){return userSplit;},
      get zoomRange(){return {min:Math.min(model.zoomMin,ZOOM_MAX),max:ZOOM_MAX};},
      get ring(){return ringHex;},
      // The track inks in use (the deal's pairs), as css: [{bg, fg}, {bg, fg}] (the band's headers wear them).
      trackInks(){return named.map(i=>({...i}));},
      // What is under a point in the host (CSS px from its top left), as of the last frame:
      // {track, note} on a committed note (the looper's own object), {track, region: layer, strip, loop} on a region,
      // {track} in a lane, {ruler: true, beat, cycle} on the ruler, {divider: true}, null elsewhere.
      hit(x,y){
        if(!geo||x<0||y<0||x>W||y>H)return null;
        const stop=cancels.find(c=>x>=c.x&&x<=c.x+c.w&&y>=c.y&&y<=c.y+c.h);
        if(stop)return {cancel:stop.id};
        if(footSpace&&y>=H-FOOT)return {foot:footAt(x)};
        if(y<RULER)return {ruler:true,beat:beatOf(x),cycle:cycleZone(x,y)};
        if(onDivider(y))return {divider:true};
        const track=laneAt(y);if(track<0)return null;
        const list=lanes[track];
        for(let i=list.length-1;i>=0;i--){const e=list[i];if(e.note&&x>=e.x&&x<=e.x+e.w&&y>=e.y&&y<=e.y+e.h)return {track,note:e.note};}
        const r=regionAt(x,y);if(r)return {track,region:r.box.layer,strip:r.strip,loop:!!r.loop,...(r.edge?{edge:r.edge}:{}),x0:r.box.x0,x1:r.box.x1,x2:r.box.x2,y0:r.box.y0,y1:r.box.y1};
        return {track};
      },
      dropFiles(next){
        if(dead)return null;
        const was=held;held=null;
        // Only over the lanes themselves: a menu or a sheet above them is not them.
        if(next&&active&&document.elementFromPoint(next.x,next.y)===canvas){const p=local({clientX:next.x,clientY:next.y} as MouseEvent);held={x:p.x,y:p.y,alt:next.alt,name:next.name,count:next.count};}
        const land=landing();
        if(!land)held=null;
        if(held||was)kick();
        return land&&{lane:land.hover>=0?land.hover:null,at:land.at};
      },
      velocity(){return active?velocityReading():null;},
      section(op){
        const range=looper.cycle;
        if(!looper.commitTimeline)return 'Sections cannot be edited here.';
        if(!looper.length)return 'There is nothing to edit yet.';
        if(op==='delete'&&(!range||range.start<=1e-6&&range.end>=looper.length-1e-6))return 'Set a range on the ruler first.';
        if(!open())return 'Finish recording first.';
        freshNotes(true);
        applyEditorAction({kind:'section',op});return null;
      },
      audioPart(){
        const chosen=selection();if(chosen.kind!=='region')return null;
        const part=(looper.regions()||[]).find(r=>r.layer===chosen.layer&&r.active!==false),clip=part?.audio;
        if(!part||!clip||!canShape())return null;
        const [fadeIn,fadeOut]=fadeLengths(clip,part.start,part.end);
        const b=boxes.find(b=>b.layer===part.layer);
        return {layer:part.layer,gain:clip.gain||0,fadeIn,fadeOut,length:part.end-part.start,
          rect:b?clientRect({x:Math.max(0,b.x0),y:b.y0,w:Math.max(1,Math.min(W,b.x1)-Math.max(0,b.x0)),h:b.y1-b.y0}):null};
      },
      noteRect(id){const e=drawnNotes(new Set([id]))[0];return e?clientRect(e):null;},
      selectionRect(){
        const list=drawnNotes(sel);if(!list.length)return null;
        const rs=list.map(clientRect);
        return {left:Math.min(...rs.map(r=>r.left)),top:Math.min(...rs.map(r=>r.top)),right:Math.max(...rs.map(r=>r.right)),bottom:Math.max(...rs.map(r=>r.bottom))};
      },
      rows(track){
        const g=isLane(track)?laneGeo[track]:null;if(!g||!g.r)return null;
        const r=g.r,used=pitches(track),c=cur[track];
        return {pitches:[...r.rows].sort((a,b)=>b-a),height:r.rp,edit:!!c&&!c.used&&c.edit,octaves:used.length>1&&used[used.length-1]-used[0]>=12,y:m=>r.yOf(m)+r.rp/2};
      },
      refresh(){
        if(dead)return;syncLanes();
        // A publish: a pass that began, or another track armed, ends the preview (note-audition.ts observe).
        if(audition.sounding&&looper.armed!==auditionArmed)audition.stop();else audition.observe();
        if(!active)return;if(!tone)readTokens();kick();
      },
      destroy(){
        if(dead)return;dead=true;active=false;
        let first:unknown,failed=false;
        const attempt=(f:()=>void)=>{try{f();}catch(error){if(!failed){first=error;failed=true;}}};
        attempt(unfollow);attempt(()=>cancel());attempt(()=>audition.dispose());attempt(()=>{if(raf)cancelAnimationFrame(raf);});raf=0;
        attempt(()=>ro?.disconnect());attempt(()=>motion.removeEventListener('change',onMotion));
        for(const[target,type,f,o]of listeners)attempt(()=>target.removeEventListener(type,f as EventListener,o));
        attempt(()=>canvas.remove());attempt(()=>host.classList.remove('note-timeline'));attempt(()=>model.dispose());attempt(()=>notes.dispose());
        if(failed)throw first;
      }
    };
    } catch(error) {
      dead=true;active=false;
      // Construction failure retires the new native owner and every host
      // resource acquired by this factory; cleanup never replaces first error.
      const attempt=(f:()=>void)=>{try{f();}catch{}};
      attempt(()=>{if(raf)cancelAnimationFrame(raf);});attempt(()=>ro?.disconnect());
      attempt(()=>removeMotion());attempt(unfollow);
      for(const[target,type,f,o]of listeners)attempt(()=>target.removeEventListener(type,f as EventListener,o));
      attempt(()=>canvas.remove());attempt(()=>host.classList.remove('note-timeline'));attempt(()=>viewport?.dispose());attempt(()=>noteOwner?.dispose());
      throw error;
    }
  }
  return {create,freeDrag,Edit,SNAP_GRIDS,RULER,GAP,ZOOM:{min:ZOOM_MIN,max:ZOOM_MAX},SPLIT:{min:SPLIT_MIN,max:SPLIT_MAX}};
})(globalThis);
