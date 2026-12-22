/* Library instruments as files of their own (.noteinstrument), and deleting one. The work is native
   (src-tauri/src/instrument_file.rs; the format in rust/note-file); this module asks for it and says how it went.

   - Every library instrument row (the Sound panel's Custom and Builder folders, the Tracks band's instrument Menu) has
     one Menu, opened by its ⋯ and by a right-click: Export as file…, then Delete… (danger, last). Stock instruments have
     none (they ship with NOTE: nothing to export, nothing to delete). instrumentItems() is that Menu's one list.
   - Export as file…: NOTE asks where, and writes one self-contained file (definition, recordings, impulse files).
   - Delete…: asks first (the native alert, Delete beside Cancel), naming the instrument and, when tracks of the open
     song play it, saying they will play the Piano and keep their notes. The words come from the app
     (desktop_instrument_delete_question: the session knows the song's tracks in every window). Its folder goes to the
     macOS Trash.
   - A library instrument that is gone (deleted, or its folder removed in Finder) while a song names it, an undo that
     names one, a song restored at launch: its tracks play the Piano at once and the main window says so once
     (snapshot.library.notice, a toast).
   - File → Import instrument file… (import-instrument-file) and files from Finder (a double-click, a drop on the Dock
     icon or on the window: they wait natively, snapshot.songs.instrumentsWaiting, with kit and chain files:
     src/desktop/library-files.ts importWaiting) are added to the library, one at a time. An import never overwrites;
     the same file twice gives the one already there.
   Every window can use it (a popped-out Sound panel too): news is a toast, a refusal an alert (src/ui/notify.ts). */
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';
import {snapshot, subscribe, desktopPhase, panelWindow} from './client.js';
import {alert, confirm, toast} from '../ui/notify.js';
import type {MenuItem} from '../ui/kit.js';
import {importWaiting, libraryFilesBusy, sayBusy} from './library-files.js';
import type {InstrumentDeleted, InstrumentDeleteQuestion, InstrumentFileImported, InstrumentFileSaved, SongFileSource} from '../platform/protocol.generated.js';

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
const tauri = (globalThis as typeof globalThis & {__TAURI__?: {core: {invoke: Invoke}}}).__TAURI__;
const invoke = <T>(command: string, args: Record<string, unknown>): Promise<T> => {
  if (!tauri) return Promise.reject(Error('Instrument files are a desktop feature.'));
  return tauri.core.invoke<T>(command, {version: DESKTOP_BRIDGE_VERSION, ...args});
};
const message = (error: unknown) => String((error as Error)?.message ?? error).replace(/^Error: /, '');
const quoted = (name: string) => '“' + name + '”';

const trackWords = (tracks: readonly number[]): string =>
  tracks.length === 1 ? 'Track ' + (tracks[0] + 1) : 'Tracks ' + tracks.slice(0, -1).map(t => t + 1).join(', ') + ' and ' + (tracks[tracks.length - 1] + 1);

/** What a delete says once done. */
export function deletedLine(done: InstrumentDeleted): string {
  return quoted(done.name) + ' was moved to the Trash.' + (done.tracks.length ? ' ' + trackWords(done.tracks) + ' now ' + (done.tracks.length === 1 ? 'plays' : 'play') + ' the Piano.' : '');
}
/** What an import says. */
export function importedLine(done: InstrumentFileImported): string {
  return done.existing ? quoted(done.name) + ' is in your instruments already.' : 'Added ' + quoted(done.name) + ' to your instruments.';
}
/** What an export says: where the file went. */
export function exportedLine(saved: InstrumentFileSaved, name: string): string {
  const file = saved.path.split(/[\\/]/).filter(Boolean).pop() || '';
  return 'Saved ' + quoted(name) + ' as ' + (saved.folder && file ? saved.folder + '/' + file : file) + '.';
}

let busy = false;
async function once(work: () => Promise<void>): Promise<void> {
  if (busy) { sayBusy(); return; }
  busy = true;
  try { await work(); } catch (error) { void alert(message(error)); } finally { busy = false; }
}
/** Export as file… */
export function exportInstrument(id: string, name: string): Promise<void> {
  return once(async () => {
    const saved = await invoke<InstrumentFileSaved | null>('desktop_instrument_file_export', {id});
    if (saved) toast(exportedLine(saved, name));
  });
}
/** Delete… (asks first). */
export function deleteInstrument(id: string, _name?: string): Promise<void> {
  return once(async () => {
    const q = await invoke<InstrumentDeleteQuestion>('desktop_instrument_delete_question', {id});
    if (!(await confirm(q.message, {detail: q.detail, action: 'Delete'}))) return;
    toast(deletedLine(await invoke<InstrumentDeleted>('desktop_instrument_delete', {id})));
  });
}
/** File → Import instrument file… (`choose`), or the next one from Finder (`waiting`). */
export function importInstrumentFile(source: SongFileSource = 'choose'): Promise<void> {
  return once(async () => {
    const done = await invoke<InstrumentFileImported | null>('desktop_instrument_file_import', {source});
    if (done) toast(importedLine(done));
  });
}

/** A library instrument's Menu (its ⋯ and its right-click): none for a stock one. */
export function instrumentItems(entry: {id: string; name: string; bundled?: boolean}, label = entry.name): MenuItem[] {
  if (entry.bundled || !tauri) return [];
  return [
    {label: 'Export as file…', run: () => { void exportInstrument(entry.id, label); }},
    '-',
    {label: 'Delete…', danger: true, run: () => { void deleteInstrument(entry.id, label); }},
  ];
}

/** The main window takes instrument files from Finder as they come, one at a time, once the session runs, and says
    each library notice once (an instrument gone, its tracks on the Piano). */
export function connectInstrumentFiles(): void {
  if (!tauri || panelWindow) return;
  let said = 0;
  const take = () => {
    const n = snapshot.library?.notice;
    if (n && n.serial !== said) { said = n.serial; toast(n.text); }
    const phase = desktopPhase();
    if (busy || libraryFilesBusy() || !(snapshot.songs?.instrumentsWaiting) || !(phase === 'ready' || phase === 'degraded')) return;
    // Instrument, kit and chain files wait together; each is added by its kind.
    void importWaiting();
  };
  subscribe(take);
}
