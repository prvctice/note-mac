/* The sound page: a track's sound in the Tracks band, in place of the lanes. Hidden: attitudes and environments are how
   instruments are authored (by hand, by Claude through note-mcp, or by a script), not player controls. Only the desktop
   app launched with the hidden pro flag builds it (NOTE_PRO=1: src/platform/index.ts then hands transport-ui a
   SoundFields); a normal launch and the website hand it none, so none of this exists there and the instrument word
   opens its menu. The engine keeps the fields either way. Styles: sound-fields.css.

   A track's sound is three fields, the words the player, Claude and the app share:
     Instrument   what it is (the track's instrument, or what an audio track records);
     Attitude     how it is treated (compression, saturation, tape, noise, pump, EQ);
     Environment  where it lives (room, plate, hall, distance). The song shares one; a track can take its own.
   Under Attitude and Environment:
     - the characters, as words (the chosen one carries the gliding light);
     - the chosen character in its own voice (its description and words);
     - its field: a quiet square plane, the four pole words at its edges, one point of the scene's light to drag. The
       axes move the knobs under them live;
     - every parameter of the chain as a real knob, block by block (its label, its value in its units; double-click,
       or the value typed, to set it; double-click again to give it back). A turned knob leaves its field and says
       so (a point of light by its label and its field's mark on its ring) until it is given back, alone or with
       "Back to the field".
   The engine owns every value: each move is an action (SoundFields.act) whose reply describes the chain; the page
   shows the reply. A drag's moves coalesce in the bridge. The keys stay playable throughout: the page lives in the
   band, the scene above it is never covered. */
import type {SoundAction, SoundDescription, SoundField, SoundParameter, SoundState, SoundCharacter} from '../platform/protocol.generated.js';
import type {NoteUIApi} from './note-ui.js';
import {bindPointDrag} from './sound-pad.js';
import {NoteKnob} from './note-knob.js';
import {dealKit, contextMenu, type MenuItem} from './kit.js';
import {exportCharacter, importCharacter, libraryFilesHere} from '../desktop/library-files.js';

/** The host's sound fields: the published state, and actions answered with the addressed chain. */
export interface SoundFields {
  state(): SoundState | null;
  act(action: SoundAction): Promise<SoundDescription>;
  subscribe(fn: () => void): () => void;
}
export type PageField = 'instrument' | SoundField;
/** An instrument as the Instrument field offers it. A library instrument that cannot play yet is offered disabled,
    with its word (loading, not playing). */
export interface InstrumentChoice { id: string; name: string; description: string; library?: boolean; disabled?: boolean; hint?: string }
export interface SoundPageOptions {
  fields: SoundFields;
  ui: NoteUIApi;
  /** The track's instrument: its id, the choices (built-ins, then library instruments) and choosing one. */
  instruments: {
    list(): readonly InstrumentChoice[];
    of(track: number): string;
    set(track: number, id: string): void;
  };
  /** Whether a track records audio (its instrument is its input). */
  isAudio(track: number): boolean;
  /** Audio tracks (a host that has them, audio-track-ui.ts): the Instrument field offers MIDI · Audio, and an audio
      track's input (device, channels, monitor, latency) in place of the instruments. The website has none. */
  audio?: {available(): boolean; kind(track: number): HTMLElement; panel(track: number): HTMLElement} | null;
  /** What opens the page for a track (its instrument word): focus returns there when the page closes. */
  opener?(track: number): HTMLElement | null;
  /** The band's status line. */
  say(text: string): void;
  /** The page opened, closed or changed track (the band follows: its headers, its height). */
  changed(): void;
  /** A track's name as the band says it (its own, else "Track N"). */
  trackName?(track: number): string;
}
export interface SoundPage {
  element: HTMLElement;
  open(track: number, field?: PageField): void;
  close(): void;
  isOpen(): boolean;
  /** The track the page shows (null while closed). */
  track(): number | null;
  /** Show the field's values live (tests and the dev page). */
  view(): SoundDescription | null;
  /** Something the page shows changed outside it (the instruments, a name). */
  refresh(): void;
}

const MINUS = '−';
const FIELD_WORDS: [PageField, string][] = [['instrument', 'Instrument'], ['attitude', 'Attitude'], ['environment', 'Environment']];
// Knob labels: the engine's parameter names in the house's sentence case.
const LABELS: Record<string, string> = {
  drive_db: 'Drive', output_db: 'Output', gain_db: 'Gain', makeup_db: 'Makeup', threshold_db: 'Threshold', knee_db: 'Knee',
  range_db: 'Range', hiss_db: 'Hiss', hum_db: 'Hum', rumble_db: 'Rumble', bump_db: 'Bump',
  bump_hz: 'Bump at', hf_loss: 'Top end', key_highpass: 'Key HPF', key_lowpass: 'Key LPF', key_decay: 'Key decay',
  key_gain_db: 'Key gain', hum_hz: 'Hum at',
  hiss_tone: 'Hiss tone', bass_mono: 'Bass mono', damping_hz: 'Damp freq', low_cut: 'Low cut', high_cut: 'High cut',
  q: 'Q', frequency: 'Freq', predelay: 'Predelay', mix: 'Mix', modulation: 'Motion', flutter_rate: 'Flutter Hz', wow_rate: 'Wow Hz',
  hum_harmonics: 'Hum tone', crackle_db: 'Crackle dB',
};
// A band's parameters carry its number when its block has more than one ("Freq 2").
const label = (p: SoundParameter, bands = 1) => {
  const base = LABELS[p.name] || (p.name.charAt(0).toUpperCase() + p.name.slice(1)).replace(/_/g, ' ');
  return p.band != null && bands > 1 ? base + ' ' + (p.band + 1) : base;
};
const sentence = (id: string) => (id.charAt(0).toUpperCase() + id.slice(1)).replace(/_(\d+)$/, ' $1').replace(/_/g, ' ');
// A block's type as a word: sentence case, its acronyms in capitals ("EQ").
const ACRONYMS: Record<string, string> = {eq: 'EQ', lfo: 'LFO', hpf: 'HPF', lpf: 'LPF'};
const typeWord = (type: string) => sentence(type.split('_').map(w => ACRONYMS[w] || w).join('_'));
const signed = (v: number, digits: number) => (v < 0 ? MINUS : '') + Math.abs(v).toFixed(digits);
/** A value in its units, as an engineer reads it. */
export function formatValue(p: Pick<SoundParameter, 'unit' | 'min' | 'max'>, v: number): string {
  switch (p.unit) {
    case 'Hz': return v >= 1000 ? (v / 1000).toFixed(v >= 10000 ? 1 : 2).replace(/\.?0+$/, '') + ' kHz' : v.toFixed(v < 100 ? 1 : 0).replace(/\.0$/, '') + ' Hz';
    case 'dB': return signed(v, 1) + ' dB';
    case 'dBFS': return signed(v, 0) + ' dBFS';
    case 's': return v < 1 ? (v * 1000).toFixed(v < 0.01 ? 1 : 0) + ' ms' : v.toFixed(2).replace(/0$/, '') + ' s';
    case 'ms': return v.toFixed(1) + ' ms';
    case '%': return v.toFixed(2) + '%';
    case ':1': return v.toFixed(1) + ':1';
    case '/s': return v.toFixed(v < 10 ? 1 : 0) + '/s';
    default: return p.min === 0 && p.max === 1 ? Math.round(v * 100) + '%' : signed(v, 2);
  }
}
/** Typed text to a value in the parameter's units (NaN when it is not one): "4.5 kHz", "15 ms", "85%", "−3". */
export function parseValue(p: Pick<SoundParameter, 'unit' | 'min' | 'max'>, text: string): number {
  const m = /^\s*([-−+]?\d*\.?\d+)\s*([a-z%:/]*)/i.exec(text.replace(MINUS, '-'));
  if (!m) return NaN;
  let n = Number(m[1]); const unit = m[2].toLowerCase();
  if (p.unit === 'Hz' && unit.startsWith('k')) n *= 1000;
  if (p.unit === 's' && unit === 'ms') n /= 1000;
  if (p.unit === '' && p.min === 0 && p.max === 1 && (unit === '%' || n > 1)) n /= 100;
  return n;
}
// A knob's travel: logarithmic for frequencies and wide time ranges, linear otherwise (0..1000 on the input).
const STEPS = 1000;
const logTaper = (p: SoundParameter) => p.min > 0 && (p.unit === 'Hz' || (p.unit === 's' && p.max / p.min >= 100));
function toTravel(p: SoundParameter, v: number): number {
  const r = logTaper(p) ? Math.log(v / p.min) / Math.log(p.max / p.min) : (v - p.min) / (p.max - p.min);
  return Math.round(Math.max(0, Math.min(1, r)) * STEPS);
}
function fromTravel(p: SoundParameter, travel: number): number {
  const r = travel / STEPS;
  return logTaper(p) ? p.min * Math.pow(p.max / p.min, r) : p.min + r * (p.max - p.min);
}

/** pending: this knob's own sets not yet answered. Their replies may be older than what the knob shows (a key held
    down repeats faster than the round trip), so the knob takes a reply's value only once none of its own is waiting. */
interface KnobCell { root: HTMLElement; input: HTMLInputElement; readout: HTMLElement; knob: {sync(): void}; entry: {sync(): void}; param: SoundParameter; pending: number }

export function createSoundPage(o: SoundPageOptions): SoundPage {
  const {fields, ui, instruments, isAudio, audio = null, opener, say, changed} = o;
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string | null, text?: string | null): HTMLElementTagNameMap[K] => {
    const node = document.createElement(tag); if (cls) node.className = cls; if (text != null) node.textContent = text; return node;
  };
  const word = (cls: string, text: string, onClick: () => void) => { const b = el('button', cls, text); b.type = 'button'; b.onclick = onClick; return b; };

  const page = el('section', 'sound-page'); page.hidden = true;
  // The top line: the three fields, then (Environment) Song · This track, then the way back to the lanes.
  const top = el('div', 'sound-top');
  const fieldWords = el('div', 'sound-fields'); fieldWords.setAttribute('role', 'group'); fieldWords.setAttribute('aria-label', 'Sound field');
  const fieldButtons = new Map(FIELD_WORDS.map(([f, text]) => {
    const b = word('sound-field-word', text, () => choose(f)); b.setAttribute('aria-pressed', 'false'); fieldWords.append(b); return [f, b];
  }));
  const scope = el('div', 'sound-scope'); scope.setAttribute('role', 'group'); scope.setAttribute('aria-label', 'Whose environment');
  const songWord = word('sound-scope-word', 'Song', () => setScope('song')), trackWord = word('sound-scope-word', 'This track', () => setScope('track'));
  scope.append(songWord, trackWord);
  const close = word('sound-close', '×', () => api.close()); close.setAttribute('aria-label', 'Back to the lanes'); close.title = 'Back to the lanes';
  // Instrument, with audio tracks: MIDI · Audio (audio-track-ui.ts's own choice, kept so its light glides).
  // The kit's controls (audio-track-ui.ts) under a kit root that wears the page's deal.
  const kindSlot = dealKit(el('div', 'sound-kind kit'));
  top.append(fieldWords, kindSlot, scope, close);
  // The characters (or instruments), as words.
  const presets = el('div', 'sound-presets'); presets.setAttribute('role', 'group');
  // One line of whole words, a page at a time (as the rack pages blocks): More › and ‹ Back at its right.
  const presetRow = el('div', 'sound-preset-row'), presetPager = el('div', 'sound-preset-pager');
  const presetBack = word('sound-page-word', '‹ Back', () => turnPresets(-1)), presetMore = word('sound-page-word', 'More ›', () => turnPresets(1));
  presetBack.setAttribute('aria-label', 'Show the previous words'); presetMore.setAttribute('aria-label', 'Show more words');
  presetPager.append(presetBack, presetMore); presetRow.append(presets, presetPager);
  // The chosen one in its own voice.
  // The description, then its words on their own quieter line: vocabulary, not links (nothing there is a button).
  const voice = el('div', 'sound-voice'), description = el('p', 'sound-description'), words = el('p', 'sound-words');
  voice.append(description, words);
  // The field and the knobs.
  const body = el('div', 'sound-body');
  const fieldCol = el('div', 'sound-field-col');
  // The field: an open square on the casing, marked only at its corners. Its pole words sit outside its edges, so the
  // point (which travels the whole square) never covers one.
  const field$ = el('div', 'sound-field');
  const plane = el('div', 'sound-plane'); plane.tabIndex = 0; plane.setAttribute('role', 'slider');
  const poles = ['is-left', 'is-right', 'is-bottom', 'is-top'].map(cls => { const s = el('span', 'sound-pole ' + cls); s.setAttribute('aria-hidden', 'true'); return s; });
  const home = el('span', 'sound-home'), dot = el('span', 'sound-dot');
  home.setAttribute('aria-hidden', 'true'); dot.setAttribute('aria-hidden', 'true');
  const corners = ['is-tl', 'is-tr', 'is-bl', 'is-br'].map(cls => { const c = el('span', 'sound-corner ' + cls); c.setAttribute('aria-hidden', 'true'); return c; });
  plane.append(...corners, home, dot);
  field$.append(poles[3], poles[0], plane, poles[1], poles[2]);
  const back = word('sound-back', 'Back to the field', () => { void act({kind: 'reset', track: target(), id: null, field: field as SoundField}).then(r => { if (r) announce('Every knob back to the field'); }); });
  fieldCol.append(field$, back);
  const rack = el('div', 'sound-rack');
  // A chain longer than the band shows a page of whole blocks at a time; these words name the other pages' blocks.
  const pager = el('div', 'sound-pager');
  const prevPage = word('sound-page-word', '', () => turn(-1)), nextPage = word('sound-page-word', '', () => turn(1));
  pager.append(nextPage, prevPage);
  // Instrument: the track's sound as one reading, each line a way into its field.
  const summary = el('div', 'sound-summary');
  // An audio track's input, in the instruments' place.
  const inputSlot = dealKit(el('div', 'sound-input kit'));
  body.append(fieldCol, rack, pager, inputSlot, summary);
  const live = el('div', 'sound-live'); live.setAttribute('aria-live', 'polite'); // what a reply changed, for assistive tech
  page.append(top, presetRow, voice, body, live);
  ui.choice(fieldWords, {stop: true}); ui.choice(scope, {stop: true});
  // Arrows reach every word: moving onto one on another page turns to it.
  ui.choice(presets, {stop: true, move: target => { showPresetOf(target); target.focus(); }});

  let track: number | null = null, field: PageField = 'instrument', current: SoundDescription | null = null, revision = -1;
  let knobs = new Map<string, KnobCell>(), layoutShown = -1, dragging = false, axes: [number, number] = [0.5, 0.5];
  let axesPending = 0; // the field's own moves not yet answered (as a knob's pending)

  const state = () => fields.state();
  const chosenOf = (s: SoundState | null, f: SoundField, songScope: boolean) => {
    if (!s || track == null) return null;
    if (f === 'attitude') return s.tracks[track]?.attitude?.character ?? null;
    return songScope ? s.song?.character ?? null : s.tracks[track]?.environment?.character ?? null;
  };
  const trackHasOwnRoom = () => !!(track != null && state()?.tracks[track]?.environment);
  const songScope = () => field === 'environment' && !trackHasOwnRoom();
  /** The chain the page addresses: the track's, or the song's environment (null). */
  const target = (): number | null => songScope() ? null : track;
  const characters = (f: SoundField): SoundCharacter[] => (state()?.characters || []).filter(c => c.field === f);

  // settled: the caller's own bookkeeping, before the reply is drawn.
  async function act(action: SoundAction, settled?: () => void): Promise<SoundDescription | null> {
    try {
      const reply = await fields.act(action);
      settled?.();
      accept(reply);
      return reply;
    } catch (error) {
      settled?.();
      say(String(error instanceof Error ? error.message : error).replace(/^Error: /, ''));
      return null;
    }
  }
  // A reply describes the chain it addressed; only the newest for what the page shows is drawn.
  function accept(reply: SoundDescription) {
    if (page.hidden || reply.track !== target() || reply.revision < revision) return;
    revision = reply.revision; current = reply;
    if (reply.layout !== layoutShown) renderBody(); else update();
  }
  const describe = () => act({kind: 'describe', track: target()});

  function choose(f: PageField) {
    if (field === f) return;
    field = f; revision = -1; current = null; layoutShown = -1;
    render(); if (f !== 'instrument') void describe();
  }
  function setScope(which: 'song' | 'track') {
    if (track == null || (which === 'track') === trackHasOwnRoom()) return;
    if (which === 'song') { void act({kind: 'choose', track, field: 'environment', character: null}).then(() => { revision = -1; void describe(); }); return; }
    // The track takes its own: the song's place to begin with, else the first.
    const start = state()?.song?.character || characters('environment')[0]?.id || null;
    void act({kind: 'choose', track, field: 'environment', character: start}).then(() => { revision = -1; void describe(); });
  }

  // ===== The whole page for the field (words and voice); the body follows the chain's layout.
  function render() {
    if (track == null) return;
    page.dataset.field = field;
    page.setAttribute('aria-label', 'Sound · ' + (o.trackName?.(track) ?? 'Track ' + (track + 1)));
    for (const [f, b] of fieldButtons) b.setAttribute('aria-pressed', String(f === field));
    scope.hidden = field !== 'environment';
    songWord.setAttribute('aria-pressed', String(!trackHasOwnRoom()));
    trackWord.setAttribute('aria-pressed', String(trackHasOwnRoom()));
    renderKind();
    renderPresets();
    renderVoice();
    renderBody();
  }
  // MIDI · Audio and an audio track's input: the audio tracks' own elements, placed here while Instrument is shown.
  function renderKind() {
    const t = track, on = field === 'instrument' && t != null && !!audio?.available();
    kindSlot.hidden = !on;
    const kind = on ? audio!.kind(t!) : null;
    if (kind && kindSlot.firstElementChild !== kind) kindSlot.replaceChildren(kind);
    if (!on && kindSlot.firstElementChild) kindSlot.replaceChildren();
    const input = on && isAudio(t!) ? audio!.panel(t!) : null;
    page.dataset.audio = String(!!input);
    if (input && inputSlot.firstElementChild !== input) inputSlot.replaceChildren(input);
    if (!input && inputSlot.firstElementChild) inputSlot.replaceChildren();
  }
  // The words are made when the list they show changes (another field, scope, track kind or instrument list) and
  // otherwise only marked, so focus stays and the light glides from one to the next.
  let presetsKey = '';
  function renderPresets() {
    const s = state();
    const mark = (b: HTMLButtonElement, on: boolean) => { const v = String(on); if (b.getAttribute('aria-pressed') !== v) b.setAttribute('aria-pressed', v); };
    if (field === 'instrument') {
      presets.setAttribute('aria-label', 'Instrument');
      const now = instruments.of(track!), audioTrack = isAudio(track!), list = audioTrack ? [] : instruments.list();
      const key = JSON.stringify(['instrument', audioTrack, list.map(r => [r.id, r.name, !!r.library])]);
      if (key !== presetsKey) {
        presetsKey = key;
        rebuild(list.map(r => {
          const b = word('sound-preset' + (r.library ? ' is-library' : ''), r.name, () => { instruments.set(track!, r.id); renderPresets(); renderVoice(); renderSummary(); });
          b.dataset.instrument = r.id; return b;
        }));
      }
      presets.hidden = audioTrack;
      for (const b of presets.children as HTMLCollectionOf<HTMLButtonElement>) {
        const r = list.find(r => r.id === b.dataset.instrument);
        mark(b, b.dataset.instrument === now);
        b.disabled = !!r?.disabled && r.id !== now;
        b.title = r?.hint || '';
      }
      paginatePresets();
      return;
    }
    presets.hidden = false;
    const f = field, inSong = songScope(), chosen = chosenOf(s, f, inSong), list = characters(f);
    presets.setAttribute('aria-label', f === 'attitude' ? 'Attitude' : inSong ? 'The song’s environment' : 'This track’s environment');
    const key = JSON.stringify([f, inSong, list.map(c => [c.id, c.name])]);
    if (key !== presetsKey) {
      presetsKey = key;
      // The chain the words address is read when pressed (the track's, or the song's environment).
      const pick = (character: string | null) => () => {
        const at = f === 'environment' && songScope() ? null : track;
        void act({kind: 'choose', track: at, field: f, character})
          .then(reply => {
            if (!reply) return;
            revision = -1; renderPresets(); renderVoice(); void describe();
            announce((character ? characters(f).find(c => c.id === character)?.name : f === 'attitude' ? 'Untouched' : 'Room') + ' chosen');
          });
      };
      const items: HTMLButtonElement[] = [];
      if (f === 'attitude') items.push(word('sound-preset', 'Untouched', pick(null)));
      if (f === 'environment' && inSong) items.push(word('sound-preset', 'Room', pick(null)));
      // Characters as files (desktop, this pro page only: src/desktop/library-files.ts): a right-click on a character
      // opens its Menu: Export as file… for one of the library's (shipped ones come with every NOTE), and Import
      // character… (a .notecharacter joins the library's characters, never over one).
      const fileItems = (c: SoundCharacter): MenuItem[] => [
        ...(c.builtin ? [] : [{label: 'Export as file…', run: () => { void exportCharacter(c.id, c.name); }}, '-' as const]),
        {label: 'Import character…', run: () => { void importCharacter(); }}];
      for (const c of list) {
        const b = word('sound-preset', c.name, pick(c.id)); b.dataset.character = c.id; items.push(b);
        if (libraryFilesHere()) contextMenu(b, () => fileItems(c), {label: c.name});
      }
      rebuild(items);
    }
    for (const b of presets.children as HTMLCollectionOf<HTMLButtonElement>) mark(b, (b.dataset.character || null) === chosen);
    paginatePresets();
  }
  // ===== The words' pages: whole words that fit on the line. The chosen word's page is shown whenever the choice (or
  // the list) changes, from here or elsewhere (a reopened song, the MCP server); More and Back turn by hand.
  let presetPage = 0, presetPages: [number, number][] = [], presetShown = '';
  function paginatePresets() {
    const words = [...presets.children] as HTMLElement[];
    const chosenWord = words.find(b => b.getAttribute('aria-pressed') === 'true');
    const shown = presetsKey + '|' + (chosenWord ? words.indexOf(chosenWord) : -1);
    const follow = shown !== presetShown; presetShown = shown;
    if (page.hidden || presets.hidden || !words.length) { presetPager.hidden = true; return; }
    for (const w of words) w.hidden = false; // measured on one line, then all but the page's are put away
    presetPager.hidden = true;
    const pad = parseFloat(getComputedStyle(presets).paddingLeft) || 0, full = presetRow.clientWidth - pad;
    if (full <= 0) return;
    const left = (i: number) => words[i].offsetLeft - words[0].offsetLeft, right = (i: number) => left(i) + words[i].offsetWidth;
    const split = (width: number) => {
      const out: [number, number][] = [];
      for (let start = 0; start < words.length;) {
        let end = start + 1;
        while (end < words.length && right(end) - left(start) <= width) end++;
        out.push([start, end]); start = end;
      }
      return out;
    };
    presetPages = split(full);
    if (presetPages.length > 1) { presetPager.hidden = false; presetPages = split(full - presetPager.offsetWidth - 28); }
    if (follow && chosenWord) presetPage = presetPages.findIndex(([a, b]) => words.indexOf(chosenWord) >= a && words.indexOf(chosenWord) < b);
    presetPage = Math.max(0, Math.min(presetPage, presetPages.length - 1));
    const [from, to] = presetPages[presetPage] || [0, words.length];
    words.forEach((w, i) => { w.hidden = i < from || i >= to; });
    presetBack.hidden = presetPage === 0; presetMore.hidden = presetPage >= presetPages.length - 1;
    presetPager.hidden = presetPages.length < 2;
  }
  function turnPresets(delta: number) {
    presetPage += delta; paginatePresets();
    const [from] = presetPages[presetPage] || [0];
    if (presetPager.contains(document.activeElement) && (document.activeElement as HTMLElement).hidden) (presets.children[from] as HTMLElement | undefined)?.focus();
  }
  function showPresetOf(word: HTMLElement) {
    const i = [...presets.children].indexOf(word), at = presetPages.findIndex(([a, b]) => i >= a && i < b);
    if (at >= 0 && at !== presetPage) { presetPage = at; paginatePresets(); }
  }
  // New words in the row, focus kept on the same choice when it is still there.
  function rebuild(items: HTMLButtonElement[]) {
    const focused = presets.contains(document.activeElement) ? document.activeElement as HTMLElement : null;
    const same = focused && items.find(b => b.textContent === focused.textContent);
    presets.replaceChildren(...items);
    same?.focus({preventScroll: true});
  }
  const announce = (text: string) => { live.textContent = ''; live.textContent = text; };
  const write = (node: HTMLElement, text: string) => { if (node.textContent !== text) node.textContent = text; };
  function renderVoice() {
    const s = state();
    if (field === 'instrument') {
      const r = instruments.list().find(r => r.id === instruments.of(track!));
      write(description, isAudio(track!) ? 'This track records what you play or sing into the input. Its attitude and environment are what it goes through.' : r?.description || '');
      write(words, '');
      return;
    }
    const inSong = songScope(), chosen = chosenOf(s, field, inSong), c = s?.characters.find(c => c.id === chosen);
    if (!c) {
      write(description, field === 'attitude' ? 'Untouched: the instrument as it is, with no treatment of its own.'
        : 'The room NOTE has always played in, shared by the whole song. Its amount is Reverb, in Sound.');
      write(words, '');
      return;
    }
    write(description, (field === 'environment' ? (inSong ? 'Shared by the whole song. ' : 'This track’s own. ') : '') + c.description);
    write(words, c.words.join(' · '));
  }
  // ===== The body: the field and the knobs of the chain's present layout.
  function renderBody() {
    const empty = field !== 'instrument' && !(current && current.fields.some(f => f.field === field));
    page.dataset.empty = String(empty);
    // An empty field (no chain yet) is not a control: out of the tab order until it has one.
    plane.tabIndex = empty ? -1 : 0;
    if (empty) plane.setAttribute('aria-disabled', 'true'); else plane.removeAttribute('aria-disabled');
    if (field === 'instrument') { renderSummary(); rack.replaceChildren(); knobs = new Map(); layoutShown = -1; pager.hidden = true; return; }
    const params = (current?.parameters || []).filter(p => p.field === field);
    layoutShown = current?.layout ?? -1;
    const poleWords = state()?.poles[field as SoundField] || ['', '', '', ''];
    poles.forEach((p, i) => { p.textContent = poleWords[i]; });
    plane.setAttribute('aria-label', (field === 'attitude' ? 'Attitude' : 'Environment') + ' field: ' + poleWords[0] + ' to ' + poleWords[1] + ' across, ' + poleWords[2] + ' to ' + poleWords[3] + ' up');
    // Blocks in chain order, each a row of knobs.
    const blocks = new Map<string, SoundParameter[]>();
    for (const p of params) { const list = blocks.get(p.block) || []; list.push(p); blocks.set(p.block, list); }
    knobs = new Map();
    const columns: HTMLElement[] = [];
    for (const [block, list] of blocks) {
      const col = el('div', 'sound-block'); col.style.setProperty('--knobs', String(list.length));
      const name = el('div', 'sound-block-name'); name.append(el('span', null, sentence(block)), el('span', 'sound-block-type', typeWord(list[0].blockType)));
      const grid = el('div', 'sound-knobs');
      const bands = new Set(list.map(p => p.band).filter(b => b != null)).size;
      for (const p of list) grid.append(knobCell(p, bands));
      col.append(name, grid); columns.push(col);
    }
    rack.replaceChildren(...columns);
    rackPage = 0; paginate();
    update();
  }
  // Its lines are made once and their values written in place (focus stays on a line while the state publishes).
  const summaryValues = new Map<PageField, HTMLElement>();
  for (const [f, what] of FIELD_WORDS) {
    const row = word('sound-summary-line', '', () => choose(f)), value = el('span', 'sound-summary-value');
    row.append(el('span', 'sound-summary-field', what), value); summary.append(row); summaryValues.set(f, value);
  }
  function renderSummary() {
    const s = state(); if (track == null) return;
    const t = track, att = s?.tracks[t]?.attitude?.character, own = s?.tracks[t]?.environment?.character, song = s?.song?.character;
    const name = (id: string | null | undefined) => s?.characters.find(c => c.id === id)?.name;
    write(summaryValues.get('instrument')!, isAudio(t) ? 'Audio input' : instruments.list().find(r => r.id === instruments.of(t))?.name || instruments.of(t));
    write(summaryValues.get('attitude')!, name(att) || 'Untouched');
    write(summaryValues.get('environment')!, own ? (name(own) || own) + ', this track’s own' : (name(song) || 'Room') + ', the song’s');
  }
  function knobCell(p: SoundParameter, bands: number): HTMLElement {
    const root = el('div', 'sound-knob'); root.dataset.id = p.id;
    const id = 'sound-knob-' + p.id.replace(/\./g, '-');
    const lab = el('label', 'sound-knob-label', label(p, bands)); lab.htmlFor = id;
    const input = el('input'); input.type = 'range'; input.id = id; input.min = '0'; input.max = String(STEPS); input.step = '1';
    input.value = String(toTravel(p, p.value));
    const dial = el('div', 'field-dial'), echo = el('span', 'sound-echo'), readout = el('span', 'sound-knob-value', formatValue(p, p.value));
    echo.setAttribute('aria-hidden', 'true');
    dial.append(input); root.append(lab, dial, readout);
    // The parameter the knob shows now (each reply's): its format and entry read it.
    const holder = {param: p};
    const knob = NoteKnob.enhance(input, {format: travel => formatValue(holder.param, fromTravel(holder.param, travel)),
      onReset: () => { void act({kind: 'reset', track: target(), id: p.id, field: null}); }});
    dial.append(echo);
    const entry = NoteKnob.valueEntry(null, {readout, label: label(p, bands), parse: text => parseValue(holder.param, text),
      invalid: 'Enter a value between ' + formatValue(p, p.min) + ' and ' + formatValue(p, p.max) + '.',
      commit: value => { void act({kind: 'set', track: target(), id: p.id, value: Math.max(p.min, Math.min(p.max, value))}); }});
    const cell: KnobCell = {root, input, readout, knob, entry, pending: 0, get param() { return holder.param; }, set param(v) { holder.param = v; }};
    input.addEventListener('input', () => {
      const value = fromTravel(holder.param, Number(input.value));
      readout.textContent = formatValue(holder.param, value); entry.sync();
      cell.pending++;
      void act({kind: 'set', track: target(), id: p.id, value}, () => { cell.pending = Math.max(0, cell.pending - 1); });
    });
    // Keys: an arrow is 1% of the travel, Shift an arrow is fine (0.1%, as Shift is fine on a drag), Page Up and
    // Page Down 10%, Home and End the ends.
    input.addEventListener('keydown', event => {
      const step = event.shiftKey ? 1 : 10;
      const delta = ({ArrowUp: step, ArrowRight: step, ArrowDown: -step, ArrowLeft: -step, PageUp: 100, PageDown: -100} as Record<string, number>)[event.key];
      const to = event.key === 'Home' ? 0 : event.key === 'End' ? STEPS : delta != null ? Number(input.value) + delta : null;
      if (to == null) return;
      event.preventDefault(); event.stopPropagation();
      const next = Math.max(0, Math.min(STEPS, to));
      if (next === Number(input.value)) return;
      input.value = String(next); knob.sync(); input.dispatchEvent(new Event('input', {bubbles: true}));
    });
    knobs.set(p.id, cell);
    return root;
  }
  // Pages of whole blocks: never a knob cut at the edge. Each page holds as many blocks as fit.
  let rackPage = 0, pages: [number, number][] = [];
  const blockName = (b: Element) => b.querySelector('.sound-block-name span')?.textContent || '';
  const names = (from: number, to: number) => {
    const list = [...rack.children].slice(from, to).map(blockName);
    return list.length > 2 ? list[0] + ' to ' + list[list.length - 1] : list.join(', ');
  };
  // The body's height decides how many rows of knobs a block stands in (three when there is room, fewer in a short
  // window, so every shown block is whole) and how large the field's square is.
  function fitHeight() {
    const avail = body.clientHeight; if (!avail) return;
    // The column's natural height around the square: its pole words, the gaps and Back to the field.
    const extra = field$.offsetHeight - plane.offsetHeight + back.offsetHeight + (parseFloat(getComputedStyle(fieldCol).rowGap) || 0);
    if (plane.offsetHeight) body.style.setProperty('--plane', Math.round(Math.max(56, Math.min(132, avail - extra))) + 'px');
    const cell = rack.querySelector<HTMLElement>('.sound-knob'), name = rack.querySelector<HTMLElement>('.sound-block-name');
    if (!cell || !name) return;
    const grid = rack.querySelector<HTMLElement>('.sound-knobs')!, gap = parseFloat(getComputedStyle(grid).rowGap) || 0;
    const head = name.offsetHeight + (parseFloat(getComputedStyle(name.parentElement!).rowGap) || 0);
    const rows = Math.max(1, Math.min(3, Math.floor((avail - head + gap) / (cell.offsetHeight + gap))));
    if (rack.style.getPropertyValue('--knob-rows') !== String(rows)) rack.style.setProperty('--knob-rows', String(rows));
  }
  function paginate() {
    const blocks = [...rack.children] as HTMLElement[];
    for (const b of blocks) b.hidden = false; // measured in one row, then all but the page's are put away
    fitHeight();
    const width = rack.clientWidth, left = (i: number) => blocks[i].offsetLeft - blocks[0].offsetLeft;
    // With more than one page the page words sit at the right of the block names' line: no block name starts under them.
    const split = (reserve: number) => {
      const out: [number, number][] = [];
      for (let start = 0; start < blocks.length;) {
        let end = start + 1;
        while (end < blocks.length && left(end) + blocks[end].offsetWidth - left(start) <= width && left(end) - left(start) <= width - reserve) end++;
        out.push([start, end]); start = end;
      }
      return out;
    };
    pages = split(0);
    if (pages.length > 1) pages = split(pager.offsetWidth || 170);
    rackPage = Math.max(0, Math.min(rackPage, pages.length - 1));
    const [from, to] = pages[rackPage] || [0, 0];
    blocks.forEach((b, i) => { b.hidden = i < from || i >= to; });
    const next = pages[rackPage + 1], prev = pages[rackPage - 1];
    nextPage.hidden = !next; prevPage.hidden = !prev;
    if (next) { nextPage.textContent = names(next[0], next[1]) + ' ›'; nextPage.setAttribute('aria-label', 'Show ' + names(next[0], next[1])); }
    if (prev) { prevPage.textContent = '‹ ' + names(prev[0], prev[1]); prevPage.setAttribute('aria-label', 'Show ' + names(prev[0], prev[1])); }
    pager.hidden = !next && !prev;
    if (!pager.hidden && pages.length > 1 && !pager.offsetWidth) requestAnimationFrame(paginate);
  }
  function turn(delta: number) { rackPage += delta; paginate(); }
  // On the next frame: paging changes what is shown, which must not happen inside the observer's own delivery.
  let resized = 0;
  const onResize = () => { if (!resized) resized = requestAnimationFrame(() => { resized = 0; if (page.hidden) return; paginatePresets(); if (field !== 'instrument') paginate(); }); };
  new ResizeObserver(onResize).observe(body);
  new ResizeObserver(onResize).observe(presetRow);
  // ===== Values: the reply's, onto the knobs, the field and the reset.
  function update() {
    if (!current || field === 'instrument') return;
    const view = current.fields.find(f => f.field === field);
    if (!dragging && !axesPending && view) axes = [view.axes[0], view.axes[1]];
    placeDot();
    if (view) { home.style.left = (view.home[0] * 100) + '%'; home.style.top = ((1 - view.home[1]) * 100) + '%'; }
    let overridden = 0;
    for (const p of current.parameters) {
      if (p.field !== field) continue;
      const cell = knobs.get(p.id); if (!cell) continue;
      cell.param = p;
      if (p.overridden) overridden++;
      const held = cell.root.querySelector('.field-dial')!.classList.contains('is-dragging') || cell.pending > 0;
      if (!held) { cell.input.value = String(toTravel(p, p.value)); cell.knob.sync(); cell.readout.textContent = formatValue(p, p.value); cell.entry.sync(); }
      cell.root.classList.toggle('is-overridden', p.overridden);
      cell.root.classList.toggle('is-mapped', p.mapped);
      cell.root.style.setProperty('--echo-turn', (-135 + toTravel(p, p.fieldValue) / STEPS * 270) + 'deg');
      cell.root.title = p.overridden ? 'Set by hand; its field would put it at ' + formatValue(p, p.fieldValue) + '. Double-click to give it back.' : p.mapped ? 'Follows the field' : '';
    }
    back.disabled = overridden === 0;
    back.textContent = overridden ? 'Back to the field · ' + overridden : 'Back to the field';
  }
  // Two ways at once: the slider's value is the first (across), its text says both.
  plane.setAttribute('aria-roledescription', 'two-way field');
  plane.setAttribute('aria-valuemin', '0'); plane.setAttribute('aria-valuemax', '100');
  function placeDot() {
    dot.style.left = (axes[0] * 100) + '%'; dot.style.top = ((1 - axes[1]) * 100) + '%';
    const w = state()?.poles[field as SoundField];
    plane.setAttribute('aria-valuenow', String(Math.round(axes[0] * 100)));
    if (w) plane.setAttribute('aria-valuetext', w[1] + ' ' + Math.round(axes[0] * 100) + '% across, ' + w[3] + ' ' + Math.round(axes[1] * 100) + '% up');
  }
  // ===== The field: drag the point anywhere on the plane (it jumps there, then follows); arrows nudge it.
  function moveTo(x: number, y: number) {
    axes = [Math.max(0, Math.min(1, x)), Math.max(0, Math.min(1, y))]; placeDot();
    axesPending++;
    void act({kind: 'axes', track: target(), field: field as SoundField, x: axes[0], y: axes[1]}, () => { axesPending = Math.max(0, axesPending - 1); });
  }
  bindPointDrag(plane, dot, () => page.dataset.empty === 'true' ? null : axes, moveTo,
    () => { dragging = true; }, () => { dragging = false; update(); }, () => target() + ':' + field);
  plane.addEventListener('keydown', event => {
    const step = event.shiftKey ? 0.1 : 0.02, d = ({ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step]} as Record<string, number[]>)[event.key];
    if (!d || page.dataset.empty === 'true') return;
    event.preventDefault(); event.stopPropagation(); moveTo(axes[0] + d[0], axes[1] + d[1]);
  });
  // The published state (another track's change, a reopened song, the MCP server): words and, if it is ours, values.
  fields.subscribe(() => {
    if (page.hidden) return;
    renderKind(); renderPresets(); renderVoice();
    for (const [f, b] of fieldButtons) b.setAttribute('aria-pressed', String(f === field));
    songWord.setAttribute('aria-pressed', String(!trackHasOwnRoom())); trackWord.setAttribute('aria-pressed', String(trackHasOwnRoom()));
    const s = state(), layout = target() == null ? s?.songLayout : s?.layouts[track!];
    if (field === 'instrument') renderSummary();
    else if (layout !== undefined && layout !== layoutShown) void describe();
  });

  const api: SoundPage = {
    element: page,
    open(t, f) {
      const again = track === t && !page.hidden;
      if (!again) presetsKey = '';
      track = t; if (f) field = f;
      page.hidden = false; revision = -1; current = again ? current : null; layoutShown = -1;
      render(); if (field !== 'instrument') void describe();
      changed();
    },
    close() {
      if (page.hidden) return;
      const t = track, inside = page.contains(document.activeElement);
      page.hidden = true; track = null; current = null; presetsKey = ''; renderKind(); changed();
      // Closed from inside (×, Esc): focus goes back to what opened it.
      if (inside && t != null) opener?.(t)?.focus();
    },
    isOpen: () => !page.hidden,
    track: () => track,
    refresh() { if (!page.hidden && track != null) { renderKind(); renderPresets(); renderVoice(); if (field === 'instrument') renderSummary(); } },
    view: () => current,
  };
  return api;
}
