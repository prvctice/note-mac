/* The test files of each runner, found by folder. A new file needs no list.

   Browser tests (scripts/test-ui.mjs): every tests/desktop-ui/*.mjs, and any file of tests/ or tests/web/ that imports
   tests/lib/browser.mjs.
   Node tests (scripts/test.mjs): every other tests/*.{cjs,mjs}, tests/desktop/*.mjs and tests/web/*.mjs.
   NOT_TESTS names the files in those folders that are neither. Paths are relative to tests/. */
import {readdirSync, readFileSync} from 'node:fs';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';

const TESTS = fileURLToPath(new URL('../tests/', import.meta.url));

export const NOT_TESTS = {
  'desktop/linear-timing.mjs': 'a helper of scripts/test-desktop-edits.mjs',
  'web/engine-speed.mjs': 'a speed reading, run by hand',
  'web/engine-stress.mjs': 'a speed reading, run by hand',
};

const list = folder => readdirSync(join(TESTS, folder)).filter(f => /\.(cjs|mjs)$/.test(f) && !f.startsWith('._'))
  .map(f => folder ? folder + '/' + f : f).filter(f => !NOT_TESTS[f]).sort();
const opensBrowser = f => /lib\/browser\.mjs['"]/.test(readFileSync(join(TESTS, f), 'utf8'));
const shared = () => ['', 'desktop', 'web'].flatMap(list);

export const nodeTests = () => shared().filter(f => !opensBrowser(f));
export const browserTests = () => [...list('desktop-ui'), ...shared().filter(opensBrowser)];
