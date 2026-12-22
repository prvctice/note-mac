/* The Sound and Play panels' own controls: the instrument choice and its character (attack, release, tone, reverb,
   level, the organ's registration and chorus, the rotary, the pad and its three knobs, the square), Sound on / Muted
   and Play → Key & tempo (mode, root, scale, the key line, the tempo you drag or tap, the click).

   The markup is the Sound and Play panels' (src/ui/panels/sound-panel.ts and play-panel.ts build their views, with the
   ids this reads, before this runs; their choice containers carry kitChoice); this fills the
   lists and keeps every control in step with the settings: render() after any change (main.js's refreshControls), and
   each control writes through the modules that own the setting (instruments.select, the engine, the click) and
   saves. onRender(fn) runs after every render (field-ui.ts's range fills). Import-only (main.js creates
   it). */

import {bindPointDrag} from './sound-pad.js';
import {handDown, whenLetGo} from './hand.js';

/* A small structural DOM: what this file uses of HTMLElement (tests run it on tests/lib/fake-dom.cjs). */
export interface Node$ {
  textContent: string | null;
  hidden: boolean;
  disabled: boolean;
  value: string;
  min?: string;
  className: string;
  dataset: Record<string, string | undefined>;
  classList: {add(c: string): void; remove(c: string): void; toggle(c: string, on?: boolean): unknown; contains(c: string): boolean};
  style: {setProperty(name: string, value: string): void};
  children: ArrayLike<Node$> | Node$[];
  setAttribute(name: string, value: string): void;
  getAttribute(name: string): string | null;
  addEventListener(type: string, fn: (event: Event & {clientY?: number; pointerId?: number}) => void): void;
  append(...nodes: Node$[]): void;
  replaceChildren(...nodes: Node$[]): void;
  closest(selector: string): Node$ | null;
  kitPresets?(pad: SoundPadModel): void;
  /** A container that draws its own choice (the Play and Sound panels' kit controls, src/ui/panels/): segmented()
      hands it the options, the current value and what a pick does, instead of building words. */
  kitChoice?(options: ChoiceOption<unknown>[], current: unknown, pick: (value: unknown) => void): void;
  contains(node: unknown): boolean;
  querySelector(selector: string): Node$ | null;
  focus(options?: {preventScroll?: boolean}): void;
  click(): void;
  dispatchEvent?(event: Event): boolean;
  setPointerCapture?(id: number): void;
  readonly selectedOptions?: ArrayLike<Node$>;
}
/** One choice of a row: its value and word; an instrument also says whether it is the library's (`group`), whether it
    cannot be chosen now (`disabled`) and the library's word for why (`note`: Loading, Not playing, Missing). */
export interface ChoiceOption<T> { value: T; label: string; group?: 'library'; origin?: string; disabled?: boolean; note?: string; title?: string }
export interface Doc$ {
  getElementById(id: string): unknown;
  createElement(tag: string): unknown;
  readonly activeElement: unknown;
}
export interface Instrument { id: string; name: string; description: string; controls: readonly string[] }
export interface ControlSettings {
  instrument: string; attackMs: number; releaseMs: number; brightness: number; reverb: number; volume: number;
  rotary: string; organRegistration: string; organChorus: string;
  scale: string; scaleMode: string; root?: number; bpm: number;
  [key: string]: unknown;
}
/** The square under the instrument (desktop): across is Clean ↔ Worn (the armed track's Attitude axis x), up is
    Close ↔ Far (its Environment axis x). The host owns the values; the square shows them and sends moves. */
export interface SoundSquareModel {
  /** Where the point is ([worn, far], each 0..1); null while there is nothing to move (the square hides). */
  position(): [number, number] | null;
  move(x: number, y: number): void;
  /** The armed track plays in its own environment, so the song's room (the Reverb knob) no longer reaches it. */
  ownRoom(): boolean;
  /** The armed track's sound was moved from the instrument as made (it has fields of its own). */
  moved(): boolean;
  /** Back to the instrument's own sound, as it was made (the Reset key, a double-click on the square). */
  reset(): void;
  onChange(fn: () => void): void;
}
/** One player control of the chosen instrument (desktop): the pad's `pad_x` and `pad_y`, the knobs `k1`, `k2`, `k3`, a
    synth's `glide`. */
export interface PlayerControlView {
  name: string; label: string; value: number; default: number;
  poles?: [string, string] | null;
  readout?: {from: number; to: number; unit: string; exponential: boolean} | null;
}
/** A control's label as its knob prints it, and what a label adds in brackets ("Glide (one note at a time)"), which
    the display says when the knob is touched. */
export const knobWords = (label: string): {name: string; note: string} => { const m = /^(.+?) \((.+)\)$/.exec(label); return {name: m?.[1] ?? label, note: m?.[2] ?? ''}; };
/** Whether a control is the instrument's Glide: the Analog synth's is its second knob, the other synths' their own. */
export const isGlide = (c: {name: string; label: string}): boolean => c.name === 'glide' || /^Glide\b/.test(c.label);
/** The pad and three knobs (desktop): the armed track's instrument's own controls. The host owns the values. */
export interface SoundPadModel {
  /** The controls, or null when the instrument declares none (a capture: the square moves its fields instead). */
  controls(): PlayerControlView[] | null;
  /** Which instrument controls() are: the armed track's, or the one just chosen for it before the engine has said so. */
  instrument?(): string;
  /** The controls the armed track shows playing `id` (the values it keeps for it, else the resting ones); a popped-out
      Sound shows them at once when an instrument is chosen there (controls-bridge.ts). */
  controlsFor?(id: string): PlayerControlView[] | null;
  /** Move some controls (0..1 each); the pad and knobs follow at once, the engine shortly. `forInstrument`: the instrument
      whose control the gesture began on; a move made on another instrument's control than the one playing now is dropped.
      `held`: the hand is still on it ([`letGo`] follows). */
  set(values: Record<string, number>, forInstrument?: string, held?: boolean): void;
  letGo?(): void;
  onChange(fn: () => void): void;
}
/** A knob's shown value for its 0..1 position. */
export function readoutText(c: PlayerControlView, value = c.value): string {
  const r = c.readout;
  if (!r) return '';
  const t = Math.max(0, Math.min(1, value)), v = r.exponential ? r.from * Math.pow(r.to / r.from, t) : r.from + (r.to - r.from) * t;
  const span = Math.abs(r.to - r.from), digits = span >= 20 || Math.abs(v) >= 100 ? 0 : span >= 2 ? 1 : 2;
  const text = v.toFixed(digits);
  return r.unit === '%' ? text + '%' : r.unit ? text + ' ' + r.unit : text;
}
/** The 0..1 position a typed readout names (the inverse of readoutText), or NaN. */
export function readoutValue(c: PlayerControlView, text: string): number {
  const r = c.readout, n = parseFloat(String(text).replace(',', '.'));
  if (!r || !Number.isFinite(n)) return NaN;
  const t = r.exponential ? (n > 0 ? Math.log(n / r.from) / Math.log(r.to / r.from) : NaN) : (n - r.from) / (r.to - r.from);
  return Math.max(0, Math.min(1, t));
}
export interface TrackLevel { channel: string; db: number }
export interface SoundControlsHost {
  trackLevel(): TrackLevel;
  setTrackLevel(channel: string, db: number): void;
  document: Doc$;
  settings(): ControlSettings;
  save(): void;
  /** Every control that changes a setting re-renders the panel through main.js (refreshControls). */
  refresh(): void;
  instruments: {list: readonly Instrument[]; resolve(id: string): Instrument; releaseTime(id: string, value: number): number};
  /** The one writer of the instrument (src/audio/instruments.ts select). */
  selectInstrument(id: string): void;
  /** Library instruments (desktop: captured, or written by Claude or a script into the library folder), offered after
      the built-ins; they play with their own authored attitude and environment. The website has none. */
  library?: {list(): readonly {id: string; name: string; description: string; bundled?: boolean; origin?: string}[]; playable(id: string): boolean; word(id: string): string; problem?(id: string): string; note?(id: string): string} | null;
  /** The pad and three knobs (desktop); the website has none. With the stock suite in the library (its entries are
      `bundled`), the panel lists the suite in place of the old built-ins, which stay playable by id. */
  pad?: SoundPadModel | null;
  /** The square (desktop); the website has none. */
  square?: SoundSquareModel | null;
  muted(): boolean;
  /** Sound on (waking the audio first) or Muted. */
  setMuted(muted: boolean): void;
  engine: {setReverb(v: number): void; setVolume(v: number): void; setRotary(v: string): void; setOrganChorus(v: string): void};
  scales: string[];
  scaleLabels: Record<string, string>;
  rootNames: readonly string[];
  setScale(scale: string): void;
  setScaleMode(mode: string): void;
  setRoot(root: number): void;
  click: {tap(): void; tapTempo(): void; showTempo(): void; requestTempo(bpm: number): void; tempo(): number};
  clampTempo(bpm: number): number;
}
export interface SoundControls {
  render(): void;
  renderLevel(): void;
  /** Only the square (its point, and Reverb while the track has its own room): the host's sound changed. */
  renderSquare(): void;
  onRender(fn: () => void): void;
}

const pct = (v: number): string => Math.round(v * 100) + '%';

// Sound's Level and the armed track's Mixer fader edit the same value, in dB.
// The monitor gain is a separate listening preference and never a track setting.
export const LEVEL_FLOOR_DB = -60, LEVEL_TOP_DB = 6;
export function levelText(db: number): string {
  if (!(db > LEVEL_FLOOR_DB)) return 'Off';
  const n = Math.round(db * 10) / 10;
  return (n < 0 ? '−' : n > 0 ? '+' : '') + Math.abs(n) + ' dB';
}
export function levelFromText(text: string): number {
  const t = String(text).trim().toLowerCase().replace('−', '-');
  if (/^(off|-?∞|-?inf)$/.test(t)) return LEVEL_FLOOR_DB;
  const match = t.match(/^([+-]?(?:\d+(?:\.\d*)?|\.\d+))\s*(db|%)?$/);
  if (!match) return NaN;
  const value = Number(match[1]);
  const db = match[2] === '%' ? (value > 0 ? 20 * Math.log10(value / 100) : LEVEL_FLOOR_DB) : value;
  return Math.min(LEVEL_TOP_DB, Math.max(LEVEL_FLOOR_DB, db));
}

export function createSoundControls(host: SoundControlsHost): SoundControls {
  const doc = host.document, $ = (id: string): Node$ => doc.getElementById(id) as Node$;
  const make = (tag: string): Node$ => doc.createElement(tag) as Node$;
  const after: (() => void)[] = [];

  // A row of words, one chosen (aria-pressed, .active), rebuilt on every render; focus stays on the word it was on.
  // A container with kitChoice (the Play panel's kit controls) draws the choice itself.
  function segmented<T>(container: Node$, options: ChoiceOption<T>[], current: T, pick: (value: T) => void, decorate?: (b: Node$, label: string) => void): void {
    if (container.kitChoice) { container.kitChoice(options, current, pick as (value: unknown) => void); return; }
    const active = doc.activeElement as Node$ | null;
    const focused = active && container.contains(active) ? (active.getAttribute('aria-label') || active.textContent) : null;
    container.replaceChildren();
    for (const opt of options) {
      const b = make('button');
      b.setAttribute('type', 'button');
      b.dataset.value = String(opt.value);
      b.setAttribute('aria-pressed', String(opt.value === current));
      b.textContent = opt.label;
      if (opt.value === current) b.classList.add('active');
      if (decorate) decorate(b, opt.label);
      b.addEventListener('click', () => { pick(opt.value); });
      container.append(b);
      if (opt.label === focused) b.focus({preventScroll: true});
    }
  }
  // Instrument names are words wrapped once, with their name as the label.
  const nameWord = (b: Node$, label: string): void => {
    b.setAttribute('aria-label', label);
    const text = make('span'); text.className = 'choice-name'; text.textContent = label; text.dataset.name = label;
    b.textContent = ''; b.replaceChildren(text);
  };

  // ===== Ranges: a setting, its readout, what else changes with it.
  interface Range { input: Node$; val: Node$; key: string; fmt: (v: number) => string }
  const ranges: Range[] = [];
  function range(id: string, key: string, fmt: (v: number) => string, onChange?: () => void): void {
    const input = $(id), val = $(id + '-val');
    input.dataset.setting = key;
    ranges.push({input, val, key, fmt});
    input.addEventListener('input', () => {
      const settings = host.settings(), p = parseFloat(input.value);
      settings[key] = p;
      val.textContent = fmt(settings[key] as number);
      host.save();
      if (onChange) onChange();
    });
  }
  range('set-attack', 'attackMs', v => Math.round(v) + 'ms');
  range('set-release', 'releaseMs', v => {
    const r = host.instruments.releaseTime(host.settings().instrument, v);
    return r >= 1 ? r.toFixed(1) + 's' : Math.round(r * 1000) + 'ms';
  });
  range('set-brightness', 'brightness', v => Math.round(v / 8500 * 100) + '%');
  range('set-reverb', 'reverb', pct, () => { host.engine.setReverb(host.settings().reverb); });
  const level = $('set-volume'), readout = $('set-volume-val');
  const restore = doc.getElementById('restore-monitor') as Node$ | null;
  function renderLevel() {
    const {channel, db} = host.trackLevel();
    if (level.dataset.channel !== channel) level.dataset.channel = channel;
    if (Number(level.value) !== db || !level.value) level.value = String(db);
    const text = levelText(db);
    if (readout.textContent !== text) readout.textContent = text;
    if (restore) {
      const gain = host.settings().volume;
      const output = levelText(20 * Math.log10(gain));
      restore.hidden = false;
      if (restore.dataset.output !== output) {
        restore.dataset.output = output;
        const label = restore.querySelector('.kit-label');
        if (label) label.textContent = 'Output ' + output;
        restore.setAttribute('aria-label', 'Listening level ' + output + '. Change playback volume');
      }
    }
  }
  level.addEventListener('input', () => {
    const db = Number(level.value), channel = level.dataset.channel;
    if (channel && Number.isFinite(db)) host.setTrackLevel(channel, db);
    renderLevel();
  });
  restore?.addEventListener('note-restore-monitor', event => {
    const db = (event as CustomEvent<number>).detail ?? 0;
    if (!Number.isFinite(db) || db > 0 || db < -60) return;
    const gain = 10 ** (db / 20);
    host.settings().volume = gain;
    host.engine.setVolume(gain);
    host.save();
    renderLevel();
  });

  // ===== The square: drag the point anywhere (it jumps there, then follows); arrows nudge it. While held the point
  // follows the pointer, not the replies; let go and it shows the host's value.
  const square = host.square || null, squareEl = doc.getElementById('sound-square') as Node$ | null;
  const plane = doc.getElementById('sound-square-plane') as (Node$ & HTMLElement) | null, dot = plane?.querySelector<HTMLElement>('.sound-dot');
  let held: [number, number] | null = null;
  function placeDot(p: [number, number]): void {
    if (!dot || !plane) return;
    dot.style.setProperty('left', (p[0] * 100) + '%'); dot.style.setProperty('top', ((1 - p[1]) * 100) + '%');
    plane.setAttribute('aria-valuenow', String(Math.round(p[0] * 100)));
    plane.setAttribute('aria-valuetext', 'Worn ' + Math.round(p[0] * 100) + '%, far ' + Math.round(p[1] * 100) + '%');
  }
  // The Reset key (sound-panel.ts puts it in the panel's head) asks for the instrument's own sound back.
  const squareReset = doc.getElementById('sound-square-reset') as Node$ | null;
  let checkDrag: (() => void) | undefined;
  function renderSquare(): void {
    checkDrag?.();
    if (!squareEl) return;
    const p = host.pad?.controls() ? null : square?.position() || null;
    squareEl.hidden = !p;
    if (squareReset) squareReset.hidden = !p || !square?.moved();
    if (p && !held) placeDot(p);
    // The song's room is the Reverb knob's; a track in a room of its own no longer hears it, so it steps aside.
    const reverbRow = host.pad?.controls() ? null : $('set-reverb').closest('.panel-row');
    if (reverbRow) {
      const hide = !!square?.ownRoom();
      if (reverbRow.dataset.ownRoom !== String(hide)) { reverbRow.dataset.ownRoom = String(hide); render(); }
    }
  }
  if (square && plane && dot) {
    const moveTo = (x: number, y: number) => { held = [Math.max(0, Math.min(1, x)), Math.max(0, Math.min(1, y))]; placeDot(held); square.move(held[0], held[1]); };
    checkDrag = bindPointDrag(plane, dot, () => held || square.position(), moveTo, () => {},
      () => { held = null; renderSquare(); }, () => host.trackLevel().channel + ':' + host.settings().instrument);
    plane.addEventListener('keydown', (e: KeyboardEvent) => {
      const step = e.shiftKey ? 0.1 : 0.02, d = ({ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step]} as Record<string, number[]>)[e.key];
      const p = square.position();
      if (!d || !p) return;
      e.preventDefault(); e.stopPropagation(); moveTo(p[0] + d[0], p[1] + d[1]); held = null;
    });
    // A double-click rests the square (as the pad's does): the instrument's own sound, as it was made.
    plane.addEventListener('dblclick', () => { square.reset(); });
    squareReset?.addEventListener('note-square-reset', () => { square.reset(); });
    square.onChange(renderSquare);
  }

  // ===== The pad's knobs (desktop): k1, k2, k3 and glide are #set-k1..3 and #set-glide (field-ui.ts gives them their dials). Each names
  // itself from the instrument (label, readout); a turn moves the armed track's control through the pad model.
  const pad = host.pad || null, padEl = doc.getElementById('sound-pad') as Node$ | null;
  // A knob's gesture belongs to the instrument it began on (pressed then): should the instrument change under it, its
  // moves are dropped and the knob shows the new instrument's value (pad.set's forInstrument).
  const padKnobs = ['k1', 'k2', 'k3', 'glide'].map(name => ({name, input: doc.getElementById('set-' + name) as Node$ | null, val: doc.getElementById('set-' + name + '-val') as Node$ | null, began: null as {channel: string; id: string | null} | null}));
  const letGo = () => pad?.letGo?.();
  for (const k of padKnobs) {
    const row = k.input?.closest('.panel-row');
    row?.addEventListener('pointerdown', () => { k.began = {channel: host.trackLevel().channel, id: pad?.instrument?.() ?? null}; });
    for (const type of ['pointerup', 'pointercancel']) (doc as unknown as Node$).addEventListener?.(type, () => { k.began = null; });
    k.input?.addEventListener('note-knob-reset', () => {
      if (!pad) return;
      const control = pad.controls()?.find(c => c.name === k.name);
      if (control) pad.set({[k.name]: control.default}, pad.instrument?.() || undefined);
    });
    k.input?.addEventListener('input', () => {
      const v = parseFloat(k.input!.value), c = pad?.controls()?.find(c => c.name === k.name), now = pad?.instrument?.() ?? null;
      if (!pad || !c || !Number.isFinite(v)) return;
      if (k.began && (k.began.channel !== host.trackLevel().channel || k.began.id !== now)) { k.input!.value = String(c.value); if (k.val) k.val.textContent = readoutText(c); return; }
      const held = handDown();
      pad.set({[k.name]: v}, (k.began?.id ?? now) || undefined, held);
      if (held) whenLetGo(letGo);
      if (k.val) k.val.textContent = readoutText(c, v);
    });
  }
  let glideAt = 'glide';
  /** Show the chosen instrument's pad and knobs; false when it has none (the old controls show). */
  function renderPad(): boolean {
    const controls = pad?.controls() || null;
    if (padEl) padEl.hidden = !controls;
    if (pad) padEl?.kitPresets?.(pad);
    for (const k of padKnobs) {
      const row = k.input?.closest('.panel-row'), c = controls?.find(c => c.name === k.name);
      if (!row || !k.input) continue;
      row.hidden = !c;
      if (!c) continue;
      const label = row.querySelector('label');
      const words = knobWords(c.label);
      if (label) label.textContent = words.name;
      k.input.dataset.note = words.note;
      row.dataset.midiTarget = isGlide(c) ? 'glide' : c.name;
      // A hand on it keeps its own value, unless the control is now another instrument's or track's.
      const theirs = !!k.began && k.began.channel === host.trackLevel().channel && k.began.id === (pad?.instrument?.() ?? null);
      if (!theirs) k.input.value = String(c.value);
      k.input.setAttribute('aria-label', c.label);
      if (c.readout) k.input.dataset.readout = JSON.stringify(c.readout); else delete k.input.dataset.readout;
      if (k.val) k.val.textContent = readoutText(c);
    }
    // Glide has one place on every synth: last, beside Level.
    const glide = controls?.find(isGlide)?.name || 'glide';
    if (glide !== glideAt) {
      glideAt = glide;
      const level = (doc.getElementById('set-volume') as unknown as Element | null)?.closest('.panel-row');
      for (const k of [...padKnobs.filter(k => k.name !== glide), ...padKnobs.filter(k => k.name === glide)]) {
        const row = k.input?.closest('.panel-row') as unknown as Element | null | undefined;
        if (row) level?.before(row);
      }
    }
    return !!controls;
  }
  pad?.onChange(() => { renderPad(); for (const fn of after) fn(); });

  // ===== Tempo: drag the figure up or down, or tap it (with direct entry on: field-ui.js turns it into a field).
  const bpmEl = $('bpm-display');
  let bpmDrag: {y: number; bpm: number; moved: boolean} | null = null;
  bpmEl.addEventListener('pointerdown', e => {
    bpmDrag = {y: e.clientY!, bpm: host.click.tempo(), moved: false};
    try { bpmEl.setPointerCapture?.(e.pointerId!); } catch (_) { /* not capturable */ }
    e.preventDefault();
  });
  bpmEl.addEventListener('pointermove', e => {
    if (!bpmDrag) return;
    if (Math.abs(e.clientY! - bpmDrag.y) > 3) bpmDrag.moved = true;
    if (!bpmDrag.moved) return;
    // A request to the tempo's owner (the website's settings, the desktop's engine): shown at once, every surface.
    host.click.requestTempo(host.clampTempo(Math.round(bpmDrag.bpm + (bpmDrag.y - e.clientY!) / 3)));
  });
  bpmEl.addEventListener('pointerup', () => {
    if (!bpmDrag) return;
    const wasTap = !bpmDrag.moved;
    bpmDrag = null;
    if (wasTap) {
      if (bpmEl.dataset.directEntry === 'true') bpmEl.dispatchEvent?.(new Event('note-edit-tempo'));
      else host.click.tapTempo();
    }
    host.save();
  });
  bpmEl.addEventListener('pointercancel', () => { bpmDrag = null; host.save(); });
  $('metro-toggle').addEventListener('click', () => { host.click.tap(); });

  // ===== Render.
  function render(): void {
    const settings = host.settings();
    renderLevel();
    for (const r of ranges) {
      const v = settings[r.key] as number;
      r.input.value = String(v); r.val.textContent = r.fmt(v);
    }
    // The built-ins, then the library's own instruments (a new column of their own, field-ui.css). One that cannot
    // play yet says why in its title (loading, not playing) and is not offered.
    // With the stock suite in (desktop), it takes the built-ins' place; the player's own follow in their column.
    const all = host.library?.list() || [], library = host.library, suite = all.filter(r => r.bundled), own = all.filter(r => !r.bundled);
    const first: readonly {id: string; name: string}[] = suite.length ? suite : host.instruments.list;
    $('instrument-buttons').classList.toggle('is-suite', suite.length > 0);
    // One of the player's own named like a stock instrument reads as a copy, so the
    // two rows never look the same.
    const stockNames = new Set(first.map(ins => ins.name));
    const ownLabel = (name: string) => stockNames.has(name) ? name + ' (your copy)' : name;
    const choices: ChoiceOption<string>[] = [...first.map(ins => ({value: ins.id, label: ins.name})), ...own.map(ins => ({value: ins.id, label: ownLabel(ins.name), group: 'library' as const, origin: ins.origin,
      disabled: !!library && !library.playable(ins.id) && ins.id !== settings.instrument, note: (library?.note ? library.note(ins.id) : library?.word(ins.id)) || undefined,
      title: library?.word(ins.id) && library.problem?.(ins.id) ? library.word(ins.id) + ': ' + library.problem(ins.id) : undefined}))];
    segmented($('instrument-buttons'), choices, settings.instrument,
      v => { window.dispatchEvent(new Event('note-manual-instrument')); host.selectInstrument(v); }, (b, label) => {
        nameWord(b, label);
        const id = b.dataset.value!;
        if (!library || !own.some(r => r.id === id)) return;
        b.classList.add('is-library');
        b.disabled = !library.playable(id) && id !== settings.instrument;
        // A refused edit names its problem (the last good version plays on).
        const word = library.word(id), problem = library.problem?.(id) || ''; if (word) b.setAttribute('title', word + (problem ? ': ' + problem : ''));
      });
    // A library instrument speaks for itself; its sound keeps Release, Tone and Reverb like a built-in's.
    const ownVoice = all.find(r => r.id === settings.instrument);
    const voice: Pick<Instrument, 'name' | 'description' | 'controls'> = ownVoice ? {name: ownVoice.name, description: ownVoice.description, controls: ['release']} : host.instruments.resolve(settings.instrument);
    // The chosen instrument's own pad and knobs replace the generic Release, Tone and Reverb and the square.
    const played = renderPad();
    const shows = (control: string): boolean => !played && voice.controls.indexOf(control) !== -1;
    $('instrument-description').textContent = voice.description;
    $('set-attack').closest('.panel-row')!.hidden = !shows('attack');
    $('set-release').closest('.panel-row')!.hidden = !shows('release');
    $('set-brightness').closest('.panel-row')!.hidden = !!played;
    { const row = $('set-reverb').closest('.panel-row')!, ownRoom = !!squareEl && !!square?.ownRoom(); row.hidden = ownRoom || !!played; row.dataset.ownRoom = String(ownRoom); }
    $('rotary-row').hidden = !shows('rotary');
    $('organ-registration-row').hidden = !shows('registration');
    $('organ-chorus-row').hidden = !shows('chorus');
    segmented($('organ-registration-buttons'), [{value: 'original', label: 'Original'}, {value: 'jazz', label: 'Jazz'}, {value: 'gospel', label: 'Gospel'}, {value: 'mellow', label: 'Mellow'}],
      settings.organRegistration, v => { host.settings().organRegistration = v; host.save(); host.refresh(); });
    segmented($('organ-chorus-buttons'), [{value: 'off', label: 'Off'}, {value: 'warm', label: 'Warm'}, {value: 'wide', label: 'Wide'}],
      settings.organChorus, v => { host.settings().organChorus = v; host.engine.setOrganChorus(v); host.save(); host.refresh(); });
    segmented($('rotary-buttons'), [{value: 'still', label: 'Still'}, {value: 'slow', label: 'Slow'}, {value: 'fast', label: 'Fast'}],
      settings.rotary, v => { host.settings().rotary = v; host.engine.setRotary(v); host.save(); host.refresh(); });
    segmented($('mute-buttons'), [{value: false, label: 'Sound on'}, {value: true, label: 'Muted'}], host.muted(), v => { host.setMuted(v); });
    segmented($('scale-buttons'), host.scales.map(k => ({value: k, label: host.scaleLabels[k]})), settings.scale, v => { host.setScale(v); });
    segmented($('scalemode-buttons'), [{value: 'chromatic', label: 'Free'}, {value: 'scale', label: 'In key'}], settings.scaleMode, v => { host.setScaleMode(v); });
    // The root note: a word per note (as a segmented row: .active and aria-pressed, data-value its index).
    segmented($('root-grid'), host.rootNames.map((name, i) => ({value: i, label: name})), settings.root || 0, i => { host.setRoot(i); });
    // The key line, and Scale off while the keys play free.
    const free = settings.scaleMode !== 'scale', root = settings.root || 0;
    $('key-help').textContent = host.rootNames[root] + (root ? ' · +' + root + ' semitones. ' : ' · No transpose. ') + (free ? 'Free plays all 12 notes.' : 'In key snaps notes to the selected scale.');
    for (const b of Array.from($('scale-buttons').children)) b.disabled = free;
    // The character's heading names the instrument; the knobs share the row by their count.
    const heading = $('instrument-description').closest('.instrument-editor')?.querySelector('.space-subtitle');
    if (heading) heading.textContent = voice.name || 'Instrument';
    const character = $('set-attack').closest('.menu-character');
    if (character) character.style.setProperty('--knob-count', String(['set-attack', 'set-release', 'set-brightness', 'set-reverb'].filter(id => !$(id).closest('.panel-row')!.hidden).length));
    if (character) character.classList.toggle('is-played', !!played);
    // With its own pad the instrument's name and line step aside (the list names it; the line describes the pad).
    const editor = character?.closest('.instrument-editor');
    if (editor) editor.classList.toggle('is-played', !!played);
    const hint = editor?.querySelector('.field-control-hint');
    if (hint) hint.textContent = played ? 'Drag the pad · turn a knob · double-click the pad to rest' : 'Drag a knob · click a value to type';
    renderSquare();
    for (const fn of after) fn();
  }
  return {render, renderLevel, renderSquare, onRender(fn) { after.push(fn); }};
}
