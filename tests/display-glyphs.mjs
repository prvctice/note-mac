// The Display's dot-matrix faces (src/ui/display-glyphs.ts) and what each one covers.
//   - Every glyph the rail's Display had before the faceplate's screens is unchanged (a fingerprint of each face's
//     glyphs as of 3fce71b8, the commit before they were drawn), so the rail looks exactly as it did.
//   - The glyphs drawn for the panels' screens (micro c f g h r w x 1 2; small − ⌘ ⇧ ⌥ ∞; big + a c h i m o r t) are there.
//   - glyphIn() never fails: a character a face lacks is the small face's, or a blank cell.
//   - Prints the coverage of each face.
//   node tests/display-glyphs.mjs        (needs the TypeScript build)
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {FACE_S, FACE_B, FACE_L, ICON, glyphIn} from '../src/ui/display-glyphs.js';

const keys = f => Object.keys(f).filter(k => k !== 'rows').sort();
const print = (f, only) => createHash('sha256').update(JSON.stringify(only.map(k => [k, f[k].w, f[k].dots]))).digest('hex').slice(0, 16);
// The faces as they were (keys and fingerprint), before the screens' glyphs.
const BEFORE = {
  small: {face: FACE_S, keys: " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~·…■▶♭♯", sha: '7cc0590f516e435e'},
  big: {face: FACE_B, keys: ' -.0123456789:', sha: 'bac7359a06ef972b'},
  micro: {face: FACE_L, keys: ' abdeiklmnopstuvy', sha: '1059b689b93f4000'},
};
for (const [name, {face, keys: was, sha}] of Object.entries(BEFORE)) {
  const old = [...was].sort();
  assert.ok(old.every(k => face[k]), `the ${name} face keeps every glyph it had`);
  assert.equal(print(face, old), sha, `the ${name} face's existing glyphs are unchanged`);
}
// The rail icons. As of c92e4606 the whole set printed cbe8ecf1d56c1d5e; since then, on purpose: Arm and Monitor
// added (3a2ae1c4), the count-in's metronome made nine dots wide instead of eleven (54d24e30, the owner: the column's
// keys are one width), Download added (1d6df5ee). Every other icon is as it was at c92e4606.
const sha = v => createHash('sha256').update(JSON.stringify(v)).digest('hex').slice(0, 16);
const KEPT = ['mixer', 'tracks', 'drums', 'library', 'keys', 'sound', 'tempo', 'click', 'mute', 'solo', 'quantize', 'more', 'snap', 'follow', 'zoomIn', 'zoomOut'];
assert.equal(sha(Object.fromEntries(KEPT.map(k => [k, ICON[k]]))), 'e7630f4e2443f5ae', 'the rail icons from before the screens are unchanged');
assert.equal(sha(ICON.countIn), 'f970a731a23789ba', 'the count-in\'s metronome is the nine-wide one (54d24e30)');
assert.deepEqual(Object.keys(ICON), ['recall', ...KEPT.slice(0, 12), 'countIn', ...KEPT.slice(12), 'arm', 'monitor', 'download'], 'the rail icons, in order');
const {recall, ...earlier} = ICON;
assert.equal(sha(earlier), '28b3505453731557', 'the rail icons from 1d6df5ee are unchanged');
assert.equal(sha(recall), 'add66eaefe1e5558', 'Recall is the clock with a backwards arrow');
console.log('ok every existing glyph and rail icon is as it was');

const DRAWN = {micro: [FACE_L, 'cfghrwx12'], small: [FACE_S, '−⌘⇧⌥∞'], big: [FACE_B, '+achimort']};
for (const [name, [face, chars]] of Object.entries(DRAWN)) for (const ch of chars) {
  assert.ok(face[ch], `${name} has ${ch}`);
  const rows = Math.max(...face[ch].dots.filter((_, i) => i % 2).map(r => r + 1)), cols = Math.max(...face[ch].dots.filter((_, i) => !(i % 2)).map(c => c + 1));
  assert.ok(rows <= face.rows && cols <= face[ch].w, `${name} ${ch} sits in its face's ${face.rows} rows`);
}
console.log('ok the screens\' glyphs are drawn in each face\'s own rows');

// Fallback: never a throw, never undefined.
assert.equal(glyphIn(FACE_B, 'B').g, FACE_S.B, 'a capital the big face lacks is the small face\'s');
assert.equal(glyphIn(FACE_B, 'B').dy, 4, 'sitting on the big face\'s baseline');
assert.equal(glyphIn(FACE_L, 'Q').g, FACE_S.Q, 'the micro face borrows the small face\'s too');
assert.equal(glyphIn(FACE_S, '−').g, FACE_S['−']);
assert.deepEqual(glyphIn(FACE_S, '☃').g, {w: 3, dots: []}, 'a character no face has is a blank cell');
console.log('ok a character a face lacks falls back to the small face, else a blank cell');

// A chord's name prints in the Display's key place, in the small face (src/ui/note-display.ts): every character the
// chord theory's names can hold (rust/src/chords.rs names(): the roots with ♯ and ♭, m M maj add sus, ° ø +, the
// extensions' figures, the parenthesised tones and the slash bass) is the small face's own, and the ellipsis a cut ends in.
for (const ch of 'ABCDEFG♯♭mMajdsu°ø+1345679()/…') assert.ok(FACE_S[ch], `the small face has ${ch}`);
console.log('ok the small face has every character of a chord\'s name');

for (const [name, face] of [['micro (labels)', FACE_L], ['small (values)', FACE_S], ['big (figures)', FACE_B]]) console.log(`  ${name}, ${face.rows} rows: ${keys(face).join('')}`);
console.log('PASS display glyphs: the rail\'s unchanged, the screens\' drawn, every character prints');
