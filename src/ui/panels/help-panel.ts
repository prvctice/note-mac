/* Help: a calm reference in the kit shell, popping out like any panel where the host has
   windows. In the app it opens from Help → NOTE help and Help → Keyboard shortcuts in the menu bar (src/ui/menu-actions.ts)
   and Home's Help key; on the web from the "NOTE on the web" plate's Help key (src/ui/web-about.ts); on both from the
   Tracks band's Song Menu → Keyboard shortcuts. What it says follows the host's capabilities (guide, shortcutGroups):
   one text, nothing the host lacks.
     Playing             a short guide to the app as it is: the keys, the scene, the rail and its Display, the panels,
                         recording and the loop; the credits (the Sound panel's #sound-credits) at its foot.
     Keyboard shortcuts  every key NOTE answers to (src/ui/shortcuts.ts, the band's own table and the rest), grouped:
                         Transport, Tracks, Drums, Panels, Menus; each key printed on a small key face, what it does
                         beside it.
   On the web, Performance offers a lighter picture and local audio diagnostics. Otherwise it has no display (it reads nothing out) and no controls but its pages and First steps' one key,
   "Show the guide again", which runs the first-run guide from step 1 (src/ui/first-run-guide.ts, through src/ui/guide-replay.ts). */
import type {SidePanel, PanelContext} from '../side-panel.js';
import {webPerformanceReport, desktopTutorials} from '../../desktop/client.js';
import {performanceEnabled, setPerformanceMode, pictureQuality} from '../../core/scene-quality.js';
import {h, section, keycap, key, latch} from '../kit.js';
import {replayGuide} from '../guide-replay.js';
import {shortcutGroups, printKeys, type Shortcut} from '../shortcuts.js';
import {desktopCapabilities} from '../../desktop/capabilities.js';

declare module '../side-panel.js' {
  interface SidePanelIds { help: true }
}

export const HELP_PAGES = [{id: 'playing', title: 'Playing'}, {id: 'shortcuts', title: 'Keyboard shortcuts'}] as const;

/** What the guide reads of its host (src/desktop/capabilities.ts: the desktop app has all of it; the web host lacks the
    Library, Settings, windows, your own drum sounds and kept songs). */
type GuideHost = Readonly<Record<'mixer' | 'tracks' | 'files' | 'drumKits' | 'popOut' | 'audioSettings' | 'desktopApp' | 'songs' | 'songFiles' | 'exportMidi' | 'chords', boolean>>;
const list = (items: readonly string[]): string => items.length < 2 ? items.join('') : items.slice(0, -1).join(', ') + ' and ' + items[items.length - 1];

/** The guide: a heading and a few plain sentences each, saying only what this host has. */
export function guide(c: GuideHost): [string, string[]][] {
  const doors = [c.tracks && 'Recall', c.mixer && 'the Mixer', c.tracks && 'Tracks', c.files && 'Library', c.drumKits && 'the drums'].filter((d): d is string => !!d);
  const panels = ['Sound', 'Play', c.mixer && 'the Mixer', c.files && 'the Library', c.drumKits && 'the drums'].filter((d): d is string => !!d);
  const beside = list([...panels, 'Help']) + ' open beside the scene, never over it' + (c.popOut ? ', and each can pop out into a window of its own' : '');
  return [
    ['The keys', ['The letters on your computer keyboard play notes: A S D F G H J K L ; \' are the white keys, W E T Y U O P the black ones. Z and X move the keyboard an octave down and up.',
      c.audioSettings ? 'A MIDI keyboard plays the same instrument once it is connected in Settings → MIDI.'
        : 'A MIDI keyboard plays the same instrument in a browser that has MIDI, such as Chrome or Edge (the browser may ask first).']],
    ...(c.desktopApp ? [['Add an instrument', ['In Sound, choose Custom → New instrument… to load a .noteinstrument file or make an instrument from a WAV, AIFF or FLAC recording. You can also drop a file on the window.']] as [string, string[]]] : []),
    ['The scene', ['The picture above the keys answers what you play. The Display on the rail names the scene and the sound; press either to change it.']],
    ['The rail', ['The Display also reads the time, the tempo and the key. Beside it are the click, record, play and the loop' + (doors.length ? ', then ' + list(doors) : '') + '.']],
    ['Panels', [list(panels) + ' open from the rail. ' + beside + (c.audioSettings ? '; Settings opens in a window of its own.' : '.')]],
    ...(c.chords ? [['Chords', ['Press a chord key at the left end of the keyboard, such as Maj or Min, and play its root. Or set Mode to Chords in Play, and each key plays a chord in the song’s key.',
      'Edit, beside the chord keys, opens Chords: strum, arpeggiate or play a pattern, or keep a chord on with Latch.' + (c.desktopApp ? ' Bass adds a line that follows the chords: Root, Fifth or Walking. When you record, it goes on a track of its own.' : '')]] as [string, string[]]] : []),
    ...(c.drumKits ? [['Drums', ['Drums (⌘B) is a step sequencer: click steps on a row, then press Play. Each row is a pad of the kit; its name chooses it, and its sound shows under the grid.',
      ...(c.desktopApp ? ['Your own sounds: drag a WAV, AIFF or FLAC file from Finder onto a row, or choose Load a sound… for it. Use the kit’s sound puts the pad back. Save kit as… in the kit’s Menu keeps the pads as a kit of yours; right-click one of your kits to rename or delete it.'] : [])]] as [string, string[]]] : []),
    ...(c.tracks ? [['Recording', ['Record (⌘R) records on the armed track; Space plays and stops. Tracks shows what you recorded: drag parts to move them, and split or trim them.',
      'With Loop on, Record repeats the range marked at the top of the Tracks ruler. Click that bar to turn Loop on or off. Drag across the ruler to change the range. Keep recording to try another pass. Each pass you play becomes a separate take. After recording, click the part’s numbered badge (for example, 2/2) to choose which take plays. You can also choose a take from the track’s ⋯ menu. The count-in clicks before a recording starts.',
      ...(c.desktopApp ? ['Knob, pad and wheel moves are recorded with the take. Turn a knob while it plays to take over from them. Clear movement, in the track’s ⋯ menu, removes them from the selected part.'] : [])]] as [string, string[]]] : []),
    ...(c.tracks ? [['Undo', ['⌘Z takes back the last change: a recording, an edit, an instrument or its sound, the Mixer, the tempo or Clear all. ⇧⌘Z brings it back. A drag is one step. Opening another song starts a new history.']] as [string, string[]]] : []),
    ...(c.desktopApp && c.tracks ? [['Audio files', ['Drag WAV, AIFF, FLAC, MP3 or M4A files from Finder onto a track, or choose Import audio file… from the ⋯ menu at the right of Tracks.',
      'Recordings and files follow the song’s tempo with their pitch kept, from about 25% slower to 33% faster. To keep a part at its own speed, select it and turn off Follow tempo in its track’s ⋯ menu.']] as [string, string[]]] : []),
    ...(c.tracks ? [['Recall', [
      'Played something you liked before pressing Record? Click the Recall clock beside Mixer or press ' + (c.desktopApp ? '⇧⌘R' : 'Shift+Enter') + '. Choose 15 seconds, 1 minute or 3 minutes. Drag across the notes to select a passage, or adjust its ends.' + (c.desktopApp ? ' Recall starts with the last instrument you played. Select one sound at a time.' : ' Listen with your current instrument.'),
      'Keep puts editable notes on an empty track. ' + (c.desktopApp ? 'When all six tracks are occupied, a matching track can offer Keep as take. Pick that take in Tracks to hear it. ' : '') + '⌘Z undoes it. Save MIDI… works even when all tracks are full.',
      'NOTE remembers recent notes in memory while you play outside Record. It captures no microphone audio. Forget clears that history, as does opening another song or ' + (c.desktopApp ? 'quitting NOTE.' : 'reloading the page.')
    ]] as [string, string[]]] : []),
    ...(c.desktopApp ? [
      ['Universal folder', ['Choose File → Export universal folder… for Ableton Live, Logic Pro or Reason. Read info.txt for the tempo and import steps. Place the WAV files from “As heard” on separate tracks at bar 1. Use the MIDI folder to edit individual parts and Mix.wav to compare the result.']] as [string, string[]],
      ['Editable projects', ['File → Export DAWproject… saves a DAWproject file for compatible recording software. The rendered tracks play when the project opens. To hear your note edits, mute the matching audio, assign an instrument to the notes track and unmute it. The stereo mix is muted for reference.']] as [string, string[]]] : []),
    ...(!c.songs && c.songFiles ? [['Your song', ['In Tracks, open ⋯ and choose Save song as file… to download a .notesong copy. Use Open song file… to continue in NOTE on the web or desktop.',
      'Save again after editing. The rail shows Not saved while there are changes. Its button downloads the latest copy.',
      ...(c.exportMidi ? ['Choose Export MIDI… to download the notes for another music app.'] : [])]] as [string, string[]]] : []),
  ];
}

/** One key printed on a small key face (a keycap: a legend, not a key you press). */
function keycaps(keys: string): HTMLElement {
  const caps = h('span', 'help-keys');
  for (const part of printKeys(keys).split(' ').filter(Boolean)) caps.append(keycap(part));
  return caps;
}
function shortcutList(keys: readonly Shortcut[]): HTMLElement {
  const dl = h('dl', 'help-list');
  for (const [k, what] of keys) dl.append(h('div', 'help-row', h('dt', null, keycaps(k)), h('dd', null, what)));
  return dl;
}

function performanceSection(report: () => string): HTMLElement {
  const mode = latch('Performance mode', {compact: true, on: performanceEnabled, set: setPerformanceMode});
  const status = h('p', 'help-p');
  status.setAttribute('role', 'status');
  const text = h('textarea', 'help-report') as HTMLTextAreaElement;
  text.readOnly = true;
  text.rows = 9;
  text.hidden = true;
  text.setAttribute('aria-label', 'Audio report');
  const copy = key('Copy audio report', {compact: true, async run() {
    const q = pictureQuality();
    const summary = report() + '\nPicture ' + Math.round(q.scale * 100) + '% • ' + q.reason
      + ' • performance mode ' + (performanceEnabled() ? 'on' : 'off');
    text.hidden = true;
    try {
      await navigator.clipboard.writeText(summary);
      status.textContent = 'Audio report copied.';
    } catch {
      status.textContent = 'Select and copy the report below.';
      text.value = summary;
      text.hidden = false;
      text.focus();
      text.select();
    }
  }});
  return section('Audio performance',
    h('p', 'help-p', 'If notes lag or crackle, try a lighter picture for this tab. The sound stays the same.'),
    h('div', 'help-keys-row', mode.el),
    h('p', 'help-p', 'After playing, copy a summary of audio load, engine memory and MIDI timing. It contains no notes or recordings.'),
    h('div', 'help-keys-row', copy), status, text);
}

function buildHelp(): HTMLElement {
  const playing = h('div', 'pg help-page help-playing'); playing.dataset.page = 'playing';
  const prose = h('div', 'help-guide');
  // First steps: the guide again, from step 1 (in the main window; a Help in its own window asks the main window).
  const again = section('First steps', h('p', 'help-p', 'Four steps: play a note, choose a sound, record a loop, add drums.'),
    h('div', 'help-keys-row', key('Show the guide again', {compact: true, run: replayGuide})));
  again.classList.add('help-first-steps'); prose.append(again);
  // The website's help: one page a job, with pictures (NOTE-Landing's help). The app opens it in the browser.
  if (desktopCapabilities.desktopApp) {
    const online = section('Tutorials', h('p', 'help-p', 'Step-by-step pages with pictures: recording, chords, drums, mixing, exporting and more.'),
      h('div', 'help-keys-row', key('Open tutorials on the web', {compact: true, run: desktopTutorials})));
    online.classList.add('help-tutorials'); prose.append(online);
  }
  if (!desktopCapabilities.desktopApp && webPerformanceReport) prose.append(performanceSection(webPerformanceReport));
  for (const [title, lines] of guide(desktopCapabilities)) prose.append(section(title, ...lines.map(t => h('p', 'help-p', t))));
  if (desktopCapabilities.desktopApp) {
    prose.append(section('Credits', h('p', 'help-p', 'Thanks to Marco Arment for sharing FLAME. Its audio comparison tools helped smooth out the low notes on Electric piano and Bells while keeping the sound of the room.')));
  }
  playing.append(prose);
  // On the web, the link to the full help page (help.html, written for the web: keeping your song, privacy) that the
  // Sound panel keeps (src/ui/panels/sound-panel.ts, #sound-credits, hidden there): a copy under a quiet title at the
  // foot of Playing. The desktop app has no such page: this panel is its help.
  const credits = desktopCapabilities.desktopApp ? null : document.getElementById('sound-credits');
  if (credits) {
    const copy = h('p', 'help-p');
    for (const node of credits.childNodes) copy.append(node.cloneNode(true));
    const s = section('More', copy); s.classList.add('help-credits'); prose.append(s);
  }
  const shortcuts = h('div', 'pg help-page help-shortcuts'); shortcuts.dataset.page = 'shortcuts';
  const groups = h('div', 'help-groups');
  for (const g of shortcutGroups(desktopCapabilities)) { const s = section(g.title, shortcutList(g.keys)); s.dataset.group = g.title; groups.append(s); }
  shortcuts.append(groups);
  return h('div', 'help-view', playing, shortcuts);
}

/** The Help panel. */
export function helpPanel(_doc: Document): SidePanel {
  let ctx: PanelContext | null = null, el: HTMLElement | null = null, offPage: (() => void) | null = null;
  const show = (): void => {
    if (!ctx || !el) return;
    const page = ctx.page() || 'playing';
    for (const p of el.querySelectorAll<HTMLElement>(':scope > .pg')) p.hidden = p.dataset.page !== page;
  };
  return {
    id: 'help', title: 'Help', floats: true, display: false, pages: HELP_PAGES,
    mount(root, context) {
      ctx = context || null; el = buildHelp(); root.append(el);
      offPage = ctx?.onPage(show) || null; show();
    },
    unmount() { offPage?.(); offPage = null; el?.remove(); el = null; ctx = null; },
  };
}
