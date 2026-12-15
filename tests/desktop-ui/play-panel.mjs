// The Play panel (src/ui/panels/play-panel.ts; docs/ui-pass/PLAN.md stage 5) on the real desktop page and the fake
// desktop host, then on the website (no host): muted headless Chrome, its own $TMPDIR profile, no window, no sound.
//   - Its doors: the Display's tempo (#hud) and the rail's Play word open it docked; again, it closes. One page (Key &
//     tempo; Chords is a panel of its own), so no page selector. It has the pop-out key (its window: pop-windows.mjs).
//   - The tempo: a drag on the hero window, its arrow keys, typing (Enter), and its minus and plus; the Display, the
//     store, the figures and the engine follow; typing plays no notes. Tap. The Click latch reaches the engine and
//     lights in the metronome's ink.
//   - Mode, root and scale: chosen in the kit controls (the scale a picker), kept across a reload; in Free the scale is
//     offered, parked, and choosing one turns In key on.
//   - The scale lit on the octave: for every root and every scale, exactly the scale's notes carry the lamp (the rest
//     quiet); Free marks none; a played note lights on its key.
//   - The beat lamps follow the click's beat; Tap pulses on a press.
//   - The display: its rest readout (tempo, meter, key, mode) follows the choices; a touched control names itself.
//   - The letters play notes while Play is docked.
//   - Two zones: Tempo (the window, the beats, Tap and Click) and Key (Free | In key, the octave at the zone's width, the
//     scale) side by side past a hairline; at a 400 px panel they stack, Tempo first.
//   - The display at the panel's foot, one line (a readout: no second keyboard); a short window keeps every
//     control in view, shorter still the controls scroll above it.
//   - The website opens Play from its tempo too.
//   node tests/desktop-ui/play-panel.mjs        (needs the TypeScript build)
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
async function browser(width = 1440, height = 900) {
  close?.();
  ({page, close} = await launch({root: ROOT, width, height}));
  page.on(m => {
    if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
  });
}
const read = expression => page.eval(expression);
const shows = () => read(`__vizi.sidePanel.shows('play')`);
const pageNow = () => read(`document.querySelector('#side-panel [role=radiogroup][aria-label="Play pages"] [aria-checked=true]')?.textContent ?? null`);
const status = () => read(`document.getElementById('side-panel-status').textContent`);
const settle = () => sleep(450);
// Nothing touched: focus off the panel and the pointer away, so the display reads out its rest.
const untouched = async () => { await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1300, 200); await sleep(200); };
const center = sel => read(`(r => r && r.width ? {x: r.left + r.width / 2, y: r.top + r.height / 2} : null)(document.querySelector(${J(sel)})?.getBoundingClientRect())`);
const enter = async () => { for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', {type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, ...(type === 'keyDown' ? {text: '\r', unmodifiedText: '\r'} : {})}); };
const radio = (group, name) => `[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label=${J(group)}] [role=radio]')].find(b => (b.getAttribute('aria-label') || b.textContent) === ${J(name)})`;
const choose = async (group, name) => { const b = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${radio(group, name)}.getBoundingClientRect())`); await page.click(b.x, b.y); await settle(); };

try {
  // ======================================================================== desktop, on the fake host
  await browser();
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=sunny'}); await sleep(1200);
  await page.clickOn('#kb-collapse'); await sleep(500);

  // ---- The doors.
  assert.equal(await shows(), null);
  assert.equal(await read(`document.getElementById('bpm-display').closest('#panel-park') !== null`), true, 'the view waits parked');
  await page.clickOn('#hud'); await settle();
  assert.equal(await shows(), 'docked', 'the Display\'s tempo opens Play docked');
  assert.equal(await pageNow(), null, 'one page: no page selector');
  assert.equal(await read(`!!document.querySelector('#side-panel .play-time') && !document.querySelector('#side-panel .chords-page')`), true, 'Key & tempo, and no Chords page');
  assert.equal(await read(`document.getElementById('bpm-display').closest('#side-panel') !== null`), true, 'its view moved into the panel');
  assert.equal(await read(`document.getElementById('hud').getAttribute('aria-expanded')`), 'true');
  assert.equal(await read(`document.getElementById('hud').getAttribute('aria-controls')`), 'side-panel');
  assert.equal(await read(`document.getElementById('side-panel-pop-out').hidden`), false, 'Play pops out (its window: pop-windows.mjs)');
  await page.clickOn('#hud'); await settle();
  assert.equal(await shows(), null, 'again: it closes');
  await page.waitFor(`document.getElementById('bpm-display').closest('#panel-park') !== null`, {what: 'its view parked again once the panel has gone'});
  await read(`document.getElementById('play-toggle').click(), true`); await settle();
  assert.equal(await shows(), 'docked', 'the rail\'s Play word opens it');
  ok('doors: the tempo and the Play word open it docked (Key & tempo, no page selector); again it closes; the pop-out key');

  // ---- The display at rest.
  assert.equal(await status(), 'tempo 100 bpm, meter 4/4, key C, mode free', 'the rest readout');

  // ---- Tempo: drag, keys, typing, steps; the engine and every surface follow; typing plays no notes.
  const TEMPOS = `({readout: __vizi.readout.bpm, figure: document.getElementById('bpm-num').textContent, spin: document.getElementById('bpm-display').getAttribute('aria-valuenow'), tempo: __vizi.tempo})`;
  const tempoIs = bpm => page.waitFor(`(t => t.tempo === ${bpm} && t.figure === '${bpm}' && t.spin === '${bpm}' && +t.readout === ${bpm})(${TEMPOS})`, {what: 'the tempo at ' + bpm});
  const win = await center('#bpm-display');
  await page.mouse('mouseMoved', win.x, win.y); await page.mouse('mousePressed', win.x, win.y);
  for (let i = 1; i <= 10; i++) await page.mouse('mouseMoved', win.x, win.y - i * 3, {held: true});
  await page.mouse('mouseReleased', win.x, win.y - 30); await settle();
  await tempoIs(110);
  ok('a drag up 30 px raises the tempo 10 bpm: ' + J(await read(TEMPOS)));
  await read(`document.body.classList.add('keyboard-navigation'), document.getElementById('bpm-display').focus(), true`);
  await page.key('ArrowUp'); await settle(); await tempoIs(111);
  await page.key('ArrowDown'); await page.key('ArrowDown'); await settle(); await tempoIs(109);
  assert.equal(await status(), 'tempo 109 bpm. drag, or press return to type', 'the focused window names itself in the display');
  const ons = (await fake.messages('on')).length;
  await enter(); await sleep(150);
  assert.equal(await read(`document.activeElement.classList.contains('field-tempo-input') && !!document.activeElement.closest('#bpm-display')`), true, 'Return types a value');
  for (const k of '132') await page.key(k);
  await enter(); await settle(); await tempoIs(132);
  assert.equal((await fake.messages('on')).length, ons, 'typing the tempo plays no notes');
  // The field carries the transport's range (40–220, plain numbers); a typed tempo past it takes the limit, no refusal.
  const typeTempo = async text => {
    await read(`document.getElementById('bpm-display').focus(), true`); await enter(); await sleep(150);
    const field = await read(`(i => i && {min: i.min, max: i.max})(document.querySelector('#bpm-display .field-tempo-input'))`);
    for (const k of text) await page.key(k);
    await enter(); await settle();
    return field;
  };
  assert.deepEqual(await typeTempo('140'), {min: '40', max: '220'}, 'the typed field\'s range is the transport\'s');
  await tempoIs(140);
  await typeTempo('500'); await tempoIs(220);
  assert.equal(await read(`!!document.querySelector('#bpm-display .field-tempo-input')`), false, 'a tempo past the range is taken (clamped), not refused');
  await typeTempo('132'); await tempoIs(132);
  const plus = await center('#side-panel [aria-label="Raise tempo"]'), minus = await center('#side-panel [aria-label="Lower tempo"]');
  await page.click(plus.x, plus.y); await settle(); await tempoIs(133);
  await page.click(minus.x, minus.y); await page.click(minus.x, minus.y); await settle(); await tempoIs(131);
  assert.equal((await fake.messages('tempo')).at(-1)?.bpm, 131, 'the engine was asked for each tempo (the last: 131)');
  ok('arrows, typing (no notes played) and the minus and plus keys: ' + J(await read(TEMPOS)));
  // Tap: on the desktop the engine times the taps (the fake host takes the message and keeps the tempo); the website's
  // Tap is timed in the page (tests/e2e-sequencing.mjs).
  const taps = async () => (await fake.messages('click')).filter(m => m.action === 'tapTempo').length;
  const tapsBefore = await taps(), tap = await center('#tap-tempo');
  for (let i = 0; i < 3; i++) { await page.click(tap.x, tap.y); await sleep(300); }
  assert.equal(await taps(), tapsBefore + 3, 'each press of Tap asks the engine to time a tap');
  ok('Tap: three presses, three taps sent to the engine');

  // Adjust before turning it on. The drag, keyboard and number all control the same monitor gain.
  const dial = '#metronome-volume';
  const levelIs = n => page.waitFor(`__fakeDesktop.state().click.volume === ${n} && __vizi.metronomeVolume === ${n}
    && __vizi.store.get().settings.metronomeVolume === ${n} && document.querySelector('#metronome-volume').getAttribute('aria-valuetext') === '${n}%'`,
    {what: 'saved click volume ' + n});
  await levelIs(25);
  const dialPoint = await center(dial + ' .dial');
  await page.mouse('mouseMoved', dialPoint.x, dialPoint.y); await page.mouse('mousePressed', dialPoint.x, dialPoint.y);
  await page.mouse('mouseMoved', dialPoint.x, dialPoint.y + 32, {held: true});
  await page.mouse('mouseReleased', dialPoint.x, dialPoint.y + 32);
  await levelIs(5);
  await page.key('ArrowUp'); await levelIs(6);
  await page.key('Home'); await levelIs(0);
  await page.key('End'); await levelIs(100);
  await page.key('Delete'); await levelIs(25);
  await page.clickOn(dial + ' .val');
  for (const k of '13') await page.key(k);
  await enter(); await levelIs(13);
  assert.equal(await read(`__fakeDesktop.state().click.enabled`), false);
  ok('Click volume works before the first click, including drag, arrows, mute, full level, reset and typed entry');

  // ---- Click.
  const clickState = () => read(`(b => ({pressed: b.getAttribute('aria-pressed'), lit: b.classList.contains('lit'), engine: __fakeDesktop.state().click.enabled, ink: getComputedStyle(b).backgroundColor}))(document.getElementById('metro-toggle'))`);
  const c = await center('#metro-toggle');
  await page.click(c.x, c.y);
  await page.waitFor(`__fakeDesktop.state().click.enabled === true && document.getElementById('metro-toggle').classList.contains('lit')`, {what: 'the click on'});
  await page.mouse('mouseMoved', 1300, 200); await sleep(250);   // off the latch: its rest colour, not its hover
  const metro = await read(`import('/src/ui/note-deal.js').then(m => m.NoteDeal.current.ink('metronome'))`);
  const on = await clickState();
  assert.equal(on.pressed, 'true');
  assert.equal(on.ink, `rgb(${[1, 3, 5].map(i => parseInt(metro.slice(i, i + 2), 16)).join(', ')})`, 'lit in the metronome\'s ink');
  await page.click(c.x, c.y);
  await page.waitFor(`__fakeDesktop.state().click.enabled === false && !document.getElementById('metro-toggle').classList.contains('lit')`, {what: 'the click off'});
  ok('the Click latch turns the engine\'s click on and off and lights in the metronome ink');

  await levelIs(13);

  // ---- Mode, root, scale; the scale offered in Free (choosing one turns In key on); the display follows; kept across a reload.
  const scalePicker = '#side-panel [data-kit=picker][aria-label^="Scale:"]';
  const pickScale = async name => {
    await page.clickOn(scalePicker); await sleep(250);
    const it = await read(`(r => r && {x: r.left + r.width / 2, y: r.top + r.height / 2})([...document.querySelectorAll('.kit-pop [role=menuitemradio]')].find(e => e.dataset.label === ${J(name)})?.getBoundingClientRect())`);
    assert.ok(it, 'the scale Menu offers ' + name);
    await page.click(it.x, it.y); await settle();
  };
  assert.equal(await read(`document.querySelector(${J(scalePicker)}).disabled`), false, 'the scale is offered in Free');
  assert.equal(await read(`document.querySelector(${J(scalePicker)}).closest('.scale-box').classList.contains('parked')`), true, 'parked while the keys play free');
  assert.match(await read(`document.querySelector(${J(scalePicker)}).getAttribute('aria-label')`), /^Scale: Chromatic/, 'its choice still shown');
  await pickScale('Major');
  assert.deepEqual(await read(`(s => [s.scaleMode, s.scale])(__vizi.store.get().settings)`), ['scale', 'major'], 'a scale chosen in Free turns In key on');
  assert.equal(await read(`${radio('Mode', 'In key')}.getAttribute('aria-checked')`), 'true');
  await choose('Mode', 'Free');
  assert.deepEqual(await read(`(s => [s.scaleMode, s.scale])(__vizi.store.get().settings)`), ['chromatic', 'major'], 'Free keeps the scale, parked');
  await choose('Mode', 'In key');
  await choose('Root note', 'E');
  await pickScale('Major');
  assert.deepEqual(await read(`(s => [s.scaleMode, s.root, s.scale])(__vizi.store.get().settings)`), ['scale', 4, 'major']);
  assert.equal(await read(`__vizi.readout.key`), 'E major', 'the Display\'s key follows');
  await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1300, 200); await settle();
  assert.match(await status(), /^tempo \d+ bpm, meter 4\/4, key E major, mode in key$/, 'the rest readout follows');
  const sp = await center(scalePicker);
  await page.mouse('mouseMoved', sp.x, sp.y); await sleep(150);
  assert.equal(await status(), 'scale Major. in key bends notes into it', 'a hovered picker names itself, its hint for In key');
  await page.mouse('mouseMoved', 1300, 200); await sleep(150);
  await fake.boot({query: 'deal=sunny'}); await sleep(1200);
  assert.equal(await shows(), 'docked', 'Play is docked again after the reload');
  await levelIs(13);
  assert.deepEqual(await read(`[${radio('Mode', 'In key')}.getAttribute('aria-checked'), ${radio('Root note', 'E')}.getAttribute('aria-checked'), document.querySelector(${J(scalePicker)}).getAttribute('aria-label')]`), ['true', 'true', 'Scale: Major'], 'kept across a reload');

  // ---- The scale lit on the octave, for every root and every scale (the engine's scales).
  const STEPS = {chromatic: null, major: [0, 2, 4, 5, 7, 9, 11], naturalMinor: [0, 2, 3, 5, 7, 8, 10], majorPentatonic: [0, 2, 4, 7, 9], minorPentatonic: [0, 3, 5, 7, 10]};
  const NAMES = {chromatic: 'Chromatic', major: 'Major', naturalMinor: 'Minor', majorPentatonic: 'Major pentatonic', minorPentatonic: 'Minor pentatonic'};
  const ROOTS = ['C', 'C sharp', 'D', 'D sharp', 'E', 'F', 'F sharp', 'G', 'G sharp', 'A', 'A sharp', 'B'];
  const MARKS = `[...document.querySelectorAll('#root-grid .kit-oct > .kit-key')].map(b => b.classList.contains('in-key') ? 'i' : b.classList.contains('out-key') ? 'o' : '-').join('')`;
  let combos = 0;
  for (const [id, steps] of Object.entries(STEPS)) {
    await pickScale(NAMES[id]);
    for (let r = 0; r < 12; r++) {
      await read(`${radio('Root note', ROOTS[r])}.click(), true`); await sleep(60);
      const want = [...Array(12)].map((_, pc) => !steps ? '-' : pc === r ? '-' : steps.includes((pc - r + 12) % 12) ? 'i' : 'o');
      // The root is the lit key (its plate): it carries no lamp, and is never "out".
      const got = (await read(MARKS)).split('').map((m, pc) => pc === r && m === 'i' ? '-' : m).join('');
      assert.equal(got, want.join(''), `${NAMES[id]} on ${ROOTS[r]}: the scale's notes lit on the octave`);
      combos++;
    }
  }
  assert.equal(combos, 60);
  await choose('Mode', 'Free');
  assert.equal(await read(MARKS), '------------', 'Free: no note marked, every note plays');
  await read(`${radio('Root note', 'C')}.click(), true`); await settle();
  ok('the scale picker is offered in Free and turns In key on; the scale is lit on the octave for all 12 roots × 5 scales; Free marks none');

  // ---- Letters play notes while Play is docked (focus on the panel's key, too); not in the tempo field.
  await read(`document.activeElement?.blur?.(), true`);
  let n = (await fake.messages('on')).length;
  await page.key('a', 0, 40); await sleep(200);
  assert.equal((await fake.messages('on')).length, n + 1, 'A plays a note with Play docked');
  await read(`document.getElementById('tap-tempo').focus(), true`);
  n = (await fake.messages('on')).length;
  await page.key('s', 0, 40); await sleep(200);
  assert.equal((await fake.messages('on')).length, n + 1, 'and with focus on its Tap key');
  await read(`document.activeElement.blur(), true`);
  ok('the keys play notes while Play is docked');

  // ---- Two zones: Tempo (the window, the beats, Tap and Click) | Key (Free | In key, the octave, the scale), side by side
  // past a hairline; the octave the Key zone's width; at a narrow panel they stack, Tempo first.
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1728, height: 1080, deviceScaleFactor: 1, mobile: false}); await sleep(900);
  const ZONES = `(() => { const r = s => (b => ({top: b.top, bottom: b.bottom, left: b.left, right: b.right, width: b.width, height: b.height}))(document.querySelector(s).getBoundingClientRect());
    return {time: r('.play-zones > .play-time'), key: r('.play-zones > .play-key'), rule: r('.play-zones > .col-rule'), win: r('.play-time > .kit-win-group'), beats: r('.play-time > .play-beats'),
      tap: r('#tap-tempo'), click: r('#metro-toggle'), mode: r('#scalemode-buttons .kit-sel'), oct: r('#root-grid .kit-oct'), scale: r('#scale-buttons [data-kit=picker]'),
      labels: [...document.querySelectorAll('.play-zones > .kit-section > .sh')].map(e => e.textContent), body: document.getElementById('side-panel-body').getBoundingClientRect().height}; })()`;
  let z = await read(ZONES);
  assert.deepEqual(z.labels, ['Tempo', 'Key'], 'two zones');
  assert.ok(z.time.right < z.rule.left && z.rule.right < z.key.left && Math.abs(z.time.top - z.key.top) < 1, 'side by side past a hairline: ' + J([z.time, z.rule, z.key]));
  assert.ok(z.win.bottom <= z.beats.top && z.beats.bottom <= z.tap.top && Math.round(z.tap.top) === Math.round(z.click.top), 'Tempo: the window, the beats, then Tap and Click on one line');
  assert.ok(z.mode.bottom <= z.oct.top && z.oct.bottom <= z.scale.top, 'Key: Free | In key, the octave, the scale');
  assert.ok(Math.abs(z.oct.width - z.key.width) <= 1 && Math.abs(z.mode.width - z.key.width) <= 1, 'the octave and the mode the Key zone\'s width');
  assert.ok(z.oct.height > 2 * z.win.height && z.oct.height <= 300, 'the octave the strong object (grows with the room, at most 300): ' + z.oct.height);
  await read(`__vizi.sidePanel.setWidth(400), true`); await sleep(900);
  z = await read(ZONES);
  assert.equal(await read(`document.querySelector('.play-page').classList.contains('narrow')`), true, 'narrow');
  assert.ok(z.time.bottom <= z.key.top && Math.abs(z.time.left - z.key.left) < 1, 'narrow: Tempo over Key');
  assert.equal(await read(`(p => p.scrollWidth <= p.clientWidth + 1)(document.getElementById('side-panel-body'))`), true, 'nothing wider than the panel');
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(600);
  await read(`__vizi.sidePanel.resetWidth(), true`); await sleep(600);
  ok('two zones side by side past a hairline (Tempo: window, beats, Tap and Click; Key: mode, the octave the strong object, the scale); narrow: stacked');

  // ---- The display at the foot: one line (a readout, no second keyboard). A played note lights its key on
  // the octave. The beat lamps follow the click's beat. Tap pulses.
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1728, height: 1080, deviceScaleFactor: 1, mobile: false}); await sleep(900);
  const FOOT = `(() => { const sh = document.querySelector('#side-panel .kit-shell'), row = sh.querySelector(':scope > .display-row'), d = row.querySelector('.kit-display');
    const a = sh.getBoundingClientRect(), b = d.getBoundingClientRect();
    return {last: sh.lastElementChild === row, below: a.bottom - b.bottom, h: b.height, zone: d.dataset.zone, graphic: d.dataset.graphic || ''}; })()`;
  let foot = await read(FOOT);
  assert.equal(foot.last, true, 'the display is the panel\'s last row');
  assert.equal(Math.round(foot.below), 24, 'on its foot, 24 in');
  assert.deepEqual([foot.h, foot.graphic], [52, ''], 'Key & tempo: the one-line readout, no figure');
  await choose('Mode', 'In key'); await choose('Root note', 'E'); await pickScale('Major');
  await read(`document.activeElement?.blur?.(), true`);
  const SOUNDING = `[...document.querySelectorAll('#root-grid .kit-oct > .kit-key')].map((b, pc) => b.classList.contains('sounding') ? pc : -1).filter(pc => pc >= 0)`;
  assert.deepEqual(await read(SOUNDING), []);
  await page.keyDown('a'); await sleep(250);
  const held = await read(SOUNDING);
  assert.equal(held.length, 1, 'a played note lights on the octave: ' + J(held));
  assert.ok([1, 3, 4, 6, 8, 9, 11].includes(held[0]), 'in the key (In key bends it): ' + held[0]);
  await page.keyUp('a');
  await page.waitFor(`${SOUNDING}.length === 0`, {what: 'the note gone from the octave'});
  const BEATS = `[...document.querySelectorAll('.play-beats > .lamp')].map(l => l.classList.contains('on') ? 1 : 0).join('')`;
  assert.equal(await read(BEATS), '0000', 'the beats dark while the click is silent');
  // The click sounding with the transport (the fake looper beats it): the lamp lit is the bar's beat now.
  await fake.set({tempo: 100, loop: SONG}); await sleep(300);
  await page.clickOn('#metro-toggle');
  await fake.send({type: 'loop', action: 'play'});
  const BEAT_NOW = `(b => b == null ? null : ((Math.floor(b) % 4) + 4) % 4)(NoteDesktop.snapshot().audio?.click?.beat)`;
  const seen = new Set();
  for (let i = 0; i < 40 && seen.size < 3; i++) {
    const at = await read(`(() => { const want = ${BEAT_NOW}, got = ${BEATS}; return want == null ? null : {want, got}; })()`);
    if (at && at.got.includes('1')) { if (at.got.indexOf('1') === at.want) seen.add(at.want); }
    await sleep(110);
  }
  assert.ok(seen.size >= 2, 'the lit lamp is the beat now, and it moves: ' + J([...seen]));
  assert.equal(await read(`(l => l && getComputedStyle(l).backgroundColor)(document.querySelector('.play-beats > .lamp.on'))`), await read(`import('/src/ui/note-deal.js').then(m => 'rgb(' + [1, 3, 5].map(i => parseInt(m.NoteDeal.current.ink('metronome').slice(i, i + 2), 16)).join(', ') + ')')`), 'in the metronome\'s ink');
  await fake.send({type: 'loop', action: 'stop'});
  await page.clickOn('#metro-toggle');
  await page.waitFor(`${BEATS} === '0000'`, {what: 'dark again once stopped'});
  await read(`document.getElementById('tap-tempo').click(), true`);
  assert.equal(await read(`document.getElementById('tap-tempo').classList.contains('pulse')`), true, 'Tap pulses on a press');
  await choose('Mode', 'Free'); await choose('Root note', 'C');
  // A short window: every control fits, the display in view under it; shorter still (the shell short: kit.ts,
  // DIRECTION.md Short panels), the controls scroll above the one-line display, which stays in view.
  const SHORT = `(() => { const b = document.getElementById('side-panel-body'), d = document.querySelector('#side-panel .kit-display').getBoundingClientRect();
    return {short: !!document.querySelector('#side-panel .kit-shell.short'), scrolls: b.scrollHeight > b.clientHeight + 1, inView: d.top >= 0 && d.bottom <= innerHeight, h: d.height, under: d.top >= b.getBoundingClientRect().bottom - 1}; })()`;
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 560, deviceScaleFactor: 1, mobile: false}); await sleep(900);
  let short = await read(SHORT);
  // (The octave gives up its height first: at 560 the page still fits in its tall form.)
  assert.deepEqual({...short, short: undefined, h: short.h >= 52}, {short: undefined, scrolls: false, inView: true, h: true, under: true}, 'a short window: every control in view, the display in view under it: ' + J(short));
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 320, deviceScaleFactor: 1, mobile: false}); await sleep(900); // (the desktop frame's top edge is 6, stage D; the new page fits whole at 390)
  short = await read(SHORT);
  assert.deepEqual(short, {short: true, scrolls: true, inView: true, h: 52, under: true}, 'shorter: the body scrolls, the one-line display in view under it ' + await read(`JSON.stringify([...document.querySelectorAll('#side-panel-body, .play-view, .play-page, .play-zones')].map(e => [e.className, e.scrollHeight, e.clientHeight, getComputedStyle(e).height]))`));
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(600);
  ok('the display at the foot, one line; a played note lights on the octave; the beat lamps follow the click in its ink; Tap pulses; a short window keeps it whole, shorter scrolls above it');
  assert.deepEqual(errors, [], 'no page errors on the desktop page');

  // ======================================================================== the website
  await browser();
  await page.goto(page.url('index.html?test&mute=1&scene=cloud&welcome=0'));
  await page.waitFor(`!!window.__vizi?.sidePanel && document.getElementById('hud')?.getClientRects().length`, {what: 'the website', timeout: 30000});
  await sleep(1000);
  await page.clickOn('#hud'); await settle();
  assert.deepEqual([await shows(), await pageNow()], ['docked', null], 'the website opens Play from its tempo');
  assert.equal(await read(`document.getElementById('side-panel-pop-out')`), null, 'no pop out on the website');
  await read(`document.body.classList.add('keyboard-navigation'), document.getElementById('bpm-display').focus(), true`);
  const before = await read(`__vizi.tempo`);
  await page.key('ArrowUp'); await settle();
  assert.equal(await read(`__vizi.tempo`), before + 1, 'its tempo window steps the tempo');
  assert.equal(await read(`document.getElementById('bpm-num').textContent`), String(before + 1));
  ok('the website: Play docks from the tempo and its controls work');
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS play panel: doors, tempo (drag, keys, typing, steps, Tap), Click, key choices kept, the scale on the octave (12 × 5), beats, the display, pages, two zones and narrow, the website');
} catch (error) {
  if (errors.length) error.message += '\npage errors:\n  ' + errors.join('\n  ');
  throw error;
} finally { close?.(); }
