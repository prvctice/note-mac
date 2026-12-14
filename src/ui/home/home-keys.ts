/* The Home plate's keys: faced keys, the transport's caps grown, each a key face with a drawn glyph (display-glyphs.ts
   KIT_ICON, printed by the kit's icon at pitch 3, or 2 in the small window) and its legend printed beside it: under the
   cap in a row, beside it in the small window's 3 × 2 grid. New song is the one primary key (a solid block of the
   selection ink, its glyph in the ink's pair). Open a song file… is there only while song files are
   (desktopCapabilities.songFiles); the row and the grid read right with five keys or six. */
import {h, icon} from '../kit.js';
import type {KitIconName} from '../kit.js';
import type {HomeSize} from './home-size.js';

/** What the keys do: each the app's own action (src/ui/home/home.ts wires them). */
export interface HomeActions {
  newSong(): void;
  /** Open a song file… (null: song files are not there yet). */
  songFile: (() => void) | null;
  guide(): void;
  help(): void;
  settings(): void;
  assistant(): void;
}
interface KeyDef { action: string; glyph: KitIconName; legend: string; about?: string; run(a: HomeActions): void }
const KEYS: KeyDef[] = [
  {action: 'new-song', glyph: 'plus', legend: 'New song', run: a => a.newSong()},
  {action: 'song-file', glyph: 'songFile', legend: 'Open a song file…', run: a => a.songFile?.()},
  {action: 'guide', glyph: 'guide', legend: 'Show me around', run: a => a.guide()},
  {action: 'help', glyph: 'help', legend: 'Help', run: a => a.help()},
  {action: 'settings', glyph: 'settings', legend: 'Settings', run: a => a.settings()},
  {action: 'assistant', glyph: 'assistant', legend: 'Connect an assistant', about: 'An assistant such as Claude can build instruments for you', run: a => a.assistant()},
];

export function homeKeys(o: {size: HomeSize; actions: HomeActions; pressed(action: string): void}): HTMLElement {
  const row = h('div', 'home-keys ' + o.size.keys);
  for (const k of KEYS) {
    if (k.action === 'song-file' && !o.actions.songFile) continue;
    const b = h('button', 'home-fkey' + (k.action === 'new-song' ? ' primary' : ''));
    b.type = 'button'; b.dataset.action = k.action;
    b.append(h('span', 'cap', icon(k.glyph, b, o.size.keys === 'row' ? 3 : 2)), h('span', 'legend', k.legend));
    if (k.about) { b.title = k.legend + ': ' + k.about.charAt(0).toLowerCase() + k.about.slice(1); b.setAttribute('aria-description', k.about); }
    b.addEventListener('click', () => { o.pressed(k.action); k.run(o.actions); });
    row.append(b);
  }
  row.dataset.count = String(row.children.length);
  return row;
}
