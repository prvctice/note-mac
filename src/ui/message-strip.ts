/* The messages' part of the title strip, left of the Home key: the problem that is still going on after its line left the
   scene (a lamp, its short words and its one key), and the Messages key, there only while something is unread. The key
   opens what NOTE has told in this run (src/core/messages.ts) in the kit's Menu: "now", what still goes on, and
   "earlier", the rest, newest first. A row whose message still has something to do does it. Opening reads them all, so the
   key goes when the Menu closes. While a problem waits, the update notice gives it the strip (styles/home.css). */
import {h, key, dealKit, openMenu, SCREEN_PITCH, type KitMenu, type MenuItem} from './kit.js';
import {FACE_S} from './display-glyphs.js';
import {fitText, textWidth} from './matrix-text.js';
import {messages, stripChanged} from './notify.js';
import {FORM_SEP, firstForm} from './message-line.js';
import type {Message} from '../core/messages.js';

const shortForm = (text: string): string => text.split(FORM_SEP).at(-1)!;
/** A row's words: the short form's first sentence, cut to `room` dots. */
function rowWords(text: string, room: number): string {
  const words = shortForm(text).split(/(?<=[.!?])\s+/)[0].replace(/\.$/, '');
  return fitText(FACE_S, words, room);
}
const TIME: Intl.DateTimeFormatOptions = {hour: 'numeric', minute: '2-digit'}, DAY: Intl.DateTimeFormatOptions = {month: 'short', day: 'numeric'};
function when(at: number): string {
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 864e5);
  return days === 1 ? 'yesterday' : new Intl.DateTimeFormat(undefined, days <= 0 ? TIME : DAY).format(at);
}

export function connectMessageStrip(doc: Document): void {
  const strip = doc.getElementById('title-strip'), home = strip?.querySelector('.home-key-root');
  if (!strip || !home) return;
  const words = h('span', 'strip-problem-words'), line = dealKit(h('div', 'kit strip-problem', h('i', 'lamp'), words));
  line.hidden = true;
  let act: HTMLButtonElement | null = null, shown: Message | null = null, menu: KitMenu | null = null;
  const button = key('Messages', {compact: true}); button.id = 'messages-key'; button.classList.add('strip-key');
  button.setAttribute('aria-haspopup', 'menu'); button.setAttribute('aria-expanded', 'false');
  const root = dealKit(h('span', 'kit messages-key-root', button)); root.hidden = true;
  home.before(line, root);
  const focusHome = (from: HTMLElement) => { if (from.contains(doc.activeElement)) doc.getElementById('home-key')?.focus({preventScroll: true}); };

  function render(): void {
    const m = messages.waiting;
    const label = m?.action?.label ?? null;
    if (!m) { focusHome(line); line.hidden = true; }
    else {
      words.textContent = shortForm(m.text); line.title = firstForm(m.text); line.hidden = false;
      if (m !== shown || (act?.textContent ?? null) !== label) {
        focusHome(line); act?.remove(); act = null;
        if (label) { act = key(label, {compact: true, run: () => { void messages.press(m); }}); act.classList.add('strip-key'); line.append(act); }
      }
    }
    shown = m;
    if (m && !strip!.classList.contains('has-problem')) { const update = doc.getElementById('update-notice'); if (update) focusHome(update); }
    strip!.classList.toggle('has-problem', !!m);
    // It stays under its open Menu, and goes with it.
    const keep = messages.unread || !!menu?.open;
    if (!keep) focusHome(root);
    root.hidden = !keep;
  }
  function open(keyboard: boolean): void {
    const all = messages.all, now = all.filter(m => m.ongoing && !m.over), earlier = all.filter(m => !now.includes(m));
    // The Menu's own width beside the words: its lamp column, the gap, the times and its padding.
    const times = Math.max(0, ...all.map(m => textWidth(FACE_S, when(m.at))));
    const room = Math.min(210, Math.floor((window.innerWidth - 64) / SCREEN_PITCH) - times - 24);
    const row = (m: Message, still: boolean): MenuItem => ({label: rowWords(m.text, room), shortcut: when(m.at), ...(still ? {checked: true} : {}),
      hint: [firstForm(m.text), m.action?.label].filter(Boolean).join(' · '), run: () => { void messages.press(m); }});
    const items: MenuItem[] = [...(now.length ? [{title: 'Now'}, ...now.map(m => row(m, true))] : []), ...(earlier.length ? [{title: 'Earlier'}, ...earlier.map(m => row(m, false))] : [])];
    // Closed, the key goes: focus goes on to Home when it was opened from the keyboard, else back to the instrument's keys.
    menu = openMenu(button, items, {label: 'Messages', keyboard, onClose: () => { menu = null; if (!keyboard) button.blur(); render(); }});
    messages.read();
  }
  // Pressed again while its Menu is open, it closes it.
  button.addEventListener('click', event => { if (menu?.open) menu.close(true); else open(event.detail === 0); });
  messages.subscribe(render);
  // In full screen the strip goes (title-strip.ts), and a problem that waits in it shows on the scene again.
  const shows = () => !strip.hidden;
  new MutationObserver(() => stripChanged(shows)).observe(strip, {attributes: true, attributeFilter: ['hidden']});
  stripChanged(shows);
}
