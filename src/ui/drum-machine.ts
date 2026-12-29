/* The drum machine panel: the
   Pattern view (the pattern's numeral and numbers, kit, length, swing, record quantize and page, the 12 × 16 step grid
   with its glyphs, the glyph key that turns into a description of the hovered step, the voice's sound and the selected
   step) and the Song view (pattern chips, the bars painted with a chosen pattern, the bar inspector). It mounts into the
   side panel's body and fills the title's line with its own words (Pattern / Song, the bank).

   Keys: the settings hold the "Keys play" switch (keys-play.ts); while it says Drums each row shows its key letter, and
   the letters play pads through the window's DrumPads (drum-pads.ts), which this panel lends its velocity and record
   quantize. The panel's own keys() are its ⌘ chords and Esc.

   One source of truth: everything it shows comes from its DrumClient (drum-client.ts), never from the main window's
   memory, so it runs the same docked and floating. What is only this panel's (the voice and step chosen, the page, the
   bank shown, the song's brush) lives here and is never part of the song.

   Faceplate: the body is built
   from the kit (src/ui/kit.ts) in rows that flow top to bottom: the pattern row (its name in its ink, its numbers a
   compact selector whose keys stand on the step columns), the settings (each a kit control under its label), the grid,
   then the voice and the step. Only the grid (and the Song page's bars and bar inspector) is laid out in picture
   coordinates, each in a stage of its own whose top-left is its origin. The body scrolls inside the panel with a flat
   2 px thumb; when the grid runs past the room, the view ends under a whole row. The step pitch comes from the width
   (30 px, tightening to 16 by 384 px; narrower, the body scrolls across); 860 px and wider (the floating window) the voice
   and the step take a column at the right. Everything is built once per layout and synced in place on each change, so
   a knob or a paint keeps its pointer while the machine changes under it. The head (Play, Pattern / Song, the bank) is
   still the older words until the panel moves onto the kit shell.

   The grid is a step sequencer's: a click adds a step (or selects a hit, and sounds it through the pads' path); a drag
   draws a selection rectangle, or moves the selection when it starts on a selected hit; ⌥-drag paints. Delete removes
   the selection, ⌥ and an arrow move it, ⌘C ⌘V ⌘D copy and duplicate it, and the inspector edits every selected step.

   Motion: the app's own timings, flat. Keys drop and darken as the kit's do; the lit plates glide over
   --note-dur-glide; a hit at the playhead swaps to cream and grows by its velocity, easing back over 120 ms; a painted
   hit rises from its dot in the 200 ms press-in's steps; a newly selected step's outline pops in over --note-dur; a
   cued pattern is a flat block of its ink; the grid fades across when a pattern takes over. Reduced motion keeps the
   colour swaps and drops the rest. */
import type {DrumClient, DrumChange, DrumHitEvent, DrumKit} from '../drums/drum-client.js';
import type {DrumPadSource, DrumSampleAction} from '../platform/protocol.generated.js';
import type {DrumMachine, DrumPattern, DrumStep, DrumEdit, DrumLockParam, DrumQuantize, DrumCondition, DrumStepChange} from '../platform/protocol.generated.js';
import {VOICES, blankPattern, VOICE_NAMES, PADS, FAMILY, BANKS, BANK_PATTERNS, MAX_STEPS, STEP_TICKS, MAX_NUDGE, MIN_SWING, MAX_SWING, MAX_RATCHET,
  DEFAULT_VELOCITY, DEFAULT_KIT, slotName, bankOf, patternOf, stored, laneLength, stepAt, audible, chainSlots, freeSlot, conditionName, CONDITIONS,
  sameCondition, inkFor, shownPatternSlot, POP_INK, RECORD_INK, MAX_NAME, sanitizeName, patternLabel, voiceSample} from '../drums/drum-model.js';
import {NoteStorage} from '../core/storage.js';
import {PAD_KEYS, type DrumPads} from '../drums/drum-pads.js';
import type {KeysTargetState} from '../input/keys-target.js';
import {createKeysPlay, type KeysPlaySwitch} from './keys-play.js';
import type {EditName, EditTarget} from './edit-menu.js';
import {NOTHING_TO_PLAY} from './transport-ask.js';
import {dealKit, COLORS, fmtDb, fmtPan, key as kitKey, latch, selector, picker, windowed, knob, reading, labelled, readout, field, contextMenu, result, scroller as kitScroller, type Option, type KnobOptions, type PanelDisplay, type DisplayPart, type Words, type MenuItem} from './kit.js';
import {FACE_S, measure} from './display-glyphs.js';
import {alert as notifyAlert, toast as notifyToast, confirm as notifyConfirm} from './notify.js';
import {openMenu} from './kit.js';
import {barBeats, feltBeats} from './time-signature.js';
import {GROOVES, shapeHits, startGroove, type Shape} from '../drums/grooves.js';
import {NoteDeal} from './note-deal.js';
import type {FileDrag} from '../desktop/client.js';
import {exportKit, importKit, libraryFilesHere} from '../desktop/library-files.js';
/** The identity line's words while the shown pattern holds no step. */
export const EMPTY_PATTERN = 'Click steps to write a beat, then press Play';
/** The display's hint while the pointer or focus is on the pattern numbers. */
const PATTERNS_HINT = ['Colored numbers hold patterns', 'Color = pattern'];
/** The empty pattern's hint, in the lengths the display may choose from. */
const EMPTY_FORMS = [EMPTY_PATTERN, 'Click steps, then press Play', 'Click steps to write'];
const MINUS = '−';
const QUANTIZE: readonly [DrumQuantize, string][] = [['off', 'Off'], ['sixteenth', '1/16'], ['thirtySecond', '1/32'], ['triplet', 'Triplet']];
/** Length steps in fours (4 … 64); a typed one snaps to them. */
const LENGTH_STEP = 4;
const FILL_EVERY: readonly (number | null)[] = [null, 2, 4, 8, 16];
const reduced = (): boolean => typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
const EASE = 'cubic-bezier(.22,.75,.22,1)';
/** A pad on your own sound: a small printed sound mark (bars of a level, in dots) after the row's name. */
const OWN_MARK = '<svg viewBox="0 0 22 12" width="22" height="12" aria-hidden="true">' + [2, 4, 6, 3, 5, 2].map((n, i) =>
  Array.from({length: n}, (_, r) => `<circle cx="${i * 4 + 1}" cy="${11 - r * 2}" r=".85"/>`).join('')).join('') + '</svg>';
/** A sound whose file is missing: the kit's danger ink. */
const MISSING_INK = NoteDeal.INK.vermilion;
/** A name as wide as `cols` dots holds: whole, else its start and its end around an ellipsis (the end keeps a number). */
export function fitMiddle(name: string, cols: number): string {
  if (measure(FACE_S, name) <= cols) return name;
  const chars = [...name];
  for (let keep = chars.length - 1; keep > 1; keep--) {
    const tail = Math.max(1, Math.floor(keep / 3)), head = keep - tail;
    const s = chars.slice(0, head).join('').trimEnd() + '…' + chars.slice(chars.length - tail).join('').trimStart();
    if (measure(FACE_S, s) <= cols) return s;
  }
  return chars[0] + '…';
}

// ===== Words for values
const pct = (x: number): string => Math.round(x * 100) + '%';
const signed = (n: number, unit: string): string => (n > 0 ? '+' : n < 0 ? MINUS : '') + Math.abs(n) + unit;
export function formatParam(param: DrumLockParam, v: number): string {
  switch (param) {
    case 'tune': return signed(Math.round(v), ' st');
    case 'decay': { const ms = 40 * Math.pow(50, v); return (ms < 100 ? Math.round(ms) : Math.round(ms / 10) * 10) + ' ms'; }
    case 'level': return fmtDb(20 * Math.log10(v)) + ' dB';
    case 'pan': return fmtPan(v);
    default: return pct(v);
  }
}
export function nudgeWords(ticks: number): string {
  if (!ticks) return 'On the grid';
  const share = Math.round(Math.abs(ticks) / STEP_TICKS * 100);
  return (ticks > 0 ? '+' : MINUS) + share + '% ' + (ticks > 0 ? 'late' : 'early');
}
const PARAM_LABEL: Record<DrumLockParam, string> = {tune: 'Tune', decay: 'Decay', tone: 'Tone', drive: 'Drive', level: 'Level', pan: 'Pan'};
const PARAM_RANGE: Record<DrumLockParam, [number, number]> = {tune: [-24, 24], pan: [-1, 1], decay: [0, 1], tone: [0, 1], drive: [0, 1], level: [0, 1]};
const PARAM_DEFAULT: Record<DrumLockParam, number> = {tune: 0, pan: 0, decay: 0.5, tone: 0.5, drive: 0, level: 0.8};
/** The order of the voice knobs, as the picture has them (three across docked, two in the floating window). */
const KNOB_ORDER: readonly DrumLockParam[] = ['tune', 'decay', 'tone', 'drive', 'level', 'pan'];

/** What a step is, in words (the glyph key's line while the pointer is over it). */
export function describeStep(p: DrumPattern, voice: number, col: number): string {
  const name = VOICE_NAMES[voice], len = laneLength(p, voice), at = col % len, s = stepAt(p, voice, at);
  if (!s) return `Step ${col + 1} · ${name} · empty. Click to add it; ⌥ drag paints.`;
  const parts = [`Step ${col + 1} · ${name} · velocity ${pct(s.velocity)}`];
  if ((s.probability ?? 100) < 100) parts.push(`plays ${s.probability}% of passes`);
  if ((s.ratchet ?? 1) > 1) parts.push(`${s.ratchet} hits in the step`);
  if (s.nudge) parts.push(`${Math.round(Math.abs(s.nudge) / STEP_TICKS * 100)}% ${s.nudge > 0 ? 'late' : 'early'}`);
  if (s.condition && s.condition.kind !== 'always') parts.push('condition: ' + conditionName(s.condition));
  if (s.locks && Object.keys(s.locks).length) parts.push('its own sound settings');
  if (col >= len) parts.push(`a repeat of this row's ${len}-step loop`);
  return parts.join(' · ');
}

// ===== The layout: the step pitch from the width, and the grid stage's picture coordinates (x from the panel's left
// edge, y from the stage's top: the stage spans the page, so the names sit at the page's 24 px margin).
interface Layout {
  readonly W: number; readonly wide: boolean;
  readonly sx: number; readonly pitch: number; readonly cw: number; readonly ch: number;
  /** The grid's column (wide: the main column's width; else the page's). */
  readonly main: number;
  readonly lenX: number;
}
const GRID_TOP = 22, ROW_PITCH = 26, FAM_GAP = 8, NAME_X = 24, MIN_W = 320, SIDE_W = 312, MAX_PITCH = 40;
const rowY = (i: number): number => GRID_TOP + i * ROW_PITCH + FAMILY[i] * FAM_GAP;
/** The grid stage's height: the ruler, twelve rows in four families, and the room a selected step's outline takes. */
const GRID_H = rowY(VOICES - 1) + 22 + 4;
function layoutFor(width: number): Layout {
  const W = Math.max(MIN_W, Math.floor(width)), wide = W >= 860;
  const gridRight = wide ? W - SIDE_W - 24 : W - 24;
  // The sixteen step columns share the width (a wide panel is not a third empty), up to MAX_PITCH; the
  // names keep their column (a little narrower in a narrow window). Narrower than the columns can hold at 12, the body
  // scrolls across (under MIN_W only).
  const sx = W < 400 ? 112 : 120, fit = Math.floor((gridRight - sx + 5) / 16);
  const pitch = wide ? Math.max(30, Math.min(MAX_PITCH, fit)) : Math.max(12, Math.min(MAX_PITCH, fit)), cw = pitch - 5;
  return {W, wide, sx, pitch, cw, ch: 22, main: wide ? W - SIDE_W : W, lenX: sx + 15 * pitch + cw + 3};
}

// ===== A tiny DOM helper
type Parent = HTMLElement | SVGElement;
function el<K extends keyof HTMLElementTagNameMap>(doc: Document, tag: K, cls: string, parent?: Parent | null, text?: string): HTMLElementTagNameMap[K] {
  const e = doc.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text;
  parent?.append(e); return e;
}
/** A pointer capture lost while its button is still down (the platform took it, the drag goes on): taken back, true.
    False when the drag is over (the button is up, or the element left the page). */
function lost(el: Element, e: PointerEvent): boolean {
  if (!(e.buttons & 1) || !el.isConnected) return false;
  try { el.setPointerCapture(e.pointerId); } catch { /* not ours to take back: moves still end it once the button is up */ }
  return true;
}

// ===== The panel
export interface DrumMachineOptions {
  document: Document;
  client: DrumClient;
  /** The head's tools (the side panel's PanelContext.tools): Play and the bank go there. */
  head: HTMLElement | null;
  /** The panel's pages, Pattern and Song (the host's page selector): they are the machine's mode. get: the host's page;
      on: follow it; set: show a page there (the machine's mode changed elsewhere). */
  pages?: {get(): string | null; on(fn: (page: string) => void): () => void; set(page: string): void;
    /** The page the door that opened the panel named: the machine turns to it as the panel mounts. */
    asked?: string | null} | null;
  /** The panel's display (PanelContext.display) and its hint (PanelContext.status). */
  display?: PanelDisplay | null;
  status?(text: Words): void;
  /** In its own window (the floating layout is chosen by width; this only changes nothing else for now). */
  floating?: boolean;
  /** This window's pads (src/drums/drum-pads.ts): while mounted, the panel lends them its velocity and record quantize. */
  pads?: DrumPads | null;
  /** What the keys play: the settings' "Keys play" switch, and the pads' letters beside the rows while they play drums. */
  keysTarget?: KeysTargetState | null;
}
export interface DrumMachinePanel {
  keys(e: KeyboardEvent): boolean;
  /** The Edit menu's commands on the steps (edit-menu.ts). */
  readonly edits: EditTarget;
  focusRoot(): HTMLElement | null;
  unmount(): void;
  /** Show a bar (Song view: it is chosen, as a click on it chooses it) or a pattern (Pattern view: its bank). The Tracks
      band's Drums lane asks for what was clicked there. */
  show(target: {bar?: number; pattern?: number}): void;
  /** Tests and stills: the panel's own state. */
  readonly ui: Readonly<{voice: number; selection: {voice: number; steps: number[]}[] | null; page: number; bank: number; brush: number | null; bar: number | null; cursor: {voice: number; col: number}}>;
}

type Clip = {kind: 'steps'; steps: (DrumStep & {offset: number; row: number})[]} | {kind: 'row'; length: number | null; steps: DrumStep[]} | {kind: 'pattern'; pattern: DrumPattern};

/** A pattern's ink and letters as they read on the panel (kit controls and the display take inkFor's own: kit.ts). */
const inkOf = (slot: number): {ink: string; pair: string; word: string} => { const {ink, pair} = inkFor(slot); return NoteDeal.current.on.panel.block(ink, pair); };

export function mountDrumMachine(body: HTMLElement, o: DrumMachineOptions): DrumMachinePanel {
  const doc = o.document, client = o.client, win = doc.defaultView!;
  // The body: a kit root dealt the page's deal (its selections light in the deal's on ink; pattern things in their
  // pattern's ink), a scroller holding the page of rows, and the scroller's flat thumbs.
  const root = dealKit(el(doc, 'div', 'dm kit', body));
  root.setAttribute('role', 'group'); root.setAttribute('aria-label', 'Drum machine');
  // The playhead's ink: cream, or a light panel's word color.
  const popInk = () => NoteDeal.current.panel?.text ?? POP_INK;
  const takeInks = () => { root.style.setProperty('--pop', popInk()); root.style.setProperty('--dm-missing', NoteDeal.current.on.panel.ink(MISSING_INK)); };
  takeInks(); root.addEventListener(COLORS, () => { if (alive) { takeInks(); syncAll(); } });
  // The body's view ends 3 px under the last whole line it shows (a grid row, a control, an inspector's line): no sliver
  // of the next one shows; the thumb says there is more.
  const view = kitScroller({lines: '.dm-patrow, .dm-bankrow, .dm-params > *, .dm-ruler, .dm-vname, .dm-keyrow, .dm-sec > .dm-rule, .dm-ihead, .dm-sound > *, .dm-knobs > *, .dm-songtop > *, .dm-bars > *, .dm-inspector > *'});
  view.el.classList.add('dm-view'); root.append(view.el);
  const scroller = view.body;
  const page = el(doc, 'div', 'dm-page', scroller);
  /** The page's main column (wide: the left one, beside the voice and the step; else the page itself). */
  let main: HTMLElement = page;
  /** The wide layout's right-hand column (the voice and the step). */
  let side: HTMLElement = page;
  const tools = o.head ? el(doc, 'div', 'dm-tools', o.head) : null;

  // ===== This panel's own choices (never part of the song)
  const stored0 = NoteStorage.readText('drumsQuantize') as DrumQuantize | null;
  const ui = {
    voice: 0, selection: null as {voice: number; steps: number[]}[] | null, page: 0, bank: 0, brush: null as number | null, bar: null as number | null,
    quantize: (QUANTIZE.some(q => q[0] === stored0) ? stored0 : 'sixteenth') as DrumQuantize,
    scope: 'steps' as 'steps' | 'row' | 'pattern', followPage: true, lastVelocity: Array<number>(VOICES).fill(DEFAULT_VELOCITY),
    hover: null as {voice: number; col: number} | null, cursor: {voice: 0, col: 0}, keyboard: false,
  };
  let clip: Clip | null = null;
  // Every timer this panel starts, so unmounting stops them (a mode switch's 120 ms fade, a cross-fade, a name's flash).
  const timers = new Set<number>();
  let alive = true;
  const later = (fn: () => void, ms: number): void => {
    const id = win.setTimeout(() => { timers.delete(id); if (alive) fn(); }, ms);
    timers.add(id);
  };
  let L: Layout | null = null, mode: 'pattern' | 'song' | null = null;
  const machine = (): DrumMachine | null => client.machine;
  /** The pattern the grid shows: the one playing while another waits for the bar line, else the selected one. */
  const shownSlot = (): number => shownPatternSlot(machine(), client.view);
  const shown = (): DrumPattern => machine() ? patternOf(machine(), shownSlot()) : blankPattern(shownSlot(), barSteps());
  const send = (e: DrumEdit, gesture?: number | null): void => { void client.send(e, gesture ?? client.gesture()).catch(() => { /* the client reports it */ }); };
  const columns = (p: DrumPattern): number => Math.max(p.length, ...p.lanes.map(l => l.length ?? 0));
  // A bar's sixteenth steps follow the song's time signature. A page is the bar; a bar longer than the sixteen columns
  // takes two.
  const signature = (): string => client.signature ?? '4/4';
  const barSteps = (): number => machine() ? machine()!.barSteps || 16 : barBeats(signature()) * 4;
  const pageSteps = (): number => barSteps() <= 16 ? barSteps() : barSteps() / 2;
  const pages = (p: DrumPattern): number => Math.max(1, Math.ceil(columns(p) / pageSteps()));
  /** The steps of one beat, where the grid and its ruler mark them. */
  const beatSteps = (): number => Math.round(feltBeats(signature()) * 4);
  const onBeat = (at: number): boolean => (at % barSteps()) % beatSteps() === 0;
  /** The longest a pattern may be: 64 steps, or four bars where a bar holds more than sixteen. */
  const maxSteps = (): number => Math.max(MAX_STEPS, 4 * barSteps());
  let lengthBar = 16;
  const kitName = (m: DrumMachine | null): string => {
    const id = m?.kit ?? DEFAULT_KIT, known = client.kits.find(k => k.id === id);
    return known ? known.name : id.replace(/^note-kit-/, '').replace(/^./, c => c.toUpperCase());
  };
  const muted = (v: number): boolean => { const m = machine(); return !!m && !audible(m, v); };

  // ===== Your own sounds (the engine's sampler: DrumClient.sample).
  // A pad plays the kit's sound or yours; a kit can mix them; kits you save sit after the built-in ones.
  const pad = (v: number): DrumPadSource => {
    const published = client.samples?.pads[v]; if (published) return published;
    const s = voiceSample(machine(), v);
    return s ? {kind: 'sample', name: s.name, missing: false, loading: false} : {kind: 'synth'};
  };
  const importing = (v: number): boolean => !!client.samples?.importing.includes(v);
  /** A result said on the display's hint line for a while (a sound on a pad, a kit saved). */
  let said: {words: Words; until: number} | null = null;
  const say = (words: Words, ms = 6000): void => { said = {words, until: Date.now() + ms}; syncDisplay(); later(() => syncDisplay(), ms + 50); };
  /** Asked of the engine; a refusal (an error) as an alert in this window. */
  const sampleDo = async (action: DrumSampleAction) => {
    try { return await client.sample!(action); }
    catch (error) { void notifyAlert(String((error as Error)?.message ?? error)); return null; }
  };
  /** Pads a sound was asked for (voice → the file's name): the notice that ends one without its sound is its refusal. */
  const asked = new Map<number, {name: string; told: boolean}>();
  async function loadSound(v: number): Promise<void> {
    const path = await client.pickSound?.(); if (!path || !alive) return;
    asked.set(v, {name: path.split(/[\\/]/).pop() || path, told: false});
    await sampleDo({kind: 'setPadSample', voice: v, path});
  }
  /** A row's own Menu (its name's right-click): its sound, then Mute and Solo. */
  function soundItems(v: number): MenuItem[] {
    const src = pad(v), m = machine();
    // The website: the sampler is the app's; Load a sound… leads to its plate (src/ui/get-app.ts).
    const door = !client.sample ? client.getApp : undefined;
    const items: MenuItem[] = [{label: src.kind === 'sample' && !src.missing ? 'Replace…' : 'Load a sound…', run: door ? () => door() : () => void loadSound(v)}];
    if (src.kind === 'sample') items.push({label: 'Use the kit\u2019s sound', run: () => void sampleDo({kind: 'clearPadSample', voice: v})});
    items.push('-', {label: 'Mute', checked: !!m?.voices[v]?.mute, run: () => send({kind: 'setVoice', voice: v, change: {mute: !m?.voices[v]?.mute}})},
      {label: 'Solo', checked: !!m?.voices[v]?.solo, run: () => send({kind: 'setVoice', voice: v, change: {solo: !m?.voices[v]?.solo}})});
    return items;
  }
  // The engine's notice: a refusal of a sound asked for here is an alert; anything else (a long one cut) is news, a toast.
  // Each once. A sound the song misses is the main window's to say (problems.ts).
  let lastNotice = client.samples?.notice ?? null;
  function samplesChanged(): void {
    const st = client.samples; if (!st) return;
    for (const [v, {name, told}] of [...asked]) {
      const src = st.pads[v];
      if (src?.kind === 'sample' && src.name === name && !st.importing.includes(v)) { asked.delete(v); if (!told) say(result(`${VOICE_NAMES[v]} plays ${name}`, `${VOICE_NAMES[v]}: ${name}`)); }
    }
    const notice = st.notice ?? null;
    if (notice && notice !== lastNotice) {
      const refused = [...asked].find(([v, a]) => !st.importing.includes(v) && notice.includes(a.name));
      if (refused) { asked.delete(refused[0]); void notifyAlert(notice); }
      else if (!/be found, so its pad/.test(notice)) notifyToast(notice);
    }
    lastNotice = notice;
  }

  // ===== The kit: the one the song's drums name (machine.kitSource: the engine's, saved and undone with the song) and
  // whether the pads' sound moved since (client.kitChanged: the engine's DrumState.kitChanged), the picker's lamp. The
  // panel keeps neither (docs/architecture.md, "State and phases"): another song, an undo or the other window cannot leave it
  // naming a kit the song's pads are not.
  const savedKitId = (): string | null => { const s = machine()?.kitSource; return s?.kind === 'saved' ? s.id : null; };
  const kitChanged = (): boolean => !!machine() && !!client.kitChanged;
  const userKit = (): DrumKit | null => { const id = savedKitId(); return id ? client.kits.find(k => k.user && k.id === id) ?? null : null; };
  async function useKit(k: DrumKit): Promise<void> {
    if (!client.sample) { send({kind: 'setKit', kit: k.id}); return; }
    const r = await sampleDo({kind: 'loadKit', id: k.id}); if (!r) return;
    syncAll();
  }
  /** Name a kit in place, as the Library renames a song: the picker becomes a field (Return keeps it, Esc puts it back,
      leaving it keeps it). */
  function nameKit(initial: string, label: string, done: (name: string) => Promise<void>): void {
    const pick = kitPick.el;
    const f = field({label, search: false, value: () => initial});
    f.el.classList.add('dm-kit-name');
    pick.hidden = true; pick.after(f.el);
    f.input.maxLength = 24; f.input.focus(); f.input.select();
    let over = false;
    const finish = async (keep: boolean): Promise<void> => {
      if (over) return; over = true;
      const name = f.input.value.trim();
      f.el.remove(); pick.hidden = false;
      if (keep && name) await done(name);
      if (alive) { syncAll(); pick.focus(); }
    };
    f.input.addEventListener('keydown', e => {
      if (e.key === 'Enter') { e.preventDefault(); void finish(true); }
      else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); void finish(false); }
    });
    f.input.addEventListener('blur', () => { void finish(true); });
  }
  function saveKitAs(): void {
    const k = userKit(), base = k ? `${k.name} 2` : 'My kit';
    nameKit(base, 'Save kit as', async name => {
      const r = await sampleDo({kind: 'saveKit', name}); if (!r?.kit) return;
      say(result(`Saved the kit \u201c${name}\u201d`, `Saved \u201c${name}\u201d`));
    });
  }
  async function saveKit(k: DrumKit): Promise<void> {
    if (!(await sampleDo({kind: 'updateKit', id: k.id}))) return;
    notifyToast(`${k.name} saved`);
    syncAll();
  }
  function renameKit(k: DrumKit): void {
    nameKit(k.name, 'Rename kit', async name => { if (name === k.name) return; if (await sampleDo({kind: 'renameKit', id: k.id, name})) say(result('Renamed.')); });
  }
  async function deleteKit(k: DrumKit): Promise<void> {
    const sure = await notifyConfirm(`Delete the kit \u201c${k.name}\u201d?`, {detail: 'Songs that use its sounds keep them. It goes to the Trash, so you can still get it back from there.', action: 'Delete'});
    if (!sure || !(await sampleDo({kind: 'deleteKit', id: k.id}))) return;
    say(result(`Deleted \u201c${k.name}\u201d`));
  }
  /** Your kit's own Menu (its row's right-click in the kit Menu, or the picker's while it shows that kit). Export kit…
      (desktop) writes it with its samples as one .notekit file (src/desktop/library-files.ts). */
  const kitContext = (k: DrumKit): MenuItem[] => [{label: 'Rename…', run: () => renameKit(k)},
    ...(libraryFilesHere() ? [{label: 'Export kit…', run: () => { void exportKit(k.id, k.name); }}, '-' as const] : []),
    {label: 'Delete kit…', danger: true, run: () => void deleteKit(k)}];
  /** The kit picker's Menu: the built-in kits, your kits, then saving. */
  function kitItems(): MenuItem[] {
    const m = machine(), stock = client.kits.filter(k => !k.user), mine = client.kits.filter(k => k.user), yours = userKit();
    const items: MenuItem[] = [{title: 'Built in'}, ...stock.map(k => ({label: k.name, checked: !yours && m?.kit === k.id, run: () => void useKit(k)}))];
    if (mine.length) items.push('-', {title: 'Your kits'}, ...mine.map(k => ({label: k.name, checked: yours?.id === k.id, run: () => void useKit(k), context: () => kitContext(k)})));
    // Save kit: your kit, changed since it was kept, saved in place (its lamp goes out). A built-in kit is saved only as
    // a new one of yours.
    const k = userKit();
    // The website: your kits are the app's; Save kit as… leads to its plate (src/ui/get-app.ts).
    const door = !client.sample ? client.getApp : undefined;
    items.push('-', ...(k && kitChanged() ? [{label: 'Save kit', run: () => void saveKit(k)}] : []), {label: 'Save kit as…', run: door ? () => door() : saveKitAs});
    // A kit file (desktop): it joins your kits (File → Import kit… does the same).
    if (libraryFilesHere()) items.push({label: 'Import kit…', run: () => { void importKit(); }});
    return items;
  }

  // ===== Files dragged from Finder over the grid (src-tauri/src/drop.rs): the row under the pointer wears the kit's
  // focus ring and the display says what a drop does; the native side puts the first file on that pad.
  let dropRing: HTMLElement | null = null, dropVoice: number | null = null;
  function rowAt(x: number, y: number): number | null {
    if (mode !== 'pattern' || !grid?.isConnected || !rows.length) return null;
    const g = grid.getBoundingClientRect();
    if (x < g.left || x > g.right) return null;
    for (const [v, row] of rows.entries()) {
      const a = row.name.getBoundingClientRect(), b = row.cells[15].el.getBoundingClientRect(), top = Math.min(a.top, b.top) - 5, bottom = Math.max(a.bottom, b.bottom) + 5;
      if (y >= top && y < bottom && a.height) return v;
    }
    return null;
  }
  function dropOver(v: number | null, e: FileDrag): void {
    if (v !== dropVoice) {
      dropVoice = v; client.dropTarget?.(v);
      dropRing?.remove(); dropRing = null;
      if (v != null && L) {
        const y = rowY(v), last = rows[v].cells[15];
        dropRing = place(el(doc, 'span', 'dm-drop-ring', grid), NAME_X - 10, y - 6, last.x + L.cw + 8 - (NAME_X - 10), L.ch + 12);
      }
    }
    const first = e.names[0] || 'The sound';
    if (v != null) o.display?.touch({label: 'drop to load', value: VOICE_NAMES[v], hint: [`${first} plays on ${VOICE_NAMES[v]}`, first]});
    else o.display?.release();
  }
  function fileDrag(e: FileDrag): void {
    if (e.phase === 'enter' || e.phase === 'over') { dropOver(e.x == null || e.y == null ? null : rowAt(e.x, e.y), e); return; }
    dropOver(null, e);
    if (e.phase !== 'drop' || e.voice == null) return;
    const v = e.voice, first = e.names[0] || 'The sound', row = VOICE_NAMES[v];
    asked.set(v, {name: first, told: e.count > 1});
    ui.voice = v; ui.selection = null; ui.scope = 'row';
    say(e.count > 1 ? result(`${first} goes on ${row}; only the first of the ${e.count} files is used`, `${first} on ${row}; ${e.count - 1} not used`, `${first} on ${row}`)
      : result(`${first} goes on ${row}`, `${first} on ${row}`));
    syncAll();
  }
  // The website has no file drops of its own (the app's native side routes them): a file dropped on the grid leads to the
  // app's plate instead of the browser opening it.
  const webDrop = !client.onFileDrag && client.getApp ? (e: DragEvent): void => {
    if (!e.dataTransfer?.types.includes('Files')) return;
    e.preventDefault();
    if (e.type === 'drop') client.getApp?.();
  } : null;
  if (webDrop) { root.addEventListener('dragover', webDrop); root.addEventListener('drop', webDrop); }
  const unDrag = client.onFileDrag?.(fileDrag) ?? (() => { if (webDrop) { root.removeEventListener('dragover', webDrop); root.removeEventListener('drop', webDrop); } });

  // ===== The head (the host's kit shell): the page selector is the host's (Pattern / Song, this panel's pages: o.pages);
  // in the head's tools, Play and the bank. Play is the song's one transport (the main window's ▶ and Space), not the
  // drums' own: it asks that transport (client.playStop) and shows what it does. Running it reads Stop and takes the
  // primary look; with nothing to play it is dim and says why.
  const playKey = tools ? kitKey('Play', {compact: true}) : null;
  if (playKey && tools) {
    playKey.classList.add('dm-play'); playKey.dataset.headMove = '2'; tools.append(playKey);
    playKey.addEventListener('click', () => { if (playKey.getAttribute('aria-disabled') !== 'true') client.playStop(); });
  }
  function syncPlay(): void {
    if (!playKey) return;
    const t = client.transport, running = t.running, idle = !running && !t.playable, words = running ? 'Stop' : 'Play';
    const label = playKey.querySelector('.kit-label')!;
    if (label.textContent !== words) label.textContent = words;
    playKey.classList.toggle('primary', running); playKey.classList.toggle('running', running); playKey.classList.toggle('idle', idle);
    playKey.setAttribute('aria-label', running ? 'Stop' : 'Play');
    if (idle) playKey.setAttribute('aria-description', NOTHING_TO_PLAY); else playKey.removeAttribute('aria-description');
    playKey.setAttribute('aria-disabled', String(idle));
    playKey.title = running ? 'Stop (Space)' : idle ? NOTHING_TO_PLAY : 'Play (Space)';
  }
  // "Keys play" (keys-play.ts): in the settings, a compact selector naming the instrument and Drums (Drums lit in the
  // shown pattern's ink).
  const keysSwitch: KeysPlaySwitch | null = o.keysTarget ? createKeysPlay({document: doc, target: o.keysTarget, className: 'dm-keys',
    ink: () => inkOf(shownSlot()), onInk: fn => client.subscribe(c => { if (c === 'machine' || c === 'view') fn(); })}) : null;
  // The bank, A–H: compact keys; a letter holding no pattern prints dark. In the head while it holds it; else the kit's
  // head rule moves it (first; then Play) to the body's first row of settings (the head slot, data-head-slot).
  const bank = selector<number>({label: 'Bank', compact: true, options: BANKS.split('').map((letter, i) => ({value: i, label: letter, name: 'Bank ' + letter})),
    value: () => ui.bank, choose: i => { ui.bank = i; syncHeader(); syncIdentity(); }, hint: 'Sixteen patterns a bank'});
  bank.el.classList.add('dm-bank'); bank.el.dataset.headMove = '1';
  const bankKeys = [...bank.el.querySelectorAll<HTMLButtonElement>('[role=radio]')];
  if (tools) tools.append(bank.el);
  function syncHeader(): void {
    syncPlay();
    const m = machine(), current = m?.mode ?? 'pattern';
    bank.el.hidden = current !== 'pattern';
    bankKeys.forEach((b, i) => b.classList.toggle('empty', !m?.patterns.some(p => bankOf(p.slot) === i)));
    bank.sync();
    // The host's page follows the machine's mode (a lane click, Edit pattern, the other window, an undo); not while a
    // page just chosen there is on its way to the machine.
    if (o.pages && pendingMode == null && o.pages.get() !== current) o.pages.set(current);
  }
  // The page chosen in the head is the machine's mode (Pattern plays the chosen pattern, Song the chain).
  let pendingMode: 'pattern' | 'song' | null = null;
  const turnTo = (p: string): void => {
    if ((p !== 'pattern' && p !== 'song') || (machine()?.mode ?? 'pattern') === p) return;
    pendingMode = p;
    void client.send({kind: 'setMode', mode: p}, client.gesture()).catch(() => {}).finally(() => { pendingMode = null; if (alive) syncHeader(); });
  };
  const unpage = o.pages?.on(turnTo) ?? (() => {});
  // A door that named a page (Pattern or Song) opens that page: the machine turns to it, rather than the page turning
  // back to the machine's mode as the panel mounts.
  if (o.pages?.asked) turnTo(o.pages.asked);
  /** The body's first row of settings holds what the head cannot (kit.ts shell, the head's room). */
  const headSlot = (): HTMLElement => { const d = el(doc, 'div', 'dm-headslot'); d.dataset.headSlot = ''; slotWatch.observe(d); return d; };
  // What the head moves in or takes back changes the row's room: the row is fitted again (next frame, never inside the
  // observer's own callback).
  let slotFrame = 0;
  const slotWatch = new ResizeObserver(() => { if (!slotFrame) slotFrame = win.requestAnimationFrame(() => { slotFrame = 0; if (alive && root.isConnected) { fitParams(); view.fit(); } }); });

  // ===== Placing things in a stage's picture coordinates (the grid's, the bars', the bar inspector's: each stage's
  // top-left is its origin)
  const place = <T extends HTMLElement>(e: T, x: number, y: number, w?: number, h?: number): T => {
    e.style.left = x + 'px'; e.style.top = y + 'px';
    if (w != null) e.style.width = w + 'px'; if (h != null) e.style.height = h + 'px';
    return e;
  };
  const text = (parent: Parent, x: number, y: number, s: string, cls = 't14'): HTMLElement => place(el(doc, 'span', 'dm-a ' + cls, parent, s), x, y);
  /** A row of the page (or of `into`, a column of it), in flow. */
  const section = (name: string, into: HTMLElement = page): HTMLElement => {
    page.querySelector(`.dm-sec[data-sec="${name}"]`)?.remove();
    const s = el(doc, 'div', 'dm-sec', into); s.dataset.sec = name; return s;
  };
  /** A kit knob, compact (the dial, its label and value at its right), turning in this panel's gestures. With steps
      selected, Delete and Backspace on it remove them (as anywhere in the panel) rather than resetting it. */
  const dial = (o2: Omit<KnobOptions, 'gesture' | 'setting'>): {el: HTMLDivElement; sync(): void} => {
    const k = knob({...o2, setting: 'compact', gesture: client.gesture});
    k.el.classList.add('dm-knob');
    k.el.addEventListener('keydown', e => {
      if ((e.key === 'Delete' || e.key === 'Backspace') && mode === 'pattern' && ui.selection && !e.metaKey && !e.ctrlKey && !e.altKey) {
        e.preventDefault(); e.stopImmediatePropagation(); deleteSelection();
      }
    }, true);
    return k;
  };
  /** A kit key, compact, for an action; `act` names it for focus to come back to after a rebuild. */
  const act = (parent: HTMLElement, label: string, act: string, run: () => void): HTMLButtonElement => {
    const b = kitKey(label, {compact: true, run}); b.dataset.act = act; parent.append(b); return b;
  };

  // ===== Pattern view: the pattern row (its name in its ink, its numbers on the step columns) and its hint
  let numeral: HTMLElement, numbers: ReturnType<typeof selector<number>>, numberKeys: HTMLButtonElement[] = [], numberOps: Option<number>[] = [];
  let cue: HTMLElement;
  function buildIdentity(): void {
    const c = section('identity', main), row = el(doc, 'div', 'dm-patrow', c);
    numeral = el(doc, 'span', 't28 dm-numeral', row);
    // Its name, in place: a double-click (or Return) edits it.
    numeral.tabIndex = 0; numeral.setAttribute('role', 'button');
    numeral.addEventListener('dblclick', () => rename(shownSlot(), numeral));
    numeral.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.metaKey && !e.ctrlKey && !e.altKey) { e.preventDefault(); e.stopPropagation(); rename(shownSlot(), numeral); } });
    // The bank's sixteen patterns: a compact selector whose keys stand on the step columns. A slot holding a pattern
    // prints its figure in the pattern's ink; the chosen one is a block of it, its figure in the pair.
    numberOps = Array.from({length: BANK_PATTERNS}, (_, i) => ({value: i, label: String(i + 1)}));
    numbers = selector<number>({label: 'Patterns', options: numberOps, compact: true, hint: PATTERNS_HINT,
      value: () => { const s = shownSlot(); return bankOf(s) === ui.bank ? s % BANK_PATTERNS : -1; },
      choose: i => pickPattern(ui.bank * BANK_PATTERNS + i)});
    numbers.el.classList.add('dm-numbers');
    row.append(numbers.el);
    numberKeys = [...numbers.el.querySelectorAll<HTMLButtonElement>('[role=radio]')];
    // A cued pattern: a flat block of its ink behind its figure, until the bar line.
    cue = el(doc, 'span', 'dm-cue', numbers.el); cue.hidden = true;
  }
  function pickPattern(slot: number): void {
    ui.scope = 'pattern';
    const m = machine();
    if (m && m.selected === slot && client.view?.queued == null) return;
    send({kind: 'select', pattern: slot});
  }
  function syncIdentity(): void {
    if (mode !== 'pattern') return;
    const m = machine(), slot = shownSlot(), view = client.view;
    const queued = view && view.queued != null && view.pattern != null && m?.mode === 'pattern' ? view.queued : null;
    const name = label(slot);
    if (numeral.textContent !== name) {
      // A name too long for the name's column sets smaller (two lines of 18 px at most), never into the numbers.
      numeral.textContent = name;
      numeral.classList.remove('t18'); numeral.classList.add('t28');
      if (numeral.scrollWidth > numeral.clientWidth + 1) numeral.classList.replace('t28', 't18');
    }
    numeral.style.color = inkOf(slot).ink;
    numeral.setAttribute('aria-label', `Pattern ${name}${named(slot) ? ' (' + slotName(slot) + ')' : ''}. Return to name it`);
    numeral.title = named(slot) ? `${slotName(slot)}. Double-click to name it` : 'Double-click to name it';
    // Every key in its pattern's ink and curated pair (lit in it when chosen); the figure prints in the ink only where a
    // pattern is (or is chosen, or cued).
    numberOps = numberKeys.map((_, i) => {
      const s = ui.bank * BANK_PATTERNS + i, holds = stored(m, s), isOn = s === slot, isCued = s === queued, {ink, pair} = inkFor(s);
      return {value: i, label: String(i + 1), ink, pair, print: holds || isOn || isCued,
        name: 'Pattern ' + slotName(s) + (isOn ? ', playing' : isCued ? ', plays from the next bar' : holds ? '' : ', empty')};
    });
    numbers.setOptions(numberOps);
    numberKeys.forEach((b, i) => {
      const s = ui.bank * BANK_PATTERNS + i, holds = stored(m, s), isOn = s === slot, isCued = s === queued;
      b.classList.toggle('empty', !holds && !isOn && !isCued); b.classList.toggle('cued', isCued);
    });
    const cuedKey = queued != null && bankOf(queued) === ui.bank ? numberKeys[queued % BANK_PATTERNS] : null;
    if (cuedKey) {
      cue.hidden = false; cue.style.background = inkOf(queued!).ink;
      cue.style.left = cuedKey.offsetLeft + 'px'; cue.style.width = cuedKey.offsetWidth + 'px';
      cue.style.top = cuedKey.offsetTop + 'px'; cue.style.height = cuedKey.offsetHeight + 'px';
      cue.style.borderRadius = getComputedStyle(cuedKey).borderRadius;
    } else cue.hidden = true;
    syncDisplay();
  }

  // ===== The panel's display (the host's, under the head): at rest it reads out what the body shows. Pattern page: the
  // selected step and its values; else the voice chosen by its name and its sound; else the pattern (its name in its
  // ink), kit, length and swing. Song page: the song's length in bars, the bar under the playhead, auto fill. Its hint:
  // a cued pattern, or how to start an empty one. The kit's controls name themselves on it when touched.
  let shownParts = '', shownHint: string | null = null;
  const nudgeShort = (n: number): string => n ? (n > 0 ? '+' : MINUS) + Math.round(Math.abs(n) / STEP_TICKS * 100) + '%' : '0';
  function syncDisplay(): void {
    if (!o.display && !o.status) return;
    const m = machine(), parts: DisplayPart[] = [];
    let hint = '', forms: string[] = [];
    if (mode === 'song') {
      const chain = m?.chain || [], t = client.transport, view = client.view;
      const at = t.playing && view?.pattern != null && t.beat != null ? Math.floor(t.beat / t.bar) : -1;
      parts.push({label: 'length', value: chain.length + (chain.length === 1 ? ' bar' : ' bars')}, {label: 'bar', value: at >= 0 ? String(at + 1) : '–'},
        {label: 'auto fill', value: m?.fillEvery ? 'every ' + m.fillEvery : 'off'});
    } else if (mode === 'pattern') {
      const slot = shownSlot(), p = shown(), view = client.view;
      const queued = view && view.queued != null && view.pattern != null && m?.mode === 'pattern' ? view.queued : null;
      const picked = firstPicked(), n = selectedCount();
      if (picked && n > 1) {
        const list = selectedRows(), vels = list.flatMap(r => r.steps.map(at => Math.round(stepAt(p, r.voice, at)!.velocity * 100)));
        const lo = Math.min(...vels), hi = Math.max(...vels);
        parts.push({label: n + ' steps', value: list.length > 2 ? list.length + ' voices' : list.map(r => VOICE_NAMES[r.voice]).join(', ')},
          {label: 'velocity', value: lo === hi ? lo + '%' : lo + '–' + hi + '%'});
      } else if (picked) {
        const s = picked.s;
        parts.push({label: 'step ' + (picked.at + 1), value: VOICE_NAMES[picked.voice]}, {label: 'velocity', value: pct(s.velocity)},
          {label: 'chance', value: (s.probability ?? 100) + '%'}, {label: 'ratchet', value: String(s.ratchet ?? 1)}, {label: 'nudge', value: nudgeShort(s.nudge ?? 0)});
      } else if (ui.scope === 'row') {
        const v = ui.voice, vo = m?.voices[v], val = (param: DrumLockParam): string => formatParam(param, vo?.[param] ?? PARAM_DEFAULT[param]);
        const src = pad(v);
        if (src.kind === 'sample' && src.missing) {
          parts.push({label: 'voice', value: VOICE_NAMES[v]}, {label: 'sound missing', value: src.name, ink: MISSING_INK});
          hint = `playing the kit\u2019s ${VOICE_NAMES[v].toLowerCase()}`; forms = [hint, 'kit\u2019s sound'];
          said = null; // a result about this pad no longer holds
        } else if (src.kind === 'sample') parts.push({label: 'voice', value: VOICE_NAMES[v]}, {label: src.loading ? 'loading' : 'sound', value: src.name}, {label: 'tune', value: val('tune')}, {label: 'level', value: val('level')});
        else parts.push({label: 'voice', value: VOICE_NAMES[v]}, {label: 'tune', value: val('tune')}, {label: 'decay', value: val('decay')}, {label: 'level', value: val('level')});
      } else {
        parts.push({label: 'pattern', value: label(slot), ink: inkFor(slot).ink}, {label: 'kit', value: kitName(m)},
          {label: 'length', value: String(p.length)}, {label: 'swing', value: Math.round(p.swing) + '%'});
      }
      const empty = queued == null && !p.lanes.some(l => (l.steps || []).length);
      if (!hint) hint = queued != null ? `${slotName(queued)} plays from the next bar` : empty ? EMPTY_PATTERN : '';
      if (!forms.length) forms = queued != null ? [hint, `${slotName(queued)} next bar`] : empty ? EMPTY_FORMS : [];
    }
    const sig = JSON.stringify(parts);
    if (sig !== shownParts) { shownParts = sig; o.display?.rest(parts); }
    if (said && Date.now() > said.until) said = null;
    const status = said ? said.words : forms.length ? forms : hint, statusSig = JSON.stringify(status);
    if (statusSig !== shownHint) { shownHint = statusSig; o.status?.(status); }
  }

  // ===== Pattern view: the settings (kit, length, swing, record quantize, page, keys play), each under its label
  let kitPick: ReturnType<typeof picker<string>>, lengthWin: {el: HTMLElement; sync(): void}, swing: {el: HTMLElement; sync(): void};
  let quantizePick: ReturnType<typeof picker<DrumQuantize>>, pageSel: ReturnType<typeof selector<number>> | null = null, pageSlot: HTMLElement;
  let pageSig = '', kitSig = '';
  /** The picker's value: your kit while it is the one loaded or saved, else the machine's kit. */
  const kitValue = (): string => { const k = userKit(); return k ? 'u:' + k.id : machine()?.kit ?? DEFAULT_KIT; };
  const kitOptions = (): Option<string>[] => {
    const list = client.kits.map(k => ({value: k.user ? 'u:' + k.id : k.id, label: k.name}));
    return list.some(k => k.value === kitValue()) ? list : [...list, {value: kitValue(), label: kitName(machine())}];
  };
  const kitPicker = (): ReturnType<typeof picker<string>> => {
    // As wide as its longest kit, up to the width two short words take: a long name of yours is cut in the window (the
    // Menu and the display show it whole), so the short settings row keeps the kit first.
    const most = 216, frame = 24 + 2 + 28 + 14;
    const p = picker<string>({label: 'Kit', options: kitOptions(), compact: true, value: kitValue,
      get width() { const w = frame + 2 * Math.max(0, ...kitOptions().map(k => measure(FACE_S, k.label))) + 2; return client.sample && w > most ? most : undefined; },
      choose: v => { const k = client.kits.find(x => (x.user ? 'u:' + x.id : x.id) === v); if (k) void useKit(k); },
      items: client.sample ? kitItems : undefined, lamp: client.sample ? kitChanged : undefined});
    // Your kit's own Menu on the picker's right-click while it shows that kit.
    p.el.addEventListener('contextmenu', e => { const k = userKit(); if (!k || !client.sample) return; e.preventDefault(); openMenu({x: e.clientX, y: e.clientY}, kitContext(k), {label: k.name}); });
    return p;
  };
  function buildSettings(): void {
    const c = section('settings', main);
    c.classList.add('dm-params');
    kitSig = JSON.stringify(kitOptions());
    kitPick = kitPicker();
    const lengthStep = barSteps() % 4 ? 2 : LENGTH_STEP;
    lengthBar = barSteps();
    lengthWin = windowed({label: 'Length', unit: 'steps', reserve: String(maxSteps()), min: lengthStep, max: maxSteps(), step: lengthStep, compact: true, steps: true,
      value: () => shown().length, text: v => String(Math.round(v)), gesture: client.gesture,
      input: (n, g) => send({kind: 'setPattern', pattern: shownSlot(), change: {length: n}}, g)});
    swing = dial({label: 'Swing', min: MIN_SWING, max: MAX_SWING, step: 1, screen: true,
      hint: '50% straight · 67% triplet swing',
      read: () => { const s = shown().swing; return {value: s, text: Math.round(s) + '%'}; },
      input: (v, g) => send({kind: 'setPattern', pattern: shownSlot(), change: {swing: v}}, g),
      reset: g => send({kind: 'setPattern', pattern: shownSlot(), change: {swing: MIN_SWING}}, g)});
    quantizePick = picker<DrumQuantize>({label: 'Record quantize', options: QUANTIZE.map(([value, l]) => ({value, label: l})), compact: true,
      value: () => ui.quantize, choose: v => { ui.quantize = v; NoteStorage.write('drumsQuantize', v); syncSettings(); }});
    pageSlot = el(doc, 'div', '');
    pageSig = ''; pageSel = null;
    // In a short panel these take one row, in their order of need (data-pri: the kit, the length, the swing, what the
    // keys play, the page, record quantize); what the row cannot hold goes under the grid (fitParams).
    const pri = (e: HTMLElement, n: number): HTMLElement => { e.dataset.pri = String(n); return e; };
    c.append(headSlot(), pri(labelled('Kit', kitPick.el), 1), pri(labelled('Length', lengthWin.el), 2), pri(h('dm-knob-ctl', swing.el), 3),
      pri(labelled('Record quantize', quantizePick.el), 6), pri(labelled('Page', pageSlot), 5));
    if (keysSwitch) { keysSwitch.el.classList.add('kit-ctl', 'dm-wide-ctl'); pri(keysSwitch.el, 4); c.append(keysSwitch.el); keysSwitch.sync(); }
  }
  /** A plain wrapper with a class. */
  function h(cls: string, ...kids: HTMLElement[]): HTMLElement { const d = el(doc, 'div', cls); d.append(...kids); return d; }
  function syncSettings(): void {
    if (mode !== 'pattern') return;
    // A new time signature: the length counts in other steps.
    if (lengthBar !== barSteps()) { lengthBar = barSteps(); switchMode(); return; }
    const sig = JSON.stringify(kitOptions());
    // The kits arrived or changed: the picker takes them (and sizes itself to the longest).
    // (A new width for the picker: the short row is fitted again.)
    if (sig !== kitSig) { kitSig = sig; kitPick.setOptions(kitOptions()); if (L) queueMicrotask(() => { if (alive) fit(); }); } else kitPick.sync();
    lengthWin.sync(); swing.sync(); quantizePick.sync();
    // The pages: two at least (the second dark while the pattern is a page long), a key per page.
    const n = pages(shown()), count = Math.max(2, n), P = pageSteps(), sig2 = count + '/' + P;
    if (ui.page >= n) ui.page = n - 1;
    if (sig2 !== pageSig) {
      pageSig = sig2;
      const options: Option<number>[] = Array.from({length: count}, (_, i) => ({value: i, label: count <= 2 ? `${i * P + 1}–${i * P + P}` : String(i * P + 1),
        name: `Steps ${i * P + 1} to ${i * P + P}`}));
      const sel = pageSel = selector<number>({label: 'Page', options, compact: true, value: () => ui.page,
        choose: i => { if (i >= pages(shown())) return; ui.page = i; ui.followPage = !client.transport.playing; syncAll(); }});
      sel.el.classList.add('dm-pages');
      pageSlot.replaceChildren(sel.el);
    }
    pageSel!.el.querySelectorAll<HTMLButtonElement>('[role=radio]').forEach((b, i) => { b.disabled = i >= n; });
    pageSel!.sync();
  }
  const textWidth = (s: string, cls: string): number => {
    const t = el(doc, 'span', 'dm-a dm-measure ' + cls, root, s), w = t.getBoundingClientRect().width; t.remove(); return w;
  };

  // ===== Pattern view: the grid
  interface Cell { el: HTMLElement; rest: HTMLElement; hit: HTMLElement | null; sig: string; x: number }
  interface Row { name: HTMLButtonElement; own: HTMLElement; tag: HTMLElement; len: HTMLElement; end: HTMLElement; cells: Cell[]; sig: string }
  let grid: HTMLElement, ruler: HTMLElement[] = [], rulerNow: HTMLElement, rows: Row[] = [], sels: HTMLElement[] = [];
  /** The steps whose outline is showing (a step newly selected pops in; one already selected stays still). */
  let selShown = new Set<string>();
  function buildGrid(): void {
    // The stage: the grid's picture coordinates from its own top-left (the ruler on its first line, then the rows).
    const c = section('grid', main), l = L!;
    c.classList.add('dm-stage'); c.style.height = GRID_H + 'px'; c.style.width = l.main + 'px';
    const groove = place(el(doc, 'button', 'dm-groove', c, 'Groove ▾'), NAME_X, -2);
    groove.type = 'button';
    groove.title = 'Start with a beat or shape the velocity of selected hits';
    groove.setAttribute('aria-haspopup', 'menu');
    groove.addEventListener('click', () => openMenu(groove, grooveItems(), {label: 'Groove'}));
    ruler = Array.from({length: 8}, () => text(c, l.sx, 0, '', 't12 faint dm-ruler'));
    rulerNow = text(c, 0, 0, '', 't12 dm-ruler dm-ruler-now'); rulerNow.hidden = true;
    grid = el(doc, 'div', 'dm-grid', c);
    grid.setAttribute('role', 'grid'); grid.setAttribute('aria-label', 'Steps'); grid.setAttribute('aria-multiselectable', 'true'); grid.tabIndex = 0;
    // The grid's whole area takes the pointer (a selection rectangle starts between the steps too); the steps lie on it.
    place(el(doc, 'div', 'dm-grid-area', grid), l.sx - 6, rowY(0) - 6, 15 * l.pitch + l.cw + 12, rowY(VOICES - 1) - rowY(0) + l.ch + 12);
    rows = VOICE_NAMES.map((name, v) => {
      const y = rowY(v), r = el(doc, 'div', 'dm-row', grid); r.setAttribute('role', 'row');
      // The row's name, printed, with a lamp lit on the chosen voice.
      const nb = place(el(doc, 'button', 'dm-vname', r), NAME_X, y, undefined, l.ch);
      nb.type = 'button'; el(doc, 'i', 'lamp', nb); el(doc, 'span', 'dm-vlabel', nb, name);
      // Your own sound on this pad: a small printed sound mark after the name (vermilion: its file is missing; faint:
      // loading). The name of the sound is the inspector's (and the display's), never the row's.
      const own = el(doc, 'span', 'dm-own', nb); own.innerHTML = OWN_MARK; own.hidden = true; own.setAttribute('aria-hidden', 'true');
      nb.setAttribute('role', 'rowheader'); nb.setAttribute('aria-label', name);
      // The row's name chooses the voice (its row for the clipboard) and sounds it.
      nb.addEventListener('click', () => { ui.voice = v; ui.selection = null; ui.scope = 'row'; audition(v, ui.lastVelocity[v]); syncAll(); });
      // Its own Menu (the desktop rule: a thing's actions on its right-click): its sound.
      if (client.sample) contextMenu(nb, () => soundItems(v), {label: name});
      const tag = text(r, 0, y + 3, 'muted', 't12 off dm-tag'); tag.hidden = true;
      // Its key, in the lamp's place: shown while the keys play the drums (root[data-keys]).
      const key = place(text(r, 0, 0, PAD_KEYS[v].toUpperCase(), 't12 dm-padkey'), NAME_X - 3, y + 3, 12); key.setAttribute('aria-hidden', 'true');
      const len = text(r, l.lenX, y + 2, '', 't14 dm-len'); len.hidden = true;
      const end = place(el(doc, 'span', 'dm-endbar', r), 0, y - 3, 2, l.ch + 6); end.hidden = true;
      const cells = Array.from({length: 16}, (_, col) => {
        const x = l.sx + col * l.pitch, ce = place(el(doc, 'div', 'dm-cell', r), x, y, l.cw, l.ch);
        ce.setAttribute('role', 'gridcell'); ce.id = `dm-cell-${v}-${col}`;
        const rest = el(doc, 'span', 'dm-rest', ce); rest.style.left = (l.cw / 2 - 1.5) + 'px';
        return {el: ce, rest, hit: null, sig: '', x};
      });
      return {name: nb, own, tag, len, end, cells, sig: ''};
    });
    sels = [];
    grid.addEventListener('pointerdown', gridDown);
    grid.addEventListener('pointermove', gridMove);
    grid.addEventListener('pointerup', gridUp);
    grid.addEventListener('pointercancel', gridCancel);
    grid.addEventListener('lostpointercapture', e => { if (drag && e.pointerId === drag.id && !lost(grid, e)) gridCancel(e); });
    grid.addEventListener('pointerleave', () => { if (!drag) setHover(null); });
    grid.addEventListener('contextmenu', gridContext);
    grid.addEventListener('dblclick', gridDouble);
    grid.addEventListener('keydown', gridKey);
    // Tabbed to (not clicked): the keyboard's cursor shows.
    grid.addEventListener('focus', () => { if (!pointerFocus) ui.keyboard = grid.matches(':focus-visible'); syncCursor(); });
    grid.addEventListener('blur', () => syncCursor());
  }
  function hitClass(s: DrumStep, echo: boolean, mute: boolean): string {
    return ['dm-hit', (s.probability ?? 100) < 100 && 'chance', s.condition && s.condition.kind !== 'always' && 'cond', echo && 'echo', mute && 'muted'].filter(Boolean).join(' ');
  }
  function syncGrid(): void {
    if (mode !== 'pattern') return;
    const p = shown(), l = L!, cols = columns(p), slot = shownSlot(), {ink, pair, word} = inkOf(slot);
    root.style.setProperty('--ink', ink); root.style.setProperty('--pair', pair); root.style.setProperty('--ink-word', word);
    const P = pageSteps(), marks = Array.from({length: P}, (_, col) => col).filter(col => onBeat(ui.page * P + col));
    for (const [i, t] of ruler.entries()) {
      const col = marks[i];
      t.hidden = col == null; t.dataset.col = col == null ? '' : String(col);
      if (col != null) { t.textContent = String(ui.page * P + col + 1); t.style.left = (l.sx + col * l.pitch) + 'px'; }
    }
    for (const s of sels) s.remove();
    sels = [];
    const selNow = new Set<string>();
    rows.forEach((row, v) => {
      const len = laneLength(p, v), mute = muted(v), isVoice = v === ui.voice, m = machine();
      const soloOut = mute && !m?.voices[v]?.mute;
      row.name.classList.toggle('on', isVoice); row.name.classList.toggle('muted', !isVoice && !mute); row.name.classList.toggle('off', !isVoice && mute);
      row.name.setAttribute('aria-pressed', String(isVoice));
      const src = pad(v), state = src.kind === 'sample' ? src.missing ? 'missing' : src.loading ? 'loading' : 'ready' : importing(v) ? 'loading' : '';
      if (row.own.dataset.state !== state) {
        row.own.dataset.state = state; row.own.hidden = !state;
        row.name.setAttribute('aria-label', VOICE_NAMES[v] + (state === 'ready' ? ', your sound' : state === 'missing' ? ', your sound is missing' : state === 'loading' ? ', loading your sound' : ''));
      }
      row.tag.hidden = !m?.voices[v]?.mute;
      if (!row.tag.hidden) row.tag.style.left = (NAME_X + row.name.offsetWidth + 6) + 'px';
      const own = p.lanes[v]?.length;
      row.len.hidden = !(own != null && own < cols);
      if (!row.len.hidden) { row.len.textContent = String(own); row.len.style.color = word; }
      const endCol = own != null && own < cols ? own - 1 - ui.page * P : -1;
      row.end.hidden = !(endCol >= 0 && endCol < P);
      if (!row.end.hidden) row.end.style.left = (l.sx + endCol * l.pitch + l.cw + 2) + 'px';
      row.cells.forEach((cell, col) => {
        cell.el.hidden = col >= P;
        const at = ui.page * P + col, beyond = at >= cols, s = beyond ? null : stepAt(p, v, at % len), echo = !!s && at >= len;
        const selected = !!s && !echo && isSelected(v, at);
        const sig = beyond ? 'x' : s ? JSON.stringify([s, echo, mute]) : onBeat(at) ? 'b' : 'r';
        const nudgePx = s ? Math.round((s.nudge || 0) / STEP_TICKS * l.pitch) : 0;
        if (selected) {
          const key = v + ':' + at, o = place(el(doc, 'span', 'dm-sel', grid), cell.x + nudgePx - 4, rowY(v) - 4, l.cw + 8, l.ch + 8);
          sels.push(o); selNow.add(key);
          // Newly selected: the outline pops in, flat (--note-dur on --note-ease).
          if (!selShown.has(key) && !reduced()) o.animate([{opacity: 0, transform: 'scale(.86)'}, {opacity: 1, transform: 'none'}], {duration: 240, easing: EASE});
        }
        cell.el.setAttribute('aria-selected', String(selected));
        if (sig !== cell.sig) syncCell(cell, s, sig, beyond, echo, at, soloOut || mute, nudgePx);
        cell.hit?.classList.toggle('sel', selected);
      });
    });
    selShown = selNow;
    describeCells();
    syncPlayhead();
    if (drag?.kind === 'move') syncGhosts();
  }
  /** A step drawn again (only when what it shows changed). */
  function syncCell(cell: Cell, s: DrumStep | null, sig: string, beyond: boolean, echo: boolean, at: number, mute: boolean, nudgePx: number): void {
    const l = L!;
    cell.sig = sig;
    cell.el.classList.toggle('beyond', beyond);
    cell.rest.classList.toggle('beat', onBeat(at));
    cell.rest.hidden = !!s || beyond;
    cell.hit?.remove(); cell.hit = null;
    if (!s) return;
    const hit = cell.hit = el(doc, 'span', hitClass(s, echo, mute), cell.el);
    hit.style.height = Math.max(5, Math.round(l.ch * s.velocity)) + 'px';
    hit.style.width = l.cw + 'px';
    hit.style.left = nudgePx + 'px';
    for (let k = 0; k < (s.ratchet || 1); k++) el(doc, 'i', '', hit);
    if (s.locks && Object.keys(s.locks).length && !echo) el(doc, 'span', 'dm-lock', hit);
  }
  function describeCells(): void {
    const p = shown();
    rows.forEach((row, v) => row.cells.forEach((cell, col) => cell.el.setAttribute('aria-label', describeStep(p, v, ui.page * pageSteps() + col))));
  }

  // ----- The playhead: each row's step, the ruler's figure, hits that sound flip to cream and grow by velocity.
  let playCols: (number | null)[] = Array(VOICES).fill(null);
  const sounding = new Map<string, number>();
  function playheadCol(v: number): number | null {
    const view = client.view; if (!view || view.pattern == null || view.pattern !== shownSlot()) return null;
    const step = view.steps[v]; if (step == null) return null;
    const p = shown(), len = laneLength(p, v), cols = columns(p), base = patternStep();
    // A row of its own length shows its loop's repeats along the pattern: the playhead is in the pattern's column.
    const col = base != null && len < cols && (p.lanes[v]?.rate ?? 1) === 1 && base % len === step ? base : step;
    return col >= ui.page * pageSteps() && col < (ui.page + 1) * pageSteps() ? col - ui.page * pageSteps() : null;
  }
  /** The column a lane step sounds in on this page: a hit can arrive before the view that moves the playhead to it,
      so it is placed by its own step (a row of its own length: the repeat at or after the pattern's playhead). */
  function hitCol(v: number, step: number): number | null {
    const view = client.view; if (view && view.pattern != null && view.pattern !== shownSlot()) return null;
    const p = shown(), len = laneLength(p, v), cols = columns(p);
    let col = step;
    if (len < cols) {
      const base = patternStep() ?? 0;
      col = -1;
      for (let k = 0; k <= len; k++) { const c = (base + k) % cols; if (c % len === step) { col = c; break; } }
      if (col < 0) return null;
    }
    return col >= ui.page * pageSteps() && col < (ui.page + 1) * pageSteps() ? col - ui.page * pageSteps() : null;
  }
  function patternStep(): number | null {
    const view = client.view, p = shown(); if (!view) return null;
    for (let v = 0; v < VOICES; v++) if (laneLength(p, v) === p.length && (p.lanes[v]?.rate ?? 1) === 1 && view.steps[v] != null) return view.steps[v];
    return view.steps[0] ?? null;
  }
  function syncPlayhead(): void {
    if (mode !== 'pattern' || !rows.length) return;
    const l = L!, base = patternStep(), view = client.view, playing = !!view && view.pattern === shownSlot();
    // The page follows the playhead while playing (not while painting).
    if (playing && base != null && ui.followPage && !drag && client.transport.playing) {
      const page = Math.floor(base / pageSteps());
      if (page !== ui.page && page < pages(shown())) { ui.page = page; syncSettings(); syncGrid(); return; }
    }
    const col = playing && base != null && Math.floor(base / pageSteps()) === ui.page ? base % pageSteps() : null;
    for (const t of ruler) t.hidden = !t.dataset.col || col === Number(t.dataset.col);
    rulerNow.hidden = col == null;
    if (col != null) {
      rulerNow.textContent = String(ui.page * pageSteps() + col + 1);
      rulerNow.style.left = (l.sx + col * l.pitch) + 'px';
      rulerNow.style.color = client.transport.recording ? NoteDeal.current.on.panel.ink(RECORD_INK) : popInk();
    }
    for (let v = 0; v < VOICES; v++) {
      const next = playing ? playheadCol(v) : null, prev = playCols[v];
      if (next === prev) continue;
      if (prev != null) { const c = rows[v].cells[prev]; c.rest.classList.remove('now'); unsound(v, prev); }
      if (next != null) rows[v].cells[next].rest.classList.add('now');
      playCols[v] = next;
    }
  }
  function unsound(v: number, col: number): void {
    const key = v + ':' + col; if (!sounding.has(key)) return;
    sounding.delete(key);
    const hit = rows[v]?.cells[col]?.hit; if (!hit) return;
    hit.classList.remove('now'); for (const i of hit.children) i.classList.remove('now');
  }
  function onHit(h: DrumHitEvent): void {
    if (h.live) liveHit(h);
    if (mode !== 'pattern' || !rows.length || h.step == null) return;
    const col = hitCol(h.voice, h.step); if (col == null) return;
    const cell = rows[h.voice].cells[col], hit = cell.hit;
    if (!hit || hit.classList.contains('muted')) return;
    // Cream at once (the timeline's pop), each ratchet sliver in its turn.
    const key = h.voice + ':' + col, n = (sounding.get(key) ?? 0) + 1;
    sounding.set(key, n);
    hit.classList.add('now');
    const slivers = hit.querySelectorAll('i');
    slivers[Math.min(n, slivers.length) - 1]?.classList.add('now');
    if (n === 1 && !reduced()) {
      const v = Math.max(0, Math.min(1, h.velocity));
      hit.animate([{transform: `scale(${1 + .04 * v}, ${1 + .06 + .14 * v})`}, {transform: 'none'}], {duration: 120, easing: EASE});
    }
  }
  function liveHit(h: DrumHitEvent): void {
    // The voice's name swaps to the pattern's ink for 160 ms (also while stopped: an audition).
    const name = rows[h.voice]?.name;
    if (name && mode === 'pattern') {
      name.style.color = inkOf(shownSlot()).ink;
      later(() => { name.style.color = ''; }, 160);
    }
    if (mode !== 'pattern') return;
    const col = playCols[h.voice]; if (col == null) return;
    const cell = rows[h.voice].cells[col];
    if (cell.hit || reduced()) return;
    if (h.step != null && cell.el.querySelector('.dm-ghost')) return;
    // A step heard as it was added or picked (an audition) is not a hit at the playhead.
    if (h.voice === auditioned.voice && now() - auditioned.t < 400) return;
    // An empty step under the playhead fills from its dot to the velocity's height, peaks at 40 ms and eases back.
    const l = L!, ghost = el(doc, 'span', 'dm-hit dm-ghost', cell.el);
    ghost.style.width = l.cw + 'px'; ghost.style.height = Math.max(5, Math.round(l.ch * h.velocity)) + 'px'; el(doc, 'i', '', ghost);
    const peak = 1 + .06 + .14 * h.velocity;
    ghost.animate([{transform: 'scaleY(.14)', offset: 0}, {transform: `scaleY(${peak})`, offset: .25}, {transform: 'none', offset: 1}],
      {duration: 160, easing: EASE}).finished.then(() => ghost.remove(), () => ghost.remove());
  }

  // ----- Pointer on the grid (a step sequencer's): a click adds a step on an empty cell, or selects a hit (and sounds it,
  // however often it is clicked; ⇧ adds to the selection, ⌘ toggles one in or out); only a double-click (the platform's
  // dblclick) takes a hit out, and one on an empty cell leaves the step its first click added; a drag from anywhere draws a
  // selection rectangle (⇧/⌘ add to the selection), or, from a selected hit, moves the selection (one gesture, a ghost
  // where it lands); ⌥-drag paints (on or off as the first cell decides). What is added or selected by a click sounds.
  type Picked = {voice: number; at: number};
  type Drag = {id: number; x: number; y: number; first: {voice: number; col: number} | null; kind: 'pending' | 'rect' | 'move' | 'paint' | 'erase';
    gesture: number; seen: Set<string>; start: DrumStep | null; wasSelected: boolean; shift: boolean; meta: boolean; lastX: number; lastY: number;
    base: Picked[]; delta: [number, number]; clicks: number};
  let drag: Drag | null = null, pointerFocus = false, marquee: HTMLElement | null = null, ghosts: HTMLElement[] = [];
  /** The last click on a step (a double-click on the step its first click added keeps it: a double-click adds). */
  let lastClick: {voice: number; at: number; t: number; added: boolean} | null = null;
  const now = (): number => win.performance.now();
  function cellAt(e: PointerEvent | MouseEvent): {voice: number; col: number} | null {
    const l = L!, r = grid.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top;
    for (let v = 0; v < VOICES; v++) {
      const top = rowY(v); if (y < top - 3 || y > top + l.ch + 3) continue;
      const col = Math.floor((x - l.sx + 3) / l.pitch);
      if (col >= 0 && col < pageSteps() && x <= l.sx + col * l.pitch + l.cw + 3) return {voice: v, col};
      return null;
    }
    return null;
  }
  /** The row nearest the pointer (a move across rows). */
  function voiceAtY(e: PointerEvent): number {
    const l = L!, y = e.clientY - grid.getBoundingClientRect().top;
    let best = 0;
    for (let v = 1; v < VOICES; v++) if (Math.abs(rowY(v) + l.ch / 2 - y) < Math.abs(rowY(best) + l.ch / 2 - y)) best = v;
    return best;
  }
  const stepFor = (voice: number, col: number): {at: number; s: DrumStep | null; beyond: boolean; echo: boolean} => {
    const p = shown(), at = ui.page * pageSteps() + col, len = laneLength(p, voice);
    return {at: at % len, s: at < columns(p) ? stepAt(p, voice, at % len) : null, beyond: at >= columns(p), echo: at >= len};
  };

  // ----- The selection: steps of the shown pattern, by voice (lane steps; never a row's repeats).
  const selList = (): Picked[] => (ui.selection || []).flatMap(r => r.steps.map(at => ({voice: r.voice, at})));
  function setSelection(list: Picked[]): void {
    const by = new Map<number, Set<number>>();
    for (const {voice, at} of list) { let s = by.get(voice); if (!s) by.set(voice, s = new Set()); s.add(at); }
    const sel = [...by.entries()].sort((a, b) => a[0] - b[0]).map(([voice, s]) => ({voice, steps: [...s].sort((a, b) => a - b)}));
    ui.selection = sel.length ? sel : null;
    if (ui.selection) {
      ui.scope = 'steps';
      // The voice's sound shows a voice of the selection.
      if (!ui.selection.some(r => r.voice === ui.voice)) ui.voice = ui.selection[0].voice;
    }
  }
  const isSelected = (voice: number, at: number): boolean => !!ui.selection?.some(r => r.voice === voice && r.steps.includes(at));
  /** The selected steps that are there in the shown pattern, by voice. */
  const selectedRows = (): {voice: number; steps: number[]}[] => {
    const p = shown();
    return (ui.selection || []).map(r => ({voice: r.voice, steps: r.steps.filter(at => !!stepAt(p, r.voice, at))})).filter(r => r.steps.length);
  };
  const selectedCount = (): number => selectedRows().reduce((n, r) => n + r.steps.length, 0);
  /** The first selected step (its values show in the inspector). */
  const firstPicked = (): (Picked & {s: DrumStep}) | null => {
    const r = selectedRows()[0]; if (!r) return null;
    return {voice: r.voice, at: r.steps[0], s: stepAt(shown(), r.voice, r.steps[0])!};
  };

  // ----- Hearing what is added or picked: the pads' path (drumHit), at the step's velocity, stopped or playing. Not
  // while recording (a live pad records where the playhead is), nor for a voice muted or soloed out.
  let auditioned = {voice: -1, t: 0};
  function audition(voice: number, velocity: number): void {
    if (muted(voice) || client.transport.recording) return;
    auditioned = {voice, t: now()};
    client.hit(PADS[voice], Math.max(0.05, Math.min(1, velocity)), {quantize: ui.quantize, strength: 1, erase: false});
  }

  function gridDown(e: PointerEvent): void {
    if (e.button !== 0 || (e.target as HTMLElement).closest('.dm-vname')) return;
    const at = cellAt(e), info = at ? stepFor(at.voice, at.col) : null;
    e.preventDefault();
    if (at) ui.cursor = {...at};
    ui.keyboard = false; pointerFocus = true;
    grid.focus({preventScroll: true}); pointerFocus = false;
    const cell = at && !info!.beyond ? at : null, lit = cell ? info!.s : null;
    const kind: Drag['kind'] = e.altKey && cell ? (lit ? 'erase' : 'paint') : 'pending';
    drag = {id: e.pointerId, x: e.clientX, y: e.clientY, first: cell, kind, gesture: client.gesture(), seen: new Set(cell ? [cell.voice + ':' + cell.col] : []),
      start: lit, wasSelected: !!lit && !info!.echo && isSelected(cell!.voice, info!.at), shift: e.shiftKey, meta: e.metaKey,
      lastX: e.clientX, lastY: e.clientY, base: [], delta: [0, 0], clicks: e.detail || 1};
    try { grid.setPointerCapture(e.pointerId); } catch { /* the drag still follows over the grid */ }
    if (kind === 'paint' && cell) { paintCell(cell, true, true); audition(cell.voice, ui.lastVelocity[cell.voice]); }
    else if (kind === 'erase' && cell) paintCell(cell, false, false);
    else if (cell && lit) rows[cell.voice].cells[cell.col].hit?.classList.add('pressed');
  }
  function paintCell(at: {voice: number; col: number}, on: boolean, born: boolean, gesture?: number): void {
    const {at: step, s} = stepFor(at.voice, at.col);
    if (on === !!s) return;
    ui.voice = at.voice;
    send({kind: 'paint', pattern: shownSlot(), voice: at.voice, steps: [step], on, velocity: ui.lastVelocity[at.voice]}, gesture ?? drag?.gesture);
    if (born && on && !reduced()) {
      // A painted hit rises from its dot to its height in the press-in's steps (200 ms).
      queueMicrotask(() => rows[at.voice]?.cells[at.col]?.hit?.animate([{transform: 'scaleY(.15)'}, {transform: 'none'}], {duration: 200, easing: 'steps(4, end)'}));
    }
  }
  function gridMove(e: PointerEvent): void {
    const at = cellAt(e);
    if (!drag) { setHover(at); return; }
    if (e.pointerId !== drag.id) return;
    // The button came up where no pointerup reached us (the capture was lost): the drag ends here, nothing more paints.
    if (!(e.buttons & 1)) { gridCancel(e); return; }
    const dx = e.clientX - drag.x, dy = e.clientY - drag.y, l = L!;
    if (drag.kind === 'pending') {
      if (Math.hypot(dx, dy) < 4) return;
      if (drag.first) rows[drag.first.voice].cells[drag.first.col].hit?.classList.remove('pressed');
      if (drag.wasSelected && !drag.shift && !drag.meta) {
        drag.kind = 'move'; root.classList.add('dm-moving');
      } else {
        drag.kind = 'rect'; drag.base = drag.shift || drag.meta ? selList() : [];
        marquee = el(doc, 'span', 'dm-marquee', grid);
      }
    }
    if (drag.kind === 'rect') { sweep(e); return; }
    if (drag.kind === 'move') {
      const [dv, dc] = clampMove(voiceAtY(e) - drag.first!.voice, Math.round(dx / l.pitch));
      if (dv !== drag.delta[0] || dc !== drag.delta[1]) { drag.delta = [dv, dc]; syncGhosts(); }
      return;
    }
    // ⌥-paint: every cell on the way from the last pointer position, so a quick stroke leaves no holes.
    const fromX = drag.lastX, fromY = drag.lastY, n = Math.max(1, Math.ceil(Math.hypot(e.clientX - fromX, e.clientY - fromY) / 6));
    drag.lastX = e.clientX; drag.lastY = e.clientY;
    for (let i = 1; i <= n; i++) {
      const c = cellAt({clientX: fromX + (e.clientX - fromX) * i / n, clientY: fromY + (e.clientY - fromY) * i / n} as MouseEvent);
      if (!c || stepFor(c.voice, c.col).beyond) continue;
      const key = c.voice + ':' + c.col; if (drag.seen.has(key)) continue;
      drag.seen.add(key);
      paintCell(c, drag.kind === 'paint', drag.kind === 'paint');
    }
  }
  /** The rectangle: a flat outline from where the drag began; every hit it touches is selected (with ⇧ or ⌘, added). */
  function sweep(e: PointerEvent): void {
    const d = drag!, l = L!, r = grid.getBoundingClientRect();
    const x0 = Math.min(d.x, e.clientX) - r.left, x1 = Math.max(d.x, e.clientX) - r.left;
    const y0 = Math.min(d.y, e.clientY) - r.top, y1 = Math.max(d.y, e.clientY) - r.top;
    if (marquee) { marquee.style.left = x0 + 'px'; marquee.style.top = y0 + 'px'; marquee.style.width = (x1 - x0) + 'px'; marquee.style.height = (y1 - y0) + 'px'; }
    const picked = [...d.base];
    for (let v = 0; v < VOICES; v++) {
      const top = rowY(v); if (top + l.ch < y0 || top > y1) continue;
      for (let col = 0; col < pageSteps(); col++) {
        const left = l.sx + col * l.pitch; if (left + l.cw < x0 || left > x1) continue;
        const {at, s, beyond, echo} = stepFor(v, col);
        if (s && !beyond && !echo) picked.push({voice: v, at});
      }
    }
    const before = JSON.stringify(ui.selection);
    setSelection(picked);
    if (JSON.stringify(ui.selection) !== before) { syncGrid(); syncSide(); }
  }
  /** A move of the selection by rows and steps, kept whole inside the grid: every step lands on a row and inside its
      row's length (a row too short for it keeps the selection on its rows). */
  function clampMove(dv: number, dc: number): [number, number] {
    const list = selectedRows(); if (!list.length) return [0, 0];
    const p = shown(), lo = list[0].voice, hi = list[list.length - 1].voice;
    dv = Math.max(-lo, Math.min(VOICES - 1 - hi, dv));
    const range = (a: number): [number, number] => {
      let min = -Infinity, max = Infinity;
      for (const r of list) { const len = Math.min(maxSteps(), laneLength(p, r.voice + a)); for (const at of r.steps) { min = Math.max(min, -at); max = Math.min(max, len - 1 - at); } }
      return [min, max];
    };
    let [min, max] = range(dv);
    if (min > max) { dv = 0; [min, max] = range(0); }
    return [dv, Math.max(min, Math.min(max, dc))];
  }
  /** Where a move lands: each step's ghost there (on this page), the steps themselves dimmed. */
  function syncGhosts(): void {
    for (const g of ghosts) g.remove();
    ghosts = [];
    for (const c of grid.querySelectorAll('.dm-hit.moving')) c.classList.remove('moving');
    if (!drag || drag.kind !== 'move') return;
    const l = L!, p = shown(), [dv, dc] = drag.delta;
    for (const r of selectedRows()) for (const at of r.steps) {
      const s = stepAt(p, r.voice, at)!, from = at - ui.page * pageSteps(), col = at + dc - ui.page * pageSteps(), v = r.voice + dv;
      if (from >= 0 && from < pageSteps() && (dv || dc)) rows[r.voice].cells[from].hit?.classList.add('moving');
      if (col < 0 || col >= pageSteps()) continue;
      const h = Math.max(5, Math.round(l.ch * s.velocity)), nudgePx = Math.round((s.nudge || 0) / STEP_TICKS * l.pitch);
      ghosts.push(place(el(doc, 'span', 'dm-move-ghost', grid), l.sx + col * l.pitch + nudgePx, rowY(v) + l.ch - h, l.cw, h));
    }
  }
  /** The selection moved: one setLaneSteps per row it leaves or reaches, all in one gesture (one undo step). */
  function commitMove(dv: number, dc: number, g: number): void {
    if (!dv && !dc) return;
    const p = shown(), slot = shownSlot();
    const moving = selectedRows().flatMap(r => r.steps.map(at => ({voice: r.voice, at, s: stepAt(p, r.voice, at)!})));
    if (!moving.length) return;
    const affected = [...new Set(moving.flatMap(m => [m.voice, m.voice + dv]))].sort((a, b) => a - b);
    for (const v of affected) {
      const out = new Set(moving.filter(m => m.voice === v).map(m => m.at));
      const into = moving.filter(m => m.voice + dv === v).map(m => ({...m.s, at: m.at + dc}));
      const taken = new Set(into.map(s => s.at));
      const keep = (p.lanes[v]?.steps || []).filter(s => !out.has(s.at) && !taken.has(s.at));
      send({kind: 'setLaneSteps', pattern: slot, voice: v, steps: [...keep, ...into].sort((a, b) => a.at - b.at)}, g);
    }
    setSelection(moving.map(m => ({voice: m.voice + dv, at: m.at + dc})));
  }
  /** ⌥ and an arrow: the selection a step along, or a row up or down. */
  function moveBy(dv: number, dc: number): void {
    const [a, b] = clampMove(dv, dc);
    if (a !== dv || b !== dc) return;
    commitMove(a, b, client.gesture());
    syncAll();
  }
  /** Delete or Backspace: the selected steps go, in one gesture. */
  function deleteSelection(): boolean {
    const list = selectedRows(); if (!list.length) return false;
    const g = client.gesture();
    for (const r of list) send({kind: 'paint', pattern: shownSlot(), voice: r.voice, steps: r.steps, on: false}, g);
    ui.selection = null; syncAll();
    return true;
  }
  function gridUp(e: PointerEvent): void {
    const d = drag; if (!d || e.pointerId !== d.id) return;
    endDrag();
    if (d.kind === 'pending') { d.clicks = Math.max(d.clicks, e.detail || 0); click(d); }
    else if (d.kind === 'move') { commitMove(d.delta[0], d.delta[1], d.gesture); syncAll(); }
    setHover(cellAt(e));
  }
  /** A drag that ends without its pointerup (cancelled, or its capture lost): a paint keeps what it did, a rectangle
      its selection; a move moves nothing. */
  function gridCancel(e: PointerEvent): void {
    if (drag && e.pointerId === drag.id) endDrag();
  }
  /** Esc during a drag: a rectangle gives the selection back as it was, a move moves nothing. */
  function abortDrag(): boolean {
    const d = drag; if (!d || (d.kind !== 'rect' && d.kind !== 'move')) return false;
    try { grid.releasePointerCapture(d.id); } catch { /* not held */ }
    endDrag();
    if (d.kind === 'rect') { setSelection(d.base); syncAll(); }
    return true;
  }
  function endDrag(): void {
    drag = null;
    for (const c of grid.querySelectorAll('.pressed')) c.classList.remove('pressed');
    marquee?.remove(); marquee = null;
    root.classList.remove('dm-moving');
    syncGhosts();
    ui.followPage = true;
  }
  /** A click (no drag): on an empty step it adds one and selects it; on a hit it selects it; on nothing, lets go. */
  function click(d: Drag): void {
    const c = d.first, t = now();
    if (!c) { if (!d.shift && !d.meta && ui.selection) { ui.selection = null; syncAll(); } return; }
    const {at, s} = stepFor(c.voice, c.col);
    if (s) {
      // A hit is never removed by a click: clicked again, slowly or not, it is selected and sounds again (a
      // double-click's second click sounds nothing more; its dblclick removes the hit, gridDouble).
      const justAdded = !!lastClick && lastClick.added && lastClick.voice === c.voice && lastClick.at === at && t - lastClick.t < 450;
      const second = d.clicks >= 2 || justAdded;
      ui.lastVelocity[c.voice] = s.velocity;
      if (d.meta) {
        setSelection(isSelected(c.voice, at) ? selList().filter(p => !(p.voice === c.voice && p.at === at)) : [...selList(), {voice: c.voice, at}]);
        if (isSelected(c.voice, at)) audition(c.voice, s.velocity);
      } else if (d.shift) {
        setSelection([...selList(), {voice: c.voice, at}]); audition(c.voice, s.velocity);
      } else {
        setSelection([{voice: c.voice, at}]);
        if (!second) audition(c.voice, s.velocity);
      }
      ui.voice = c.voice;
      // The step this click's predecessor added keeps that mark, so the dblclick that follows leaves it.
      if (!justAdded) lastClick = {voice: c.voice, at, t, added: false};
    } else {
      paintCell(c, true, true, client.gesture());
      setSelection(d.shift || d.meta ? [...selList(), {voice: c.voice, at}] : [{voice: c.voice, at}]);
      ui.voice = c.voice;
      audition(c.voice, ui.lastVelocity[c.voice]);
      lastClick = {voice: c.voice, at, t, added: true};
    }
    syncAll();
  }
  /** A double-click (the platform's timing) on a hit removes it, unless its first click added it (that leaves one). */
  function gridDouble(e: MouseEvent): void {
    if (e.button !== 0 || e.altKey || e.shiftKey || e.metaKey || e.ctrlKey) return;
    const c = cellAt(e); if (!c) return;
    const {at, s, beyond} = stepFor(c.voice, c.col); if (!s || beyond) return;
    if (lastClick && lastClick.added && lastClick.voice === c.voice && lastClick.at === at && now() - lastClick.t < 450) return;
    paintCell(c, false, false, client.gesture());
    setSelection(selList().filter(p => !(p.voice === c.voice && p.at === at)));
    lastClick = null;
    syncAll();
  }
  function selectStep(voice: number, at: number, add: boolean): void {
    setSelection(add ? [...selList(), {voice, at}] : [{voice, at}]);
    ui.voice = voice; ui.scope = 'steps';
    syncAll();
  }
  // An empty slot offers a starting beat. Once it has music, the same menu only edits dynamics.
  function grooveItems(): MenuItem[] {
    const p = shown(), slot = p.slot;
    if (!p.lanes.some(l => l.steps?.length)) {
      return [{title: 'Start a beat'}, ...GROOVES.map(g => ({
        label: g.name, hint: 'Editable steps · ' + (p.swing === 50 ? g.swing : p.swing) + '% swing',
        run() {
          if (shownSlot() !== slot) return;
          const pattern = startGroove(shown(), g, barSteps());
          if (pattern) send({kind: 'paste', to: slot, pattern});
        },
      }))];
    }
    const selected = selectedRows(), voice = ui.voice;
    const targets = selected.length ? selected : [{voice, steps: (p.lanes[voice]?.steps ?? [])
      .filter(s => s.at < laneLength(p, voice)).map(s => s.at)}];
    const count = targets.reduce((n, t) => n + t.steps.length, 0);
    if (!count) return [{title: 'Select hits or a row'}, {label: 'Choose an empty pattern for starter beats', disabled: true, run() {}}];
    const item = (label: string, shape: Shape, several = false): MenuItem => ({
      label, disabled: several && !targets.some(r => r.steps.length >= 2),
      run() {
        if (shownSlot() !== slot) return;
        const g = client.gesture(), now = shown();
        for (const row of targets) {
          const before = now.lanes[row.voice]?.steps ?? [];
          const steps = shapeHits(before, row.steps, shape);
          if (steps.some((s, i) => s.velocity !== before[i].velocity))
            send({kind: 'setLaneSteps', pattern: slot, voice: row.voice, steps}, g);
        }
      },
    });
    return [{title: selected.length ? (count === 1 ? 'Selected hit' : count + ' selected hits') : VOICE_NAMES[voice] + ' row'},
      item('Ghost · 36%', 'ghost'), item('Even · 80%', 'even'), item('Accent · 96%', 'accent'), '-',
      item('Alternate strong and soft', 'alternate', true), item('Build up', 'rise', true), item('Fade out', 'fall', true)];
  }
  function gridContext(e: MouseEvent): void {
    const at = cellAt(e); if (!at) return;
    e.preventDefault();
    const {at: step, s} = stepFor(at.voice, at.col);
    if (s) {
      if (!isSelected(at.voice, step)) selectStep(at.voice, step, false);
      openMenu({x: e.clientX, y: e.clientY}, grooveItems(), {label: 'Hit velocity'});
    }
  }
  function gridKey(e: KeyboardEvent): void {
    if (e.metaKey || e.ctrlKey) return;
    const c = ui.cursor, move = e.key === 'ArrowLeft' ? [0, -1] : e.key === 'ArrowRight' ? [0, 1] : e.key === 'ArrowUp' ? [-1, 0] : e.key === 'ArrowDown' ? [1, 0] : null;
    if (e.altKey) {
      // ⌥ and an arrow: the selection moves (a step along, a row up or down).
      if (move && ui.selection) { e.preventDefault(); e.stopPropagation(); moveBy(move[0], move[1]); }
      return;
    }
    if (move || e.key === 'Enter' || e.key === 'Delete' || e.key === 'Backspace') ui.keyboard = true;
    if (move) {
      e.preventDefault(); e.stopPropagation();
      ui.cursor = {voice: (c.voice + move[0] + VOICES) % VOICES, col: (c.col + move[1] + pageSteps()) % pageSteps()};
      syncCursor(); setHover(ui.cursor); return;
    }
    if (e.key === 'Enter') {
      // As a click: an empty step is added and selected; a hit is selected for the inspector (⇧ adds it), whose
      // Velocity, Chance, Nudge, Ratchet, Condition and the voice's knobs (a lock) come next in Tab order. Either sounds.
      e.preventDefault(); e.stopPropagation();
      const {at, s, beyond} = stepFor(c.voice, c.col);
      if (beyond) return;
      if (s) { selectStep(c.voice, at, e.shiftKey); audition(c.voice, s.velocity); }
      else {
        paintCell(c, true, true, client.gesture());
        setSelection(e.shiftKey ? [...selList(), {voice: c.voice, at}] : [{voice: c.voice, at}]);
        audition(c.voice, ui.lastVelocity[c.voice]); syncAll();
      }
      syncCursor();
      return;
    }
    if (e.key === 'Delete' || e.key === 'Backspace') {
      // The selection goes; with none, the step under the cursor.
      e.preventDefault(); e.stopPropagation();
      if (deleteSelection()) return;
      const {s} = stepFor(c.voice, c.col);
      if (s) paintCell(c, false, false, client.gesture());
    }
  }
  function syncCursor(): void {
    for (const x of grid.querySelectorAll('.dm-cell.cursor')) x.classList.remove('cursor');
    const cell = rows[ui.cursor.voice]?.cells[ui.cursor.col];
    // The keyboard's cursor only: a click that focuses the grid shows none.
    if (cell && doc.activeElement === grid && ui.keyboard) { cell.el.classList.add('cursor'); grid.setAttribute('aria-activedescendant', cell.el.id); }
    else grid.removeAttribute('aria-activedescendant');
  }

  // ===== The glyph key: the marks a step can carry; over a step, that step in words. A line of its own under the grid.
  let keyLine: HTMLElement, readoutLine: HTMLElement;
  function buildKey(): void {
    const c = section('key', main);
    c.classList.add('dm-keyrow');
    keyLine = el(doc, 'div', 'dm-key', c);
    keyLine.setAttribute('aria-hidden', 'true');
    // Each mark and its word, in a line that wraps where the view is narrow.
    for (const [kind, label] of [['vel', 'Velocity'], ['chance', 'Chance'], ['ratchet', 'Ratchet'], ['cond', 'Condition'], ['lock', 'Locked sound'], ['nudge', 'Nudge'], ['len', 'Own length']] as const) {
      const item = el(doc, 'span', 'dm-keyitem', keyLine), sw = el(doc, 'span', 'dm-swatch ' + kind, item);
      const b = (left: number, h: number, w?: number): HTMLElement => { const e = el(doc, 'span', 'b', sw); e.style.left = left + 'px'; e.style.height = h + 'px'; if (w != null) e.style.width = w + 'px'; return e; };
      if (kind === 'vel') { b(0, 14); b(6, 7); }
      else if (kind === 'ratchet') { for (const k of [0, 4, 8]) b(k, 14, 3); }
      else if (kind === 'nudge') { el(doc, 'span', 'rest-mini', sw); b(5, 14); }
      else if (kind === 'len') b(0, 14, 2);
      else { const e = b(0, 14, 11); if (kind === 'lock') el(doc, 'span', 'lock', e); }
      el(doc, 'span', 't12 muted', item, label);
    }
    readoutLine = el(doc, 'span', 't12 muted dm-readout', c);
    readoutLine.setAttribute('aria-live', 'polite'); readoutLine.hidden = true;
  }
  function setHover(at: {voice: number; col: number} | null): void {
    if (mode !== 'pattern' || !readoutLine) return;
    ui.hover = at;
    const words = at ? describeStep(shown(), at.voice, ui.page * pageSteps() + at.col) : null;
    readoutLine.hidden = !words; keyLine.hidden = !!words;
    if (words && readoutLine.textContent !== words) readoutLine.textContent = words;
  }

  // ===== The voice's sound and the selected step: two inspectors of kit controls (side by side when there is room;
  // in the wide layout, a column at the right).
  type Dial = {el: HTMLElement; sync(): void};
  let voiceTitle: HTMLElement, latches: {el: HTMLButtonElement; sync(): void}[] = [], voiceKnobs: Dial[] = [];
  /** The voice's sound (your own sounds): its name in a window, then Load a sound… / Replace… and Use the kit's sound. */
  let soundLine: HTMLElement | null = null, soundWin: {el: HTMLElement; set(t: string): void} | null = null, soundState = '', soundText = '';
  let loadKey: HTMLButtonElement | null = null, kitSoundKey: HTMLButtonElement | null = null;
  const soundFit = new ResizeObserver(() => { if (alive) syncSound(); });
  let stepTitle: HTMLElement, stepDesc: HTMLElement, stepParts: HTMLElement, velocity: Dial, chance: Dial, nudge: Dial;
  let ratchetPick: ReturnType<typeof picker<number>>, condPick: ReturnType<typeof picker<string>>;
  /** The voice's selected steps (the voice knobs lock their values on them). */
  const selectedSteps = (): number[] => selectedRows().find(r => r.voice === ui.voice)?.steps ?? [];
  const firstSelected = (): DrumStep | null => { const s = selectedSteps(); return s.length ? stepAt(shown(), ui.voice, s[0]) : null; };
  function buildSide(): void {
    const c = section('side', L!.wide ? side : page);
    el(doc, 'span', 'dm-rule', c);
    const voice = el(doc, 'div', 'dm-voice', c), step = el(doc, 'div', 'dm-step', c);
    const vh = el(doc, 'div', 'dm-ihead', voice);
    voiceTitle = el(doc, 'span', 't18 dm-ititle', vh);
    const ms = el(doc, 'div', 'dm-ms', vh); ms.setAttribute('role', 'group'); ms.setAttribute('aria-label', 'Mute and solo');
    latches = (['mute', 'solo'] as const).map(kind => {
      const lt = latch(kind === 'mute' ? 'Mute' : 'Solo', {compact: true,
        on: () => !!machine()?.voices[ui.voice]?.[kind],
        set: on => send({kind: 'setVoice', voice: ui.voice, change: kind === 'mute' ? {mute: on} : {solo: on}})});
      lt.el.dataset.act = kind; ms.append(lt.el);
      return lt;
    });
    soundLine = null; soundWin = null; soundState = ''; soundText = ''; soundFit.disconnect();
    if (client.sample) {
      soundLine = el(doc, 'div', 'dm-sound', voice);
      const keysRow = el(doc, 'div', 'dm-sound-keys', soundLine);
      loadKey = kitKey('Load a sound…', {compact: true, run: () => void loadSound(ui.voice)});
      kitSoundKey = kitKey('Use the kit\u2019s sound', {compact: true, run: () => void sampleDo({kind: 'clearPadSample', voice: ui.voice})});
      keysRow.append(loadKey, kitSoundKey);
      soundFit.observe(soundLine);
    }
    const vk = el(doc, 'div', 'dm-knobs', voice);
    voiceKnobs = KNOB_ORDER.map(param => {
      const k = dial({
        label: PARAM_LABEL[param], min: PARAM_RANGE[param][0], max: PARAM_RANGE[param][1], bipolar: param === 'pan' || param === 'tune', step: param === 'tune' ? 1 : undefined,
        read: () => {
          const s = firstSelected(), locked = s?.locks?.[param];
          const value = locked ?? machine()?.voices[ui.voice]?.[param] ?? PARAM_DEFAULT[param];
          return {value, text: formatParam(param, value), locked: locked != null};
        },
        // With steps selected, a voice knob locks its value on those steps (a parameter lock); else it sets the voice.
        input: (value, g) => {
          const steps = selectedSteps();
          if (steps.length) send({kind: 'setLock', pattern: shownSlot(), voice: ui.voice, steps, param, value}, g);
          else send({kind: 'setVoice', voice: ui.voice, change: {[param]: value}}, g);
        },
        reset: g => {
          const steps = selectedSteps();
          if (steps.length) send({kind: 'setLock', pattern: shownSlot(), voice: ui.voice, steps, param}, g);
          else send({kind: 'setVoice', voice: ui.voice, change: {[param]: PARAM_DEFAULT[param]}}, g);
        }});
      vk.append(k.el); return k;
    });
    const sh = el(doc, 'div', 'dm-ihead', step);
    stepTitle = el(doc, 'span', 't18 dm-ititle', sh);
    // With no step selected, how to work the grid, in three quiet lines (the display reads the selected one out).
    stepDesc = el(doc, 'span', 't12 muted dm-idesc dm-lines', step);
    stepParts = el(doc, 'div', 'dm-step-parts dm-knobs', step);
    // The step's own parts, for every selected step at once (one setSteps per voice, one gesture): Velocity and Chance;
    // then Nudge, Ratchet and Condition.
    const each = (change: DrumStepChange, g: number): void => {
      for (const r of selectedRows()) send({kind: 'setSteps', pattern: shownSlot(), voice: r.voice, steps: r.steps, change}, g);
    };
    const first = (): DrumStep | null => firstPicked()?.s ?? null;
    velocity = dial({label: 'Velocity', min: 5, max: 100, step: 1,
      hint: 'Right-click a hit for accents and ghost notes',
      read: () => { const v = Math.round((first()?.velocity ?? DEFAULT_VELOCITY) * 100); return {value: v, text: v + '%'}; },
      input: (v, g) => { for (const r of selectedRows()) ui.lastVelocity[r.voice] = v / 100; each({velocity: v / 100}, g); },
      reset: g => each({velocity: DEFAULT_VELOCITY}, g)});
    chance = dial({label: 'Chance', min: 0, max: 100, step: 1,
      read: () => { const p = first()?.probability ?? 100; return {value: p, text: p + '%'}; },
      input: (v, g) => each({probability: v}, g),
      reset: g => each({probability: 100}, g)});
    nudge = dial({label: 'Nudge', min: -MAX_NUDGE, max: MAX_NUDGE, bipolar: true, step: 10,
      read: () => { const n = first()?.nudge ?? 0; return {value: n, text: nudgeWords(n)}; },
      input: (v, g) => each({nudge: v}, g),
      reset: g => each({nudge: 0}, g)});
    ratchetPick = picker<number>({label: 'Ratchet', compact: true,
      options: Array.from({length: MAX_RATCHET}, (_, i) => ({value: i + 1, label: i ? (i + 1) + ' hits' : '1 hit'})),
      value: () => first()?.ratchet ?? 1, choose: n => each({ratchet: n}, client.gesture())});
    condPick = picker<string>({label: 'Condition', compact: true,
      options: CONDITIONS.map(c2 => ({value: conditionName(c2), label: conditionName(c2)})),
      value: () => conditionName(first()?.condition),
      choose: name => { const cond = CONDITIONS.find(c2 => conditionName(c2) === name); if (cond) each({condition: cond}, client.gesture()); }});
    // Condition sits on the step's title line (as Mute and Solo on the voice's): the display names it when touched.
    condPick.el.classList.add('dm-cond'); sh.append(condPick.el);
    stepParts.append(velocity.el, chance.el, nudge.el, labelled('Ratchet', ratchetPick.el));
  }
  /** The sound line: the window holds as much of the name as its width does (cut in the middle only when it must). */
  function syncSound(): void {
    if (!soundLine || mode !== 'pattern') return;
    const src = pad(ui.voice), state = src.kind === 'synth' ? (importing(ui.voice) ? 'loading' : 'kit') : src.missing ? 'missing' : src.loading ? 'loading' : 'yours';
    if (state !== soundState || !soundWin) {
      soundState = state; soundText = '';
      soundWin?.el.remove();
      soundWin = readout('', {window: true, label: 'Sound', ink: state === 'missing' ? MISSING_INK : state === 'yours' ? undefined : 'labels'});
      soundWin.el.classList.add('dm-sound-win'); soundLine.prepend(soundWin.el);
    }
    const w = soundLine.clientWidth, cols = Math.max(8, Math.floor((w - 22) / 2));
    const name = src.kind === 'sample' ? src.name.replace(/\.(wav|wave|aiff?|aifc|flac)$/i, '') : '';
    const text = src.kind === 'sample' ? fitMiddle(name, cols) : importing(ui.voice) ? 'Loading…' : 'Kit\u2019s sound';
    if (text !== soundText) { soundText = text; soundWin.set(text); }
    soundLine.dataset.state = state;
    loadKey!.querySelector('.kit-label')!.textContent = state === 'yours' || state === 'loading' && src.kind === 'sample' ? 'Replace…' : 'Load a sound…';
    kitSoundKey!.hidden = src.kind !== 'sample';
  }
  function syncSide(): void {
    if (mode !== 'pattern') return;
    syncSound();
    const m = machine(), v = ui.voice;
    voiceTitle.textContent = VOICE_NAMES[v];
    voiceTitle.title = `${kitName(m)} kit, note ${PADS[v]}`;
    for (const lt of latches) lt.sync();
    for (const k of voiceKnobs) k.sync();
    const n = selectedCount(), picked = firstPicked();
    stepParts.hidden = !picked; condPick.el.hidden = !picked; stepDesc.hidden = !!picked;
    if (picked) {
      stepTitle.textContent = n > 1 ? `${n} steps selected` : 'Step ' + (picked.at + 1);
      stepTitle.classList.remove('faint');
      velocity.sync(); chance.sync(); nudge.sync(); ratchetPick.sync(); condPick.sync();
    } else {
      stepTitle.textContent = 'Step'; stepTitle.classList.add('faint');
      stepDesc.textContent = 'Click adds a step or selects it.\nDrag to select; ⌥ drag to paint.\nDouble-click or Delete removes.';
    }
    syncDisplay();
  }

  // ===== Song view: built once per change of what it shows (the chain, the chips, the brush, the chosen bar), never per
  // step of the playhead: the bar playing and its progress are updated in place, so focus and a press stay where they are.
  // Rows in flow: the chips (choose one, then paint), the song's settings, the bars (a stage of their own), the chosen
  // bar's inspector (a stage of its own).
  let songSwing: Dial | null = null, songLength: {el: HTMLElement; sync(): void} | null = null, fillPick: ReturnType<typeof picker<number>> | null = null;
  let songBars: HTMLElement, songChips: HTMLElement, songInspector: HTMLElement;
  let songSig = '', barEls: HTMLElement[] = [], nowBarEl: HTMLElement | null = null, progress: HTMLElement | null = null, barCursor = 0;
  /** The bars' picture coordinates, from the bars stage's top-left (its "Bar" label on the first line). */
  const BAR = {sx: 56, pitch: 69, w: 63, h: 40, top: 26, line: 62};
  function barX(b: number): number { return BAR.sx + (b % 8) * BAR.pitch + (b % 8 >= 4 ? 8 : 0); }
  function buildSong(): void {
    // Eight bars to a line at the width there is (69 apart at most; a narrow window draws them narrower, never across).
    BAR.pitch = Math.max(30, Math.min(69, Math.floor((L!.W - 24 - BAR.sx - 8) / 8))); BAR.w = BAR.pitch - 6;
    const c = section('song');
    songSig = ''; barEls = []; nowBarEl = null; progress = null;
    const top = el(doc, 'div', 'dm-songtop', c);
    el(doc, 'span', 't12 muted dm-songhint', top, 'Patterns · choose one, then click bars to paint it in');
    songChips = el(doc, 'div', 'dm-chips', top); songChips.setAttribute('role', 'group'); songChips.setAttribute('aria-label', 'Patterns to paint with');
    const params = el(doc, 'div', 'dm-params dm-song-params', c);
    songLength = windowed({label: 'Length', unit: 'bars', reserve: '000', min: 0, max: 999, step: 1, compact: true, readout: true,
      value: () => (machine()?.chain || []).length, text: v => String(v)});
    // A bar's count reads "1 bar".
    const unit = songLength.el.querySelector('.unit');
    fillPick = picker<number>({label: 'Auto fill', compact: true,
      options: FILL_EVERY.map(n => ({value: n ?? 0, label: n == null ? 'Off' : `Every ${n} bars`})),
      value: () => machine()?.fillEvery ?? 0,
      choose: n => send(n ? {kind: 'setFillEvery', bars: n} : {kind: 'setFillEvery'})});
    // The song's swing: every pattern the chain plays, in one turn.
    songSwing = dial({label: 'Swing', min: MIN_SWING, max: MAX_SWING, step: 1, screen: true,
      read: () => { const s = songSwingValue(); return {value: s, text: Math.round(s) + '%'}; },
      input: (v, g) => { for (const s of songPatterns()) send({kind: 'setPattern', pattern: s, change: {swing: v}}, g); },
      reset: g => { for (const s of songPatterns()) send({kind: 'setPattern', pattern: s, change: {swing: MIN_SWING}}, g); }});
    params.append(headSlot(), labelled('Length', songLength.el), labelled('Auto fill', fillPick.el), h('dm-knob-ctl', songSwing.el),
      labelled('Pattern change', reading('At the bar end').el));
    params.lastElementChild!.classList.add('dm-fact');
    if (unit) unit.classList.add('dm-bars-unit');
    songBars = el(doc, 'div', 'dm-bars dm-stage', c);
    text(songBars, 24, 0, 'Bar', 't12 muted');
    // The bars are one grid stop: the arrows move its cursor, Return paints the bar with the chosen pattern (or chooses
    // it, when it already plays that one), Delete empties it.
    songBars.setAttribute('role', 'grid'); songBars.setAttribute('aria-label', 'Bars'); songBars.tabIndex = 0;
    songBars.addEventListener('pointerdown', barsDown); songBars.addEventListener('pointermove', barsMove);
    songBars.addEventListener('pointerup', barsUp); songBars.addEventListener('pointercancel', barsUp); songBars.addEventListener('lostpointercapture', e => { if (!lost(songBars, e)) barsUp(e); });
    songBars.addEventListener('contextmenu', e => { const b = barAt(e); if (b != null) { e.preventDefault(); ui.bar = b; syncSong(); } });
    songBars.addEventListener('keydown', barsKey);
    songBars.addEventListener('focus', () => { if (!pointerFocus) ui.keyboard = songBars.matches(':focus-visible'); syncBarCursor(); });
    songBars.addEventListener('blur', () => syncBarCursor());
    el(doc, 'span', 'dm-rule', c);
    songInspector = el(doc, 'div', 'dm-inspector dm-stage', c);
  }
  const songPatterns = (): number[] => { const s = chainSlots(machine()); return s.length ? s : [machine()?.selected ?? 0]; };
  const songSwingValue = (): number => patternOf(machine(), songPatterns()[0]).swing;
  function chipSlots(): number[] {
    const m = machine(), list = new Set<number>();
    for (const p of m?.patterns || []) list.add(p.slot);
    for (const s of chainSlots(m)) list.add(s);
    if (ui.brush != null) list.add(ui.brush);
    return [...list].sort((a, b) => a - b);
  }
  let barDrag: {id: number; gesture: number; seen: Set<number>; erase: boolean} | null = null;
  function barAt(e: MouseEvent): number | null {
    const t = (e.target as HTMLElement).closest<HTMLElement>('[data-bar]');
    if (t && songBars.contains(t)) return +t.dataset.bar!;
    // Between blocks: the nearest bar on that line.
    const r = songBars.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top;
    const line = Math.floor((y - BAR.top + 11) / BAR.line); if (line < 0) return null;
    for (let i = 0; i < 8; i++) { const bx = barX(i); if (x >= bx - 3 && x <= bx + BAR.w + 3 && y - BAR.top - line * BAR.line <= BAR.h + 3) return line * 8 + i; }
    return null;
  }
  function paintBar(b: number, erase: boolean, gesture: number): void {
    const m = machine(), brush = ui.brush ?? m?.selected ?? 0, now = m?.chain?.[b] ?? null;
    const to = erase ? null : brush;
    if (now === to) return;
    send(to == null ? {kind: 'setChain', bar: b, bars: 1} : {kind: 'setChain', bar: b, bars: 1, pattern: to}, gesture);
  }
  /** A bar pressed (or Return on it): painted with the brush (⌥: emptied), or only chosen when it already plays it. */
  function pressBar(b: number, erase: boolean, gesture: number): void {
    const m = machine(), brush = ui.brush ?? m?.selected ?? 0;
    ui.bar = b; barCursor = b;
    if ((m?.chain?.[b] ?? null) !== (erase ? null : brush)) paintBar(b, erase, gesture);
    syncSong();
  }
  function barsDown(e: PointerEvent): void {
    if (e.button !== 0) return;
    const b = barAt(e); if (b == null) return;
    e.preventDefault();
    ui.keyboard = false; pointerFocus = true; songBars.focus({preventScroll: true}); pointerFocus = false;
    barDrag = {id: e.pointerId, gesture: client.gesture(), seen: new Set([b]), erase: e.altKey};
    try { songBars.setPointerCapture(e.pointerId); } catch { /* follows while over the bars */ }
    pressBar(b, barDrag.erase, barDrag.gesture);
  }
  function barsMove(e: PointerEvent): void {
    if (!barDrag || e.pointerId !== barDrag.id) return;
    if (!(e.buttons & 1)) { barDrag = null; return; }
    const b = barAt(e); if (b == null || barDrag.seen.has(b)) return;
    barDrag.seen.add(b); paintBar(b, barDrag.erase, barDrag.gesture);
  }
  function barsUp(e: PointerEvent): void { if (barDrag && e.pointerId === barDrag.id) barDrag = null; }
  function barsKey(e: KeyboardEvent): void {
    if (e.metaKey || e.ctrlKey) return;
    const count = barEls.length, k = e.key;
    const move = k === 'ArrowLeft' ? -1 : k === 'ArrowRight' ? 1 : k === 'ArrowUp' ? -8 : k === 'ArrowDown' ? 8 : 0;
    if (move && !e.altKey) {
      e.preventDefault(); e.stopPropagation(); ui.keyboard = true;
      barCursor = Math.max(0, Math.min(count - 1, barCursor + move)); syncBarCursor(); return;
    }
    if (k === 'Enter' || k === 'Delete' || k === 'Backspace') {
      e.preventDefault(); e.stopPropagation(); ui.keyboard = true;
      pressBar(barCursor, k !== 'Enter' || e.altKey, client.gesture());
    }
  }
  function syncBarCursor(): void {
    for (const x of songBars.querySelectorAll('.cursor')) x.classList.remove('cursor');
    if (barCursor >= barEls.length) barCursor = Math.max(0, barEls.length - 1);
    const target = barEls[barCursor];
    if (target && doc.activeElement === songBars && ui.keyboard) { target.classList.add('cursor'); songBars.setAttribute('aria-activedescendant', target.id); }
    else songBars.removeAttribute('aria-activedescendant');
  }
  /** A pattern block (a chip, a bar): a flat block of its ink, its name in the pair. In a stage it is placed (x, y);
      in a row it flows. */
  function chip(parent: HTMLElement, slot: number, w: number, h2: number, cls = 'dm-block', at?: [number, number]): HTMLButtonElement {
    const b = el(doc, 'button', cls, parent);
    if (at) place(b, at[0], at[1], w, h2); else { b.style.width = w + 'px'; b.style.height = h2 + 'px'; }
    b.type = 'button'; b.dataset.slot = String(slot);
    const {ink, pair} = inkOf(slot); b.style.setProperty('--ink', ink); b.style.setProperty('--pair', pair);
    el(doc, 'span', 'label', b, label(slot));
    return b;
  }
  /** Where focus was, by what it is (a chip's slot, an action key), to put it back after a rebuild. */
  function focusKey(): string | null {
    const a = doc.activeElement as HTMLElement | null;
    if (!a || !songChips.parentElement?.parentElement?.contains(a) || a === songBars) return null;
    if (a.dataset.slot != null) return (songChips.contains(a) ? 'chip:' : 'pattern:') + a.dataset.slot;
    if (a.dataset.act) return 'act:' + a.dataset.act;
    return null;
  }
  function restoreFocus(key: string | null): void {
    if (!key) return;
    const [kind, value] = key.split(/:(.*)/s);
    const sec = songChips.parentElement!.parentElement!;
    const t = kind === 'chip' ? songChips.querySelector<HTMLElement>(`[data-slot="${value}"]`)
      : kind === 'pattern' ? songInspector.querySelector<HTMLElement>(`[data-slot="${value}"]`)
      : sec.querySelector<HTMLElement>(`[data-act="${value}"]`);
    t?.focus({preventScroll: true});
  }
  function syncSong(): void {
    if (mode !== 'song') return;
    const m = machine(), chain = m?.chain || [];
    if (ui.brush == null) ui.brush = m?.selected ?? 0;
    songLength?.sync();
    const unit = songLength?.el.querySelector('.unit'), bars = chain.length === 1 ? 'bar' : 'bars';
    if (unit && unit.textContent !== bars) unit.textContent = bars;
    fillPick?.sync();
    songSwing?.sync();
    const sig = JSON.stringify([m, ui.brush, ui.bar, L?.W]);
    if (sig !== songSig) {
      songSig = sig;
      const kept = focusKey();
      buildChips(); buildBars(); buildInspector();
      restoreFocus(kept);
      syncBarCursor();
      fit();
    }
    syncSongPlayhead();
  }
  function buildChips(): void {
    // The chips: every pattern there is, the brush's ringed in the deal's on ink (as a selected step is).
    songChips.replaceChildren();
    for (const slot of chipSlots()) {
      const b = chip(songChips, slot, chipWidth(slot), 32);
      b.setAttribute('aria-label', 'Paint with ' + label(slot)); b.setAttribute('aria-pressed', String(slot === ui.brush));
      b.classList.toggle('chosen', slot === ui.brush);
      b.title = 'Double-click to name it';
      b.addEventListener('click', () => { ui.brush = slot; syncSong(); });
      b.addEventListener('dblclick', () => rename(slot, b));
    }
    act(songChips, 'New pattern', 'new', () => {
      const mm = machine(); const free = mm ? freeSlot(mm) : 1; if (free == null) return;
      ui.brush = free; send({kind: 'select', pattern: free});
    });
  }
  /** A chip is 64 px, longer for a name that needs it. */
  const chipWidth = (slot: number): number => Math.max(64, Math.ceil(textWidth(label(slot), 't14 dm-label-measure')) + 18);
  function buildBars(): void {
    // The bars: a line per eight, one more line of empty bars to paint into.
    const chain = machine()?.chain || [];
    for (const x of [...songBars.children]) if (x.textContent !== 'Bar' || !x.classList.contains('dm-a')) x.remove();
    barEls = []; nowBarEl = null; progress = null;
    const lines = Math.max(1, Math.floor(chain.length / 8) + 1);
    songBars.style.height = (BAR.top + lines * BAR.line) + 'px';
    for (let line = 0; line < lines; line++) text(songBars, 24, BAR.top + line * BAR.line + 2, String(line * 8 + 1), 't12 faint');
    for (let b = 0; b < lines * 8; b++) {
      const slot = chain[b] ?? null, y = BAR.top + Math.floor(b / 8) * BAR.line;
      let e: HTMLElement;
      if (slot == null) {
        e = place(el(doc, 'span', 'dm-hole', songBars), barX(b), y, BAR.w, BAR.h);
        e.setAttribute('aria-label', `Bar ${b + 1}, empty`);
        el(doc, 'span', 'dm-rest', e);
      } else {
        e = chip(songBars, slot, BAR.w, BAR.h, 'dm-block dm-bar', [barX(b), y]);
        e.setAttribute('aria-label', `Bar ${b + 1}, ${label(slot)}`); e.tabIndex = -1;
      }
      e.dataset.bar = String(b); e.id = 'dm-bar-' + b; e.setAttribute('role', 'gridcell');
      barEls.push(e);
      if (b === ui.bar) place(el(doc, 'span', 'dm-sel dm-sel-bar', songBars), barX(b) - 4, y - 4, BAR.w + 8, BAR.h + 8);
    }
  }
  /** The bar playing pops to cream and its progress grows across it in the pair ink: in place, nothing rebuilt. */
  function syncSongPlayhead(): void {
    if (mode !== 'song' || !songBars) return;
    const t = client.transport, view = client.view;
    const now = t.playing && view?.pattern != null && t.beat != null ? Math.floor(t.beat / t.bar) : -1;
    const target = now >= 0 && barEls[now]?.classList.contains('dm-bar') ? barEls[now] : null;
    if (target !== nowBarEl) {
      nowBarEl?.classList.remove('now'); progress?.remove(); progress = null;
      nowBarEl = target;
      if (target) { target.classList.add('now'); progress = el(doc, 'span', 'dm-progress', target); }
    }
    if (progress) {
      const w = Math.round(BAR.w * ((patternStepSong() % barSteps()) + 1) / barSteps()) + 'px';
      if (progress.style.width !== w) progress.style.width = w;
    }
    syncDisplay();
  }
  function patternStepSong(): number {
    const v = client.view; if (!v) return 0;
    for (const s of v.steps) if (s != null) return s;
    return 0;
  }
  function buildInspector(): void {
    // The chosen bar, in its own stage (y from the stage's top).
    songInspector.replaceChildren();
    const m = machine(), chain = m?.chain || [], b = ui.bar, by = 0;
    if (b == null || b >= Math.max(chain.length, 1) && chain[b] == null) {
      songInspector.style.height = '60px';
      text(songInspector, 24, by, 'Bar', 't18 faint');
      text(songInspector, 24, by + 40, 'Click a bar to paint it with the chosen pattern; ⌥-click to empty it.', 't12 muted dm-note');
      return;
    }
    songInspector.style.height = (by + 196) + 'px';
    const slot = chain[b] ?? null;
    const title = text(songInspector, 24, by, 'Bar ' + (b + 1), 't18');
    text(songInspector, 24 + title.offsetWidth + 10, by + 4, slot == null ? 'is silent' : 'plays ' + label(slot), 't12 muted');
    if (slot == null) { songInspector.style.height = '40px'; return; }
    text(songInspector, 24, by + 40, 'Pattern', 't12 muted');
    const w = chipWidth(slot), own = chip(songInspector, slot, w, 32, 'dm-block', [24, by + 60]);
    own.addEventListener('click', () => { ui.brush = slot; syncSong(); });
    own.addEventListener('dblclick', () => rename(slot, own));
    own.title = 'Double-click to name it';
    // A named pattern: its slot beside its chip, as the picture has it.
    if (named(slot)) text(songInspector, 24 + w + 18, by + 67, slotName(slot), 't14 muted');
    // (Variations come with a later version: no control for them until then.)
    const swingNow = patternOf(m, slot).swing, sx = Math.max(240, 24 + w + 70);
    text(songInspector, sx, by + 40, 'Swing', 't12 muted');
    text(songInspector, sx, by + 67, swingNow === songSwingValue() ? 'Song’s' : Math.round(swingNow) + '%', 't14');
    const others = chain.map((s, i) => s === slot && i !== b ? i + 1 : 0).filter(Boolean);
    const note = el(doc, 'p', 'dm-a t12 muted dm-note', songInspector);
    place(note, 24, by + 108);
    note.textContent = others.length
      ? `Each bar points at a pattern. ${label(slot)} also plays in ${others.length === 1 ? 'bar' : 'bars'} ${listWords(others)}: editing it changes all ${others.length === 1 ? 'both' : numberWord(others.length + 1)}.`
      : 'Each bar points at a pattern. Only this bar plays it.';
    const keys = place(el(doc, 'div', 'dm-acts', songInspector), 24, by + 156);
    act(keys, 'Make unique', 'unique', () => { void client.send({kind: 'makeUnique', bar: b}, client.gesture()).then(to => { if (to != null && to >= 0) { ui.brush = to; syncSong(); } }, () => {}); });
    act(keys, 'Edit pattern', 'edit', () => {
      const g = client.gesture();
      ui.bank = bankOf(slot);
      send({kind: 'select', pattern: slot}, g); send({kind: 'setMode', mode: 'pattern'}, g);
    });
    // The pattern it points at, small: its steps in its ink, velocity as height.
    const p = patternOf(m, slot), px = 368, my = by + 64, mp = 14, mw = 10, mh = 8, rp = 10, {ink} = inkOf(slot);
    text(songInspector, px, by + 40, `${label(slot)}, ${p.length} steps`, 't12 muted');
    const mini = el(doc, 'div', 'dm-mini', songInspector); mini.setAttribute('aria-hidden', 'true');
    for (let r = 0; r < VOICES; r++) for (let c2 = 0; c2 < pageSteps(); c2++) {
      const s = stepAt(p, r, c2 % laneLength(p, r)), x = px + c2 * mp + Math.floor(c2 / beatSteps()) * (beatSteps() < 4 ? 3 : 6), y = my + r * rp + FAMILY[r] * 5;
      if (c2 >= p.length) continue;
      if (s) { const hh = Math.max(3, Math.round(mh * s.velocity)); const e = place(el(doc, 'span', 'dm-mini-hit', mini), x, y + mh - hh, mw, hh); e.style.background = ink; }
      else place(el(doc, 'span', 'dm-mini-rest', mini), x + mw / 2 - 1, y + mh - 2);
    }
  }

  // ===== Names: a pattern goes by its slot (such as A3) until it is given one (setName); a quiet edit in place, on a double-click
  // of its numeral or chip (or Return on the numeral): Return keeps it, Esc lets it go, an empty name goes back to the slot.
  const named = (slot: number): boolean => !!patternOf(machine(), slot).name;
  const label = (slot: number): string => patternLabel(patternOf(machine(), slot));
  let renaming: {slot: number; input: HTMLInputElement} | null = null;
  function rename(slot: number, over: HTMLElement): void {
    if (renaming) return;
    const size = over === numeral ? [...numeral.classList].find(c => /^t\d+$/.test(c)) || 't28' : 't14';
    // On the page (it scrolls with what it names).
    const input = el(doc, 'input', 'dm-rename ' + size, page);
    input.type = 'text'; input.maxLength = MAX_NAME * 2; input.spellcheck = false; input.autocomplete = 'off';
    input.value = patternOf(machine(), slot).name || '';
    input.placeholder = slotName(slot);
    input.setAttribute('aria-label', 'Name of pattern ' + slotName(slot));
    const r = page.getBoundingClientRect(), a = over.getBoundingClientRect();
    input.style.left = Math.round(a.left - r.left) + 'px'; input.style.top = Math.round(a.top - r.top) + 'px';
    input.style.minWidth = Math.round(a.width) + 'px'; input.style.height = Math.round(a.height) + 'px';
    const {ink, pair} = inkOf(slot);
    input.style.setProperty('--ink', ink); input.style.setProperty('--pair', pair);
    if (over !== numeral) input.classList.add('dm-rename-chip');
    renaming = {slot, input};
    let done = false;
    const finish = (keep: boolean): void => {
      if (done) return; done = true; renaming = null;
      const name = sanitizeName(input.value), now = patternOf(machine(), slot).name ?? null;
      input.remove();
      if (keep && name !== now) send(name ? {kind: 'setName', pattern: slot, name} : {kind: 'setName', pattern: slot});
      if (over.isConnected) over.focus({preventScroll: true});
      else (mode === 'song' ? songChips.querySelector<HTMLElement>(`[data-slot="${slot}"]`) : numeral)?.focus({preventScroll: true});
    };
    input.addEventListener('keydown', e => {
      if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); finish(true); }
      else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); finish(false); }
    });
    input.addEventListener('blur', () => finish(true));
    input.focus({preventScroll: true}); input.select();
  }

  // ===== Building and syncing
  /** The body's layout, from its width. */
  const layoutNow = (): Layout => layoutFor(root.clientWidth || root.parentElement!.clientWidth);
  function build(): void {
    L = layoutNow();
    mode = machine()?.mode ?? 'pattern';
    keysSwitch?.el.remove();
    page.replaceChildren(); order = []; moreRow = null;
    rows = []; playCols = Array(VOICES).fill(null); sounding.clear();
    page.style.width = L.W + 'px';
    root.style.setProperty('--pitch', L.pitch + 'px'); root.style.setProperty('--main', L.main + 'px');
    root.dataset.mode = mode; root.classList.toggle('wide', L.wide); root.classList.toggle('dm-close', L.pitch < 26);
    // Too narrow for the pattern numbers to stand on the step columns: they take a line of their own, the row's width.
    root.classList.toggle('dm-numbers-below', L.pitch < 20);
    // Wide (the floating window): the rows in a main column, the voice and the step in a column at the right.
    if (mode === 'pattern' && L.wide) { main = el(doc, 'div', 'dm-main', page); el(doc, 'i', 'dm-vrule', page); side = el(doc, 'div', 'dm-side', page); }
    else main = side = page;
    if (mode === 'pattern') { buildIdentity(); buildSettings(); buildGrid(); buildKey(); buildMore(); buildSide(); }
    else buildSong();
    syncAll();
    fit();
  }
  /** The view's end and the thumbs, after a build or a resize; and the voice and the step side by side while they fit. */
  function fit(): void {
    // The rows that wrap take the view's width (under 478 px the grid's rows scroll across; the settings do not).
    root.style.setProperty('--view', root.clientWidth + 'px');
    const sideSec = L && !L.wide ? page.querySelector<HTMLElement>('.dm-sec[data-sec="side"]') : null;
    if (sideSec) { sideSec.classList.remove('stack'); if (sideSec.scrollWidth > sideSec.clientWidth + 1) sideSec.classList.add('stack'); }
    fitParams();
    view.fit();
    // The height this page needs tall (the kit shell's short rule, data-tall): the settings, the whole grid and its key
    // (Song: the whole page), measured while the panel is tall and kept while it is short.
    if (!shortNow()) {
      const key = page.querySelector<HTMLElement>('.dm-keyrow'), need = mode === 'pattern' && key ? key.offsetTop + key.offsetHeight + 8 : page.scrollHeight;
      if (need > 0 && root.dataset.tall !== String(need)) root.dataset.tall = String(need);
    }
  }
  const shortNow = (): boolean => !!root.closest('.kit-shell.short');
  /** The settings' row under the grid: what one short row of settings cannot hold. */
  let moreRow: HTMLElement | null = null;
  function buildMore(): void { moreRow = section('more', main); moreRow.classList.add('dm-params', 'dm-more'); }
  /** Short (the kit shell's rule): the settings take one row of keys without their labels (the display reads the
      pattern, kit, length and swing; a touched control names itself there), as many as fit in their order of need
      (data-pri), the head's slot first; the rest go under the grid, in their own order. Tall: every one in its row. */
  function fitParams(): void {
    const params = page.querySelector<HTMLElement>('.dm-sec[data-sec="settings"]');
    if (!params || !moreRow) return;
    const ranked = (e: Element): e is HTMLElement => e instanceof HTMLElement && e.dataset.pri != null;
    if (!order.length) order = [...params.children].filter(ranked);
    // Moved only where they are not already (a control keeps its focus through a resize that changes nothing).
    const place = (keep: (e: HTMLElement) => boolean): void => {
      const want = (box: HTMLElement, list: HTMLElement[]) => { const now = [...box.children].filter(ranked); if (now.length !== list.length || now.some((e, i) => e !== list[i])) for (const e of list) box.append(e); };
      want(params, order.filter(keep)); want(moreRow!, order.filter(e => !keep(e)));
    };
    if (!shortNow()) { place(() => true); return; }
    const room = params.clientWidth, gap = parseFloat(getComputedStyle(params).columnGap) || 0;
    let used = 0;
    for (const e of params.children) if (e instanceof HTMLElement && e.dataset.pri == null && e.offsetWidth) used += e.offsetWidth + gap;
    const kept = new Set<HTMLElement>();
    for (const e of [...order].sort((a, b) => Number(a.dataset.pri) - Number(b.dataset.pri))) {
      const w = e.offsetWidth; if (used + w <= room + 1) { kept.add(e); used += w + gap; }
    }
    place(e => kept.has(e));
  }
  let order: HTMLElement[] = [];
  /** The keys play the drums: each row's key shows beside it (and is its row's shortcut). */
  function syncKeys(): void {
    const drums = o.keysTarget?.target === 'drums';
    root.dataset.keys = drums ? 'drums' : 'instrument';
    rows.forEach((row, v) => { if (drums) row.name.setAttribute('aria-keyshortcuts', PAD_KEYS[v].toUpperCase()); else row.name.removeAttribute('aria-keyshortcuts'); });
  }
  const unKeys = o.keysTarget?.subscribe(() => syncKeys()) ?? (() => {});
  function syncAll(): void {
    syncHeader(); syncKeys();
    if (mode === 'pattern') { syncIdentity(); syncSettings(); syncGrid(); syncSide(); if (ui.hover) setHover(ui.hover); }
    else syncSong();
    syncDisplay();
  }
  let lastShown = -1, lastSelected = -1;
  function onChange(c: DrumChange): void {
    if (typeof c === 'object') { onHit(c.hit); return; }
    if (c === 'samples') samplesChanged();
    const m = machine();
    if ((m?.mode ?? 'pattern') !== mode) { switchMode(); return; }
    if (c === 'machine') {
      // A new pattern chosen: its bank shows; the selection belongs to the old one.
      if (m && m.selected !== lastSelected) { ui.bank = bankOf(m.selected); lastSelected = m.selected; }
      if (mode === 'song' && m && ui.brush == null) ui.brush = m.selected;
    }
    const slot = shownSlot();
    if (slot !== lastShown && lastShown >= 0 && mode === 'pattern') { lastShown = slot; crossFade(); return; }
    lastShown = slot;
    if (c === 'view') { syncPlay(); if (mode === 'pattern') { syncIdentity(); syncPlayhead(); } else syncSongPlayhead(); return; }
    if (c === 'transport') { syncPlay(); if (mode === 'pattern') syncPlayhead(); else syncSongPlayhead(); return; }
    syncAll();
  }
  function crossFade(): void {
    // A pattern takes over: the grid fades out and in over 120 ms (no slide); the numeral swaps at once.
    ui.selection = null; ui.page = 0;
    const g = page.querySelector<HTMLElement>('.dm-sec[data-sec="grid"]');
    syncHeader(); syncIdentity(); syncSettings();
    if (!g || reduced()) { syncGrid(); syncSide(); return; }
    g.classList.add('leaving');
    later(() => { g.classList.remove('leaving'); syncGrid(); syncSide(); g.classList.add('entering'); later(() => g.classList.remove('entering'), 140); }, 120);
  }
  function switchMode(): void {
    // Pattern ⇄ Song: the dot glides now; the contents fade out over 120 ms and rise in over --note-dur.
    const leaving = [...page.querySelectorAll<HTMLElement>('.dm-sec')];
    for (const s of leaving) s.classList.add('leaving');
    syncHeaderMode();
    later(() => { build(); for (const s of page.querySelectorAll<HTMLElement>('.dm-sec')) { s.classList.add('entering'); later(() => s.classList.remove('entering'), 300); } }, reduced() ? 0 : 120);
  }
  function syncHeaderMode(): void { const m = machine(); if (m && m.mode === 'pattern' && m.selected >= 0) ui.bank = bankOf(m.selected); syncHeader(); }

  // ===== Keys (side-panel.ts hands the panel every key while focus is inside it): its ⌘ chords and Esc. The letters
  // are never the panel's: they play what the "Keys play" switch says, wherever focus is (src/input/keys-target.ts),
  // the pads through this window's DrumPads, which play with this panel's velocity and record quantize while it is here.
  const releasePads = o.pads?.use({velocity: v => ui.lastVelocity[v] ?? DEFAULT_VELOCITY, quantize: () => ui.quantize}) ?? (() => {});
  function keys(e: KeyboardEvent): boolean {
    const target = e.target as HTMLElement | null;
    if (target?.closest?.('input,textarea,select,[contenteditable]:not([contenteditable="false"])')) return false;
    const mod = e.metaKey || e.ctrlKey;
    if (mod) return e.type === 'keydown' ? chord(e) : false;
    if (e.type !== 'keydown') return false;
    if (e.key === 'Escape') {
      if (abortDrag()) return true;
      if (ui.selection) { ui.selection = null; syncAll(); return true; }
      return false;
    }
    // The selection's keys, wherever focus is in the panel (a Menu is in the page's top layer, never here): Delete and
    // Backspace remove it, ⌥ and an arrow move it. Never a bare letter: the letters play the instrument or the pads.
    if (mode !== 'pattern' || !ui.selection) return false;
    if (e.key === 'Delete' || e.key === 'Backspace') { deleteSelection(); return true; }
    const arrow = e.key === 'ArrowLeft' ? [0, -1] : e.key === 'ArrowRight' ? [0, 1] : e.key === 'ArrowUp' ? [-1, 0] : e.key === 'ArrowDown' ? [1, 0] : null;
    if (arrow && e.altKey && !e.shiftKey) { moveBy(arrow[0], arrow[1]); return true; }
    return false;
  }
  function chord(e: KeyboardEvent): boolean {
    const k = e.key.toLowerCase();
    if (k === 'z') {
      if (client.undoInPage) return false; // the page's ⌘Z: the song's one history
      if (e.shiftKey) client.redo(); else client.undo();
      return true;
    }
    if (mode !== 'pattern' || e.shiftKey || e.altKey) return false;
    const name = ({x: 'cut', c: 'copy', v: 'paste', d: 'duplicate', a: 'selectAll'} as Record<string, EditName>)[k];
    return !!name && edits.run(name);
  }
  // The panel's edits, for its keys and for the menu bar while the panel has the focus.
  const RUN: Partial<Record<EditName, () => boolean>> = {cut, copy, paste, duplicate, delete: deleteSelection, selectAll};
  const edits: EditTarget = {
    can: name => mode === 'pattern' && !!RUN[name] && (name === 'paste' ? !!clip : name === 'delete' || name === 'cut' ? !!selectedRows().length
      : name === 'selectAll' ? shown().lanes.some(l => l.steps?.length) : true),
    run: name => edits.can(name) && RUN[name]!(),
  };
  /** Every step of the shown pattern, on all its pages. */
  function selectAll(): boolean {
    setSelection(shown().lanes.flatMap((lane, voice) => (lane.steps || []).filter(s => s.at < laneLength(shown(), voice)).map(s => ({voice, at: s.at}))));
    syncAll();
    return true;
  }
  /** Copy, then Delete, of the selected steps. */
  function cut(): boolean { ui.scope = 'steps'; return copy() && deleteSelection(); }
  function copy(): boolean {
    const p = shown(), list = selectedRows();
    if (ui.scope === 'steps' && list.length) {
      // The selected steps, by their place from the selection's first step and top row.
      const from = Math.min(...list.flatMap(r => r.steps)), top = list[0].voice;
      clip = {kind: 'steps', steps: list.flatMap(r => r.steps.map(at => ({...stepAt(p, r.voice, at)!, offset: at - from, row: r.voice - top})))};
    } else if (ui.scope === 'pattern') clip = {kind: 'pattern', pattern: JSON.parse(JSON.stringify(p)) as DrumPattern};
    else clip = {kind: 'row', length: p.lanes[ui.voice]?.length ?? null, steps: (p.lanes[ui.voice]?.steps || []).map(s => ({...s}))};
    return true;
  }
  /** The voice's lane with `list` written over it, as it is (fields and locks): one setLaneSteps, one undo step. Steps
      past the lane's own length are dropped; `clear` empties the lane first, and `length` sets its own length (0: the
      pattern's). */
  function writeLane(voice: number, list: DrumStep[], g: number, o: {clear?: boolean; length?: number} = {}): void {
    const slot = shownSlot(), p = shown(), len = o.length ? o.length : o.length === 0 ? p.length : laneLength(p, voice);
    const fits = list.filter(s => s.at >= 0 && s.at < Math.min(maxSteps(), len)).map(s => {
      const {offset: _o, row: _r, ...step} = s as DrumStep & {offset?: number; row?: number}; void _o; void _r; return step;
    });
    const at = new Set(fits.map(s => s.at));
    const keep = o.clear ? [] : (p.lanes[voice]?.steps || []).filter(s => !at.has(s.at));
    const steps = [...keep, ...fits].sort((x, y) => x.at - y.at);
    send(o.length != null ? {kind: 'setLaneSteps', pattern: slot, voice, steps, length: o.length} : {kind: 'setLaneSteps', pattern: slot, voice, steps}, g);
  }
  /** Copies that would pass the end of their row, or the last row, are refused whole, in the Tracks' words. */
  const roomFor = (p: DrumPattern, voice: number, at: number): boolean => voice < VOICES && at < Math.min(maxSteps(), laneLength(p, voice));
  const noRoom = (words: string): true => { say(words); return true; };
  function paste(): boolean {
    if (!clip) return false;
    const g = client.gesture(), slot = shownSlot(), NO_ROOM = 'Not enough room for the notes';
    if (clip.kind === 'pattern') { send({kind: 'paste', to: slot, pattern: clip.pattern}, g); return true; }
    if (clip.kind === 'row') {
      const end = clip.length ?? shown().length;
      if (clip.steps.some(s => s.at >= end)) return noRoom(NO_ROOM);
      writeLane(ui.voice, clip.steps, g, {clear: true, length: clip.length ?? 0}); return true;
    }
    // Steps: from the selection's first step and top row (or the page's first step on the chosen voice).
    const sel = selectedRows(), from = sel.length ? Math.min(...sel.flatMap(r => r.steps)) : ui.page * pageSteps(), top = sel.length ? sel[0].voice : ui.voice;
    if (clip.steps.some(s => !roomFor(shown(), top + s.row, from + s.offset))) return noRoom(NO_ROOM);
    for (const row of [...new Set(clip.steps.map(s => s.row))].sort((a, b) => a - b))
      writeLane(top + row, clip.steps.filter(s => s.row === row).map(s => ({...s, at: from + s.offset})), g);
    setSelection(clip.steps.map(s => ({voice: top + s.row, at: from + s.offset})));
    syncAll();
    return true;
  }
  function duplicate(): boolean {
    const g = client.gesture(), p = shown(), slot = shownSlot(), NO_ROOM = 'No room after the notes';
    if (ui.scope === 'pattern') {
      const m = machine(); if (m && freeSlot(m) == null) return noRoom('No room for another pattern');
      void client.send({kind: 'duplicate', from: slot}, g).then(to => { if (to != null && to >= 0) { ui.bank = bankOf(to); send({kind: 'select', pattern: to}, g); } }, () => {});
      return true;
    }
    const sel = selectedRows();
    if (ui.scope === 'steps' && sel.length) {
      // The selected steps again, flush after themselves (every row by the same span).
      const all = sel.flatMap(r => r.steps), span = Math.max(...all) - Math.min(...all) + 1;
      if (sel.some(r => r.steps.some(at => !roomFor(p, r.voice, at + span)))) return noRoom(NO_ROOM);
      for (const r of sel) writeLane(r.voice, r.steps.map(at => ({...stepAt(p, r.voice, at)!, at: at + span})), g);
      setSelection(sel.flatMap(r => r.steps.map(at => ({voice: r.voice, at: at + span}))));
      syncAll();
      return true;
    }
    // The voice's row on this page, again on the next page (the pattern grows to hold it).
    const P = pageSteps(), from = ui.page * P, to = from + P, lane = p.lanes[ui.voice]?.steps || [], own = p.lanes[ui.voice]?.length;
    if (to >= maxSteps() || own != null && lane.some(s => s.at >= from && s.at < to && s.at + P >= own)) return noRoom(NO_ROOM);
    if (p.length < to + P) send({kind: 'setPattern', pattern: slot, change: {length: Math.min(maxSteps(), to + P)}}, g);
    const list = [...lane.filter(s => s.at < to || s.at >= to + P), ...lane.filter(s => s.at >= from && s.at < to).map(s => ({...s, at: s.at + P}))];
    writeLane(ui.voice, list, g, {clear: true});
    return true;
  }

  // ===== Mount
  const unsubscribe = client.subscribe(onChange);
  // A click on the panel's empty space (not the grid, a control or the inspector) lets the selection go.
  root.addEventListener('pointerdown', e => {
    if (e.button !== 0 || mode !== 'pattern' || !ui.selection) return;
    const on = (e.target as HTMLElement).closest('.dm-grid, button, input, [data-kit]:not([data-kit="scroller"]), [role="button"], [data-sec="side"]');
    if (on && root.contains(on)) return;
    ui.selection = null; syncAll();
  });
  let moveFrame = 0;
  const resize = new ResizeObserver(() => {
    if (!L || !alive) return;
    // A new pitch or the wide layout came or went: built again in the next frame (not inside this callback, which a
    // build would call again); else only the view's end and the thumbs follow.
    const next = layoutNow();
    if (next.W !== L.W || next.wide !== L.wide) {
      if (!moveFrame) moveFrame = win.requestAnimationFrame(() => { moveFrame = 0; if (alive && root.isConnected) build(); });
    } else fit();
  });
  const m0 = machine();
  if (m0) { ui.bank = bankOf(m0.selected); lastSelected = m0.selected; }
  build();
  lastShown = shownSlot();
  resize.observe(root);
  // Laid out before the type had settled: synced and fitted again once the fonts are in.
  void doc.fonts?.ready.then(() => { if (alive && root.isConnected) { syncAll(); fit(); } });

  return {
    keys, edits,
    focusRoot: () => null,
    unmount() { alive = false; unDrag(); soundFit.disconnect(); if (dropVoice != null) client.dropTarget?.(null); slotWatch.disconnect(); if (slotFrame) win.cancelAnimationFrame(slotFrame); if (moveFrame) win.cancelAnimationFrame(moveFrame); for (const id of timers) win.clearTimeout(id); timers.clear(); unsubscribe(); unKeys(); releasePads(); keysSwitch?.dispose(); resize.disconnect(); unpage(); root.remove(); tools?.remove(); o.status?.(''); o.display?.rest([]); },
    show(target) {
      if (!alive) return;
      if (target.bar != null && mode === 'song') { ui.bar = target.bar; barCursor = target.bar; syncSong(); }
      else if (target.pattern != null) { ui.bank = bankOf(target.pattern); syncAll(); }
    },
    get ui() { return {voice: ui.voice, selection: ui.selection, page: ui.page, bank: ui.bank, brush: ui.brush, bar: ui.bar, cursor: {...ui.cursor}}; },
  };
}
const numberWord = (n: number): string => ['', 'one', 'both', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten'][n] || String(n);
function listWords(list: number[]): string {
  if (list.length <= 1) return list.join('');
  if (list.length > 6) return list.slice(0, 5).join(', ') + ' and ' + (list.length - 5) + ' more';
  return list.slice(0, -1).join(', ') + ' and ' + list[list.length - 1];
}
