/* The menu bar's items in the main window's page. src-tauri/src/menu.rs gives every item
   of NOTE's own a stable action id and calls NoteDesktop.menu(<id>) here (src/desktop/client.ts onMenu), whichever
   window is in front; each id runs the same function the page's own control or key runs, never a second copy of it.

     settings                                    Settings in its own window (or that window to the front)
     home                                        the Home plate, open or closed (src/ui/home/home.ts; ⇧⌘H)
     help, shortcuts                             Help at Playing, at Keyboard shortcuts (Tutorials on the web never comes
                                                 here: src-tauri/src/menu.rs opens it in the browser)
     view-play, view-drums, view-sound,          toggle those panels (as their doors do)
     view-visual
     view-mixer, view-library                    the panels `mixer` and `library` once registered on the host; until
                                                 then their groups, through their rail doors
     view-tracks, view-keys                      the rail's own Tracks and Hide / Show keys
     new-song                                    Library → Songs → New song's songs.create()
     open-song-file, save-song-file              song files (src/desktop/song-files.ts): ⌘O and ⇧⌘S
     import-midi-file                            a MIDI file as a new song (src/desktop/song-files.ts importMidi)
     import-instrument-file                      an instrument file into the library (src/desktop/instrument-files.ts)
     import-kit-file, import-chain-file          a drum kit file, an effects chain file (src/desktop/library-files.ts)
     export-audio, export-midi, export-stems     the open song's export (src/desktop/export.ts exportOpenSong)
     export-video                                its options step, then its export (src/ui/video-options.ts)
     undo, redo                                  the transport's, as ⌘Z and ⇧⌘Z run them (the song with the band closed)
     select-all, duplicate, delete               the edits of a focused side panel that has its own (the drum steps),
                                                 else the Tracks band's on its selection (only while it shows them)
     split                                       the Tracks band's
     section-duplicate, -move, -insert, -delete  the ruler's range on every track
     play-stop, record, to-start                 the transport's own commands
     click, loop                                 the rail's click and the Display's ↻
     count-in-off, count-in-1, count-in-2        the instrument's count-in
   An unknown id does nothing.

   Key repeat: a menu key the page left alone (its focus in a text field, or a floating window in front) reaches the
   menu again with every repeat while it is held. A toggle must not flip with each: an action that arrives again during
   the same ⌘ chord's press is ignored. This window sees its own presses; while another window is in front (a floating
   panel's, whose keys this page never sees), one that arrives within REPEAT_MS of its last arrival (each arrival
   extending it) is ignored instead. Undo and redo are
   left to repeat, as a held ⌘Z does in any Mac app. */
import type {SidePanelHost, PanelId} from './side-panel.js';
import type {TransportApi} from './transport-ui.js';
import type {EditName} from './edit-menu.js';
import type {Songs} from '../desktop/songs.js';

export const MENU_ACTIONS = ['settings', 'home', 'help', 'shortcuts', 'new-song', 'open-song-file', 'save-song-file', 'import-midi-file', 'import-audio-file', 'import-instrument-file', 'import-kit-file', 'import-chain-file', 'export-audio', 'export-midi', 'export-stems', 'export-dawproject', 'export-video',
  'undo', 'redo', 'duplicate', 'split', 'section-duplicate', 'section-move', 'section-insert', 'section-delete', 'delete', 'select-all', 'play-stop', 'record', 'to-start', 'click', 'loop',
  'count-in-off', 'count-in-1', 'count-in-2', 'view-play', 'view-sound', 'view-visual', 'view-mixer', 'view-drums',
  'view-library', 'view-tracks', 'view-keys'] as const;
export type MenuAction = typeof MENU_ACTIONS[number];
/** How long an action that arrived is held against its own repeat, extended by each repeat. */
export const REPEAT_MS = 500;
/** Undo and redo repeat while their key is held, as in any Mac app. */
const repeats = (action: string): boolean => action === 'undo' || action === 'redo';

export interface MenuActionParts {
  document: Document;
  window: Window;
  host: SidePanelHost;
  transport: TransportApi | null;
  instrument: {countIn: number; toggleMetronome(): void};
  /** The songs (desktop). */
  songs: Songs | null;
  /** The Home plate (desktop). */
  home: {toggle(): void} | null;
  /** Song files (src/desktop/song-files.ts): open one, save the open song as one. */
  songFiles: {open(): void; save(): void; importMidi(): void; importInstrument(): void; importKit?(): void; importChain?(): void} | null;
  /** Export the open song (src/desktop/export.ts exportOpenSong, with its lines). */
  exportSong: ((kind: 'audio' | 'midi' | 'stems' | 'dawproject' | 'video') => void) | null;
  /** A message outside a panel: news (a toast), or alert: a refusal or a failure (notify.ts). */
  say(text: string, alert?: boolean): void;
  /** Hear the menu bar (src/desktop/client.ts onMenu). */
  onMenu(fn: (action: string) => void): () => void;
}
export interface MenuActions {
  /** Run an action as the menu bar does (repeat rules included): true when it ran. */
  run(action: string): boolean;
  dispose(): void;
}

export function connectMenuActions(o: MenuActionParts): MenuActions {
  const doc = o.document, win = o.window;
  const click = (id: string): boolean => { const b = doc.getElementById(id); if (!b) return false; (b as HTMLElement).click(); return true; };
  const shown = (id: string): boolean => { const b = doc.getElementById(id); return !!b && win.getComputedStyle(b).display !== 'none' && !(b as HTMLElement).hidden; };
  const panel = (id: PanelId, page?: string): boolean => o.host.has(id) ? o.host.show(id, page ? {page} : undefined) || true : false;
  const toggle = (id: string): boolean => o.host.has(id) ? (o.host.toggle(id), true) : false;
  // A panel on the host when one is registered under that id; until then its group, through its rail door.
  const panelOrDoor = (id: string, door: string): boolean => o.host.has(id) ? toggle(id) : click(door);
  const t = o.transport;
  const edit = (name: EditName): boolean => (o.host.edits() ?? t?.edits)?.run(name) ?? false;
  const ACTIONS: Record<MenuAction, () => boolean> = {
    'settings': () => panel('settings'),
    'home': () => { if (!o.home) return false; o.home.toggle(); return true; },
    'help': () => panel('help', 'playing'),
    'shortcuts': () => panel('help', 'shortcuts'),
    'view-play': () => toggle('play'),
    'view-drums': () => toggle('drums'),
    'view-sound': () => toggle('sound'),
    'view-visual': () => toggle('visual'),
    'view-mixer': () => panelOrDoor('mixer', 'mixer-toggle'),
    'view-library': () => panelOrDoor('library', 'library-toggle'),
    'view-tracks': () => { if (!t) return false; t.toggle(); return true; },
    'view-keys': () => click(shown('kb-collapse') ? 'kb-collapse' : 'kb-restore'),
    'new-song': () => {
      if (!o.songs) return false;
      void o.songs.create().then(made => o.say(made ? 'A new song is open. The last one is kept.' : 'This song is new already.'),
        error => o.say(String((error as Error)?.message ?? error).replace(/^Error: /, ''), true));
      return true;
    },
    'open-song-file': () => { if (!o.songFiles) return false; o.songFiles.open(); return true; },
    'save-song-file': () => { if (!o.songFiles) return false; o.songFiles.save(); return true; },
    'import-midi-file': () => { if (!o.songFiles) return false; o.songFiles.importMidi(); return true; },
    'import-audio-file': () => o.transport?.importAudio() ?? false,
    'import-instrument-file': () => { if (!o.songFiles) return false; o.songFiles.importInstrument(); return true; },
    'import-kit-file': () => { if (!o.songFiles?.importKit) return false; o.songFiles.importKit(); return true; },
    'import-chain-file': () => { if (!o.songFiles?.importChain) return false; o.songFiles.importChain(); return true; },
    'export-audio': () => { if (!o.exportSong) return false; o.exportSong('audio'); return true; },
    'export-midi': () => { if (!o.exportSong) return false; o.exportSong('midi'); return true; },
    'export-stems': () => { if (!o.exportSong) return false; o.exportSong('stems'); return true; },
    'export-dawproject': () => { if (!o.exportSong) return false; o.exportSong('dawproject'); return true; },
    'export-video': () => { if (!o.exportSong) return false; o.exportSong('video'); return true; },
    'undo': () => !!t?.transport('undo'),
    'redo': () => !!t?.transport('redo'),
    'select-all': () => edit('selectAll'),
    'duplicate': () => edit('duplicate'),
    'split': () => !!t?.edits.run('split'),
    'section-duplicate': () => { t?.section('duplicate'); return !!t; },
    'section-move': () => { t?.section('move'); return !!t; },
    'section-insert': () => { t?.section('insert'); return !!t; },
    'section-delete': () => { t?.section('delete'); return !!t; },
    'delete': () => edit('delete'),
    'play-stop': () => !!t?.transport('playStop'),
    'record': () => !!t?.transport('record'),
    'to-start': () => !!t?.transport('toStart'),
    'click': () => click('rail-metronome'),
    'loop': () => { if (!t) return false; t.toggleLoop(); return true; },
    'count-in-off': () => { o.instrument.countIn = 0; return true; },
    'count-in-1': () => { o.instrument.countIn = 1; return true; },
    'count-in-2': () => { o.instrument.countIn = 2; return true; },
  };

  // ===== Key repeat: this window's key presses (a press lasts from its keydown to its keyup), and each action's last
  // arrival.
  // Only a ⌘ (or Ctrl) chord can be a menu key; any other key, or a key let go, ends the press.
  let press = 0, held = false;
  const down = (e: KeyboardEvent) => { if (!(e.metaKey || e.ctrlKey)) { held = false; return; } if (!e.repeat) { press++; held = true; } };
  const up = () => { held = false; };
  doc.addEventListener('keydown', down, true); doc.addEventListener('keyup', up, true); win.addEventListener('blur', up);
  const last = new Map<string, {at: number; press: number}>();
  function run(action: string): boolean {
    if (!Object.prototype.hasOwnProperty.call(ACTIONS, action)) return false;
    if (!repeats(action)) {
      const now = win.performance.now(), before = last.get(action);
      last.set(action, {at: now, press: held ? press : -1});
      // This window sees its own keys: a repeat is one during the same press. Another window in front (a floating
      // panel's) keeps its keys: there a repeat is one that comes within the window of the last.
      const here = doc.hasFocus();
      if (before && (here ? held && before.press === press : now - before.at < REPEAT_MS)) return false;
    }
    return ACTIONS[action as MenuAction]();
  }
  const off = o.onMenu(action => { run(action); });
  return {run, dispose() { off(); doc.removeEventListener('keydown', down, true); doc.removeEventListener('keyup', up, true); win.removeEventListener('blur', up); }};
}
