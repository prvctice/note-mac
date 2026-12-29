// The Mixer panel (src/ui/panels/mixer-panel.ts) on the real desktop page and the fake
// desktop host, then on the website (no host): muted headless Chrome, its own $TMPDIR profile, no window, no sound.
//   - Its door: the rail's Mixer docks it (its cap's aria-expanded, aria-controls), focus on Track 1's fader; again,
//     it closes and its strips leave the page. It pops out (pop-windows.mjs).
//   - The strips: Track 1, Track 2, Drums (while the song has drums), Master; each named, with its instrument; Drums
//     has Pan and Reverb only, Master no Mute or Solo; every slot lines up across strips (knob rows, latches, Reset and the
//     fader's window); nothing overlaps or leaves its strip.
//   - Inks from the deal: each track strip's chip, arc, fader stripe and lit Mute in its pair's block ink, the drums
//     in their pattern's, Master white; in two deals (sunny, pink), so no ink is fixed.
//   - Mute and Solo are the Tracks band's: a strip's latch lights the band's header at once, and the header's lights
//     the latch at once (the looper's own mute and solo).
//   - Knobs: arrow keys, a drag, a typed value, a double-click back to 0; the fader: keys, End to off (−∞), 0, a
//     double-click to 0 dB; Reset; the engine follows each.
//   - The display: the EQ curve of the strip used last (Master on opening) over its name and gains; the Drums give
//     the one-line display (strip, pan); a touched control names itself with its
//     strip and value (track 1 high +1.5 dB) and says a double-click resets.
//   - The meters run only while the Mixer is docked.
//   - It fits 1440 × 900 with the Tracks band open (no scroll; the numbers are printed); kept docked across a reload;
//     narrow, the strips keep their width and the body scrolls sideways with its thumb.
//   - The website: its door, three strips (no drums), knobs reach __vizi.mixer, Mute is the band's; at 390 it covers the
//     frame and scrolls sideways.
//   node tests/desktop-ui/mixer-panel.mjs        (needs the TypeScript build)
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
const shows = () => read(`__vizi.sidePanel.shows('mixer')`);
const status = () => read(`document.getElementById('side-panel-status').textContent`);
const settle = () => sleep(450);
// Nothing touched: focus off the panel and the pointer away, so the display reads out its rest.
const untouched = async () => { await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1300, 200); await sleep(250); };
const center = sel => read(`(r => r && r.width ? {x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height, l: r.left, t: r.top} : null)(document.querySelector(${J(sel)})?.getBoundingClientRect())`);
const strips = () => read(`[...document.querySelectorAll('#side-panel .mx-strip')].filter(s => !s.hidden).map(s => s.dataset.channel)`);
const slider = label => `#side-panel [role=slider][aria-label=${J(label)}]`;
const latchOf = label => `#side-panel button[aria-label=${J(label)}]`;
const engine = (ch, key) => read(`__vizi.mixer.get(${J(ch)}).${key}`);
const hex = c => `rgb(${[1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16)).join(', ')})`;
const enter = async () => { for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', {type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, ...(type === 'keyDown' ? {text: '\r', unmodifiedText: '\r'} : {})}); };
const typeInto = async text => { for (const k of text) await page.send('Input.dispatchKeyEvent', {type: 'keyDown', key: k, text: k, unmodifiedText: k}), await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: k}); };
const dblclick = async sel => { const b = await center(sel); await page.mouse('mouseMoved', b.x, b.y); for (const n of [1, 2]) { await page.mouse('mousePressed', b.x, b.y, {clickCount: n}); await page.mouse('mouseReleased', b.x, b.y, {clickCount: n}); } await settle(); };
const focusOn = sel => read(`document.body.classList.add('keyboard-navigation'), document.querySelector(${J(sel)}).focus(), true`);
// Every part of every strip inside its strip, and no two parts overlapping (the old mixer's knobs overlapped at four).
const layoutFaults = () => read(`(() => { const out = [];
  for (const s of document.querySelectorAll('#side-panel .mx-strip:not([hidden])')) {
    const sr = s.getBoundingClientRect();
    const parts = [...s.querySelectorAll('.mx-chip, .mx-name, .mx-what, .kit-knob, .mx-ms > .kit-key, .mx-reset > .kit-key, .kit-fader .lane, .kit-fader .meter, .kit-fader > .kit-win')]
      .filter(e => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden').map(e => [e, e.getBoundingClientRect()]);
    for (const [e, r] of parts) if (r.left < sr.left - .5 || r.right > sr.right + .5 || r.top < sr.top - .5 || r.bottom > sr.bottom + .5) out.push(s.dataset.channel + ': ' + e.className + ' leaves its strip');
    for (let i = 0; i < parts.length; i++) for (let j = i + 1; j < parts.length; j++) {
      const [a, ra] = parts[i], [b, rb] = parts[j]; if (a.contains(b) || b.contains(a)) continue;
      if (Math.min(ra.right, rb.right) - Math.max(ra.left, rb.left) > .5 && Math.min(ra.bottom, rb.bottom) - Math.max(ra.top, rb.top) > .5) out.push(s.dataset.channel + ': ' + a.className + ' overlaps ' + b.className);
    }
  }
  return out; })()`);

try {
  // ======================================================================== desktop, on the fake host
  await browser();
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=sunny', mute: false}); await sleep(1200);
  await fake.set({loop: SONG}); await sleep(400);
  await page.clickOn('#kb-collapse'); await sleep(500);

  // ---- The door.
  assert.equal(await shows(), null);
  assert.equal(await read(`document.getElementById('field-mixer')`), null, 'the old Mixer card is gone');
  await page.clickOn('#mixer-toggle'); await settle();
  assert.equal(await shows(), 'docked', 'the rail\'s Mixer docks the Mixer panel');
  assert.deepEqual(await read(`[document.getElementById('mixer-toggle').getAttribute('aria-expanded'), document.getElementById('mixer-toggle').getAttribute('aria-controls')]`), ['true', 'side-panel']);
  assert.equal(await read(`document.getElementById('side-panel-title').textContent`), 'Mixer');
  assert.equal(await read(`document.getElementById('side-panel-pop-out').hidden`), false, 'the Mixer pops out');
  assert.equal(await read(`document.getElementById('panel-audio')`), null, 'no older card: it is gone');
  assert.equal(await read(`document.activeElement?.id`), 'mixer-track0-level', 'focus on Track 1\'s fader');
  await page.clickOn('#mixer-toggle'); await settle();
  assert.equal(await shows(), null, 'again: it closes');
  await page.waitFor(`!document.querySelector('.mx-page')?.isConnected && document.getElementById('mixer-toggle').getAttribute('aria-expanded') === 'false'`, {what: 'the strips gone with it'});
  await page.clickOn('#mixer-toggle'); await settle();
  ok('the door: the rail\'s Mixer docks it, focus on Track 1\'s fader, again closes it; no pop out');

  // ---- The strips.
  assert.deepEqual(await strips(), ['track0', 'track1', 'master'], 'no drums: Track 1, Track 2, Master');
  await read(`NoteDesktop.drum({kind: 'toggle', pattern: 0, voice: 0, step: 0})`); await sleep(700);
  assert.deepEqual(await strips(), ['track0', 'track1', 'drums', 'master'], 'the drums strip before Master');
  assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .mx-strip:not([hidden])')].map(s => [s.querySelector('.mx-name').textContent, s.querySelector('.mx-what').textContent])`),
    [['Track 1', 'Electric piano'], ['Track 2', 'Bells'], ['Drums', 'Basement'], ['Master', 'All sound']], 'each named, with what it plays');
  const sliders = ch => read(`[...document.querySelectorAll('#side-panel .mx-strip[data-channel=${ch}] [role=slider]')].map(e => e.getAttribute('aria-label'))`);
  assert.deepEqual(await sliders('track0'), ['Track 1 high', 'Track 1 mid', 'Track 1 low', 'Track 1 low cut', 'Track 1 pan', 'Track 1 reverb', 'Track 1 level']);
  assert.deepEqual(await sliders('drums'), ['Drums low cut', 'Drums pan', 'Drums reverb', 'Drums level'], 'Drums: Low cut, Pan and Reverb only');
  assert.deepEqual(await sliders('master'), ['Master high', 'Master mid', 'Master low', 'Master low cut', 'Master level'], 'Master: no Pan');
  assert.equal(await read(`document.querySelectorAll('#side-panel .mx-strip[data-channel=master] [data-kit=latch]').length`), 0, 'Master has no Mute or Solo');
  // Every slot lines up across strips.
  const tops = sel => read(`[...document.querySelectorAll('#side-panel .mx-strip:not([hidden])')].map(s => { const e = s.querySelector(${J(sel)}); return e ? Math.round(e.getBoundingClientRect().top) : null; })`);
  const same = (list, what) => { const xs = list.filter(v => v != null); assert.ok(xs.length >= 2 && xs.every(v => v === xs[0]), what + ' line up: ' + J(list)); return xs[0]; };
  same(await tops('[aria-label$=" high"]'), 'the High knobs');
  same(await tops('[aria-label$=" pan"]'), 'the Pan knobs (Drums\' in the fifth slot)');
  same(await tops('.mx-ms'), 'the latches\' slots (Master\'s kept)');
  const resetTop = same(await tops('.mx-reset > .kit-key'), 'Reset');
  same(await tops('.kit-fader > .kit-win'), 'the faders\' windows');
  // Reset directly under Solo (no gap between Solo and Reset; it does not wait at the foot
  // beside the level window).
  const soloFoot = await read(`Math.round(document.querySelector('#side-panel .mx-strip[data-channel=track0] .mx-ms > .kit-key:last-child').getBoundingClientRect().bottom)`);
  assert.ok(resetTop - soloFoot >= 0 && resetTop - soloFoot <= 10, 'Reset directly under Solo: ' + J([soloFoot, resetTop]));
  same(await tops('.kit-fader > .track'), 'the faders');
  assert.deepEqual(await layoutFaults(), [], 'nothing overlaps or leaves its strip');
  ok('the strips: Track 1, Track 2, Drums (with the drums), Master; Pan only on Drums, no Mute or Solo on Master; every slot lines up; nothing overlaps');

  // ---- Inks from the deal.
  const inks = () => read(`import('/src/ui/note-deal.js').then(({NoteDeal}) => import('/src/drums/drum-model.js').then(({inkFor}) => ({
    t0: NoteDeal.current.tracks[0].bg, t1: NoteDeal.current.tracks[1].bg, drums: inkFor(NoteDesktop.snapshot().drums.machine.selected).ink, white: NoteDeal.INK.white})))`);
  const chips = () => read(`Object.fromEntries([...document.querySelectorAll('#side-panel .mx-strip:not([hidden])')].map(s => [s.dataset.channel, {chip: getComputedStyle(s.closest('.with-slim') && s.classList.contains('rk-chosen') ? s.querySelector('.mx-title') : s.querySelector('.mx-chip')).backgroundColor,
    stripe: getComputedStyle(s.querySelector('.kit-fader .cap'), '::after').backgroundColor, arc: getComputedStyle(s.querySelector('.kit-knob .arc')).stroke}]))`);
  // (The strip whose rack shows under the strips wears its ink as its title's lit plate: tests/desktop-ui/mixer-rack.mjs.)
  const sunny = await inks(), dressed = await chips();
  for (const [ch, ink] of [['track0', sunny.t0], ['track1', sunny.t1], ['drums', sunny.drums], ['master', sunny.white]]) {
    assert.equal(dressed[ch].chip, hex(ink), ch + '\'s chip in its ink'); assert.equal(dressed[ch].stripe, hex(ink), ch + '\'s fader stripe'); assert.equal(dressed[ch].arc, hex(ink), ch + '\'s knob arcs');
  }
  ok('inks (sunny): the tracks in their pairs\' block inks, the drums in their pattern\'s, Master white');

  // ---- Mute and Solo are the Tracks band's.
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`, {what: 'the band'}); await sleep(600);
  const band = (t, k) => read(`document.querySelector('.tracks-head[data-track="${t}"] .tracks-${k}').getAttribute('aria-pressed')`);
  const latch = async label => { await page.mouse('mouseMoved', 1300, 200); await sleep(120); return read(`(b => [b.getAttribute('aria-pressed'), b.classList.contains('lit'), getComputedStyle(b).backgroundColor])(document.querySelector(${J(latchOf(label))}))`); };
  await page.clickOn(latchOf('Track 1 mute')); await sleep(150);
  assert.deepEqual([await band(0, 'mute'), await read(`__vizi.looper.muted(0)`)], ['true', true], 'the strip\'s Mute is the band\'s, at once');
  assert.deepEqual(await latch('Track 1 mute'), ['true', true, hex(sunny.t0)], 'lit in Track 1\'s ink');
  await page.clickOn('.tracks-head[data-track="0"] .tracks-mute'); await sleep(150);
  assert.deepEqual((await latch('Track 1 mute')).slice(0, 2), ['false', false], 'the band\'s Mute turns the strip\'s off at once');
  await page.clickOn('.tracks-head[data-track="1"] .tracks-solo'); await sleep(150);
  assert.deepEqual(await latch('Track 2 solo'), ['true', true, hex(sunny.t1)], 'the band\'s Solo lights the strip\'s, in Track 2\'s ink');
  await page.clickOn(latchOf('Track 2 solo')); await sleep(150);
  assert.deepEqual([await band(1, 'solo'), await read(`__vizi.looper.soloed(1)`)], ['false', false], 'and the strip\'s turns the band\'s off');
  // The drums' own: the song's drums strip.
  await page.clickOn(latchOf('Drums mute')); await sleep(700);
  assert.equal(await read(`NoteDesktop.snapshot().drums.machine.strip?.mute`), true, 'the drums\' Mute is the song\'s');
  await page.clickOn(latchOf('Drums mute')); await sleep(700);
  await page.clickOn('#tracks-toggle'); await page.waitFor(`!document.body.classList.contains('tracks-open')`, {what: 'the band closed'}); await sleep(600);
  ok('Mute and Solo: the strips\' and the band\'s headers are one state, each showing the other\'s change at once; the drums\' are the song\'s');

  // ---- Knobs, the fader, Reset.
  await focusOn(slider('Track 1 high'));
  await page.key('ArrowUp'); await page.key('ArrowUp'); await settle();
  await page.waitFor(`__vizi.mixer.get('track0').high === 1`, {what: 'Track 1 high +1.0 after two Up'});
  assert.equal(await read(`document.querySelector(${J(slider('Track 1 high'))}).getAttribute('aria-valuetext')`), '+1.0', 'printed without the unit');
  // A drag: 40 px up is +6 dB (24 dB over 160 px).
  const low = await center(slider('Track 1 low'));
  await page.mouse('mouseMoved', low.l + 18, low.t + 18); await page.mouse('mousePressed', low.l + 18, low.t + 18);
  for (let k = 1; k <= 5; k++) await page.mouse('mouseMoved', low.l + 18, low.t + 18 - 8 * k, {held: true});
  await page.mouse('mouseReleased', low.l + 18, low.t - 22); await settle();
  await page.waitFor(`__vizi.mixer.get('track0').low === 6`, {what: 'Track 1 low +6 after a 40 px drag'});
  // A typed value: Return on the focused knob, then L30.
  await focusOn(slider('Track 2 pan')); await enter(); await sleep(100);
  assert.equal(await read(`document.activeElement.classList.contains('kit-entry')`), true, 'Return types a value');
  await read(`document.activeElement.select(), true`); await typeInto('L30'); await enter(); await settle();
  await page.waitFor(`Math.abs(__vizi.mixer.get('track1').pan + .3) < 1e-6`, {what: 'Track 2 pan L30'});
  assert.equal(await read(`document.querySelector(${J(slider('Track 2 pan'))}).getAttribute('aria-valuetext')`), 'L 30');
  await dblclick(slider('Track 2 pan') + ' .dial');
  await page.waitFor(`__vizi.mixer.get('track1').pan === 0`, {what: 'a double-click puts Pan back to C'});
  // The fader: keys, off, unity, a double-click.
  await focusOn('#mixer-master-level');
  await page.key('ArrowUp'); await page.waitFor(`__vizi.mixer.get('master').level === .5`, {what: 'Up: +0.5 dB'});
  await page.key('End'); await page.waitFor(`__vizi.mixer.get('master').level === -60`, {what: 'End: off'});
  assert.equal(await read(`document.getElementById('mixer-master-level').getAttribute('aria-valuetext')`), '-∞ dB', 'off reads −∞');
  await page.key('0'); await page.waitFor(`__vizi.mixer.get('master').level === 0`, {what: '0: unity'});
  await page.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'PageUp', code: 'PageUp', windowsVirtualKeyCode: 33}); await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'PageUp', code: 'PageUp', windowsVirtualKeyCode: 33}); await page.waitFor(`__vizi.mixer.get('master').level === 3`, {what: 'PageUp: +3 dB'});
  await dblclick('#mixer-master-level .lane');
  await page.waitFor(`__vizi.mixer.get('master').level === 0`, {what: 'a double-click: 0 dB'});
  // Reset: Track 1 flat again.
  await page.clickOn(`#side-panel button[aria-label="Reset Track 1"]`); await settle();
  await page.waitFor(`(v => v.high === 0 && v.low === 0 && v.level === 0)(__vizi.mixer.get('track0'))`, {what: 'Reset puts Track 1 back'});
  assert.equal(await read(`document.querySelector(${J(slider('Track 1 low'))}).getAttribute('aria-valuetext')`), '0.0');
  // The widest values (R 100, −12.0, −60.0 dB) still overlap nothing and move no column.
  const columns = () => read(`[...document.querySelectorAll('#side-panel .mx-strip:not([hidden]) .lane')].map(l => Math.round(l.getBoundingClientRect().left - l.closest('.mx-strip').getBoundingClientRect().left))`);
  const before = await columns();
  // Entry is local to the strip, even during a long paste. Invalid input must leave the gain alone.
  for (const [value, expected] of [['−15.2 dB', -15.2], ['9'.repeat(90), -15.2], ['-999', -15.2], [' ', -15.2], ['1e2', -15.2], ['-∞', -60], ['+2.5', 2.5], ['0', 0]]) {
    await focusOn('#mixer-track0-level'); await enter();
    await page.send('Input.insertText', {text: value});
    assert.deepEqual(await columns(), before, 'typing cannot move the first fader');
    await enter(); await sleep(60);
    assert.equal(await engine('track0', 'level'), expected, 'entered ' + value);
    assert.deepEqual(await columns(), before, 'the fader stays inside its strip after entry');
  }
  await read(`__vizi.mixer.set('track1', {pan: 1, high: -12, low: -11.5, level: -59.5}), true`); await settle();
  await page.waitFor(`document.querySelector(${J(slider('Track 2 pan'))}).getAttribute('aria-valuetext') === 'R 100'`, {what: 'R 100 shown'});
  assert.deepEqual(await layoutFaults(), [], 'the widest values overlap nothing');
  assert.deepEqual(await columns(), before, 'and move no fader');
  await read(`__vizi.mixer.reset('track1'), true`); await settle();
  ok('knobs (keys, a drag, typed, a double-click), the fader (keys, off, unity, a double-click) and Reset: the engine follows each');

  // ---- Reverb: each track's own, sent to the engine as the mixer's message, the drums' as their strip's edit; a
  // double-click is dry, Reset leaves it.
  const published = t => read(`NoteDesktop.snapshot().audio.preferences.mixer?.track${t}?.reverb ?? null`);
  await focusOn(slider('Track 2 reverb'));
  await page.key('ArrowUp'); await page.key('ArrowUp'); await settle();
  const sent = await published(1);
  assert.ok(sent > 0 && sent <= .05, 'the arrow keys set Track 2\'s reverb: ' + sent);
  assert.ok(!(await published(0) > 0), 'Track 1\'s is as it was');
  assert.equal(await read(`document.querySelector(${J(slider('Track 2 reverb'))}).getAttribute('aria-valuetext')`), Math.round(sent * 100) + '%');
  await page.clickOn('#side-panel button[aria-label="Reset Track 2"]'); await settle();
  assert.equal(await published(1), sent, 'Reset keeps the reverb');
  await dblclick(slider('Track 2 reverb') + ' .dial');
  assert.equal(await published(1), 0, 'a double-click: dry');
  await focusOn(slider('Drums reverb'));
  await page.key('ArrowUp'); await sleep(700);
  assert.ok(await read(`NoteDesktop.snapshot().drums.machine.strip?.reverb`) > 0, 'the drums\' reverb is the song\'s');
  ok('reverb: each strip\'s own; a double-click is dry; Reset keeps it');
  // Low cut: off until turned up, each strip's own (the Master too); Reset turns it off.
  const cutOf = ch => read(`NoteDesktop.snapshot().audio.preferences.mixer?.${ch}?.lowCut ?? 0`);
  const cutText = label => read(`document.querySelector(${J(slider(label))}).getAttribute('aria-valuetext')`);
  assert.equal(await cutText('Track 2 low cut'), 'Off');
  await focusOn(slider('Track 2 low cut'));
  await page.key('ArrowRight'); await settle();
  assert.equal(await cutOf('track1'), 20, 'the first step is 20 Hz');
  await page.key('End'); await settle();
  assert.equal(await cutOf('track1'), 400, 'the last is 400 Hz');
  assert.match(await cutText('Track 2 low cut'), /^400/);
  assert.equal(await cutOf('track0'), 0, 'Track 1 keeps its own');
  await page.clickOn('#side-panel button[aria-label="Reset Track 2"]'); await settle();
  assert.equal(await cutOf('track1'), 0, 'Reset turns it off with the EQ');
  assert.equal(await cutText('Track 2 low cut'), 'Off');
  await focusOn(slider('Master low cut'));
  await page.key('ArrowRight'); await settle();
  assert.equal(await cutOf('master'), 20);
  await dblclick(slider('Master low cut') + ' .dial');
  assert.equal(await cutOf('master'), 0, 'a double-click is off');
  await focusOn(slider('Drums low cut'));
  await page.key('End'); await settle(); await sleep(300);
  assert.equal(await read(`NoteDesktop.snapshot().drums.machine.strip?.lowCut`), 400, 'the drums\' low cut is the song\'s');
  await dblclick(slider('Drums low cut') + ' .dial'); await sleep(300);
  assert.equal(await read(`NoteDesktop.snapshot().drums.machine.strip?.lowCut ?? 0`), 0);
  ok('low cut: off until turned up, 20 to 400 Hz, each strip\'s own; Reset and a double-click turn it off');

  // ---- A scroll moves a fader only once it is chosen (pressed, tabbed to or keyed, and still focused).
  const level = () => engine('track0', 'level');
  const scrollFader = async () => { const b = await center('#mixer-track0-level .lane'); await page.mouse('mouseWheel', b.x, b.y, {deltaX: 0, deltaY: 300, button: 'none', clickCount: 0}); await settle(); };
  await read(`document.activeElement?.blur?.(), true`);
  await scrollFader();
  assert.equal(await level(), 0, 'a scroll over an unfocused fader leaves it');
  await page.clickOn('#mixer-toggle'); await page.waitFor(`!document.querySelector('.mx-page')?.isConnected`, {what: 'closed'}); await page.clickOn('#mixer-toggle'); await settle();
  assert.equal(await read(`document.activeElement?.id`), 'mixer-track0-level', 'focus given by opening the panel');
  await scrollFader();
  assert.equal(await level(), 0, 'and a scroll over it still leaves it: nobody chose it');
  const cap = await center('#mixer-track0-level .cap');
  await page.click(cap.x, cap.y); await sleep(400);
  await scrollFader();
  assert.ok(await level() < -1, 'pressed, it follows the scroll: ' + await level());
  await focusOn('#mixer-track0-level'); await page.key('0'); await sleep(300);
  await focusOn('#side-panel button[aria-label="Reset Track 1"]'); await scrollFader();
  assert.equal(await level(), 0, 'focus gone elsewhere: the scroll leaves it');
  await page.key('Tab'); await sleep(200);
  assert.equal(await read(`document.activeElement?.id`), 'mixer-track0-level', 'Tab reaches the fader');
  await scrollFader();
  assert.ok(await level() < -1, 'tabbed to, it follows the scroll: ' + await level());
  await focusOn('#mixer-track0-level'); await page.key('0'); await sleep(300);
  ok('the fader: a passing scroll leaves it; pressed or tabbed to, the scroll moves it');

  // ---- The display: the EQ curve of the strip used last (Master on opening), its readout naming the strip and its gains;
  // the Drums (no EQ) give the one-line display; a touched control still names itself.
  const disp = () => read(`(d => ({graphic: d.dataset.graphic || '', zone: d.dataset.zone, h: Math.round(d.getBoundingClientRect().height)}))(document.querySelector('#side-panel .kit-display'))`);
  await page.clickOn('#mixer-toggle'); await page.waitFor(`!document.querySelector('.mx-page')?.isConnected`, {what: 'closed'}); await page.clickOn('#mixer-toggle'); await settle();
  await page.clickOn('#side-panel [data-channel=master] .mx-title');
  await untouched();
  assert.equal(await status(), 'strip Master, low 0.0, mid 0.0, high 0.0', 'on opening: Master\'s gains');
  let d = await disp();
  assert.equal(d.graphic, 'strip Master low 0.0 mid 0.0 high 0.0', 'Master\'s curve: ' + J(d));
  assert.ok(d.h > 52 && d.zone !== 'none', 'the display grown for it at 1440 × 900 (Tracks closed): ' + J(d));
  await focusOn(slider('Track 1 high')); await page.key('ArrowUp'); await page.key('ArrowUp'); await page.key('ArrowUp'); await settle();
  assert.equal((await disp()).graphic, 'strip Track 1 low 0.0 mid 0.0 high +1.5', 'a knob turned: Track 1\'s curve follows');
  const canvas = () => read(`(c => { const x = c.getContext('2d').getImageData(0, 0, c.width, c.height).data; let n = 0; for (let i = 3; i < x.length; i += 4) if (x[i] > 40) n += x[i - 3] + 3 * x[i - 2] + 7 * x[i - 1]; return n; })(document.querySelector('#side-panel .kit-display canvas'))`);
  const lampsBefore = await canvas();
  await page.key('ArrowDown'); await settle();
  assert.equal((await disp()).graphic, 'strip Track 1 low 0.0 mid 0.0 high +1.0', 'and redraws as it turns');
  assert.notEqual(await canvas(), lampsBefore, 'the lamps moved');
  await untouched();
  assert.equal(await status(), 'strip Track 1, low 0.0, mid 0.0, high +1.0', 'the readout names the strip and its three gains');
  const high = await center(slider('Track 1 high') + ' .dial');
  await page.mouse('mouseMoved', high.x, high.y); await sleep(200);
  assert.equal(await status(), 'track 1 high +1.0 dB. 6 kHz · double-click resets', 'a touched knob names itself with its strip, its value in dB');
  const mute = await center(latchOf('Track 2 mute'));
  await page.mouse('mouseMoved', mute.x, mute.y); await sleep(200);
  assert.equal(await status(), 'track 2 mute off', 'a touched latch');
  assert.match((await disp()).graphic, /^strip Track 1 /, 'hovering another strip does not move the curve');
  await focusOn('#mixer-drums-level'); await page.key('ArrowUp'); await settle(); await untouched();
  d = await disp();
  assert.deepEqual([d.graphic, d.zone, d.h], ['', 'none', 52], 'the Drums (no EQ): no curve, the one-line display');
  // The fake's drums strip reads a steady −12 dB while metering: its live level.
  assert.equal(await status(), 'strip Drums, peak −12.0, pan C', 'reading the strip, its live level and its pan');
  await focusOn('#mixer-drums-level'); await page.key('ArrowDown'); await settle();
  await focusOn(slider('Track 2 mid')); await page.key('ArrowDown'); await settle();
  assert.equal((await disp()).graphic, 'strip Track 2 low 0.0 mid −0.5 high 0.0', 'the strip used last: Track 2');
  await page.key('ArrowUp'); await settle();
  await read(`__vizi.mixer.reset('track0'), true`); await settle();
  ok('the display: the EQ curve of the strip used last (Master on opening), following its knobs; Drums one line; a touched control names itself');

  // ---- The meters: only while docked.
  await read(`(m => { window.__meterCalls = 0; const real = m.meter.bind(m); m.meter = ch => { window.__meterCalls++; return real(ch); }; })(__vizi.mixer), true`);
  await sleep(400);
  assert.ok(await read(`window.__meterCalls`) > 4, 'read while docked');
  await page.waitFor(`(b => !b.hidden && parseFloat(b.style.top) > 0)(document.querySelector('#mixer-drums-level .meter > i'))`, {what: 'the drums meter moving'});
  await page.clickOn('#mixer-toggle'); await settle();
  const after = await read(`window.__meterCalls`); await sleep(500);
  assert.equal(await read(`window.__meterCalls`), after, 'not read while closed');
  await page.clickOn('#mixer-toggle'); await settle();
  ok('the meters are read only while the Mixer is docked');

  // ---- Fits 1440 × 900 with the Tracks band open.
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`, {what: 'the band'}); await sleep(900);
  const fit = await read(`(b => ({body: [b.clientWidth, b.clientHeight], content: [b.scrollWidth, b.scrollHeight], strips: [...document.querySelectorAll('.mx-strip:not([hidden])')].map(s => Math.round(s.getBoundingClientRect().width)),
    lane: Math.round(document.querySelector('#mixer-track0-level .lane').clientHeight), tight: document.querySelector('.mx-page').classList.contains('tight')}))(document.getElementById('side-panel-body'))`);
  console.log('  fit at 1440 × 900, Tracks band open:', J(fit));
  assert.ok(fit.content[1] <= fit.body[1] + 1 && fit.content[0] <= fit.body[0] + 1, 'no scroll: ' + J(fit));
  assert.deepEqual(await layoutFaults(), [], 'nothing overlaps at 1440 × 900 with the band open');
  // Six tracks and the Drums: eight strips, in order, each at least its least width; where the panel is narrower than eight
  // of them, the body scrolls sideways under its thumb.
  const six = {version: 6, length: 16, tracks: 6, muted: Array(6).fill(false), soloed: Array(6).fill(false), quantize: Array(6).fill(0),
    instruments: ['note-electric-piano', 'note-bells', 'note-organ', 'note-piano', 'note-bass', 'note-synth'], layers: [0, 1, 2, 3, 4, 5].map(t => ({track: t, notes: [{id: t + 1, beat: t, duration: 1, midi: 60 + t, velocity: .7}]}))};
  await fake.set({loop: six}); await read(`NoteDesktop.drum({kind: 'toggle', pattern: 0, voice: 0, step: 0})`); await sleep(1000);
  assert.deepEqual(await strips(), ['track0', 'track1', 'track2', 'track3', 'track4', 'track5', 'drums', 'master'], 'six tracks and the drums: eight strips, Master last');
  const eight = await read(`(b => ({body: b.clientWidth, content: b.scrollWidth, strips: [...document.querySelectorAll('.mx-strip:not([hidden])')].map(s => Math.round(s.getBoundingClientRect().width)),
    thumb: !document.querySelector('#side-panel .kit-shell > .body > .thumb.h')?.hidden}))(document.getElementById('side-panel-body'))`);
  assert.ok(eight.strips.every(w => w >= 118), 'eight strips: each at least 118 wide: ' + J(eight));
  assert.ok(eight.content <= eight.body + 1 || eight.thumb, 'eight strips: they fit, or the body scrolls sideways under its thumb: ' + J(eight));
  await fake.set({loop: SONG}); await sleep(800);
  assert.deepEqual((await strips()).filter(c => c.startsWith('track')), ['track0', 'track1'], 'a two-track song again: its two track strips');
  await page.clickOn('#tracks-toggle'); await sleep(900);
  ok('fits 1440 × 900 with the Tracks band open: ' + J(fit) + '; eight strips: ' + J(eight));

  // ---- Kept across a reload (docked); then the pink deal: the inks follow it.
  await fake.boot({query: 'deal=pink', mute: false}); await sleep(1200);
  assert.equal(await shows(), 'docked', 'the Mixer is docked again after the reload');
  await fake.set({loop: SONG}); await read(`NoteDesktop.drum({kind: 'toggle', pattern: 0, voice: 0, step: 0})`); await sleep(800);
  const pink = await inks(), pinkChips = await chips();
  for (const [ch, ink] of [['track0', pink.t0], ['track1', pink.t1], ['drums', pink.drums], ['master', pink.white]]) assert.equal(pinkChips[ch].chip, hex(ink), ch + ' in the pink deal\'s ink');
  assert.notEqual(pink.t0, sunny.t0, 'the deals differ, and the strips follow: no fixed ink');
  ok('kept docked across a reload; in the pink deal every strip wears that deal\'s inks');

  // ---- Narrow: the strips keep their width; the body scrolls sideways with its thumb.
  await page.send('Emulation.setDeviceMetricsOverride', {width: 900, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(900);
  const narrow = await read(`(b => ({w: b.clientWidth, sw: b.scrollWidth, thumb: !b.parentElement.querySelector('.thumb.h').hidden, least: Math.min(...[...document.querySelectorAll('.mx-strip:not([hidden])')].map(s => s.getBoundingClientRect().width))}))(document.getElementById('side-panel-body'))`);
  // The strips share the panel's width (four in a 518 panel, five in a 620 one); only under their least
  // (118) would the body scroll sideways, its thumb showing.
  assert.ok(narrow.least >= 117.5 && (narrow.sw <= narrow.w + 1 || narrow.thumb), 'narrow: the strips share the width, whole: ' + J(narrow));
  assert.ok(narrow.sw <= narrow.w + 1, 'four strips fit a 480 panel with no sideways scroll: ' + J(narrow));
  assert.deepEqual(await layoutFaults(), [], 'nothing overlaps when narrow');
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(600);
  ok('narrow: the strips share the panel\'s width, nothing overlapping or leaving its strip');
  assert.deepEqual(errors, [], 'no page errors on the desktop page');

  // ======================================================================== the website
  await browser();
  await page.goto(page.url('index.html?test&mute=1&scene=cloud&welcome=0&deal=sunny'));
  await page.waitFor(`!!window.__vizi?.sidePanel && window.__vizi.inputReady && !!window.__vizi.mixer && document.getElementById('mixer-toggle')?.getClientRects().length`, {what: 'the website', timeout: 30000});
  await sleep(1000);
  await page.clickOn('#mixer-toggle'); await settle();
  assert.equal(await shows(), 'docked', 'the website docks the Mixer from its door');
  assert.equal(await read(`document.getElementById('side-panel-pop-out')`), null, 'no pop out on the website');
  assert.deepEqual(await strips(), ['track0', 'track1', 'master'], 'no drums on the website');
  assert.equal(await read(`!!document.querySelector('.mx-strip:not([hidden])[data-disabled]')`), false, 'the engine is on');
  const web = await inks().catch(() => null);
  const webChips = await read(`[...document.querySelectorAll('#side-panel .mx-strip:not([hidden]) .mx-chip')].map(c => getComputedStyle(c).backgroundColor)`);
  const deal = await read(`import('/src/ui/note-deal.js').then(({NoteDeal}) => [NoteDeal.current.tracks[0].bg, NoteDeal.current.tracks[1].bg, NoteDeal.INK.white])`);
  assert.deepEqual(webChips, deal.map(hex), 'the website\'s strips in its deal\'s inks'); void web;
  await focusOn(slider('Track 1 high')); await page.key('ArrowUp'); await settle();
  assert.equal(await engine('track0', 'high'), .5, 'a knob reaches the engine');
  await page.clickOn(latchOf('Track 2 mute')); await sleep(150);
  assert.equal(await read(`__vizi.looper.muted(1)`), true, 'Mute is the looper\'s on the website too');
  await page.clickOn(latchOf('Track 2 mute')); await sleep(150);
  await read(`['track0', 'track1', 'master'].forEach(c => __vizi.mixer.reset(c)), true`);
  ok('the website: the door, three strips in its deal\'s inks, the engine and the looper follow');
  await page.send('Emulation.setDeviceMetricsOverride', {width: 390, height: 844, deviceScaleFactor: 2, mobile: true}); await sleep(1200);
  assert.equal(await read(`document.body.classList.contains('side-cover')`), true, 'at 390 the panel covers the frame');
  const phone = await read(`(b => ({w: b.clientWidth, sw: b.scrollWidth, thumb: !b.parentElement.querySelector('.thumb.h').hidden}))(document.getElementById('side-panel-body'))`);
  // Its three strips share the 372 (strips flex down to 118); more would scroll sideways with the thumb.
  assert.ok(phone.sw <= phone.w + 1 || phone.thumb, 'a phone: the strips fit, or scroll sideways with the thumb: ' + J(phone));
  assert.deepEqual(await layoutFaults(), [], 'nothing overlaps on a phone');
  ok('a phone: the Mixer covers the frame, its strips sharing the width');
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS mixer panel: the door, the strips and their slots, the deal\'s inks, Mute and Solo with the band, knobs, fader, Reset, the display, meters, the fit, a reload, narrow, the website');
} catch (error) {
  if (errors.length) error.message += '\npage errors:\n  ' + errors.join('\n  ');
  throw error;
} finally { close?.(); }
