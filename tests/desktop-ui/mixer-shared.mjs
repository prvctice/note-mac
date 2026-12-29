// A song's shared channels on the Mixer (src/ui/panels/mixer-panel.ts, mixer-rack.ts) on the real desktop page and the fake
// desktop host: muted headless Chrome, no app window, no sound.
//   - A song without one: no Sends, no extra strip.
//   - Add → Shared channel: its strip stands before Master and is chosen; its rack is empty and says what to do next.
//   - Every track's rack ends in a send per channel; the Master's and a shared channel's own have none. A send's drag is
//     one undo step. The strip's level, pan, low cut, Mute and Solo, its meter and Reset.
//   - Named from its strip and from its rack's ⋯; removed, its strip and its sends go, and an undo brings them back.
//   - Many channels: the sends and the channel keys take more rows, at 1440 × 868 with the Tracks band open and at
//     640 × 648; nothing is cut or overlaps.
//   - Popped out, the Mixer's window has them too.
//   node tests/desktop-ui/mixer-shared.mjs     (needs the TypeScript build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify, ok = t => console.log('ok', t);
const song = tracks => ({version: 6, length: 16, tracks, muted: Array(tracks).fill(false), soloed: Array(tracks).fill(false), quantize: Array(tracks).fill(0),
  instruments: Array(tracks).fill('note-piano'), names: ['Keys', 'Organ', 'Bells', 'Piano', 'Strings', 'Bass'].slice(0, tracks),
  layers: Array.from({length: tracks}, (_, track) => ({track, notes: [{id: track + 1, beat: 0, duration: 1, midi: 60, velocity: .7}]}))});

function kit(page) {
  const read = e => page.eval(e);
  const state = () => read(`NoteDesktop.snapshot().racks`);
  const edit = e => read(`NoteDesktop.rack(${J({kind: 'shared', edit: e})})`);
  const pick = async label => { const sel = `.kit-pop .menu-row[data-label=${J(label)}]`; await page.waitFor(`!!document.querySelector(${J(sel)})`, {what: 'the Menu row ' + label}); await page.clickOn(sel); await sleep(300); };
  const toPage = async id => {
    await read(`[...document.querySelectorAll('.kit-shell > .head [role=radio]')].forEach(b => b.dataset.t = b.textContent.trim().toLowerCase()), true`);
    await page.clickOn(`.kit-shell > .head [role=radio][data-t=${id}]`); await sleep(400);
  };
  const choose = async key => { await page.clickOn(`.rk-strips .kit-row[data-strip=${key}] .main`); await sleep(300); };
  const drag = async (sel, dx, dy) => {
    const b = await page.box(sel); if (!b) throw Error('nothing to drag: ' + sel);
    await page.mouse('mouseMoved', b.x, b.y); await page.mouse('mousePressed', b.x, b.y);
    for (let i = 1; i <= 8; i++) { await page.mouse('mouseMoved', b.x + dx * i / 8, b.y + dy * i / 8, {held: true}); await sleep(25); }
    await page.mouse('mouseReleased', b.x + dx, b.y + dy); await sleep(400);
  };
  const sends = zone => read(`[...document.querySelectorAll('.rk-${zone} .rk-sends:not([hidden]) [data-send]')].map(k => [k.querySelector('.lab').textContent, k.getAttribute('aria-valuetext')])`);
  const strips = () => read(`[...document.querySelectorAll('.mx-strip:not([hidden])')].map(s => s.dataset.channel)`);
  /** Every shown control of the page inside the panel's body and clear of its neighbours. */
  const faults = () => read(`(() => {
    const shown = e => e.getClientRects().length > 0, box = e => e.getBoundingClientRect(), out = [];
    const big = document.querySelector('.rk-big'), display = document.querySelector('.kit-shell > .display-row .kit-display');
    const parts = [...big.querySelectorAll('.rk-strips .kit-row, .rk-head > *, .rk-unit, .rk-sends .kit-knob')].filter(shown);
    for (const p of parts) { const a = box(p), z = box(big); if (a.left < z.left - 1 || a.right > z.right + 1 || a.bottom > z.bottom + 1) out.push('out: ' + (p.textContent || p.className)); }
    for (let i = 0; i < parts.length; i++) for (let j = i + 1; j < parts.length; j++) { const a = box(parts[i]), b = box(parts[j]);
      if (a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1 && !parts[i].closest('.scrolls') && !parts[j].closest('.scrolls')) out.push('over: ' + parts[i].textContent + ' / ' + parts[j].textContent); }
    const sends = big.querySelector('.rk-sends');
    const more = [...document.querySelectorAll('.kit-shell .more, .kit-shell .kit-more')].some(shown);
    if (shown(sends) && box(sends).bottom > box(display).top + 1 && !more) out.push('the sends run under the display');
    return out;
  })()`);
  return {read, state, edit, pick, toPage, choose, drag, sends, strips, faults};
}

await withDesktopPage(async ({page, fake, errors, launched}) => {
  const {read, state, edit, pick, toPage, choose, drag, sends, strips, faults} = kit(page);
  await fake.set({loop: song(3)}); await sleep(800);
  await read(`__vizi.sidePanel.show('mixer'), true`); await sleep(900);
  assert.deepEqual(await strips(), ['track0', 'track1', 'track2', 'master']);
  await toPage('effects');
  assert.deepEqual(await sends('big'), [], 'a song without a shared channel has no sends');
  ok('a simple song: the Mixer as it was');

  // ---- Added where effects are added.
  await page.clickOn('.rk-big .rk-add'); await pick('Shared channel');
  await page.waitFor(`document.querySelector('.rk-strips .kit-row[data-strip=shared1] .main')?.getAttribute('aria-checked') === 'true' || document.querySelector('.rk-strips .kit-row[data-strip=shared1]')?.classList.contains('lit')`, {what: 'the new channel chosen'});
  assert.deepEqual((await state()).shared, [{id: 1, name: 'Shared 1'}]);
  assert.equal(await read(`document.querySelector('.rk-big .rk-empty').textContent`), 'Add an effect, then turn up a track’s send.');
  assert.deepEqual(await sends('big'), [], 'a shared channel sends nowhere');
  await page.clickOn('.rk-big .rk-add'); await pick('Delay');
  assert.deepEqual((await state()).strips.find(s => s.strip.kind === 'shared').units.map(u => [u.type, u.params.find(p => p.key === 'mix').value]), [['delay', 1]], 'its effect starts fully wet');
  ok('Add → Shared channel: chosen, empty, and its first effect');

  // ---- The sends.
  await choose('master'); assert.deepEqual(await sends('big'), []);
  await choose('track1'); assert.deepEqual(await sends('big'), [['Shared 1', '0%']]);
  await fake.clearCommands();
  await drag('.rk-big [data-send="1"] .dial', 40, -40);
  const sent = (await state()).shared[0].sends;
  assert.deepEqual(Object.keys(sent), ['track1']); assert.ok(sent.track1 > .1, J(sent));
  const moves = (await fake.commands()).filter(c => c.args?.message?.action?.edit?.kind === 'send');
  assert.equal(new Set(moves.map(c => c.args.message.gesture)).size, 1, 'one gesture');
  await fake.send({type: 'loop', action: 'undo'}); await sleep(400);
  assert.deepEqual(await sends('big'), [['Shared 1', '0%']], 'one undo takes the drag back');
  await edit({kind: 'send', id: 1, strip: {kind: 'track', track: 1}, value: .35}); await sleep(300);
  assert.deepEqual(await sends('big'), [['Shared 1', '35%']]);
  assert.equal(await read(`document.querySelector('.rk-big [data-send="1"]').getAttribute('aria-label')`), 'Organ send to Shared 1');
  ok('a send on every track, none on Master or the channel itself; a drag is one step');

  // ---- Its strip.
  await toPage('mix');
  assert.deepEqual(await strips(), ['track0', 'track1', 'track2', 'shared1', 'master']);
  assert.deepEqual(await read(`[...document.querySelectorAll('.mx-strip[data-channel=shared1] .mx-knobs .kit-knob .lab')].map(l => l.textContent)`), ['Low cut', 'Pan']);
  assert.ok(await read(`(() => { const y = s => document.querySelector('#mixer-' + s + '-pan').getBoundingClientRect().top; return Math.abs(y('shared1') - y('track0')) < 1; })()`), 'its knobs line up with the others');
  const focus = sel => read(`document.querySelector(${J(sel)}).focus(), true`);
  await focus('#mixer-shared1-level'); await page.key('ArrowDown'); await sleep(200);
  await focus('#mixer-shared1-pan'); await page.key('ArrowRight'); await sleep(200);
  await focus('#mixer-shared1-lowCut'); await page.key('ArrowUp'); await sleep(300);
  let c = (await state()).shared[0];
  assert.ok(c.level < 0 && c.pan > 0 && c.lowCut === 20, J(c));
  for (const k of ['mute', 'solo']) { await page.clickOn(`.mx-strip[data-channel=shared1] .mx-ms [aria-label="Shared 1 ${k}"]`); await sleep(250); }
  c = (await state()).shared[0]; assert.ok(c.mute && c.solo);
  await page.waitFor(`document.querySelector('.mx-strip[data-channel=shared1] .kit-fader .meter') && NoteDesktop.snapshot().audio.shared?.[0].peak === -18`, {what: 'its meter'});
  await page.clickOn('.mx-strip[data-channel=shared1] .mx-reset .kit-key'); await sleep(300);
  c = (await state()).shared[0]; assert.deepEqual([c.level, c.pan, c.lowCut, c.mute], [undefined, undefined, undefined, true], 'Reset: level, pan and low cut');
  await fake.send({type: 'loop', action: 'undo'}); await sleep(300);
  c = (await state()).shared[0]; assert.ok(c.level < 0 && c.pan > 0 && c.lowCut === 20, 'one undo takes the Reset back: ' + J(c));
  ok('its strip: low cut, pan, level, Mute, Solo, Reset; lined up with the others');

  // ---- Named and removed.
  const type = async text => { await page.send('Input.insertText', {text}); await page.key('Enter'); await sleep(300); };
  const title = `.mx-strip[data-channel=shared1] .mx-title`;
  await read(`document.querySelector(${J(title)}).dispatchEvent(new MouseEvent('dblclick', {bubbles: true, cancelable: true})), true`); await sleep(200);
  await type('Long echo');
  assert.equal((await state()).shared[0].name, 'Long echo');
  assert.equal(await read(`document.querySelector('#mixer-shared1-pan').getAttribute('aria-label')`), 'Long echo pan');
  await toPage('effects'); await choose('shared1');
  await page.clickOn('.rk-big .rk-channel'); await pick('Rename…'); await type('Echo');
  assert.equal(await read(`document.querySelector('.rk-strips .kit-row[data-strip=shared1] .main').getAttribute('aria-label')`), 'Echo, 1 effect');
  await page.clickOn('.rk-big .rk-channel'); await pick('Remove');
  assert.deepEqual((await state()).shared, []);
  await toPage('mix'); assert.deepEqual(await strips(), ['track0', 'track1', 'track2', 'master'], 'its strip goes with it');
  await fake.send({type: 'loop', action: 'undo'}); await sleep(400);
  assert.deepEqual(await strips(), ['track0', 'track1', 'track2', 'shared1', 'master'], 'an undo brings it back');
  assert.deepEqual((await state()).shared[0].sends, {track1: .35});
  await fake.send({type: 'loop', action: 'removeTrack', track: 0}); await sleep(400);
  assert.deepEqual((await state()).shared[0].sends, {track0: .35}, 'a track removed: the sends after it move up');
  ok('named from its strip and its rack; removed and undone with its sends');

  // ---- In the Mixer's own window.
  await read(`__vizi.sidePanel.popOut('mixer'), true`);
  await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'floating'`, {what: 'the Mixer floating'});
  const w = await openPanelWindow(launched, 'mixer', {width: 720, height: 760}, {}, `!!document.querySelector('.mx-strip[data-channel=shared1]')`);
  await w.eval(`document.querySelector('.mx-strip[data-channel=shared1] .mx-ms [aria-label$=" mute"]').click(), true`);
  await page.waitFor(`NoteDesktop.snapshot().racks.shared[0].mute !== true`, {what: 'its Mute in the window on the same channel'});
  w.close();
  ok('popped out: the same channels');
  assert.deepEqual(errors, []);
});

for (const [width, height, band] of [[1440, 868, true], [1440, 868, false], [640, 648, false]]) {
  await withDesktopPage(async ({page, fake, errors}) => {
    const {read, edit, toPage, choose, sends, faults} = kit(page);
    await fake.set({loop: song(6)}); await sleep(800);
    for (let i = 0; i < 5; i++) await edit({kind: 'add'});
    for (const type of ['phaser', 'plate']) await read(`NoteDesktop.rack(${J({kind: 'add', strip: {kind: 'track', track: 0}, type})})`);
    if (band) await page.clickOn('#tracks-toggle');
    await read(`__vizi.sidePanel.show('mixer'), true`); await sleep(900);
    await toPage('effects'); await choose('track0');
    assert.equal((await sends('big')).length, 5);
    assert.deepEqual(await faults(), [], `${width} × ${height}`);
    assert.deepEqual(errors, []);
    ok(`five channels at ${width} × ${height}${band ? ' with the Tracks band' : ''}: all five sends readable, nothing cut`);
  }, {width, height});
}
