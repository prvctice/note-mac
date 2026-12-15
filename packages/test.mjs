// This runs against a copy of the distribution, away from the repository.
import {mkdtempSync, cpSync, rmSync, existsSync, readFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL, fileURLToPath} from 'node:url';
import assert from 'node:assert/strict';

const dist = fileURLToPath(new URL('../dist/parts/', import.meta.url));
const tmp = mkdtempSync(join(tmpdir(), 'note-consumer-'));
try {
  cpSync(dist, tmp, {recursive: true});
  const load = name => import(pathToFileURL(join(tmp, name, 'index.js')));
  const {palette, palettes, colors, foreground, contrast, generatePalette} = await load('color');
  const ui = await load('ui');
  assert.equal(typeof ui.knob, 'function');
  assert.equal(contrast('#000000', 'white'), 21);
  assert.throws(() => palette('invalid'));
  assert.throws(() => contrast('foo', 'white'));
  assert.throws(() => foreground('#777777', 7));
  assert.throws(() => generatePalette(-1));
  for (const c of Object.values(colors)) assert.ok(contrast(c, foreground(c)) >= 4.5);
  for (const d of [...palettes.map(palette), ...Array.from({length: 512}, (_, i) => generatePalette(i))]) {
    assert.equal(new Set(d.tracks.map(t => t.bg)).size, 6);
    assert.equal(d.ink('sound'), d.roles.sound);
    for (const t of d.tracks) assert.ok(contrast(t.bg, t.fg) >= 4.5);
  }
  assert.deepEqual(generatePalette(12).tracks, generatePalette(12).tracks);
  assert.doesNotMatch(readFileSync(join(tmp, 'ui/style.css'), 'utf8'), /body\.instrument-frame|:root\s*\{/);
  for (const pkg of ['ui','color']) {
    assert.doesNotMatch(readFileSync(join(tmp, pkg, 'index.js'), 'utf8'), /localStorage|sessionStorage|__TAURI__|document\.body\.classList/);
  }
  console.log('PASS isolated UI and color imports, scoped CSS, 8 presets and 512 generated palettes');
  const audio = existsSync(join(tmp, 'audio'));
  if (audio) await (await import('./test-audio.mjs')).checkAudio(await load('audio'), tmp);
  if (process.argv.includes('--browser')) await (await import('./test-browser.mjs')).checkBrowser(tmp, audio);
} finally {
  rmSync(tmp, {recursive: true, force: true});
}
