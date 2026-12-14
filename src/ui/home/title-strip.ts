/* The window's title strip, drawn by the page (desktopCapabilities.titleStrip): the 32 px at the top of a window whose
   native title bar is transparent (src-tauri/tauri.conf.json: titleBarStyle Overlay, hiddenTitle). It drags the window
   (data-tauri-drag-region), keeps its left clear for the traffic lights the system still draws there, names the window
   as the title bar did, and holds the Home key at its right. html.title-strip moves the frame under it
   (styles/instrument-tokens.css --strip-h, --page-h), so everything below lays out exactly as it does in the page under
   the native title bar. In full screen the system hides its title bar and the traffic lights: the strip goes too, the
   page takes the whole screen, and Home stays on ⇧⌘H and the View menu. */
import {h} from '../kit.js';

type Invoke = (command: string) => Promise<unknown>;

export function titleStrip(doc: Document, homeKey: HTMLElement): HTMLElement {
  const name = h('span', 'title-strip-name', doc.title || 'NOTE');
  const strip = h('div', 'title-strip', h('span', 'title-strip-lights'), name, h('span', 'title-strip-room'), homeKey);
  strip.id = 'title-strip';
  // The whole strip drags the window but its key; a double-click zooms it, as a title bar does (Tauri's drag region).
  for (const part of [strip, name, strip.querySelector('.title-strip-room')!]) part.setAttribute('data-tauri-drag-region', '');
  doc.documentElement.classList.add('title-strip');
  doc.body.prepend(strip);
  followFullScreen(doc, strip);
  return strip;
}

/** The window says whether it is full screen (Tauri's window plugin, granted to the main window in tauri.conf.json); a
    resize is when that can change. Without the native host (the headless tests) the strip stays. */
function followFullScreen(doc: Document, strip: HTMLElement): void {
  const win = doc.defaultView, invoke = (win as {__TAURI__?: {core?: {invoke?: Invoke}}} | null)?.__TAURI__?.core?.invoke;
  if (!win || !invoke) return;
  win.addEventListener('resize', () => {
    void invoke('plugin:window|is_fullscreen').then(full => {
      strip.hidden = full === true;
      doc.documentElement.classList.toggle('title-strip', !strip.hidden);
    });
  });
}
