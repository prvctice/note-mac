/* The Chords panel: how a held chord plays (the performance, its rate, range and pattern,
   the screen of the order its notes come in), Hold or Latch, the MIDI keyboard's low octave, and the bass under the chords
   (Off, Root, Fifth or Walking, and which bass). Its page is
   src/ui/chords.ts's (buildChordsPage), on the chords' one model: in the main window the settings kept there, in its own
   window the main window's over the `chords` bridge (src/panel-app.ts remoteChords). The plate beside the keys sets the
   same performance and latch, and its Edit key is this panel's door (src/app.ts).

   Docked in the split view and popped out into a window of its own, as every panel. The page is built once, on the first
   mount, and moved in and out with the panel. The display reads out the chord, the performance and the style. */
import type {SidePanel, PanelContext} from '../side-panel.js';
import {buildChordsPage, onChords} from '../chords.js';
import type {ChordsPage} from '../chords.js';

declare module '../side-panel.js' {
  interface SidePanelIds { chords: true }
}

export function chordsPanel(_doc: Document): SidePanel {
  let page: ChordsPage | null = null, ctx: PanelContext | null = null, off: (() => void) | null = null;
  const show = (): void => { if (ctx && page) { ctx.display?.rest(page.rest()); ctx.status(''); } };
  return {
    id: 'chords', title: 'Chords',
    mount(root, context) {
      ctx = context || null;
      page ??= buildChordsPage();
      root.append(page.el);
      off = onChords(show);
      show();
    },
    unmount() {
      off?.(); off = null; ctx = null;
      page?.el.remove();
    },
  };
}
