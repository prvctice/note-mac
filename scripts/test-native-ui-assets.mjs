// Run with Node's TypeScript stripping; no browser or application UI is opened.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {FACE_S, FACE_B, FACE_L, TR, ICON, mark} from '../src/ui/display-glyphs.ts';
import {reference} from './reference-native-display.mjs';
const data = JSON.parse(readFileSync(new URL('../rust/native-window/assets/display-bitmaps.json', import.meta.url)));
for (const [name, value] of Object.entries({small: FACE_S, big: FACE_B, micro: FACE_L, transport: TR, icons: ICON, mark: mark(34)})) {
  assert.deepEqual(data[name], value, `Native ${name} must reuse the original authored bitmaps.`);
}
assert.equal(data.sourceSha256, createHash('sha256').update(readFileSync(new URL('../src/ui/display-glyphs.ts', import.meta.url))).digest('hex'));
assert.deepEqual(JSON.parse(readFileSync(new URL('../rust/native-window/assets/display-reference.json',import.meta.url))),reference(),'Native Display fixtures must still match the original renderer.');
console.log('PASS native UI assets: original typefaces, logo, transport glyphs and all 15 rail/track icons.');
