// Kits, saved effects chains, characters and saved sounds as files (src/desktop/library-files.ts;
// src-tauri/src/library_files.rs) on the real desktop page and the fake desktop host (tests/lib/fake-desktop.mjs), muted
// headless Chrome. No window, no sound.
//   - The Mixer's chain chooser: one of your chains has its own Menu on a right-click (Rename…, Export as file…,
//     Delete…, danger, last); a shipped chain has none; Import chain… follows Save as…. Rename… names it in place;
//     Delete… asks first (the native alert) and, confirmed, the chain goes to the Trash while the strip keeps its
//     effects and still shows the chain's name. Export as file… says where the file went; File → Import chain… adds it
//     back; again: there already.
//   - Drum kits: File → Import kit… adds a kit (a toast), again: there already; your kit's Menu has Export kit….
//   - A second import while one runs says so.
//   - Files from Finder of the library's kinds (a kit file) are added by themselves.
//   - A track's ⋯ → Save sound as instrument… opens a sheet named for it, its field holding the instrument's name;
//     Return saves it: a new instrument in your library (the Sound panel's Custom folder), the track unchanged.
//   node tests/desktop-ui/library-files.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify, ok = t => console.log('ok', t);
const SONG = {version: 6, length: 16, tracks: 2, muted: [false, false], soloed: [false, false], quantize: [0, 0],
  instruments: ['note-electric-piano', 'note-organ'], names: ['Keys', 'Organ'],
  layers: [{track: 0, notes: [{id: 1, beat: 0, duration: 1, midi: 60, velocity: .7}]}, {track: 1, notes: [{id: 2, beat: 0, duration: 1, midi: 48, velocity: .7}]}]};

await withDesktopPage(async ({page, fake}) => {
  const read = e => page.eval(e);
  const said = text => page.waitFor(`(window.__noteSaid || []).some(e => e.text === ${J(text)})`, {what: 'said: ' + text});
  const rows = () => read(`[...document.querySelectorAll('[data-kit=menu] [data-kit=menuitem]')].filter(e => e.getClientRects().length).map(e => ({label: e.dataset.label, danger: e.classList.contains('danger')}))`);
  const pick = async label => { const sel = `.kit-pop .menu-row[data-label=${J(label)}]`; await page.waitFor(`!!document.querySelector(${J(sel)})`, {what: 'the Menu row ' + label}); await page.clickOn(sel); await sleep(300); };
  const rightClick = async label => {
    await read(`(r => { const b = r.getBoundingClientRect(); r.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, button: 2, clientX: b.left + 20, clientY: b.top + b.height / 2})); })([...document.querySelectorAll('.kit-pop .menu-row')].find(r => r.dataset.label === ${J(label)}))`);
    await sleep(300);
    return rows();
  };
  const escape = async () => { await read(`[...document.querySelectorAll('[data-kit=menu]')].forEach(m => m.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))), true`); await sleep(200); };
  const menu = action => read(`window.NoteDesktop.menu(${J(action)}), true`);

  await fake.set({loop: SONG}); await sleep(800);

  // ===== Chains, in the Mixer's chain chooser.
  await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer'}); await sleep(800);
  await read(`NoteDesktop.rack({kind: 'load', strip: {kind: 'track', track: 0}, chain: 'phased-seventies'})`);
  await read(`NoteDesktop.rack({kind: 'saveAs', strip: {kind: 'track', track: 0}, name: 'Late night'})`);
  // The state lane brings it to the chooser (the reply went to this call, not to the panel).
  await page.waitFor(`NoteDesktop.snapshot().racks.chains.some(c => c.name === 'Late night')`, {what: 'the chain on the state lane'});
  await page.waitFor(`!!document.querySelector('#side-panel .rk-chain')`, {what: 'the chain chooser'});
  await page.clickOn('#side-panel .rk-chain');
  const chooser = (await rows()).map(r => r.label);
  assert.equal(chooser[chooser.indexOf('Save as…') + 1], 'Import chain…', 'Import chain… follows Save as…: ' + J(chooser));
  assert.deepEqual(await rightClick('Late night'), [{label: 'Rename…', danger: false}, {label: 'Export as file…', danger: false}, {label: 'Delete…', danger: true}]);
  await escape();
  await page.clickOn('#side-panel .rk-chain');
  const shipped = await rightClick('Phased seventies');
  assert.ok(!shipped.some(r => r.label === 'Rename…'), 'a shipped chain opens no Menu of its own: ' + J(shipped));
  await escape();
  ok('the chain chooser: your chain has Rename…, Export as file…, Delete…; a shipped one none; Import chain… after Save as…');

  // Rename… in place.
  await page.clickOn('#side-panel .rk-chain'); await rightClick('Late night'); await pick('Rename…');
  await page.waitFor(`document.activeElement?.closest('.rk-chain-name') != null`, {what: 'the name field in place'});
  await read(`document.activeElement.value = 'Small hours', true`); await page.key('Enter');
  await page.waitFor(`NoteDesktop.snapshot().racks.chains.some(c => c.id === 'late-night' && c.name === 'Small hours')`, {what: 'renamed'});
  assert.equal(await read(`NoteDesktop.snapshot().racks.strips[0].name`), 'Late night', 'the strip keeps the name it loaded');
  ok('Rename… names your chain in place; the strip keeps its own copy');

  // Export as file…, then Delete… (asked first), then File → Import chain… brings it back.
  await page.clickOn('#side-panel .rk-chain'); await rightClick('Small hours'); await pick('Export as file…');
  await said('Saved “Small hours” as Desktop/Small hours.notechain.');
  await fake.set({confirmAnswer: false});
  await page.clickOn('#side-panel .rk-chain'); await rightClick('Small hours'); await pick('Delete…'); await sleep(300);
  const asked = (await fake.state()).alerts.at(-1);
  assert.equal(asked.message, 'Delete the chain “Small hours”?'); assert.equal(asked.confirm, 'Delete');
  assert.ok(await read(`NoteDesktop.snapshot().racks.chains.some(c => c.id === 'late-night')`), 'declined: still there');
  await fake.set({confirmAnswer: true});
  await page.clickOn('#side-panel .rk-chain'); await rightClick('Small hours'); await pick('Delete…');
  await page.waitFor(`!NoteDesktop.snapshot().racks.chains.some(c => c.id === 'late-night')`, {what: 'deleted'});
  await said('“Small hours” was moved to the Trash. Songs that use it keep their effects.');
  assert.equal(await read(`NoteDesktop.snapshot().racks.strips[0].units.length`), 3, 'the strip keeps its effects');
  assert.match(await read(`document.querySelector('#side-panel .rk-chain').getAttribute('aria-label')`), /Late night/, 'and shows the name it loaded');
  await fake.set({libraryFiles: {openSheet: {chain: '/Users/me/Desktop/Small hours.notechain'}}});
  await menu('import-chain-file');
  await said('Added “Small hours” to your chains.');
  await sleep(700); // the menu's repeat guard
  await menu('import-chain-file');
  await said('“Small hours” is in your chains already.');
  ok('Export as file… says where; Delete… asks, then the Trash, the strip keeps its effects; File → Import chain… adds it, again: there already');

  // ===== Kits.
  await fake.set({libraryFiles: {files: {'/Users/me/Downloads/Basement samples.notekit': {kind: 'kit', name: 'Basement samples',
    sound: {kit: 'note-kit-basement', voices: [{level: .61, pan: 0, tune: 0, decay: .5, tone: .5, drive: 0, choke: 0, sample: {hash: 'ab'.repeat(32), name: 'Kick.wav'}}]}}},
    openSheet: {kit: '/Users/me/Downloads/Basement samples.notekit'}}});
  await menu('import-kit-file');
  await said('Added “Basement samples” to your kits.');
  await page.waitFor(`NoteDesktop.snapshot().drumKits.some(k => k.user && k.name === 'Basement samples')`, {what: 'the kit listed'});
  await sleep(700);
  await menu('import-kit-file');
  await said('“Basement samples” is in your kits already.');
  // A second one while the first still runs is not started, and says so.
  await sleep(700);
  await read(`NoteDesktop.menu('import-chain-file'), NoteDesktop.menu('import-kit-file'), true`);
  await said('NOTE is still busy with another file. Try again when it is done.');
  await sleep(700);
  // From Finder: a kit file joins by itself.
  await fake.set({libraryFiles: {files: {'/Users/me/Desktop/Dusty.notekit': {kind: 'kit', name: 'Dusty', sound: {kit: 'note-kit-dust', voices: []}}}},
    instrumentFiles: {waiting: ['/Users/me/Desktop/Dusty.notekit']}});
  await said('Added “Dusty” to your kits.');
  assert.equal((await fake.state()).instrumentFiles.waiting.length, 0);
  ok('File → Import kit… adds a kit, again: there already; a kit file from Finder joins by itself');

  // ===== Save sound as instrument…
  await read(`__vizi.sidePanel.close('mixer'), true`); await sleep(300);
  const lib = await read(`window.NoteDesktop.snapshot().library`);
  const before = lib.instruments.length;
  if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`, {what: 'the Tracks band'}); await sleep(900); }
  await page.clickOn('#tracks-band .tracks-head[data-track="0"] .tracks-more');
  await page.waitFor(`!!document.querySelector('.kit-pop .menu-row[data-label="Save sound as instrument…"]')`, {what: 'Save sound as instrument… on ⋯'});
  await pick('Save sound as instrument…');
  await page.waitFor(`!!document.querySelector('.tracks-sheet[data-kind=save-sound] input')`, {what: 'the sheet'});
  assert.equal(await read(`document.querySelector('.tracks-sheet[data-kind=save-sound] .tracks-sheet-title').textContent`), 'Save sound as instrument');
  assert.equal(await read(`document.activeElement === document.querySelector('.tracks-sheet[data-kind=save-sound] input')`), true, 'the name takes the keys');
  assert.ok((await read(`document.querySelector('.tracks-sheet[data-kind=save-sound] input').value`)).length > 0, 'it starts from the instrument\'s name');
  await read(`document.activeElement.value = 'My keys', true`); await page.key('Enter');
  await said('Saved “My keys” to your instruments.');
  await page.waitFor(`NoteDesktop.snapshot().library.instruments.length === ${before + 1}`, {what: 'a new library instrument'});
  const made = (await read(`NoteDesktop.snapshot().library.instruments`)).at(-1);
  assert.deepEqual([made.name, made.bundled, made.origin], ['My keys', false, 'import'], 'one of yours (Custom)');
  assert.equal(await read(`NoteDesktop.snapshot().audio?.loop?.instruments?.[0]`), 'note-electric-piano', 'the track is not changed');
  assert.ok(!(await read(`!!document.querySelector('.tracks-sheet[data-kind=save-sound]')`)), 'the sheet closed');
  ok('⋯ → Save sound as instrument… names it in a sheet; Return saves a new instrument of yours; the track unchanged');
  console.log(JSON.stringify({accepted: true}));
});
