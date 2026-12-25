// The app supplies persistence and the engine track count. Portable clients supply neither.
import {NoteStorage} from '../core/storage.js';
import {ENGINE_TRACKS} from '../core/tracks.js';
import {createLook, type LookApi} from './look.js';
import {createPaletteModel, type DealPage, type NoteDealApi} from './palette.js';
export type {DealPage, DealSpec, NoteDealApi, ResolvedDeal, Role} from './palette.js';

export function createNoteDeal(root: DealPage): NoteDealApi {
  return createPaletteModel(root, ENGINE_TRACKS);
}

/** The page's deal: its ?deal= and this tab's last deal through the one storage layer. */
export const NoteDeal: NoteDealApi = createNoteDeal({location: globalThis.location, NoteStorage});

/** The case and what the inks do with it (Settings → Look): applied here, before any part reads a color. */
export const Look: LookApi = createLook({window: globalThis.window, storage: NoteStorage}, NoteDeal);
