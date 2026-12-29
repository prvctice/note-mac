/* The website's own parts of the rail (a host that is not the desktop app: desktopCapabilities.desktopApp false).
   The NOTE mark goes to NOTE's site (src/ui/get-app.ts), as the rail's Download key does.

   Also the first-visit line (soundStartHint): browsers keep a page silent until the first click or key, so on
   a first visit one kit screen at the top of the scene says that sound starts then, and goes once sound runs (the web
   host's audio unlock, `audioUnlock` in its health, is 'running'): a gesture the browser refused leaves it up. */
import {h, dealKit, dotGrid} from './kit.js';
import {FACE_S} from './display-glyphs.js';
import {paint, paintField, UNLIT} from './display-motion.js';
import {NoteDeal} from './note-deal.js';
import {NoteStorage} from '../core/storage.js';
import {textDots, textWidth, shifted} from './matrix-text.js';
import {openGetApp} from './get-app.js';
import type {Layer} from './note-display.js';

const HINT = 'sound starts when you press a key or click';

/** One screen: cols × rows dots, `draw` printing its text layers. */
function screen(cls: string, cols: number, rows: number, pitch: number, draw: (put: Put) => void): {el: HTMLElement; repaint(): void} {
  const el = h('div', 'home-screen ' + cls);
  const grid = dotGrid(cols, rows, pitch, (ctx, p) => {
    const layers: Layer[] = [], lit: number[] = [];
    draw({
      text(t, x, y, ink, alpha = 1, face = FACE_S) { const d = textDots(face, t); const dots = shifted(d, x, y); layers.push({dots, ink, alpha, quiet: false}); lit.push(...dots); return d.w; },
    });
    paintField(ctx, cols, rows, lit, NoteDeal.INK.white, UNLIT, 0, 0, p);
    paint(ctx, layers, 0, 0, p, 1);
  });
  el.append(grid.canvas);
  return {el, repaint: grid.repaint};
}
interface Put { text(t: string, x: number, y: number, ink: string, alpha?: number, face?: typeof FACE_S): number }

/** The NOTE mark at the rail's left: to NOTE's site. */
export function connectWebMark(rail: HTMLElement): void {
  const logo = h('img');
  logo.src = 'assets/note-logo.svg'; logo.alt = ''; logo.width = logo.height = 26;
  const mark = h('button', 'rail-brand', logo, h('span', null, 'NOTE'));
  mark.type = 'button'; mark.id = 'about-toggle'; mark.title = 'prvctice.com';
  mark.setAttribute('aria-label', 'NOTE at prvctice.com');
  mark.addEventListener('click', () => { openGetApp(); });
  rail.prepend(mark);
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
  const lead = 'sound starts', rest = HINT.slice(lead.length);
  const pitch = 2, cols = 7 + textWidth(FACE_S, HINT) + 7, rows = 14;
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
