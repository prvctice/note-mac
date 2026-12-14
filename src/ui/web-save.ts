/* The browser opens and downloads local NOTE song files and exports MIDI from the Tracks menu. */
import type {WebSongFileBridge, WebSongFileStatus} from '../desktop/client.js';
import {confirm} from './notify.js';
import type {DrumState} from '../platform/protocol.generated.js';
import {openGetApp} from './get-app.js';

/** What songHoldsWork reads: the host's state lanes as the page keeps them (src/desktop/client.ts snapshot). */
export interface HeldSong {
  audio?: {loop?: {state?: {layers?: number} | null; pass?: readonly unknown[] | null} | null} | null;
  drums?: Pick<DrumState, 'machine'> | null;
}

/** The song holds something the player made: a part on a track (notes recorded or written, kept after edits), a take
    being recorded now, or a drum pattern with a step in it. An empty song, one cleared, or one undone back to empty
    holds nothing. This covers hosts without song-file status. */
export function songHoldsWork(s: HeldSong | null | undefined): boolean {
  const loop = s?.audio?.loop;
  if ((loop?.state?.layers ?? 0) > 0) return true;
  if ((loop?.pass?.length ?? 0) > 0) return true;
  return !!s?.drums?.machine?.patterns?.some(p => p.lanes?.some(l => (l.steps?.length ?? 0) > 0));
}

/** One of the app's actions where the host has the capability (`has`): the app's own function, unchanged (the desktop
    app, whose capabilities are all true). Where it has not (the website): a door that opens "NOTE on the web". */
export function appDoor<A extends unknown[]>(has: boolean, run: ((...args: A) => void) | null): ((...args: A) => void) | null {
  if (has) return run;
  return () => { openGetApp(); };
}

/** What the Song Menu's export entries ask for (transport-ui.ts exportSong). */
export type ExportKind = 'audio' | 'midi' | 'stems' | 'dawproject' | 'video';
/** The Song Menu's export (and the keys'): where the host has every export (the desktop app), the app's own function,
    unchanged. Elsewhere (the website) Export MIDI… runs `midi` where the host has `exportMidi`, and every other export
    (audio, stems, video) is a door to "NOTE on the web", as appDoor makes it. */
export function exportDoor(caps: Readonly<{exportAudio: boolean; exportMidi: boolean}>, run: ((kind: ExportKind) => void) | null,
  midi: (() => void) | null): ((kind: ExportKind) => void) | null {
  if (caps.exportAudio && caps.exportMidi) return run;
  const midiDoor = appDoor(caps.exportMidi && !!midi, midi), other = appDoor(caps.exportAudio, run);
  return kind => { if (kind === 'midi') midiDoor?.(); else other?.(kind); };
}

/** Hand `bytes` to the browser as a download called `file` (a Blob and a link with `download`): the browser's own
    download, nothing kept by the page. */
export function downloadFile(doc: Document, file: string, bytes: Uint8Array, type: string): void {
  const url = URL.createObjectURL(new Blob([bytes as BlobPart], {type}));
  const link = doc.createElement('a');
  link.href = url; link.download = file; link.hidden = true;
  doc.body.append(link);
  try { link.click(); }
  finally {
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  }
}
/** Export MIDI… on the web: the host makes the file (`make`: the song control's export, refused in the desktop's words
    while recording or with nothing to play), the browser downloads it; `say` puts the line where the eye is (`failed`:
    why not, said as the app says a refusal). */
export async function exportMidiOnWeb(o: {document: Document; name: string; make(name: string): Promise<{file: string; bytes: Uint8Array}>;
  say(text: string, failed: boolean): void}): Promise<void> {
  try {
    const {file, bytes} = await o.make(o.name);
    downloadFile(o.document, file, bytes, 'audio/midi');
    o.say('Exported ' + file + '.', false);
  } catch (error) {
    o.say(String((error as Error)?.message ?? error).replace(/^Error: /, ''), true);
  }
}

/** The capabilities the doors stand for (desktopCapabilities' names). */
export type DoorCapability = 'songFiles' | 'exportAudio' | 'exportMidi';
/** The keys the menus print for the song in and out of the app (shortcuts.ts EXPORT_SHORTCUTS; the menu bar's on the
    desktop, src-tauri/src/menu.rs), by physical key: ⌥ changes the letter a Mac types. ⌘ is Ctrl off the Mac. */
export const DOOR_KEYS: readonly {code: string; shift: boolean; alt: boolean; cap: DoorCapability; what: string}[] = [
  {code: 'KeyO', shift: false, alt: false, cap: 'songFiles', what: 'Open a song file'},
  {code: 'KeyS', shift: true, alt: false, cap: 'songFiles', what: 'Save the song as a file'},
  {code: 'KeyE', shift: true, alt: false, cap: 'exportAudio', what: 'Export audio'},
  {code: 'KeyE', shift: true, alt: true, cap: 'exportMidi', what: 'Export MIDI'},
];
type KeyPress = {code: string; metaKey: boolean; ctrlKey: boolean; shiftKey: boolean; altKey: boolean};
function keyOf(e: KeyPress) {
  if (!(e.metaKey || e.ctrlKey)) return undefined;
  return DOOR_KEYS.find(k => k.code === e.code && k.shift === e.shiftKey && k.alt === e.altKey);
}
/** The door a key press stands for on a host without its capability (null: not one, or the host has it). */
export function doorKeyFor(e: KeyPress, caps: Readonly<Record<DoorCapability, boolean>>): DoorCapability | null {
  const key = keyOf(e);
  return key && !caps[key.cap] ? key.cap : null;
}
export function keyActionFor(e: KeyPress, caps: Readonly<Record<DoorCapability, boolean>>): 'openSong' | 'saveSong' | 'exportMidi' | null {
  const key = keyOf(e);
  if (!key || !caps[key.cap]) return null;
  if (key.cap === 'songFiles') return key.code === 'KeyO' ? 'openSong' : 'saveSong';
  return key.cap === 'exportMidi' ? 'exportMidi' : null;
}

/** Keep the picker in the page so Open can show it directly from a click or keyboard gesture. */
export function connectWebSongFiles(doc: Document, bridge: WebSongFileBridge, say: (text: string, failed: boolean) => void) {
  const input = doc.createElement('input');
  input.type = 'file'; input.accept = '.notesong'; input.id = 'web-open-song-file'; input.hidden = true;
  doc.body.append(input);
  let busy = false;
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    try { await action(); }
    catch (error) { say(String((error as Error)?.message ?? error).replace(/^Error: /, ''), true); }
    finally { busy = false; }
  }
  input.addEventListener('change', () => {
    const file = input.files?.[0];
    if (!file) return;
    void run(async () => {
      const {MAX_SONG_FILE_BYTES} = await import('../web/song-file.js');
      if (file.size > MAX_SONG_FILE_BYTES) throw Error('This song exceeds the 64 MiB browser limit. Open it in the desktop app.');
      const bytes = new Uint8Array(await file.arrayBuffer());
      const {dirty} = await bridge.status();
      if (dirty && !await confirm('Open another song?', {detail: 'Opening this file will replace your unsaved changes. Cancel to save a copy first.', action: 'Open song'})) return;
      const {title, notice} = await bridge.open(bytes);
      say('Opened ' + title + '.' + (notice ? ' ' + notice : ''), false);
    });
  });
  return {
    open() { if (!busy) { input.value = ''; input.click(); } },
    save() { return run(async () => {
      const {file, bytes, token} = await bridge.save();
      downloadFile(doc, file, bytes, 'application/octet-stream');
      await bridge.saved(token);
      say('Download started for ' + file + '.', false);
    }); },
    status: bridge.status,
  };
}

type WebSongFiles = ReturnType<typeof connectWebSongFiles>;
/** The rail and the browser's leave warning follow the version the musician last opened or downloaded. */
export function connectWebSave(o: {document: Document; window: Window; caps: Readonly<Record<DoorCapability, boolean>>;
  subscribe(fn: (s: HeldSong) => void): unknown; read(): HeldSong; files?: WebSongFiles | null; exportMidi?: (() => void) | null}): void {
  const doc = o.document, win = o.window;
  let status: WebSongFileStatus = {dirty: false, title: null};
  const dirty = () => o.files ? status.dirty || !!o.read().audio?.loop?.pass?.length : songHoldsWork(o.read());

  const seat = doc.getElementById('rail-display');
  const word = doc.createElement('button');
  word.type = 'button'; word.id = 'web-unsaved'; word.hidden = true;
  word.addEventListener('click', () => { if (o.files) void o.files.save(); else openGetApp(); });
  seat?.after(word);
  const fit = () => { word.style.visibility = word.scrollWidth > word.clientWidth + 1 ? 'hidden' : ''; };
  if (typeof ResizeObserver === 'function') new ResizeObserver(fit).observe(word);
  function show() {
    const unsaved = dirty(), label = unsaved ? 'Not saved' : 'Saved';
    word.hidden = !unsaved && !status.title;
    if (word.textContent !== label) {
      word.textContent = label;
      word.title = o.files ? 'Save song as file…' : 'Song files are available in the desktop app';
      word.setAttribute('aria-label', label + '. ' + word.title);
    }
  }
  if (o.files) {
    let received = false;
    win.addEventListener('note-song-file-status', event => {
      received = true;
      status = (event as CustomEvent<WebSongFileStatus>).detail;
      show();
    });
    void o.files.status().then(initial => { if (!received) { status = initial; show(); } }).catch(() => {});
  }
  o.subscribe(show);
  show();

  win.addEventListener('beforeunload', event => {
    if (!dirty()) return;
    event.preventDefault();
    event.returnValue = '';
  });
  doc.addEventListener('keydown', event => {
    if (event.defaultPrevented || event.repeat) return;
    const target = event.target as Element | null;
    if (target?.closest?.('input,textarea,select,dialog,[contenteditable]:not([contenteditable="false"])')) return;
    const door = doorKeyFor(event, o.caps);
    const action = keyActionFor(event, o.caps);
    const run = door ? openGetApp : action === 'exportMidi' ? o.exportMidi : action === 'openSong' ? o.files?.open : action === 'saveSong' ? o.files?.save : null;
    if (run) { event.preventDefault(); run(); }
  });
}
