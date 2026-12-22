// Home (src/ui/home/) on the real desktop page and the fake host: muted headless
// Chrome, its own $TMPDIR profile, no app window, no sound. The page draws its own title strip (?strip=1, as the app opens
// it) unless a check says otherwise.
//   - NOTE opens with the plate closed; the title strip's Home key toggles it and its lamp follows.
//   - It closes on its close key, Escape, a press outside it, and a note played (computer keys, on-screen keys, MIDI).
//   - The recent songs are the Library's (the same names, the open song first and marked); clicking another asks the
//     host to open it; the count of the rest opens the Library.
//   - New song, Show me around, Help, Settings and Connect an assistant each run the app's own action.
//   - Open a song file… is the sixth key (song files are on in the app) and runs the registered opener.
//   - The plate is centred in the page (within 1 px), wholly on screen, with a panel docked or none, at both sizes.
//   - The plate is the same size with 0, 5 and 12 songs; the 960 × 680 window gets the small plate, wholly inside it.
//   - The mark greets on opening and holds still under reduced motion; during the notes its dots wear one ink.
//   - The strip moves the frame under it and nothing else: every part sits exactly 32 lower than on the page under the
//     native title bar (panel docked and band open too).
//   - In full screen (the window says so on a resize) the strip goes and the frame takes its 32 px; out of it, it is back.
//   - Without the strip: no key on the page; ⇧⌘H and the menu id 'home' open and close it.
//   - The guide's finish rings the Home key and says what lives in Home.
//   node tests/desktop-ui/home.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {releases} from '../../src/ui/home/releases.js';
import {fileURLToPath} from 'node:url';
import {resolve} from 'node:path';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, ok = t => console.log('ok', t);
let checks = 0;
const check = (cond, what) => { assert.ok(cond, what); checks++; };
const SHIFT_META = 12;   // CDP modifiers: Meta 4 + Shift 8

const NAMES = ['Harbour lights', 'Slow chords for Ana', 'Bus home groove', 'Tape choir', 'Waltz for the stairs', 'Rain on the skylight',
  'Organ drone, take 2', 'Bassline from the train', 'Clav riff 120', 'Late set idea', 'Nina’s birthday song', 'Wurli and brushes'];
const DOC = {version: 2, length: 8, layers: [{track: 0, notes: [{beat: 0, duration: 1, midi: 60, velocity: .7}]}]};
/** n songs, the first open; 0: a first launch's one empty song. */
function songsOf(n) {
  const now = Date.now(), day = 864e5;
  if (!n) return {current: 'song-1', next: 2, trash: [], songs: [{id: 'song-1', name: null, created: now, modified: now, firstTake: null, document: null}]};
  return {current: 'song-1', next: n + 1, trash: [], songs: Array.from({length: n}, (_, i) => ({id: 'song-' + (i + 1), name: NAMES[i], created: now - (i * 3 + 1) * day,
    modified: now - i * 3 * day - 60000, firstTake: null, document: i ? DOC : null}))};
}

async function open({width = 1440, height = 900, strip = true, query = '', songs = 5, reduced = false} = {}) {
  const launched = await launch({root: ROOT, width, height}), {page} = launched;
  const errors = [];
  page.on(m => {
    if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
  });
  await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
  if (reduced) await page.send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]});
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud', strip, query});
  if (songs != null) await fake.set({songs: songsOf(songs)});
  await sleep(600);
  const read = e => page.eval(e);
  return {launched, page, fake, read, errors, close: () => launched.close()};
}
const isOpen = read => read(`(() => { const p = document.getElementById('home'); return !!p && !p.hidden && __noteHome.isOpen; })()`);
const keyState = read => read(`(b => b ? {expanded: b.getAttribute('aria-expanded'), lit: b.classList.contains('on'), lamp: getComputedStyle(b.querySelector('.lamp')).backgroundColor} : null)(document.getElementById('home-key'))`);
const box = (read, sel) => read(`(e => { if (!e) return null; const r = e.getBoundingClientRect(); return {l: r.left, t: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height}; })(document.querySelector(${J(sel)}))`);
const lines = read => read(`[...document.querySelectorAll('#home .home-song:not([hidden])')].map(b => ({label: b.getAttribute('aria-label'), id: b.dataset.songId, open: b.classList.contains('open')}))`);
/** The plate's centre within 1 px of the page's, and wholly on screen. */
async function centred(read, what) {
  const g = await read(`(() => { const r = document.getElementById('home').getBoundingClientRect(); return {cx: r.left + r.width / 2, cy: r.top + r.height / 2, l: r.left, t: r.top, r: r.right, b: r.bottom, w: innerWidth, h: innerHeight}; })()`);
  check(Math.abs(g.cx - g.w / 2) <= 1 && Math.abs(g.cy - g.h / 2) <= 1, 'centred in the page, ' + what + ' ' + J(g));
  check(g.l >= 0 && g.t >= 0 && g.r <= g.w && g.b <= g.h, 'wholly on screen, ' + what + ' ' + J(g));
}
async function openHome(page, read) {
  if (!(await isOpen(read))) await page.clickOn('#home-key');
  await page.waitFor(`__noteHome.isOpen && !document.getElementById('home').hidden`, {what: 'Home open'});
  await sleep(300);
}

// ===== Closed by default; the key toggles it and its lamp follows; every way it closes; actions.
{
  const {page, fake, read, errors, close} = await open();
  try {
    check(!(await isOpen(read)), 'NOTE opens with the plate closed');
    const strip = await box(read, '#title-strip');
    check(strip && strip.t === 0 && strip.h === 32 && strip.w === 1440, 'the page draws a 32 px title strip ' + J(strip));
    check(await read(`document.getElementById('title-strip').hasAttribute('data-tauri-drag-region')`), 'the strip drags the window');
    // html.title-strip reserves room for #title-strip. It must keep the whole instrument's bounds and finish.
    const frame = await read(`[document.documentElement, document.body, document.getElementById('title-strip')].map(e =>
      [e.offsetWidth, e.offsetHeight, getComputedStyle(e).backgroundColor])`);
    const casing = 'rgb(13, 13, 12)';
    assert.deepEqual(frame, [[1440, 900, casing], [1440, 900, casing], [1440, 32, casing]],
      'only the bar is 32px high and the casing stays near black throughout');
    const key = await box(read, '#home-key');
    check(key && key.r > 1400 && key.t >= 5 && key.b <= 27 && key.h === 22, 'the Home key sits at the strip\'s right, 22 high ' + J(key));
    let k = await keyState(read);
    check(k.expanded === 'false' && !k.lit, 'its lamp is unlit while the plate is closed');
    await page.clickOn('#home-key'); await sleep(300);
    check(await isOpen(read), 'the Home key opens the plate');
    k = await keyState(read);
    const on = await read(`getComputedStyle(document.querySelector('#home-key').closest('.kit')).getPropertyValue('--deal-on').trim()`);
    check(k.expanded === 'true' && k.lit, 'its lamp is lit while the plate is open');
    check(await read(`(a => { const c = document.createElement('i'); c.style.color = a; document.body.append(c); const v = getComputedStyle(c).color; c.remove(); return v; })(${J(on)})`) === k.lamp, 'the lamp is the selection ink ' + J({on, lamp: k.lamp}));
    check(await read(`__noteHome.plate.mark.playing`) === 'disassemble', 'the mark greets: the dots gather');
    await page.clickOn('#home-key'); await sleep(200);
    check(!(await isOpen(read)) && !(await keyState(read)).lit, 'the Home key closes it again; the lamp goes out');
    ok('closed at start; the Home key toggles it; the lamp follows');
    // No web-view context menu anywhere in the app: a right-click on plain page, a key or a field is stopped.
    check(await read(`['#scene-stack, body', '#home-key', 'input, textarea, body'].every(sel => { const e = new MouseEvent('contextmenu', {bubbles: true, cancelable: true, button: 2}); (document.querySelector(sel) || document.body).dispatchEvent(e); return e.defaultPrevented; })`), 'no web-view context menu: every right-click is the app\'s');

    // The plate floats centred in the page (not the scene beside a docked panel), on screen, no scrim.
    await openHome(page, read);
    await centred(read, 'nothing docked');
    await page.key('Escape');
    for (const panel of ['sound', 'mixer']) {
      await read(`__vizi.sidePanel.show(${J(panel)}), true`); await page.waitFor(`__vizi.sidePanel.shows(${J(panel)}) === 'docked'`, {what: panel + ' docked'}); await sleep(600);
      await openHome(page, read);
      await centred(read, panel + ' docked');
      await page.key('Escape');
      await page.clickOn('#side-panel-close'); await sleep(500);
    }
    await openHome(page, read);
    check(await read(`document.querySelectorAll('.home-scrim, #home ~ .scrim').length === 0 && document.getElementById('home').getAttribute('aria-modal') !== 'true'`), 'no scrim; not modal');
    // Two separate screens with the plate between them.
    const m = await box(read, '#home .home-mark'), s = await box(read, '#home .home-songs');
    check(m && s && s.l - m.r === 14 && m.t === s.t && m.h === s.h, 'the mark and the songs are two screens, 14 apart ' + J({m, s}));

    // The close key, Escape, a press outside, a note: computer keys, on-screen keys, MIDI.
    await page.clickOn('#home .home-close'); await sleep(200);
    check(!(await isOpen(read)), 'the close key closes it');
    await openHome(page, read); await page.key('Escape'); await sleep(200);
    check(!(await isOpen(read)), 'Escape closes it');
    await openHome(page, read);
    const out = await box(read, '#home');
    await page.click(out.l - 60, out.t + 40); await sleep(200);
    check(!(await isOpen(read)), 'a press outside it closes it');
    await openHome(page, read); await page.key('a', 0, 120); await sleep(200);
    check(!(await isOpen(read)), 'a note from the computer keys closes it');
    await openHome(page, read); await page.clickOn('#console .white-key'); await sleep(200);
    check(!(await isOpen(read)), 'a note from the on-screen keys closes it');
    await openHome(page, read);
    await read(`__vizi.bus.on({source: 'midi', midi: 64, velocity: .7}), __vizi.bus.off({source: 'midi', midi: 64}), true`); await sleep(200);
    check(!(await isOpen(read)), 'a MIDI note closes it');
    // A click inside it does not.
    await openHome(page, read); await page.clickOn('#home .home-mark'); await sleep(200);
    check(await isOpen(read), 'a press inside it keeps it');
    await page.key('Escape');
    ok('closes on its close key, Escape, a press outside, and a note (computer keys, on-screen keys, MIDI)');

    // The songs: the Library's, the open song first and marked; the Library's names.
    await openHome(page, read);
    const list = await lines(read);
    check(list.length === 5, 'five songs listed ' + J(list));
    check(list[0].open && /Harbour lights, the open song/.test(list[0].label) && list.slice(1).every(l => !l.open), 'the open song first, marked ' + J(list));
    await page.key('Escape');
    await read(`__vizi.sidePanel.show('library'), true`); await page.waitFor(`__vizi.sidePanel.shows('library') === 'docked'`, {what: 'Library docked'}); await sleep(600);
    const lib = await read(`[...document.querySelectorAll('#side-panel .lib-row')].map(r => r.dataset.songId)`);
    check(J(lib) === J(list.map(l => l.id)), 'in the Library\'s order, from its source ' + J({lib, home: list.map(l => l.id)}));
    const libNames = await read(`[...document.querySelectorAll('#side-panel .lib-row .main')].map(m => m.getAttribute('aria-label'))`);
    check(libNames.every((n, i) => n.replace(/^Open /, '').replace(', the open song', '') === list[i].label.replace(/^Open /, '').replace(/, (the open song|changed .*)$/, '')), 'with the Library\'s names ' + J({libNames, list}));
    await page.clickOn('#side-panel-close'); await sleep(500);
    ok('the recent songs are the Library\'s, the open song first and marked');

    // A song pointed at lights and sparkles; clicking it asks to open it.
    await openHome(page, read); await sleep(3600);
    const row = await box(read, '#home .home-song[data-song-id="song-3"]');
    await page.mouse('mouseMoved', row.l + 30, row.t + 10); await sleep(120);
    check(await read(`__noteHome.plate.mark.playing`) === 'sparkle', 'pointing at a song: the mark sparkles');
    await page.click(row.l + 30, row.t + 10);
    await page.waitFor(`__fakeDesktop.state().songs.current === 'song-3'`, {what: 'the song opened', timeout: 10000});
    check(!(await isOpen(read)), 'opening a song puts the plate away');
    ok('pointing lights a song and the mark sparkles; clicking another asks the host to open it');

    // The actions.
    await openHome(page, read);
    const before = (await fake.state()).songs.songs.length;
    await page.clickOn('#home .home-fkey[data-action="new-song"]');
    await page.waitFor(`__fakeDesktop.state().songs.songs.length === ${before + 1}`, {what: 'a new song', timeout: 10000});
    check(await isOpen(read), 'New song keeps the plate open');
    check(await read(`__noteHome.plate.mark.playing`) === 'shapes', 'New song: the mark plays its shapes');
    await page.waitFor(`(b => b && b.classList.contains('open') && b.dataset.songId === __fakeDesktop.state().songs.current)(document.querySelector('#home .home-song'))`, {what: 'the new song lit first', timeout: 8000});
    check(true, 'the new song is the lit line');
    await page.clickOn('#home .home-fkey[data-action="guide"]'); await sleep(300);
    check(!(await isOpen(read)) && await read(`__noteGuide.step`) === 'play', 'Show me around runs the guide from step 1 and puts the plate away');
    await read(`__noteGuide.skip(), true`);
    await openHome(page, read); await page.clickOn('#home .home-fkey[data-action="help"]');
    await page.waitFor(`__vizi.sidePanel.shows('help') === 'docked'`, {what: 'Help'});
    check(await read(`__vizi.sidePanel.page('help')`) === 'playing' && !(await isOpen(read)), 'Help opens Help at Playing, as the menu does');
    await page.clickOn('#side-panel-close'); await sleep(500);
    await openHome(page, read); await page.clickOn('#home .home-fkey[data-action="settings"]');
    await page.waitFor(`!!__vizi.sidePanel.shows('settings')`, {what: 'Settings'});
    check(await read(`__vizi.sidePanel.shows('settings')`) === 'floating', 'Settings opens its own window');
    check(await read(`__vizi.sidePanel.page('settings')`) !== 'assistant', 'Settings at its own page');
    await openHome(page, read); await page.clickOn('#home .home-fkey[data-action="assistant"]'); await sleep(400);
    check(await read(`__vizi.sidePanel.page('settings')`) === 'assistant', 'Connect an assistant opens Settings at Assistant');
    check(await read(`!!document.querySelector('#home [data-action="song-file"]')`) && await read(`document.querySelector('#home .home-keys').dataset.count`) === '6', 'song files are on in the app: Open a song file… is the sixth key');
    ok('New song (plate stays, shapes, the new song lit), Show me around, Help, Settings and Assistant run their actions');

    // 12 songs: the same plate; the count of the rest opens the Library.
    await page.key('Escape');
    await openHome(page, read); const five = await box(read, '#home'); await page.key('Escape');
    await fake.set({songs: songsOf(12)}); await openHome(page, read); await sleep(400);
    const twelve = await box(read, '#home'), long = await lines(read);
    check(long.length === 6 && /Library: 7 more songs/.test(long[5].label), 'twelve songs: five lines and "+ 7 more" ' + J(long.map(l => l.label)));
    await page.key('Escape');
    await fake.set({songs: songsOf(0)}); await openHome(page, read); await sleep(400);
    const none = await box(read, '#home');
    check(J(await lines(read)) === '[]', 'a first launch\'s empty song: no song lines');
    check([five, twelve, none].every(b => b.w === five.w && b.h === five.h), 'the plate is the same size with 0, 5 and 12 songs ' + J({five, twelve, none}));
    await page.key('Escape');
    await fake.set({songs: songsOf(12)}); await openHome(page, read); await sleep(400);
    await page.clickOn('#home .home-song[aria-label^="Library"]');
    await page.waitFor(`__vizi.sidePanel.shows('library') === 'docked'`, {what: 'the Library'});
    check(!(await isOpen(read)), 'the count of the rest opens the Library');
    ok('fixed size with 0, 5 and 12 songs; the rest in the Library');

    // The menu bar's id.
    await page.clickOn('#side-panel-close'); await sleep(500);
    await read(`window.NoteDesktop.menu('home'), true`); await sleep(300);
    check(await isOpen(read), 'the menu id home opens it');
    check(!errors.length, 'no page errors: ' + errors.join('; '));
  } finally { close(); }
}

// ===== Song files: six keys, and the key runs the registered opener.
{
  const {page, read, errors, close} = await open();
  try {
    await read(`import(new URL('src/desktop/song-files.js', location.href).href).then(m => { m.registerSongFileOpener(() => { window.__songFile = (window.__songFile || 0) + 1; }); return true; })`);
    await openHome(page, read);
    check(await read(`document.querySelector('#home .home-keys').dataset.count`) === '6', 'song files on: six keys');
    const keys = await read(`[...document.querySelectorAll('#home .home-fkey')].map(b => { const r = b.getBoundingClientRect(); return {t: r.top, l: r.left, r: r.right}; })`);
    check(keys.every(k => k.t === keys[0].t) && keys.every((k, i) => !i || k.l > keys[i - 1].r), 'six keys in one row, apart ' + J(keys));
    const plate = await box(read, '#home');
    check(keys[0].l >= plate.l + 24 && keys[5].r <= plate.r - 24, 'inside the plate');
    await page.clickOn('#home .home-fkey[data-action="song-file"]'); await sleep(200);
    check(await read(`window.__songFile`) === 1 && !(await isOpen(read)), 'Open a song file… runs the opener and puts the plate away');
    check(!errors.length, 'no page errors: ' + errors.join('; '));
    ok('song files on: Open a song file… shows and runs');
  } finally { close(); }
}

// ===== The history is bundled with the app and shares the updater's latest entry.
{
  const version = readFileSync(resolve(ROOT, 'src-tauri/Cargo.toml'), 'utf8').match(/^version = "([^"]+)"/m)[1];
  assert.equal(releases[0].version, version);
  const versions = releases.map(r => r.version);
  assert.deepEqual(versions, [...new Set(versions)].sort((a, b) => b.localeCompare(a, 'en', {numeric: true})));
  const {page, read, errors, close} = await open({songs: 0});
  try {
    await openHome(page, read);
    const before = await box(read, '#home');
    await page.clickOn('#home .home-toggle');
    assert.deepEqual(await box(read, '#home'), before, 'What’s new keeps Home in place');
    assert.deepEqual(await read(`[...document.querySelectorAll('#home article h3')].map(s => s.textContent)`), versions);
    const shown = await read(`[...document.querySelectorAll('#home article')].map(a => [...a.querySelectorAll('h4')].map(h =>
      [h.textContent, ...[...h.nextElementSibling.children].map(l => '• ' + l.textContent)].join('\\n')).join('\\n\\n'))`);
    assert.deepEqual(shown, releases.map(r => r.notes), 'every release lists what was added and fixed, as the updater does');
    check(releases.every(r => r.notes && r.notes.length <= 650), 'no release without notes, or with more than the updater takes');
    await page.key('End');
    await page.waitFor(`__noteHome.plate.updates.scrollTop > 0`, {what: 'scroll through releases with the keyboard'});
    for (const width of [960, 640, 1440]) {
      await page.send('Emulation.setDeviceMetricsOverride', {width, height: 900, deviceScaleFactor: 1, mobile: false});
      await sleep(200);
      check(await read(`(() => { const {updates, songs, el} = __noteHome.plate;
        return !updates.hidden && songs.el.hidden && document.activeElement === updates && updates.scrollTop > 0 &&
          updates.scrollWidth <= updates.clientWidth && el.offsetWidth <= innerWidth && el.offsetHeight <= innerHeight;
      })()`), 'history stays readable and focused at ' + width);
    }
    await page.clickOn('#home .home-toggle');
    check(await read(`__noteHome.plate.updates.hidden && !__noteHome.plate.songs.el.hidden`), 'Recent songs returns to the empty library');
    await page.clickOn('#home .home-toggle');
    check(await read(`__noteHome.plate.updates.scrollTop === 0`), 'reopening history starts at the latest release');
    await page.key('Escape');
    await openHome(page, read);
    check(await read(`!__noteHome.plate.songs.el.hidden`), 'Home always opens on songs');
    await page.clickOn('#home .home-toggle');
    await page.clickOn('#home .home-fkey.primary');
    check(await read(`__noteHome.isOpen && !__noteHome.plate.songs.el.hidden`), 'New song restores the song list');
    check(!errors.length, 'no page errors: ' + errors.join('; '));
    ok('What’s new: version history, keyboard scrolling, resizing and return to songs');
  } finally { close(); }
}

// ===== The small window: the small plate, wholly inside the page, nothing overflowing.
for (const songs of [5, 12, 0]) {
  const {page, read, errors, close} = await open({width: 960, height: 680, songs});
  try {
    await openHome(page, read);
    const g = await read(`(() => { const p = document.getElementById('home'), r = p.getBoundingClientRect();
      const over = [...p.querySelectorAll('*')].filter(e => e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflow !== 'visible').map(e => e.className);
      const out = [...p.querySelectorAll('*')].filter(e => { const b = e.getBoundingClientRect(); return b.width && (b.left < r.left - .5 || b.right > r.right + .5 || b.top < r.top - .5 || b.bottom > r.bottom + .5); }).map(e => e.className);
      return {plate: {l: r.left, t: r.top, r: r.right, b: r.bottom}, small: p.classList.contains('small'), grid: !!p.querySelector('.home-keys.grid'), over, out, view: [innerWidth, innerHeight]}; })()`);
    check(g.small && g.grid, 'the small window gets the small plate, its keys in a grid');
    await centred(read, '960 × 680');
    if (songs === 5) {
      await page.key('Escape');
      await read(`__vizi.sidePanel.show('sound'), true`); await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked'`, {what: 'sound docked'}); await sleep(600);
      await openHome(page, read);
      await centred(read, '960 × 680, Sound docked');
    }
    check(g.plate.l >= 8 && g.plate.r <= 952 && g.plate.t >= 40 && g.plate.b <= 672, 'the plate is inside the page under the strip ' + J(g.plate));
    check(!g.over.length && !g.out.length, 'nothing overflows ' + J({over: g.over, out: g.out}));
    const m = await box(read, '#home .home-mark'), s = await box(read, '#home .home-songs');
    check(m.w === m.h && s.l - m.r === 14, 'two screens, the mark\'s square ' + J({m, s}));
    check(!errors.length, 'no page errors: ' + errors.join('; '));
  } finally { close(); }
}
ok('960 × 680: the small plate fits without overflow (0, 5 and 12 songs)');

// ===== Motion: the greeting runs out; the notes in one ink; reduced motion holds it still.
{
  const {page, read, close} = await open();
  try {
    await openHome(page, read);
    await page.waitFor(`__noteHome.plate.mark.playing === null`, {what: 'the greeting over', timeout: 6000});
    check(true, 'the greeting settles');
    const inks = await read(`Promise.all(['src/ui/mark-view.js', 'src/ui/display-glyphs.js', 'src/ui/display-motion.js'].map(p => import(new URL(p, location.href).href))).then(([V, G, M]) => {
      // (A frame is the sequences' shared buffer: each is put in its inks before the next is asked for.)
      const geo = {...G.mark(44), rows: 44}, two = ms => V.twoInks(M.logoFrame('notes', ms, geo, {bpm: 120}), geo, {box: '#ff0000', ring: '#0000ff'});
      const count = (ls, ink) => ls.filter(l => l.ink === ink).reduce((n, l) => n + l.dots.length / 2, 0);
      const notes = two(1200), rest = two(0);
      return {notesRing: count(notes, '#0000ff'), notesBox: count(notes, '#ff0000'), restRing: count(rest, '#0000ff'), ring: geo.ring.filter(Boolean).length};
    })`);
    check(inks.restRing === inks.ring && inks.ring > 50, 'at rest the ring wears its own ink ' + J(inks));
    check(inks.notesRing <= inks.notesBox * .03, 'the beamed notes are in one ink, not speckled ' + J(inks));
  } finally { close(); }
}
{
  const {page, read, close} = await open({reduced: true});
  try {
    await openHome(page, read);
    check(await read(`__noteHome.plate.mark.playing`) === null, 'reduced motion: the mark holds still on opening');
    await page.mouse('mouseMoved', ...(b => [b.l + 20, b.t + 20])(await box(read, '#home .home-mark'))); await sleep(200);
    check(await read(`__noteHome.plate.mark.playing`) === null, 'reduced motion: nor on the pointer');
  } finally { close(); }
}
ok('the greeting settles; the notes read in one ink; reduced motion holds the mark still');

// ===== The strip moves the frame under it by exactly its height, and nothing else.
{
  const PARTS = `(() => { const r = s => { const e = document.querySelector(s); if (!e || !e.getClientRects().length) return null; const b = e.getBoundingClientRect(); return [b.left, b.top, b.width, b.height].map(v => Math.round(v * 10) / 10); };
    return Object.fromEntries(['#instrument-rim', '#rail-display', '#console', '#tracks-band', '#side-panel', '#tracks-toggle', '#library-toggle'].map(s => [s, r(s)])); })()`;
  for (const [w, h] of [[1440, 900], [960, 680]]) for (const docked of [false, true]) {
    const shot = async (height, strip) => {
      const {page, read, close} = await open({width: w, height, strip, songs: null});
      try {
        if (docked) { await read(`__vizi.sidePanel.show('library'), true`); await page.clickOn('#tracks-toggle'); await sleep(900); }
        return await read(PARTS);
      } finally { close(); }
    };
    const under = await shot(h - 32, false), own = await shot(h, true);
    for (const [k, v] of Object.entries(under)) {
      const o = own[k];
      check((v === null) === (o === null) && (!v || (v[0] === o[0] && v[2] === o[2] && v[3] === o[3] && Math.abs(o[1] - v[1] - 32) < .2)), `${w}×${h}${docked ? ' docked, band open' : ''}: ${k} is the same, 32 lower ` + J({under: v, own: o}));
    }
  }
  ok('the page\'s own strip moves the frame down 32 and changes nothing else (panel docked and band open too)');
}

// ===== Full screen: the system hides its title bar, and the strip goes with it; leaving full screen brings it back.
{
  const {read, fake, errors, close} = await open({songs: null});
  try {
    const at = () => read(`({strip: !document.getElementById('title-strip').hidden && document.documentElement.classList.contains('title-strip'),
      rim: document.getElementById('instrument-rim').getBoundingClientRect().top})`);
    const windowed = await at();
    await fake.set({fullScreen: true}); await read(`dispatchEvent(new Event('resize')), true`); await sleep(600);
    const full = await at();
    check(!full.strip && Math.abs(windowed.rim - full.rim - 32) < .2, 'full screen: no strip, the frame 32 higher ' + J({windowed, full}));
    await fake.set({fullScreen: false}); await read(`dispatchEvent(new Event('resize')), true`); await sleep(600);
    const back = await at();
    check(back.strip && Math.abs(back.rim - windowed.rim) < .2, 'out of full screen: the strip is back ' + J(back));
    check(!errors.length, 'no page errors: ' + errors.join('; '));
    ok('full screen hides the strip and gives its 32 px to the instrument; leaving it brings the strip back');
  } finally { close(); }
}

// ===== Without the strip: no key on the instrument's face; ⇧⌘H opens and closes it.
{
  const {page, read, errors, close} = await open({strip: false, height: 868});
  try {
    check(await read(`!document.getElementById('title-strip') && !document.getElementById('home-key') && !document.documentElement.classList.contains('title-strip')`), 'no strip, no Home key on the page');
    await page.key('h', SHIFT_META); await sleep(300);
    check(await isOpen(read), '⇧⌘H opens it');
    check(await read(`document.activeElement?.dataset.action`) === 'new-song', 'opened from the keyboard: focus on New song');
    await page.key('h', SHIFT_META); await sleep(300);
    check(!(await isOpen(read)), '⇧⌘H closes it');
    await read(`window.NoteDesktop.menu('home'), true`); await sleep(300);
    check(await isOpen(read), 'the menu id home opens it');
    check(!errors.length, 'no page errors: ' + errors.join('; '));
    ok('without the strip: ⇧⌘H and the menu id open and close it');
  } finally { close(); }
}

// ===== The guide's finish rings the Home key and says what lives there.
{
  const {page, read, close} = await open({query: 'guide=1'});
  try {
    await read(`__noteGuide.goTo('done'), true`);
    await page.waitFor(`document.getElementById('guide')?.dataset.step === 'done'`, {what: 'the finish'}); await sleep(500);
    const ring = await box(read, '.guide-ring'), key = await box(read, '#home-key');
    check(ring && ring.l < key.l && ring.r > key.r && ring.t < key.t && ring.b > key.b, 'the finish rings the Home key ' + J({ring, key}));
    const words = await read(`document.querySelector('#guide [role=status]').textContent`);
    check(/songs, help, settings, assistant Home/.test(words) && !/⇧⌘H/.test(words), 'it says songs, help, settings and the assistant live in Home ' + J(words));
  } finally { close(); }
  ok('the guide\'s finish points at the Home key');
}

console.log(`PASS home: ${checks} checks`);
