// Your own drum sounds (src/ui/drum-machine.ts, src-tauri/src/drop.rs), on the real
// desktop page and the fake host (headless, muted, no app window):
//   - the voice inspector: Load a sound… (the chooser), Replace…, Use the kit's sound; the sound's name in its window,
//     whole when it fits, cut in the middle only when it does not; undo of a sound set;
//   - the row's mark: your sound, missing (vermilion), loading; the display's words for each;
//   - a refused file (an MP3) is an alert in plain words; a missing sound reported once is a toast;
//   - the kit Menu: Built in, Your kits, Save kit as…; save, rename and delete (it asks first) your kits; the changed lamp;
//   - files dragged from Finder through the page's entry point (NoteDesktop.fileDrag) and the native routing (the fake's
//     drop.rs): the row under the pointer ringed, the display's line, a drop on a row vs elsewhere, several files;
//   - Drums popped out into its own window: the same, there.
//   node tests/desktop-ui/drums-sounds.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, ok = t => console.log('ok', t);
let checks = 0;
const check = (cond, what) => { assert.ok(cond, what); checks++; };
const BEAT = [[0, [0, 6, 8]], [2, [4, 12]], [4, [0, 2, 4, 6, 8, 10, 12, 14]], [11, [3, 7, 11, 15]]];

const launched = await launch({root: ROOT, width: 1440, height: 900});
const {page} = launched;
const errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
try {
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud', mute: false}); await sleep(900);
  const read = e => page.eval(e);
  await page.clickOn('#drums-toggle'); await page.waitFor(`__vizi.sidePanel.shows('drums') === 'docked'`); await sleep(800);
  for (const [v, steps] of BEAT) await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: v, steps, on: true}, gesture: null});
  await sleep(700);

  // Helpers on the page.
  const machine = () => read(`__fakeDesktop.state().loop?.drums ?? window.NoteDesktop.snapshot().drums?.machine`);
  const sampleOf = v => read(`(m => { const i = m?.voices[${v}]?.sample; return i == null ? null : m.samples[i].name; })(window.NoteDesktop.snapshot().drums?.machine)`);
  const own = v => read(`(e => e.hidden ? '' : e.dataset.state)(document.querySelectorAll('#side-panel .dm-vname')[${v}].querySelector('.dm-own'))`);
  const sound = () => read(`(l => l && {state: l.dataset.state, words: l.querySelector('.dm-sound-win .kit-sr')?.textContent || '', keys: [...l.querySelectorAll('.kit-key')].filter(b => !b.hidden).map(b => b.textContent)})(document.querySelector('#side-panel .dm-sound'))`);
  const displayNow = () => read(`document.querySelector('#side-panel .kit-display .kit-sr')?.textContent || ''`);
  // The display at rest (the pointer off every control: a touched control names itself there).
  const display = async () => { await page.mouse('mouseMoved', 1300, 300); await read(`document.activeElement?.blur?.(), true`); await sleep(120); return read(`document.querySelector('#side-panel .kit-display .kit-sr')?.textContent || ''`); };
  const choose = v => read(`document.querySelectorAll('#side-panel .dm-vname')[${v}].click(), true`);
  const key = async label => {
    const b = await read(`(b => { if (!b) return null; b.scrollIntoView({block: 'nearest'}); const r = b.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; })([...document.querySelectorAll('#side-panel .dm-sound .kit-key')].find(b => !b.hidden && b.textContent === ${J(label)}))`);
    assert.ok(b, 'the key ' + label); await sleep(100); await page.click(b.x, b.y);
  };
  const until = (test, what, timeout = 8000) => page.waitFor(test, {what, timeout});
  const alerts = () => fake.state().then(s => s.alerts);

  // ---- The inspector: Load a sound… (the chooser), the window, Replace…, undo, Use the kit's sound.
  await choose(11); await sleep(400);
  let s = await sound();
  check(s && s.state === 'kit' && /Kit’s sound/.test(s.words) && J(s.keys) === J(['Load a sound…']), 'a pad on the kit: "Kit’s sound", only Load a sound… ' + J(s));
  check(await own(11) === '', 'no mark on a pad playing the kit');
  await read(`__fakeDesktop.set({pick: {path: '/Users/me/Sounds/shaker-room-long-tail.wav'}})`);
  await key('Load a sound…');
  await until(`(m => m?.voices[11]?.sample != null)(window.NoteDesktop.snapshot().drums?.machine)`, 'the sound on Perc');
  await sleep(500);
  check((await fake.state()).pick.opened === 1, 'Load a sound… opened the chooser');
  check(await sampleOf(11) === 'shaker-room-long-tail.wav', 'Perc plays the chosen file');
  check(await own(11) === 'ready', 'the row wears the mark');
  s = await sound();
  check(s.state === 'yours' && s.words === 'Sound shaker-room-long-tail' && J(s.keys) === J(['Replace…', 'Use the kit’s sound']), 'the whole name in the window, Replace… and Use the kit’s sound ' + J(s));
  check(/sound shaker-room-long-tail\.wav/.test(await display()), 'the display names the sound ' + J(await display()));
  check(/Perc plays shaker-room-long-tail\.wav/.test(await read(`document.querySelector('#side-panel .kit-display').dataset.hintShown || ''`)) || /Perc/.test(await display()), 'the result said');
  await read(`__fakeDesktop.set({pick: {path: '/Users/me/Sounds/clap-07.wav'}})`);
  await key('Replace…');
  await until(`(m => m?.samples?.[m.voices[11].sample]?.name === 'clap-07.wav')(window.NoteDesktop.snapshot().drums?.machine)`, 'replaced');
  ok('Load a sound… and Replace… through the chooser; the mark; the whole name in its window');
  // Undo (the page's ⌘Z, the song's one history): the sound before.
  await page.key('z', 4); await until(`(m => m?.samples?.[m.voices[11].sample]?.name === 'shaker-room-long-tail.wav')(window.NoteDesktop.snapshot().drums?.machine)`, 'undone to the first sound');
  check(true, 'undo puts the sound before back'); ok('a sound set is one undo step');
  await sleep(300); await key('Use the kit’s sound');
  await until(`window.NoteDesktop.snapshot().drums?.machine?.voices[11]?.sample == null`, 'back to the kit');
  await sleep(400);
  check(await own(11) === '' && (await sound()).state === 'kit', 'Use the kit’s sound: no mark, the kit’s sound');
  ok('Use the kit’s sound');

  // ---- A long name: cut in the middle, only because it does not fit.
  const long = 'basement-snare-room-long-tail-take-number-07.wav';
  await read(`__fakeDesktop.set({pick: {path: '/x/${long}'}})`); await key('Load a sound…');
  await until(`window.NoteDesktop.snapshot().drums?.machine?.voices[11]?.sample != null`, 'the long one'); await sleep(500);
  s = await sound();
  const shown = s.words.replace(/^Sound /, '');
  check(shown.includes('…') && shown.startsWith('basement-snare') && shown.endsWith('07') && shown.length < long.length - 4, 'a long name keeps its start and its end ' + J(shown));
  const fits = await read(`(l => { const w = l.querySelector('.dm-sound-win'); return w.scrollWidth <= w.clientWidth + 1 && w.getBoundingClientRect().right <= l.getBoundingClientRect().right + 1; })(document.querySelector('#side-panel .dm-sound'))`);
  check(fits, 'the name stays in its window');
  ok('a long name: cut in the middle, kept in its window');

  // ---- Missing and loading; a refused file; a notice as a toast.
  await choose(2); await sleep(300);
  await read(`__fakeDesktop.set({pick: {path: '/x/clap-07.wav'}})`); await key('Load a sound…');
  await until(`window.NoteDesktop.snapshot().drums?.machine?.voices[2]?.sample != null`, 'clap on Snare'); await sleep(400);
  await fake.samples({missing: ['clap-07.wav'], loading: [long]});
  await read(`__fakeDesktop.set({drumNotice: 'clap-07.wav can’t be found, so its pad plays the kit’s sound.'})`);
  await sleep(900);
  check(await own(2) === 'missing' && (await sound()).state === 'missing', 'missing: the mark and the window in vermilion');
  check(J((await sound()).keys) === J(['Load a sound…', 'Use the kit’s sound']), 'missing: Load a sound… and Use the kit’s sound');
  check(/sound missing clap-07\.wav/.test(await display()) && /playing the kit’s snare/.test(await display()), 'the display: missing, playing the kit’s ' + J(await display()));
  check(await own(11) === 'loading', 'a loading sound: its mark faint');
  check(await read(`[...document.querySelectorAll('#note-toasts .note-toast')].some(t => /can’t be found/.test(t.textContent))`), 'the missing sound reported once, as a toast');
  await fake.samples({missing: [], loading: [], importing: [5]}); await sleep(600);
  check(await own(5) === 'loading', 'an import under way: the pad’s mark faint');
  await fake.samples({importing: []}); await sleep(400);
  const before = (await alerts()).length;
  await choose(6); await sleep(300);
  await read(`__fakeDesktop.set({pick: {path: '/x/song.mp3'}})`); await key('Load a sound…'); await sleep(900);
  const a = (await alerts()).slice(before);
  check(a.length === 1 && /MP3 files can’t go on a pad|MP3 files can't go on a pad/.test(a[0].message + ' ' + (a[0].detail || '')) && /WAV, AIFF or FLAC/.test(a[0].message + ' ' + (a[0].detail || '')), 'a refused MP3: an alert in plain words ' + J(a));
  check(await sampleOf(6) == null, 'the pad keeps the kit');
  ok('missing and loading; a refused file is an alert; a notice is a toast');

  // ---- The kit Menu: built in, yours, save, rename, delete; the changed lamp.
  await read(`__fakeDesktop.set({drumNotice: null})`);
  const lamp = () => read(`!!document.querySelector('#side-panel .kit-picker .picker-lamp.on')`);
  const kitLabel = () => read(`document.querySelector('#side-panel .kit-picker').getAttribute('aria-label')`);
  check(await lamp(), 'pads changed since the kit was loaded: the lamp lit');
  const openKits = async () => { await read(`document.querySelector('#side-panel .kit-picker').scrollIntoView({block: 'nearest'}), true`); await sleep(150); await page.clickOn('#side-panel .kit-picker'); await until(`!!document.querySelector('.kit-pop [role=menu][aria-label=Kit]')`, 'the kit Menu'); await sleep(200); };
  const menuRows = () => read(`[...document.querySelectorAll('.kit-pop [role=menu] [data-kit=menuitem]')].map(r => r.dataset.label)`);
  const menuTitles = () => read(`[...document.querySelectorAll('.kit-pop [role=menu] .menu-title')].map(t => t.textContent)`);
  const pick = async label => { const b = await read(`(r => { const b = r.getBoundingClientRect(); return {x: b.left + b.width / 2, y: b.top + b.height / 2}; })([...document.querySelectorAll('.kit-pop [data-kit=menuitem]')].find(r => r.dataset.label === ${J(label)}))`); await page.click(b.x, b.y); await sleep(400); };
  await openKits();
  let rowsNow = await menuRows();
  check(J(await menuTitles()) === J(['Built in']) && rowsNow.includes('Basement') && rowsNow.includes('Save kit as…') && rowsNow.at(-1) === 'Import kit…' && rowsNow.length === 6, 'the kit Menu: the built-in kits, then Save kit as…, Import kit… ' + J(rowsNow));
  await pick('Save kit as…');
  check(await read(`!!document.querySelector('#side-panel .dm-kit-name input') && document.querySelector('#side-panel .kit-picker').hidden`), 'Save kit as…: the picker becomes a name field');
  await read(`(i => { i.value = 'Garage tape'; return true; })(document.querySelector('#side-panel .dm-kit-name input'))`);
  await page.key('Enter'); await sleep(900);
  check((await fake.state()).userKits.map(k => k.name).includes('Garage tape'), 'the kit saved');
  check(/Kit: Garage tape$/.test(await kitLabel()) && !(await lamp()), 'the picker names your kit; nothing changed since: no lamp ' + J(await kitLabel()));
  // A change: the lamp.
  await choose(0); await sleep(200);
  await read(`__fakeDesktop.set({pick: {path: '/x/kick-dusty.aiff'}})`); await key('Load a sound…');
  await until(`window.NoteDesktop.snapshot().drums?.machine?.voices[0]?.sample != null`, 'kick'); await sleep(500);
  check(await lamp() && /changed/.test(await kitLabel()), 'changed since it was saved: the lamp lit');
  // Save kit: offered for your kit, changed; it saves in place and the lamp goes out.
  await openKits();
  let saveRows = await menuRows();
  check(saveRows.slice(-3).join('|') === 'Save kit|Save kit as…|Import kit…', 'your kit, changed: Save kit above Save kit as… ' + J(saveRows));
  const kitsBefore = (await fake.state()).userKits.length;
  await pick('Save kit'); await sleep(700);
  check(!(await lamp()) && /Kit: Garage tape$/.test(await kitLabel()), 'Save kit: the lamp goes out, the kit still named');
  check((await fake.state()).userKits.length === kitsBefore && (await fake.state()).userKits[0].sound.voices[0].sample?.name === 'kick-dusty.aiff', 'saved in place: no new kit, its pads now');
  check(await read(`[...document.querySelectorAll('#note-toasts .note-toast')].some(t => /Garage tape saved/.test(t.textContent))`), 'a toast: Garage tape saved');
  await openKits();
  check(!(await menuRows()).includes('Save kit'), 'kept: no Save kit');
  await page.key('Escape'); await sleep(200);
  // A built-in kit is never saved over: the engine refuses it in plain words.
  const refusedStock = await read(`window.NoteDesktop.send({type: 'drumSample', action: {kind: 'updateKit', id: 'note-kit-boom'}}).then(() => '', e => String(e?.message ?? e))`);
  check(/Built-in kits can.t be changed/.test(refusedStock), 'saving over a built-in kit is refused ' + J(refusedStock));
  await openKits();
  check(J(await menuTitles()) === J(['Built in', 'Your kits']) && (await menuRows()).includes('Garage tape'), 'Your kits in the Menu');
  // Rename: your kit's own Menu, on its row's right-click.
  const at = await read(`(r => { const b = r.getBoundingClientRect(); return {x: b.left + 20, y: b.top + b.height / 2}; })([...document.querySelectorAll('.kit-pop [data-kit=menuitem]')].find(r => r.dataset.label === 'Garage tape'))`);
  await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: at.x, y: at.y, button: 'right', clickCount: 1});
  await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: at.x, y: at.y, button: 'right', clickCount: 1}); await sleep(400);
  check(J(await menuRows()) === J(['Rename…', 'Export kit…', 'Delete kit…']), 'your kit’s own Menu: Rename…, Export kit…, Delete kit ' + J(await menuRows()));
  await pick('Rename…');
  await read(`(i => { i.value = 'Garage tape loud'; return true; })(document.querySelector('#side-panel .dm-kit-name input'))`);
  await page.key('Enter'); await sleep(900);
  check((await fake.state()).userKits.some(k => k.name === 'Garage tape loud'), 'renamed');
  // Esc puts the name back.
  await openKits(); await pick('Save kit as…');
  await page.key('Escape'); await sleep(500);
  check((await fake.state()).userKits.length === 1 && !(await read(`!!document.querySelector('#side-panel .dm-kit-name')`)), 'Esc: nothing saved');
  // A built-in kit, then yours again.
  await openKits(); await pick('Boom'); await sleep(500);
  check(/Kit: Boom/.test(await kitLabel()), 'a built-in kit chosen');
  // A built-in kit, changed: only Save kit as….
  await fake.send({type: 'drum', edit: {kind: 'setVoice', voice: 1, change: {level: .4}}, gesture: null}); await sleep(600);
  check(await lamp(), 'a built-in kit, changed: the lamp');
  await openKits();
  const stockRows = await menuRows();
  check(!stockRows.includes('Save kit') && stockRows.at(-2) === 'Save kit as…' && stockRows.at(-1) === 'Import kit…', 'a built-in kit, changed: only Save kit as… ' + J(stockRows));
  await page.key('Escape'); await sleep(200);
  await openKits(); await pick('Garage tape loud'); await sleep(700);
  check(/Kit: Garage tape loud$/.test(await kitLabel()) && await sampleOf(0) === 'kick-dusty.aiff' && await sampleOf(2) === 'clap-07.wav' && await sampleOf(3) === null, 'your kit loaded: its pads as last saved (your sounds and the kit’s) ' + J(await kitLabel()));
  // Delete: asks first; Cancel keeps it.
  await read(`__fakeDesktop.set({confirmAnswer: false})`);
  const n0 = (await alerts()).length;
  await openKits(); await read(`(r => r.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, clientX: r.getBoundingClientRect().left + 20, clientY: r.getBoundingClientRect().top + 8})))([...document.querySelectorAll('.kit-pop [data-kit=menuitem]')].find(r => r.dataset.label === 'Garage tape loud'))`); await sleep(300);
  await pick('Delete kit…'); await sleep(500);
  let asked = (await alerts()).slice(n0);
  check(asked.length === 1 && asked[0].confirm === 'Delete' && /Delete the kit “Garage tape loud”\?/.test(asked[0].message) && /It goes to the Trash/.test(J(asked[0])), 'Delete kit asks first, and says where it goes ' + J(asked));
  check((await fake.state()).userKits.length === 1, 'Cancel: the kit stays');
  await read(`__fakeDesktop.set({confirmAnswer: true})`);
  await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: 120, y: 112, button: 'right', clickCount: 1}).catch(() => {});
  await read(`document.querySelector('#side-panel .kit-picker').scrollIntoView({block: 'nearest'}), true`); await sleep(150);
  const pk = await page.box('#side-panel .kit-picker');
  await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: pk.x, y: pk.y, button: 'right', clickCount: 1});
  await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: pk.x, y: pk.y, button: 'right', clickCount: 1}); await sleep(400);
  check(J(await menuRows()) === J(['Rename…', 'Export kit…', 'Delete kit…']), 'the picker’s right-click while it shows your kit: its Menu');
  await pick('Delete kit…'); await sleep(800);
  check((await fake.state()).userKits.length === 0 && !/Garage tape/.test(await kitLabel()), 'deleted');
  ok('the kit Menu: built in, yours; Save kit as… in place; rename; delete asks first; the changed lamp');

  // ---- Files dragged from Finder.
  const rowPoint = v => read(`(n => { const r = n.getBoundingClientRect(), c = document.getElementById('dm-cell-${v}-9').getBoundingClientRect(); return {x: c.left + 4, y: r.top + r.height / 2}; })(document.querySelectorAll('#side-panel .dm-vname')[${v}])`);
  const ring = () => read(`(r => r && (b => [b.left, b.top, b.right, b.bottom].map(Math.round))(r.getBoundingClientRect()))(document.querySelector('#side-panel .dm-drop-ring'))`);
  const targets = () => fake.state().then(s => s.dropTargets);
  await read(`document.querySelector('#side-panel .kit-scroller > .scroll').scrollTop = 0, true`); await sleep(300);
  let p0 = await rowPoint(1);
  await fake.nativeDrag('enter', p0.x, p0.y, ['/Users/me/Sounds/rim-shot.wav']); await sleep(200);
  check((await targets()).main === 1 && await ring(), 'over Rim: the row ringed, its row named to the native side');
  check(/drop to load Rim/.test(await displayNow()) && /rim-shot\.wav plays on Rim/.test(await displayNow()), 'the display: drop to load Rim · rim-shot.wav plays on Rim ' + J(await displayNow()));
  const r1 = await ring(), nb = await read(`(b => [b.left, b.top, b.right, b.bottom])(document.querySelectorAll('#side-panel .dm-vname')[1].getBoundingClientRect())`), cell15 = await read(`(b => [b.left, b.top, b.right, b.bottom])(document.getElementById('dm-cell-1-15').getBoundingClientRect())`);
  check(r1[0] < nb[0] && r1[2] > cell15[2] && r1[1] < nb[1] && r1[3] > nb[3], 'the ring wraps the row’s name and its steps');
  // Off the grid (over the scene): no row.
  await fake.nativeDrag('over', 1100, 400); await sleep(200);
  check((await targets()).main === null && !(await ring()), 'off the grid: no ring, no row');
  // Back on a row, and a drop: the pad takes the first file.
  p0 = await rowPoint(1); await fake.nativeDrag('over', p0.x, p0.y); await sleep(150);
  const voice = await fake.nativeDrag('drop', p0.x, p0.y);
  check(voice === 1, 'the drop went on Rim');
  await until(`(m => m?.samples?.[m.voices[1]?.sample]?.name === 'rim-shot.wav')(window.NoteDesktop.snapshot().drums?.machine)`, 'rim-shot on Rim');
  check(!(await ring()), 'the ring goes with the drop');
  ok('a file held over a row: ring, the display’s line; a drop on the row sets its pad');
  // A drop elsewhere: as before (an instrument from the recording); the pads untouched.
  const drops0 = (await fake.state()).makerDrops || 0;
  await fake.nativeDrag('enter', 1100, 300, ['/Users/me/Sounds/porch-guitar.wav']); await sleep(150);
  await fake.nativeDrag('drop', 1100, 300); await sleep(400);
  check(((await fake.state()).makerDrops || 0) === drops0 + 1, 'a drop over the scene makes an instrument, as before');
  check(await sampleOf(1) === 'rim-shot.wav', 'the pads untouched');
  // Several files on a row: the first, and said so.
  p0 = await rowPoint(4);
  await fake.nativeDrag('enter', p0.x, p0.y, ['/a/hat-1.wav', '/a/hat-2.wav', '/a/hat-3.wav']); await sleep(150);
  await fake.nativeDrag('drop', p0.x, p0.y); await sleep(600);
  check(await sampleOf(4) === 'hat-1.wav', 'several files: the first goes on the row');
  const hint = await read(`document.querySelector('#side-panel .kit-display').dataset.hintShown || ''`);
  check(/hat-1\.wav/.test(await displayNow()) && /first of the 3 files|2 not used/.test(await displayNow()), 'and the display says only the first was used ' + J(await displayNow()) + ' ' + J(hint));
  // Leave: nothing named.
  await fake.nativeDrag('enter', p0.x, p0.y, ['/a/x.wav']); await sleep(100); await fake.nativeDrag('leave'); await sleep(150);
  check((await targets()).main === null && !(await ring()), 'a leave: no ring, no row');
  // A refused file dropped on a row: an alert.
  const b2 = (await alerts()).length;
  p0 = await rowPoint(7); await fake.nativeDrag('enter', p0.x, p0.y, ['/a/loop.mp3']); await sleep(150); await fake.nativeDrag('drop', p0.x, p0.y); await sleep(900);
  check((await alerts()).slice(b2).some(x => /MP3/.test(x.message + (x.detail || ''))), 'a refused file dropped on a row: an alert');
  // A drop the engine could not take (the native side says refused): a toast, and no row left named.
  p0 = await rowPoint(2); await fake.nativeDrag('enter', p0.x, p0.y, ['/a/late-clap.wav']); await sleep(150); await fake.nativeDrag('refused', null, null); await sleep(200);
  check(await read(`[...document.querySelectorAll('#note-toasts .note-toast')].some(t => /NOTE couldn’t take “late-clap.wav” just now/.test(t.title))`) && !(await ring()), 'a drop the engine could not take: a toast');
  await fake.nativeDrag('leave');
  ok('a drop elsewhere makes an instrument; several files; leave; a refused drop');

  // ---- Popped out: the same in its own window.
  await page.clickOn('#side-panel-pop-out'); await page.waitFor(`__vizi.sidePanel.shows('drums') === 'floating'`, {what: 'Drums floating'});
  const w = await openPanelWindow(launched, 'drums', {width: 1100, height: 760}, {}, `!!document.querySelector('#side-panel:not([hidden]) .dm-grid')`);
  await w.send('Emulation.setDeviceMetricsOverride', {width: 1100, height: 760, deviceScaleFactor: 1, mobile: false}); await sleep(1200);
  check(await w.eval(`(e => !e.hidden && e.dataset.state)(document.querySelectorAll('#side-panel .dm-vname')[1].querySelector('.dm-own'))`) === 'ready', 'the window’s rows wear the marks');
  const wp = await w.eval(`(n => { const r = n.getBoundingClientRect(), c = document.getElementById('dm-cell-8-9').getBoundingClientRect(); return {x: c.left + 4, y: r.top + r.height / 2}; })(document.querySelectorAll('#side-panel .dm-vname')[8])`);
  await w.eval(`__fakeDesktop.nativeDrag('enter', ${wp.x}, ${wp.y}, ['/a/tom-hi.flac'])`); await sleep(400);
  check(await w.eval(`!!document.querySelector('#side-panel .dm-drop-ring')`), 'in the window: the row ringed');
  check((await fake.state()).dropTargets['drums'] === 8, 'the window named its row ' + J((await fake.state()).dropTargets));
  check(/drop to load High tom/.test(await w.eval(`document.querySelector('#side-panel .kit-display .kit-sr')?.textContent || ''`)), 'the window’s display says it');
  await w.eval(`__fakeDesktop.nativeDrag('drop', ${wp.x}, ${wp.y})`);
  await until(`(m => m?.samples?.[m.voices[8]?.sample]?.name === 'tom-hi.flac')(window.NoteDesktop.snapshot().drums?.machine)`, 'tom-hi on High tom (from the window)');
  // Elsewhere in the window: nothing (a panel's window makes no instrument).
  const d1 = (await fake.state()).makerDrops || 0;
  await w.eval(`__fakeDesktop.nativeDrag('enter', 1060, 740, ['/a/x.wav'])`); await sleep(150); await w.eval(`__fakeDesktop.nativeDrag('drop', 1060, 740)`); await sleep(300);
  check(((await fake.state()).makerDrops || 0) === d1, 'a drop elsewhere in the window: nothing');
  // The inspector in the window: Use the kit's sound.
  await w.eval(`document.querySelectorAll('#side-panel .dm-vname')[8].click(), true`); await sleep(400);
  const ws = await w.eval(`(l => ({state: l.dataset.state, keys: [...l.querySelectorAll('.kit-key')].filter(b => !b.hidden).map(b => b.textContent)}))(document.querySelector('#side-panel .dm-sound'))`);
  check(ws.state === 'yours' && J(ws.keys) === J(['Replace…', 'Use the kit’s sound']), 'the window’s inspector ' + J(ws));
  await w.eval(`[...document.querySelectorAll('#side-panel .dm-sound .kit-key')].find(b => b.textContent === 'Use the kit’s sound').click(), true`);
  await until(`window.NoteDesktop.snapshot().drums?.machine?.voices[8]?.sample == null`, 'cleared from the window');
  w.close();
  ok('popped out: marks, the drag ring and line, a drop on a row, the inspector');
  check(!errors.length, 'no page errors: ' + errors.join('; '));
  console.log(`PASS drums sounds: ${checks} checks`);
} finally { launched.close(); }
