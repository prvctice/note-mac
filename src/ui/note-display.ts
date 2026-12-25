/* NoteDisplay — the instrument's readout: a flat offblack screen with a dot-matrix face printed
   in NOTE's poster inks (NoteDisplay, an ES module). The face is drawn on a canvas from bitmaps
   defined here; it is the one place that is not Helvetica. Flat by design: no glow, bevel, gradient, tile or box. Styles: note-display.css.

   The Display shows information, and each part of it is a way in: the
   host lays real buttons over zones() and the face only prints, never takes the pointer.

   Parts, left to right, with a faint dot column between them:
     about      the NOTE mark, sampled from assets/note-logo.svg's geometry, white
     scene      "visual" over the scene name (the same shape as sound)
     sound      "sound" over the instrument's name
     time       the time code, m:ss.t, the one big figure (the looper's position; the host sets it); on the narrowest
                phones "time" over it in the small figures, as the other parts
     tempo      "bpm" over the tempo, then "key" (or "note", the sounding note) over its value: one
                group, so the key shows whenever the tempo does
     click      the metronome, drawn in dots: a tapered body and a pendulum from a pivot near its base.
                Off: dim and still, the arm upright. On: lit (body white, arm and weight in the deal's metronome ink), the arm
                swinging ±25° with the click, at its extreme on each beat (reduced motion: upright, the
                weight flipping ink on each beat)
     transport  three flat key caps, each its own zone: rec (○, ● solid vermilion while recording, a
                vermilion ring while armed), play (▶, ■ while running) and loop (↻, the deal's loop ink when on)

   Motion is one system (ANIMATORS, NoteDisplay.animators): each moving part (record, play, loop, mark,
   metronome, and the rail icons) is a pure function of time, state and the output level that returns a dot
   frame on the part's grid, so more modes can join later. One frame loop runs it all, the face's fades and
   the host's per-frame work included, only while something moves; reduced motion keeps every part static.
     record     recording: solid vermilion, a darker dot going round its edge once a bar
     play       running (■): a soft band of darker dots sweeps it once a beat
     loop       on and running: the ring turns once per loop cycle, its head leading
     mark       a library of sequences (LOGO: disassemble, notes, shapes, rain, pulse, sparkle): one at random
                on hover, one every 20–40 s at rest (never while recording), a pulse now and then on a
                downbeat while the music plays; between them it breathes with the output (its centre
                brightens with the level). Always in its own white: motion, shape and rhythm, no colour
     metronome  the pendulum (above)
     caps       a cap whose glyph changes presses in: its dots fill from the centre over 200 ms
     hover      every part, cap and rail icon has its own short animation under the pointer (not touch,
                not focus), HOVER_MS each way, still at both ends: visual ripples, sound bounces like a
                wave, the time code's digits roll, bpm pulses and the key wobbles, the metronome swings once,
                ● draws in clockwise, ▶ streams right, ↻ turns once, the mark plays a sequence; the icons:
                the Mixer's faders slide, Tracks' regions slide, Library's takes drop in, the keys press in turn, and
                the Display's parts come back to the rail: sound's wave travels, the tempo's note ticks twice, the click swings;
                the band's: mute's cross blinks, solo's cups close in, quantize's arrows push onto the line, the
                options' dots hop, the count-in's arm swings, Follow's arrow pushes on, the zoom lens circles
     selected   a lit cap's glyph prints in its ink (record's vermilion, loop's, the deal's on ink for the rail
                icons and an open ● menu) on a face of that ink (NoteDeal.face); the part whose panel is open,
                and the metronome while on, sit on a plate of their ink. Flat, no glow.

   NoteDisplay.create(host, {deal, motion, grid, reserve, clock, onFrame, level}) -> display
     Appends the window (span.note-display > canvas) to `host`; the canvas never takes the
     pointer. The window fills the host's width; its height (44–64px) sets the dot pitch.
     deal: a deal's id or index (NoteDeal.DEALS) to print in; default: this page's (NoteDeal.current). motion: false draws every
     change at once (prefers-reduced-motion does the same). grid: the unlit matrix behind glyphs,
     'none' (default), 'cells' or 'figures'. reserve: {scene: [names], look: [names], sound:
     [names]}, the longest of each sets its part's width, so a change never moves the parts.
     clock(): the host's clocks, read every frame: {click, beat, length, meter, live} (the metronome's
     beats, the tracks' beat and loop length in beats, beats per bar; live: the host's time is moving,
     which keeps frames running). onFrame(t): the host's own per-frame work, run inside the loop.
     level(): the output level 0–1, polled four times a second at rest and ~30 fps while it sounds.
   display.set({scene, look, sound, time, bpm, key, note, chord, reading, click, recording, playing, armed, loop,
                canPlay, hover, press, open})
     Any subset. Values fade in dot by dot; a new scene sweeps in column by column. A non-empty
     note ("Am7", "C E G") takes the key's place, labelled "note"; '' gives the key back. A chord the chord player sounds
     (its names, longest first, joined by STATUS_SEP) takes it in turn, labelled "chord", in the longest name that fits;
     the time code always stays the time. A reading (the selected
     notes' velocity: forms 'velocity\n96' joined by STATUS_SEP, longest first) takes the key's place while no note
     sounds, in the longest form that fits; where the tempo part does not show (a narrow window), the time code's place
     instead, as a status does (a status outranks it there). time: in
     seconds, printed m:ss.t. hover, press, open: a part's or a cap's id or null. At rest every
     part prints at full ink; the hovered or open part lifts its quiet labels (and a cap its quiet
     glyph), the pressed one dims to PRESS. Nothing else marks them: no tile, block or box.
   display.deal             the id of the deal it prints in (also el.dataset.deal).
   display.wake()           a frame now (the host's clocks started moving); frames go on while anything moves.
   display.playLogo(name)   plays a logo sequence by name (LOGO), or one at random from a list.
   display.icon(button, name, {on, watch, value, reserve})   draws a button as one of the face's caps with an
                            ICON glyph on its own canvas, by the same loop and printing: the rail's (mixer, tracks,
                            library, keys; and sound, tempo, click: the Display's parts when they come back to the rail,
                            the click lit in the metronome's ink and swinging with the clock's click beat as the
                            Display's does) and the Tracks band's (mute, solo, quantize, more, countIn, snap, follow, zoomIn,
                            zoomOut). Lit while on(), quiet otherwise, lifting under the pointer, pressing in on
                            change. value(): a short value printed beside the glyph in VALUE figures ('1/16', '2'),
                            or {text, lit} (lit: full strength on an unlit cap); reserve: its widest text. Both are
                            read again by display.refreshIcons(), which the buttons' owners call after they change
                            what on() and value() read (transport-ui.js, field-ui.js).
                            The button's words move into a visually hidden label; its owners are untouched.
   display.refreshIcons()   every icon reads its on() and value() again; one that changed presses in and redraws.
   display.zones()          {about, scene, sound, time, tempo, click, rec, play, loop}: {x, y, w, h} in CSS
                            px relative to the window, full height, each part widened to the middle
                            of the space around it and at least 44px wide; the transport's caps split
                            theirs at the middle of the gaps between caps. A part not drawn at this
                            width is absent. The host gets a 'note-display-zones' CustomEvent
                            (detail: zones()) whenever they change.
   display.natural()        the window's width in CSS px with everything shown and the parts set
                            close: the host may hold the window to it so the Display hugs its parts.
   display.destroy()
   NoteDisplay.INK, NoteDisplay.MARK   the pair inks; the mark's dot bitmap at a given row count.
   NoteDisplay.animators    the animator registry (above).
   The colour deal it prints in: note-deal.js (NoteDeal), which it imports. Its glyphs (the faces, the caps' and icons'
   bitmaps, the NOTE mark, the metronome) are display-glyphs.ts; its motion (the inks, the animators and logo sequences,
   printing a frame) display-motion.ts; this file is the renderer (layout, zones, the frame loop, set, icons).

   A narrow window first steps the pitch down, then shortens the scene name, and only then drops a
   part: sound, then (phones) the click and the tempo, each only when it can no longer keep a 44px target
   (el.dataset.fit names the choice; the host gives each one back as a rail cap). Doors before readouts: next the
   time code steps down to the small figures (phones at 320, 360 at 3x) and then goes, and only then the scene and
   the mark. The key never goes while the tempo shows. The transport always stays.
   Frames run only while something moves; at rest the canvas is still (a quarter-second timer listens
   for the output and starts the idle logo sequence). */
import type {Role} from './note-deal.js';
import {NoteDeal} from './note-deal.js';
import {createFrameCap} from '../core/frame-loop.js';
import {face, FACE_S, FACE_B, FACE_L, CAP_R, CAP_PITCH, ICON, glyph, measure, fit, MARK_TUNE, MARK_SOFT, MARK_FINE, MARK_BOX, mark, METRO, metronome} from './display-glyphs.js';
import {Deal, INK, PANEL, ATTENTION, rgb, fill, LEVEL, STRENGTH, UNLIT, DIVIDER, FADE, SWEEP, HOVER_MS, ease, hovering, at, moved, toward, one, LOGO, LOGO_IDLE, logoMs, ANIMATORS, dotR, paint, paintCap} from './display-motion.js';

/** A glyph of a face: w columns, lit dots as [c, r, …]. */
export interface Glyph { w: number; dots: number[] }
/** A face: its rows, and a glyph per character. */
export type Face = Record<string, Glyph> & {rows: number};
/** A bitmap (the transport's and the icons' glyphs): w × h, lit dots as [c, r, …]. */
export interface Bitmap extends Glyph { h: number }
/** The NOTE mark at a row count (NoteDisplay.MARK): dots, their levels, their order along the outline, their
    distance from the centre (0–1); rows is set by the face when it prints it. */
export interface MarkGlyph extends Glyph { levels: number[]; order: number[]; dist: number[]; ring: number[]; rows?: number }
/** The mark as the animators see it (its rows set). */
export interface MarkGeo extends MarkGlyph { rows: number }
/** The mark's inked extent in the SVG's units. */
export interface MarkBox { x0: number; y0: number; x1: number; y1: number }
/** The parts, left to right (the transport's caps are parts of their own). */
export type PartId = 'about' | 'scene' | 'sound' | 'time' | 'tempo' | 'click' | 'rec' | 'play' | 'loop' | 'out';
/** The transport's caps, and beside them the sound key (`out`: local sound monitoring). */
export type CapId = 'rec' | 'play' | 'loop' | 'out';
/** The rail's and the Tracks band's icons (display.icon). */
export type IconName = 'recall' | 'mixer' | 'tracks' | 'drums' | 'library' | 'keys' | 'sound' | 'tempo' | 'click' | 'mute' | 'solo' | 'quantize' | 'more' | 'countIn' | 'snap' | 'follow' | 'zoomIn' | 'zoomOut' | 'arm' | 'monitor' | 'download';
/** The NOTE mark's sequences (display.playLogo). */
export type LogoName = 'disassemble' | 'notes' | 'shapes' | 'rain' | 'pulse' | 'sparkle';
export type ShapeName = 'circle' | 'square' | 'triangle' | 'notes';
/** The unlit matrix behind glyphs (DisplayOptions.grid). */
export type DisplayGrid = 'none' | 'cells' | 'figures';
type FieldGrid = 'none' | 'cells' | 'full';
type FieldRole = 'logo' | 'label' | 'visual' | 'sound' | 'time' | 'tempo';
type FieldName = 'mark' | 'sceneLabel' | 'scene' | 'soundLabel' | 'sound' | 'timeLabel' | 'time' | 'statusLabel' | 'status' | 'bpmLabel' | 'bpm' | 'keyLabel' | 'key';
/** Between a status's forms (DisplayState.status): message-line.ts's FORM_SEP. */
export const STATUS_SEP = '\u001f';

/** The Display's state: what it shows. */
export interface DisplayState {
  scene: string; look: string; sound: string; soundTrack: number; time: number; bpm: number; key: string; note: string; click: boolean;
  recordDisabled: boolean; recording: boolean; playing: boolean; armed: boolean; loop: boolean; canPlay: boolean;
  /** The speaker controls local monitoring. With MIDI Out on, its cap names the current mode. */
  soundOn: boolean;
  monitorMode: string;
  /** What the selection reads (the selected notes' velocity), in the key's place: forms as a status's, '' for none. */
  reading: string;
  /** Why what is played cannot be heard ('no volume', 'muted', 'solo on'; '' when it can): the sound part says it in the
      attention ink, as it says sound is off, which comes first (src/ui/unheard-notice.ts). */
  silent: string;
  /** A state that lasts before a take (the count-in, waiting for the first note), shown in the time code's place while it
      lasts: its forms, longest first, joined by STATUS_SEP, each a label and a value joined by a newline
      ('count in\n3 · 2 · 1'); '' while there is none. */
  status: string;
  /** A chord the chord player sounds (src/ui/chords.ts): its names, longest first, joined by STATUS_SEP ('' for none).
      It takes the key's place, labelled "chord", over the sounding notes, in the longest name that fits there (the time
      code is always the time). Where the key's place is not drawn (a narrow window) the Display does not show it. */
  chord: string;
  hover: PartId | null; press: PartId | null; open: PartId | null;
}
/** display.set()'s argument: any subset of the state (hover, press, open: null or undefined clears). */
export type DisplayValues = {[K in keyof DisplayState]?: DisplayState[K] | null};
/** The host's clocks, read every frame (DisplayOptions.clock). */
export interface DisplayClock { click: number | null; beat: number | null; length: number; meter: number; live: boolean }
/** Names that set each part's width (DisplayOptions.reserve). */
export interface DisplayReserve { scene?: string[]; look?: string[]; sound?: string[] }
/** create()'s options. */
export interface DisplayOptions {
  deal?: string | number | null;
  motion?: boolean;
  grid?: DisplayGrid;
  reserve?: DisplayReserve;
  clock?: () => Partial<DisplayClock>;
  onFrame?: (now: number) => void;
  level?: () => number;
  markFine?: number;
  markTune?: number | null;
  markSoft?: number | null;
  /** The parts this host has (default: every one). A host without a transport leaves out the time code, the tempo's bpm (the key stays, its part alone), the click and the transport's
      caps; the sound key always stays. The layout is then that of the parts there are: no gaps where the others were. */
  parts?: Partial<Record<'time' | 'bpm' | 'click' | 'rec' | 'play' | 'loop', boolean>>;
  /** Under 960 (the Display on its own row), names whole before anything is cut (the desktop app, whose window goes down
      to 640): sound comes back to the rail first, as ever, then the time code takes the
      small figures and the click and then the tempo go back to the rail as their caps; only then does the visual's name
      shorten. Without it (the website's tablets and phones) the name shortens before the time code steps down. */
  wholeNames?: boolean;
}
/** A part's zone in CSS px relative to the window. */
export interface DisplayZone { x: number; y: number; w: number; h: number }
/** display.zones(): a zone per part drawn at this width. */
export type DisplayZones = Partial<Record<PartId, DisplayZone>>;
/** An icon's value beside its glyph: a short text, or {text, lit}. */
export type DisplayIconValueInput = string | {text: string | number; lit?: unknown} | null | undefined;
export interface DisplayIconValue { text: string; lit: boolean }
/** display.icon()'s options. */
export interface DisplayIconOptions {
  on?: () => unknown;
  /** Something is wrong behind this key: its glyph in the attention ink, as the sound key's when off. */
  alert?: () => boolean;
  value?: () => DisplayIconValueInput;
  reserve?: string;
}
/** What display.icon() returns: the icon's state and its frame. */
export interface DisplayIcon {
  on: boolean | null; alert: boolean; value: DisplayIconValue | null; since: number; k: number; to: number; p: number; hover: boolean; dirty: boolean;
  frame(now: number, dt: number): boolean;
  sync(): void;
  stop(): void;
}
/** What create() returns. */
export interface Display {
  el: HTMLSpanElement;
  set(values?: DisplayValues): void;
  wake(): void;
  icon(button: HTMLElement | null | undefined, name: IconName, o?: DisplayIconOptions): DisplayIcon | null;
  refreshIcons(): void;
  zones(): DisplayZones;
  deal: string;
  playLogo(name: LogoName | readonly LogoName[]): void;
  natural(): number;
  destroy(): void;
}

/** A layer of an animator's frame, on the part's own grid. */
export interface Layer { readonly dots: number[]; readonly ink: string; readonly alpha: number | number[]; readonly quiet: boolean }
/** A rail icon on a colored case: its cap's face, its glyph at rest and pointed at, lit (a solid block and its glyph), and needing attention. */
export interface IconSkin { cap: string; quiet: string; hover: string; on: string; onText: string; alert: string }
/** An animator's frame: its grid, layers, a lit cap's face, and (the mark) whether it replaces the still dots. */
export interface Frame { w: number; h: number; layers: Layer[]; face?: string | null; replace?: boolean }
/** The face animators' input: the state with the clocks, press-ins, hovers, the logo sequence and the inks. */
export interface AnimState extends DisplayState {
  clock: DisplayClock;
  since: Record<CapId, number>;
  hov: Record<PartId, number>;
  seq: LogoSeqPlaying | null;
  audible: boolean;
  inks: Record<Role, string>;
  still: boolean;
}
export interface LogoSeqPlaying { name: LogoName; at: number }
/** The icon animator's input. */
export interface IconAnimState {
  on: boolean | null; alert: boolean; since: number; p: number; name: IconName; inks: Record<Role, string>; still: boolean;
  /** In a colored case, its caps' and glyphs' materials (null: the Display's own), and whether it is pointed at. */
  skin: IconSkin | null; hover: boolean;
  value: DisplayIconValue | null; reserve: string; clock: DisplayClock;
}
export interface FaceAnimator {
  moving(t: number, s: AnimState, level: number): boolean;
  frame(t: number, s: AnimState, level: number): Frame;
}
export interface MarkAnimator {
  moving(t: number, s: AnimState, level: number): boolean;
  frame(t: number, s: AnimState, level: number, geo: MarkGeo): Frame;
}
export interface IconAnimator {
  moving(t: number, s: IconAnimState): boolean;
  frame(t: number, s: IconAnimState, level: number, g: Bitmap): Frame;
}
/** A value field's hover displacement for one dot. */
export interface HoverOut { dc: number; dr: number; a: number; clip: boolean }
export type HoverField = (p: number, c: number, r: number, fd: DisplayField, name: string, o: HoverOut) => void;
/** NoteDisplay.animators. */
export interface Animators {
  hover: Partial<Record<PartId, HoverField>>;
  record: FaceAnimator; play: FaceAnimator; loop: FaceAnimator; out: FaceAnimator; mark: MarkAnimator; metronome: FaceAnimator; icon: IconAnimator;
}
/** A field: a rectangle of the matrix at one pitch, in one role's ink, belonging to one part. */
export interface DisplayField {
  f: Face; x: number; y: number; cols: number; p: number; role: FieldRole; part: PartId; grid: FieldGrid;
  tgt: Float32Array; cur: Float32Array; utgt: Float32Array; ucur: Float32Array; delay: Float32Array;
  glyph?: MarkGlyph;
}
export interface LogoSeq { ms: number; beats?: number; frame(u: number, geo: MarkGeo, s: AnimState): Layer[] }
export interface Metro { body: number[]; arm: number[]; weight: number[] }
interface Tier { name: string; sound: boolean; tempo: boolean; click: boolean; scene?: number; mark?: boolean; time?: 'small' | false; wide?: boolean }
interface PlanItem { kind: 'mark' | 'scene' | 'sound' | 'time' | 'timeSmall' | 'bpm' | 'key' | 'click' | 'caps'; w: number; after?: number }
interface PlanPart { id: PartId | 'transport'; items: PlanItem[]; w?: number }
interface Plan { t: Tier; ps: number; pb: number; parts: PlanPart[]; content: number; gaps: number }
interface ZonePart { id: PartId; x0: number; x1: number; cap?: boolean }
interface CapBox { id: CapId; x: number; y: number; w: number; h: number }
interface Run { text: string; level: number }
/** NoteDisplay: the Display's factory (transport-ui.ts makes the rail's). */
export interface NoteDisplayApi {
  create(host: HTMLElement, opts?: DisplayOptions): Display;
  animators: Animators;
  INK: Record<string, string>;
  MARK(rows: number, tune?: number, soft?: number): MarkGlyph;
  MARK_BOX: MarkBox;
  PARTS: readonly PartId[];
}

const PARTS: readonly PartId[] = ['about', 'scene', 'sound', 'time', 'tempo', 'click', 'rec', 'play', 'loop', 'out']; // the transport's caps are parts of their own
const CAPS: readonly CapId[] = ['rec', 'play', 'loop', 'out'];

function create(host: HTMLElement, opts: DisplayOptions = {}): Display {
  // Spans, so the host may be a <button>; the canvas never takes the pointer.
  const el = document.createElement('span');
  el.className = 'note-display';
  el.setAttribute('role', 'img');
  const cv = document.createElement('canvas');
  cv.setAttribute('aria-hidden', 'true');
  el.appendChild(cv); host.appendChild(el);
  const ctx = cv.getContext('2d')!;

  const reduce = matchMedia('(prefers-reduced-motion: reduce)');
  const still = () => opts.motion === false || reduce.matches;
  const gridMode = opts.grid || 'none';
  const reserve: DisplayReserve = opts.reserve || {};
  const has = {time: true, bpm: true, click: true, rec: true, play: true, loop: true, ...opts.parts};
  const capIds = CAPS.filter(c => c === 'out' || has[c]); // the caps this host has
  const markFine = opts.markFine || MARK_FINE, markGlyph = () => mark(17 * markFine, opts.markTune == null ? MARK_TUNE : opts.markTune, opts.markSoft == null ? MARK_SOFT : opts.markSoft);
  const state: DisplayState = {scene: '', look: '', sound: '', soundTrack: 0, time: 0, bpm: 120, key: '', note: '', click: false,
    recordDisabled: false, recording: false, playing: false, armed: false, loop: true, canPlay: false, soundOn: true, monitorMode: '', silent: '', status: '', reading: '', chord: '', hover: null, press: null, open: null};
  // The deal's inks by role: RGB for the fields, CSS for the animators. The one place a role becomes an ink.
  const inkRGB: Record<string, number[]> = {}, inks = {} as Record<Role, string>;
  let deal = Deal.current, labelLift = 1, skins: {rail?: IconSkin; band?: IconSkin} = {};
  function takeInks() {
    deal = opts.deal == null ? Deal.current : Deal.deal(opts.deal);
    for (const r of Deal.ROLES) { inks[r] = deal.ink(r); inkRGB[r] = rgb(inks[r]); }
    el.dataset.deal = deal.id;
    labelLift = Deal.labelTint(deal.ink('labels')) / LEVEL.label; // labels print at their deal ink's 3:1 tint
    skins = {};
  }
  // A colored case gives the icons' caps and glyphs the materials of what they stand on: the case (the rail's), or the
  // Tracks band, black in a dark one.
  function skinOf(face: HTMLElement): IconSkin | null {
    if (!deal.case) return null;
    const band = face.closest<HTMLElement>('#tracks-band'), at = band ? 'band' : 'rail';
    if (skins[at]) return skins[at];
    const css = getComputedStyle(band ?? document.documentElement), of = (name: string) => css.getPropertyValue(name).trim();
    const worn = band ? deal.band : deal.case, lit = worn ? {ink: worn.on, pair: worn.onText} : deal.on.screen.block(deal.ink('on'), Deal.INK.offblack);
    return skins[at] = {cap: of('--note-key'), quiet: of('--note-text-muted'), hover: of('--note-text'), on: lit.ink, onText: lit.pair, alert: of('--note-danger')};
  }
  takeInks();
  const unfollow = Deal.subscribe(() => { takeInks(); for (const it of icons) it.dirty = true; wake(); });
  const ATTENTION_RGB = rgb(ATTENTION);
  let W = 0, H = 0, dpr = 1, fields: Partial<Record<FieldName, DisplayField>> = {}, order: FieldName[] = [], caps: CapBox[] = [], parts: ZonePart[] = [], dividers: number[] = [], rowsTop = 0, rowPitch = 0, naturalW = 0;
  let raf = 0, last = 0, started = false, live = true, metro: {x: number; y: number} | null = null;
  // The animators' inputs. clock: the host's clocks, read each frame from opts.clock() ({click, beat, length,
  // meter, live}: the metronome's and the tracks' beats; live keeps frames running while the host's time
  // moves). since: when each cap last changed (its press-in). hov: each part's hover animation, 0–1 (HOVER_MS
  // each way, pointer hover only). seq: the logo sequence playing ({name, at}), nextLogo: when the idle one is
  // due. level: the output level from opts.level(), sampled ~30 times a second while it sounds (audibleUntil).
  const REST_CLOCK: DisplayClock = {click: null, beat: null, length: 0, meter: 4, live: false};
  let clock = REST_CLOCK;
  const since = {rec: -1e9, play: -1e9, loop: -1e9, out: -1e9};
  let audibleUntil = 0, level = 0, levelAt = 0;
  const hov = Object.fromEntries(PARTS.map(p => [p, 0])) as Record<PartId, number>;
  let seq: LogoSeqPlaying | null = null, lastLogo: LogoName | null = null, lastLogoAt = -1e9, lastBar: number | null = null, nextLogo = performance.now() + 20000 + Math.random() * 20000;
  // A logo sequence: a named one, or one at random from `names` (never the last one played).
  function playLogo(names: LogoName | readonly LogoName[], t = performance.now()) {
    if (still()) return;
    const pool = ([] as LogoName[]).concat(names).filter(n => LOGO[n] && n !== lastLogo), name = pool[Math.floor(Math.random() * pool.length)] || ([] as LogoName[]).concat(names)[0];
    seq = {name, at: t}; lastLogo = name; lastLogoAt = t; wake();
  }
  const capKey: Record<CapId, (s: DisplayState) => string> = {rec: s => s.recording ? 'rec' : s.armed ? 'arm' : 'ring', play: s => s.playing ? 'stop' : 'play', loop: s => s.loop ? 'on' : 'off', out: s => s.soundOn ? 'on' : 'off'};
  const FACE = ['record', 'play', 'loop', 'out', 'mark', 'metronome'] as const; // the face's animators (ANIMATORS)
  const anim = {} as AnimState; // the animators' state, one object refreshed per call (they read it at once)
  const animState = (t: number) => Object.assign(anim, state, {clock, since, hov, seq, audible: t < audibleUntil, inks, still: still()});
  const readOutput = () => { try { return Math.max(0, +(opts.level?.() || 0)); } catch (_) { return 0; } };
  function sample(t: number) {
    if (t < audibleUntil && t - levelAt >= 33) {
      levelAt = t; const v = readOutput();
      level += (v - level) * (v > level ? .5 : .12);
      if (v > .02) audibleUntil = t + 700;
    }
    if (t >= audibleUntil) level = 0;
  }
  const moving = (t: number) => { const s = animState(t); return FACE.some(name => ANIMATORS[name].moving(t, s, level)) || PARTS.some(p => hovering(hov[p])); };
  const strength = Object.fromEntries(PARTS.map(p => [p, STRENGTH.rest])) as Record<PartId, number>;

  // A field is a rectangle of the matrix at one pitch, printed in one role's ink, belonging to
  // one part. cur fades toward tgt per dot (lit level); ucur toward utgt (the unlit matrix).
  function field(f: Face, x: number, y: number, cols: number, p: number, role: FieldRole, part: PartId, grid: FieldGrid = 'none'): DisplayField {
    const n = cols * f.rows, a = () => new Float32Array(n);
    return {f, x, y, cols, p, role, part, grid, tgt: a(), cur: a(), utgt: a(), ucur: a(), delay: a()};
  }
  function compose(fd: DisplayField, runs: Run[], align = 'left', inset = 0) {
    fd.tgt.fill(0); fd.utgt.fill(fd.grid === 'full' ? 1 : 0);
    const width = runs.reduce((w, r, i) => w + measure(fd.f, r.text) + (i ? 1 : 0), 0);
    let col = align === 'right' ? fd.cols - width - Math.round(inset) : 0;
    runs.forEach((run, i) => {
      if (i) col += 1;
      for (const ch of run.text) {
        const g = glyph(fd.f, ch);
        if (fd.grid === 'cells' && ch !== ' ') {
          for (let r = 0; r < fd.f.rows; r++) for (let c = Math.max(0, col); c < Math.min(fd.cols, col + g.w); c++) fd.utgt[r * fd.cols + c] = 1;
        }
        for (let k = 0; k < g.dots.length; k += 2) {
          const c = col + g.dots[k], r = g.dots[k + 1];
          if (c >= 0 && c < fd.cols && r < fd.f.rows) fd.tgt[r * fd.cols + c] = run.level;
        }
        col += g.w + 1;
      }
      col -= 1;
    });
  }
  function sweep(fd: DisplayField | undefined, lead = 0) {
    if (fd) for (let r = 0; r < fd.f.rows; r++) for (let c = 0; c < fd.cols; c++) fd.delay[r * fd.cols + c] = lead + c / fd.cols * SWEEP;
  }

  // What each field says, from the state.
  const keyText = (k: string) => String(k || '').replace(/([A-G])#/g, '$1♯').replace(/([A-G])b/g, '$1♭');
  // m:ss.t, tenths cut, not rounded, so the code never runs ahead of the loop.
  const timeText = (secs: number) => { const t = Math.floor(Math.max(0, secs || 0) * 10 + 1e-6), m = Math.floor(t / 600), r = t - m * 600; return m + ':' + String(Math.floor(r / 10)).padStart(2, '0') + '.' + r % 10; };
  const wideTime = () => state.time >= 600; // ten minutes and more takes one more figure
  // One run per glyph, so a level can change mid-word without breaking the spacing.
  const runsOf = (parts: Run[]) => parts.flatMap(part => [...part.text].map(ch => ({text: ch, level: part.level})));
  // A status's (or a reading's) form that fits its part: the longest whose label and value both fit, else its shortest.
  function formFor(text: string, fd: DisplayField): [string, string] {
    if (!text) return ['', ''];
    const forms = text.split(STATUS_SEP).map(f => { const [label, value = ''] = f.split('\n'); return [label, value] as [string, string]; });
    return forms.find(([l, v]) => measure(FACE_L, l) <= fd.cols && measure(FACE_S, v) <= fd.cols) || forms[forms.length - 1];
  }
  // What the time code's place shows instead of the time: the status, else the reading when the key's place is not drawn.
  const statusNow = () => state.status || (fields.key ? '' : state.reading);
  const statusForm = (fd: DisplayField) => formFor(statusNow(), fd);
  // A chord in the key's place: its longest name that fits. When none does (the longest a key's modes make run to
  // "C♯m(maj7)(♭9)(♭13)/G♯"), the shortest cut before one of its words or parenthesised tones, with an ellipsis
  // ("C♯mM7…"), never mid-word; line() cuts anything still too wide.
  function chordForm(fd: DisplayField): string {
    const forms = state.chord.split(STATUS_SEP), whole = forms.find(f => measure(fd.f, f) <= fd.cols);
    if (whole) return whole;
    const last = forms[forms.length - 1];
    for (let i = last.length - 1; i > 0; i--) if (last[i] === '(' || last.startsWith('add', i) || last.startsWith('sus', i)) {
      const cut = last.slice(0, i) + '…';
      if (measure(fd.f, cut) <= fd.cols) return cut;
    }
    return last;
  }
  // The key's place: a sounding chord, else a sounding note, else the reading, else the key.
  const keyReading = () => !state.chord && !state.note && !!state.reading && !!fields.key;
  // The reading as shown, for whoever checks it (data-reading), or nothing.
  function markReading() {
    const fd = fields.key && keyReading() ? fields.key : !fields.key && !state.status && state.reading && fields.status ? fields.status : null;
    const shown = fd ? formFor(state.reading, fd).join(' ').trim() : '';
    if (shown) el.dataset.reading = shown; else delete el.dataset.reading;
  }
  // The sound part while sound is off, or what is played cannot be heard: its forms, longest first, the longest that
  // fits its part.
  const soundOffForms = () => [state.sound ? 'off · ' + state.sound : '', 'sound off', 'off'].filter(Boolean);
  const SHORT_SILENT: Record<string, string> = {'no volume': 'no vol', muted: 'mute', 'solo on': 'solo'};
  const silentForms = () => [state.sound ? state.silent + ' · ' + state.sound : '', state.silent, SHORT_SILENT[state.silent] || ''].filter(Boolean);
  const soundAlert = () => !state.soundOn || !!state.silent;
  function soundText(fd: DisplayField): string {
    if (!soundAlert()) return state.sound;
    const forms = state.soundOn ? silentForms() : soundOffForms();
    return forms.find(f => measure(fd.f, f) <= fd.cols) || forms[forms.length - 1];
  }
  function write(name: FieldName) {
    const fd = fields[name]; if (!fd) return;
    const s = state, line = (text: string, level: number) => compose(fd, runsOf([{text: fit(fd.f, text, fd.cols), level}]));
    switch (name) {
      case 'mark': {
        fd.tgt.fill(0);
        for (let k = 0; k < fd.glyph!.dots.length; k += 2) fd.tgt[fd.glyph!.dots[k + 1] * fd.cols + fd.glyph!.dots[k]] = fd.glyph!.levels[k / 2];
        return;
      }
      case 'sceneLabel': return line('visual', LEVEL.label);
      case 'scene': return line(s.scene, LEVEL.full);
      case 'soundLabel': {
        // Use only the space already reserved for the instrument name.
        const label = s.soundTrack ? 'sound · track ' + s.soundTrack : 'sound';
        return line(measure(fd.f, label) <= fd.cols ? label : 'sound', LEVEL.label);
      }
      case 'sound': { const text = soundText(fd); if (!soundAlert()) delete el.dataset.soundShown; else el.dataset.soundShown = text; return line(text, LEVEL.full); }
      case 'key': if (s.chord) return line(chordForm(fd), LEVEL.full);
        return line(s.note ? keyText(s.note) : keyReading() ? formFor(s.reading, fd)[1] : keyText(s.key), LEVEL.full);
      case 'keyLabel': if (s.chord) return line('chord', LEVEL.label);
        return line(s.note ? 'note' : keyReading() ? formFor(s.reading, fields.key!)[0] : 'key', LEVEL.label);
      case 'bpmLabel': return line('bpm', LEVEL.label);
      case 'timeLabel': return line(statusNow() ? '' : 'time', LEVEL.label);
      case 'statusLabel': return line(statusForm(fd)[0], LEVEL.label);
      case 'status': return line(statusForm(fd)[1], LEVEL.full);
      case 'bpm': return line(String(Math.max(0, Math.round(s.bpm))), LEVEL.full);
      case 'time': return compose(fd, statusNow() ? [] : runsOf([{text: timeText(s.time), level: LEVEL.full}]));
    }
  }

  // ===== Layout. Height sets the pitch: two small rows (7 + 2 + 7 dots, and a descender) span
  // one 11-dot figure and the mark. Width then chooses what fits, most first.
  const longest = (list: string[] | undefined, extra?: string) => [...(list || []), ...(extra ? [extra] : [])].reduce((a, b) => measure(FACE_S, b) > measure(FACE_S, a) ? b : a, '');
  // Tiers, most first (tries below sets their order with the pitch). scene: the longest scene name kept whole
  // (else cut to `scene` columns, never under "visual"; 0: the part goes); sound, tempo (bpm and key, one
  // group), click: those parts; time: 'small', the time code in the small figures under a "time" label, like the
  // other parts; false, it goes. Doors before readouts: once the click and the tempo have gone, the time code (the one
  // part that is not a way in) steps down, then goes, before the scene leaves for the rail. The transport always stays.
  const TIERS: Tier[] = [
    {name: 'full', sound: true, tempo: true, click: true},
    {name: 'short', sound: true, tempo: true, click: true, scene: 40},
    // wide: windows 960 and wider only (under 960 the Display has a row of its own: the website's phones and tablets, and
    // the desktop's narrow window, which keeps names whole first: wholeNames). There "sound" (which instrument plays) always stays: the scene's name shortens to its label first, then
    // the time code takes the small figures, then the click and the tempo come back to the rail as their caps.
    {name: 'short-sound', sound: true, tempo: true, click: true, scene: 31, wide: true},
    {name: 'least-sound', sound: true, tempo: true, click: true, scene: 1, wide: true}, // the scene's part as narrow as its label
    {name: 'small-time-sound', sound: true, tempo: true, click: true, scene: 1, time: 'small', wide: true},
    {name: 'no-click-sound', sound: true, tempo: true, click: false, scene: 1, time: 'small', wide: true},
    {name: 'no-tempo-sound', sound: true, tempo: false, click: false, scene: 1, time: 'small', wide: true},
    {name: 'no-sound', sound: false, tempo: true, click: true},
    {name: 'no-sound-short', sound: false, tempo: true, click: true, scene: 40},
    {name: 'least', sound: false, tempo: true, click: true, scene: 31},
    {name: 'no-click', sound: false, tempo: true, click: false, scene: 31},
    {name: 'no-tempo', sound: false, tempo: false, click: false, scene: 31},
    {name: 'small-time', sound: false, tempo: false, click: false, scene: 31, time: 'small'}, // phones at 320, 360 at 3x
    {name: 'no-time', sound: false, tempo: false, click: false, scene: 31, time: false}, // narrower, or a 1x screen at 320
    {name: 'no-scene', sound: false, tempo: false, click: false, scene: 0, time: false},
    {name: 'no-mark', sound: false, tempo: false, click: false, scene: 0, mark: false} // 1x screens at 320px
  ];
  // wholeNames (under 960): every name whole first. The full Display, then without sound, then the time code small, then
  // the click and then the tempo back on the rail; past these the tiers below go on (the name shortens).
  const WHOLE_FIRST: [Tier, number][] = [
    [TIERS[0], 0], [TIERS[0], 1],
    [{name: 'no-sound', sound: false, tempo: true, click: true}, 1],
    [{name: 'whole-small-time', sound: false, tempo: true, click: true, time: 'small'}, 1],
    [{name: 'whole-no-click', sound: false, tempo: true, click: false, time: 'small'}, 1],
    [{name: 'whole-no-tempo', sound: false, tempo: false, click: false, time: 'small'}, 1]];
  // The caps: 36×38 on the 52px window, 34×30 on the 44px one (phones), each with its gap a 44px target.
  // The last cap has room for two lines while sending MIDI. Its hit zone stays fixed when sound toggles.
  const monitorExtra = () => state.monitorMode ? 30 : 0;
  const capSize = () => H / dpr < 48 ? {w: 34, h: 30} : {w: 36, h: 38};
  // A part: its id and items [{kind, w, …}], laid left to right with `inner` dots between.
  function plan(t: Tier, ps: number): Plan {
    const pb = Math.max(3, Math.round(ps * 16 / 11)), S = (text: string) => measure(FACE_S, text) * ps, inner = 5 * ps, lgap = 2 * ps;
    const m = markGlyph();
    const L = (text: string) => measure(FACE_L, text) * ps;
    const sceneCols = Math.max(measure(FACE_L, 'visual'), measure(FACE_S, longest(reserve.scene, state.scene)));
    const out: PlanPart[] = t.mark === false ? [] : [{id: 'about', items: [{kind: 'mark', w: m.w * ps / markFine}]}];
    if (t.scene !== 0) out.push({id: 'scene', items: [{kind: 'scene', w: Math.max(measure(FACE_L, 'visual'), Math.min(sceneCols, t.scene || Infinity)) * ps}]});
    if (t.sound) out.push({id: 'sound', items: [{kind: 'sound', w: Math.max(L('sound'), S(longest(reserve.sound, state.sound)))}]});
    const code = wideTime() ? '00:00.0' : '0:00.0';
    if (!has.time) { /* no time code here */ }
    else if (t.time === 'small') out.push({id: 'time', items: [{kind: 'timeSmall', w: Math.max(L('time'), S(code))}]});
    else if (t.time !== false) out.push({id: 'time', items: [{kind: 'time', w: measure(FACE_B, code) * pb}]});
    if (t.tempo) out.push({id: 'tempo', items: [...has.bpm ? [{kind: 'bpm', w: Math.max(L('bpm'), S('000')), after: inner + lgap} as PlanItem] : [], {kind: 'key', w: S('F♯ minor')}]});
    if (t.click && has.click) out.push({id: 'click', items: [{kind: 'click', w: METRO.base * ps}]});
    const cap = capSize();
    out.push({id: 'transport', items: [{kind: 'caps', w: (capIds.length * CAP_PITCH - (CAP_PITCH - cap.w) + monitorExtra()) * dpr}]});
    for (const p of out) p.w = p.items.reduce((w, it) => w + it.w + (it.after || 0), 0);
    const content = out.reduce((w, p) => w + p.w!, 0);
    return {t, ps, pb, parts: out, content, gaps: out.length - 1};
  }
  function layout() {
    const padY = Math.round(4 * dpr);
    const psMax = Math.max(2, Math.floor((H - 2 * padY) / 17));
    const NATURAL_GAP = 9, minGap = (ps: number) => 8 * ps, padOf = (ps: number) => Math.max(4 * ps, Math.round(12 * dpr)); // never closer to the edge than the window's corner
    // A part's zone is its items widened to the middle of the gaps around it: it must make 44px.
    const keeps44 = (p: Plan, gap: number) => p.parts.every((part, i) => part.w! + gap / (i && i < p.parts.length - 1 ? 1 : 2) + (i && i < p.parts.length - 1 ? 0 : padOf(p.ps)) >= 44 * dpr);
    const fits = (p: Plan) => { const room = W - 2 * padOf(p.ps) - p.content; return room >= minGap(p.ps) * p.gaps && keeps44(p, room / p.gaps); };
    // A step down in pitch first, then the scene's name shortens (twice), then sound, then (phones) the click and the
    // tempo (bpm and key together), whose doors come back as rail caps, then the time code steps down and goes, and
    // last the scene and the mark.
    const tries = [[0, 0], [0, 1], [1, 1], [2, 1], [3, 1], [2, 2], [3, 2], [4, 1], [4, 2], [5, 1], [5, 2], [6, 1], [6, 2], [7, 1], [7, 2], [8, 1], [8, 2], [9, 1], [9, 2], [10, 1], [10, 2], [11, 1], [11, 2], [12, 1], [12, 2], [13, 1], [13, 2], [14, 1], [14, 2], [15, 1], [15, 2]];
    let pick: Plan | null = null;
    const wide = (host.ownerDocument.defaultView?.innerWidth ?? 0) >= 960;
    const sequence: [Tier, number][] = [...!wide && opts.wholeNames ? WHOLE_FIRST : [], ...tries.map(([tier, down]) => [TIERS[tier], down] as [Tier, number])];
    for (const [tier, down] of sequence) {
      if (tier.wide && !wide) continue;
      const ps = Math.max(Math.min(psMax, Math.max(2, Math.round(1.5 * dpr))), psMax - down); // dots under 1.5px stop reading as type: the tiers go on at the least pitch
      const p = plan(tier, ps);
      if (fits(p)) { pick = p; break; }
    }
    pick = pick || plan(TIERS[TIERS.length - 1], Math.max(2, psMax - 2));
    // The natural width: everything shown at the full pitch, the parts NATURAL_GAP dots apart.
    { const full = plan(TIERS[0], psMax); naturalW = Math.ceil((2 * padOf(psMax) + full.content + full.gaps * NATURAL_GAP * psMax) / dpr); }
    const {t, ps, pb} = pick, pad = padOf(ps);
    el.dataset.fit = `${t.name}@${ps}`; // which tier and pitch fit, for whoever places the display
    // Generous, even spacing: the parts spread across the window, gaps capped so a very wide
    // window centres them instead of scattering them.
    const room = W - 2 * pad - pick.content, gap = Math.max(minGap(ps), Math.min(room / Math.max(1, pick.gaps), 30 * ps));
    const span = pick.content + gap * pick.gaps;
    const top = Math.round((H - 17 * ps) / 2), yB = top + 16 * ps, yLow = yB - 7 * ps, yBig = yB - 11 * pb, yLabel = top + ps; // the micro face's baseline on the small's
    rowsTop = top; rowPitch = ps;
    let x = Math.round(pad + Math.max(0, (W - 2 * pad - span) / 2));
    const prev = fields, cells = gridMode === 'cells' ? 'cells' : 'none', figGrid = gridMode === 'none' ? 'none' : gridMode === 'figures' ? 'full' : 'cells';
    fields = {}; parts = []; dividers = []; caps = []; metro = null;
    const cap = capSize(), capW = cap.w * dpr, capH = cap.h * dpr, capY = top + 8 * ps - capH / 2;
    pick.parts.forEach((part, i) => {
      const x0 = x;
      for (const it of part.items) {
        const cols = Math.max(1, Math.round(it.w / ps)), id = part.id as PartId;
        switch (it.kind) {
          case 'mark': {
            const g = markGlyph();
            fields.mark = Object.assign(field({rows: 17 * markFine} as Face, x, top, g.w, ps / markFine, 'logo', id), {glyph: g});
            break;
          }
          case 'scene':
            // The same shape as sound: a label over the value, in the same ink.
            fields.sceneLabel = field(FACE_L, x, yLabel, cols, ps, 'label', id);
            fields.scene = field(FACE_S, x, yLow, cols, ps, 'visual', id, cells);
            break;
          case 'sound':
            fields.soundLabel = field(FACE_L, x, yLabel, cols, ps, 'label', id);
            fields.sound = field(FACE_S, x, yLow, cols, ps, 'sound', id, cells);
            break;
          case 'time':
            // The one big figure, in the figures' ink, on the text's baseline.
            fields.time = field(FACE_B, x, yBig, Math.round(it.w / pb), pb, 'time', id, figGrid);
            // A status (the count-in, waiting for the first note) takes the figure's place, a label over a value.
            fields.statusLabel = field(FACE_L, x, yLabel, cols, ps, 'label', id);
            fields.status = field(FACE_S, x, yLow, cols, ps, 'time', id);
            break;
          case 'timeSmall':
            // The narrowest phones: the time code as a part like the others, a label over the value.
            fields.timeLabel = field(FACE_L, x, yLabel, cols, ps, 'label', id);
            fields.time = field(FACE_S, x, yLow, cols, ps, 'time', id, cells);
            fields.statusLabel = field(FACE_L, x, yLabel, cols, ps, 'label', id);
            fields.status = field(FACE_S, x, yLow, cols, ps, 'time', id);
            break;
          case 'bpm':
            fields.bpmLabel = field(FACE_L, x, yLabel, cols, ps, 'label', id);
            fields.bpm = field(FACE_S, x, yLow, cols, ps, 'tempo', id, cells);
            break;
          case 'key':
            fields.keyLabel = field(FACE_L, x, yLabel, cols, ps, 'label', id);
            fields.key = field(FACE_S, x, yLow, cols, ps, 'tempo', id, cells);
            break;
          case 'click':
            metro = {x, y: top}; // drawn each frame at the pendulum's angle (draw)
            break;
          case 'caps':
            // Each cap is a part of its own: its zone reaches to the middle of the gaps beside it.
            capIds.forEach((cid, k) => caps.push({id: cid, x: Math.round(x + k * CAP_PITCH * dpr), y: Math.round(capY), w: capW + (cid === 'out' ? monitorExtra() * dpr : 0), h: capH}));
            break;
        }
        x += it.w + (it.after || 0);
      }
      if (part.id === 'transport') for (const c of caps) parts.push({id: c.id, x0: c.x, x1: c.x + c.w, cap: true});
      else parts.push({id: part.id, x0, x1: x});
      x += gap;
    });
    // Each divider sits in the middle of the gap before a part; the caps stand together, none between them.
    dividers = parts.slice(1).map((p, i) => p.cap && parts[i].cap ? null : Math.round((parts[i].x1 + p.x0) / 2 / ps) * ps).filter(v => v != null);
    order = Object.keys(fields) as FieldName[];
    for (const ic of icons) ic.dirty = true; // the icons print at the face's pitch
    for (const name of order) {
      write(name);
      const fd = fields[name]!, old = prev[name];
      if (old && old.cols === fd.cols && old.f === fd.f && old.p === fd.p) { fd.cur.set(old.cur); fd.ucur.set(old.ucur); }
      else { fd.cur.set(fd.tgt); fd.ucur.set(fd.utgt); }
    }
    markReading();
    announce();
  }

  // Zones: each part widened to the middle of the space around it, full height, at least 44px.
  function zones() {
    const out: DisplayZones = {}, css = (v: number) => Math.round(v / dpr * 10) / 10, min = 44 * dpr;
    parts.forEach((p, i) => {
      let x0 = i ? (parts[i - 1].x1 + p.x0) / 2 : 0, x1 = i < parts.length - 1 ? (p.x1 + parts[i + 1].x0) / 2 : W;
      if (x1 - x0 < min) { const grow = (min - (x1 - x0)) / 2; x0 = Math.max(0, x0 - grow); x1 = Math.min(W, x0 + min); }
      out[p.id] = {x: css(x0), y: 0, w: css(x1 - x0), h: css(H)};
    });
    return out;
  }
  let lastZones = '';
  function announce() {
    const z = zones(), key = JSON.stringify(z);
    if (key === lastZones) return;
    lastZones = key;
    host.dispatchEvent(new CustomEvent('note-display-zones', {detail: z}));
  }

  // At two pixels the four samples of a disc are identical. For batched
  // paths use its area directly. Some rasterizers halve the ink on each
  // edge instead, making the tiny labels much darker than the icon sprites.
  // Labels already have their final tint from the palette.
  function addDot(path: Path2D, cx: number, cy: number, r: number) {
    if (r === 1 || r === .5) path.rect(cx - r, cy - r, 2 * r, 2 * r);
    else { path.moveTo(cx + r, cy); path.arc(cx, cy, r, 0, Math.PI * 2); }
  }
  // Dots that share a level share one path.
  function dots(fd: DisplayField, alpha: (i: number) => number, color: string, from = 0, to = fd.cols) {
    const groups = new Map<number, Path2D>(), r = dotR(fd.p);
    for (let row = 0; row < fd.f.rows; row++) for (let c = from; c < to; c++) {
      const v = alpha(row * fd.cols + c); if (v < .004) continue;
      const q = Math.round(v * 64) / 64;
      let path = groups.get(q); if (!path) groups.set(q, path = new Path2D());
      const cx = fd.x + c * fd.p + fd.p / 2, cy = fd.y + row * fd.p + fd.p / 2;
      addDot(path, cx, cy, r);
    }
    const coverage = (fd.p === 2 || fd.p === 1) && fd.role !== 'label' ? Math.PI / 4 : 1;
    for (const [a, path] of groups) { ctx.globalAlpha = Math.min(1, a) * coverage; ctx.fillStyle = color; ctx.fill(path); }
  }
  // A value field under its hover animation (ANIMATORS.hover[part]): each dot moved (whole dots) and dimmed.
  const HOV: HoverOut = {dc: 0, dr: 0, a: 1, clip: false};
  function dotsHover(fd: DisplayField, name: FieldName, p: number, alpha: (i: number) => number, color: string) {
    const groups = new Map<number, Path2D>(), r = dotR(fd.p), fx = ANIMATORS.hover[fd.part]!;
    for (let row = 0; row < fd.f.rows; row++) for (let c = 0; c < fd.cols; c++) {
      let v = alpha(row * fd.cols + c); if (v < .004) continue;
      HOV.dc = 0; HOV.dr = 0; HOV.a = 1; HOV.clip = false; fx(p, c, row, fd, name, HOV);
      const rr = row + Math.round(HOV.dr), cc = c + Math.round(HOV.dc);
      if (HOV.clip && (rr < 0 || rr >= fd.f.rows)) continue;
      v *= HOV.a; const q = Math.round(v * 64) / 64;
      let path = groups.get(q); if (!path) groups.set(q, path = new Path2D());
      const cx = fd.x + cc * fd.p + fd.p / 2, cy = fd.y + rr * fd.p + fd.p / 2;
      addDot(path, cx, cy, r);
    }
    const coverage = (fd.p === 2 || fd.p === 1) && fd.role !== 'label' ? Math.PI / 4 : 1;
    for (const [a, path] of groups) { ctx.globalAlpha = Math.min(1, a) * coverage; ctx.fillStyle = color; ctx.fill(path); }
  }
  // A selected part's plate: a flat tint of its ink under it (a panel open from it, the metronome on).
  function plate(id: PartId, ink: string) {
    const part = parts.find(q => q.id === id); if (!part) return;
    const pad = 2 * rowPitch;
    ctx.globalAlpha = 1; ctx.fillStyle = Deal.face(ink, PANEL); ctx.beginPath(); ctx.roundRect(part.x0 - pad, rowsTop - pad, part.x1 - part.x0 + 2 * pad, 17 * rowPitch + 2 * pad, CAP_R * dpr); ctx.fill();
  }
  const WHITE = [255, 255, 255];
  function draw(now: number) {
    ctx.globalAlpha = 1; ctx.fillStyle = PANEL; ctx.fillRect(0, 0, W, H);
    const white = fill(WHITE);
    // The dot columns between parts: the matrix showing through, nothing more.
    if (dividers.length) {
      const path = new Path2D(), r = dotR(rowPitch);
      for (const x of dividers) for (let row = 0; row < 17; row++) {
        const cx = x + rowPitch / 2, cy = rowsTop + row * rowPitch + rowPitch / 2;
        path.moveTo(cx + r, cy); path.arc(cx, cy, r, 0, Math.PI * 2);
      }
      ctx.globalAlpha = DIVIDER; ctx.fillStyle = white; ctx.fill(path);
    }
    // Plates under what is selected: the part whose panel is open (the deal's on ink), the metronome while on.
    if (state.open && !(CAPS as readonly string[]).includes(state.open)) plate(state.open, inks.on);
    if (state.click && metro) plate('click', inks.metronome);
    // The unlit matrix, where no ink covers it.
    for (const name of order) {
      const fd = fields[name]!;
      if (fd.grid !== 'none') dots(fd, i => fd.ucur[i] * UNLIT * (1 - Math.min(1, fd.cur[i])), white);
    }
    for (const name of order) {
      const fd = fields[name]!, k = strength[fd.part];
      if (name === 'mark' && (seq || now < audibleUntil) && !still()) continue; // a sequence or the breath prints the mark (ANIMATORS.mark)
      const quiet = fd.role === 'label';
      const role = fd.role === 'logo' ? WHITE : name === 'sound' && soundAlert() ? ATTENTION_RGB : inkRGB[quiet ? 'labels' : fd.role];
      // Values print at the part's strength; labels keep their own tint at rest and brighten in
      // proportion, so a hovered part's label lifts with it.
      const scale = quiet ? k / STRENGTH.rest * labelLift : Math.min(1, k), p = hov[fd.part];
      if (!quiet && hovering(p) && ANIMATORS.hover[fd.part] && !still()) dotsHover(fd, name, p, i => fd.cur[i] * scale, fill(role));
      else dots(fd, i => fd.cur[i] * scale, fill(role));
    }
    // The animated parts, each printed from its animator's frame (ANIMATORS): the mark's overlay, the
    // metronome, and the transport's glyphs, each on its own flat key cap (the only filled shapes on the screen).
    const as = animState(now);
    if (fields.mark) { const geo = fields.mark.glyph as MarkGeo; geo.rows = fields.mark.f.rows; const f = ANIMATORS.mark.frame(now, as, level, geo); paint(ctx, f.layers, fields.mark.x, fields.mark.y, fields.mark.p, strength.about); }
    if (metro) paint(ctx, ANIMATORS.metronome.frame(now, as, level).layers, metro.x, metro.y, rowPitch, strength.click);
    for (const c of caps) {
      const frame = ANIMATORS[c.id === 'rec' ? 'record' : c.id].frame(now, as, level);
      const pitch = c.id === 'out' && state.monitorMode ? Math.min(c.w / (frame.w + 4), c.h / 19) : rowPitch;
      paintCap(ctx, c.x, c.y, c.w, c.h, frame, pitch, strength[c.id], dpr);
    }
    if (seq && now - seq.at >= logoMs(seq.name, as)) { seq = null; again = true; } // the sequence is over: the mark again
    ctx.globalAlpha = 1;
  }

  // One step of every fade; true while anything still moves.
  const approach = (v: number, to: number, s: number) => Math.abs(to - v) <= s ? to : v + Math.sign(to - v) * s;
  const strengthOf = (part: PartId) => state.press === part ? STRENGTH.press : state.hover === part || state.open === part ? STRENGTH.full : STRENGTH.rest;
  function step(dt: number, now: number) {
    const instant = still(); let busy = moving(now);
    const s = dt / FADE;
    for (const name of order) {
      const {cur, tgt, ucur, utgt, delay} = fields[name]!;
      for (let i = 0; i < cur.length; i++) {
        if (instant) { cur[i] = tgt[i]; ucur[i] = utgt[i]; delay[i] = 0; continue; }
        if (delay[i] > 0) { delay[i] -= dt; busy = true; continue; }
        if (cur[i] !== tgt[i]) { cur[i] = approach(cur[i], tgt[i], s); busy = true; }
        if (ucur[i] !== utgt[i]) { ucur[i] = approach(ucur[i], utgt[i], s); busy = true; }
      }
    }
    // Each part's hover animation runs to 1 while the pointer is on it and back to 0 when it leaves.
    for (const part of PARTS) {
      const to = state.hover === part && !instant ? 1 : 0;
      if (instant) hov[part] = 0; else if (hov[part] !== to) { hov[part] = approach(hov[part], to, dt / HOVER_MS); busy = true; }
    }
    // A press lands at once; hover and open ease over a fade.
    for (const part of PARTS) {
      const to = strengthOf(part);
      if (instant || state.press === part) strength[part] = to;
      else if (strength[part] !== to) { strength[part] = approach(strength[part], to, s * (STRENGTH.full - STRENGTH.press)); busy = true; }
    }
    return busy;
  }
  // ===== The one frame loop: the host's per-frame work (opts.onFrame: its clocks' readouts), the face's fades
  // and animators, and the rail icons. It runs while anything moves (a fade, an animator, the host's live
  // clocks, an icon) and stops at rest; anything that changes calls wake().
  // On a screen faster than 60 Hz it draws about 60 pictures a second (the scene's cap: src/core/frame-loop.ts); a
  // callback the cap skips only asks for the next.
  let inFrame = false, again = false;
  const cap = createFrameCap();
  function frame(now: number) {
    raf = 0;
    if (!cap.due(now)) { if (live) raf = requestAnimationFrame(frame); return; }
    inFrame = true; again = false;
    const dt = Math.min(64, Math.max(0, now - last)); last = now;
    if (opts.clock) { try { clock = Object.assign({}, REST_CLOCK, opts.clock()); } catch (_) { clock = REST_CLOCK; } }
    try { opts.onFrame?.(now); } catch (error) { console.error(error); }
    sample(now);
    // Now and then, while the music plays, the mark pulses on a downbeat.
    if (now < audibleUntil && clock.beat != null && !seq && !still()) {
      const bar = Math.floor(clock.beat / (clock.meter || 4));
      if (bar !== lastBar) { if (lastBar != null && now - lastLogoAt > 12000 && Math.random() < 1 / 6) playLogo('pulse', now); lastBar = bar; }
    }
    let busy = step(dt, now) || clock.live;
    if (W && H) draw(now);
    for (const ic of icons) if (ic.frame(now, dt)) busy = true;
    inFrame = false;
    if ((busy || again) && live) raf = requestAnimationFrame(frame);
  }
  function wake() {
    if (inFrame) { again = true; return; }
    if (!raf && live) { last = performance.now(); raf = requestAnimationFrame(frame); }
  }
  // At rest, four times a second: listen for the output (the mark breathes while it sounds) and, every 20–40 s
  // of quiet (never while recording), play a logo sequence. Nothing under reduced motion or while hidden.
  const idle = setInterval(() => {
    if (!live || still() || document.hidden) return;
    const t = performance.now();
    if (t >= audibleUntil && readOutput() > .02) { audibleUntil = t + 700; wake(); }
    if (t >= nextLogo) { nextLogo = t + 20000 + Math.random() * 20000; if (!seq && !state.recording && t >= audibleUntil) playLogo(LOGO_IDLE, t); }
  }, 250);

  // ===== Rail icons: a button drawn as one of the face's caps (the icon animator, printed by paintCap) on its
  // own small canvas, by this frame loop at the face's pitch. The button keeps its name: its words move into a
  // visually hidden label. o.on(): lit (read again on refreshIcons()). It lifts under
  // the pointer and dims while pressed as the face's parts do, and presses in when it turns on or off.
  const icons: DisplayIcon[] = [];
  function icon(button: HTMLElement | null | undefined, name: IconName, o: DisplayIconOptions = {}): DisplayIcon | null {
    const g = ICON[name]; if (!button || !g) return null;
    const face = document.createElement('span'), canvas = document.createElement('canvas'), words = document.createElement('span');
    face.className = 'note-icon'; face.setAttribute('aria-hidden', 'true'); words.className = 'note-icon-label';
    words.textContent = button.textContent.trim(); face.append(canvas); button.replaceChildren(face, words); button.classList.add('has-icon');
    const c2 = canvas.getContext('2d')!;
    const it = {on: null, alert: false, value: null, since: -1e9, k: STRENGTH.rest, to: STRENGTH.rest, p: 0, hover: false, dirty: true} as DisplayIcon;
    const s: IconAnimState = {on: false, alert: false, since: -1e9, p: 0, name, inks, skin: null, hover: false, still: false, value: null, reserve: o.reserve || '', clock}; // the icon animator's state, refreshed per frame
    it.frame = (now, dt) => {
      const instant = still();
      if (it.k !== it.to) { it.k = instant ? it.to : approach(it.k, it.to, dt / FADE * (STRENGTH.full - STRENGTH.press)); it.dirty = true; }
      const hto = it.hover && !instant ? 1 : 0; if (it.p !== hto) { it.p = instant ? hto : approach(it.p, hto, dt / HOVER_MS); it.dirty = true; }
      s.on = it.on; s.alert = it.alert; s.since = it.since; s.p = it.p; s.still = instant; s.value = it.value; s.clock = clock; s.skin = skinOf(face); s.hover = it.to === STRENGTH.full;
      const moves = ANIMATORS.icon.moving(now, s);
      if (!it.dirty && !moves) return false;
      const box = face.getBoundingClientRect(), Wi = Math.round(box.width * dpr), Hi = Math.round(box.height * dpr);
      if (!Wi || !Hi) return false; // hidden: drawn when it shows (the ResizeObserver marks it)
      if (canvas.width !== Wi || canvas.height !== Hi) { canvas.width = Wi; canvas.height = Hi; }
      c2.clearRect(0, 0, Wi, Hi);
      // At the Display's pitch, a step finer only where the glyph would not stand whole on its face with a dot of air
      // (a low-density screen's count-in), so no cap's glyph ever runs past its face.
      const f = ANIMATORS.icon.frame(now, s, level, g);
      let pitch = rowPitch || Math.max(2, Math.round(2.5 * dpr));
      while (pitch > 2 && (f.w + 1) * pitch > Wi) pitch--;
      paintCap(c2, 0, 0, Wi, Hi, f, pitch, it.k, dpr);
      it.dirty = false;
      return moves || it.k !== it.to || it.p !== hto;
    };
    const mark = () => { it.dirty = true; wake(); };
    // A change of light or value presses it in, as a Display cap whose glyph changes.
    const sync = () => {
      const next = !!o.on?.(), v = o.value ? o.value() : null, value = v == null ? null : typeof v === 'string' ? {text: v, lit: false} : {text: String(v.text), lit: !!v.lit};
      const alert = !!o.alert?.(), changed = next !== it.on || alert !== it.alert || JSON.stringify(value) !== JSON.stringify(it.value);
      if (it.on !== null && changed) it.since = performance.now();
      if (changed) { it.on = next; it.alert = alert; it.value = value; mark(); }
    };
    it.sync = sync;
    const to = (v: number) => () => { it.to = v; wake(); };
    // Its hover animation plays for a pointer that hovers (a mouse or pen), not a touch, and not on focus.
    button.addEventListener('pointerenter', event => { it.to = STRENGTH.full; if (event.pointerType !== 'touch') it.hover = true; wake(); });
    button.addEventListener('pointerleave', () => { it.to = STRENGTH.rest; it.hover = false; wake(); });
    button.addEventListener('pointerdown', to(STRENGTH.press)); button.addEventListener('pointerup', to(STRENGTH.full));
    const ro = new ResizeObserver(mark); ro.observe(face);
    it.stop = () => { ro.disconnect(); };
    icons.push(it); sync();
    return it;
  }

  function label() {
    const s = state, parts = [s.scene, s.look].filter(Boolean).join(', ');
    const pitch = (s.chord ? ', chord ' + s.chord.split(STATUS_SEP)[0] : s.note ? ', note ' + keyText(s.note) : s.key ? ', ' + keyText(s.key) : '') + (s.reading ? ', ' + s.reading.split(STATUS_SEP)[0].replace('\n', ' ') : '');
    const extra = (s.sound ? 'Sound ' + s.sound + '. ' : '') + (s.soundTrack ? 'Track ' + s.soundTrack + '. ' : '') + (s.monitorMode ? s.monitorMode + '. ' : s.soundOn ? '' : 'Sound off. ') + (s.silent && s.soundOn ? s.silent[0].toUpperCase() + s.silent.slice(1) + '. ' : '');
    const clockText = (has.time ? timeText(s.time) + '. ' : '') + (has.bpm ? Math.round(s.bpm) + ' BPM' : '');
    el.setAttribute('aria-label', `${parts ? parts + '. ' : ''}${extra}${clockText}${clockText ? pitch : pitch.replace(/^, /, '')}${s.click ? '. Click on' : ''}${s.recording ? '. Recording' : ''}${s.status ? '. ' + s.status.split(STATUS_SEP)[0].replace('\n', ' ') : ''}`);
  }
  function set(values: DisplayValues = {}) {
    const was = Object.assign({}, state);
    for (const k of Object.keys(values) as (keyof DisplayState)[]) if (k in state && (values[k] != null || ['hover', 'press', 'open'].includes(k))) (state as Record<keyof DisplayState, unknown>)[k] = values[k] === undefined ? null : values[k];
    const changed = (k: keyof DisplayState) => state[k] !== was[k];
    if (started && !(Object.keys(state) as (keyof DisplayState)[]).some(changed)) return;
    if (changed('hover') && state.hover === 'about' && !seq) playLogo(Object.keys(LOGO) as LogoName[]);
 // the pointer on the mark
    // A name longer than every reserved one widens its part: lay out again.
    const outgrown = (['scene', 'look', 'sound'] as const).some(k => changed(k) && state[k] && !(reserve[k] || []).some(n => measure(FACE_S, n) >= measure(FACE_S, state[k])));
    if ((outgrown || !!state.monitorMode !== !!was.monitorMode || (changed('time') && (state.time >= 600) !== (was.time >= 600))) && W && H) layout(); // ten minutes: one more figure
    if (changed('scene')) { write('scene'); if (started) sweep(fields.scene); }
    if (changed('soundTrack')) write('soundLabel');
    if (changed('sound') || changed('soundOn') || changed('silent')) write('sound');
    if (changed('time')) { write('time'); if (fields.time) fields.time.cur.set(fields.time.tgt); } // a clock: no fade between tenths
    if (changed('status')) {
      for (const n of ['time', 'timeLabel', 'statusLabel', 'status'] as const) write(n);
      const shown = fields.status ? statusForm(fields.status) : ['', ''];
      if (state.status) el.dataset.status = shown.join(' ').trim(); else delete el.dataset.status;
    }
    if (changed('bpm')) write('bpm');
    if (changed('key') || changed('note') || changed('reading') || changed('chord')) { write('key'); write('keyLabel'); }
    if (changed('reading') && !fields.key) for (const n of ['time', 'timeLabel', 'statusLabel', 'status'] as const) write(n);
    if (changed('chord')) { if (state.chord) el.dataset.chord = state.chord.split(STATUS_SEP)[0]; else delete el.dataset.chord; }
    if (changed('reading') || changed('note') || changed('status')) markReading();
    if ((['scene', 'look', 'sound', 'soundTrack', 'soundOn', 'silent', 'monitorMode', 'bpm', 'key', 'note', 'chord', 'reading', 'click', 'recording', 'playing', 'status'] as const).some(changed) || (changed('time') && !state.playing && !state.recording)) label();
    // A cap whose glyph changes presses in (and record's travelling dot starts from the top).
    const t = performance.now();
    for (const id of Object.keys(capKey) as CapId[]) if (capKey[id](state) !== capKey[id](was)) since[id] = started ? t : -1e9;
    started = true;
    wake();
  }

  function resize(w: number, h: number) {
    const ratio = window.devicePixelRatio || 1;
    if (w === W && h === H && dpr === ratio) return; // same size: keep the canvas
    dpr = ratio; W = w; H = h;
    cv.width = W; cv.height = H;
    if (W && H) { layout(); draw(performance.now()); wake(); }
  }
  // The canvas in device pixels: the device-pixel box where it agrees with the CSS box at this pixel ratio (it is
  // exact, snapped as the screen draws). An emulated ratio (DevTools' device mode, CDP) leaves that box in CSS px,
  // which would print the face at a phone's 1x and fit it to half its width; the CSS box scaled is right there.
  const ro = new ResizeObserver(entries => {
    const e = entries[entries.length - 1], box = e.devicePixelContentBoxSize && e.devicePixelContentBoxSize[0];
    const ratio = window.devicePixelRatio || 1, w = Math.round(e.contentRect.width * ratio), h = Math.round(e.contentRect.height * ratio);
    if (box && Math.abs(box.inlineSize - w) <= 2 && Math.abs(box.blockSize - h) <= 2) resize(box.inlineSize, box.blockSize);
    else resize(w, h);
  });
  try { ro.observe(el, {box: 'device-pixel-content-box'}); } catch (_) { ro.observe(el); }
  const onMotion = () => wake();
  reduce.addEventListener('change', onMotion);

  label();
  function destroy() {
    live = false; unfollow(); cancelAnimationFrame(raf); raf = 0; clearInterval(idle); icons.forEach(ic => ic.stop());
    ro.disconnect(); reduce.removeEventListener('change', onMotion);
    el.remove();
  }
  const refreshIcons = () => { for (const it of icons) it.sync(); };
  return {el, set, wake, icon, refreshIcons, zones, get deal() { return deal.id; }, playLogo: name => playLogo(name), natural: () => naturalW, destroy};
}


/** The Display: create() and what the tests and the band read (the animators, the inks, the mark). */
export const NoteDisplay: NoteDisplayApi = {create, animators: ANIMATORS, INK, MARK: mark, MARK_BOX, PARTS};
