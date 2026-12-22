/* The Home plate, with the mark and the songs in two separate screens, as the app is laid out: a kit casing that floats over the scene, built once per
   size (home-size.ts). Its head is the title and the kit's close key; under it two screens side by side, the NOTE mark
   alive in its own (mark-view.ts) and the recent songs in theirs (home-songs.ts); under them the keys (home-keys.ts).
   The mark answers: pointing at a song plays sparkle, New song plays shapes, the pointer on the mark plays one at random.
   No scrim, no OK or Cancel: home.ts opens, places and closes it. */
import {h, dealKit, iconKey, key} from '../kit.js';
import {releases} from './releases.js';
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
  readonly updates: HTMLElement;
  showUpdates(open: boolean): void;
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

/** One of a release's two lists under its name, or nothing. */
const changes = (name: string, lines: readonly string[]): HTMLElement[] =>
  lines.length ? [h('h4', null, name), h('ul', null, ...lines.map(line => h('li', null, line)))] : [];

export function homePlate(o: PlateOptions): PlateView {
  const el = dealKit(h('div', 'kit home-plate ' + o.size.name));
  el.id = 'home'; el.setAttribute('role', 'dialog'); el.setAttribute('aria-label', 'Home');   // not modal: the instrument stays live
  el.hidden = true;
  const close = iconKey('close', 'Close', {compact: true, run: o.close});
  close.classList.add('home-close');
  const title = h('h2', null, 'Home');
  const toggle = key('What’s new', {compact: true, icon: 'next', run: () => {
    showUpdates(updates.hidden);
    if (!updates.hidden) updates.focus({preventScroll: true});
  }});
  toggle.classList.add('home-toggle');
  const count = h('span', 'home-count', releases.length + ' releases');
  count.hidden = true;
  const head = h('div', 'home-head', title, count, toggle, close);

  const m = o.size.mark;
  const mark = markView({rows: m.markRows, pitch: m.pitch, inks: () => markInks(), idle: IDLE, field: {cols: m.cols, rows: m.rows}});
  const markBox = h('div', 'home-screen home-mark', mark.el);
  markBox.addEventListener('pointerenter', () => { if (!mark.playing) mark.play(LOGO_IDLE); });
  const songs = songsScreen({size: o.size, songs: o.songs, open: o.open, stay: o.close, library: o.library, pointed: () => mark.play('sparkle')});

  // Use the songs window's exact footprint so switching views never moves a key.
  const {cols, rows, pitch} = o.size.songs;
  const updates = h('section', 'home-screen home-updates', ...releases.map(({version, added, fixed}) =>
    h('article', null, h('h3', null, version), ...changes('Added', added), ...changes('Fixed', fixed))));
  updates.setAttribute('aria-label', 'What’s new in NOTE');
  updates.tabIndex = 0;
  updates.style.width = cols * pitch + 'px';
  updates.style.height = rows * pitch + 'px';
  updates.hidden = true;
  function showUpdates(open: boolean): void {
    songs.el.hidden = open;
    updates.hidden = !open;
    count.hidden = !open;
    title.textContent = open ? 'What’s new' : 'Home';
    toggle.querySelector('.kit-label')!.textContent = open ? 'Recent songs' : 'What’s new';
    toggle.classList.toggle('back', open);
    if (open) updates.scrollTop = 0;
  }

  const keys = homeKeys({size: o.size, actions: o.actions, pressed: action => {
    if (action === 'new-song') { showUpdates(false); mark.play('shapes'); }
  }});
  el.append(head, h('div', 'home-screens', markBox, songs.el, updates), keys);
  return {el, size: o.size, mark, songs, updates, showUpdates};
}
