/* Home (docs/ui-pass/start-screen-mock/NOTES.md, approved): the place you come back to for songs, help, settings and the
   assistant. NOTE opens straight into the instrument with the plate closed. The Home key at the right of the page's own
   title strip toggles it, its lamp lit while it is open (desktopCapabilities.titleStrip; title-strip.ts, home-key.ts);
   without the strip there is no key on the instrument's face and ⇧⌘H opens it (never a bare key: the keyboard plays).

   The plate (home-plate.ts) floats centred in the window (whatever panel is docked), at its size for the window (home-size.ts), and the scene keeps
   running: no scrim, no OK or Cancel. It closes on its close key, Escape, a press outside it, a note played (the
   computer keys, the on-screen keys or MIDI: a player's note on the note bus), and when one of its keys has done its
   job elsewhere (a song opened, the guide, Help, Settings, the assistant). New song keeps it open: the new song lights in
   the list and the mark plays its shapes. Each opening greets with the mark and reads the songs again. */
import {homePlate} from './home-plate.js';
import type {PlateView, PlateOptions} from './home-plate.js';
import {homeSize} from './home-size.js';
import {homeKey} from './home-key.js';
import type {HomeKey} from './home-key.js';
import {titleStrip} from './title-strip.js';
import type {HomeActions} from './home-keys.js';
import type {Songs} from '../../desktop/songs.js';
import type {NoteBus} from '../../core/note-bus.js';
import type {Layer, LayerSpec} from '../layer.js';

/** Home's shortcut: ⇧⌘H (H for Home; ⌘H is the system's Hide). */
export const HOME_SHORTCUT = '⇧⌘H';

export interface HomeOptions {
  document: Document;
  window: Window;
  songs: Songs | null;
  bus: NoteBus;
  actions: HomeActions;
  /** Open a song that is not open, the Library's way. */
  openSong(id: string): void;
  /** Show the Library. */
  library(): void;
  /** Draw the window's title strip and put the Home key in it. */
  titleStrip: boolean;
  /** The page's layer stack (NoteUI.layer, src/ui/layer.ts): Home registers with it, so Escape reaches what is in front
      first (Home before the band's deselect behind it). Without one (a page with no stack) Home hears Escape itself. */
  layer?: (spec: LayerSpec) => Layer;
  /** The plate's maker (tests: a stand-in without a canvas); homePlate by default. */
  plate?: (o: PlateOptions) => PlateView;
}
export interface Home {
  readonly isOpen: boolean;
  /** The plate, once it has been opened (tests and pictures). */
  readonly plate: PlateView | null;
  /** The title strip's Home key (null without the strip). */
  readonly key: HomeKey | null;
  open(): void;
  close(): void;
  toggle(): void;
}

const EDITABLE = 'input,textarea,select,[contenteditable]:not([contenteditable="false"])';

export function connectHome(o: HomeOptions): Home {
  const doc = o.document, win = o.window;
  let isOpen = false, plate: PlateView | null = null;
  const plates = new Map<string, PlateView>();
  const key = o.titleStrip ? homeKey({toggle: () => home.toggle(), shortcut: HOME_SHORTCUT}) : null;
  if (key) titleStrip(doc, key.el);
  const stripH = () => doc.getElementById('title-strip')?.getBoundingClientRect().height || 0;

  // A key that does its job elsewhere puts the plate away first; New song keeps it.
  const away = (fn: () => void) => () => { home.close(); fn(); };
  const actions: HomeActions = {newSong: () => o.actions.newSong(), songFile: o.actions.songFile && away(o.actions.songFile),
    guide: away(o.actions.guide), help: away(o.actions.help), settings: away(o.actions.settings), assistant: away(o.actions.assistant)};

  function plateFor(): PlateView {
    const size = homeSize(win.innerWidth, win.innerHeight - stripH());
    let p = plates.get(size.name);
    if (!p) {
      p = (o.plate ?? homePlate)({size, songs: o.songs, actions, open: id => { home.close(); o.openSong(id); }, library: away(o.library), close: () => home.close()});
      plates.set(size.name, p); doc.body.append(p.el);
    }
    return p;
  }
  /** Centred in the whole page, whatever is docked beside the scene (a side panel, the drawer) and at every size, held
      on screen: never under the title strip. */
  function place(): void {
    if (!plate) return;
    const top = stripH() + 8, w = plate.el.offsetWidth, h = plate.el.offsetHeight;
    const cx = win.innerWidth / 2, cy = win.innerHeight / 2;
    plate.el.style.left = Math.round(Math.max(8, Math.min(win.innerWidth - 8 - w, cx - w / 2))) + 'px';
    plate.el.style.top = Math.round(Math.max(top, Math.min(win.innerHeight - 8 - h, cy - h / 2))) + 'px';
  }
  function show(): void {
    const next = plateFor();
    if (plate && plate !== next) {
      // Read the scroll position while the old window still has a layout.
      const reading = !plate.updates.hidden;
      const scroll = plate.updates.scrollTop;
      const focused = plate.updates === doc.activeElement;
      plate.mark.stop();
      plate.el.hidden = true;
      next.el.hidden = false;
      next.showUpdates(reading);
      if (reading) next.updates.scrollTop = scroll;
      if (focused) next.updates.focus({preventScroll: true});
    }
    plate = next;
    plate.songs.render();
    plate.el.hidden = false;
    place();
  }

  const home: Home = {
    get isOpen() { return isOpen; },
    get plate() { return plate; },
    key,
    open() {
      if (isOpen) return;
      isOpen = true;
      show();
      plate!.mark.greet();
      if (o.songs && !o.songs.busy) void o.songs.refresh().catch(() => {});
      key?.set(true);
      doc.body.classList.add('home-open');
      layer?.changed();
    },
    close() {
      if (!isOpen) return;
      isOpen = false;
      if (plate) {
        if (plate.el.contains(doc.activeElement)) (key?.button || doc.body).focus({preventScroll: true});
        plate.el.hidden = true; plate.mark.stop();
        plate.showUpdates(false);
      }
      key?.set(false);
      doc.body.classList.remove('home-open');
      layer?.changed();
    },
    toggle() { if (isOpen) home.close(); else home.open(); },
  };

  // In front of the instrument while open: one layer of the page's stack, which routes Escape to the nearest open layer
  // (not exclusive: opening Home closes nothing; its own press-outside rule below stays its own).
  const layer = o.layer?.({id: 'home', isOpen: () => isOpen, close: () => home.close(), exclusive: false}) ?? null;
  // ⇧⌘H, not in a text field; Escape closes it (the stack's, when there is one).
  doc.addEventListener('keydown', event => {
    if (event.defaultPrevented) return;
    if (!layer && isOpen && event.key === 'Escape') { event.preventDefault(); home.close(); return; }
    if (event.repeat || event.altKey || !event.shiftKey || !(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== 'h') return;
    if ((event.target as Element | null)?.closest?.(EDITABLE)) return;
    event.preventDefault();
    const opening = !isOpen;
    home.toggle();
    // Opened from the keyboard, the keyboard is on the plate: New song.
    if (opening) plate?.el.querySelector<HTMLElement>('.home-fkey.primary')?.focus({preventScroll: true});
  });
  // A press outside it (the Home key's own toggles it).
  doc.addEventListener('pointerdown', event => {
    if (!isOpen || !plate) return;
    const at = event.target as Node | null;
    if (at && (plate.el.contains(at) || key?.el.contains(at))) return;
    home.close();
  }, true);
  // A note played.
  o.bus.subscribe({name: 'home', press: note => { if (note.player && isOpen) home.close(); }});
  // The songs change while it is open (a new song, an open, a rename elsewhere): its list follows.
  o.songs?.onChange(() => { if (isOpen) plate?.songs.render(); });
  // The window resized: laid out again for its size, and placed again.
  win.addEventListener('resize', () => { if (isOpen) show(); });

  if (new URLSearchParams(win.location.search).has('test')) (win as Window & {__noteHome?: Home}).__noteHome = home;
  return home;
}
