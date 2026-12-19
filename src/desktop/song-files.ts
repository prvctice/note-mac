/* Song files (.notesong): the open song saved to a file of its own, and a song file opened as a song. The format and
   the work are native (rust/note-file; src-tauri/src/song_file/: desktop_song_file_save and desktop_song_file_open);
   this module asks for them and says how they went in one line.

   - Save: File → Save song as file… ⇧⌘S and the Tracks band's Song Menu (src/ui/menu-actions.ts save-song-file).
   - Open: File → Open song file… ⌘O and the Home plate's Open a song file… key (src/ui/home/home-keys.ts, shown while
     desktopCapabilities.songFiles is on). Song files from Finder (a double-click, a drop on the Dock icon or on the
     window) wait natively and the state lane counts them (snapshot.songs.filesWaiting): they open here, one at a time,
     once the session runs, no song is opening and nothing records. The page never sees a path.
   - Import MIDI file… (import-midi-file, no key): a Standard MIDI File becomes a new song (its tempo, up to six parts
     on the stock Studio Piano); what it left out (more parts, the drums) is said.
   Opening is the song list's own open (src/desktop/songs.ts openFrom): the song you were in is saved and kept. */
import {DESKTOP_BRIDGE_VERSION} from './protocol.js';
import {snapshot, subscribe, desktopPhase} from './client.js';
import {openSongName} from './export.js';
import type {Songs} from './songs.js';
import type {MidiImported, SongFileOpened, SongFileSaved, SongFileSource} from '../platform/protocol.generated.js';

let opener: (() => void) | null = null;

/** The song-file door: what Open a song file… runs (the file chooser and the open). */
export function registerSongFileOpener(open: () => void): void { opener = open; }

/** Open a song file: the registered opener. False: none is registered yet. */
export function openSongFile(): boolean {
  if (!opener) return false;
  opener();
  return true;
}

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
const tauri = (globalThis as typeof globalThis & {__TAURI__?: {core: {invoke: Invoke}}}).__TAURI__;

/** The left-out sounds in a sentence ('' when none were). */
export function leftOutLine(names: readonly string[]): string {
  if (!names.length) return '';
  const list = names.length > 3 ? names.slice(0, 3).join(', ') + ' and ' + (names.length - 3) + ' more' : names.join(', ');
  return (names.length === 1 ? '1 sound was left out because it doesn’t play: ' : names.length + ' sounds were left out because they don’t play: ') + list + '.';
}
/** What a save says: where the file went, and what was left out. */
export function savedLine(saved: SongFileSaved, name: string): string {
  const file = saved.path.split(/[\\/]/).filter(Boolean).pop() || '';
  const where = saved.folder && file ? saved.folder + '/' + file : file;
  return ['Saved “' + name + '” as ' + where + '.', leftOutLine(saved.leftOut)].filter(Boolean).join(' ');
}
/** What an open says. */
export function openedLine(opened: SongFileOpened): string {
  const name = opened.title.trim() || 'the song';
  const quoted = opened.title.trim() ? '“' + name + '”' : name;
  if (opened.existing) return (opened.revision == null ? quoted + ' is open already.' : 'Opened ' + quoted + ' from your songs: it was there already.');
  return 'Opened ' + quoted + '. It’s in your songs now.';
}
/** What a MIDI import says: the new song and its tempo, then what was left out. */
export function importedLine(made: MidiImported): string {
  const bpm = Math.round(made.bpm * 10) / 10;
  const lines = ['Imported “' + made.title + '” as a new song at ' + bpm + ' BPM' + (made.tempoChanges ? ' (its first tempo)' : '') + '.'];
  if (made.leftOut.length) lines.push('Left out: ' + made.leftOut.join(', ') + '.');
  return lines.join(' ');
}
const message = (error: unknown) => String((error as Error)?.message ?? error).replace(/^Error: /, '');

export interface SongFiles {
  /** Save the open song as a file (NOTE asks where). */
  save(): Promise<void>;
  /** Open a song file NOTE asks for. */
  open(): Promise<void>;
  /** Make a new song from a MIDI file NOTE asks for. */
  importMidi(): Promise<void>;
}

/** Connect song files (desktop): the save and the open, saying how each went with `say` (alert: a refusal or a
    failure), and the opening of files from Finder as they come. */
export function connectSongFiles(o: {songs: Songs; say(text: string, alert?: boolean): void}): SongFiles {
  const invoke = <T>(command: string, args: Record<string, unknown>) => {
    if (!tauri) return Promise.reject(Error('Song files are a desktop feature.'));
    return tauri.core.invoke<T>(command, {version: DESKTOP_BRIDGE_VERSION, ...args});
  };
  let saving = false, opening = false;
  async function save(): Promise<void> {
    if (saving) return;
    saving = true;
    try {
      const name = openSongName(o.songs);
      const saved = await invoke<SongFileSaved | null>('desktop_song_file_save', {name});
      if (saved) o.say(savedLine(saved, name), saved.leftOut.length > 0);
    } catch (error) { o.say(message(error), true); }
    finally { saving = false; }
  }
  async function open(source: SongFileSource): Promise<void> {
    if (opening) return;
    opening = true;
    try {
      const opened = await o.songs.openFrom(() => invoke<SongFileOpened | null>('desktop_song_file_open', {source}));
      if (opened) o.say([openedLine(opened), opened.notice || ''].filter(Boolean).join(' '));
    } catch (error) { o.say(message(error), true); }
    finally { opening = false; }
  }
  async function importMidi(): Promise<void> {
    if (opening) return;
    opening = true;
    try {
      const made = await o.songs.openFrom(() => invoke<MidiImported | null>('desktop_midi_import', {}));
      if (made) o.say(importedLine(made), made.leftOut.length > 0);
    } catch (error) { o.say(message(error), true); }
    finally { opening = false; }
  }
  // Files from Finder: one at a time, once the session runs, no song opens and nothing records (a file that comes
  // during a take waits for it to end).
  const ready = () => { const phase = desktopPhase(); return phase === 'ready' || phase === 'degraded'; };
  const take = () => {
    if (opening || !(snapshot.songs?.filesWaiting) || !ready() || o.songs.busy || o.songs.passing) return;
    void open('waiting');
  };
  subscribe(take);
  o.songs.onChange(take);
  registerSongFileOpener(() => { void open('choose'); });
  return {save, open: () => open('choose'), importMidi};
}
