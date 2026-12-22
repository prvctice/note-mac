// Library instruments' own Menu (src/desktop/instrument-files.ts; src-tauri/src/instrument_file.rs) on the real desktop
// page and the fake desktop host (tests/lib/fake-desktop.mjs), muted headless Chrome. No window, no sound.
//   - A right-click on a library instrument's row in the Sound panel opens the kit Menu with exactly Export as file… and
//     Delete… (danger, last); its ⋯ opens the same Menu; a stock row has no ⋯ and its right-click opens no Menu.
//   - Delete… asks first (the native alert: Delete beside Cancel), naming the instrument and the track that plays it;
//     declined, nothing happens; confirmed, the row goes, the track plays the Piano, and the news says so.
//   - The question's words come from the app (desktop_instrument_delete_question), so a popped-out window says the same.
//   - A library notice (an instrument gone, its tracks on the Piano) is said once by the main window.
//   - Export as file… says where the file went; File → Import instrument file… adds it back; the same file again says
//     it is there already; a file from Finder (songs.instrumentsWaiting) is imported by itself.
//   node tests/desktop-ui/instrument-files.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify;
await withDesktopPage(async ({page, fake}) => {
  const read = expression => page.eval(expression);
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  await page.waitFor(`!!window.NoteDesktop.snapshot().library`, {what: 'the library'});
  await read(`document.getElementById('audio-toggle').click(), true`);
  await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked'`, {what: 'the Sound panel'});
  const lib = await read(`window.NoteDesktop.snapshot().library`);
  const base = {...lib.instruments[0], bundled: false, controls: [], status: 'ready', playing: true, errors: [], warnings: []};
  await fake.set({library: {revision: lib.revision + 1, instruments: [...lib.instruments,
    {...base, id: 'my-reed', name: 'My reed', origin: 'recording', description: 'A reed piano.'},
    {...base, id: 'phase-77', name: 'Phase 77', origin: 'builder', description: 'A copy.'}]}});
  // Track 1 plays My reed.
  await fake.set({loop: {version: 2, length: 8, instruments: ['my-reed'], layers: [{track: 0, notes: [{beat: 0, duration: 1, midi: 60, velocity: .7}]}]}});
  const row = id => `document.querySelector('#instrument-buttons button.main[data-value="${id}"]')?.closest('.kit-row')`;
  await page.waitFor(`!!${row('my-reed')} && !!${row('phase-77')} && window.NoteDesktop.snapshot().audio?.loop?.instruments?.[0] === 'my-reed'`, {what: 'the rows and the song'});
  const stock = lib.instruments.find(i => i.bundled).id;
  // The stock voice and the player's copy share a name. Sound distinguishes them only on screen.
  const label = id => read(`${row(id)}.querySelector('button.main').getAttribute('aria-label')`);
  assert.equal(await label('note-phase-77'), 'Phase 77');
  assert.equal(await label('phase-77'), 'Phase 77 (your copy)');

  const menuItems = `[...document.querySelectorAll('[data-kit=menu] [data-kit=menuitem]')].filter(e => e.getClientRects().length).map(e => ({label: e.dataset.label, danger: e.classList.contains('danger')}))`;
  const closeMenu = async () => {
    await read(`[...document.querySelectorAll('[data-kit=menu]')].forEach(m => m.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))), true`);
    await page.waitFor(`${menuItems}.length === 0`, {what: 'the Menu closed'});
  };
  const rightClick = async id => {
    await read(`(r => { const b = r.getBoundingClientRect(); r.querySelector('button.main').dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, button: 2, clientX: b.left + 20, clientY: b.top + 8})); })(${row(id)}), true`);
    await sleep(200);
    return read(menuItems);
  };

  // ===== The Menu: right-click and ⋯, the same two items; none on a stock row.
  const expected = [{label: 'Export as file…', danger: false}, {label: 'Delete…', danger: true}];
  assert.deepEqual(await rightClick('my-reed'), expected, 'right-click: exactly Export as file… and Delete… (danger, last)');
  await closeMenu();
  assert.deepEqual(await rightClick('phase-77'), expected, 'the user\'s own copy of Phase 77 has the same Menu');
  await closeMenu();
  assert.deepEqual(await rightClick(stock), [], 'a stock row opens no Menu');
  assert.equal(await read(`!!${row(stock)}.querySelector('.sound-more')`), false, 'a stock row has no ⋯');
  await read(`${row('my-reed')}.querySelector('.sound-more').click(), true`); await sleep(200);
  assert.deepEqual(await read(menuItems), expected, '⋯ opens the same Menu');
  await closeMenu();
  console.log('ok a library row\'s right-click and ⋯ open the kit Menu with Export as file… and Delete…; stock rows have none');

  const choose = async (id, label) => {
    await rightClick(id);
    await read(`[...document.querySelectorAll('[data-kit=menu] [data-kit=menuitem]')].find(e => e.dataset.label === ${J(label)}).click(), true`);
  };
  const alerts = () => fake.state().then(s => s.alerts);

  // ===== Delete…: asked first, naming it and its track; declined, nothing changes.
  await fake.set({confirmAnswer: false});
  await choose('my-reed', 'Delete…'); await sleep(400);
  let asked = (await alerts()).at(-1);
  assert.equal(asked.message, 'Delete the instrument “My reed”?');
  assert.equal(asked.confirm, 'Delete');
  assert.match(asked.detail, /^Track 1 of this song plays it and will play the Piano instead, keeping its notes\. It goes to the Trash/);
  assert.ok(await read(`!!${row('my-reed')}`), 'declined: still there');
  assert.equal((await fake.commands()).filter(c => c.name === 'desktop_instrument_delete').length, 0);
  // Confirmed: gone from the list, the track on the Piano, said.
  await fake.set({confirmAnswer: true});
  await choose('my-reed', 'Delete…');
  await page.waitFor(`!${row('my-reed')}`, {what: 'the row gone'});
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.instruments?.[0] === 'note-piano'`, {what: 'the track on the Piano'});
  await page.waitFor(`(window.__noteSaid || []).some(e => e.text === '“My reed” was moved to the Trash. Track 1 now plays the Piano.')`, {what: 'the news'});
  asked = (await alerts()).at(-1);
  assert.equal(asked.message, 'Delete the instrument “My reed”?');
  assert.ok((await fake.commands()).some(c => c.name === 'desktop_instrument_delete_question' && c.args?.id === 'my-reed'), 'the words come from the app');
  console.log('ok Delete… asks first naming the instrument and its track; confirmed, it goes to the Trash and the track plays the Piano');

  // ===== A library notice: said once.
  const notice = '“Old reed” is no longer in your instruments, so its tracks play the Piano.';
  const saidCount = () => read(`(window.__noteSaid || []).filter(e => e.text === ${J(notice)}).length`);
  const lib2 = await read(`window.NoteDesktop.snapshot().library`);
  await fake.set({library: {...lib2, revision: lib2.revision + 1, notice: {serial: 7, text: notice}}});
  await page.waitFor(`(window.__noteSaid || []).some(e => e.text === ${J(notice)})`, {what: 'the library notice'});
  await fake.set({library: {...lib2, revision: lib2.revision + 2, notice: {serial: 7, text: notice}}});
  await sleep(300);
  assert.equal(await saidCount(), 1, 'the same notice is said once');
  console.log('ok a library notice is said once');

  // Export identifies the chosen row, while the file keeps the original name and instrument ID.
  await choose('phase-77', 'Export as file…');
  await page.waitFor(`(window.__noteSaid || []).some(e => e.text === 'Saved “Phase 77 (your copy)” as Desktop/Phase 77.noteinstrument.')`, {what: 'the export said'});
  const exported = (await fake.state()).instrumentFiles.files['/Users/me/Desktop/Phase 77.noteinstrument'];
  assert.equal(exported.id, 'phase-77');
  assert.equal(exported.name, 'Phase 77');
  console.log('ok Export as file… names the player’s copy and keeps its original filename');

  // An instrument no track plays: the question says only where it goes.
  await fake.set({confirmAnswer: false});
  await choose('phase-77', 'Delete…'); await sleep(300);
  assert.equal((await alerts()).at(-1).detail, 'It goes to the Trash, so you can still get it back from there.');
  await fake.set({confirmAnswer: true});

  // ===== Import: File → Import instrument file…, again (there already), and from Finder.
  await fake.set({instrumentFiles: {openSheet: '/Users/me/Desktop/Phase 77.noteinstrument'}});
  await choose('phase-77', 'Delete…');
  await page.waitFor(`!${row('phase-77')}`, {what: 'phase-77 deleted'});
  await read(`window.NoteDesktop.menu('import-instrument-file'), true`);
  await page.waitFor(`!!${row('phase-77')}`, {what: 'the imported row'});
  await page.waitFor(`(window.__noteSaid || []).some(e => e.text === 'Added “Phase 77” to your instruments.')`, {what: 'the import said'});
  await sleep(700); // the menu's repeat guard
  await read(`window.NoteDesktop.menu('import-instrument-file'), true`);
  await page.waitFor(`(window.__noteSaid || []).some(e => e.text === '“Phase 77” is in your instruments already.')`, {what: 'the second import said'});
  await fake.set({instrumentFiles: {files: {'/Users/me/Downloads/Tines.noteinstrument': {...exported, id: 'tines', name: 'Tines'}}, waiting: ['/Users/me/Downloads/Tines.noteinstrument']}});
  await page.waitFor(`!!${row('tines')}`, {what: 'the file from Finder imported by itself'});
  assert.equal((await fake.state()).instrumentFiles.waiting.length, 0);
  console.log('ok File → Import instrument file… adds it; the same file again is there already; a file from Finder joins by itself');
  console.log(JSON.stringify({accepted: true}));
});
