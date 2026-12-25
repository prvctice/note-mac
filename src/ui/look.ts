/* The look: the case's color, and its shade, dark or light (Settings → Look).

   The one owner of both. It keeps them (storage.ts caseColor, caseShade), puts them on the page (<html data-case
   data-shade>, read by styles/instrument-tokens.css) and dresses the page's deal in it (NoteDeal.wear), which tells every part that
   keeps a color. Another window's choice arrives as a storage event and takes the same path, so the main window, the
   panel windows and Settings change together.

   Dark is the default. Black has no light shade: its choice is kept for the next color, and not shown.
   Black is the page as it is without this file: no data-case, and a deal at random each launch. The website has no
   Settings and stays black. */
import type {NoteStorageApi} from '../core/storage.js';
import {caseDeal, isCase, type CaseId, type Shade} from './cases.js';
import type {NoteDealApi} from './palette.js';

export interface LookApi {
  readonly case: CaseId;
  /** The shade worn now (black: dark). */
  readonly shade: Shade;
  choose(id: CaseId): void;
  chooseShade(shade: Shade): void;
}
export interface LookPage {
  /** None in Node: the look is black there. */
  window?: Pick<Window, 'location' | 'addEventListener'> & {document: Document};
  storage: Pick<NoteStorageApi, 'read' | 'write' | 'keys'>;
}

export function createLook(page: LookPage, deal: NoteDealApi): LookApi {
  const win = page.window, asked = new URLSearchParams(win?.location?.search || ''), desktop = asked.get('desktop') === '1';
  // A panel in a window of its own is all panel: black in the dark shade, paper in the light one.
  const panel = asked.has('panel');
  let id: CaseId = 'black', shade: Shade = 'dark';
  const read = () => {
    const color = page.storage.read('caseColor');
    id = isCase(color) ? color : 'black';
    shade = id !== 'black' && page.storage.read('caseShade') === 'light' ? 'light' : 'dark';
  };
  const apply = () => {
    const root = win!.document.documentElement;
    // The whole case turns in one frame: nothing eases from the old color (styles/instrument-tokens.css [data-recolor]).
    root.dataset.recolor = '';
    if (panel) root.dataset.page = 'panel';
    if (id === 'black' || panel && shade === 'dark') { delete root.dataset.case; delete root.dataset.shade; }
    else { root.dataset.case = id; root.dataset.shade = shade; }
    const color = id, worn = shade;
    deal.wear(color === 'black' ? null : () => caseDeal(deal, color, worn));
    void root.offsetWidth;
    delete root.dataset.recolor;
  };
  if (win && desktop) {
    read(); apply();
    const keys: string[] = [page.storage.keys.caseColor.key, page.storage.keys.caseShade.key];
    win.addEventListener('storage', event => { if (event.key === null || keys.includes(event.key)) { read(); apply(); } });
  }
  return {
    get case() { return id; },
    get shade() { return shade; },
    choose(color) {
      if (!desktop) return;
      page.storage.write('caseColor', color);
      read(); apply();
    },
    chooseShade(next) {
      if (!desktop) return;
      page.storage.write('caseShade', next);
      read(); apply();
    },
  };
}
