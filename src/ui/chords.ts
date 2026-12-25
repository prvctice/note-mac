/* Chords: the plate at the keyboard's left end, the chord names on
   the keys in Chords mode, Play → Chords, and the chord in the Display. The plate is one unit with the keys (it has
   no key of its own): it shows whenever the keys do, and the rail's keys key hides both. Its Chords key (its
   far left key, a lamp lit while the plate is open) folds it away to that one key and back (kept in
   settings.chords.plateFolded), and folded it plays nothing.

   The engine plays them. Its chord performer (rust/src/chords.rs, run by the native host: rust/native-audio/src/control/
   chords_host.rs) takes every note the player plays (the keys, the computer keys, the canvas, MIDI) and turns it into its
   chord and the chord's performance (strum, arp, …), scheduled on the audio clock. This page only says what the player
   chose and shows what the engine says back:

     settings   {type: 'chords', settings}: the plate shown (the keys shown), Chords mode with the key, the performance;
                kept with the play settings (settings.chords), sent at start and on every change (and the key's root and
                scale, and whether the keys show, with it)
     plate      {type: 'chordPlate', button, down, tap}: a plate key (the pointer taps, latching; the number row holds)
     readout    the engine's `chord` event (ChordReadout): the chord sounding, its notes, the plate keys lit, the voicing

   The plate also carries how a chord plays, the same settings the Chords panel (src/ui/panels/chords-panel.ts) sets: the
   style window (the performance; a click steps it, a hold or a right-click lists them), the Latch key (Hold or Latch) and
   (variant A) the Edit key (the Chords panel's door: src/app.ts).

   The state lives in the main window (installChords); a popped-out Play reads and sets it over the `chords` bridge
   (remoteChords). The Chords panel, the plate and Play's Mode selector read it through chordsModel(), wherever they are
   built. */
import type {ChordSettings, ChordReadout, ChordButton, ChordPerformance, ChordRate, BassMode, BassSound} from '../platform/protocol.generated.js';
import {h, section, selector, latch, picker, dotGrid, repaintAll, labelled, icon, openMenu, contextMenu} from './kit.js';
import type {MenuItem} from './kit.js';
import type {DisplayPart} from './kit.js';
import {NoteDeal} from './note-deal.js';
import {paint} from './display-motion.js';
import {FACE_L, FACE_B, FACE_S, bitmap} from './display-glyphs.js';
import {textDots} from './matrix-text.js';
import {STATUS_SEP} from './note-display.js';
import type {Display} from './note-display.js';
import {serveBridge, bridgeClient} from './panel-bridge.js';
import {desktopCapabilities} from '../desktop/capabilities.js';

// ===== The state: the settings the page keeps, the engine's readout, and the screen's preview.
/** The settings kept in settings.chords (root and scale are the key's own, sent with them; the plate shows with the keys).
    plateFolded: the plate folded away to its Chords key (or by its Menu): never sent, it only clears `shown`. (The first
    fold build kept it as plateHidden: that key is read by nothing, so a plate saved folded there opens once; the next
    save drops it.) */
type Kept = Omit<ChordSettings, 'root' | 'scale' | 'shown'> & {plateFolded: boolean};
const KEPT: Kept = {keyMode: false, performance: 'chord', rate: '1/16', range: 1, pattern: 0, latch: false, lowOctave: false, bass: 'off', bassSound: 'bass', plateFolded: false};
const PERFORMANCES: readonly ChordPerformance[] = ['chord', 'strum', 'slop', 'arp', 'pattern', 'harp'];
const RATES: readonly ChordRate[] = ['1/8', '1/8T', '1/16', '1/16T', '1/32'];
/** The bass under the chords (rust/src/chords/bass.rs): what it plays, and on which of the stock basses. */
const BASS: readonly {value: BassMode; label: string}[] = [{value: 'off', label: 'Off'}, {value: 'root', label: 'Root'}, {value: 'fifth', label: 'Fifth'}, {value: 'walking', label: 'Walking'}];
const BASS_SOUNDS: readonly {value: BassSound; label: string}[] = [{value: 'bass', label: 'Bass'}, {value: 'pocketBass', label: 'Pocket Bass'}];
/** Pattern's rhythms by name (rust/src/chords.rs PATTERNS, in its order). */
export const PATTERN_NAMES = ['Eighths', 'Offbeats', 'Charleston', 'Tresillo', 'Stabs', 'Ballad', 'Bossa', 'Push'];
/** Chords mode stacks thirds on a seven-note scale. */
export const SEVEN_NOTE_SCALES = ['major', 'naturalMinor'];

export interface ChordsState {
  /** What the engine was sent: the kept settings, with the key's root and scale, Chords mode only while in key, and the
      plate shown while the keys are. */
  settings: ChordSettings;
  /** The plate folded away to its Chords key: `settings.shown` is off with it, and the keys play plain notes. */
  plateFolded: boolean;
  readout: ChordReadout | null;
  /** The screen's notes: what these settings play from Dm7 over a bar, [midi, from, to] in beats. */
  preview: [number, number, number][];
  bpm: number;
}
export interface ChordsModel {
  state(): ChordsState;
  set(patch: Partial<Kept>): void;
  onChange(fn: () => void): () => void;
}
const EMPTY: ChordsState = {settings: {...engineOf(KEPT), shown: false, root: 0, scale: 'chromatic'}, plateFolded: false, readout: null, preview: [], bpm: 100};
let model: ChordsModel = {state: () => EMPTY, set() {}, onChange: () => () => {}};
let unhook: () => void = () => {};
const listeners = new Set<() => void>();
const notify = () => { for (const fn of [...listeners]) { try { fn(); } catch (error) { console.warn('Chords listener:', error); } } };
/** The model the page reads, wherever it was built (the main window's, or a popped-out Play's). */
export function chordsModel(): ChordsModel { return model; }
/** Hear the model change (a setting, the readout). */
export function onChords(fn: () => void): () => void { listeners.add(fn); return () => { listeners.delete(fn); }; }
function provide(next: ChordsModel): void { unhook(); model = next; unhook = next.onChange(notify); notify(); }

/** What the engine is sent of the kept settings (the fold is the page's: it turns `shown` off). */
function engineOf(k: Kept): Omit<ChordSettings, 'root' | 'scale' | 'shown'> { const {plateFolded: _, ...rest} = k; return rest; }
const sanitize = (v: unknown): Kept => {
  const o = (v && typeof v === 'object' ? v : {}) as Partial<Kept>;
  return {keyMode: !!(o.keyMode ?? KEPT.keyMode),
    performance: PERFORMANCES.includes(o.performance as ChordPerformance) ? o.performance as ChordPerformance : KEPT.performance,
    rate: RATES.includes(o.rate as ChordRate) ? o.rate as ChordRate : KEPT.rate,
    range: o.range === 2 ? 2 : 1, pattern: Math.max(0, Math.min(PATTERN_NAMES.length - 1, Math.round(Number(o.pattern) || 0))),
    latch: !!(o.latch ?? KEPT.latch), lowOctave: !!(o.lowOctave ?? KEPT.lowOctave),
    bass: BASS.find(b => b.value === o.bass)?.value ?? KEPT.bass, bassSound: BASS_SOUNDS.find(b => b.value === o.bassSound)?.value ?? KEPT.bassSound, plateFolded: !!(o.plateFolded ?? KEPT.plateFolded)};
};

// ===== The main window: the settings kept and sent, the readout heard, the Display told.
export interface ChordsHost {
  settings(): Record<string, unknown>;
  save(): void;
  tempo(): number;
  send(message: {type: 'chords'; settings: ChordSettings} | {type: 'chordPlate'; button: ChordButton; down: boolean; tap?: boolean}): void;
  /** The engine's events, as they come (desktop/client.ts subscribeEvents). */
  events(fn: (events: readonly {type: string}[]) => void): void;
  /** The key changed (root, scale or mode): the panels rendered again. */
  onKey(fn: () => void): void;
  /** Whether the keys show (the rail's keys key; settings.keyboardMin): the plate shows with them (unless folded away),
      and only then do its keys, the number row and the MIDI keyboard's low octave play it. */
  keysShown(): boolean;
  onKeys(fn: () => void): void;
  /** The music facade's names and preview (core/music.ts: Rust). */
  keyChords(root: number, minor: boolean, exts: number): [number, string][];
  preview(settings: ChordSettings, bpm: number): [number, number, number][];
  display: Display | null;
  /** Open the Chords panel (the style window's Menu's Edit chords; the Edit key is a door of the panel host's). */
  openPage?(): void;
}
let installed: ChordsHost | null = null;

export function installChords(host: ChordsHost): void {
  if (!desktopCapabilities.chords || installed) return;
  installed = host;
  const own = new Set<() => void>();
  const changed = () => { for (const fn of [...own]) fn(); };
  let readout: ChordReadout | null = null, sent = '', previewKey = '', preview: [number, number, number][] = [];
  const kept = () => sanitize(host.settings().chords);
  const effective = (): ChordSettings => {
    const s = host.settings(), k = kept(), scale = String(s.scale || 'chromatic');
    return {...engineOf(k), shown: host.keysShown() && !k.plateFolded, keyMode: k.keyMode && s.scaleMode === 'scale' && SEVEN_NOTE_SCALES.includes(scale), root: (Number(s.root) || 0) % 12, scale};
  };
  const send = () => {
    const settings = effective(), key = JSON.stringify(settings);
    if (key === sent) return;
    sent = key; host.send({type: 'chords', settings});
    changed();
  };
  const state = (): ChordsState => {
    const settings = effective(), bpm = Math.round(host.tempo() || 100), key = JSON.stringify([settings.performance, settings.rate, settings.range, settings.pattern, bpm]);
    if (key !== previewKey) { previewKey = key; try { preview = host.preview(settings, bpm); } catch (_) { preview = []; } }
    return {settings, plateFolded: kept().plateFolded, readout, preview, bpm};
  };
  const local: ChordsModel = {
    state,
    set(patch) {
      const s = host.settings();
      s.chords = sanitize({...kept(), ...patch});
      host.save(); send(); changed();
    },
    onChange(fn) { own.add(fn); return () => { own.delete(fn); }; },
  };
  provide(local);
  host.onKey(send);
  host.onKeys(send);
  send();
  // The engine's readout: the plate's lamps, the voicing, the chord in the Display (held 1.4 s after it ends).
  let clearing = 0;
  host.events(events => {
    let next: ChordReadout | null = null;
    for (const e of events) if (e.type === 'chord') next = (e as unknown as {chord: ChordReadout}).chord;
    if (!next) return;
    readout = next;
    const d = host.display;
    window.clearTimeout(clearing);
    if (next.forms.length) d?.set({chord: next.forms.join(STATUS_SEP)});
    else clearing = window.setTimeout(() => { if (!readout?.forms.length) d?.set({chord: ''}); }, 1400);
    changed();
  });
  // A popped-out Play reads the state and sets it here.
  if (desktopCapabilities.popOut) {
    const bridge = serveBridge('chords', {state: () => state(), actions: {set: (patch: Partial<Kept>) => { local.set(patch); }}});
    own.add(() => bridge.changed());
  }
  mountPlate(host);
}

/** A popped-out Play: the main window's state over the `chords` bridge. */
export function remoteChords(): void {
  if (!desktopCapabilities.chords) return;
  const client = bridgeClient<ChordsState>('chords');
  provide({
    state: () => client.state() || EMPTY,
    set(patch) { client.ask('set', patch); },
    onChange(fn) { return client.subscribe(() => fn()); },
  });
}

// ===== Inks by role, never written in: the chord types in the deal's `on`, the voicing figures in `time` (the Display's
// big figures' ink), the extensions in the first readable role that is neither.
const mix = (a: string, b: string, t: number) => '#' + [1, 3, 5].map(i => Math.round(parseInt(a.slice(i, i + 2), 16) * t + parseInt(b.slice(i, i + 2), 16) * (1 - t)).toString(16).padStart(2, '0')).join('');
const takeInks = () => {
  const deal = NoteDeal.current, type = deal.ink('on'), time = deal.ink('time');
  const ext = (['visual', 'labels', 'sound', 'metronome', 'tempo'] as const).map(r => deal.ink(r)).find(i => i !== type && i !== time && i !== NoteDeal.INK.white) || NoteDeal.INK.white;
  return {type, ext, time, sound: deal.ink('sound'), labels: deal.ink('labels'), face: (ink: string) => mix(ink, '#1c1c1b', .2)};
};
/** This deal's (or this case's), worked out once for each. */
let inksOf: unknown = null, inksNow: ReturnType<typeof takeInks>;
const inks = () => { if (inksOf !== NoteDeal.current) { inksOf = NoteDeal.current; inksNow = takeInks(); } return inksNow; };

// ===== The plate: four chord types over four extensions, and Voicing's window over − and +.
/** Which design of the Chords key the plate is built with:
    A keeps the Edit key beside Latch; B has no Edit key, and the Chords key's right-click Menu (and the style window's)
    opens the Chords panel. A build constant, never a setting. */
const FOLD_KEY_VARIANT = 'A' as 'A' | 'B';
/** The style window's columns of dots: the longest performance ("pattern", 38) with air; B's narrower window (no Edit
    key under it) keeps three. */
const STYLE_COLS = FOLD_KEY_VARIANT === 'B' ? 40 : 44;
const TYPES: [ChordButton, string, string][] = [['maj', 'Maj', '1'], ['min', 'Min', '2'], ['sus', 'Sus', '3'], ['dim', 'Dim', '4']];
const EXTS: [ChordButton, string, string][] = [['6', '6', '5'], ['7', '7', '6'], ['M7', 'M7', '7'], ['9', '9', '8']];
const EXT_BITS: Record<string, number> = {'6': 1, '7': 2, 'M7': 4, '9': 8};
/** The number row and − = while the plate shows (with the keys): playing keys (held with a note), never action shortcuts. */
const CODE: Record<string, ChordButton> = {Digit1: 'maj', Digit2: 'min', Digit3: 'sus', Digit4: 'dim', Digit5: '6', Digit6: '7', Digit7: 'M7', Digit8: '9', Minus: 'down', Equal: 'up'};

function mountPlate(host: ChordsHost): void {
  const keyboard = document.getElementById('keyboard');
  if (!keyboard) return;
  const plate = h('div', null); plate.id = 'chord-plate'; plate.setAttribute('role', 'group'); plate.setAttribute('aria-label', 'Chords');
  // The colors changed: the inks again, on the plate and in its windows (the page's screens reprint with the kit's).
  const inkPlate = () => {
    const worn = NoteDeal.current.case, faces = worn ? {'--cp-type': worn.on, '--cp-type-face': worn.on, '--cp-ext': worn.on, '--cp-ext-face': worn.on, '--cp-lit': worn.onText}
      : {'--cp-type': inks().type, '--cp-type-face': inks().face(inks().type), '--cp-ext': inks().ext, '--cp-ext-face': inks().face(inks().ext), '--cp-lit': ''};
    for (const [k, v] of Object.entries(faces)) plate.style.setProperty(k, v);
    repaintAll(plate);
  };
  inkPlate(); NoteDeal.subscribe(inkPlate);
  const plateKey = (id: ChordButton, word: string, legend: string, kind: 'type' | 'ext') => {
    const b = h('button', 'cp-key ' + kind, h('i', 'lamp'), h('span', 'word', word), h('span', 'legend', legend));
    b.type = 'button'; b.dataset.k = id; b.setAttribute('aria-pressed', 'false');
    b.setAttribute('aria-label', (kind === 'type' ? word : 'add ' + word) + ', key ' + legend);
    return b;
  };
  const grid = h('div', 'cp-grid', ...TYPES.map(t => plateKey(...t, 'type')), ...EXTS.map(e => plateKey(...e, 'ext')));
  // Voicing: "voicing" over its step, in the Display's faces, the step in the time ink (compact: the step alone, between
  // − and +).
  const voicing = () => model.state().readout?.voicing ?? 0;
  // Slim (a window under 960: the plate's narrow arrangement, styles/chords.css): the windows a few columns narrower.
  let compact = false, voicingCols = 34, styleCols = STYLE_COLS;
  const voicingGrid = dotGrid(34, 22, 2, (ctx, p) => {
    const v = voicing(), fig = textDots(FACE_B, v > 0 ? '+' + v : v < 0 ? '-' + -v : '0'), cols = compact ? 16 : voicingCols;
    if (!compact) { const label = textDots(FACE_L, 'voicing'); paint(ctx, [{dots: label.dots, ink: inks().labels, alpha: .62, quiet: false}], Math.round((cols - label.w) / 2) * p, 0, p, 1); }
    paint(ctx, [{dots: fig.dots, ink: inks().time, alpha: 1, quiet: false}], Math.round((cols - fig.w) / 2) * p, (compact ? 0 : 10) * p, p, 1);
  });
  const win = h('div', 'cp-win', voicingGrid.canvas); win.setAttribute('aria-live', 'polite'); win.setAttribute('aria-label', 'Voicing');
  const step = (dir: 1 | -1, legend: string) => {
    const b = h('button', 'cp-key cp-step', h('span', 'legend', legend)); b.type = 'button'; b.dataset.k = dir > 0 ? 'up' : 'down';
    b.prepend(icon(dir > 0 ? 'plus' : 'minus', b)); b.setAttribute('aria-label', 'Voicing ' + (dir > 0 ? 'up' : 'down') + ', key ' + legend);
    return b;
  };
  // How a chord plays (the Chords panel's own settings, one model): the style window ("style" over the performance, in the
  // on ink; compact: the performance alone), the Latch key (its lamp lit: Latch; unlit: Hold) and the Edit key (the Chords
  // panel's door; compact has no room for it, and its Menu's Edit chords opens the panel). Mouse only: no key plays them.
  const performance = () => model.state().settings.performance;
  const styleGrid = dotGrid(STYLE_COLS, 22, 2, (ctx, p) => {
    const word = textDots(FACE_S, performance()), cols = styleCols;
    if (!compact) { const label = textDots(FACE_L, 'style'); paint(ctx, [{dots: label.dots, ink: inks().labels, alpha: .62, quiet: false}], Math.round((cols - label.w) / 2) * p, 0, p, 1); }
    paint(ctx, [{dots: word.dots, ink: inks().type, alpha: 1, quiet: false}], Math.round((cols - word.w) / 2) * p, (compact ? 0 : 11) * p, p, 1);
  });
  const styleWin = h('button', 'cp-win cp-style', styleGrid.canvas); styleWin.type = 'button'; styleWin.setAttribute('aria-haspopup', 'menu');
  const latchKey = h('button', 'cp-key cp-latch', h('i', 'lamp'), h('span', 'word', 'Latch')); latchKey.type = 'button';
  latchKey.setAttribute('aria-label', 'Latch: a tapped chord key stays on until it is tapped again');
  const editKey = FOLD_KEY_VARIANT === 'A' ? h('button', 'cp-key cp-edit', h('span', 'word', 'Edit')) : null;
  if (editKey) { editKey.type = 'button'; editKey.id = 'chords-edit'; editKey.setAttribute('aria-label', 'Edit chords'); editKey.title = 'Edit chords'; }
  // The Chords key (the plate takes a lot of the keys' width, so one click folds it; shown by default): the plate's far
  // left key, "Chords" on its face and a lamp lit while the plate is open, as a rail key's panel
  // shows open. A click folds the plate to this one key (it stays as it is, its lamp dark) and back; the keys take the
  // width. Folded, the plate plays nothing: `shown` goes off with it (the engine's own path, as when the keys hide), so
  // the number row, the latches and the MIDI low octave rest and every key plays its plain note. Mouse only.
  const chordsKey = h('button', 'cp-key cp-chords', h('i', 'lamp'), h('span', 'word', 'Chords')); chordsKey.type = 'button';
  chordsKey.id = 'chords-plate-key';
  const folded = () => model.state().plateFolded;
  const fold = (on: boolean) => model.set({plateFolded: on});
  chordsKey.addEventListener('click', () => fold(!folded()));
  const editItem = (): MenuItem[] => host.openPage ? [{label: 'Edit chords', run: () => host.openPage!()}] : [];
  // B: the Chords panel's door is the Chords key's right-click Menu (and the style window's Menu).
  if (FOLD_KEY_VARIANT === 'B') contextMenu(chordsKey, () => [...editItem(), {label: folded() ? 'Show chord plate' : 'Hide chord plate', run: () => fold(!folded())}], {label: 'Chords'});
  plate.dataset.variant = FOLD_KEY_VARIANT;
  plate.append(chordsKey, grid, h('div', 'cp-voicing', win, step(-1, '−'), step(1, '=')), h('div', 'cp-play', styleWin, latchKey, ...editKey ? [editKey] : []));
  keyboard.prepend(plate);
  // The keys' height sets the plate's form (styles/chords.css): tall, its keys' full faces; short (the keys at their
  // least natural height, 96 on a small page), the word lifted clear of the legend; compact (the keys' compact form, 48 or
  // 64, while Tracks is open), each key one line, lamp and word, and voicing's step between − and +.
  // The window's width sets its room: whole from 960 up; slim under 960,
  // the same keys in the same places, narrower (Chords 52, the chord keys 40, voicing 2 × 30), and the style window over
  // Latch alone (Edit has no room: the style window's Menu carries Edit chords, as compact's does), so the keys keep an
  // octave of playable keys beside it down to the 640 window.
  const slimRoom = typeof matchMedia === 'function' ? matchMedia('(max-width: 959px)') : null;
  const fit = () => {
    const height = plate.getBoundingClientRect().height;
    const form = height >= 110 ? 'tall' : height >= 72 ? 'short' : 'compact', room = slimRoom?.matches ? 'slim' : 'whole';
    if (plate.dataset.fit === form && plate.dataset.room === room) return;
    plate.dataset.fit = form; plate.dataset.room = room; compact = form === 'compact';
    voicingCols = room === 'slim' ? 32 : 34; styleCols = room === 'slim' ? 40 : STYLE_COLS;
    if (compact) { voicingGrid.resize(16, 12); styleGrid.resize(styleCols, 9); } else { voicingGrid.resize(voicingCols, 22); styleGrid.resize(styleCols, 22); }
  };
  if (typeof ResizeObserver === 'function') new ResizeObserver(fit).observe(plate);
  slimRoom?.addEventListener('change', fit);
  fit();

  const plateOn = () => model.state().settings.shown;
  const press = (button: ChordButton, down: boolean, tap = false) => host.send({type: 'chordPlate', button, down, ...tap ? {tap: true} : {}});
  // A pointer has one hand: a press on a type or an extension latches it (or lets it go), so the other press can be on
  // the keys; − and + step while pressed.
  plate.addEventListener('pointerdown', e => {
    const b = (e.target as HTMLElement).closest<HTMLElement>('.cp-key, .cp-style'); if (!b || e.button !== 0) return;
    // The plate is not the keys: a press here starts no glide along them.
    e.preventDefault(); e.stopPropagation();
    const k = b.dataset.k as ChordButton;
    if (!k) return;   // the Chords key, the style window, Latch and Edit: their clicks
    if (k === 'up' || k === 'down') { press(k, true); const up = () => { press(k, false); window.removeEventListener('pointerup', up, true); }; window.addEventListener('pointerup', up, true); }
    else press(k, true, true);
  });
  // The keyboard's keys: Enter or Space on a focused plate key taps it.
  plate.addEventListener('keydown', e => {
    const b = (e.target as HTMLElement).closest<HTMLElement>('.cp-key, .cp-style');
    if (!b || (e.key !== 'Enter' && e.key !== ' ')) return;
    e.preventDefault(); e.stopPropagation();
    const k = b.dataset.k as ChordButton;
    if (!k) { b.click(); return; }
    if (k === 'up' || k === 'down') { press(k, true); press(k, false); } else press(k, true, true);
  });
  plate.addEventListener('click', e => e.preventDefault());

  // The style window: a click steps to the next performance; a hold (400 ms) or a right-click lists them all.
  const styleItems = (): MenuItem[] => [
    ...PERF_GLYPHS.map(([id, word]) => ({label: word, checked: id === performance(), run: () => model.set({performance: id})})),
    '-', ...editItem(), {label: 'Hide chord plate', run: () => fold(true)}];
  let holding = 0, held = false;
  const letGo = () => { window.clearTimeout(holding); holding = 0; };
  styleWin.addEventListener('pointerdown', e => {
    if (e.button !== 0) return;
    held = false; letGo();
    holding = window.setTimeout(() => { holding = 0; held = true; openMenu(styleWin, styleItems(), {label: 'Style'}); }, 400);
  });
  for (const type of ['pointerup', 'pointercancel', 'pointerleave'] as const) styleWin.addEventListener(type, letGo);
  styleWin.addEventListener('click', () => {
    if (held) { held = false; return; }
    const at = PERFORMANCES.indexOf(performance());
    model.set({performance: PERFORMANCES[(at + 1) % PERFORMANCES.length]});
  });
  contextMenu(styleWin, styleItems, {label: 'Style'});
  latchKey.addEventListener('click', () => model.set({latch: !model.state().settings.latch}));

  // The number row and − =: held as the note keys are (Latch style latches them in the engine).
  // Held back only where the letters are too (rust-computer-keys.ts: a text field), and in an open Menu (its typeahead).
  // Focus never decides what the keys play: a knob, a fader, the Sound pad or a window keeps focus after a touch (they
  // take only arrows, Enter and Escape), and the letters go on playing there; so does the number row (resting it
  // while the docked Sound pad has focus would leave the letters playing plain notes).
  const typing = (t: EventTarget | null) => !!(t as HTMLElement | null)?.closest?.('input, textarea, select, [contenteditable=""], [contenteditable="true"], [role="menu"]');
  const down = new Set<string>();
  window.addEventListener('keydown', e => {
    const k = CODE[e.code];
    if (!k || !plateOn() || e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
    e.preventDefault(); e.stopImmediatePropagation();
    if (e.repeat || down.has(e.code)) return;
    down.add(e.code); press(k, true);
  }, true);
  window.addEventListener('keyup', e => {
    if (!down.delete(e.code)) return;
    e.stopImmediatePropagation();
    press(CODE[e.code], false);
  }, true);
  window.addEventListener('blur', () => { for (const code of down) press(CODE[code], false); down.clear(); });

  // The plate's lamps (the engine's: held or latched), the voicing, the keys' chord names.
  const sync = () => {
    const {readout, plateFolded} = model.state(), lit = new Set(readout?.plate || []);
    plate.toggleAttribute('data-folded', plateFolded);
    chordsKey.classList.toggle('on', !plateFolded); chordsKey.setAttribute('aria-expanded', String(!plateFolded));
    chordsKey.title = plateFolded ? 'Show chord plate' : 'Hide chord plate';
    chordsKey.setAttribute('aria-label', 'Chords: ' + chordsKey.title.toLowerCase() + (FOLD_KEY_VARIANT === 'B' ? '; right-click for Edit chords' : ''));
    for (const b of plate.querySelectorAll<HTMLElement>('.cp-key[data-k]')) {
      const k = b.dataset.k!; if (k === 'up' || k === 'down') continue;
      const on = lit.has(k); b.classList.toggle('lit', on); b.setAttribute('aria-pressed', String(on));
    }
    voicingGrid.repaint();
    const {performance: style, latch: latched} = model.state().settings;
    styleWin.setAttribute('aria-label', 'Style: ' + style + '. Click for the next, hold for the list');
    styleGrid.repaint();
    latchKey.classList.toggle('on', latched); latchKey.setAttribute('aria-pressed', String(latched));
    labelKeys();
  };
  // Chords mode: each key in the key carries its chord's name (as the C keys carry theirs); the rest are In key's own
  // quiet keys (the keyboard's .out).
  let labelled = '';
  function labelKeys(force = false): void {
    const {settings, readout} = model.state();
    const exts = (readout?.plate || []).reduce((bits, k) => bits | (EXT_BITS[k] || 0), 0);
    const key = JSON.stringify([settings.keyMode, settings.root, settings.scale, exts]);
    if (key === labelled && !force) return;
    labelled = key;
    let named: Map<number, string> | null = null;
    if (settings.keyMode) { try { named = new Map(host.keyChords(settings.root, /minor/i.test(settings.scale), exts)); } catch (_) { named = null; } }
    for (const k of document.querySelectorAll<HTMLElement>('#keys .key')) {
      let l = k.querySelector<HTMLElement>('.key-label');
      const pc = ((Number(k.dataset.pitch) % 12) + 12) % 12, name = named?.get(pc);
      if (k.dataset.octLabel === undefined) k.dataset.octLabel = l && !l.classList.contains('chord-name') ? l.textContent || '' : '';
      if (name) {
        if (!l) { l = h('span', 'key-label'); k.append(l); }
        l.className = 'key-label chord-name'; l.textContent = name;
      } else if (l) {
        if (k.dataset.octLabel) { l.className = 'key-label'; l.textContent = k.dataset.octLabel; } else l.remove();
      }
    }
  }
  // The keyboard builds its keys again on an octave shift, a resize or a new key: their names come back with them.
  const keys = document.getElementById('keys');
  if (keys) new MutationObserver(() => labelKeys(true)).observe(keys, {childList: true});
  onChords(sync);
  sync();
}

// ===== The Chords panel's page (src/ui/panels/chords-panel.ts): how a held chord plays (the performance, its rate, range and pattern, the screen of the order its
// notes come in), Hold or Latch, the MIDI keyboard's low octave, and the bass under the chords.
const PERF_GLYPHS: [ChordPerformance, string, string][] = [
  ['chord', 'Chord', '..##..... ..##..... ......... ..##..... ..##..... ......... ..##..... ..##.....'],
  ['strum', 'Strum', '......### ......### ......... ...###### ...###### ......... ######### #########'],
  ['slop', 'Slop', '.......## .......## ......... ...###### ...###### ......... ######### #########'],
  ['arp', 'Arp', '......##. ......##. ......... ...##.... ...##.... ......... ##....... ##.......'],
  ['pattern', 'Pattern', '##..##.## ##..##.## ......... ##..##.## ##..##.## ......... ##..##.## ##..##.##'],
  ['harp', 'Harp', '........# .......#. ......#.. .....#... ....#.... ...#..... ..#...... .#.......'],
];
const ONE_SHOT: readonly ChordPerformance[] = ['strum', 'slop', 'harp'];
const NAMES = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B'];
/** The screen's columns (sixteenths of a bar). */
const BAR = 16, LABEL_W = 34;

export interface ChordsPage {
  readonly el: HTMLElement;
  /** The panel display's rest readout. */
  rest(): DisplayPart[];
}
/** Build the Chords panel's page (chords-panel.ts, in the main window or the panel's own window). */
export function buildChordsPage(): ChordsPage {
  const s = () => model.state().settings;
  const set = (patch: Partial<Kept>) => model.set(patch);
  const perfKeys = PERF_GLYPHS.map(([id, word, glyph]) => {
    const g = bitmap(glyph);
    const b = h('button', 'kit-key perf-key'); b.type = 'button'; b.dataset.perf = id; b.setAttribute('role', 'radio');
    const grid = dotGrid(g.w, g.h, 3, (ctx, p) => {
      const lit = s().performance === id, cs = getComputedStyle(b);
      paint(ctx, [{dots: g.dots, ink: lit ? cs.getPropertyValue('--kit-ink-pair').trim() || '#141414' : cs.getPropertyValue('--case-muted').trim() || '#bdbab3', alpha: lit || cs.getPropertyValue('--case-muted') ? 1 : .8, quiet: false}], 0, 0, p, 1);
    });
    b.append(grid.canvas, h('span', 'kit-label', word));
    b.addEventListener('click', () => set({performance: id}));
    return {b, id, repaint: grid.repaint};
  });
  const perfSel = h('div', 'perf-sel', ...perfKeys.map(k => k.b)); perfSel.setAttribute('role', 'radiogroup'); perfSel.setAttribute('aria-label', 'Performance');
  // Arrows move the choice, as the kit's selectors do.
  perfSel.addEventListener('keydown', e => {
    const at = perfKeys.findIndex(k => k.b === e.target); if (at < 0) return;
    const to = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? (at + 1) % perfKeys.length : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? (at - 1 + perfKeys.length) % perfKeys.length : -1;
    if (to < 0) return;
    e.preventDefault(); perfKeys[to].b.focus(); set({performance: perfKeys[to].id});
  });

  // The screen: one row of lamps per note (highest at the top), time running right over one bar in sixteenths (Strum,
  // Slop and Harp, which are over in a moment, spread out in the order their notes come); what has sounded at full ink,
  // what is still to come quiet, the playhead a column of white lamps while a chord sounds.
  let playhead = -1;
  const fallGrid = dotGrid(140, 84, 2, (ctx, p) => {
    const {settings, preview} = model.state();
    const notes = [...new Set(preview.map(n => n[0]))].sort((a, b) => a - b);
    if (!notes.length) return;
    let events = preview.map(([m, from, to]) => ({m, from: from * 4, to: to * 4}));
    if (ONE_SHOT.includes(settings.performance)) {
      const starts = [...new Set(events.map(e => Math.round(e.from * 1000)))].sort((a, b) => a - b), span = Math.max(1, starts.length - 1);
      const last = starts[starts.length - 1] || 1;
      events = events.map(e => ({...e, from: Math.round(e.from * 1000 / last * span) || 0, to: BAR}));
    }
    const k = p / 2, n = notes.length, total = 2 * n - 1;
    const W = ctx.canvas.width, H = ctx.canvas.height, x0 = LABEL_W * k;
    const q = Math.min((W - x0) / BAR, H / total), y0 = (H - total * q) / 2, r = q * .36;
    const dot = (col: number, row: number, ink: string, a: number) => { ctx.globalAlpha = a; ctx.fillStyle = ink; ctx.beginPath(); ctx.arc(x0 + (col + .5) * q, y0 + (row + .5) * q, r, 0, Math.PI * 2); ctx.fill(); };
    const rowOf = (m: number) => (n - 1 - notes.indexOf(m)) * 2;
    const lit = new Map<string, boolean>();
    // A note's columns: from its start to the column before the one it ends in (so repeated hits show their rhythm), a
    // note held to the bar's end to the end.
    for (const e of events) {
      const end = e.to >= BAR - .01 ? BAR : Math.max(Math.floor(e.from) + 1, Math.ceil(e.to) - 1);
      for (let col = Math.floor(e.from); col < Math.min(BAR, end); col++) lit.set(rowOf(e.m) + ':' + col, playhead < 0 || col <= playhead);
    }
    for (let row = 0; row < total; row++) for (let col = 0; col < BAR; col++) {
      const l = lit.get(row + ':' + col);
      if (l !== undefined) dot(col, row, inks().sound, l ? 1 : .26);
      else dot(col, row, '#ffffff', col === playhead ? .5 : .05);
      if (l !== undefined && col === playhead) dot(col, row, '#ffffff', .35);
    }
    ctx.globalAlpha = 1;
    // the notes' names, in the Display's micro labels
    const lp = Math.min(2 * k, q / 5.2);
    notes.forEach(m => { const d = textDots(FACE_L, NAMES[m % 12].replace('♯', '#')); paint(ctx, [{dots: d.dots, ink: inks().labels, alpha: .62, quiet: false}], 0, Math.round(y0 + (rowOf(m) + .5) * q - 3.5 * lp), lp, 1); });
  });
  const fall = h('div', 'fall', fallGrid.canvas);
  new ResizeObserver(() => { const w = fall.clientWidth - 24; if (w > 40) fallGrid.resize(Math.floor(w / 2), 84); }).observe(fall);

  const off = () => s().performance === 'chord';
  const rate = picker<ChordRate>({label: 'Rate', options: RATES.map(v => ({value: v, label: v})), value: () => s().rate, choose: v => set({rate: v}), compact: true, disabled: off,
    items: () => RATES.map(v => ({label: v, checked: v === s().rate, run: () => set({rate: v})})),
    hint: ['how fast the notes come: the arp’s and the pattern’s steps, the strum’s speed', 'how fast the notes come']});
  const range = selector<number>({label: 'Range', options: [{value: 1, label: '1 oct'}, {value: 2, label: '2 oct'}], value: () => s().range, choose: v => set({range: v}), compact: true, even: true,
    disabled: off, hint: ['two octaves add the chord an octave up', 'adds the octave up']});
  const pattern = picker<number>({label: 'Pattern', options: PATTERN_NAMES.map((name, i) => ({value: i, label: name})), value: () => s().pattern, choose: v => set({pattern: v}), compact: true,
    disabled: () => s().performance !== 'pattern', items: () => PATTERN_NAMES.map((name, i) => ({label: name, checked: i === s().pattern, run: () => set({pattern: i})})),
    hint: ['the rhythm the pattern plays the chord in', 'its rhythm']});
  // Range, or for Pattern (whose rhythm is the whole chord's) its rhythm in Range's place.
  const rangeCtl = labelled('Range', range.el), patternCtl = labelled('Pattern', pattern.el);
  const perfZone = section('Performance', perfSel, fall, h('div', 'pair-line', labelled('Rate', rate.el), rangeCtl, patternCtl));
  perfZone.classList.add('perf-zone');
  const style = selector<string>({label: 'Play style', options: [{value: 'hold', label: 'Hold'}, {value: 'latch', label: 'Latch'}], value: () => s().latch ? 'latch' : 'hold',
    choose: v => set({latch: v === 'latch'}), fill: true, even: true, hint: ['latch keeps a tapped chord key on until it is tapped again', 'latch keeps a tapped key on']});
  const low = latch('Low octave plays chords', {on: () => s().lowOctave, set: v => set({lowOctave: v}), hint: ['the lowest octave of a MIDI keyboard (C2 to B2) plays the plate’s keys', 'C2 to B2 play the plate']});
  const bass = selector<BassMode>({label: 'Bass', options: [...BASS], value: () => s().bass, choose: v => set({bass: v}), fill: true, even: true,
    hint: ['the root on each bar, the root and its fifth, or a note on every beat', 'the root, its fifth or every beat']});
  const bassSound = selector<BassSound>({label: 'Bass sound', options: [...BASS_SOUNDS], value: () => s().bassSound, choose: v => set({bassSound: v}), fill: true, even: true,
    hint: ['the instrument the bass is played on', 'its instrument']});
  const bassSoundCtl = labelled('Sound', bassSound.el), bassZone = section('Bass', bass.el, bassSoundCtl);
  bassZone.classList.add('bass-zone');
  const right = h('div', 'right-zone', section('Play style', style.el), section('MIDI keyboard', h('div', 'latch-line', low.el)), bassZone);
  const el = h('div', 'pg play-page chords-page', h('div', 'play-zones', perfZone, h('i', 'col-rule'), right));
  el.dataset.page = 'chords';

  const sync = () => {
    const now = s();
    for (const k of perfKeys) { const lit = k.id === now.performance; k.b.classList.toggle('lit', lit); k.b.setAttribute('aria-checked', String(lit)); k.b.tabIndex = lit ? 0 : -1; k.repaint(); }
    rangeCtl.hidden = now.performance === 'pattern'; patternCtl.hidden = !rangeCtl.hidden;
    rate.sync(); range.sync(); pattern.sync(); style.sync(); low.sync();
    bassSoundCtl.hidden = now.bass === 'off'; bass.sync(); bassSound.sync();
    fallGrid.repaint();
  };
  onChords(sync);
  sync();
  // The playhead runs its bar while a chord sounds (and the page shows).
  let t0 = 0;
  const loop = (now: number) => {
    requestAnimationFrame(loop);
    if (!el.isConnected || el.hidden) return;
    const st = model.state(), sounding = !!st.readout?.forms.length, bar = 60 / (st.bpm || 100) * 4 * 1000;
    if (sounding) { if (!t0) t0 = now; const next = Math.floor(((now - t0) % bar) / bar * BAR); if (next !== playhead) { playhead = next; fallGrid.repaint(); } }
    else if (t0 || playhead >= 0) { t0 = 0; playhead = -1; fallGrid.repaint(); }
  };
  requestAnimationFrame(loop);
  return {el, rest() {
    const {settings, readout} = model.state();
    const forms = readout?.forms || [];
    return [{label: 'chord', value: forms.length ? forms[forms.length - 1] : '–', ink: 'time'},
      {label: 'play', value: settings.performance + (settings.performance === 'chord' ? '' : settings.performance === 'pattern' ? ' ' + PATTERN_NAMES[settings.pattern].toLowerCase() : ' ' + settings.rate), ink: 'on'},
      ...settings.performance === 'chord' || settings.performance === 'pattern' ? [] : [{label: 'range', value: settings.range + ' oct'}],
      {label: 'style', value: settings.latch ? 'latch' : 'hold'},
      ...settings.bass === 'off' ? [] : [{label: 'bass', value: settings.bass}]];
  }};
}
