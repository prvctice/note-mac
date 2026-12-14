/* The test facade: window.__vizi, published by src/app.ts only when the page URL has ?test (docs/testing.md). It is the
   instrument's API (its prototype, so every getter reads live), the test readings main.ts keeps for it, and the parts
   the harnesses drive: the library, the looper and its home, the takes, the bus, the store, the storage layer, the tour,
   and the interface's scene shell, timeline, Display, Library menus and side panel. Nothing in the app reads it.

   `__vizi` is the one deliberate legacy name in the code: dozens of harnesses, docs and habits use it, and no player
   ever sees it. Import-only. */
import type {Instrument, Parts, TestFacade, TestParts, TestReadings} from './instrument.js';
import {NoteLibrary} from '../record/note-library.js';
import {NoteStore} from './store.js';
import {NoteStorage} from './storage.js';
import {NoteWelcomeScenes} from '../ui/welcome-scenes.js';

/** The interface's surfaces the harnesses drive (null where the page has none). */
export type TestSurfaces = Pick<TestParts, 'shell' | 'timeline' | 'display' | 'menus' | 'sidePanel'>;

export function createTestFacade(api: Instrument, readings: TestReadings, parts: Parts, surfaces: TestSurfaces): TestFacade {
  const drives: TestParts = {
    get library() { return NoteLibrary; }, get looper() { return parts.looperHost.looper; }, get looperHost() { return parts.looperHost; },
    get takes() { return parts.takes; }, get bus() { return parts.bus; }, get store() { return NoteStore; },
    get storage() { return NoteStorage; }, get welcome() { return NoteWelcomeScenes; },
    get shell() { return surfaces.shell; }, get timeline() { return surfaces.timeline; }, get display() { return surfaces.display; },
    get menus() { return surfaces.menus; }, get sidePanel() { return surfaces.sidePanel; },
  };
  // readings and drives keep their own getters (each reads its source when asked).
  return Object.create(api, {...Object.getOwnPropertyDescriptors(readings), ...Object.getOwnPropertyDescriptors(drives)});
}
