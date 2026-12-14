/* Bakes the live sky's formation templates into binary files the page fetches on load (no build in the browser).
   Run from the repo root after `node scripts/build-ts.mjs`:   node scenes/clouds/sky-bake.mjs
   Writes scenes/clouds/sky-data/<formation>.bin (git-ignored, ~25 MB each). Rerun whenever TEMPLATE_VERSION in
   sky-templates.ts changes; a stale or missing file makes the page fall back to building in a worker. */
import {mkdirSync, writeFileSync} from 'node:fs';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {buildTemplate, encodeTemplate, FORMATIONS, TEMPLATE_VERSION} from './sky-templates.js';

const dir = join(dirname(fileURLToPath(import.meta.url)), 'sky-data');
mkdirSync(dir, {recursive: true});
for (const k of process.argv.slice(2).length ? process.argv.slice(2) : FORMATIONS) {
  const t0 = Date.now();
  const t = buildTemplate(k, () => Date.now());
  const bin = encodeTemplate(t);
  writeFileSync(join(dir, k + '.bin'), bin);
  console.log(TEMPLATE_VERSION, k, t.n, 'dots', (bin.length / 1048576).toFixed(1) + ' MB', ((Date.now() - t0) / 1000).toFixed(1) + ' s');
}
