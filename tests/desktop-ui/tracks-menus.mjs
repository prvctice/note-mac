// The Tracks band's one Menu, headless: the real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs), then the website page; muted headless Chrome with its own $TMPDIR profile, no window.
//   - Quantize, Instrument, Takes and ⋯ open as kit Menus (role=menu, menuitem / menuitemradio, data-label), the same
//     items in the same order, the shortcuts shown (aria-keyshortcuts), the checked item lit, danger last; the
//     instruments in two columns.
//   - A right-click on a header opens its ⋯ list at the pointer; a right-click on a part selects it and opens the same
//     list with that part's takes.
//   - From the keyboard: Enter on a cap opens its Menu with focus on the checked item; Esc closes it back to the cap.
//   - The audio track's input is a sheet (role=dialog) of kit controls, not a Menu; on the website ⋯ → Keyboard
//     shortcuts opens the band's sheet of them (each key on a key face).
//   - No console errors.
//   node tests/desktop-ui/tracks-menus.mjs [--shots <dir>] [--deal sunny]      (needs a build: node scripts/build-ts.mjs)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const args = process.argv.slice(2), opt = name => { const i = args.indexOf('--' + name); return i >= 0 ? args[i + 1] : null; };
const shots = opt('shots') ? resolve(opt('shots')) : null, DEAL = opt('deal') || 'sunny';
if (shots) mkdirSync(shots, {recursive: true});
const J = JSON.stringify;
const ok = text => console.log('ok', text);
// Three takes on Track 1 (take 2 plays), a part on Track 2.
const TAKES = {version: 2, length: 16, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: [null, null], layers: [
  {track: 0, group: 1, take: 1, active: false, span: [0, 16], notes: [{id: 11, beat: 6, midi: 62, duration: 1, velocity: .7}]},
  {track: 0, group: 1, take: 2, active: true, span: [0, 16], notes: [{id: 12, beat: 6, midi: 64, duration: 1, velocity: .7}]},
  {track: 0, group: 1, take: 3, active: false, span: [0, 16], notes: [{id: 13, beat: 6, midi: 67, duration: 1, velocity: .7}]},
  {track: 1, notes: [{id: 5, beat: 0, midi: 48, duration: 2, velocity: .6}, {id: 6, beat: 8, midi: 55, duration: 2, velocity: .6}]}]};

function watch(page) {
  const errors = [];
  page.on(m => {
    if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
  });
  return errors;
}
const helpers = page => {
  const read = expression => page.eval(expression);
  const shot = async (name, sel = null, pad = 24) => {
    if (!shots) return;
    const clip = sel ? await read(`(r => r && ({x: Math.max(0, r.x - ${pad}), y: Math.max(0, r.y - ${pad}), width: r.width + ${2 * pad}, height: r.height + ${2 * pad}, scale: 1}))(${sel})`) : null;
    const {data} = await page.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip} : {})});
    const file = resolve(shots, name + '.png'); writeFileSync(file, Buffer.from(data, 'base64')); console.log('  shot', file);
  };
  // The open Menu: its name, its rows (label, role, checked, shortcut, danger, disabled), its separators and titles.
  const menu = () => read(`(m => m && {label: m.getAttribute('aria-label'), two: m.classList.contains('two'),
    rows: [...m.querySelectorAll('[role^=menuitem], [role=separator], [role=group]')].map(i => i.getAttribute('role') === 'separator' ? '-' : i.getAttribute('role') === 'group' ? {title: i.querySelector('.menu-title')?.textContent}
      : {label: i.dataset.label, role: i.getAttribute('role'), checked: i.getAttribute('aria-checked'), sc: i.getAttribute('aria-keyshortcuts'), danger: i.classList.contains('danger'), off: i.getAttribute('aria-disabled') === 'true'})})(document.querySelector('.kit-pop [role=menu]'))`);
  const labels = m => m.rows.filter(r => r !== '-' && !r.title).map(r => r.label);
  const closed = () => page.waitFor(`!document.querySelector('.kit-pop [role=menu]')`, {what: 'the Menu closed'});
  // Open and where it stays (it is placed again as it is laid out): a click aimed before that lands on the next row.
  const opened = async label => {
    await page.waitFor(`document.querySelector('.kit-pop [role=menu]')?.getAttribute('aria-label') === ${J(label)}`, {what: 'the Menu ' + label});
    await read(`(async () => { const frame = () => new Promise(requestAnimationFrame), at = () => JSON.stringify([...document.querySelectorAll('.kit-pop, .kit-pop [data-label]')].map(e => e.getBoundingClientRect().top));
      for (let was = '', still = 0; still < 3;) { await frame(); const now = at(); still = now === was ? still + 1 : 0; was = now; } return true; })()`);
  };
  return {read, shot, menu, labels, closed, opened};
};

// ===== The desktop.
{
  const {page, close} = await launch({root: ROOT, width: 1440, height: 900});
  const errors = watch(page);
  try {
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud', mute: true, query: 'deal=' + DEAL});
    const {read, shot, menu, labels, closed, opened} = helpers(page);
    await sleep(1200);
    await page.clickOn('#kb-collapse'); await sleep(500);
    await fake.set({tempo: 100, loop: TAKES});
    await page.waitFor(`__vizi.looper.takes(0)[0]?.takes.length === 3`, {what: 'three takes on Track 1'});
    await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(900);
    await read(`__vizi.timeline.zoomFit(), true`); await sleep(400);
    const head = t => `.tracks-head[data-track="${t}"]`;

    // ---- Quantize.
    await page.clickOn(head(0) + ' .tracks-quantize'); await opened('Quantize · Track 1');
    let m = await menu();
    assert.deepEqual(m.rows.map(r => [r.label, r.role, r.checked]), [['Off', 'menuitemradio', 'true'], ...['1/4', '1/8', '1/16', '1/4 triplet', '1/8 triplet', '1/16 triplet'].map(l => [l, 'menuitemradio', 'false']), [undefined, undefined, undefined], ['Strength…', 'menuitem', null]]);
    assert.equal(await read(`document.querySelector(${J(head(0) + ' .tracks-quantize')}).getAttribute('aria-expanded')`), 'true', 'its cap says it is open');
    await shot('menu-quantize', `document.querySelector('.kit-pop').getBoundingClientRect()`, 60);
    await page.clickOn('.kit-pop [role=menu] [data-label="1/8"]'); await closed();
    await page.waitFor(`__vizi.looper.quantized(0) === .5`, {what: 'Track 1 quantized to 1/8'});
    // The keyboard: Enter on the cap opens it on the checked item; Esc closes it back to the cap.
    // (A keyboard user: Tab marks keyboard navigation, release-ui.ts, so Enter on a control is the control's.)
    await read(`document.querySelector(${J(head(0) + ' .tracks-quantize')}).focus(), true`); await page.key('Tab', 8); await page.key('Tab');
    assert.equal(await read(`document.activeElement === document.querySelector(${J(head(0) + ' .tracks-quantize')})`), true, 'back on the cap from the keyboard');
    // Return as a keyboard sends it (its text, so the button's activation runs).
    await page.send('Input.dispatchKeyEvent', {type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r', unmodifiedText: '\r'});
    await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13});
    await opened('Quantize · Track 1');
    assert.equal(await read(`document.activeElement?.dataset.label + ' ' + document.activeElement?.getAttribute('aria-checked')`), '1/8 true', 'focus on the checked item');
    await page.key('Escape'); await closed();
    assert.equal(await read(`document.activeElement === document.querySelector(${J(head(0) + ' .tracks-quantize')}) && document.activeElement.getAttribute('aria-expanded')`), 'false', 'Esc: focus back on the cap, closed');
    ok('Quantize: a kit Menu of Off · 1/4 · 1/8 · 1/16, their triplets and Strength…, the current checked; 1/8 quantizes; Enter opens on 1/8, Esc returns to the cap');

    // ---- The source button keeps its arrow even when a long library name is ellipsized.
    const source = head(0) + ' .tracks-instrument';
    const key = await read(`(b => {
      const text = b.querySelector('.tracks-instrument-text'), saved = text.textContent;
      const arrow = getComputedStyle(b, '::after'), bg = getComputedStyle(b).backgroundColor;
      text.textContent = 'An unusually long name for a library instrument';
      const clipped = text.scrollWidth > text.clientWidth && getComputedStyle(text).textOverflow === 'ellipsis';
      const room = b.getBoundingClientRect().right - text.getBoundingClientRect().right;
      text.textContent = saved;
      return {button: b.type, audio: b.title.includes('record audio'), face: bg !== 'rgba(0, 0, 0, 0)',
        arrow: arrow.content !== 'none' && parseFloat(arrow.width) > 0 && room > 8, clipped};
    })(document.querySelector(${J(source)}))`);
    assert.deepEqual(key, {button: 'button', audio: true, face: true, arrow: true, clipped: true});
    await read('document.activeElement?.blur(), true'); await page.mouse('mouseMoved', 1400, 100);
    await shot('instrument-selector', `document.querySelector(${J(head(0))}).getBoundingClientRect()`, 12);

    // ---- Instrument: two columns, MIDI and Audio first (audio tracks), the track's instrument checked.
    await page.clickOn(head(0) + ' .tracks-instrument'); await opened('Instrument · Track 1');
    m = await menu();
    assert.ok(m.two, 'two columns');
    const names = labels(m);
    assert.deepEqual(names.slice(0, 2), ['MIDI', 'Audio']);
    const modes = await read(`[...document.querySelectorAll('.kit-pop button[role=menuitemradio]')].map(b => ({
      label: b.dataset.label, caption: b.querySelector('.caption')?.innerText, bg: getComputedStyle(b).backgroundColor, height: b.clientHeight
    }))`);
    assert.deepEqual(modes.map(b => b.label), ['MIDI', 'Audio']);
    assert.match(modes[1].caption, /record/i);
    assert.ok(modes.every(b => b.height >= 40 && b.bg !== 'rgba(0, 0, 0, 0)') && modes[0].bg !== modes[1].bg, 'distinct mode buttons');
    assert.equal(m.rows[2], '-', 'a rule under what the track plays');
    const now = await read(`document.querySelector(${J(head(0) + ' .tracks-instrument')}).textContent`);
    assert.deepEqual(m.rows.filter(r => r.checked === 'true').map(r => r.label), ['MIDI', now], 'MIDI and ' + now + ' checked');
    assert.ok(names.length >= 6 + 2, 'the stock instruments: ' + J(names));
    await shot('menu-instrument', `document.querySelector('.kit-pop').getBoundingClientRect()`, 60);
    await page.key('Home'); await page.key('ArrowRight');
    assert.equal(await read('document.activeElement?.dataset.label'), 'Audio');
    await page.key('ArrowLeft');
    assert.equal(await read('document.activeElement?.dataset.label'), 'MIDI');
    await page.key('Escape'); await closed();
    assert.ok(await read(`document.activeElement === document.querySelector(${J(source)})`), 'Esc returns focus to the source button');
    ok('Instrument: two columns, MIDI · Audio then ' + J(names.slice(2)) + ', ' + now + ' checked');

    // ---- The track's word follows the choice made in its own Menu, twice in a row: once the engine has the
    // instrument, the header names it within a frame. (In the real app this holds; a stale word here would be the fake
    // host's: it now follows the armed track's instrument as the engine does, tests/lib/fake-desktop.mjs follow().)
    const word = t => read(`document.querySelector(${J(head(t) + ' .tracks-instrument')}).textContent`);
    for (const pick of ['Clav', 'Waves']) {
      await page.clickOn(head(1) + ' .tracks-instrument'); await opened('Instrument · Track 2');
      const id = await read(`[...document.querySelectorAll('.kit-pop [role=menu] [data-label]')].find(i => i.dataset.label === ${J(pick)}) ? true : false`);
      assert.ok(id, pick + ' is in the Menu');
      await page.clickOn(`.kit-pop [role=menu] [data-label=${J(pick)}]`); await closed();
      const after = await read(`(async () => { const t0 = performance.now(), want = ${J(pick)};
        const nameOf = id => id && (NoteDesktop.snapshot().library?.instruments || []).find(r => r.id === id)?.name;
        while (nameOf(NoteDesktop.snapshot().audio?.loop?.instruments?.[1]) !== want) { if (performance.now() - t0 > 5000) return 'the engine never had ' + want; await new Promise(r => setTimeout(r, 4)); }
        await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
        return document.querySelector(${J(head(1) + ' .tracks-instrument')}).textContent; })()`);
      assert.equal(after, pick, 'Track 2 names ' + pick + ' within a frame of the engine having it');
      assert.equal(await read(`__vizi.looper.armed`), 1, 'choosing in Track 2\'s own Menu arms Track 2 (as the app does)');
    }
    ok('Instrument: Track 2 named Clav, then Waves, each within a frame of the choice reaching the engine');

    // ---- The Display's "sound" names what the keys play: the armed track's instrument, the word on its
    // header. Track 1 Electric piano, Track 2 Bells; each armed in turn.
    const soundWord = () => read(`(document.querySelector('#rail-display .note-display')?.getAttribute('aria-label').match(/Sound ([^.]+)\./) || [])[1] || ''`);
    await read(`__vizi.looper.arm(0), true`);
    await fake.send({type: 'trackInstrument', track: 0, id: 'note-electric-piano'}); await fake.send({type: 'trackInstrument', track: 1, id: 'note-bells'});
    for (const t of [0, 1, 0]) {
      await page.clickOn(head(t) + ' .tracks-name');
      await page.waitFor(`__vizi.looper.armed === ${t}`, {what: 'Track ' + (t + 1) + ' armed'}); await sleep(300);
      const [said, shown] = [await soundWord(), await word(t)];
      assert.ok(await read(`document.querySelector('#rail-display .note-display').getAttribute('aria-label').includes("Track ${t + 1}.")`), 'the display identifies the armed track');
      assert.equal(said, shown, 'Track ' + (t + 1) + ' armed: the Display says ' + said + ', its header ' + shown);
      assert.ok(await read(`(e => e.scrollWidth <= e.clientWidth)(document.querySelector(${J(head(t) + ' .tracks-instrument-text')}))`), shown + ' fits beside the arrow');
    }
    ok('The Display\'s sound is the armed track\'s instrument: ' + (await soundWord()) + ' with Track 1 armed, Bells with Track 2');

    // ---- ⋯: only this track's actions; what can apply now first, what cannot greyed at the end;
    // the song's own (Undo, Redo, Fit, Keyboard shortcuts, Export, Clear all) are the band's Song Menu and the menu bar's.
    await page.clickOn(head(0) + ' .tracks-more'); await opened('Options · Track 1');
    m = await menu();
    const more = labels(m);
    // A desktop song chooses its tracks: Add track (on every track's ⋯) before the destructive items, Clear and Remove
    // (any track of two or more: tests/desktop-ui/tracks-count.mjs covers Remove). Rename… first of the track's own
    // (tests/desktop-ui/track-names.mjs covers it).
    assert.deepEqual(more, ['Edit notes', 'Take 1', 'Take 2', 'Take 3', 'Rename…', 'Automation', 'Save sound as instrument…', 'Add track', 'Duplicate track', 'Duplicate track without content', 'Clear Track 1', 'Remove Track 1', 'Copy', 'Paste', 'Duplicate', 'Split', 'Delete', 'Cycle to selection']);
    assert.deepEqual(m.rows.filter(r => r.title).map(r => r.title), ['Takes']);
    const sc = Object.fromEntries(m.rows.filter(r => r.sc).map(r => [r.label, r.sc]));
    assert.deepEqual(sc, {Copy: '⌘C', Paste: '⌘V', Duplicate: '⌘D', Split: '⌘E', Delete: '⌫'});
    const items = m.rows.filter(r => r !== '-' && !r.title);
    const firstOff = items.findIndex(r => r.off);
    assert.ok(firstOff < 0 || items.slice(firstOff).every(r => r.off), 'what cannot apply now waits greyed at the end: ' + J(items.map(r => r.label + (r.off ? ' (off)' : ''))));
    assert.deepEqual(items.filter(r => r.danger).map(r => r.label), ['Clear Track 1', 'Remove Track 1'], 'only Clear and Remove are danger');
    assert.deepEqual(m.rows.filter(r => r.label?.startsWith('Take')).map(r => r.checked), ['false', 'true', 'false'], 'the playing take checked');
    await shot('menu-more', `document.querySelector('.kit-pop').getBoundingClientRect()`, 60);
    await page.key('Escape'); await closed();
    ok('⋯: ' + more.join(' · ') + ' (greyed last)');

    for (const content of [true, false]) {
      await page.clickOn(head(0) + ' .tracks-more'); await opened('Options · Track 1');
      const label = content ? 'Duplicate track' : 'Duplicate track without content';
      await page.clickOn(`.kit-pop [role=menu] [data-label=${J(label)}]`); await closed();
      await page.waitFor('__vizi.looper.tracksInUse === 3 && __vizi.looper.armed === 2', {what: label});
      assert.equal(await read('__vizi.timeline.selection().kind'), null, 'duplicating leaves the original track safe from Delete');
      assert.equal(await word(2), await word(0));
      assert.equal(await read('__vizi.looper.takes(2)[0]?.takes.length ?? 0'), content ? 3 : 0);
      assert.equal(await read('__vizi.looper.takes(0)[0].takes.length'), 3);
      await read('__vizi.looper.undo(), true');
      await page.waitFor('__vizi.looper.tracksInUse === 2 && __vizi.looper.armed === 0', {what: 'one Undo restores the original tracks'});
    }
    ok('Duplicate track with or without takes, arm the copy, then undo');

    // ---- The band's Song Menu: the song's actions (the website reaches them here: it has no menu bar).
    await page.clickOn('#tracks-band .tracks-song'); await opened('Song');
    m = await menu();
    assert.deepEqual(labels(m), ['Recall…', 'Master automation', 'Undo', 'Redo', 'Add 8 bars', 'Fit whole song', 'Snap grid…', 'Keyboard shortcuts', 'Export audio…', 'Export MIDI…', 'Export video…', 'Export universal folder…', 'Export DAWproject…', 'Save song as file…', 'Import audio file…', 'Clear all']);
    assert.deepEqual(Object.fromEntries(m.rows.filter(r => r.sc).map(r => [r.label, r.sc])), {'Recall…': '⇧⌘R', Undo: '⌘Z', Redo: '⇧⌘Z', 'Fit whole song': '⌘0', 'Export audio…': '⇧⌘E', 'Export MIDI…': '⌥⇧⌘E', 'Save song as file…': '⇧⌘S'});
    await page.key('Escape'); await closed();
    ok('Song Menu: Undo · Redo · Fit whole song · Keyboard shortcuts · Export audio… · Export MIDI… · Export video… · Save song as file… · Import audio file… · Clear all');

    // ---- Tab follows what is seen: the band's tools before the track headers, by document order.
    const tabOrder = await read(`(() => { const all = [...document.querySelectorAll('#tracks-band button, #tracks-band input, #tracks-band [tabindex]')].filter(e => e.tabIndex >= 0 && e.offsetParent);
      const at = sel => all.indexOf(document.querySelector(sel));
      return {zoom: at('#tracks-band .tracks-zoom-out'), count: at('#tracks-band .tracks-count-in'), follow: at('#tracks-band .tracks-follow'), head: at(${J(head(0) + ' .tracks-name')}), positive: [...document.querySelectorAll('[tabindex]')].filter(e => e.tabIndex > 0).length}; })()`);
    assert.ok(tabOrder.zoom >= 0 && tabOrder.zoom < tabOrder.count && tabOrder.count < tabOrder.follow && tabOrder.follow < tabOrder.head, 'zoom, count-in, snap, follow before the headers: ' + J(tabOrder));
    assert.equal(tabOrder.positive, 0, 'no tabindex above 0');
    ok('Tab: the band\'s tools, then the headers (' + J(tabOrder) + ')');

    // ---- A right-click on the header: the same list, at the pointer.
    const hb = await read(`(r => ({x: r.left + 40, y: r.top + r.height - 10}))(document.querySelector(${J(head(0))}).getBoundingClientRect())`);
    await page.mouse('mouseMoved', hb.x, hb.y); await page.mouse('mousePressed', hb.x, hb.y, {button: 'right', buttons: 2}); await page.mouse('mouseReleased', hb.x, hb.y, {button: 'right', buttons: 2});
    await opened('Options · Track 1');
    assert.deepEqual(labels(await menu()), more, 'the header’s right-click is ⋯');
    const at = await read(`(r => ({x: Math.round(r.left), y: Math.round(r.top)}))(document.querySelector('.kit-pop').getBoundingClientRect())`);
    assert.ok(Math.abs(at.x - hb.x) <= 2, 'at the pointer: ' + J({at, hb}));
    await page.key('Escape'); await closed();
    ok('A right-click on Track 1’s header opens its ⋯ list at the pointer');

    // ---- The take badge: Takes.
    const region = t => read(`(() => {
      const c = document.querySelector('.note-timeline-canvas'), r = c.getBoundingClientRect(), v = __vizi.timeline;
      for (let y = 36; y < r.height; y++) for (let x = 0; x < r.width; x++) { const h = v.hit(x, y); if (h?.region != null && h.track === ${t} && h.strip) return {layer: h.region, x0: r.left + h.x0, x1: r.left + h.x1, y0: r.top + h.y0, y1: r.top + h.y1, cx: r.left}; }
      return null; })()`);
    const r0 = await region(0);
    assert.ok(r0, 'Track 1’s part');
    await page.click(Math.max(r0.x0, r0.cx) + 5 + 12, r0.y0 + 7);
    await opened('Takes · Track 1');
    m = await menu();
    assert.deepEqual(m.rows.map(r => r === '-' ? '-' : [r.label, r.checked, r.danger]), [['Take 1', 'false', false], ['Take 2', 'true', false], ['Take 3', 'false', false], '-', ['Delete take', null, true]]);
    await shot('menu-takes', `document.querySelector('.kit-pop').getBoundingClientRect()`, 80);
    await page.key('Escape'); await closed();
    ok('The take badge opens Takes: Take 1 · Take 2 (checked) · Take 3, then Delete take in danger');

    // ---- A right-click on a part: it is selected, and ⋯ opens there with its takes.
    const r1 = await region(1), px = Math.round((r1.x0 + r1.x1) / 2), py = Math.round(r1.y0 + (r1.y1 - r1.y0) * .7);
    await page.mouse('mouseMoved', px, py); await page.mouse('mousePressed', px, py, {button: 'right', buttons: 2}); await page.mouse('mouseReleased', px, py, {button: 'right', buttons: 2});
    await opened('Options · Track 2');
    assert.deepEqual(await read(`(s => [s.kind, s.layer])(__vizi.timeline.selection())`), ['region', r1.layer], 'the part is selected');
    const partMenu = labels(await menu());
    assert.ok(!partMenu.includes('Take 1') && partMenu[0] === 'Edit notes' && partMenu[1] === 'Copy' && !(await menu()).rows[0]?.off, 'Track 2’s part: no takes; Copy first and enabled for the selected part: ' + J(partMenu));
    await shot('menu-region-context', `(a => { const b = document.querySelector('.note-timeline-canvas').getBoundingClientRect(); const l = Math.min(a.left, ${px}) - 80, t = Math.min(a.top, ${py}) - 60; return {x: l, y: t, width: Math.max(a.right, ${px}) - l + 80, height: Math.max(a.bottom, ${py}) - t + 40}; })(document.querySelector('.kit-pop').getBoundingClientRect())`, 0);
    await page.clickOn('.kit-pop [role=menu] [data-label="Duplicate"]'); await closed();
    await page.waitFor(`__vizi.looper.regions().filter(r => r.track === 1).length === 2`, {what: 'the part duplicated'});
    // On Track 1's part: its takes alone.
    const r0b = await region(0), qx = Math.round((r0b.x0 + r0b.x1) / 2), qy = Math.round(r0b.y0 + (r0b.y1 - r0b.y0) * .75);
    await page.mouse('mouseMoved', qx, qy); await page.mouse('mousePressed', qx, qy, {button: 'right', buttons: 2}); await page.mouse('mouseReleased', qx, qy, {button: 'right', buttons: 2});
    await opened('Options · Track 1');
    assert.deepEqual(labels(await menu()).slice(0, 5), ['Edit notes', 'Take 1', 'Take 2', 'Take 3', 'Copy']);
    await page.key('Escape'); await closed();
    ok('A right-click on a part selects it and opens ⋯ there (Duplicate duplicated Track 2’s part; Track 1’s lists its takes)');

    // Its Delete deletes that part alone, and says so; Clear Track stays with the track's own.
    const last = await read(`Math.max(...__vizi.looper.regions().filter(r => r.track === 1).map(r => r.layer))`);
    await read(`__vizi.timeline.select({kind: 'region', layer: ${last}}), true`); await sleep(150);
    await page.clickOn(head(1) + ' .tracks-more'); await opened('Options · Track 2');
    const del = (await menu()).rows.find(r => r.label === 'Delete');
    assert.deepEqual([del?.off, del?.sc], [false, '⌫']);
    await page.clickOn('.kit-pop [role=menu] [data-label="Delete"]'); await closed();
    await page.waitFor(`__vizi.looper.regions().filter(r => r.track === 1).length === 1`, {what: 'the part deleted'});
    await page.waitFor(`(window.__noteLast?.() ?? '') === 'Part deleted · ⌘Z to undo'`, {timeout: 4000, what: 'what went, and how to undo it'});
    await page.key('z', 4); await page.waitFor(`__vizi.looper.regions().filter(r => r.track === 1).length === 2`, {what: 'one Undo'});
    ok('Delete in a part\'s menu deletes that part: "Part deleted · ⌘Z to undo"');

    // ⌘X on a part: its copy is the engine's to answer, then it goes, as one Undo; ⌘V puts it back at the playhead.
    const ofTwo = n => page.waitFor(`__vizi.looper.regions().filter(r => r.track === 1).length === ${n}`, {what: n + ' parts on Track 2'});
    await read(`__vizi.timeline.select({kind: 'region', layer: ${last}}), true`); await sleep(150);
    await fake.clearCommands(); await page.key('x', 4); await ofTwo(1);
    await page.waitFor(`(window.__noteLast?.() ?? '') === 'Part cut · ⌘Z to undo'`, {timeout: 4000, what: 'Cut says so, once'});
    assert.deepEqual((await fake.messages('edit')).map(m => m.action.kind), ['regionCopy', 'regionDelete'], 'one copy, one delete');
    await page.key('z', 4); await ofTwo(2);
    ok('⌘X on a part: copied and gone, and one Undo brings it back');

    // Copy a note and address a different lane from its own menu. Merely
    // opening it must neither change the selection nor arm a different track.
    const sourceNote = await read('__vizi.looper.notes(false).find(n => n.track === 0)');
    const chooseNote = () => read(`__vizi.timeline.select({kind:'notes',ids:[${sourceNote.id}]}), true`);
    const pitches = () => read('[0,1].map(t => __vizi.looper.notes(false).filter(n => n.track === t).map(n => n.midi).sort())');
    const beforePaste = await pitches();
    await chooseNote();
    assert.ok(await read("__vizi.timeline.run('copy').done"));
    await page.clickOn(head(1) + ' .tracks-more'); await opened('Options · Track 2');
    const other = await menu();
    assert.ok(!labels(other).some(l => ['Louder','Softer','Velocity…'].includes(l)), 'an unrelated selection has no velocity controls here');
    for (const label of ['Copy','Duplicate','Split','Cycle to selection']) assert.ok(other.rows.find(r => r.label === label)?.off, label + ' stays off');
    assert.equal(other.rows.find(r => r.label === 'Paste')?.off, false);
    assert.deepEqual(await read('[__vizi.timeline.selection().ids,__vizi.looper.armed]'), [[sourceNote.id],0]);
    await page.clickOn('.kit-pop [role=menu] [data-label="Paste"]'); await closed();
    await page.waitFor('__vizi.timeline.selection().track === 1', {what:'the pasted note selected on Track 2'});
    assert.deepEqual(await pitches(), [beforePaste[0], [...beforePaste[1],sourceNote.midi].sort()]);
    assert.equal(await read('__vizi.looper.armed'), 0, 'Paste preserves the record target');
    await page.key('z', 4);
    await page.waitFor(`__vizi.looper.notes(false).filter(n => n.track === 1).length === ${beforePaste[1].length}`, {what:'Undo restores Track 2'});
    assert.deepEqual(await pitches(), beforePaste);

    // An add can scroll the selected lane off screen. Delete must not clear it.
    await page.clickOn(head(0) + ' .tracks-name');
    assert.equal(await read('__vizi.timeline.selection().kind'), 'track');
    await page.clickOn('#tracks-band .tracks-add');
    await page.waitFor('__vizi.looper.armed === 2 && __vizi.looper.tracksInUse === 3', {what:'Track 3 armed'});
    assert.deepEqual(await read("[__vizi.timeline.selection().kind,__vizi.timeline.can('delete')]"), [null,false]);
    await page.key('Delete');
    await page.key('z', 4);
    await page.waitFor('__vizi.looper.tracksInUse === 2 && !__vizi.timeline.lanes.moving', {what:'one Undo removes the blank track'});
    assert.deepEqual(await pitches(), beforePaste);
    ok('Menu edits stay on the addressed track and Add track leaves no stale Delete target');

    // ---- The audio track's word opens its sheet: a dialog of kit controls, not a Menu.
    await page.clickOn(head(1) + ' .tracks-instrument'); await opened('Instrument · Track 2');
    await page.clickOn('.kit-pop [role=menu] [data-label=Audio]'); await closed();
    // Track 2 has parts. The new Audio button must preserve them, just like the old menu action.
    assert.equal(await read(`document.querySelector(${J(head(1))}).dataset.kind`), 'midi');
    assert.equal((await fake.messages('trackKind')).length, 0, 'a populated track cannot be converted');
    await read(`__vizi.looper.clearTrack(1), true`);
    await page.waitFor(`!__vizi.looper.regions().some(r => r.track === 1)`, {what: 'Track 2 cleared'});
    await page.clickOn(head(1) + ' .tracks-instrument'); await opened('Instrument · Track 2');
    await page.clickOn('.kit-pop [role=menu] [data-label=Audio]'); await closed();
    await page.waitFor(`document.querySelector(${J(head(1))}).dataset.kind === 'audio'`, {what: 'Track 2 audio'});
    assert.equal(await read(`document.querySelector(${J(head(1) + ' .tracks-instrument')}).getAttribute('aria-haspopup')`), 'dialog');
    await chooseNote();
    await page.clickOn(head(1) + ' .tracks-more'); await opened('Options · Track 2');
    // MIDI notes cannot paste into an audio lane: Paste stays and says which track to choose.
    assert.equal((await menu()).rows.find(r => r.label === 'Paste')?.off, false);
    const beforeRefusal = await pitches();
    await page.clickOn('.kit-pop [role=menu] [data-label="Paste"]'); await closed();
    await page.waitFor(`(window.__noteLast?.() ?? '') === 'Choose a notes track to paste these notes.'`, {timeout: 4000, what: 'which track to choose'});
    assert.deepEqual(await pitches(), beforeRefusal, 'nothing pasted');
    await page.clickOn(head(1) + ' .tracks-instrument');
    await page.waitFor(`!!document.querySelector('.tracks-sheet[role=dialog]')`, {what: 'the input sheet'});
    const sheet = await read(`(s => ({label: s.getAttribute('aria-label'), menus: document.querySelectorAll('.kit-pop [role=menu]').length, display: !!s.querySelector('[data-kit=display]'),
      kind: [...s.querySelectorAll('.tracks-kind [role=radio]')].map(b => b.textContent + ':' + b.getAttribute('aria-checked')), pickers: s.querySelectorAll('[data-kit=picker]').length,
      latch: s.querySelector('[data-kit=latch]')?.textContent, window: s.querySelector('[role=spinbutton]')?.getAttribute('aria-label'), expanded: document.querySelector(${J(head(1) + ' .tracks-instrument')}).getAttribute('aria-expanded')}))(document.querySelector('.tracks-sheet'))`);
    assert.deepEqual(sheet, {label: 'Track 2 input', menus: 0, display: true, kind: ['MIDI:false', 'Audio:true'], pickers: 2, latch: 'Monitor', window: 'Gain', expanded: 'true'});
    // Placed beside its header, over the lanes: Arm and the meter stay in view, and it is not over the scene.
    const place = await read(`(() => { const s = document.querySelector('.tracks-sheet').getBoundingClientRect(), h = document.querySelector(${J(head(1))}).getBoundingClientRect(), b = document.getElementById('tracks-band').getBoundingClientRect();
      return {overHead: s.left < h.right && s.right > h.left && s.top < h.bottom && s.bottom > h.top, left: Math.round(s.left), headRight: Math.round(h.right), top: Math.round(s.top), band: Math.round(b.top)}; })()`);
    assert.ok(!place.overHead, 'the sheet leaves its header in view: ' + J(place));
    assert.ok(place.left >= place.headRight, 'the sheet stands over the lanes: ' + J(place));
    await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1400, 100); await sleep(400);
    await shot('input-sheet', `document.querySelector('.tracks-sheet').getBoundingClientRect()`, 40);
    // Choosing MIDI in its head: the sheet gives way to the instrument Menu at the same word.
    const midi = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))([...document.querySelectorAll('.tracks-sheet .tracks-kind [role=radio]')][0].getBoundingClientRect())`);
    await page.click(midi.x, midi.y);
    await opened('Instrument · Track 2');
    assert.equal(await read(`!document.querySelector('.tracks-sheet')`), true, 'the sheet gave way');
    await page.key('Escape'); await closed();
    ok('The input sheet: ' + J(sheet) + '; MIDI in its head turns it into the instrument Menu');

    assert.deepEqual(errors, [], 'no page errors');
  } finally { close(); }
}

// ===== The website (no menu bar): the band's Song Menu reaches Undo, Redo, Fit and Keyboard shortcuts (the band's own
// sheet: no Help panel there) and Clear all; no Export; ⋯ holds only the track's actions.
{
  const {page, close} = await launch({root: ROOT, width: 1440, height: 900});
  const errors = watch(page);
  try {
    const {read, shot, opened, closed} = helpers(page);
    await page.goto(page.url('index.html?mute=1&test&scene=cloud&deal=' + DEAL));
    await page.waitFor(`!!window.__vizi && !!document.getElementById('tracks-toggle') && !document.documentElement.classList.contains('note-loading')`, {timeout: 30000, what: 'the website page'});
    await read(`window.__vizi.welcome?.current?.stop?.(), true`); await sleep(600);
    await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(800);
    await page.clickOn('.tracks-head[data-track="0"] .tracks-more'); await opened('Options · Track 1');
    const track = await read(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].map(i => i.dataset.label)`);
    assert.ok(!track.some(l => /^(Export|Undo|Redo|Keyboard)/.test(l)), 'the track\'s actions only: ' + J(track));
    await page.key('Escape'); await closed();
    await page.clickOn('#tracks-band .tracks-song'); await opened('Song');
    const web = await read(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].map(i => i.dataset.label)`);
    assert.deepEqual(web, ['Recall…', 'Undo', 'Redo', 'Add 8 bars', 'Fit whole song', 'Snap grid…', 'Keyboard shortcuts', 'Clear all'], 'the song\'s actions, no Export on the website');
    await page.clickOn('.kit-pop [role=menu] [data-label="Keyboard shortcuts"]');
    await page.waitFor(`!!document.querySelector('.tracks-sheet[data-kind=shortcuts][role=dialog]')`, {what: 'the shortcuts sheet'});
    const keys = await read(`[...document.querySelectorAll('.tracks-sheet .tracks-sheet-key')].map(r => [[...r.querySelectorAll('[data-kit=keycap]')].map(k => k.textContent).join(' '), r.querySelector('dd').textContent])`);
    const band = await read(`Promise.all([import('/src/ui/shortcuts.js'),import('/src/desktop/capabilities.js')]).then(([m,host]) => m.bandShortcuts(false,host.desktopCapabilities.desktopApp).map(([k, w]) => [m.printKeys(k), w]))`);
    assert.deepEqual(keys, band, 'the band’s table, each key on a key face');
    await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1400, 100); await sleep(300);
    await shot('web-shortcuts-sheet', `document.querySelector('.tracks-sheet').getBoundingClientRect()`, 40);
    await page.key('Escape'); await page.waitFor(`!document.querySelector('.tracks-sheet')`, {what: 'Esc closes it'});
    ok('Website: the Song Menu has Undo, Redo, Fit, Keyboard shortcuts (the band’s sheet of ' + keys.length + ' keys) and Clear all, no Export');
    assert.deepEqual(errors, [], 'no page errors on the website');
  } finally { close(); }
}
console.log(JSON.stringify({accepted: true}));
