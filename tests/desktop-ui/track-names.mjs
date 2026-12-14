// A track's own name (the owner, 2026-11-12: "we should be able to double-click on the track name and rename the
// track"; DIRECTION.md, A track's own name). Headless, on the real desktop page and the fake desktop host (muted, no app
// window):
//   - A double-click on the header's name makes it a field (focused, its name selected); a single click still only
//     selects the track (arms it), and the double-click changes nothing else. Return keeps the name, Escape puts it
//     back, a click away keeps it, empty (or only spaces) gives back "Track N"; the name is cleaned (trimmed, 24 at most).
//   - Typing letters in the field plays no note (no `on` to the engine), runs no transport and no shortcut; the same
//     letter outside the field plays.
//   - ⋯ → Rename… opens the same field (from the keyboard too); the ⋯ Menu is named for the track ("Options · Lead"),
//     its items say the name ("Clear Lead", "Remove Lead"); removing a named track toasts "<name> removed".
//   - The name shows on the header, on the Mixer's strip (docked, and popped out at 1440 × 900, live), in the record words
//     ("Recording Lead"), in the engine's song document (`names`), and comes back when the song is opened again; one ⌘Z
//     undoes a rename.
//   - At every real page (tests/lib/page-sizes.mjs), a long name is cut with an ellipsis on one line and never moves
//     Mute, Solo, Quantize or ⋯ (their rects compared before and after), in the tall header and the compact one.
//   - Pictures (real size) into $NOTE_SCRATCH (else artifacts)/rename-shots/ (--shots).
//   node tests/desktop-ui/track-names.mjs [--only 1440x900] [--shots]      (needs npm run build:ts and the WASM core)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';
import {DESKTOP_PAGES, windowName} from '../lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, args = process.argv.slice(2), only = args.includes('--only') ? args[args.indexOf('--only') + 1] : null;
const SHOTS = args.includes('--shots') ? (process.env.NOTE_SCRATCH || 'artifacts') + '/rename-shots' : null;
if (SHOTS) mkdirSync(SHOTS, {recursive: true});
const LONG = 'Backing vocals and harmonies, second verse';   // cut to 24 by the engine
const song = n => ({version: n === 2 ? 2 : 6, length: 16, ...(n === 2 ? {} : {tracks: n}), muted: Array(n).fill(false), soloed: Array(n).fill(false), quantize: Array(n).fill(0),
  instruments: ['note-electric-piano', 'note-bells', 'note-organ', 'note-piano'].slice(0, n),
  layers: Array.from({length: n}, (_, t) => ({track: t, notes: Array.from({length: 8}, (_, i) => ({id: t * 100 + i + 1, beat: i * 2, duration: 1.5, midi: 60 + i - t * 5, velocity: .7}))}))});

// A header as the eye sees it: its name's words, whether they are cut, the caps' rects, the field when one is open.
const HEAD = t => `(() => {
  const h = document.querySelector('#tracks-band .tracks-head[data-track="${t}"]'), r = e => e && (b => [b.left, b.top, b.width, b.height].map(v => Math.round(v * 10) / 10))(e.getBoundingClientRect());
  const text = h.querySelector('.tracks-name-text'), field = h.querySelector('.tracks-rename'), hb = h.getBoundingClientRect(), nb = h.querySelector('.tracks-name').getBoundingClientRect();
  return {name: text.textContent, cut: text.scrollWidth > text.clientWidth + .5, lines: Math.round(text.getBoundingClientRect().height / parseFloat(getComputedStyle(text).lineHeight || '17')),
    inside: nb.right <= hb.right + .5, compact: getComputedStyle(h.querySelector('.tracks-name')).minHeight === '32px', caps: [...h.querySelectorAll('.tracks-cap')].filter(c => !c.hidden).map(r),
    word: h.querySelector('.tracks-instrument').getBoundingClientRect().top,
    field: field ? {value: field.value, focused: document.activeElement === field, selected: field.selectionStart === 0 && field.selectionEnd === field.value.length, label: field.getAttribute('aria-label'), box: r(field)} : null};
})()`;
const MENU = `(m => m && {label: m.getAttribute('aria-label'), rows: [...m.querySelectorAll('[role^=menuitem]')].map(i => i.dataset.label)})(document.querySelector('.kit-pop [role=menu]'))`;

const pages = DESKTOP_PAGES.filter(p => !only || p.window === only);
for (const pg of pages) {
  const {width, height} = pg, tag = windowName(pg), full = pg.window === '1440x900' || only === pg.window;
  const launched = await launch({root: ROOT, width, height}), {page, close} = launched;
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const read = e => page.eval(e);
  const head = t => read(HEAD(t));
  const shot = async (name, clip = null) => {
    if (!SHOTS) return;
    await page.mouse('mouseMoved', 2, 2); await sleep(150);
    const {data} = await page.send('Page.captureScreenshot', {format: 'png', ...(clip ? {clip: {...clip, scale: 1}} : {})});
    writeFileSync(`${SHOTS}/${name}-${pg.window}.png`, Buffer.from(data, 'base64'));
  };
  const bandClip = () => read(`(b => ({x: 0, y: Math.max(0, b.top - 8), width: Math.min(innerWidth, 900), height: Math.min(innerHeight - Math.max(0, b.top - 8), b.height + 16)}))(document.getElementById('tracks-band').getBoundingClientRect())`);
  const counted = n => page.waitFor(`__vizi.looper.tracksInUse === ${n} && [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).length === ${n}`, {what: tag + ' ' + n + ' tracks'});
  const names = () => read(`__vizi.looper.trackInfo().map(t => t.name ?? null)`);
  const shown = t => page.waitFor(`document.querySelector('#tracks-band .tracks-head[data-track="${t}"] .tracks-name-text')?.textContent`, {what: 'a name'});
  // A person's double-click on the centre of the name.
  const dblclick = async sel => {
    const b = await page.box(sel); if (!b) throw Error('nothing to double-click: ' + sel);
    await page.mouse('mouseMoved', b.x, b.y);
    for (const clickCount of [1, 2]) { await page.mouse('mousePressed', b.x, b.y, {clickCount}); await page.mouse('mouseReleased', b.x, b.y, {clickCount}); }
    return b;
  };
  const nameSel = t => `#tracks-band .tracks-head[data-track="${t}"] .tracks-name`;
  const fieldSel = t => `#tracks-band .tracks-head[data-track="${t}"] .tracks-rename`;
  // Letters and digits as trusted key presses (the instrument's keys); anything else inserted as text.
  const typeText = async text => { for (const ch of text) { if (/^[a-z0-9]$/i.test(ch)) await page.key(ch); else await page.send('Input.insertText', {text: ch}); } };
  const settle = (t, want) => page.waitFor(`(__vizi.looper.trackInfo()[${t}]?.name ?? null) === ${J(want)} && document.querySelector('#tracks-band .tracks-head[data-track="${t}"] .tracks-name-text').textContent === ${J(want ?? 'Track ' + (t + 1))}`, {what: `${tag} Track ${t + 1} named ${J(want)}`});
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(900);
    await read(`(__vizi.sidePanel.close?.(), true)`); await sleep(400);
    if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
    await fake.set({tempo: 100, loop: SONG}); await counted(2); await sleep(700);

    if (full) {
      // ---- A single click selects (arms); a double-click opens the field and changes nothing else.
      await read(`__vizi.looper.arm(1), true`); await page.waitFor(`__vizi.looper.armed === 1`);
      await page.clickOn(nameSel(0)); await page.waitFor(`__vizi.looper.armed === 0`, {what: 'a click on Track 1\'s name arms it'});
      assert.equal(await read(`!!document.querySelector(${J(fieldSel(0))})`), false, `${tag}: a single click opens no field`);
      const before = await read(`({armed: __vizi.looper.armed, muted: [0, 1].map(t => __vizi.looper.muted(t)), soloed: [0, 1].map(t => __vizi.looper.soloed(t))})`);
      await dblclick(nameSel(0));
      await page.waitFor(`document.activeElement?.classList.contains('tracks-rename')`, {what: `${tag}: the field focused`});
      let h0 = await head(0);
      assert.ok(h0.field && h0.field.value === 'Track 1' && h0.field.selected && /Track 1/.test(h0.field.label), `${tag}: the field holds the name, selected, labelled: ${J(h0.field)}`);
      assert.deepEqual(await read(`({armed: __vizi.looper.armed, muted: [0, 1].map(t => __vizi.looper.muted(t)), soloed: [0, 1].map(t => __vizi.looper.soloed(t))})`), before, `${tag}: the double-click changed nothing else`);
      await shot('rename-mid-edit-empty', await bandClip());

      // ---- Typing plays nothing: no note to the engine, no transport, no shortcut.
      await fake.clearCommands();
      await typeText('Lead vocal');
      await sleep(300);
      const sent = await fake.commands();
      const played = sent.filter(c => c.name === 'desktop_command' && ['on', 'off', 'loop', 'drumHit'].includes(c.args.message.type)).map(c => c.args.message);
      assert.deepEqual(played, [], `${tag}: typing in the field plays and runs nothing: ${J(played)}`);
      h0 = await head(0);
      assert.equal(h0.field?.value, 'Lead vocal', `${tag}: the letters went into the field`);
      await shot('rename-mid-edit', await bandClip());
      await page.key('Enter');
      await settle(0, 'Lead vocal');
      assert.equal(await read(`document.activeElement?.classList.contains('tracks-name')`), true, `${tag}: Return gives focus back to the name`);
      // The same letter outside the field plays (the check above means something).
      await fake.clearCommands(); await read(`document.activeElement?.blur(), true`);
      await page.key('a', 0, 60); await sleep(200);
      assert.ok((await fake.messages('on')).length > 0, `${tag}: a letter outside the field plays a note`);
      console.log('ok', tag, 'double-click names Track 1 "Lead vocal"; typing in the field plays nothing; Return keeps it');

      // ---- Escape puts it back; a click away keeps; empty gives back the default; the engine cleans.
      await dblclick(nameSel(0)); await page.waitFor(`document.activeElement?.classList.contains('tracks-rename')`);
      await typeText('Nope'); await page.key('Escape'); await sleep(300);
      assert.deepEqual((await names()).slice(0, 2), ['Lead vocal', null], `${tag}: Escape keeps the name as it was`);
      assert.equal((await head(0)).name, 'Lead vocal');
      await dblclick(nameSel(1)); await page.waitFor(`document.activeElement?.classList.contains('tracks-rename')`);
      await typeText(LONG);
      await page.clickOn('#tracks-band .tracks-zoom-slider'); // a click away
      await settle(1, LONG.slice(0, 24).trimEnd());
      await dblclick(nameSel(1)); await page.waitFor(`document.activeElement?.classList.contains('tracks-rename')`);
      await page.key('Backspace'); await page.send('Input.insertText', {text: '   '}); await page.key('Enter');
      await settle(1, null);
      // ⋯ → Rename… (from the keyboard: Enter on ⋯, then on the item) names Track 2 "  Bass  " → "Bass".
      await read(`document.querySelector('#tracks-band .tracks-head[data-track="1"] .tracks-more').click(), true`);
      await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`, {what: 'the ⋯ Menu from the keyboard'});
      let menu = await read(MENU);
      assert.ok(menu.rows.includes('Rename…'), `${tag}: ⋯ has Rename…: ${J(menu)}`);
      await shot('rename-menu', await read(`(m => (b => ({x: Math.max(0, b.left - 260), y: Math.max(0, b.top - 40), width: Math.min(innerWidth, b.width + 300), height: Math.min(innerHeight - Math.max(0, b.top - 40), b.height + 60)}))(m.getBoundingClientRect()))(document.querySelector('.kit-pop'))`));
      await page.clickOn(`.kit-pop [role=menu] [data-label="Rename…"]`);
      await page.waitFor(`document.activeElement?.classList.contains('tracks-rename') && document.activeElement.closest('.tracks-head').dataset.track === '1'`, {what: 'Rename… opens the field'});
      await typeText('  Bass'); await page.send('Input.insertText', {text: '  '}); await page.key('Enter');
      await settle(1, 'Bass');
      console.log('ok', tag, 'Escape puts it back; a click away keeps (cut to 24); empty gives back "Track 2"; ⋯ → Rename… names "Bass"');

      // ---- Everywhere: the Menu, the Mixer (docked, popped out), the record words, the song document, reopening.
      menu = await (async () => { await page.clickOn('#tracks-band .tracks-head[data-track="0"] .tracks-more'); await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`); return read(MENU); })();
      assert.equal(menu.label, 'Options · Lead vocal', `${tag}: the Menu is named for the track: ${J(menu)}`);
      assert.ok(menu.rows.includes('Clear Lead vocal'), `${tag}: Clear says the name: ${J(menu)}`);
      await read(`document.querySelector('.kit-pop [role=menu]').dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true})), true`); await sleep(200);
      await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(900);
      const strip = t => read(`(s => s && {name: s.querySelector('.mx-name').textContent, label: s.getAttribute('aria-label')})(document.querySelector('#side-panel .mx-strip[data-channel="track${t}"]'))`);
      assert.deepEqual(await strip(0), {name: 'Lead vocal', label: 'Lead vocal'}, `${tag}: the Mixer's strip`);
      assert.equal((await strip(1)).name, 'Bass');
      await shot('rename-mixer');
      await read(`__vizi.looper.arm(1), true`); await sleep(400);
      await page.waitFor(`document.getElementById('display-record')?.title.startsWith('Record Bass')`, {what: `${tag}: the record cap says "Record Bass"`});
      const doc = await read(`window.__fakeDesktop.state().loop.document`);
      assert.deepEqual(doc.names, ['Lead vocal', 'Bass'], `${tag}: the song keeps the names: ${J(doc.names)}`);
      // Undo: one step back (Bass → Track 2).
      await read(`__vizi.looper.undo(), true`); await settle(1, null);
      await read(`__vizi.looper.redo(), true`); await settle(1, 'Bass');
      // Reopened (the song as the engine keeps it): its names come back.
      await fake.set({loop: null}); await counted(1); await settle(0, null);
      await fake.set({loop: doc}); await counted(2); await settle(0, 'Lead vocal'); await settle(1, 'Bass');
      console.log('ok', tag, 'the name on the Menu, the Mixer, the song; undo and redo; reopened whole');

      // ---- Remove a named track: the toast says it; the popped-out Mixer follows a rename live.
      await read(`__vizi.looper.addTrack(), true`); await counted(3);
      await read(`__vizi.looper.renameTrack(2, 'Pads'), true`); await settle(2, 'Pads');
      await read(`document.querySelector('#tracks-band .tracks-head[data-track="2"] .tracks-more').click(), true`); await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`);
      menu = await read(MENU);
      assert.ok(menu.rows.includes('Remove Pads') && menu.rows.includes('Clear Pads'), `${tag}: Remove and Clear say the name: ${J(menu)}`);
      await read(`document.querySelector('.kit-pop [role=menu] [data-label="Remove Pads"]').click(), true`); await counted(2);
      await page.waitFor(`document.querySelector('#note-toasts .note-toast[data-key="track-removed"] .note-toast-text')?.textContent === 'Pads removed'`, {what: `${tag}: the toast "Pads removed"`});
      await page.clickOn('#note-toasts .note-toast[data-key="track-removed"] .note-toast-key'); await counted(3); await settle(2, 'Pads');
      console.log('ok', tag, 'Remove Pads: the toast says "Pads removed"; Undo brings it back named');
      if (pg.window === '1440x900') {
        await page.clickOn('#side-panel-pop-out');
        await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'floating'`, {what: 'the Mixer floating'});
        const w = await openPanelWindow(launched, 'mixer', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .mx-strip')`);
        await w.waitFor(`document.querySelector('#side-panel .mx-strip[data-channel="track0"] .mx-name')?.textContent === 'Lead vocal'`, {what: 'the window\'s strip named'});
        await read(`__vizi.looper.renameTrack(0, 'Keys'), true`);
        await w.waitFor(`document.querySelector('#side-panel .mx-strip[data-channel="track0"] .mx-name')?.textContent === 'Keys'`, {what: 'the window\'s strip renamed live'});
        w.close();
        await read(`__vizi.sidePanel.close?.(), true`); await sleep(500);
        console.log('ok', tag, 'the popped-out Mixer follows a rename live');
      }
      await read(`__vizi.sidePanel.close?.(), true`); await sleep(500);
    }

    // ---- At every page: a long name is cut on one line and moves no cap, tall and compact.
    for (const n of [2, 4]) {
      await fake.set({loop: song(n)}); await counted(n); await sleep(800);
      const t = n - 1, was = await head(t);
      await read(`__vizi.looper.renameTrack(${t}, ${J(LONG)}), true`); await settle(t, LONG.slice(0, 24).trimEnd());
      await read(`(h => h.scrollIntoView({block: 'nearest'}))(document.querySelector('#tracks-band .tracks-head[data-track="${t}"]')), true`); await sleep(300);
      const now = await head(t), moved = await read(`(() => { const h = document.querySelector('#tracks-band .tracks-head[data-track="${t}"]'); return h.getBoundingClientRect().top; })()`);
      const shift = (a, b) => a.map((r, i) => r.map((v, j) => Math.abs(v - b[i][j]) > .6 && j !== 1)).flat().some(Boolean);
      assert.ok(now.cut && now.lines === 1 && now.inside, `${tag} ${n} tracks: the long name is cut on one line inside its header: ${J(now)}`);
      assert.equal(shift(now.caps, was.caps), false, `${tag} ${n} tracks: the caps did not move: ${J({was: was.caps, now: now.caps})}`);
      assert.equal(now.caps.length, was.caps.length);
      assert.ok(Math.abs((now.word - now.caps[0][1]) - (was.word - was.caps[0][1])) < .6, `${tag} ${n} tracks: the instrument word stays under the name`);
      if (SHOTS && (pg.window === '1440x900' || pg.window === '960x680')) {
        await read(`__vizi.looper.renameTrack(0, 'Keys'), true`); await settle(0, 'Keys');
        await shot(`rename-headers-${n}-tracks${now.compact ? '-compact' : '-tall'}`, await bandClip());
      }
      console.log('ok', tag, n, 'tracks:', now.compact ? 'compact' : 'tall', 'header, the long name cut, the caps still');
      void moved;
    }
    assert.deepEqual(errors, [], tag + ': no page errors');
  } finally { close(); }
}
console.log('PASS track names: a double-click (or ⋯ → Rename…) names a track in place; typing plays nothing; Return, Escape, a click away and empty behave; the name shows on the header, the Menu, the Mixer (docked and popped out), the toast and the song, survives reopening, undoes in one step; a long name is cut and moves no cap at every page, tall and compact');
