// The faceplate kit (src/ui/kit.ts, styles/kit.css) in the real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs): muted headless Chrome, its own profile, no app window, no sound. A kit sheet
// (tests/desktop-ui/kit-sheet.js) is mounted over the page and every control is driven through it, in two deals.
//   - ARIA: roles, names, aria-pressed / aria-checked / aria-expanded / aria-disabled, one tab stop per group.
//   - Keys: arrows, Home and End in the selectors, the octave and the Menu; the Menu's typeahead, Esc, Tab and focus
//     back to the opener; Enter types in a window and in a knob; the window's, the knob's and the fader's keys.
//   - The pointer: drags on a window, a knob and a fader (and Esc during a fader drag), a click outside a Menu, the
//     context menu, double-click resets.
//   - Disabled controls take nothing.
//   - Inks: every lit thing is the deal's ink with its pair letters, focus rings the on ink, a role-inked window prints
//     in its role's ink; under another deal they all change, and no chromatic colour in the sheet is outside the deal.
//   - A pop-out window wears the main window's deal (panel.html pins note.panel-deal.v1).
//   - Photographs: artifacts/kit/kit-sheet-<deal>.png and @2x (or the folder given as the first argument).
//   node tests/desktop-ui/kit.mjs [out-dir]        (needs the TypeScript build: node scripts/build-ts.mjs)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const OUT = resolve(process.argv[2] || resolve(ROOT, 'artifacts/kit'));
mkdirSync(OUT, {recursive: true});
const J = JSON.stringify;
const ok = text => console.log('ok', text);

const {page, close} = await launch({root: ROOT, width: 1600, height: 900});
const errors = [];
page.on(m => {
  if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
  if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
});
const read = expression => page.eval(expression);
// An element by its accessible role and name, inside the sheet (or the Menu in the top layer).
const Q = (role, name, n = 0) => `([...document.querySelectorAll('.kit-sheet [role=${role}], .kit-sheet ${role === 'button' ? 'button' : '#none'}, .kit-pop [role=${role}]')]
  .filter(e => (e.getAttribute('aria-label') || e.textContent.trim()) === ${J(name)})[${n}])`;
// Focus as from the keyboard: the page's keyboard-navigation mark (release-ui.ts sets it on Tab and the arrows), so
// Space and Return stay the control's, as they do for a person who tabbed there (transport-ui.ts).
async function kf(expression) {
  return read(`document.body.classList.add('keyboard-navigation'), (${expression}).focus(), document.activeElement === (${expression})`);
}
const focus = (role, name, n) => kf(Q(role, name, n));
const attr = (role, name, a, n) => read(`${Q(role, name, n)}?.getAttribute(${J(a)})`);
const centre = (role, name, n) => read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${Q(role, name, n)}.getBoundingClientRect())`);
const state = () => read(`__sheet.state`);
const active = () => read(`(e => e.getAttribute('aria-label') || e.textContent.trim())(document.activeElement)`);
async function drag(from, dx, dy, {steps = 8, key = null} = {}) {
  await page.mouse('mouseMoved', from.x, from.y);
  await page.mouse('mousePressed', from.x, from.y);
  for (let i = 1; i <= steps; i++) await page.mouse('mouseMoved', from.x + dx * i / steps, from.y + dy * i / steps, {held: true});
  if (key) await page.key(key);
  await page.mouse('mouseReleased', from.x + dx, from.y + dy);
}
// Return as a person's: a keyDown that carries its text, so a focused button clicks (browser.mjs sends it bare).
const enter = async () => { await page.send('Input.dispatchKeyEvent', {type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r', unmodifiedText: '\r'}); await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13}); };
const rgb = hex => `rgb(${[1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16)).join(', ')})`;

async function boot(deal) {
  // The fake host goes in before the first navigation only; later deals reload the same page with another ?deal=.
  if (!boot.fake) { boot.fake = await installFakeDesktop(page); }
  await boot.fake.boot({query: 'deal=' + deal});
  await read(`import('/tests/desktop-ui/kit-sheet.js').then(m => { window.__sheet = m.mountSheet(); return true; })`);
  const H = await read(`document.querySelector('.kit-sheet .sheet').scrollHeight`);
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1600, height: H, deviceScaleFactor: 1, mobile: false});
  await sleep(500);
  assert.equal(await read(`import('/src/ui/note-deal.js').then(m => m.NoteDeal.current.id)`), deal, 'the page wears ?deal=' + deal);
  return H;
}
const inkOf = (deal, role) => read(`import('/src/ui/note-deal.js').then(m => m.NoteDeal.deal(${J(deal)}).ink(${J(role)}))`);
const pairOf = ink => read(`import('/src/ui/kit.js').then(m => m.pairOf(${J(ink)}))`);

// ===== Every pointer and keyboard state the sheet shows, forced through DevTools for the photograph.
async function forceStates(on) {
  await page.send('DOM.enable'); await page.send('CSS.enable');
  const {root} = await page.send('DOM.getDocument', {depth: -1, pierce: true});
  const {nodeIds} = await page.send('DOM.querySelectorAll', {nodeId: root.nodeId, selector: '.kit-sheet [data-force]'});
  for (const nodeId of nodeIds) {
    const {attributes} = await page.send('DOM.getAttributes', {nodeId});
    const pseudo = attributes[attributes.indexOf('data-force') + 1];
    const forced = !on ? [] : pseudo === 'focus-visible' ? ['focus', 'focus-visible'] : pseudo === 'focus-within' ? ['focus-within'] : [pseudo];
    await page.send('CSS.forcePseudoState', {nodeId, forcedPseudoClasses: forced});
  }
  await read(`import('/src/ui/kit.js').then(m => { m.repaintAll(); return true; })`);
  return nodeIds.length;
}
async function photograph(deal, H) {
  // A fresh sheet (nothing left pressed or open), its Menu open from its key, every forced state on.
  await read(`import('/tests/desktop-ui/kit-sheet.js').then(m => { window.__sheet = m.mountSheet(); return true; })`);
  await sleep(400);
  // The Menu opened by the pointer (no item focused), then the hero window typing (it keeps focus; the Menu stays open).
  await read(`__sheet.parts.menuKey.dispatchEvent(new MouseEvent('click', {bubbles: true, detail: 1})), true`);
  await read(`__sheet.parts.tempoTyping.el.querySelector('[role=spinbutton]').dispatchEvent(new MouseEvent('dblclick', {bubbles: true})), true`);
  await sleep(200);
  const n = await forceStates(true);
  const files = [];
  for (const scale of [1, 2]) {
    await page.send('Emulation.setDeviceMetricsOverride', {width: 1600, height: H, deviceScaleFactor: scale, mobile: false});
    await sleep(400);
    await read(`import('/src/ui/kit.js').then(m => { m.repaintAll(); return true; })`);
    const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
    const file = resolve(OUT, `kit-sheet-${deal}${scale === 2 ? '@2x' : ''}.png`); writeFileSync(file, Buffer.from(data, 'base64')); files.push(file);
  }
  await forceStates(false);
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1600, height: H, deviceScaleFactor: 1, mobile: false});
  ok(`photographed the sheet in "${deal}" with ${n} forced states: ${files.join(', ')}`);
}

// ===== Inks: lit things in the deal's inks and pairs, and no other chromatic colour anywhere in the sheet.
async function checkInks(deal) {
  const on = await inkOf(deal, 'on'), onPair = await pairOf(on), metro = await inkOf(deal, 'metronome'), tempo = await inkOf(deal, 'tempo');
  const style = (sel, prop) => read(`getComputedStyle(${sel})[${J(prop)}]`);
  const primary = `document.querySelector('.kit-sheet .kit-key.primary:not(:disabled)')`;
  assert.equal(await style(primary, 'backgroundColor'), rgb(on), 'the primary key is a solid block of the on ink');
  assert.equal(await style(primary, 'color'), rgb(onPair), 'with its pair letters');
  const chosen = `[...${Q('radiogroup', 'Scale')}.querySelectorAll('[role=radio]')].find(b => b.textContent === 'Major pentatonic')`;
  assert.equal(await style(`${chosen}.parentElement.querySelector('.plate')`, 'backgroundColor'), rgb(on), 'the selector plate is the on ink');
  assert.equal(await style(chosen, 'color'), rgb(onPair), 'the chosen key\'s label is the pair');
  await read(`__sheet.state.latch = true, __sheet.parts.latch.sync(), true`);
  await sleep(200);   // past the key's 80 ms colour change
  assert.equal(await style(`__sheet.parts.latch.el`, 'backgroundColor'), rgb(metro), 'the Click latch lights in the metronome ink');
  assert.equal(await style(`__sheet.parts.latch.el`, 'color'), rgb(await pairOf(metro)));
  await read(`__sheet.state.latch = false, __sheet.parts.latch.sync(), true`);
  // The focus ring: 2 px of the on ink, 2 px off.
  // (focused after a key press, as a person tabbing: :focus-visible)
  await page.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'Shift', code: 'ShiftLeft', windowsVirtualKeyCode: 16});
  await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'Shift', code: 'ShiftLeft', windowsVirtualKeyCode: 16});
  const ring = await read(`(e => (e.focus(), [e.matches(':focus-visible'), ...(s => [s.outlineStyle, s.outlineWidth, s.outlineOffset, s.outlineColor])(getComputedStyle(e))]))(document.querySelector('.kit-sheet .kit-key[data-kit=key]'))`);
  assert.deepEqual(ring, [true, 'solid', '2px', '2px', rgb(on)], 'the focus ring is the on ink');
  await read(`document.activeElement.blur(), true`);
  // The tempo window prints its figures in the tempo ink (the canvas's brightest dots).
  const figure = await read(`(() => { const c = __sheet.parts.tempo.el.querySelector('canvas'), d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data; let best = 0, at = 0;
    for (let i = 0; i < d.length; i += 4) if (d[i + 3] > best) { best = d[i + 3]; at = i; } return [d[at], d[at + 1], d[at + 2]]; })()`);
  const want = [1, 3, 5].map(i => parseInt(tempo.slice(i, i + 2), 16));
  assert.ok(figure.every((v, i) => Math.abs(v - want[i]) <= 3), `the tempo figures print in the tempo ink (${figure} vs ${want})`);
  // No chromatic colour outside the deal: every background, text, outline, border, fill and stroke in the sheet is a grey
  // material or one of the deal's inks, their pairs, the tracks' inks, or the danger red.
  const allowed = await read(`import('/src/ui/note-deal.js').then(async ({NoteDeal}) => { const {pairOf} = await import('/src/ui/kit.js'); const d = NoteDeal.deal(${J(deal)});
    const inks = [...NoteDeal.ROLES.map(r => d.ink(r)), ...d.tracks.map(t => t.bg)]; return [...new Set([...inks, ...inks.map(pairOf), '#ff6b5e'])]; })`);
  // Colours that ease are read once they have arrived.
  await page.waitFor(`document.getAnimations().every(a => !(a instanceof CSSTransition) || a.playState !== 'running')`, {what: 'the colours settled'});
  const stray = await read(`(() => { const ok = new Set(${J(allowed.map(rgb))}), out = new Set();
    for (const e of document.querySelectorAll('.kit-sheet *, .kit-pop *')) {
      if (e.closest('.sw')) continue;   // the sheet's own swatches name the inks
      const s = getComputedStyle(e);
      for (const p of ['backgroundColor', 'color', 'outlineColor', 'borderTopColor', 'borderBottomColor', 'fill', 'stroke']) {
        const v = s[p]; const m = v && v.match(/rgba?\\((\\d+), (\\d+), (\\d+)(?:, ([\\d.]+))?\\)/); if (!m || m[4] === '0') continue;
        const [r, g, b] = [+m[1], +m[2], +m[3]]; if (Math.max(r, g, b) - Math.min(r, g, b) <= 16) continue;   // a grey material
        const c = 'rgb(' + r + ', ' + g + ', ' + b + ')'; if (!ok.has(c)) out.add(p + ' ' + c + ' on ' + e.className);
      } }
    return [...out]; })()`);
  assert.deepEqual(stray, [], 'every chromatic colour in the sheet comes from the deal');
  // The screens' dots too: every full-ink dot on the panel's display and the touched display is one of the deal's inks.
  const dotInks = await read(`(() => { const out = new Set(); for (const c of [__sheet.parts.shell.display.el, __sheet.parts.touchDisplay.el, __sheet.parts.restDisplay.el].map(e => e.querySelector('canvas'))) {
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data; for (let i = 0; i < d.length; i += 4) if (d[i + 3] > 96) out.add([d[i], d[i + 1], d[i + 2]].join(',')); } return [...out]; })()`);
  const near = (c, hex) => c.split(',').every((v, i) => Math.abs(+v - parseInt(hex.slice(1 + 2 * i, 3 + 2 * i), 16)) <= 4);
  const strayDots = dotInks.filter(c => !allowed.some(hex => near(c, hex)));
  assert.ok(dotInks.length >= 2 && !strayDots.length, `the displays print only the deal's inks (${dotInks.length} inks; stray ${strayDots})`);
  ok(`inks in "${deal}": on ${on} with ${onPair} letters, click ${metro}, tempo figures ${tempo}, focus ring on; no fixed chromatic colour`);
  return {on, onPair, metro};
}

try {
  // ======================================================================== deal 1
  const H1 = await boot('sunny');

  // ---- Key and icon key
  assert.equal(await read(`${Q('button', 'Pop out')}.tagName`), 'BUTTON');
  assert.equal(await read(`document.querySelectorAll('.kit-sheet [data-kit=icon-key]:not([aria-label])').length`), 0, 'every icon key is named');
  assert.equal(await read(`[...document.querySelectorAll('.kit-sheet .kit-key[data-kit=key]')].filter(b => b.textContent === 'Tap' && b.disabled).length`), 1, 'the disabled key is disabled');
  ok('keys are buttons; every icon key has a name');

  // ---- Latch: aria-pressed, a click and Space toggle it
  const latch = `__sheet.parts.latch.el`;
  assert.equal(await read(`${latch}.getAttribute('aria-pressed')`), 'false');
  const lb = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${latch}.getBoundingClientRect())`);
  await page.click(lb.x, lb.y);
  assert.equal(await read(`${latch}.getAttribute('aria-pressed')`), 'true', 'a click latches it');
  assert.equal((await state()).latch, true);
  await kf(`${latch}`); await page.key(' ');
  assert.equal(await read(`${latch}.getAttribute('aria-pressed')`), 'false', 'Space releases it');
  assert.equal(await read(`[...document.querySelectorAll('.kit-sheet [data-kit=latch]')].filter(b => b.textContent.trim() === 'Click' && b.disabled).length`), 1, 'a disabled latch is disabled');
  ok('latch: aria-pressed follows a click and Space; its label stays the noun');

  // ---- Selector: a radiogroup, one tab stop, arrows/Home/End choose, a disabled option is skipped, a disabled group takes nothing
  const group = `${Q('radiogroup', 'Scale')}`, R = name => `[...${group}.querySelectorAll('[role=radio]')].find(b => b.textContent === ${J(name)})`;
  assert.equal(await read(`${group}.querySelectorAll('[role=radio]').length`), 5);
  assert.deepEqual(await read(`[...${group}.querySelectorAll('[role=radio]')].map(b => b.tabIndex)`), [-1, -1, -1, 0, -1], 'one tab stop: the chosen');
  assert.equal(await read(`${R('Major pentatonic')}.getAttribute('aria-checked')`), 'true');
  await kf(R('Major pentatonic'));
  await page.key('ArrowRight');
  assert.equal((await state()).scale, 'minor-pentatonic', 'ArrowRight chooses the next');
  assert.equal(await active(), 'Minor pentatonic', 'and focuses it');
  await page.key('Home'); assert.equal((await state()).scale, 'chromatic', 'Home: the first');
  await page.key('ArrowRight'); await page.key('ArrowRight');
  assert.equal((await state()).scale, 'major-pentatonic', 'the arrows skip the option not offered (Minor)');
  await page.key('End'); assert.equal((await state()).scale, 'minor-pentatonic', 'End: the last');
  await page.key('ArrowLeft'); assert.equal((await state()).scale, 'major-pentatonic', 'ArrowLeft: back');
  assert.equal(await read(`${R('Major pentatonic')}.getAttribute('aria-checked')`), 'true'); assert.equal(await read(`${R('Chromatic')}.getAttribute('aria-checked')`), 'false');
  await page.key('Tab', 0);
  const off = `${Q('radiogroup', 'Scale (off)')}`;
  assert.equal(await read(`${off}.getAttribute('aria-disabled')`), 'true');
  assert.deepEqual(await read(`[...${off}.querySelectorAll('[role=radio]')].map(b => b.tabIndex + ':' + b.getAttribute('aria-disabled'))`), Array(5).fill('-1:true'), 'a disabled selector has no tab stop');
  const offKey = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${off}.querySelectorAll('[role=radio]')[2].getBoundingClientRect())`);
  await page.click(offKey.x, offKey.y);
  assert.ok(!(await read(`__sheet.log`)).some(l => l.what === 'scaleOff'), 'a click on a disabled selector chooses nothing');
  // The plate glides to the chosen key and sits on it.
  await sleep(400);
  assert.deepEqual(await read(`(g => { const p = g.querySelector('.plate'), c = g.querySelector('[aria-checked=true]'); return [p.offsetLeft === c.offsetLeft, p.offsetWidth === c.offsetWidth]; })(${group})`), [true, true], 'the plate sits on the chosen key');
  ok('selector: radiogroup, roving tab stop, arrows/Home/End choose (skipping a disabled option), the plate follows; a disabled group takes nothing');

  // ---- Octave: twelve radios, a semitone per arrow
  const oct = `${Q('radiogroup', 'Root note')}`;
  assert.equal(await read(`${oct}.querySelectorAll('[role=radio]').length`), 12);
  await focus('radio', 'C');
  await page.key('ArrowRight'); assert.equal((await state()).octave, 1, 'ArrowRight: C sharp');
  assert.equal(await active(), 'C sharp', 'sharps are spoken');
  await page.key('End'); assert.equal((await state()).octave, 11, 'End: B');
  await page.key('ArrowRight'); assert.equal((await state()).octave, 0, 'and it wraps to C');
  const ob = await centre('radio', 'E');
  await page.click(ob.x, ob.y); assert.equal((await state()).octave, 4, 'a click on E');
  ok('octave: twelve radios; arrows step a semitone, End is B, a click chooses');

  // ---- Window: a spinbutton; keys, Enter types, Esc keeps, the step keys, a drag
  const sw = await read(`[...document.querySelectorAll('.kit-sheet [role=spinbutton]')].findIndex(e => e === __sheet.parts.swing.el.querySelector('[role=spinbutton]'))`);
  const spin = `document.querySelectorAll('.kit-sheet [role=spinbutton]')[${sw}]`;
  assert.deepEqual(await read(`['aria-valuenow', 'aria-valuemin', 'aria-valuemax', 'aria-valuetext'].map(a => ${spin}.getAttribute(a))`), ['56', '0', '100', '56 %']);
  await kf(`${spin}`);
  await page.key('ArrowUp'); assert.equal((await state()).swing, 57, 'ArrowUp: a step');
  await page.key('ArrowDown', 8); assert.equal((await state()).swing, 47, '⇧ArrowDown: ten');
  await page.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'PageUp', code: 'PageUp', windowsVirtualKeyCode: 33}); await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'PageUp', code: 'PageUp', windowsVirtualKeyCode: 33});
  assert.equal((await state()).swing, 57, 'PageUp: ten');
  await page.key('End'); assert.equal((await state()).swing, 100, 'End: the most');
  await page.key('Home'); assert.equal((await state()).swing, 0, 'Home: the least');
  await enter();
  assert.equal(await read(`document.activeElement.classList.contains('kit-entry') && document.activeElement.getAttribute('aria-label')`), 'Swing value', 'Enter opens a typed field');
  for (const k of '42') await page.key(k);
  await enter();
  assert.equal((await state()).swing, 42, 'Enter sets the typed value');
  assert.equal(await read(`document.activeElement === ${spin}`), true, 'and focus is back on the window');
  await enter(); for (const k of '99') await page.key(k); await page.key('Escape');
  assert.equal((await state()).swing, 42, 'Esc keeps the old value');
  await enter(); for (const k of '500') await page.key(k); await enter();
  assert.equal((await state()).swing, 100, 'a typed value is clamped');
  const plus = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(__sheet.parts.swing.el.querySelector('[data-kit=step][aria-label^=Raise]').getBoundingClientRect())`);
  const minus = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(__sheet.parts.swing.el.querySelector('[data-kit=step][aria-label^=Lower]').getBoundingClientRect())`);
  await page.click(minus.x, minus.y); await page.click(minus.x, minus.y);
  assert.equal((await state()).swing, 98, 'the minus key steps it down');
  await page.click(plus.x, plus.y); assert.equal((await state()).swing, 99, 'the plus key up');
  const wb = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${spin}.getBoundingClientRect())`);
  let before = (await read(`__sheet.log`)).length;
  await drag(wb, 0, 80);
  assert.equal((await state()).swing, 79, 'a drag down 80 px lowers it 20 steps (one per 4 px)');
  const gestures = new Set((await read(`__sheet.log`)).slice(before).filter(l => l.what === 'swing').map(l => l.g));
  assert.equal(gestures.size, 1, 'one drag is one gesture');
  await drag(wb, 40, 0); assert.equal((await state()).swing, 89, 'right raises it');
  // The hero tempo window prints in the tempo ink and steps with its stacked keys.
  assert.equal(await attr('spinbutton', 'Tempo', 'aria-valuetext'), '120 bpm');
  const readout = await read(`[...document.querySelectorAll('.kit-sheet [data-kit=readout]')].map(e => e.textContent).find(t => t.includes('Sample rate'))`);
  assert.ok(readout && /Sample rate 48 kHz/.test(readout), 'a readout window speaks its value');
  assert.equal(await read(`document.querySelectorAll('.kit-sheet [data-kit=readout][role=spinbutton]').length`), 0, 'and is not a spinbutton');
  const offWin = `[...document.querySelectorAll('.kit-sheet [role=spinbutton][aria-disabled=true]')][0]`;
  assert.equal(await read(`${offWin}.tabIndex`), -1, 'a disabled window has no tab stop');
  ok('window: spinbutton values; arrows, ⇧, PageUp, Home/End; Enter types (Esc keeps, clamped); minus/plus; a drag is one gesture');

  // ---- Knob: a slider; keys, drag, double-click reset, typed entry; disabled
  const knob = `__sheet.parts.knob.el`;
  assert.deepEqual(await read(`['aria-valuenow', 'aria-valuemin', 'aria-valuemax', 'aria-valuetext'].map(a => ${knob}.getAttribute(a))`), ['0.62', '0', '1', '62%']);
  await kf(`${knob}`);
  await page.key('ArrowRight'); assert.equal((await state()).knob, .63, 'ArrowRight: a step');
  await page.key('ArrowDown', 8); assert.equal((await state()).knob, .53, '⇧ArrowDown: ten steps');
  await page.key('End'); assert.equal((await state()).knob, 1); await page.key('Home'); assert.equal((await state()).knob, 0);
  await enter(); for (const k of '25') await page.key(k); await enter();
  assert.equal((await state()).knob, .25, 'Enter types a value');
  assert.equal(await read(`document.activeElement === ${knob}`), true);
  const kb = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${knob}.querySelector('.dial').getBoundingClientRect())`);
  before = (await read(`__sheet.log`)).length;
  await drag(kb, 0, -80);
  assert.equal((await state()).knob, .75, 'a drag up 80 px turns it half its range (160 px for all of it)');
  assert.equal(new Set((await read(`__sheet.log`)).slice(before).map(l => l.g)).size, 1, 'one drag, one gesture');
  // Change precision under the same finger. Re-scaling the *entire* drag on
  // modifier changes would snap it most of the way back to its origin.
  async function sweep(point, key, path, escape = true) {
    const {x,y} = point, values = [], start = (await state())[key];
    const at = await read('__sheet.log.length');
    await page.mouse('mouseMoved', x,y); await page.mouse('mousePressed', x,y);
    for (const [dx,fine] of path) {
      await page.mouse('mouseMoved', x+dx, y, {held:true,modifiers:fine ? 8 : 0});
      values.push((await state())[key]);
    }
    if (escape) {
      await page.key('Escape');
      await page.mouse('mouseMoved', x+20,y, {held:true});
    }
    await page.mouse('mouseReleased', x+20,y);
    const end = (await state())[key];
    console.log(key, JSON.stringify({start,values,end}));
    assert.equal(new Set((await read('__sheet.log')).slice(at).map(e=>e.g)).size, 1);
    return {start,values,end};
  }
  const fineKnob = await sweep(kb,'knob',[[-32],[-48,1],[-64],[170],[162]]);
  assert.deepEqual(fineKnob, {start:.75,values:[.55,.54,.44,1,.95],end:.75});
  const fineWin = await sweep(wb, 'swing', [[-20],[-36,1],[-40]]);
  assert.deepEqual(fineWin.values,[5,6,7].map(n=>fineWin.start-n));
  assert.equal(fineWin.end, fineWin.start);
  ok('switching ⇧ mid-drag stays continuous, the first reverse movement at the end works, and Esc restores the value');

  await drag(kb, 400, 0); assert.equal((await state()).knob, 1, 'it stops at its end');
  await page.mouse('mouseMoved', kb.x, kb.y); await page.mouse('mousePressed', kb.x, kb.y, {clickCount: 1}); await page.mouse('mouseReleased', kb.x, kb.y, {clickCount: 1});
  await page.mouse('mousePressed', kb.x, kb.y, {clickCount: 2}); await page.mouse('mouseReleased', kb.x, kb.y, {clickCount: 2});
  assert.equal((await state()).knob, .5, 'a double-click resets it');
  // The compact knob in a track ink: bipolar, keys step half a dB.
  await kf(`__sheet.parts.eq.el`); await page.key('ArrowLeft');
  assert.equal((await state()).eq, 1, 'the compact knob steps its own step');
  const lockedKnob = `__sheet.parts.knobOff.el`;
  assert.deepEqual(await read(`[${lockedKnob}.tabIndex, ${lockedKnob}.getAttribute('aria-disabled')]`), [-1, 'true']);
  const lk = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${lockedKnob}.querySelector('.dial').getBoundingClientRect())`);
  await drag(lk, 0, -60);
  assert.ok(!(await read(`__sheet.log`)).some(l => l.what === 'knobOff'), 'a disabled knob does not turn');
  // knobForRange: the native range keeps its id and value, both ways.
  assert.equal(await read(`document.getElementById('kit-sheet-range').closest('[role=slider]').getAttribute('aria-label')`), 'Room', 'the range keeps its id, inside its knob');
  await read(`document.getElementById('kit-sheet-range').value = '70', true`);
  assert.equal(await attr('slider', 'Room', 'aria-valuenow'), '70', 'a value written to the range shows on the knob');
  await kf(`${Q('slider', 'Room')}`); await page.key('ArrowUp');
  assert.equal(await read(`document.getElementById('kit-sheet-range').value`), '71', 'a key on the knob sets the range');
  assert.equal((await state()).range, 71, 'and fires its input event');
  ok('knob: slider values; arrows, ⇧, Home/End, Enter types; a drag is half the range per 80 px; double-click resets; disabled takes nothing; knobForRange keeps the native range in step');

  // ---- Fader: a vertical slider; keys, detent, drag, Esc during a drag, double-click 0 dB
  const fader = `__sheet.parts.fader.el.querySelector('[role=slider]')`;
  assert.equal(await read(`${fader}.getAttribute('aria-orientation')`), 'vertical');
  assert.equal(await read(`${fader}.getAttribute('aria-valuetext')`), '-3.5 dB');
  await kf(`${fader}`);
  await page.key('ArrowUp'); assert.equal((await state()).level, -3, 'ArrowUp: half a dB');
  await page.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'PageDown', code: 'PageDown', windowsVirtualKeyCode: 34}); await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'PageDown', code: 'PageDown', windowsVirtualKeyCode: 34});
  assert.equal((await state()).level, -6, 'PageDown: 3 dB');
  await page.key('Home'); assert.equal((await state()).level, 6, 'Home: +6');
  await page.key('End'); assert.equal((await state()).level, -60, 'End: off');
  assert.equal(await read(`${fader}.getAttribute('aria-valuetext')`), '-∞ dB');
  await page.key('0'); assert.equal((await state()).level, 0, '0: unity');
  const cap = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${fader}.querySelector('.cap').getBoundingClientRect())`);
  await drag(cap, 0, -30);
  const up = (await state()).level;
  assert.ok(up > 0 && up <= 6, 'dragging the cap up raises it (' + up + ')');
  await drag({x: cap.x, y: cap.y - 30 * 0}, 0, 0);
  const start = (await state()).level;
  const cap2 = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${fader}.querySelector('.cap').getBoundingClientRect())`);
  await drag(cap2, 0, 60, {key: 'Escape'});
  assert.equal((await state()).level, start, 'Esc during a drag puts it back');
  await page.mouse('mousePressed', cap2.x, cap2.y + 40, {clickCount: 1}); await page.mouse('mouseReleased', cap2.x, cap2.y + 40, {clickCount: 1});
  await page.mouse('mousePressed', cap2.x, cap2.y + 40, {clickCount: 2}); await page.mouse('mouseReleased', cap2.x, cap2.y + 40, {clickCount: 2});
  assert.equal((await state()).level, 0, 'a double-click is 0 dB');
  // Near 0 dB the detent holds it.
  await read(`__sheet.state.level = 0.3, __sheet.parts.fader.sync(), true`);
  const near = await read(`(() => { const r = ${fader}.querySelector('.cap').getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; })()`);
  await drag(near, 2, 0, {steps: 1});
  await page.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: near.x, y: near.y, deltaX: 12, deltaY: 0});
  await sleep(50);
  assert.equal((await state()).level, 0.3, 'horizontal movement and scrolling do not engage the detent');
  await drag(near, 0, 1, {steps: 1});
  assert.equal((await state()).level, 0, 'the detent snaps a level near 0 dB onto it');
  await page.send('Input.dispatchMouseEvent', {type: 'mouseWheel', x: near.x, y: near.y, deltaX: 0, deltaY: -20});
  await sleep(50); assert.ok((await state()).level > 0, 'the wheel moves it');
  const cc = await read(`import('/src/desktop/controller-map.js').then(({relativeLevel, relativeTicks}) => {
    const values = [0, 1, 2, 63, 64, 65, 67, 126, 127].map(relativeTicks);
    const moves = [0, -.1, -59.9, 5.9].map((db, i) => relativeLevel(db, [-1, 4, -4, 3][i]));
    return {values, moves};
  })`);
  assert.deepEqual(cc.values, [0,1,2,-1,0,1,3,-2,-1]);
  assert.deepEqual(cc.moves, [-.1,0,-60,6]);
  await read(`__sheet.state.level = 0, __sheet.parts.fader.sync(), true`);
  const flick = await read(`(() => {
    const el = ${fader}, cap = el.querySelector('.cap').getBoundingClientRect();
    const event = (type, dy) => el.dispatchEvent(new PointerEvent(type, {bubbles:true, pointerId:777,
      pointerType:'mouse', button:0, buttons:type==='pointerdown'?1:0,
      clientX:cap.left + cap.width / 2, clientY:cap.top + cap.height / 2 + dy}));
    event('pointerdown',0); event('pointerup',20);
    const released = __sheet.state.level;
    event('pointerdown',20); const beforeCancel = __sheet.state.level;
    event('pointercancel',40);
    return {released, beforeCancel, cancelled:__sheet.state.level};
  })()`);
  assert.ok(flick.released < 0, 'the final release can carry the entire gesture');
  assert.equal(flick.cancelled, flick.beforeCancel);
  ok('MIDI encoder travel across unity, quick flicks and cancelled fader gestures');
  ok('fader: vertical slider; Up/PageDown/Home/End/0; a cap drag; Esc during a drag puts it back; double-click 0 dB; the 0 dB detent; the wheel');

  // Trackpad increments smaller than the 0 dB detent must accumulate.
  await kf(Q('slider','Track 1 level')); await page.key('0');
  // Sent without waiting on each: a fader starts its sum again after 220 ms of quiet, longer than a busy machine can
  // take to answer one event.
  await Promise.all(Array.from({length:22}, () => page.send('Input.dispatchMouseEvent', {type:'mouseWheel',x:near.x,y:near.y,deltaX:0,deltaY:-1})));
  await sleep(110);
  assert.ok((await state()).level>0, 'slow trackpad movement can cross unity');
  // ---- Picker and Menu: aria-haspopup and aria-expanded, menuitemradio, keys choose, focus returns
  const pick = `__sheet.parts.picker.el`;
  assert.equal(await read(`${pick}.getAttribute('aria-haspopup')`), 'menu');
  await kf(`${pick}`); await page.key('ArrowDown');
  assert.equal(await read(`${pick}.getAttribute('aria-expanded')`), 'true', 'the opener says it is expanded');
  assert.equal(await read(`document.querySelector('.kit-pop [role=menu]').getAttribute('aria-label')`), 'Kit');
  assert.equal(await read(`document.querySelector('.kit-pop').matches(':popover-open')`), true, 'the Menu is in the top layer');
  assert.deepEqual(await read(`[...document.querySelectorAll('.kit-pop [role=menuitemradio]')].map(e => e.getAttribute('aria-checked'))`), ['true', 'false', 'false', 'false']);
  assert.equal(await active(), 'Basement', 'opened from the keyboard: the first item has focus');
  await page.key('ArrowDown'); await page.key('ArrowDown'); await enter();
  assert.equal((await state()).picker, 'tight', 'Down, Down, Enter chooses');
  assert.equal(await read(`document.querySelector('.kit-pop')`), null, 'and closes the Menu');
  assert.equal(await read(`document.activeElement.getAttribute('aria-label')`), 'Kit: Tight', 'focus is back on the picker, which shows the choice');
  assert.equal(await read(`document.activeElement.getAttribute('aria-expanded')`), 'false');
  // The ⋯ Menu: items, typeahead, Home/End, a disabled item skipped, Esc and Tab, a click outside, a click inside.
  const more = `__sheet.parts.menuKey`;
  await kf(`${more}`); await enter();
  assert.equal(await read(`${more}.classList.contains('lit')`), true, 'the opener lights while its Menu is open');
  assert.deepEqual(await read(`[...document.querySelectorAll('.kit-pop [role^=menuitem]')].map(e => e.getAttribute('role'))`),
    ['menuitem', 'menuitem', 'menuitem', 'menuitemradio', 'menuitemradio', 'menuitem', 'menuitem']);
  assert.equal(await read(`document.querySelectorAll('.kit-pop [role=separator]').length`), 2);
  assert.equal(await read(`document.activeElement.querySelector('.label').textContent`), 'Duplicate', 'the first item');
  await page.key('End'); assert.equal(await read(`document.activeElement.querySelector('.label').textContent`), 'Delete song', 'End: the last');
  await page.key('ArrowUp'); assert.equal(await read(`document.activeElement.querySelector('.label').textContent`), 'Follow playhead', 'Up skips the disabled item');
  await page.key('Home'); assert.equal(await read(`document.activeElement.querySelector('.label').textContent`), 'Duplicate', 'Home: the first');
  await page.key('s'); assert.equal(await read(`document.activeElement.querySelector('.label').textContent`), 'Show in Finder', 'typeahead: s');
  await page.key('s'); assert.equal(await read(`document.activeElement.querySelector('.label').textContent`), 'Snap to grid', 'typing s again finds the next');
  await sleep(700); await page.key('f'); await page.key('o');
  assert.equal(await read(`document.activeElement.querySelector('.label').textContent`), 'Follow playhead', 'typeahead: fo');
  assert.equal(await read(`[...document.querySelectorAll('.kit-pop [role=menuitem]')].find(e => e.textContent.startsWith('Export')).getAttribute('aria-disabled')`), 'true', 'the disabled item says so');
  await page.key('Escape');
  assert.equal(await read(`document.querySelector('.kit-pop')`), null, 'Esc closes the Menu');
  assert.equal(await read(`document.activeElement === ${more}`), true, 'focus back on the opener');
  assert.equal(await read(`${more}.getAttribute('aria-expanded') + ${more}.classList.contains('lit')`), 'falsefalse');
  await enter(); await page.key('Tab');
  assert.equal(await read(`document.querySelector('.kit-pop')`), null, 'Tab closes it');
  const mk = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${more}.getBoundingClientRect())`);
  await page.click(mk.x, mk.y);
  assert.equal(await read(`document.activeElement === document.querySelector('.kit-pop [role=menu]')`), true, 'opened by the pointer: the Menu has focus, no item');
  const geo = await read(`(() => { const o = ${more}.getBoundingClientRect(), m = document.querySelector('.kit-pop').getBoundingClientRect(); return [Math.round(m.right - o.right), Math.round(m.top - o.bottom)]; })()`);
  assert.deepEqual(geo, [0, 4], 'right edges flush, 4 px below');
  await page.click(40, 40);
  assert.equal(await read(`document.querySelectorAll('.kit-pop').length`), 0, 'a press outside closes it');
  await page.click(mk.x, mk.y);
  const item = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))([...document.querySelectorAll('.kit-pop [role=menuitem]')].find(e => e.textContent.startsWith('Rename')).getBoundingClientRect())`);
  await page.click(item.x, item.y);
  assert.equal((await read(`__sheet.log`)).at(-1).v, 'Rename', 'a click runs an item');
  await page.click(mk.x, mk.y);
  const dis = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))([...document.querySelectorAll('.kit-pop [role=menuitem]')].find(e => e.textContent.startsWith('Export')).getBoundingClientRect())`);
  await page.click(dis.x, dis.y);
  assert.notEqual((await read(`__sheet.log`)).at(-1).v, 'Export', 'a disabled item does nothing');
  await page.key('Escape');
  // The context menu: the same list at the pointer.
  const ct = await read(`(r => ({x: r.left + 20, y: r.top + 8}))(__sheet.parts.contextTarget.getBoundingClientRect())`);
  await page.send('Input.dispatchMouseEvent', {type: 'mousePressed', x: ct.x, y: ct.y, button: 'right', buttons: 2, clickCount: 1});
  await page.send('Input.dispatchMouseEvent', {type: 'mouseReleased', x: ct.x, y: ct.y, button: 'right', buttons: 0, clickCount: 1});
  await sleep(100);
  const at = await read(`(r => r && [Math.round(r.left), Math.round(r.top)])(document.querySelector('.kit-pop')?.getBoundingClientRect())`);
  assert.deepEqual(at, [Math.round(ct.x), Math.round(ct.y)], 'right-click opens the Menu at the pointer');
  await page.key('Escape');
  await kf(`__sheet.parts.contextTarget`);
  await page.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'F10', code: 'F10', windowsVirtualKeyCode: 121, modifiers: 8});
  await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: 'F10', code: 'F10', windowsVirtualKeyCode: 121, modifiers: 8});
  assert.equal(await read(`document.activeElement.getAttribute('role')`), 'menuitem', '⇧F10 opens it with the first item focused');
  await page.key('Escape');
  assert.equal(await read(`document.activeElement === __sheet.parts.contextTarget`), true, 'and Esc gives focus back');
  ok('picker and Menu: haspopup/expanded, menuitemradio checked; arrows, Home/End, typeahead, Enter, Esc, Tab, outside press, click; disabled items skipped; context menu by pointer and ⇧F10');

  // ---- Field, rows, the shell
  await kf(`__sheet.parts.field.input`);
  for (const k of 'rain') await page.key(k);
  assert.equal((await state()).field, 'rain', 'the field takes text');
  await page.key('Escape'); assert.equal((await state()).field, '', 'Esc clears it');
  assert.equal(await read(`__sheet.parts.field.input.getAttribute('aria-label')`), 'Search songs');
  const songs = `${Q('list', 'Songs')}`;
  assert.equal(await read(`${songs}.querySelectorAll('[role=listitem]').length`), 4);
  assert.equal(await read(`${songs}.querySelector('[aria-pressed=true] .name').textContent`), 'After the rain');
  await kf(`${songs}.querySelector('button.main')`);
  await page.key('ArrowDown'); await page.key(' ');
  assert.equal((await state()).row, 'blue', 'Down and Space choose the next row');
  assert.equal(await read(`${songs}.querySelector('[aria-pressed=true] .name').textContent`), 'Blue hour');
  const shell = `__sheet.parts.shell.root`;
  assert.equal(await read(`${shell}.getAttribute('role') + ':' + document.getElementById(${shell}.getAttribute('aria-labelledby')).textContent`), 'region:Settings');
  assert.equal(await read(`${shell}.querySelector('.foot')`), null, 'the display took the foot\'s place');
  assert.deepEqual(await read(`[...${shell}.children].map(c => c.className.split(' ')[0])`), ['head', 'body', 'display-row'], 'head, body, then the display at the foot');
  assert.deepEqual(await read(`(d => [d.hasGraphic, d.el.dataset.zone, d.el.getBoundingClientRect().height])(__sheet.parts.shell.display)`), [false, 'none', 52], 'no graphic: the one-line display');
  assert.deepEqual(await read(`(d => [d.getAttribute('role'), d.getAttribute('aria-live')])(${shell}.querySelector('[data-kit=display]'))`), ['status', 'polite']);
  await kf(`${Q('radio', 'Audio')}`); await page.key('ArrowRight');
  assert.equal((await state()).page, 'midi', 'the page selector');
  assert.equal(await read(`${shell}.querySelector('[role=status]').textContent`), 'settings pages MIDI. Page midi', 'the focused page selector names itself, setStatus is the hint');
  await read(`document.activeElement.blur(), true`);
  assert.equal(await read(`__sheet.parts.shell.display.text`), 'output MacBook Pro speakers, rate 48 kHz, buffer 256, Page midi', 'released: the rest parts and the hint');
  for (const name of ['Pop out', 'Close']) { const b = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${shell}.querySelector('.head [aria-label="${name}"]').getBoundingClientRect())`); await page.click(b.x, b.y); }
  assert.deepEqual((await read(`__sheet.log`)).slice(-2).map(l => l.what), ['popOut', 'close']);
  ok('field, rows (list, aria-pressed, Up/Down), the shell (region, page selector, its display as the status, pop out, close)');

  // ---- Screens: the panel's display at rest, touched by a control (hover, keyboard focus, a drag) and released
  const disp = `__sheet.parts.shell.display`;
  const lit = sel => read(`(c => { const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data; let n = 0, right = 0;
    for (let i = 3; i < d.length; i += 4) if (d[i] > 96) { n++; right = Math.max(right, ((i - 3) / 4) % c.width); } return {n, right, width: c.width}; })(${sel})`);
  const restDots = await lit(`${disp}.el.querySelector('canvas')`);
  assert.ok(restDots.n > 200, 'the display prints its rest parts (' + restDots.n + ' full-ink dot pixels; a 2 px dot peaks at half alpha at 1x)');
  const trim = `[...${shell}.querySelectorAll('[role=spinbutton]')].find(e => e.getAttribute('aria-label') === 'Latency trim')`;
  const tb = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${trim}.getBoundingClientRect())`);
  await page.mouse('mouseMoved', tb.x, tb.y); await sleep(50);
  assert.equal(await read(`${disp}.text`), 'latency trim 0 ms. drag or type', 'hovering a control names it, its value and its hint');
  assert.notDeepEqual(await lit(`${disp}.el.querySelector('canvas')`), restDots, 'and the dots change with it');
  await drag(tb, 0, -20);
  assert.equal((await state()).trim, 5, 'a drag on it');
  assert.equal(await read(`${disp}.text`), 'latency trim 5 ms. drag or type', 'the display follows the value while it turns');
  await page.mouse('mouseMoved', 30, 30); await sleep(50);
  assert.equal(await read(`${disp}.text`), 'latency trim 5 ms. drag or type', 'the pointer leaves, but the drag left it focused: it stays named');
  await read(`document.activeElement.blur(), true`);
  assert.equal(await read(`${disp}.text`), 'output MacBook Pro speakers, rate 48 kHz, buffer 256, Page midi', 'neither pointer nor focus: released');
  await page.mouse('mouseMoved', tb.x, tb.y); await page.mouse('mouseMoved', 30, 30); await sleep(50);
  assert.equal(await read(`${disp}.text`).then(t => t.startsWith('output')), true, 'a pointer passing over and away releases it');
  await kf(`[...${shell}.querySelectorAll('[data-kit=picker]')][0]`);
  assert.equal(await read(`${disp}.text`), 'output device MacBook Pro speakers. Page midi', 'keyboard focus names the control too');
  await kf(`[...${shell}.querySelectorAll('[data-kit=key]')].find(b => b.textContent === 'Test sound')`);
  assert.equal(await read(`${disp}.text`), 'test sound. plays a short chord', 'a key names itself with its hint');
  await read(`document.activeElement.blur(), true`);
  assert.equal(await read(`${disp}.text`).then(t => t.startsWith('output')), true, 'blur releases it');
  // Never wrapped or shrunk: a hint too long for the screen ends before its edge; any character prints.
  await read(`${disp}.touch({label: 'Track 1 high', value: '+1.5', unit: 'dB', hint: 'double-click resets it to zero, and this hint goes on far longer than any screen could hold'}), true`);
  const long = await lit(`${disp}.el.querySelector('canvas')`);
  assert.ok(long.right < long.width - 8, 'a hint too long is cut before the screen\'s edge (' + long.right + ' of ' + long.width + ')');
  assert.equal(await read(`${disp}.el.getBoundingClientRect().height`), 52, 'and the display keeps its height');
  await read(`${disp}.touch({label: 'Snow ☃ ⌘', value: 'Ünïcødé ☃'}), true`);
  await read(`${disp}.release(), true`);
  ok('the panel\'s display: rest parts, a control named on hover, keyboard focus and a drag (its value following), released on leave and blur; too long is cut, never wrapped; any character prints');

  // ---- The screen Menu: the same keys and roles; the pointed row an inverse plate of the on ink, its dots in the pair
  await kf(`__sheet.parts.menuKey`); await enter();
  assert.equal(await read(`document.querySelector('.kit-pop [role=menu]').classList.contains('menu-screen')`), true, 'the Menu is a screen by default');
  assert.deepEqual(await read(`[...document.querySelectorAll('.kit-pop [role^=menuitem]')].map(e => e.textContent)`),
    ['Duplicate', 'Rename…', 'Show in Finder', 'Snap to grid', 'Follow playhead', 'Export audio…', 'Delete song'], 'each row keeps its words as text');
  await page.key('ArrowDown');
  const pointed = await read(`(r => { const c = r.querySelector('canvas'), d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data; let best = 0, at = 0;
    for (let i = 0; i < d.length; i += 4) if (d[i + 3] > best) { best = d[i + 3]; at = i; } return {bg: getComputedStyle(r).backgroundColor, dot: [d[at], d[at + 1], d[at + 2]]}; })(document.activeElement)`);
  const onInk = await inkOf('sunny', 'on'), onPair = await pairOf(onInk);
  assert.equal(pointed.bg, rgb(onInk), 'the pointed row is a plate of the on ink');
  const pairRgb = [1, 3, 5].map(i => parseInt(onPair.slice(i, i + 2), 16));
  assert.ok(pointed.dot.every((v, i) => Math.abs(v - pairRgb[i]) <= 3), `its dots in the pair (${pointed.dot} vs ${pairRgb})`);
  await page.key('Escape');
  // The picker's screen form: one button, its value a readout in a window, its words text.
  await read(`__sheet.parts.screenPicker.sync(), true`);   // its owner's value changed through the other picker
  assert.equal(await read(`__sheet.parts.screenPicker.el.querySelector('.picker-win [data-kit=readout]').textContent`), 'Tight');
  assert.equal(await read(`__sheet.parts.screenPicker.el.getAttribute('aria-label')`), 'Kit: Tight');
  assert.equal(await read(`__sheet.parts.screenPicker.el.querySelectorAll('button, [tabindex]').length`), 0, 'one control, not two');
  ok('screen Menu: words kept as text, the pointed row an on-ink plate with pair dots; the picker\'s screen form');

  // ---- A Menu lets ⌘ chords through; a picker sizes itself; a selector's curated ink and pair; keys
  // as wide as their labels; the scroller's thumbs and whole-line end; selections never gold.
  const extra = await read(`(async () => {
    const K = await import('/src/ui/kit.js'), out = {};
    const box = K.h('div', 'kit'); K.dealKit(box); box.style.cssText = 'position:fixed;left:20px;top:20px;width:520px;z-index:99;background:#0d0d0c;padding:8px';
    document.body.append(box);
    // A Menu: ⌘Z reaches the page; a bare letter (typeahead) does not.
    const seen = []; const spy = e => seen.push((e.metaKey ? 'cmd+' : '') + e.key); document.addEventListener('keydown', spy);
    const opener = K.key('Open'); box.append(opener);
    K.openMenu(opener, [{label: 'One', run() {}}, {label: 'Two', run() {}}], {label: 'Spy menu', keyboard: true});
    const row = document.activeElement;
    row.dispatchEvent(new KeyboardEvent('keydown', {key: 'z', metaKey: true, bubbles: true, cancelable: true}));
    row.dispatchEvent(new KeyboardEvent('keydown', {key: 't', bubbles: true, cancelable: true}));
    document.removeEventListener('keydown', spy);
    out.menuChords = seen; document.activeElement.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}));
    // A picker without a width: as wide as its longest option, compact too; the longest prints whole.
    let fillNow = 16; const fill = K.picker({label: 'Auto fill', compact: true, options: [{value: 0, label: 'Off'}, {value: 16, label: 'Every 16 bars'}], value: () => fillNow, choose: v => { fillNow = v; }});
    box.append(fill.el); out.pickerText = fill.el.querySelector('[data-kit=readout]').textContent; out.pickerW = fill.el.offsetWidth;
    const wide = K.picker({label: 'Wide', options: [{value: 0, label: 'Every 16 bars'}], value: () => 0, choose() {}}); box.append(wide.el);
    out.pickerWide = wide.el.querySelector('[data-kit=readout]').textContent;
    // A selector: curated pair on a chosen key, a printed (print: false) key, in-place setOptions keeps focus.
    let v = 1; const ops = [{value: 0, label: 'A', ink: '#3e9b41', pair: '#e6edf2'}, {value: 1, label: 'Drums', ink: '#8fc7e8', pair: '#17206b', print: false}, {value: 2, label: 'Electric piano'}];
    const sel = K.selector({label: 'Inked', options: ops, value: () => v, choose: n => { v = n; }, compact: true}); box.append(sel.el);
    const keys = [...sel.el.querySelectorAll('[role=radio]')];
    await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    out.chosenColour = getComputedStyle(keys[1]).color; out.printedColour = getComputedStyle(keys[0]).color;
    v = 0; sel.sync(); await new Promise(r => setTimeout(r, 400)); out.unprinted = getComputedStyle(keys[1]).color;
    out.widths = keys.map(k => k.offsetWidth);
    keys[2].focus(); sel.setOptions(ops.map(o => ({...o, label: o.value === 2 ? 'Organ' : o.label})));
    out.keptFocus = document.activeElement === keys[2] && keys[2].textContent === 'Organ';
    const fillSel = K.selector({label: 'Filled', options: ops.map(o => ({value: o.value, label: o.label})), value: () => 0, choose() {}, fill: true}); box.append(fillSel.el);
    out.fillWidths = [...fillSel.el.querySelectorAll('[role=radio]')].map(k => k.offsetWidth);
    // A scroller of 30 px lines, 4 px apart, in 200 px: the view ends 3 px under the last whole line; the thumb shows.
    const sc = K.scroller({lines: '.ln'}); sc.el.style.cssText = 'height:200px;width:200px'; box.append(sc.el);
    for (let i = 0; i < 12; i++) { const l = K.h('div', 'ln'); l.style.cssText = 'height:30px;margin-bottom:4px;background:#1c1c1b'; sc.body.append(l); }
    sc.fit(); out.view = sc.body.clientHeight; out.thumb = !sc.el.querySelector('.thumb.v').hidden;
    // Selections never gold: every deal.
    const {NoteDeal} = await import('/src/ui/note-deal.js');
    out.deals = NoteDeal.DEALS.map(d => { const e = K.h('div'); K.dealKit(e, NoteDeal.deal(d.id)); return [d.id, e.style.getPropertyValue('--deal-on'), NoteDeal.deal(d.id).ink('on')]; });
    out.avoid = K.SELECTIONS_AVOID_GOLD;
    box.remove(); return out; })()`);
  assert.deepEqual(extra.menuChords, ['cmd+z'], 'a ⌘ chord in a Menu reaches the page; its typeahead letters stay in the Menu');
  assert.equal(extra.pickerText, 'Every 16 bars', 'a compact picker without a width prints its longest option whole (' + extra.pickerW + ' px)');
  assert.equal(extra.pickerWide, 'Every 16 bars', 'and so does a full-size one');
  assert.equal(extra.chosenColour, rgb('#17206b'), 'a chosen key with a curated pair prints in that pair');
  assert.equal(extra.printedColour, rgb('#3e9b41'), 'an inked key prints its label in its ink');
  assert.notEqual(extra.unprinted, rgb('#8fc7e8'), 'print: false keeps the label printed, not inked, until chosen');
  assert.ok(extra.widths[0] < extra.widths[1] && extra.widths[1] < extra.widths[2], 'keys are as wide as their labels: ' + J(extra.widths));
  assert.ok(new Set(extra.fillWidths).size === 1, 'fill shares the row equally: ' + J(extra.fillWidths));
  assert.ok(extra.keptFocus, 'setOptions with the same values relabels in place and keeps focus');
  assert.equal(extra.view, 5 * 34 - 4 + 3, 'the scroller\'s view ends 3 px under the fifth whole line');
  assert.ok(extra.thumb, 'and its thumb shows');
  assert.equal(extra.avoid, true);
  for (const [id, on, own] of extra.deals) {
    assert.notEqual(on.toLowerCase(), '#e8a33d', id + ': the panel selection ink is never gold');
    if (own.toLowerCase() !== '#e8a33d') assert.equal(on.toLowerCase(), own.toLowerCase(), id + ': a deal whose on ink is not gold keeps it');
  }
  assert.deepEqual(extra.deals.filter(d => d[2].toLowerCase() === '#e8a33d').map(d => [d[0], d[1].toLowerCase()]), [['gold', '#8fc7e8'], ['night', '#8fc7e8']], 'gold and night select in skyblue');
  ok('Menu ⌘ chords reach the page; pickers size to their options; curated pairs and printed keys; keys as wide as their labels; the scroller ends on a whole line; selections never gold in any of ' + extra.deals.length + ' deals');

  // ---- Reduced motion: the plate does not glide
  await page.send('Emulation.setEmulatedMedia', {features: [{name: 'prefers-reduced-motion', value: 'reduce'}]});
  assert.equal(await read(`getComputedStyle(${group}.querySelector('.plate')).transitionDuration.split(',').every(d => parseFloat(d) === 0)`), true, 'under reduced motion the plate does not glide');
  await page.send('Emulation.setEmulatedMedia', {features: []});
  ok('reduced motion: no glide');

  // ---- columns(), path(), keycap(), and the shell letting go of a touched control that goes (in a scratch kit root).
  const scratch = await read(`import('/src/ui/kit.js').then(async kit => {
    const out = {};
    const root = kit.dealKit(kit.h('div', 'kit')); root.style.cssText = 'position:fixed;left:0;top:0;width:700px;z-index:99999'; document.body.append(root);
    const frame = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    // columns(): side by side when there is room for two of min, stacked when not; a hidden page shown is no loop.
    const page = kit.h('div', null); page.hidden = true; root.append(page);
    const box = kit.columns(kit.section('One', kit.key('A')), kit.section('Two', kit.key('B')), {min: 260}); page.append(box);
    await frame(); page.hidden = false; await frame();
    out.wide = kit.columnsSideBySide(box);
    root.style.width = '500px'; await frame(); out.narrow = kit.columnsSideBySide(box);
    const box2 = kit.columns(kit.section('C'), kit.section('D'), {min: 120}); page.append(box2); await frame(); out.otherMin = kit.columnsSideBySide(box2);
    // path(): its line held while empty.
    const p = kit.path(''); root.append(p.el); await frame(); out.pathEmpty = p.el.getBoundingClientRect().height;
    p.set('~/Library/Application Support/NOTE/songs'); await frame(); out.pathFull = p.el.getBoundingClientRect().height;
    // keycap(): a printed legend on a key face, never a control.
    const cap = kit.keycap('⌘R'); root.append(cap);
    out.cap = {tag: cap.tagName, kit: cap.dataset.kit, text: cap.textContent, tab: cap.tabIndex, inButton: !!cap.closest('button'), face: getComputedStyle(cap).backgroundColor !== 'rgba(0, 0, 0, 0)'};
    // The shell: a touched control hidden, or removed, or its page turned, is let go.
    const sh = kit.shell({title: 'Scratch', pages: {options: [{value: 'a', label: 'A'}, {value: 'b', label: 'B'}], value: () => 'a', choose() {}}, display: [{label: 'rest', value: 'here'}]});
    root.append(sh.root); sh.root.style.height = '400px';
    const k1 = kit.key('Touch me'), wrap = kit.h('div', null, k1); sh.body.append(wrap); await frame();
    const touch = k => k.dispatchEvent(new PointerEvent('pointerenter'));
    touch(k1); out.touched = sh.display.text;
    wrap.hidden = true; await frame(); out.hidden = sh.display.text;
    wrap.hidden = false; touch(k1); k1.remove(); await frame(); out.removed = sh.display.text;
    const k2 = kit.key('Again'); sh.body.append(k2); await frame(); touch(k2); sh.syncPages(); out.paged = sh.display.text;
    root.remove();
    return out;
  })`);
  assert.deepEqual([scratch.wide, scratch.narrow, scratch.otherMin], [true, false, true], 'columns(): side by side at 700, stacked at 500, its own min: ' + J(scratch));
  assert.deepEqual([scratch.pathEmpty, scratch.pathFull], [18, 18], 'path() holds its line while empty');
  assert.deepEqual(scratch.cap, {tag: 'KBD', kit: 'keycap', text: '⌘R', tab: -1, inButton: false, face: true}, 'keycap(): a printed legend on a key face');
  assert.equal(scratch.touched.startsWith('touch me'), true, 'the display names the touched key: ' + scratch.touched);
  assert.deepEqual([scratch.hidden, scratch.removed, scratch.paged], ['rest here', 'rest here', 'rest here'], 'hidden, removed, or its page turned: the display lets it go');
  ok('columns() by container query (a hidden page shown is no loop), path() holds its line, keycap(), the shell lets a gone control go');

  const sunny = await checkInks('sunny');
  await photograph('sunny', H1);

  // ======================================================================== deal 2
  const H2 = await boot('pink');
  const pink = await checkInks('pink');
  assert.notEqual(pink.on, sunny.on, 'the two deals light in different inks');
  await photograph('pink', H2);

  // ======================================================================== a pop-out wears the main window's deal
  assert.equal(await read(`localStorage.getItem('note.panel-deal.v1')`), 'pink', 'the main window writes its deal');
  // The floating window's page, with no ?deal=: this tab's last deal is pink, so a deal of its own would never be pink.
  await page.goto(page.url('panel.html?desktop=1&panel=drums&test&mute=1'));
  const pinned = await page.waitFor(`import('/src/ui/note-deal.js').then(m => m.NoteDeal.current.id)`, {what: 'the panel window\'s deal'});
  assert.equal(pinned, 'pink', 'the floating window wears the main window\'s deal');
  ok('panel.html pins the main window\'s deal (note.panel-deal.v1)');

  assert.deepEqual(errors, [], 'no page errors');
  console.log('kit: all checks passed');
} catch (error) {
  if (errors.length) error.message += '\npage errors:\n  ' + errors.join('\n  ');
  throw error;
} finally { close(); }
