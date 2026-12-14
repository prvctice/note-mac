/* The Home plate (docs/ui-pass/start-screen-mock/NOTES.md, Display, approved; the owner then asked for the mark and the
   songs as two separate containers "to mimic how the app looks"): a kit casing that floats over the scene, built once per
   size (home-size.ts). Its head is the title and the kit's close key; under it two screens side by side, the NOTE mark
   alive in its own (mark-view.ts) and the recent songs in theirs (home-songs.ts); under them the keys (home-keys.ts).
   The mark answers: pointing at a song plays sparkle, New song plays shapes, the pointer on the mark plays one at random.
   No scrim, no OK or Cancel: home.ts opens, places and closes it. */
import {h, dealKit, iconKey} from '../kit.js';
import {LOGO_IDLE} from '../display-motion.js';
import {markView, markInks} from '../mark-view.js';
import type {MarkView} from '../mark-view.js';
import {songsScreen} from './home-songs.js';
import type {SongsScreen} from './home-songs.js';
import {homeKeys} from './home-keys.js';
import type {HomeActions} from './home-keys.js';
import type {HomeSize} from './home-size.js';
import type {Songs} from '../../desktop/songs.js';

export interface PlateView {
  readonly el: HTMLElement;
  readonly size: HomeSize;
  readonly mark: MarkView;
  readonly songs: SongsScreen;
}
export interface PlateOptions {
  size: HomeSize;
  songs: Songs | null;
  actions: HomeActions;
  /** Open a song that is not open. */
  open(id: string): void;
  /** The Library (the songs the screen has no room for). */
  library(): void;
  /** Put the plate away. */
  close(): void;
}

/** At rest the mark plays a sequence every 8–14 s. */
const IDLE: [number, number] = [8000, 14000];

export function homePlate(o: PlateOptions): PlateView {
  const el = dealKit(h('div', 'kit home-plate ' + o.size.name));
  el.id = 'home'; el.setAttribute('role', 'dialog'); el.setAttribute('aria-label', 'Home');   // not modal: the instrument stays live
  el.hidden = true;
  const close = iconKey('close', 'Close', {compact: true, run: o.close});
  close.classList.add('home-close');
  const head = h('div', 'home-head', h('h2', null, 'Home'), close);

  const m = o.size.mark;
  const mark = markView({rows: m.markRows, pitch: m.pitch, inks: () => markInks(), idle: IDLE, field: {cols: m.cols, rows: m.rows}});
  const markBox = h('div', 'home-screen home-mark', mark.el);
  markBox.addEventListener('pointerenter', () => { if (!mark.playing) mark.play(LOGO_IDLE); });
  const songs = songsScreen({size: o.size, songs: o.songs, open: o.open, stay: o.close, library: o.library, pointed: () => mark.play('sparkle')});
  const keys = homeKeys({size: o.size, actions: o.actions, pressed: action => { if (action === 'new-song') mark.play('shapes'); }});

  el.append(head, h('div', 'home-screens', markBox, songs.el), keys);
  return {el, size: o.size, mark, songs};
}
