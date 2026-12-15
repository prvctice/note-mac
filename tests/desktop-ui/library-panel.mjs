// The Library panel (src/ui/panels/library-panel.ts; docs/ui-pass/PLAN.md stage 8) on the real desktop page and the fake
// desktop host, then on the website (no host): muted headless Chrome, its own $TMPDIR profile, no window, no sound.
// tests/desktop-ui/songs.mjs and export.mjs walk the song actions themselves; this checks the panel as approved:
//   - Its door: the rail's Library docks it (aria-expanded, aria-controls), focus on the open song's row; again, it
//     closes. It pops out (stage H: pop-windows.mjs).
//   - The tools: the Field "Find a song" and the one primary key, New song, in the deal's selection ink.
//   - The rows: one line each, the name and when it changed (a left-aligned column), the open song lit with its lamp
//     in the deal's ink; Export and the more key on the open and the pointed row only, keeping their room on the others;
//     a long name ends in an ellipsis and overlaps nothing.
//   - The Menus: the more key's (Rename, Duplicate song, Export audio… ⇧⌘E, Export MIDI… ⌥⇧⌘E, Export universal folder…, Export video…, Delete song in the danger ink, after a
//     separator), the same at a right-click and on the ContextMenu key; Export's (the formats, a lit dot on the one used
//     last, a separator, MIDI).
//   - The display: at rest `song`, its length, tempo and key, the song's shape on the screen; a touched row reads its name and
//     when it changed; the hint (one song: what New song does).
//   - Search: the rows narrow as you type; none: one quiet line. Up, Down, Home and End travel between the rows.
//   - Thirty songs: the list scrolls inside itself under the tools (its thumb shows, its view ends on a whole row),
//     at 1728 × 1080 and at 1440 × 900 with the Tracks band open; narrow, the changed column steps out and nothing is
//     wider than the panel.
//   - In two deals (sunny, pink) its inks are the deal's, so none is fixed.
//   - The website has no Library panel: its Library is still the older card.
//   node tests/desktop-ui/library-panel.mjs        (needs the TypeScript build)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const ok = text => console.log('ok', text);
const J = JSON.stringify;
let page, close;
const errors = [];
async function browser(width = 1728, height = 1080) {
  close?.();
  ({page, close} = await launch({root: ROOT, width, height}));
  page.on(m => {
    if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
  });
}
const read = expression => page.eval(expression);
const shows = () => read(`__vizi.sidePanel.shows('library')`);
const status = () => read(`document.getElementById('side-panel-status').textContent`);
const ROW = '#side-panel .lib-row', NEW = '#side-panel .lib-tools > button';
const hex = c => `rgb(${[1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16)).join(', ')})`;
const untouched = async () => { await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1600, 300); await sleep(250); };
const rowBox = i => read(`(r => ({x: r.left + 60, y: r.top + r.height / 2, r: r.right, l: r.left}))(document.querySelectorAll(${J(ROW)})[${i}].getBoundingClientRect())`);
const keysShown = () => read(`[...document.querySelectorAll(${J(ROW + ' .row-keys')})].map(k => getComputedStyle(k).visibility)`);
const menu = () => read(`(m => m ? {label: m.getAttribute('aria-label'), items: [...m.querySelectorAll('[role^=menuitem], [role=separator]')].map(i => i.getAttribute('role') === 'separator' ? '-' : i.textContent),
  checked: [...m.querySelectorAll('[aria-checked=true]')].map(i => i.textContent), keys: [...m.querySelectorAll('[aria-keyshortcuts]')].map(i => i.getAttribute('aria-keyshortcuts')),
  danger: [...m.querySelectorAll('.danger')].map(i => i.textContent)} : null)(document.querySelector('.kit-pop [role=menu]'))`);
const DAY = 86400000;
/** The songs' store for the fake: the open one, then n - 1 others, one with a very long name. */
function store(n) {
  const now = Date.now(), songs = [{id: 'song-1', name: null, created: now - 3600000, modified: now - 1800000, firstTake: now - 3600000, document: null}];
  for (let i = 1; i < n; i++) songs.push({id: 'song-' + (i + 1), name: i === 1 ? 'Late night organ idea for the bridge, slower, with the tape on and the room far away' : 'Sketch ' + (i + 1),
    created: now - DAY * (i + 1), modified: now - DAY * i, firstTake: now - DAY * (i + 1), document: i === 2 ? null : SONG});
  return {current: 'song-1', songs, trash: [], next: n + 1};
}
async function desktop(deal, {n = 5, width = 1728, height = 1080} = {}) {
  await browser(width, height);
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=' + deal, mute: false}); await sleep(1200);
  await fake.set({loop: SONG, songs: store(n)}); await sleep(300);
  await page.clickOn('#kb-collapse'); await sleep(500);
  return fake;
}
// Close it (wait until it has left), and open it again: the list is read again as it opens.
const reopen = async () => { await read(`document.getElementById('library-toggle').click()`); await page.waitFor(`!document.querySelector('.lib-page')?.isConnected`, {what: 'the Library gone'}); await open(); };
const open = async () => {
  await page.clickOn('#library-toggle');
  await page.waitFor(`document.getElementById('library-toggle').getAttribute('aria-expanded') === 'true' && (p => Math.abs(p.getBoundingClientRect().left - 14) < 1)(document.getElementById('side-panel'))`, {what: 'the Library in place'});
  await page.waitFor(`document.querySelectorAll(${J(ROW)}).length > 0 && !document.querySelector(${J(NEW)}).disabled`, {what: 'the rows'});
  await sleep(300);
};

try {
  // ======================================================================== desktop, the sunny deal
  const fake = await desktop('sunny');
  // ---- The door.
  assert.equal(await shows(), null);
  await open();
  assert.equal(await shows(), 'docked', 'the rail\'s Library docks the Library panel');
  assert.deepEqual(await read(`['aria-expanded', 'aria-controls'].map(a => document.getElementById('library-toggle').getAttribute(a))`), ['true', 'side-panel']);
  assert.equal(await read(`document.getElementById('side-panel-title').textContent`), 'Library');
  assert.equal(await read(`document.getElementById('side-panel-pop-out').hidden`), false, 'the Library pops out (stage H)');
  assert.equal(await read(`document.getElementById('panel-audio')`), null, 'no older card: it is gone');
  assert.equal(await read(`document.activeElement === document.querySelector(${J(ROW + '.lit > .main')})`), true, 'focus on the open song\'s row');
  await page.clickOn('#library-toggle'); await sleep(500);
  assert.equal(await shows(), null, 'again: it closes');
  await page.waitFor(`!document.querySelector('.lib-page')?.isConnected`, {what: 'the view gone with it'});
  await open();
  ok('the door: the rail\'s Library docks it, focus on the open song, again closes it; no pop out');

  // ---- The tools and the rows.
  const sel = await read(`import('/src/ui/kit.js').then(m => m.selectionInk())`);
  assert.deepEqual(await read(`[document.querySelector('#side-panel .lib-tools input').getAttribute('aria-label'), document.querySelector('#side-panel .lib-tools input').placeholder,
    document.querySelector(${J(NEW)}).textContent, document.querySelectorAll('#side-panel .kit-key.primary').length]`), ['Find a song', 'Find a song', 'New song', 1], 'the Field and the one primary key');
  assert.equal(await read(`getComputedStyle(document.querySelector(${J(NEW)})).backgroundColor`), hex(sel), 'New song solid in the deal\'s selection ink');
  const rows = await read(`[...document.querySelectorAll(${J(ROW)})].map(r => ({name: r.querySelector('.name').textContent, meta: r.querySelector('.meta').textContent, lit: r.classList.contains('lit'),
    pressed: r.querySelector('.main').getAttribute('aria-pressed'), label: r.querySelector('.main').getAttribute('aria-label')}))`);
  assert.equal(rows.length, 5);
  assert.deepEqual(rows.map(r => r.lit), [true, false, false, false, false], 'the open song first, lit');
  assert.equal(rows[0].label, rows[0].name + ', the open song'); assert.equal(rows[1].label, 'Open ' + rows[1].name);
  assert.match(rows[0].meta, /^Changed /); assert.equal(rows[1].meta, 'Changed yesterday'); assert.equal(rows[2].meta, 'Empty');
  assert.deepEqual(await read(`(r => [getComputedStyle(r.querySelector('.name')).color, getComputedStyle(r.querySelector('.lamp')).backgroundColor, getComputedStyle(r.querySelector('.name')).fontWeight])(document.querySelector(${J(ROW + '.lit')}))`),
    [hex(sel), hex(sel), '500'], 'the open row: name and lamp in the selection ink, 14/500');
  // The changed column: left-aligned, one x for every row.
  assert.equal(await read(`new Set([...document.querySelectorAll(${J(ROW + ' .meta')})].map(m => Math.round(m.getBoundingClientRect().left))).size`), 1, 'the times scan down one column');
  // The keys: on the open row; on the pointed row; their room kept on the others.
  await untouched();
  assert.deepEqual(await keysShown(), ['visible', 'hidden', 'hidden', 'hidden', 'hidden'], 'keys on the open row only');
  const b2 = await rowBox(2); await page.mouse('mouseMoved', b2.x, b2.y); await sleep(200);
  assert.deepEqual(await keysShown(), ['visible', 'hidden', 'visible', 'hidden', 'hidden'], 'and on the pointed row');
  assert.deepEqual(await read(`[...document.querySelectorAll(${J(ROW)})[2].querySelectorAll('.row-keys > button')].map(b => [b.getAttribute('aria-label'), b.classList.contains('compact')])`),
    [['Export ' + rows[2].name, true], ['Options for ' + rows[2].name, true]], 'Export and the more key, compact');
  assert.equal(await read(`new Set([...document.querySelectorAll(${J(ROW + ' .row-keys')})].map(k => Math.round(k.getBoundingClientRect().right) + ':' + Math.round(k.getBoundingClientRect().width))).size`), 1, 'the keys keep their room on every row');
  // A long name ends in an ellipsis and overlaps nothing.
  const long = await read(`(r => { const n = r.querySelector('.name'), m = r.querySelector('.meta').getBoundingClientRect(), k = r.querySelector('.row-keys').getBoundingClientRect(), b = n.getBoundingClientRect();
    return {cut: n.scrollWidth > n.clientWidth, ellipsis: getComputedStyle(n).textOverflow, clear: b.right <= m.left && m.right <= k.left, oneLine: b.height < 24}; })(document.querySelectorAll(${J(ROW)})[1])`);
  assert.deepEqual(long, {cut: true, ellipsis: 'ellipsis', clear: true, oneLine: true}, 'a long name ends in an ellipsis on one line, clear of its time and keys');
  ok('the tools and the rows: one primary key, the open song lit in the deal\'s ink, a column of times, keys on the open and pointed rows keeping their room, a long name cut cleanly');

  // ---- The display.
  await untouched();
  assert.match(await status(), new RegExp(`^song ${rows[0].name}, length \\d+ bars?, tempo \\d+, key \\S+`), 'at rest: the open song, its length, tempo and key');
  // The foot screen: the open song's shape from the looper (two tracks' notes over its bars).
  assert.match(await read(`document.querySelector('#side-panel .kit-display').dataset.graphic || ''`), /^song bars \d+ tracks 2 notes [1-9]\d* /, 'the screen draws the open song\'s tracks and notes');
  await page.mouse('mouseMoved', b2.x, b2.y); await sleep(200);
  assert.equal(await status(), `${rows[2].name.toLowerCase()} ${rows[2].meta}`, 'a touched row reads its name and when it changed');
  await fake.set({songs: store(1)}); await reopen();
  await untouched();
  assert.match(await status(), /, New song keeps this one and starts another\.$/, 'one song: the hint says what New song does');
  await fake.set({songs: store(5)}); await reopen();
  ok('the display: the open song, its length, tempo and key at rest, its shape on the screen; a touched row; the one-song hint');

  // ---- The Menus.
  await page.mouse('mouseMoved', b2.x, b2.y); await sleep(150);
  await read(`document.querySelectorAll(${J(ROW)})[2].querySelector('[aria-label^="Options for "]').click(), true`); await sleep(200);
  const more = {label: 'Options for ' + rows[2].name, items: ['Rename', 'Duplicate song', 'Version history…', 'Export audio…', 'Export MIDI…', 'Export universal folder…', 'Export DAWproject…', 'Export video…', '-', 'Delete song'], checked: [], keys: ['⇧⌘E', '⌥⇧⌘E'], danger: ['Delete song']};
  assert.deepEqual(await menu(), more, 'the more key: Rename, the exports with their keys, then Delete in the danger ink');
  assert.equal(await read(`document.querySelectorAll(${J(ROW)})[2].querySelector('[aria-label^="Options for "]').getAttribute('aria-expanded')`), 'true');
  await page.key('Escape'); await sleep(150);
  assert.equal(await menu(), null);
  // A right-click on the row: the same Menu at the pointer.
  await page.mouse('mousePressed', b2.x + 100, b2.y, {button: 'right', buttons: 2}); await page.mouse('mouseReleased', b2.x + 100, b2.y, {button: 'right', buttons: 2}); await sleep(200);
  assert.deepEqual(await menu(), more, 'a right-click opens the same Menu');
  const at = await read(`(m => [Math.round(m.left), Math.round(m.top)])(document.querySelector('.kit-pop').getBoundingClientRect())`);
  assert.deepEqual(at, [Math.round(b2.x + 100), Math.round(b2.y)], 'at the pointer');
  await page.key('Escape'); await sleep(150);
  // The ContextMenu key on a focused row: the same Menu, its first item focused.
  await read(`document.body.classList.add('keyboard-navigation'), document.querySelectorAll(${J(ROW)})[2].querySelector('.main').focus(), true`);
  await page.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'F10', code: 'F10', windowsVirtualKeyCode: 121, modifiers: 8}); await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'F10', code: 'F10', windowsVirtualKeyCode: 121, modifiers: 8}); await sleep(200);
  assert.deepEqual(await menu(), more, '⇧F10 opens it too');
  assert.equal(await read(`document.activeElement.textContent`), 'Rename', 'from the keyboard, on its first item');
  await page.key('Escape'); await sleep(150);
  // Export: the formats, a lit dot on the one used last, MIDI.
  await read(`localStorage.setItem('note.export-format.v1', 'flac'), true`);
  await page.mouse('mouseMoved', b2.x, b2.y); await sleep(150);
  await read(`document.querySelectorAll(${J(ROW)})[2].querySelector('[aria-label^="Export "]').click(), true`); await sleep(200);
  assert.deepEqual(await menu(), {label: 'Export ' + rows[2].name + ' as', items: ['WAV', 'AIFF', 'FLAC', 'M4A', 'MP3', '-', 'MIDI', 'Universal folder (stems + MIDI)', 'Editable project (.dawproject)', 'Video…'], checked: ['FLAC'], keys: [], danger: []}, 'Export: the formats, the last used lit, then MIDI, Stems and Video');
  assert.equal(await read(`document.querySelectorAll('.kit-pop [role=menuitemradio]').length`), 5, 'the formats are a choice');
  await page.key('Escape'); await sleep(150);
  ok('the Menus: more (and right-click, ⇧F10) with Rename, the two exports and Delete in the danger ink; Export with the last format lit and MIDI');

  // ---- Search, and the keys between rows.
  const find = async text => { await read(`(i => { i.focus(); i.value = ${J(text)}; i.dispatchEvent(new Event('input', {bubbles: true})); })(document.querySelector('#side-panel .lib-tools input')), true`); await sleep(200); };
  const visible = () => read(`[...document.querySelectorAll(${J(ROW)})].filter(r => !r.hidden).map(r => r.querySelector('.name').textContent)`);
  await find('sketch');
  assert.deepEqual(await visible(), rows.filter(r => /sketch/i.test(r.name)).map(r => r.name), 'the rows narrow as you type');
  await find('zebra');
  assert.deepEqual(await visible(), []);
  assert.equal(await read(`(e => !e.hidden && e.textContent)(document.querySelector('#side-panel .lib-empty'))`), 'No song has that name. Try another, or clear the search.', 'none: what to do, in one quiet line');
  await find('');
  assert.equal((await visible()).length, 5, 'cleared: every song');
  await read(`document.querySelector(${J(ROW)} + ' > .main').focus(), true`);
  const focused = () => read(`document.activeElement.closest('.lib-row')?.querySelector('.name')?.textContent`);
  await page.key('ArrowDown'); assert.equal(await focused(), rows[1].name, 'Down');
  await page.key('End'); assert.equal(await focused(), rows[4].name, 'End');
  await page.key('ArrowUp'); assert.equal(await focused(), rows[3].name, 'Up');
  await page.key('Home'); assert.equal(await focused(), rows[0].name, 'Home');
  ok('search narrows the rows (none: one quiet line); Up, Down, Home and End travel between them');

  // ---- Thirty songs: the list scrolls inside itself, the tools stay.
  await fake.set({songs: store(30)}); await reopen();
  const scroll = () => read(`(s => ({h: s.clientHeight, sh: s.scrollHeight, thumb: !s.parentElement.querySelector('.thumb.v').hidden, body: (b => b.scrollHeight <= b.clientHeight + 1)(document.getElementById('side-panel-body')),
    whole: (() => { const v = s.getBoundingClientRect(); return [...s.querySelectorAll('.kit-row')].map(r => r.getBoundingClientRect()).every(r => r.bottom <= v.bottom + .5 || r.top >= v.bottom - .5); })(),
    tools: Math.round(document.querySelector('#side-panel .lib-tools').getBoundingClientRect().top)}))(document.querySelector('#side-panel .lib-scroller > .scroll'))`);
  const s30 = await scroll();
  assert.ok(s30.sh > s30.h && s30.thumb && s30.body && s30.whole, 'thirty songs scroll inside the list, its thumb showing, its view ending on a whole row: ' + J(s30));
  await read(`document.querySelector('#side-panel .lib-scroller > .scroll').scrollTop = 300, true`); await sleep(200);
  assert.equal((await scroll()).tools, s30.tools, 'the tools stay');
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(600);
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`, {what: 'the band'}); await sleep(900);
  const s1440 = await scroll();
  assert.ok(s1440.sh > s1440.h && s1440.thumb && s1440.body && s1440.h >= 4 * 40, '1440 × 900 with the band open: the list scrolls, four rows or more show: ' + J(s1440));
  await page.clickOn('#tracks-toggle'); await sleep(900);
  ok('thirty songs scroll inside the list (whole rows, its thumb), the tools stay; at 1440 × 900 with the band open too');

  // ---- Narrow: the changed column steps out; nothing is wider than the panel.
  await page.send('Emulation.setDeviceMetricsOverride', {width: 900, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(900);
  const narrow = await read(`(() => { const b = document.getElementById('side-panel-body'), r = document.querySelector(${J(ROW)}), n = r.querySelector('.name');
    return {wide: b.scrollWidth <= b.clientWidth + 1, meta: getComputedStyle(r.querySelector('.meta')).display, name: n.clientWidth >= 120}; })()`);
  assert.deepEqual(narrow, {wide: true, meta: 'none', name: true}, 'narrow: the name keeps its room, the time steps out, nothing wider than the panel');
  ok('narrow: the changed column steps out for the names; nothing is wider than the panel');
  assert.deepEqual(errors, [], 'no page errors (sunny)');

  // ======================================================================== the pink deal: its own inks
  await desktop('pink');
  await open();
  const pink = await read(`import('/src/ui/kit.js').then(m => m.selectionInk())`);
  assert.notEqual(pink, sel, 'the deals differ');
  assert.deepEqual(await read(`[getComputedStyle(document.querySelector(${J(NEW)})).backgroundColor, getComputedStyle(document.querySelector(${J(ROW + '.lit .name')})).color]`), [hex(pink), hex(pink)], 'New song and the open row in the pink deal\'s ink');
  ok('in the pink deal the primary key and the open row wear its ink: no ink is fixed');
  assert.deepEqual(errors, [], 'no page errors (pink)');

  // ======================================================================== the website: no Library panel (Recordings)
  await browser(1440, 900);
  await page.goto(page.url('index.html?test&mute=1&scene=cloud&welcome=0'));
  await page.waitFor(`!!window.__vizi?.sidePanel && window.__vizi.inputReady && document.getElementById('library-toggle')?.getClientRects().length`, {what: 'the website', timeout: 30000});
  await sleep(800);
  assert.equal(await read(`__vizi.sidePanel.panels().some(p => p.id === 'library')`), false, 'no Library panel on the website');
  await page.clickOn('#library-toggle'); await sleep(700);
  assert.deepEqual([await read(`__vizi.sidePanel.shows('recordings')`), await read(`document.getElementById('library-toggle').getAttribute('aria-controls')`), await read(`document.getElementById('panel-audio')`)],
    ['docked', 'side-panel', null], 'the website\'s Library opens Recordings (its takes), docked; no older card');
  ok('the website: no Library panel; its Library opens Recordings');
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS library panel: the door, the tools and rows, the display, the Menus, search and keys, thirty songs, narrow, two deals, the website');
} catch (error) {
  if (errors.length) error.message += '\npage errors:\n  ' + errors.join('\n  ');
  throw error;
} finally { close?.(); }
