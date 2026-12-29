/* The one persistence layer for the browser's small storage: every localStorage and sessionStorage key the app uses is
   in STORAGE_KEYS (name, storage, format version, decode/validate, default, who writes it), and is read and written
   only through here. The IndexedDB records (note-library.js) and the release cache (sw.js) keep their own code; they
   are listed in STORAGE_RECORDS so the storage map in docs/data.md is complete, and the library reports failed saves
   here (report()) so every storage failure reaches the same channel.

   - Reads never throw. A missing, unreadable or invalid value reads as the key's default; a renamed key falls back to
     its legacy names (read only, never removed).
   - A key with a mirror (the settings: vizi-light-v1, the previous release's key) also writes its value there, in the
     previous release's format, so a rollback reads the current settings. Its own text keeps the fingerprint of the copy
     written beside it; a mirror whose text no longer matches was written since by the previous release, and is newer:
     reads take it (origin 'legacy'), and main.ts writes it back under both keys.
   - Writes report failures (a full disk, storage turned off) through one channel: onError(fn) callbacks and the
     `note-storage-error` window event (events.ts). Nothing is swallowed silently.
   - Large values are coalesced: write() of a key with coalesceMs keeps the value and serializes it once per window,
     so a slider dragged through 60 values writes a few times, not 60. A read sees the pending value, and every
     pending write is flushed on pagehide and when the page is hidden, so nothing is lost on reload or close.

   A core file: imported (main.js imports it), never loaded by a script tag. Page scripts that run after main.js reach
   the instance every module imports; tests build their own with createStorage(). */
import {encodeSettings, encodeLegacySettings, legacyPrintOf, parseSettings, settingsSchemaVersion, type SavedSettings, type Settings} from './settings.js';
import {windowEvent, type StorageErrorDetail} from './events.js';

export type WebStorageKind = 'local' | 'session';
/** The part of the Web Storage API this layer uses. */
export interface WebStorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

/** One key: R is what a read gives, W what a write takes (the same except for the settings). */
export interface KeySpec<R, W = R> {
  readonly key: string;
  readonly kind: WebStorageKind;
  /** The format version of the value (the settings also carry theirs inside, as schemaVersion). */
  readonly version: number;
  /** What it holds and who writes it (docs/data.md's storage map is generated from these). */
  readonly holds: string;
  readonly writer: string;
  /** The value of a stored text, or undefined when it is not valid (the default is used). May throw (same). */
  decode(text: string): R | undefined;
  /** mirrorPrint: the fingerprint of the mirror's text written beside it (keys with a mirror). */
  encode(value: W, mirrorPrint?: string): string;
  /** The value when nothing valid is stored. */
  fallback(): R;
  /** Older names of this key, read in order while it holds nothing. Never removed. */
  readonly legacy?: readonly string[];
  /** The previous release's key, written beside this one in its format (encode), so a rollback reads the current value;
      print(text): the mirror fingerprint this key's text carries. */
  readonly mirror?: {readonly key: string; encode(value: W): string; print(text: string): string | null};
  /** Serialize at most once per this many ms (flushed on pagehide and when the page is hidden). */
  readonly coalesceMs?: number;
}

/** A raw text value ('1', '0', '0.420', an id): stored as is, null when absent. */
function text(spec: {key: string; kind?: WebStorageKind; version?: number; holds: string; writer: string}): KeySpec<string | null, string> {
  return {kind: 'local', version: 1, ...spec, decode: t => t, encode: v => String(v), fallback: () => null};
}
/** A list of ids, as a JSON array: none when it is not one, and anything in it that is not text left out. */
function idList(spec: {key: string; holds: string; writer: string}): KeySpec<string[]> {
  return {kind: 'local', version: 1, ...spec, encode: ids => JSON.stringify(ids), fallback: () => [],
    decode: t => { const v: unknown = JSON.parse(t); return Array.isArray(v) ? [...new Set(v.filter((id): id is string => typeof id === 'string'))] : undefined; }};
}
const isRecord = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);

interface TracksView { id: string; zoom: number; beat: number }
export const MAX_TRACKS_VIEWS = 64;

export interface MidiDeviceChoice { id?: unknown; name?: unknown; [key: string]: unknown }

export const STORAGE_KEYS = {
  settings: {
    key: 'note.settings', kind: 'local', get version() { return settingsSchemaVersion(); }, legacy: ['vizi-light-v1'], coalesceMs: 250,
    holds: 'All settings: voice, key, tempo, scene and per-scene looks (`worlds`), mix, with the `schemaVersion` they have ' +
      'been migrated to (settings.ts: numbered migrations; older saves carry one-time flags such as `cloudRhodesV1`). ' +
      '`metronomeOn` always loads off. The metronome and count-in share a saved `metronomeVolume` level (0–100%, default 25%). Until the first load of this release it was `vizi-light-v1`; ' +
      'every write also writes `vizi-light-v1` in the previous release\'s format (the settings as JSON), so a rollback reads ' +
      'the current settings, and `note.settings` keeps that copy\'s fingerprint (`legacyPrint`): a `vizi-light-v1` that ' +
      'no longer matches was written since by the previous release and is read instead.',
    mirror: {key: 'vizi-light-v1', encode: (s: Settings) => encodeLegacySettings(s), print: (t: string) => legacyPrintOf(t)},
    writer: '`src/core/main.ts` `saveSettings` → `NoteStore.commitSettings` (coalesced)',
    decode: (t: string) => parseSettings(t), encode: (s: Settings, print?: string) => encodeSettings(s, print), fallback: (): SavedSettings => ({}),
  } satisfies KeySpec<SavedSettings, Settings>,
  sceneLooks: {
    key: 'note.scene-looks.v1', kind: 'local', version: 1,
    holds: 'Last look chosen per scene, `{sceneId: lookId}`.', writer: '`src/ui/scene-shell.ts`',
    decode: (t: string) => { const v: unknown = JSON.parse(t); return isRecord(v) ? v : undefined; }, encode: (v: Record<string, unknown>) => JSON.stringify(v),
    fallback: (): Record<string, unknown> => ({}),
  } satisfies KeySpec<Record<string, unknown>>,
  firstNote: text({key: 'note.first-note.v1', holds: '`\'1\'` once the old first-note hint had been dismissed. No longer written: the scene has no first-run prompt. Read only: when set, the first-run guide does not start by itself.', writer: 'none (formerly `src/ui/scene-shell.ts`); read by `src/ui/first-run-guide.ts`'}),
  guide: text({key: 'note.guide.v2', holds: 'The first-run guide: `\'done\'` once it was finished or skipped (v2: the v1 guide could finish unseen under the loading cover, so everyone gets it once more) (it then never starts by itself; Help → Show the guide again still runs it).', writer: '`src/ui/first-run-guide.ts`'}),
  soundHint: text({key: 'note.web.sound-hint.v1', holds: 'The website\'s first-visit line (sound starts on the first key or click): `\'1\'` once it went because sound started (the web host\'s audio unlock reached running); it then does not show again. Without storage it shows on each visit.', writer: '`src/ui/web-about.ts` (`soundStartHint`, the website only)'}),
  midiDevice: {
    key: 'note.midi-device.v1', kind: 'local', version: 1,
    holds: 'The chosen MIDI input, `{id, name}`, desktop channel filter and `enabled: false` after a desktop disconnect.', writer: '`src/desktop/midi.ts`, `src/input/midi.ts`',
    decode: (t: string) => { const v: unknown = JSON.parse(t); return isRecord(v) ? v as MidiDeviceChoice : null; },
    encode: (v: MidiDeviceChoice | null) => JSON.stringify(v), fallback: (): MidiDeviceChoice | null => null,
  } satisfies KeySpec<MidiDeviceChoice | null>,
  tracksOpen: text({key: 'note.tracks-open.v1', holds: 'The Tracks band open (`\'1\'`) or closed (`\'0\'`).', writer: '`src/ui/transport-ui.ts`'}),
  tracksLoop: text({key: 'note.tracks-loop.v1', holds: 'Loop playback on (`\'1\'`, the default) or off (`\'0\'`).', writer: '`src/record/looper-host.ts` (the website\'s looper; the desktop engine keeps its own loop)'}),
  tracksSplit: text({key: 'note.tracks-split.v1', holds: 'Where the Tracks band divides the two lanes, 0–1 (`\'0.500\'`).', writer: '`src/ui/transport-ui.ts`'}),
  tracksHeight: text({key: 'note.tracks-height.v1', holds: 'The Tracks band\'s height as the player dragged it on its top edge, in CSS px (`\'364\'`); the band shows it held to what the window allows now (ruler, one lane and the Drums lane at least; the scene or a docked panel keeps its least). Absent: the automatic height (a double-click on the edge goes back to it).', writer: '`src/ui/tracks-height.ts` (made by `src/ui/transport-ui.ts`)'}),
  tracksFollow: text({key: 'note.tracks-follow.v1', holds: 'The timeline follows the playhead (`\'1\'`, the default) or not (`\'0\'`).', writer: '`src/ui/transport-ui.ts`'}),
  tracksViews: {
    key: 'note.tracks-views.v1', kind: 'local', version: 1, coalesceMs: 250,
    holds: 'Manual zoom and leftmost beat for up to 64 recent Library songs, by ID.', writer: '`src/desktop/songs.ts`',
    decode: (t: string) => {
      const rows: unknown = JSON.parse(t);
      if (!Array.isArray(rows)) return undefined;
      const views: TracksView[] = [];
      for (const row of rows.slice(0, MAX_TRACKS_VIEWS)) {
        if (!isRecord(row)) continue;
        const {id, zoom, beat} = row;
        if (typeof id === 'string' && id && typeof zoom === 'number' && zoom > 0 && Number.isFinite(zoom) &&
            typeof beat === 'number' && beat >= 0 && Number.isFinite(beat)) views.push({id, zoom, beat});
      }
      return views;
    },
    encode: (views: TracksView[]) => JSON.stringify(views), fallback: (): TracksView[] => [],
  } satisfies KeySpec<TracksView[]>,
  tracksSnap: text({key: 'note.tracks-snap.v1', holds: 'Dragged notes and parts snap to the grid (`\'1\'`, the default) or land freely (`\'0\'`); one editor preference for every song.', writer: '`src/ui/transport-ui.ts`'}),
  tracksGrid: text({key: 'note.tracks-grid.v1', holds: 'The snap grid chosen over the zoom\'s own, in beats (a triplet grid; `0` or nothing: the zoom\'s); one editor preference for every song.', writer: '`src/ui/transport-ui.ts`'}),
  sidePanel: text({key: 'note.side-panel.v1', holds: 'Where the side panels showed last, as JSON `{docked, floating}` (docked: the docked panel\'s id, such as `\'drums\'`, or null; floating: the ids of the panels in windows of their own), or `\'\'` when none showed. The older `{kind: \'docked\' | \'floating\', panel}` is still read.', writer: '`src/ui/side-panel.ts` (the main window\'s host)'}),
  sidePanelPages: text({key: 'note.side-panel-pages.v1', holds: 'Each side panel\'s page as JSON `{[panel]: page}` (such as `{settings: \'midi\'}`), so a panel opens where it was; shared by the main window and a floating panel window.', writer: '`src/ui/side-panel.ts` (the page selector in a panel\'s head, either window)'}),
  sidePanelWidth: text({key: 'note.side-panel-width.v1', holds: 'The docked side panel\'s share of the frame\'s inner width, 0–1 (`\'0.4600\'`), set by dragging its divider.', writer: '`src/ui/side-panel.ts`'}),
  sidePanelWindow: text({key: 'note.side-panel-window.v1', holds: 'Each floating panel window\'s last bounds as JSON, `{panel: {x, y, width, height}}` (logical px), so it pops out where it was.', writer: '`src/ui/side-panel.ts` (the main window\'s host, from the native side\'s report)'}),
  exportFormat: text({key: 'note.export-format.v1', holds: 'The audio format a song was last exported in: `\'wav\'` (the default), `\'aiff\'`, `\'flac\'`, `\'m4a\'` or `\'mp3\'`; Library → Songs → Export… puts focus on it, and File → Export audio… (⇧⌘E) and the Tracks band\'s ⋯ export in it.', writer: '`src/desktop/export.ts` (`rememberAudioFormat`, from the Library\'s Export Menu in `src/ui/panels/library-panel.ts` and Settings → Export)'}),
  exportWavDepth: text({key: 'note.export-wav-depth.v1', holds: 'A WAV or stems export\'s sample format: `\'24\'` (24-bit, the default) or `\'32f\'` (32-bit float, no dither).', writer: '`src/ui/panels/settings-panel.ts` (Settings → Export); read by `src/desktop/export.ts` (`exportSong`)'}),
  exportRate: text({key: 'note.export-rate.v1', holds: 'The sample rate every export renders at: `\'device\'` (the default: the output device\'s rate), `\'44100\'`, `\'48000\'` or `\'96000\'`; M4A and MP3 files stop at 48 kHz.', writer: '`src/ui/panels/settings-panel.ts` (Settings → Export); read by `src/desktop/export.ts` (`exportSong`)'}),
  exportFinish: text({key: 'note.export-finish.v1', holds: 'How audio and video exports are mastered: `\'asis\'` (the default), `\'warm\'` or `\'loud\'`.', writer: '`src/desktop/export.ts` (`rememberFinish`): the Library\'s Finish menu and the Export window\'s Listen keys'}),
  exportFilm: text({key: 'note.export-film.v1', holds: 'A video export\'s picture, last chosen: `\'1080/30\'` (the default), `\'1080/60\'`, `\'720/30\'` or `\'720/60\'` (height / frames a second).', writer: '`src/ui/video-options.ts` (Export video…\'s options step); read by `src/desktop/export.ts` (`exportSong`)'}),
  outputBuffer: text({key: 'note.output-buffer.v1', holds: 'The Buffer step last chosen in Settings → Audio, as its size at 48 kHz: `\'128\'`, `\'256\'` (the default), `\'512\'` or `\'1024\'` (higher rates scale it to the same milliseconds); NOTE asks for it again once on the next start. Anything else reads as 256.', writer: '`src/desktop/output-choice.ts` (the main window, whenever the engine\'s Buffer step changes: Settings → Audio)'}),
  inputDevice: text({key: 'note.input-device.v1', holds: 'The audio input last chosen for audio tracks, as its device id (`\'\'`: the system default), so NOTE chooses it again once on the next start, before the kept input setup (note.audio-inputs.v1) is applied to it. One that is not connected is let go quietly: NOTE stays on the system default and the choice is kept for when it is back.', writer: '`src/desktop/input-choice.ts` (the main window, whenever the engine\'s selected input changes: Settings → Audio or the track\'s input sheet)'}),
  audioInputs: text({key: 'note.audio-inputs.v1', holds: 'Each audio track\'s input setup, kept across launches as JSON `{trimMs, tracks: [{firstChannel, source, gainDb}]}`: the latency trim (ms, −50 to 50; one for every track, as the engine has it), and per track the input pair by its first channel (0-based) with the side it takes (`\'mono1\'`, `\'mono2\'` or `\'stereo\'`), and the input gain (dB, −24 to 24). Each field that is missing or out of range reads as its default (0, Mono 1 of inputs 1–2, 0 dB); a pair the input device no longer has is not restored. Monitor is never kept: it starts off at every launch.', writer: '`src/desktop/input-choice.ts` (the main window, whenever the engine\'s values change: the track\'s input sheet)'}),
  outputDevice: text({key: 'note.output-device.v1', holds: 'The audio output last chosen, as its device id (`\'\'`: the system default), so NOTE chooses it again once on the next start (quietly kept on the default when it is unplugged).', writer: '`src/desktop/output-choice.ts` (the main window, whenever the engine\'s selected output changes: Settings → Audio or the native chooser)'}),
  drumsQuantize: text({key: 'note.drums-quantize.v1', holds: 'The drum panel\'s record quantize for live pad hits: `\'off\'`, `\'sixteenth\'` (the default), `\'thirtySecond\'` or `\'triplet\'`; shared by the docked panel and its floating window.', writer: '`src/ui/drum-machine.ts`'}),
  panelTransport: text({key: 'note.panel-transport.v1', holds: 'The last transport key pressed in a floating panel window, as JSON `{name: \'playStop\' | \'record\', at}`: the main window, which owns the transport, hears it (a storage event) and runs it as its own Space or ⌘R.', writer: '`src/panel-app.ts`'}),
  midiMappings: text({key: 'note.midi-mappings.v1', holds: 'Per-input MIDI controller assignments and factory control preference.', writer: 'Desktop MIDI Learn'}),
  soundPresets: text({key: 'note.sound-presets.v1', holds: 'Three local Sound presets per instrument, each with its pad and knob positions.', writer: 'Desktop Sound panel'}),
  soundFolders: text({key: 'note.sound-folders.v1', holds: 'The Sound panel\'s instrument folders that are closed, as JSON `{system?: true, custom?: true, builder?: true}` (`\'\'` or absent: all open).', writer: '`src/ui/panels/sound-panel.ts`'}),
  visualFavorites: idList({key: 'note.visual-favorites.v1', holds: 'The favorite visuals\' ids, in the order they were added (`["prism", "pool"]`). An id this version does not know is not shown and stays.', writer: '`src/ui/scene-shell.ts`'}),
  visualFolders: idList({key: 'note.visual-folders.v1', holds: 'The Visual panel\'s folders that are closed, of `"favorites"` and `"system"` (absent: both open).', writer: '`src/ui/panels/visual-panel.ts`'}),
  keysTarget: text({key: 'note.keys-target.v1', holds: 'What the computer keys play: `\'instrument\'` (the default: the armed track\'s instrument) or `\'drums\'` (the drum pads), the one value behind every "Keys play" switch; shared by the main window and a floating panel window (each hears the other\'s change as a storage event).', writer: '`src/input/keys-target.ts` (the switch, ⌘K, and the drum panel opening and closing)'}),
  keysInstrument: text({key: 'note.keys-instrument.v1', holds: 'The name of the instrument the keys play when they play the instrument (`\'Electric piano\'`), so a floating panel window\'s "Keys play" switch names it.', writer: '`src/ui/drums-panel.ts` (the main window, from its readout)'}),
  panelBridge: text({key: 'note.panel-bridge.v1', holds: 'What the main window publishes for a panel popped out into its own window, as JSON `{[bridge]: state}` (the Mixer\'s strips: `{mixer: {values, muted, soloed, instruments}}`): the window shows it and follows it (a storage event).', writer: '`src/ui/panel-bridge.ts` (the main window\'s serveBridge)'}),
  panelAsk: text({key: 'note.panel-ask.v1', holds: 'The last action a popped-out panel\'s window asked of the main window, as JSON `{bridge, action, args, id}` (a fader moved: `{bridge: \'mixer\', action: \'set\', args: [\'track0\', {level: -3}]}`): the main window runs it on its own objects (a storage event).', writer: '`src/ui/panel-bridge.ts` (a panel window\'s bridgeClient)'}),
  songsUndo: text({key: 'note.songs-undo.v1', holds: 'The deleted song while it can be brought back (until the next deletion or until NOTE quits), as JSON `{label, id, wasOpen, opened, revision}` (`\'\'`: it is back), so ⌘Z or Undo in any window (the main window, the popped-out Library) undoes a song deleted in another.', writer: '`src/desktop/songs.ts` (each window, as a song is deleted or comes back; each hears the others\' as a storage event)'}),
  panelKeys: text({key: 'note.panel-keys.v1', holds: 'The last instrument key pressed or released in a floating panel window while the keys play the instrument, as JSON `{type: \'keydown\' | \'keyup\', key, code, shift, at}`: the main window, which owns the instrument, hears it (a storage event) and plays it as its own key.', writer: '`src/input/keys-target.ts` (the floating window\'s forwarder)'}),
  sceneAccent: text({key: 'note.scene-accent.v1', holds: 'The scene\'s accent color (`#rrggbb`), so a floating panel window, which has no scene, lights its selection dots in the same color.', writer: '`src/ui/scene-shell.ts`'}),
  panelDeal: text({key: 'note.panel-deal.v1', holds: 'The main window\'s color deal id (`\'sunny\'`), so a floating panel window wears the same inks instead of dealing its own.', writer: '`src/ui/note-deal.ts` (`NoteDeal.share()`, which `src/app.ts` calls in the main window as it loads); read by `src/panel-app.ts`'}),
  caseColor: text({key: 'note.case.v1', holds: 'The color of the instrument\'s case: `\'white\'`, `\'yellow\'`, `\'orange\'`, `\'red\'`, `\'pink\'`, `\'blue\'` or `\'green\'`. Absent or anything else: `\'black\'` (the default). The desktop app only.', writer: '`src/ui/look.ts` (Settings → Look); every window follows it (a storage event), and `src/core/case.ts` puts it on the page before the first paint'}),
  caseShade: text({key: 'note.case-shade.v1', holds: 'How a colored case is worn: `\'light\'`, the panels in the color\'s pale paper; absent or anything else `\'dark\'` (the default), black panels and a black Tracks band. Kept, and without effect, while the case is black. The desktop app only.', writer: '`src/ui/look.ts` (Settings → Look), as `caseColor`'}),
  skillWindow: text({key: 'note.skill-window.v1', holds: 'The skill a skill\'s own window shows, by its name (`\'drums-from-a-song\'`): Settings → Skills → Open writes it before opening the window, and an open window follows it (a storage event).', writer: '`src/desktop/skills.ts` (`skillWindow.open`, from Settings → Skills and the add pop-up); read by `src/ui/skill-window.ts`'}),
  skillsChanged: text({key: 'note.skills-changed.v1', holds: 'The last change to the skills made in another window, as JSON `{at, chosen}` (`chosen`: the skill to choose, or null): Settings → Skills reads its list again (a storage event).', writer: '`src/desktop/skills.ts` (`skillsChanged`, from a skill\'s window and the add pop-up)'}),
  updateChecks: text({key: 'note.update-checks.v1', holds: 'Settings → General → Updates, "Check for updates": `\'0\'` off; absent or anything else on (the default). Only a release build checks (src-tauri/src/settings.rs `release_build`).', writer: '`src/ui/update-notice.ts` (`setUpdateChecks`, from Settings → General); read by the main window\'s notice (each window hears the other\'s change as a storage event)'}),
  updateDownloads: text({key: 'note.update-downloads.v1', holds: 'Settings → General → Updates, "Download updates": `\'0\'` off; absent or anything else on (the default). Read only while checks are on: whether NOTE brings a new release onto this Mac by itself.', writer: '`src/ui/update-notice.ts` (`setUpdateDownloads`, from Settings → General)'}),
  update: text({key: 'note.update.v1', holds: 'The update check\'s memory, as JSON `{checkedAt, latest, dismissed}`: when NOTE last asked for the newest version (ms since 1970; after every launch, then every four hours), the version the file named then, and the version whose notice was dismissed (its notice never shows again; a newer one does). Unreadable: none (the next check is then due).', writer: '`src/ui/update-notice.ts` (the main window; rules in `src/desktop/update-check.ts`)'}),
  displayDeal: text({key: 'note.display-deal.v1', kind: 'session', holds: 'This tab\'s Display color deal id, so the next load deals a different one.', writer: '`src/ui/note-deal.ts`'}),
  signalMix: text({key: 'note.signal.mix.v2', version: 2, holds: 'Signal\'s shot order and position, `{version: 2, order, cursor}` (validated by `playlist.js`).', writer: '`scenes/signal/playlist.js`'}),
} as const;

export type StorageKeyId = keyof typeof STORAGE_KEYS;
type SpecOf<K extends StorageKeyId> = (typeof STORAGE_KEYS)[K];
export type ReadValue<K extends StorageKeyId> = ReturnType<SpecOf<K>['fallback']>;
export type WriteValue<K extends StorageKeyId> = Parameters<SpecOf<K>['encode']>[0];

/** Storage outside Web Storage, for the map and the error channel. */
export const STORAGE_RECORDS = {
  setups: {where: 'IndexedDB `note-library` v1', key: '`setups`', holds: '`{id, name, updatedAt, snapshot}`; `snapshot` is the instrument’s `captureSetup()`: `{version:1, muted, settings, loop}` (an older one may also hold an `accompaniment`, ignored on restore).', writer: 'none since the website has no Setups page; saved setups stay in the browser untouched, and `NoteLibrary.saveSetup` / `listSetups` / `deleteSetup` remain'},
  takes: {where: 'IndexedDB `note-library` v1', key: '`takes`', holds: 'Take records, schema 2 (below).', writer: '`NoteLibrary.saveTake` / `updateTake`'},
  media: {where: 'IndexedDB `note-library` v1', key: '`media`', holds: '`{id, media: Blob, pcm: {l, r, rate}}` per take, same id as its record.', writer: '`NoteLibrary.saveTake`'},
  loop: {where: 'IndexedDB `note-library` v1', key: '`media` `note:current-loop`', holds: 'The current phrase loop under the reserved id, as `{id, loop}`. A failed save is reported here and says so on the Tracks band.', writer: '`NoteLooper.persist` (`src/record/looper-host.ts`) via `NoteLibrary.saveLoop`'},
  shell: {where: 'Cache Storage', key: '`note-shell-<release>`', holds: 'The service worker\'s per-release cache (see Releases).', writer: '`sw.js`'},
} as const;
export type StorageRecordId = keyof typeof STORAGE_RECORDS;

export type StorageFailure = StorageErrorDetail & {error: unknown};
export interface ReportInput {
  id: string;
  key?: string;
  kind?: StorageErrorDetail['kind'];
  operation?: StorageErrorDetail['operation'];
  error: unknown;
}

/** Whether an error is the browser saying storage is full (Web Storage and IndexedDB, every engine's spelling). */
export function isQuotaError(error: unknown): boolean {
  if (!error || typeof error !== 'object') return false;
  const e = error as {name?: unknown; code?: unknown; inner?: unknown};
  return e.name === 'QuotaExceededError' || e.name === 'NS_ERROR_DOM_QUOTA_REACHED' || e.code === 22 || e.code === 1014;
}

export interface StorageOptions {
  /** The backends, looked up on each use (reading window.localStorage itself can throw). */
  local?: () => WebStorageLike | null | undefined;
  session?: () => WebStorageLike | null | undefined;
  /** Where note-storage-error is dispatched (the window), if anywhere. */
  events?: {dispatchEvent(event: Event): boolean} | null;
  /** Attach the flushes on pagehide / hidden to these (window, document). */
  lifecycle?: {window: EventTarget; document: Document} | null;
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (handle: unknown) => void;
  /** Write coalesced keys at once too (tests that read the backend straight after a write). */
  immediate?: boolean;
  /** Told once per key and operation that fails (console.warn in the app). */
  warn?: ((message: string) => void) | null;
}

export interface NoteStorageApi {
  readonly keys: typeof STORAGE_KEYS;
  readonly records: typeof STORAGE_RECORDS;
  /** The stored text of a key (a pending write's, else the key's, else a legacy key's), or null. Never throws. */
  readText(id: StorageKeyId): string | null;
  /** The decoded value, or the key's default when nothing valid is stored. Never throws. */
  read<K extends StorageKeyId>(id: K): ReadValue<K>;
  /** Where the last read of a key found its value: 'current' (its own key), 'legacy' (an older name), or null. */
  origin(id: StorageKeyId): 'current' | 'legacy' | null;
  /** Store a value. Coalesced keys keep it and serialize later unless `now`. Resolves false when the write failed
      (reported through onError and the event); a coalesced write answers true and reports when it lands. */
  write<K extends StorageKeyId>(id: K, value: WriteValue<K>, options?: {now?: boolean}): boolean;
  remove(id: StorageKeyId): boolean;
  /** Write every pending coalesced value now. */
  flush(): void;
  /** Whether a coalesced write is waiting. */
  pending(id?: StorageKeyId): boolean;
  /** Report a failure from storage this layer does not own (an IndexedDB save). Returns the failure. */
  report(input: ReportInput): StorageFailure;
  /** Called with every failure; returns the unsubscribe. */
  onError(fn: (failure: StorageFailure) => void): () => void;
  /** The most recent failures (at most 20), oldest first. */
  failures(): readonly StorageFailure[];
  /** A Web Storage–shaped view of one key, for code written against getItem/setItem (Signal's playlist). */
  webStorage(id: StorageKeyId): WebStorageLike;
}

/** A text's fingerprint (FNV-1a over its UTF-16 units, with its length): enough to tell one write from another. */
export function fingerprint(text: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) { h ^= text.charCodeAt(i); h = Math.imul(h, 0x01000193) >>> 0; }
  return text.length.toString(36) + '-' + h.toString(16).padStart(8, '0');
}

function describe(error: unknown): {name: string; message: string} {
  const e = error as {name?: unknown; message?: unknown} | null;
  const name = e && typeof e === 'object' && typeof e.name === 'string' ? e.name : 'Error';
  const message = e && typeof e === 'object' && typeof e.message === 'string' ? e.message : String(error);
  return {name, message: message.slice(0, 300)};
}

export function createStorage(options: StorageOptions = {}): NoteStorageApi {
  const setTimer = options.setTimer || ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const clearTimer = options.clearTimer || ((handle: unknown) => clearTimeout(handle as ReturnType<typeof setTimeout>));
  const backends: Record<WebStorageKind, () => WebStorageLike | null | undefined> = {
    local: options.local || (() => null), session: options.session || (() => null),
  };
  const pendingValues = new Map<StorageKeyId, unknown>(), timers = new Map<StorageKeyId, unknown>();
  const origins = new Map<StorageKeyId, 'current' | 'legacy' | null>();
  const listeners = new Set<(failure: StorageFailure) => void>(), recent: StorageFailure[] = [], warned = new Set<string>();
  const spec = (id: StorageKeyId) => STORAGE_KEYS[id] as KeySpec<unknown, unknown>;
  const backend = (kind: WebStorageKind): WebStorageLike | null => { try { return backends[kind]() || null; } catch (_) { return null; } };

  function report(input: ReportInput): StorageFailure {
    const known = (STORAGE_KEYS as Record<string, KeySpec<unknown, unknown> | undefined>)[input.id];
    const {name, message} = describe(input.error);
    const failure: StorageFailure = {
      id: input.id, key: input.key || known?.key || input.id, kind: input.kind || known?.kind || 'local',
      operation: input.operation || 'write', quota: isQuotaError(input.error), name, message, error: input.error,
    };
    recent.push(failure); if (recent.length > 20) recent.shift();
    const once = failure.id + ':' + failure.operation;
    if (options.warn && !warned.has(once)) { warned.add(once); try { options.warn('NOTE could not ' + failure.operation + ' ' + failure.key + ': ' + name + (message ? ' (' + message + ')' : '')); } catch (_) {} }
    for (const fn of [...listeners]) { try { fn(failure); } catch (error) { setTimer(() => { throw error; }, 0); } }
    if (options.events) {
      const {error: _error, ...detail} = failure;
      try { options.events.dispatchEvent(windowEvent('note-storage-error', detail)); } catch (_) {}
    }
    return failure;
  }

  function readText(id: StorageKeyId): string | null {
    const s = spec(id);
    if (pendingValues.has(id)) { try { origins.set(id, 'current'); return s.encode(pendingValues.get(id)); } catch (_) { /* read what is stored */ } }
    const store = backend(s.kind);
    origins.set(id, null);
    if (!store) return null;
    try {
      const own = store.getItem(s.key);
      if (own !== null) {
        // The mirror changed since this key last wrote it beside: the previous release wrote it, and it is newer.
        const mirror = s.mirror ? store.getItem(s.mirror.key) : null, print = mirror !== null ? s.mirror!.print(own) : null;
        if (mirror !== null && print && print !== fingerprint(mirror)) { origins.set(id, 'legacy'); return mirror; }
        origins.set(id, 'current'); return own;
      }
      for (const old of s.legacy || []) {
        const value = store.getItem(old);
        if (value !== null) { origins.set(id, 'legacy'); return value; }
      }
    } catch (error) { report({id, operation: 'read', error}); }
    return null;
  }
  function read<K extends StorageKeyId>(id: K): ReadValue<K> {
    const s = spec(id), stored = readText(id);
    if (stored !== null) {
      try { const value = s.decode(stored); if (value !== undefined) return value as ReadValue<K>; } catch (_) { /* invalid: the default */ }
    }
    return s.fallback() as ReadValue<K>;
  }
  function commit(id: StorageKeyId, value: unknown): boolean {
    const s = spec(id), store = backend(s.kind);
    if (!store) return false;
    // The mirror first, then this key with the fingerprint of what the mirror holds now (written or not), so a failed
    // mirror write is never mistaken for the previous release's. One failure is reported per write: this key's, else
    // the mirror's.
    let print: string | undefined, mirrorError: unknown = null;
    if (s.mirror) {
      try { store.setItem(s.mirror.key, s.mirror.encode(value)); } catch (error) { mirrorError = error || new Error('write failed'); }
      try { const held = store.getItem(s.mirror.key); if (held !== null) print = fingerprint(held); } catch (_) {}
    }
    try { store.setItem(s.key, s.encode(value, print)); } catch (error) { report({id, operation: 'write', error}); return false; }
    if (mirrorError) report({id, key: s.mirror!.key, operation: 'write', error: mirrorError});
    return true;
  }
  function flushOne(id: StorageKeyId): boolean {
    if (timers.has(id)) { clearTimer(timers.get(id)); timers.delete(id); }
    if (!pendingValues.has(id)) return true;
    const value = pendingValues.get(id); pendingValues.delete(id);
    return commit(id, value);
  }
  function write<K extends StorageKeyId>(id: K, value: WriteValue<K>, {now = false}: {now?: boolean} = {}): boolean {
    const s = spec(id);
    if (s.coalesceMs && !now && !options.immediate) {
      pendingValues.set(id, value);
      if (!timers.has(id)) {
        const handle = setTimer(() => { timers.delete(id); flushOne(id); }, s.coalesceMs);
        if (pendingValues.has(id)) timers.set(id, handle); // a timer that ran at once has written it already
      }
      return true;
    }
    pendingValues.delete(id);
    if (timers.has(id)) { clearTimer(timers.get(id)); timers.delete(id); }
    return commit(id, value);
  }
  function remove(id: StorageKeyId): boolean {
    const s = spec(id), store = backend(s.kind);
    pendingValues.delete(id); if (timers.has(id)) { clearTimer(timers.get(id)); timers.delete(id); }
    if (!store) return false;
    try { store.removeItem(s.key); return true; } catch (error) { report({id, operation: 'remove', error}); return false; }
  }
  function flush(): void { for (const id of [...pendingValues.keys()]) flushOne(id); }

  const api: NoteStorageApi = {
    keys: STORAGE_KEYS, records: STORAGE_RECORDS, readText, read, write, remove, flush, report,
    origin: id => origins.get(id) ?? null,
    pending: id => id ? pendingValues.has(id) : pendingValues.size > 0,
    onError(fn) { listeners.add(fn); return () => { listeners.delete(fn); }; },
    failures: () => recent.slice(),
    webStorage: id => ({
      getItem: () => readText(id),
      setItem: (_key, value) => { write(id, value as never); },
      removeItem: () => { remove(id); },
    }),
  };
  if (options.lifecycle) {
    const {window: win, document: doc} = options.lifecycle;
    win.addEventListener('pagehide', flush);
    doc.addEventListener('visibilitychange', () => { if (doc.visibilityState === 'hidden') flush(); });
  }
  return api;
}


/** The page's storage (window.localStorage / sessionStorage). In Node (tests) it has no backend until given one. */
export const NoteStorage: NoteStorageApi = typeof window !== 'undefined' && typeof document !== 'undefined'
  ? createStorage({
    local: () => window.localStorage, session: () => window.sessionStorage, events: window,
    lifecycle: {window, document}, warn: message => console.warn(message),
  })
  : createStorage();
