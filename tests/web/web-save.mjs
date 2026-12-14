// Browser song files, MIDI downloads, keyboard shortcuts and desktop-only actions.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
import {songHoldsWork, appDoor, doorKeyFor, keyActionFor, exportDoor, downloadFile, exportMidiOnWeb, DOOR_KEYS} from '../../src/ui/web-save.js';
import {resolveObjectURL} from 'node:buffer';
import {setGetApp} from '../../src/ui/get-app.js';
import {EXPORT_SHORTCUTS} from '../../src/ui/shortcuts.js';
import {WEB_ABOUT} from '../../src/ui/web-about.js';
import {desktopCapabilities} from '../../src/desktop/capabilities.js';

let passed = 0;
const check = (name, fn) => { fn(); passed++; console.log('ok', name); };

// ===== The rule.
const loop = (layers, pass = []) => ({audio: {loop: {state: {layers}, pass}}});
const pattern = (...lanes) => ({slot: 0, length: 16, swing: 50, lanes});
const drums = (...patterns) => ({drums: {revision: 1, machine: {kit: 'note-kit-basement', mode: 'pattern', selected: 0, seed: 1, accent: .2, voices: [], patterns}}});
check('nothing yet: no host state, no loop, an empty song', () => {
  assert.equal(songHoldsWork(null), false);
  assert.equal(songHoldsWork({}), false);
  assert.equal(songHoldsWork({audio: null, drums: null}), false);
  assert.equal(songHoldsWork({audio: {loop: null}}), false);
  assert.equal(songHoldsWork(loop(0)), false);
});
check('a part on a track (recorded, written or edited) holds work', () => {
  assert.equal(songHoldsWork(loop(1)), true);
  assert.equal(songHoldsWork(loop(3)), true);
});
check('a take being recorded holds work before it is kept', () => {
  assert.equal(songHoldsWork(loop(0, [{beat: 0, duration: 1, midi: 60, velocity: 90, track: 0, layer: 0}])), true);
});
check('cleared or undone back to empty: nothing', () => {
  assert.equal(songHoldsWork(loop(0, [])), false);
});
check('drums: a machine with no pattern, or patterns with no step, hold nothing; a step holds work', () => {
  assert.equal(songHoldsWork({...loop(0), drums: {revision: 1, machine: null}}), false);
  assert.equal(songHoldsWork({...loop(0), ...drums()}), false);
  assert.equal(songHoldsWork({...loop(0), ...drums(pattern({}, {steps: []}))}), false);
  assert.equal(songHoldsWork({...loop(0), ...drums(pattern({steps: [{at: 0}]}))}), true);
  // A pattern other than the one selected still counts (it is lost too on leaving).
  assert.equal(songHoldsWork({...loop(0), ...drums(pattern(), {...pattern({steps: [{at: 4}]}), slot: 3})}), true);
});

// ===== The doors.
check('appDoor: the app keeps its own function, the very same (no wrapper), where the host has the capability', () => {
  const run = () => {};
  assert.equal(appDoor(true, run), run);
  assert.equal(appDoor(true, null), null);
});
check('appDoor: where the host lacks it, a door that opens the plate (and nothing when there is no plate)', () => {
  let opened = 0, ran = 0;
  const door = appDoor(false, () => { ran++; });
  assert.equal(typeof door, 'function');
  setGetApp(null); door('audio');
  assert.equal(opened, 0);
  setGetApp(() => { opened++; });
  door('audio'); door('midi'); door('video');
  assert.equal(opened, 3); assert.equal(ran, 0);
  assert.equal(typeof appDoor(false, null), 'function', 'a door stands even where the app would have no function');
  setGetApp(null);
});
check('the desktop app: every door capability is true, so appDoor and exportDoor hand back its functions unchanged', () => {
  assert.equal(desktopCapabilities.desktopApp, true);
  assert.equal(desktopCapabilities.exportAudio, true);
  assert.equal(desktopCapabilities.exportMidi, true);
  assert.equal(desktopCapabilities.songFiles, true);
  const run = () => {};
  assert.equal(appDoor(desktopCapabilities.exportAudio, run), run);
  assert.equal(appDoor(desktopCapabilities.songFiles, run), run);
  assert.equal(exportDoor(desktopCapabilities, run, () => {}), run, 'the very same function');
  assert.equal(exportDoor(desktopCapabilities, null, () => {}), null);
});
check('exportDoor on the web: Export MIDI… runs the web\'s export, audio, stems and video open the plate', () => {
  let opened = 0, midi = 0, ran = 0;
  setGetApp(() => { opened++; });
  const door = exportDoor({exportAudio: false, exportMidi: true}, () => { ran++; }, () => { midi++; });
  door('midi');
  assert.deepEqual([midi, opened, ran], [1, 0, 0]);
  door('audio'); door('stems'); door('video');
  assert.deepEqual([midi, opened, ran], [1, 3, 0]);
  // Without the capability, or without the web's function, Export MIDI… is a door too.
  exportDoor({exportAudio: false, exportMidi: false}, null, () => { midi++; })('midi');
  exportDoor({exportAudio: false, exportMidi: true}, null, null)('midi');
  assert.deepEqual([midi, opened], [1, 5]);
  setGetApp(null);
});

// ===== The keys.
const key = (code, o = {}) => ({code, metaKey: !!o.meta, ctrlKey: !!o.ctrl, shiftKey: !!o.shift, altKey: !!o.alt});
const web = {songFiles: true, exportAudio: false, exportMidi: true}, app = {songFiles: true, exportAudio: true, exportMidi: true};
check('the door keys are the shortcuts the menus print, no more', () => {
  const printed = EXPORT_SHORTCUTS.map(([keys]) => keys).sort();
  const ours = DOOR_KEYS.map(k => (k.alt ? '⌥' : '') + (k.shift ? '⇧' : '') + '⌘' + k.code.slice(3)).sort();
  assert.deepEqual(ours, printed);
});
check('song files and MIDI use their actions on the web, audio opens the app plate', () => {
  assert.equal(doorKeyFor(key('KeyO', {meta: true}), web), null);
  assert.equal(doorKeyFor(key('KeyS', {meta: true, shift: true}), web), null);
  for (const mod of [{meta: true}, {ctrl: true}]) {
    assert.equal(keyActionFor(key('KeyO', mod), web), 'openSong');
    assert.equal(keyActionFor(key('KeyS', {...mod, shift: true}), web), 'saveSong');
    assert.equal(keyActionFor(key('KeyS', mod), web), null);
  }
  assert.equal(doorKeyFor(key('KeyE', {meta: true, shift: true}), web), 'exportAudio');
  assert.equal(doorKeyFor(key('KeyE', {ctrl: true, shift: true}), web), 'exportAudio');
  assert.equal(doorKeyFor(key('KeyE', {meta: true, shift: true, alt: true}), web), null);
  assert.equal(keyActionFor(key('KeyE', {meta: true, shift: true, alt: true}), web), 'exportMidi');
  assert.equal(keyActionFor(key('KeyE', {ctrl: true, shift: true, alt: true}), web), 'exportMidi');
  assert.equal(doorKeyFor(key('KeyE', {meta: true, shift: true, alt: true}), {...web, exportMidi: false}), 'exportMidi');
  assert.equal(keyActionFor(key('KeyE', {meta: true, shift: true, alt: true}), {...web, exportMidi: false}), null);
  for (const k of [key('KeyE', {meta: true, shift: true}), key('KeyE', {shift: true, alt: true})])
    assert.equal(keyActionFor(k, web), null, JSON.stringify(k));
});
check('not a door: plain letters (notes), ⌘S, ⌘E (split), ⌘R, other chords', () => {
  for (const k of [key('KeyS'), key('KeyE'), key('KeyO'), key('KeyS', {meta: true}), key('KeyE', {meta: true}), key('KeyR', {meta: true}),
    key('KeyO', {meta: true, shift: true}), key('KeyS', {shift: true}), key('KeyZ', {meta: true, shift: true})])
    assert.equal(doorKeyFor(k, web), null, JSON.stringify(k));
});
check('where the host has the capability (the app) no key is a door', () => {
  for (const k of DOOR_KEYS) assert.equal(doorKeyFor(key(k.code, {meta: true, shift: k.shift, alt: k.alt}), app), null);
});

// ===== The web host and the plate.
check('the web host supports song files and MIDI exports without the desktop library or audio exports', () => {
  const source = readFileSync(new URL('../../src/web/host-hook.js', import.meta.url), 'utf8');
  const window = {};
  const context = vm.createContext({window, location: {search: '?engine=web', href: 'http://localhost/'}, URLSearchParams,
    document: {querySelector: () => null, currentScript: null}});
  context.window = context; vm.runInContext(source, context);
  const caps = context.__NOTE_WEB_HOST__?.capabilities;
  assert(caps, 'the hook installed the host');
  for (const name of ['songs', 'exportAudio', 'desktopApp']) assert.equal(caps[name], false, name);
  assert.equal(caps.exportMidi, true, 'exportMidi');
  assert.equal(caps.songFiles, true, 'songFiles');
});
check('"NOTE on the web" names the desktop song library and audio exports', () => {
  const items = WEB_ABOUT.adds.items;
  assert(items.includes('a song library'));
  assert.equal(items.filter(t => /export/i.test(t)).length, 1);
});

// ===== The MIDI file as a download.
function fakeDocument() {
  const links = [];
  return {links, body: {append: a => { a.inBody = true; }}, createElement: tag => {
    const a = {tag, hidden: false, clicked: 0, removed: false, click() { this.clicked++; links.push({href: this.href, download: this.download, inBody: this.inBody}); }, remove() { this.removed = true; }};
    return a;
  }};
}
const fileDoc = fakeDocument(), fileBytes = new Uint8Array([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6]);
downloadFile(fileDoc, 'Night drive.mid', fileBytes, 'audio/midi');
const blob = resolveObjectURL(fileDoc.links[0]?.href);
const blobBytes = blob ? new Uint8Array(await blob.arrayBuffer()) : null;
check('downloadFile hands the bytes to the browser as a download called the file', () => {
  assert.equal(fileDoc.links.length, 1);
  assert.equal(fileDoc.links[0].download, 'Night drive.mid');
  assert(fileDoc.links[0].inBody, 'the link was in the page when clicked');
  assert.equal(blob.type, 'audio/midi');
  assert.deepEqual(blobBytes, fileBytes);
});
const said = [];
const doc = fakeDocument();
await exportMidiOnWeb({document: doc, name: 'Song', make: async name => ({file: name + '.mid', bytes: new Uint8Array([1, 2])}), say: (t, f) => said.push([t, f])});
await exportMidiOnWeb({document: doc, name: 'Song', make: async () => { throw Error('Record something before exporting.'); }, say: (t, f) => said.push([t, f])});
check('exportMidiOnWeb: the file downloads and the voice says so; a refusal is said in the host\'s words, nothing downloads', () => {
  assert.equal(doc.links.length, 1);
  assert.equal(doc.links[0].download, 'Song.mid');
  assert.deepEqual(said, [['Exported Song.mid.', false], ['Record something before exporting.', true]]);
});

console.log(`web-save: ${passed} passed`);
// The download's object URL is revoked a minute later (src/ui/web-save.ts); that timer is not the test's to wait for.
process.exit(0);
