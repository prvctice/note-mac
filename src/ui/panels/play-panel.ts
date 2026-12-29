/* The Play panel: Key & tempo, one
   page and so no page selector (Chords has a panel of its own: chords-panel.ts), docked in the split
   view (side-panel.ts) on the desktop and the website, and popped out into a window of its own on the desktop. Its
   state is the main window's: in a window the same view is built in that window's page and driven by the same
   controller over the main window's served state (src/ui/panels/controls-bridge.ts).

   The view is built once, as this module is evaluated, which src/app.ts does before ./core/main.js: the instrument's
   own modules find the controls by the ids they have always read and written (sound-controls.ts, connectPlay below,
   release-ui.ts, desktop/click.ts, audio/click.ts, the web's WASM click table in audio/rust-click-controller.ts). It
   waits in a hidden, inert #panel-park; mount() moves it into the panel, unmount() moves it back, so every
   getElementById keeps finding it. The kit controls carry those ids:
     Key & tempo   #bpm-display (the hero window: a spinbutton; its drag, arrows, tap-to-type and note-edit-tempo are
                   sound-controls', release-ui's and connectPlay's), #bpm-num (hidden: the figures the painters
                   write, which the window prints in dots), #tap-tempo, #metro-toggle (the Click latch; the engine's
                   painters set its aria-pressed), #scalemode-buttons, #root-grid, #scale-buttons (containers whose
                   kitChoice draws sound-controls' choices as a selector, the octave with the scale lit on it, and a
                   picker), #key-help (the key line, kept as text for assistive tech; the display reads the key out).
                   Laid out as two zones: Tempo (the window, the beat lamps, Tap, Click) | Key (mode, octave, scale).
   The display reads out the tempo, the time signature, the key and the mode (tempo and key in the tempo ink); each control names
   itself to it while touched. */
import {SIGNATURES, clickBeats, songMeter, type Signature} from '../time-signature.js';
import type {SidePanel, PanelContext} from '../side-panel.js';
import {DEFAULT_METRONOME_VOLUME} from '../../audio/click.js';
import {h, knob, key, iconKey, latch, selector, octave, picker, section, figures, reports} from '../kit.js';
import type {Option, DisplayPart} from '../kit.js';
import type {NoteDestination} from '../../core/note-bus.js';
import {desktopCapabilities} from '../../desktop/capabilities.js';
import {chordsModel, onChords, SEVEN_NOTE_SCALES} from '../chords.js';

/** A host without tracks has no tempo or click: Play is its key alone. Their controls stay in the view, hidden, for the
    modules that find them by id. */
const timed = desktopCapabilities.tracks;
/** Chords (src/ui/chords.ts): Key mode's third choice. */
const chorded = desktopCapabilities.chords;

declare module '../side-panel.js' {
  interface SidePanelIds { play: true }
}

type Pick = (value: unknown) => void;
/** A container sound-controls' segmented() hands its choice to (sound-controls.ts Node$.kitChoice). */
interface ChoiceHost extends HTMLElement { kitChoice?(options: {value: unknown; label: string}[], current: unknown, pick: Pick): void }
interface Choice { readonly el: ChoiceHost; current: unknown; labels: {value: unknown; label: string; forms?: readonly string[]}[]; label(): string; sync(): void }

// The scales as the panel names them (the engine's short words are the Display's): its order and its words.
const SCALE_ORDER = ['chromatic', 'major', 'naturalMinor', 'majorPentatonic', 'minorPentatonic'];
const SCALE_NAMES: Record<string, string> = {chromatic: 'Chromatic', major: 'Major', naturalMinor: 'Minor', majorPentatonic: 'Major pentatonic', minorPentatonic: 'Minor pentatonic'};
// Their shorter forms, longest first (the kit's selector takes the longest that fit every key: Scale at the 960 window).
const SCALE_FORMS: Record<string, readonly string[]> = {chromatic: ['Chrom.', 'Chr'], major: ['Major', 'Maj'], naturalMinor: ['Minor', 'Min'],
  majorPentatonic: ['Major pent.', 'Maj pent'], minorPentatonic: ['Minor pent.', 'Min pent']};
const scaleNames = (options: {value: unknown; label: string}[]) => [...options]
  .sort((a, b) => (SCALE_ORDER.indexOf(String(a.value)) + 1 || 99) - (SCALE_ORDER.indexOf(String(b.value)) + 1 || 99))
  .map(o => ({value: o.value, label: SCALE_NAMES[String(o.value)] || o.label, forms: SCALE_FORMS[String(o.value)]}));
// The steps of each scale from its root (the engine's scales, as the octave lights them).
const SCALE_STEPS: Record<string, number[]> = {major: [0, 2, 4, 5, 7, 9, 11], naturalMinor: [0, 2, 3, 5, 7, 8, 10],
  majorPentatonic: [0, 2, 4, 7, 9], minorPentatonic: [0, 3, 5, 7, 10]};

/** What the page shows live (connectPlay fills it from the instrument): the sounding pitches (the note bus's lights, lit on
    the octave), the click's beat (null while it is silent) and the beats in a bar (the beat lamps). */
const live = {sounding: new Set<number>(), beat: (): number | null => null, marks: (_pcs: Set<number>) => {}};
let syncSignature = () => {};

interface ClickLevel {
  metronomeVolume: number;
  onMetronomeVolume(fn: () => void): () => void;
}

export interface PlayView {
  readonly el: HTMLElement;
  connectLevel(level: ClickLevel): void;
  /** The rest readout of a page. */
  rest(page: string): DisplayPart[];
  /** The hint of a page (its status line). */
  hint(page: string): string;
  /** Something the display reads changed. */
  onChange(fn: () => void): () => void;
  /** Lay out for the room there is. */
  fit(): void;
  /** The bar's beat now (-1: none) of `meter` beats. */
  beat(beat: number, meter: number): void;
}

/** A choice drawn by a kit control: sound-controls' segmented() calls kitChoice on every render. */
function choiceHost(id: string, make: (c: Choice) => {el: HTMLElement; sync(): void; setOptions?(o: Option<unknown>[]): void}, changed: () => void,
  shape: (options: {value: unknown; label: string}[]) => {value: unknown; label: string; forms?: readonly string[]}[] = o => o): Choice {
  const el = h('div', 'play-choice') as ChoiceHost; el.id = id;
  let control: ReturnType<typeof make> | null = null, pick: Pick = () => {};
  const c: Choice = {el, current: null, labels: [], label: () => c.labels.find(o => o.value === c.current)?.label || '', sync: () => { control?.sync(); }};
  (c as Choice & {pick: Pick}).pick = v => pick(v);
  el.kitChoice = (given, current, next) => {
    const options = shape(given);
    const same = options.length === c.labels.length && options.every((o, i) => o.value === c.labels[i].value && o.label === c.labels[i].label);
    c.labels = options; c.current = current; pick = next;
    if (!control) { control = make(c); el.replaceChildren(control.el); }
    else if (!same) control.setOptions?.(options.map(o => ({value: o.value, label: o.label, forms: o.forms})));
    control.sync(); changed();
  };
  return c;
}
const choose = (c: Choice) => (v: unknown) => (c as Choice & {pick: Pick}).pick(v);

/** Build the view (once, before the instrument starts; src/app.ts imports this ahead of ./core/main.js). */
export function buildPlayView(doc: Document): PlayView {
  const listeners = new Set<() => void>(), changed = () => { for (const fn of [...listeners]) fn(); };
  const hidden = <K extends keyof HTMLElementTagNameMap>(tag: K, id: string, text = ''): HTMLElementTagNameMap[K] => { const e = h(tag, 'kit-sr'); e.id = id; e.textContent = text; return e; };

  // ===== Key & tempo: Tempo (the hero window, Tap, Click), then Mode, Root (the octave) and Scale, a row each.
  const bpmNum = h('span', 'kit-sr'); bpmNum.id = 'bpm-num'; bpmNum.setAttribute('aria-hidden', 'true'); bpmNum.textContent = '100';
  const bpm = h('div', 'kit-win hero settable play-tempo'); bpm.id = 'bpm-display';
  Object.entries({role: 'spinbutton', tabindex: '0', 'aria-label': 'Tempo in beats per minute', 'aria-valuemin': '40', 'aria-valuemax': '220',
    'data-direct-entry': 'true', title: 'Drag to adjust tempo · click to enter a value'}).forEach(([k, v]) => bpm.setAttribute(k, v));
  let typing: HTMLInputElement | null = null;
  // The figures: the tempo ink at rest, the on ink while a value is typed (connectPlay's field over the window).
  // Two prints of them: the hero's (tall), and the key-high window's (a short panel: kit.css .kit-shell.short); CSS shows one.
  const dots = figures({hero: true, reserve: '000', ink: () => typing ? 'on' : 'tempo'}), small = figures({big: true, reserve: '000', ink: () => typing ? 'on' : 'tempo'});
  dots.el.classList.add('tall-figures'); small.el.classList.add('short-figures');
  bpm.append(dots.el, small.el, bpmNum, h('span', 'unit', 'bpm'));
  const paint = () => { const t = typing ? typing.value : bpmNum.textContent || ''; dots.set(t); small.set(t); bpm.classList.toggle('editing', !!typing); };
  paint();
  const tempoTouch = reports(bpm, () => ({label: 'Tempo', value: bpmNum.textContent || '', unit: 'bpm', ink: 'tempo', hint: ['drag, or press return to type', 'drag, or type']}));
  new MutationObserver(() => { paint(); tempoTouch.changed(); changed(); }).observe(bpmNum, {childList: true, characterData: true, subtree: true});
  new MutationObserver(() => {
    const field = bpm.querySelector<HTMLInputElement>('input');
    if (field !== typing) { typing = field; typing?.addEventListener('input', paint); paint(); }
  }).observe(bpm, {childList: true});
  // The window's minus and plus: its own arrow keys (release-ui.ts), one step each.
  const step = (k: 'ArrowUp' | 'ArrowDown') => () => { bpm.dispatchEvent(new KeyboardEvent('keydown', {key: k, bubbles: true})); };
  const plus = iconKey('plus', 'Raise tempo', {run: step('ArrowUp')}), minus = iconKey('minus', 'Lower tempo', {run: step('ArrowDown')});
  for (const b of [plus, minus]) { b.tabIndex = -1; b.dataset.kit = 'step'; }
  const tempoGroup = h('div', 'kit-win-group hero', bpm, h('div', 'steps', plus, minus));
  const tap = key('Tap', {hint: ['tap a few times in time', 'tap in time']}); tap.id = 'tap-tempo'; tap.classList.add('play-tap');
  // The Click latch: the engine's painters set its aria-pressed (desktop/click.ts, audio/click.ts); a press asks for it
  // (sound-controls.ts), so the latch only shows what they say.
  let clickEl: HTMLButtonElement | null = null;
  const click = latch('Click', {on: () => clickEl?.getAttribute('aria-pressed') === 'true', set() {}, ink: 'metronome'});
  clickEl = click.el; clickEl.id = 'metro-toggle'; clickEl.classList.add('play-click'); click.sync();
  new MutationObserver(() => { if (clickEl!.classList.contains('lit') !== (clickEl!.getAttribute('aria-pressed') === 'true')) click.sync(); }).observe(clickEl, {attributes: true, attributeFilter: ['aria-pressed']});
  // The bar's beats: a lamp each, the beat now lit in the metronome's ink (set by the panel's tick).
  const beats = h('div', 'play-beats'); beats.setAttribute('aria-hidden', 'true');
  let beatsShown = '';
  const showBeat = (beat: number, m: number) => {
    const now = beat + '/' + m; if (now === beatsShown) return; beatsShown = now;
    while (beats.childElementCount < m) beats.append(h('i', 'lamp'));
    while (beats.childElementCount > m) beats.lastElementChild!.remove();
    [...beats.children].forEach((l, i) => l.classList.toggle('on', i === beat));
  };
  showBeat(-1, 4);
  tap.addEventListener('click', () => { tap.classList.remove('pulse'); void tap.offsetWidth; tap.classList.add('pulse'); });

  // Mode: Free | In key, and Chords (In key, every key playing its chord in the key: a seven-note scale, so Chords with
  // Chromatic or a pentatonic chooses Major).
  const chordMode = () => chorded && mode.current === 'scale' && chordsModel().state().settings.keyMode;
  const chooseMode = (c: Choice) => (v: unknown) => {
    if (v !== 'chords') { if (chordsModel().state().settings.keyMode) chordsModel().set({keyMode: false}); choose(c)(v); return; }
    chordsModel().set({keyMode: true});
    if (!SEVEN_NOTE_SCALES.includes(String(scale.current))) choose(scale)('major');
    choose(c)('scale');
  };
  const mode = choiceHost('scalemode-buttons', c => selector({label: 'Mode', options: [...c.labels.map(o => ({value: o.value, label: o.label})), ...chorded ? [{value: 'chords' as unknown, label: 'Chords'}] : []],
    value: () => chordMode() ? 'chords' : c.current, choose: chooseMode(c), even: true, fill: true,
    hint: chorded ? ['free plays every note; in key bends them into the scale; chords plays each key’s chord in the key', 'in key bends notes into the scale; chords plays the key’s chords', 'in key, or the key’s chords']
      : ['free plays every note; in key bends them into the scale', 'in key bends notes into the scale', 'in key keeps to the scale']}), () => { scale.el.kitChoice && scaleSync(); marks(); changed(); });
  const root = choiceHost('root-grid', c => octave({value: () => Number(c.current) || 0, choose: choose(c), size: 'large', label: 'Root note',
    hint: () => free() ? ['the keys play from this note', 'the keys start here'] : ['the key’s first note', 'the key’s root']}), () => { marks(); changed(); });
  root.el.classList.add('play-root');
  let scaleControl: {sync(): void; el: HTMLElement} | null = null;
  const free = () => mode.current !== 'scale';
  // A scale chosen while the keys play free turns In key on: a scale is only ever chosen to be played in.
  // Chords mode keeps to seven-note scales: another scale leaves it for In key.
  const chooseScale = (c: Choice) => (v: unknown) => {
    if (chordMode() && !SEVEN_NOTE_SCALES.includes(String(v))) chordsModel().set({keyMode: false});
    choose(c)(v); if (free()) choose(mode)('scale');
  };
  // The picker sits in a box of its own: sound-controls disables #scale-buttons' children while the keys play free, and
  // here a scale is always offered (choosing one turns In key on).
  const scale = choiceHost('scale-buttons', c => {
    // Its window prints the short form ("Major pent.", so it fits a narrow zone); its Menu says each scale in full.
    const p = picker({label: 'Scale', options: c.labels.map(o => ({value: o.value, label: o.forms && o.label.length > 12 ? o.forms[0] : o.label, name: o.label})), value: () => c.current,
      choose: chooseScale(c), items: () => c.labels.map(o => ({label: o.label, checked: o.value === c.current, run: () => { chooseScale(c)(o.value); p.sync(); }})),
      hint: () => free() ? ['choosing a scale plays in key', 'a scale plays in key'] : ['in key bends notes into it', 'notes bend into it']});
    const box = h('div', 'scale-box', p.el);
    scaleControl = {el: box, sync: p.sync};
    return {el: box, sync: p.sync, setOptions: p.setOptions};
  }, () => { marks(); changed(); }, scaleNames);
  const scaleSync = () => { scaleControl?.sync(); scaleControl?.el.classList.toggle('parked', free()); };
  const keyHelp = hidden('small', 'key-help');
  new MutationObserver(changed).observe(keyHelp, {childList: true, characterData: true, subtree: true});
  // The scale on the octave: its notes lit (a lamp in the on ink), the rest dimmed; free, every note plays and none is marked.
  const sounding = new Set<number>();
  function marks() {
    const oct = root.el.querySelector('.kit-oct'); if (!oct) return;
    const steps = SCALE_STEPS[String(scale.current || 'chromatic')], rootPc = Number(root.current) || 0, all = free() || !steps;
    oct.classList.toggle('free', all);
    [...oct.querySelectorAll<HTMLElement>(':scope > .kit-key')].forEach((b, pc) => {
      const inKey = !all && steps.includes((pc - rootPc + 12) % 12);
      b.classList.toggle('in-key', inKey); b.classList.toggle('out-key', !all && !inKey); b.classList.toggle('sounding', sounding.has(pc));
    });
  }
  live.marks = (pcs: Set<number>) => { sounding.clear(); for (const p of pcs) sounding.add(p); marks(); };
  // Two zones, side by side past a hairline (stacked in a narrow panel): Tempo (the window the hero, the bar's beats,
  // Tap and Click) and Key (Free | In key, the octave with the scale lit on it, the scale).
  // The monitor and count-in share a level. Leave it adjustable before the first click.
  let level: ClickLevel | undefined;
  const setLevel = (percent: number) => { if (level) level.metronomeVolume = percent; };
  const volume = knob({label: 'Click volume', setting: 'compact', ink: 'metronome', min: 0, max: 100, step: 1,
    read() { const value = level?.metronomeVolume ?? DEFAULT_METRONOME_VOLUME; return {value, text: value + '%'}; },
    input: setLevel, reset: () => setLevel(DEFAULT_METRONOME_VOLUME),
    parse: text => /^\d{1,3}\s*%?$/.test(text.trim()) ? parseInt(text, 10) : NaN,
    hint: ['metronome and count-in volume', 'click and count-in']});
  volume.el.id = 'metronome-volume';
  // The time signature, beside the tempo: its menu on the key.
  const signature = picker<Signature>({label: 'Time signature', screen: false, options: SIGNATURES.map(value => ({value, label: value})), value: songMeter.value,
    choose: songMeter.set, hint: ['the beats in a bar; notes stay where they are', 'the beats in a bar']});
  signature.el.classList.add('play-signature'); syncSignature = () => { signature.el.hidden = !songMeter.settable(); signature.sync(); };
  syncSignature();
  const time = section('Tempo', tempoGroup, beats, h('div', 'time-keys', tap, clickEl, signature.el), volume.el); time.classList.add('play-time');
  const keyZone = section('Key', mode.el, root.el, h('div', 'scale-line', scale.el), keyHelp); keyZone.classList.add('play-key');
  const rule = h('i', 'col-rule');
  const keyPage = h('div', 'pg play-page', h('div', 'play-zones', time, rule, keyZone));
  keyPage.dataset.page = 'key-tempo';
  if (!timed) { time.hidden = true; rule.hidden = true; keyPage.classList.add('key-only'); }

  // Chords mode follows the chords' model (src/ui/chords.ts).
  if (chorded) onChords(() => { mode.sync(); changed(); });
  const el = h('div', 'play-view', keyPage);
  // Narrow (a panel under about 490 wide): the two zones stack, Tempo over Key.
  const fit = () => {
    if (!keyPage.isConnected || !keyPage.clientWidth) return;
    keyPage.classList.toggle('narrow', keyPage.clientWidth - 48 < 440);
  };
  new ResizeObserver(fit).observe(keyPage);
  const lower = (t: string) => t.toLowerCase();
  return {el, fit, beat: showBeat,
    connectLevel(control) { level = control; volume.sync(); control.onMetronomeVolume(volume.sync); },
    onChange(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    rest: () => [...timed ? [{label: 'tempo', value: (bpmNum.textContent || '') + ' bpm', ink: 'tempo'} as DisplayPart, {label: 'time signature', value: songMeter.value()} as DisplayPart] : [],
        {label: 'key', value: (root.label() || 'C') + (free() || String(scale.current || 'chromatic') === 'chromatic' ? '' : ' ' + lower(SCALE_NAMES[String(scale.current)] || scale.label())), ink: 'tempo'},
        {label: 'mode', value: chordMode() ? 'chords' : lower(mode.label() || 'free'), ink: free() ? undefined : 'on'}],
    hint: () => ''};   // Key & tempo reads out its parts alone; the key line stays as text (#key-help)
}

/** The view, built as this module is evaluated (before ./core/main.js), parked until Play mounts. */
const park = typeof document !== 'undefined' ? (() => {
  const p = document.createElement('div'); p.id = 'panel-park'; p.hidden = true; p.inert = true; p.className = 'kit';
  document.body.append(p);
  return p;
})() : null;
export const playView: PlayView | null = park ? buildPlayView(document) : null;
if (park && playView) park.append(playView.el);

const pitchClasses = () => new Set([...live.sounding].map(m => ((m % 12) + 12) % 12));

/** The instrument's half of the view, once main.ts has made it (src/app.ts): Tap taps the tempo, and the tempo window's
    direct entry (sound-controls.ts dispatches note-edit-tempo on a tap or a click; Return or Space on the window): a
    number field over the window (Return sets it, Esc puts it back, leaving it sets it). */
export function connectPlay(app: ClickLevel & {tapTempo(): void; readonly tempo: number; setTempo(bpm: number): void; readonly clickBeat?: number | null},
  TEMPO: {min: number; max: number}, doc: Document = document, bus?: {subscribe(d: NoteDestination): () => void}): void {
  // The live half: the click's beat and the bar's length (as the rail's metronome reads them), and the sounding pitches
  // (the note bus's lights, as the on-screen keys learn of them).
  playView?.connectLevel(app);
  live.beat = () => app.clickBeat ?? null;
  bus?.subscribe({name: 'play-octave',
    lightOn(_note, event) { live.sounding.add(event.midi); live.marks(pitchClasses()); },
    lightOff(_note, midi) { if (live.sounding.delete(midi)) live.marks(pitchClasses()); }});
  const tap = doc.getElementById('tap-tempo'), win = doc.getElementById('bpm-display');
  if (tap) tap.onclick = () => app.tapTempo();
  if (!win) return;
  let field: HTMLInputElement | null = null;
  function edit() {
    if (field) return;
    const input = field = doc.createElement('input'); input.className = 'field-tempo-input'; input.type = 'number';
    input.min = String(TEMPO.min); input.max = String(TEMPO.max); input.step = '1'; input.value = String(app.tempo); input.setAttribute('aria-label', 'Enter tempo');
    win!.setAttribute('role', 'group'); win!.tabIndex = -1;
    win!.append(input); input.focus(); input.select();
    const close = (commit: boolean, focus: boolean) => {
      if (field !== input) return true;
      if (commit) {
        // A number out of the range takes the nearest limit (as every value entry does: note-knob.ts); only what is not
        // a number is refused. The range is read now, not when Play was connected.
        const bpm = input.value.trim() === '' || input.validity.badInput ? NaN : Number(input.value);
        if (!Number.isFinite(bpm)) { input.setCustomValidity('Enter a number.'); input.reportValidity(); return false; }
        app.setTempo(Math.max(TEMPO.min, Math.min(TEMPO.max, Math.round(bpm))));
      }
      field = null; input.remove(); win!.setAttribute('role', 'spinbutton'); win!.tabIndex = 0; if (focus) win!.focus(); return true;
    };
    input.addEventListener('input', () => input.setCustomValidity(''));
    input.addEventListener('pointerdown', event => event.stopPropagation());
    input.addEventListener('keydown', event => { event.stopPropagation(); if (event.key === 'Enter') { event.preventDefault(); close(true, true); } if (event.key === 'Escape') { event.preventDefault(); close(false, true); } });
    input.addEventListener('blur', () => { if (field === input && !close(true, false)) close(false, false); });
  }
  win.addEventListener('note-edit-tempo', edit);
  win.addEventListener('keydown', event => { if (event.target === win && ['Enter', ' '].includes(event.key)) { event.preventDefault(); event.stopPropagation(); edit(); } });
}

/** The Play panel: Key & tempo, the parked view moved in on mount and back on unmount. */
export function playPanel(_doc: Document): SidePanel {
  let ctx: PanelContext | null = null, offChange: (() => void) | null = null, raf = 0, beatWas = '';
  const show = (): void => {
    if (!ctx || !playView) return;
    const page = 'key-tempo';
    ctx.display?.rest(playView.rest(page)); ctx.status(playView.hint(page));
    requestAnimationFrame(() => playView.fit());
  };
  // The beat lamps step with the click's beat: read each frame, set when the beat moves.
  // A lamp per click of the bar (7/8: seven).
  let signatureWas = '';
  const tick = () => {
    raf = requestAnimationFrame(tick);
    const signature = songMeter.value() + (songMeter.settable() ? '' : ' fixed');
    if (signature !== signatureWas) { signatureWas = signature; syncSignature(); show(); }
    const unit = clickBeats(songMeter.value()), m = Math.round(songMeter.beats() / unit);
    const b = live.beat(), at = b == null || b < 0 ? -1 : Math.floor((((b % songMeter.beats()) + songMeter.beats()) % songMeter.beats()) / unit + 1e-6);
    const now = at + '/' + m;
    if (now !== beatWas) { beatWas = now; playView?.beat(at, m); }
  };
  return {
    id: 'play', title: 'Play',
    mount(root, context) {
      if (!playView) return;
      ctx = context || null;
      root.append(playView.el);
      offChange = playView.onChange(show);
      show(); beatWas = ''; raf = requestAnimationFrame(tick);
    },
    unmount() {
      cancelAnimationFrame(raf);
      offChange?.(); offChange = null; ctx = null;
      if (playView && park) park.append(playView.el);
    },
  };
}
