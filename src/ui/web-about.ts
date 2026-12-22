/* NOTE on the web (docs/web/WEB-HOST.md, "NOTE on the web")
: on a host that is not the desktop app itself
   (desktopCapabilities.desktopApp false: the website), the NOTE mark opens this plate. It
   says plainly how close the page is to the app: the same instruments and sound engine; what the desktop app adds; what
   to expect here; and a key to get the app. Built as the Home plate is (src/ui/home/: a kit casing floating centred over
   the scene, its head the title and the kit's close key, the NOTE mark alive on its own screen, the rest of what it says
   on screens in the deal's inks by the Display's painter, faced keys with drawn glyphs under them). No scrim: it closes on
   its close key, Keep playing, Escape, a press outside it and a note played.

   The download address comes from one place: <meta name="note-download" content="..."> (the play build writes it from
   build-release.mjs --play --download=<url>). Without one the key reads "Mac app: coming soon" and does nothing.

   Also the website's first-visit line (soundStartHint): browsers keep a page silent until the first click or key, so on
   a first visit one kit screen at the top of the scene says that sound starts then, and goes once sound runs (the web
   host's audio unlock, `audioUnlock` in its health, is 'running'): a gesture the browser refused leaves it up. */
import {h, dealKit, iconKey, icon, dotGrid, selectionInk} from './kit.js';
import type {KitIconName} from './kit.js';
import {FACE_S} from './display-glyphs.js';
import {paint, paintField, UNLIT, LOGO_IDLE} from './display-motion.js';
import {NoteDeal} from './note-deal.js';
import {NoteStorage} from '../core/storage.js';
import type {Role} from './note-deal.js';
import {textDots, textWidth, shifted} from './matrix-text.js';
import {markView, markInks} from './mark-view.js';
import type {MarkView} from './mark-view.js';
import type {Layer} from './note-display.js';
import type {NoteBus} from '../core/note-bus.js';

/** The words, once: the screens print them, the plate's hidden copy reads them out, the tests read them. */
export const WEB_ABOUT = {
  title: 'NOTE on the web',
  intro: {label: 'in your browser', lines: ['this is NOTE, with', 'the same instruments', 'and the same sound engine', 'as the desktop app']},
  adds: {label: 'the desktop app adds', items: ['audio recording', 'your own drum sounds', 'effects on the mixer', 'a song library',
    'export: audio, stems, video', 'your own instruments', 'MIDI and audio settings', 'the assistant connection']},
  here: {label: 'what to expect here', lines: [['best in Chrome or Edge, on a computer'], ['a fast computer helps with big chords', 'on the richest instruments'],
    ['press any key or click to start sound']]},
  get: 'Get the app', soon: 'Mac app: coming soon', help: 'Help', play: 'Keep playing',
  hint: 'sound starts when you press a key or click',
} as const;

/** The desktop app's address (the play build's <meta name="note-download">), or null. */
export function downloadAddress(doc: Document): string | null {
  const v = doc.querySelector<HTMLMetaElement>('meta[name="note-download"]')?.content?.trim();
  return v && /^https?:\/\//i.test(v) ? v : null;
}

/** Sizes in dots: every screen spans the plate's width (the mark's and the intro's together, parted by the frame's
    gutter, a whole number of dots near 14 px); fixed per window, laid out at the Home plate's pitches. */
interface Size { name: 'large' | 'small'; pitch: number; gap: number; mark: number; markRows: number; width: number; tall: number }
const WIDTH = 276, MARK = 64, TALL = 58;
const sizeFor = (w: number, hgt: number): Size => {
  const pitch = w < 1200 || hgt < 760 ? 2 : 2.5;
  return {name: pitch === 2 ? 'small' : 'large', pitch, gap: Math.round(14 / pitch), mark: MARK, markRows: 40, width: WIDTH, tall: TALL};
};

/** One screen: cols × rows dots, `draw` printing its text layers. */
function screen(cls: string, cols: number, rows: number, pitch: number, draw: (put: Put) => void): {el: HTMLElement; repaint(): void} {
  const el = h('div', 'home-screen ' + cls);
  const grid = dotGrid(cols, rows, pitch, (ctx, p) => {
    const layers: Layer[] = [], lit: number[] = [];
    draw({
      text(t, x, y, ink, alpha = 1, face = FACE_S) { const d = textDots(face, t); const dots = shifted(d, x, y); layers.push({dots, ink, alpha, quiet: false}); lit.push(...dots); return d.w; },
      lamp(x, y, ink) { const dots = [x, y, x + 1, y, x, y + 1, x + 1, y + 1]; layers.push({dots, ink, alpha: 1, quiet: false}); lit.push(...dots); },
    });
    paintField(ctx, cols, rows, lit, NoteDeal.INK.white, UNLIT, 0, 0, p);
    paint(ctx, layers, 0, 0, p, 1);
  });
  el.append(grid.canvas);
  return {el, repaint: grid.repaint};
}
interface Put { text(t: string, x: number, y: number, ink: string, alpha?: number, face?: typeof FACE_S): number; lamp(x: number, y: number, ink: string): void }

/** The value inks in the Display's order (kit.ts partInks): neighbouring lamps never share one. */
const LAMPS: Role[] = ['sound', 'time', 'tempo', 'visual', 'metronome'];
const LEFT = 9, LINE = 11, FIRST = 9;

interface Plate { el: HTMLElement; size: Size; mark: MarkView; screens: {repaint(): void}[] }

function plate(o: {size: Size; address: string | null; close(): void; help: (() => void) | null}): Plate {
  const {pitch, gap, mark: m, width, tall} = o.size;
  const el = dealKit(h('div', 'kit home-plate web-about ' + o.size.name));
  el.id = 'web-about'; el.setAttribute('role', 'dialog'); el.setAttribute('aria-labelledby', 'web-about-title');
  el.hidden = true;
  const close = iconKey('close', 'Close', {compact: true, run: o.close});
  close.classList.add('home-close');
  const title = h('h2', null, WEB_ABOUT.title); title.id = 'web-about-title';
  const head = h('div', 'home-head', title, close);

  const mark = markView({rows: o.size.markRows, pitch, inks: () => markInks(), idle: [8000, 14000], field: {cols: m, rows: m}});
  const markBox = h('div', 'home-screen home-mark', mark.el);
  markBox.addEventListener('pointerenter', () => { if (!mark.playing) mark.play(LOGO_IDLE); });
  const deal = () => NoteDeal.current, white = NoteDeal.INK.white;

  // The screens carry the lines; each one's heading is set in the interface's type above it (a kit section head), so
  // the dot-matrix is the readout, not the headings.
  const intro = screen('web-intro', width - m - gap, m, pitch, put => {
    const inks = [white, deal().ink('sound'), deal().ink('time'), white];
    WEB_ABOUT.intro.lines.forEach((t, i) => put.text(t, LEFT, 12 + i * LINE, inks[i], i === 0 || i === 3 ? .9 : 1));
  });
  const adds = screen('web-adds', width, tall, pitch, put => {
    const items = WEB_ABOUT.adds.items, half = items.length / 2;
    const second = LEFT + 5 + Math.max(...items.slice(0, half).map(t => textWidth(FACE_S, t))) + 12;
    items.forEach((t, i) => {
      const x = i < half ? LEFT : second, y = FIRST + (i % half) * LINE;
      put.lamp(x, y + 2, deal().ink(LAMPS[i % LAMPS.length]));
      put.text(t, x + 5, y, white, .9);
    });
  });
  const here = screen('web-here', width, tall, pitch, put => {
    let y = FIRST;
    WEB_ABOUT.here.lines.forEach((lines, i) => {
      const last = i === WEB_ABOUT.here.lines.length - 1, ink = last ? selectionInk() : white;
      put.lamp(LEFT, y + 2, last ? selectionInk() : deal().ink(LAMPS[(i + 2) % LAMPS.length]));
      for (const t of lines) { put.text(t, LEFT + 5, y, ink, last ? 1 : .9); y += LINE; }
    });
  });
  const top = h('div', 'home-screens', markBox, intro.el);
  top.style.gap = gap * pitch + 'px';
  const part = (label: string, body: HTMLElement): HTMLElement => h('section', 'web-about-part', h('h3', 'sh', label), body);
  const screens = h('div', 'web-about-screens', part(WEB_ABOUT.intro.label, top), part(WEB_ABOUT.adds.label, adds.el), part(WEB_ABOUT.here.label, here.el));

  // The keys: Get the app (the one primary key, a link to the address in a new tab; without one inert, "coming soon"),
  // Help (the plate goes and the Help panel opens beside the scene, as Home's Help key does in the app), Keep playing
  // (the plate goes).
  const keys = h('div', 'home-keys grid web-about-keys');
  const fkey = (tag: 'a' | 'button', glyph: KitIconName, legend: string, cls = ''): HTMLAnchorElement | HTMLButtonElement => {
    const b = h(tag, 'home-fkey' + cls);
    b.append(h('span', 'cap', icon(glyph, b, 2)), h('span', 'legend', legend));
    return b;
  };
  let get: HTMLAnchorElement | HTMLButtonElement;
  if (o.address) {
    const a = fkey('a', 'download', WEB_ABOUT.get, ' primary') as HTMLAnchorElement;
    a.href = o.address; a.target = '_blank'; a.rel = 'noopener';
    get = a;
  } else {
    const b = fkey('button', 'download', WEB_ABOUT.soon, ' soon') as HTMLButtonElement;
    b.type = 'button'; b.disabled = true; b.setAttribute('aria-disabled', 'true');
    get = b;
  }
  get.id = 'web-about-get';
  const play = fkey('button', 'keys', WEB_ABOUT.play) as HTMLButtonElement;
  play.type = 'button'; play.id = 'web-about-play';
  play.addEventListener('click', o.close);
  keys.append(get);
  if (o.help) {
    const help = fkey('button', 'help', WEB_ABOUT.help) as HTMLButtonElement, open = o.help;
    help.type = 'button'; help.id = 'web-about-help';
    help.addEventListener('click', () => { o.close(); open(); });
    keys.append(help);
  }
  keys.append(play);

  // What the screens say, for a screen reader (and the tests).
  const said = h('div', 'kit-sr');
  said.id = 'web-about-text';
  said.append(...[[WEB_ABOUT.intro.lines.join(' ') + '.'], [WEB_ABOUT.adds.label + ': ' + WEB_ABOUT.adds.items.join(', ') + '.'],
    [WEB_ABOUT.here.label + ': ' + WEB_ABOUT.here.lines.map(l => l.join(' ')).join('; ') + '.']].map(([t]) => h('p', null, t)));
  el.setAttribute('aria-describedby', said.id);

  el.append(head, screens, keys, said);
  return {el, size: o.size, mark, screens: [intro, adds, here]};
}

export interface WebAbout {
  readonly isOpen: boolean;
  readonly el: HTMLElement | null;
  open(): void;
  close(): void;
  toggle(): void;
}

/** The plate, opened by the NOTE mark on the web rail; `help` opens the Help panel (its Help key). */
export function connectWebAbout(o: {document: Document; window: Window; bus: NoteBus; rail: HTMLElement; help?: (() => void) | null}): WebAbout {
  const doc = o.document, win = o.window, address = downloadAddress(doc);
  const logo = h('img');
  logo.src = 'assets/note-logo.svg'; logo.alt = ''; logo.width = logo.height = 26;
  const opener = h('button', 'rail-brand', logo, h('span', null, 'NOTE'));
  opener.type = 'button'; opener.id = 'about-toggle'; opener.title = 'About NOTE';
  opener.setAttribute('aria-label', opener.title);
  opener.setAttribute('aria-haspopup', 'dialog');
  o.rail.prepend(opener);
  let current: Plate | null = null, isOpen = false;
  /** The plate for the window's size: one in the page at a time (its ids are the page's), made again at another size. */
  const plateFor = (): Plate => {
    const size = sizeFor(win.innerWidth, win.innerHeight);
    if (current?.size.name === size.name) return current;
    return plate({size, address, close: () => about.close(), help: o.help ?? null});
  };
  /** Centred over the scene when it fits above the rail (the rail and the keys stay in view), else centred in the page
      as Home is; held on screen. */
  function place(): void {
    if (!current) return;
    const w = current.el.offsetWidth, hgt = current.el.offsetHeight;
    const rail = doc.getElementById('instrument-rail')?.getBoundingClientRect().top || 0;
    const bottom = rail > 0 && hgt + 16 <= rail ? rail : win.innerHeight;
    current.el.style.left = Math.round(Math.max(8, Math.min(win.innerWidth - 8 - w, (win.innerWidth - w) / 2))) + 'px';
    current.el.style.top = Math.round(Math.max(8, Math.min(win.innerHeight - 8 - hgt, (bottom - hgt) / 2))) + 'px';
  }
  function show(): void {
    const next = plateFor();
    if (current && current !== next) { current.mark.stop(); current.el.remove(); }
    if (!next.el.isConnected) doc.body.append(next.el);
    current = next;
    current.el.hidden = false;
    for (const s of current.screens) s.repaint();
    place();
  }
  const about: WebAbout = {
    get isOpen() { return isOpen; },
    get el() { return current?.el ?? null; },
    open() {
      if (isOpen) return;
      isOpen = true; show(); current!.mark.greet();
      opener.setAttribute('aria-expanded', 'true');
    },
    close() {
      if (!isOpen) return;
      isOpen = false;
      if (current) {
        const inside = current.el.contains(doc.activeElement);
        current.el.hidden = true; current.mark.stop();
        if (inside) opener.focus({preventScroll: true});
      }
      opener.setAttribute('aria-expanded', 'false');
    },
    toggle() { if (isOpen) about.close(); else about.open(); },
  };
  opener.setAttribute('aria-controls', 'web-about');
  opener.setAttribute('aria-expanded', 'false');
  opener.addEventListener('click', () => about.toggle());
  doc.addEventListener('keydown', event => { if (isOpen && event.key === 'Escape' && !event.defaultPrevented) { event.preventDefault(); about.close(); } });
  doc.addEventListener('pointerdown', event => {
    if (!isOpen || !current) return;
    const at = event.target as Node | null;
    if (at && (current.el.contains(at) || opener.contains(at))) return;
    about.close();
  }, true);
  o.bus.subscribe({name: 'web-about', press: note => { if (note.player && isOpen) about.close(); }});
  win.addEventListener('resize', () => { if (isOpen) show(); });
  return about;
}

/* Remembered once seen (storage 'soundHint'): a later visit knows sound starts on the first key or click. */
/** The first-visit line: one kit screen at the top of the scene, gone at the first click, key or touch. */
/** What the hint reads of the host's snapshot (src/desktop/client.ts): the web host's audio unlock. */
export interface SoundUnlockView { audioUnlock?: 'locked' | 'unlocking' | 'running' | 'interrupted' }
export function soundStartHint(o: {document: Document; read(): SoundUnlockView; subscribe(fn: (s: SoundUnlockView) => void): () => void}): HTMLElement | null {
  const doc = o.document;
  if (NoteStorage.readText('soundHint')) return null; // no storage: shown each visit
  // Sound already runs (the host unlocked before the interface came up): the line has nothing to say, now or later.
  if (o.read().audioUnlock === 'running') { NoteStorage.write('soundHint', '1'); return null; }
  // "sound starts" in the sound ink (the Display's sound part wears it), the rest white.
  const lead = 'sound starts', rest = WEB_ABOUT.hint.slice(lead.length);
  const pitch = 2, cols = 7 + textWidth(FACE_S, WEB_ABOUT.hint) + 7, rows = 14;
  const el = dealKit(h('div', 'kit web-sound-hint'));
  el.id = 'web-sound-hint'; el.setAttribute('role', 'status');
  const s = screen('web-hint', cols, rows, pitch, put => {
    const w = put.text(lead, 7, 3, NoteDeal.current.ink('sound'));
    put.text(rest, 7 + w + 1, 3, NoteDeal.INK.white, .92);
  });
  el.append(s.el, h('span', 'kit-sr', 'Sound starts when you press a key or click.'));
  doc.body.append(el);
  // Shown until the host says sound runs; then it goes, and the flag is stored (a gesture the browser refused, or one
  // made while the engine still loaded, leaves it up: sound has not started).
  let phase: 'shown' | 'gone' = 'shown';
  let stop: (() => void) | null = null;
  const gone = () => {
    if (phase === 'gone') return;
    phase = 'gone'; stop?.();
    NoteStorage.write('soundHint', '1'); // not kept without storage
    el.remove();
  };
  stop = o.subscribe(snapshot => { if (snapshot.audioUnlock === 'running') gone(); });
  // A subscription that answered at once (sound already ran) ended before `stop` was known.
  if ((phase as 'shown' | 'gone') === 'gone') stop();
  return el;
}
