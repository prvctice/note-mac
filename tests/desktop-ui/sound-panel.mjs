// The Sound panel (src/ui/panels/sound-panel.ts) on the real desktop page and the fake
// desktop host, then on the website (no host): muted headless Chrome, its own $TMPDIR profile, no window, no sound.
//   - Its door: the rail's Sound (the Display's sound part) docks it, focus on the chosen instrument's row; again, it
//     closes and its view is parked. It has the pop-out key (its window: pop-windows.mjs).
//   - The instrument: the stock suite as rows, the armed track's lit; a row chooses it (the engine is asked, the
//     Display's sound and the store follow, the controls' title names it); Up/Down move between the rows.
//   - Each instrument shows its own controls: the pad and its three knobs by their real names (the generic Release,
//     Tone and Reverb absent); a library instrument without a pad shows the square and Release, Tone, Reverb; one
//     not playing yet is offered but cannot be chosen, its row saying why.
//   - The knobs: a drag, the arrow keys, a typed value (in the readout's own units); the engine follows.
//   - The pad: a pointer drag moves both axes (the engine follows; the display reads both); arrows nudge it.
//   - Mute: the latch in the head mutes and unmutes the engine and lights; the display says so.
//   - The display: at rest `sound` and the instrument, then the knobs by name; a touched control names itself.
//   - Kept across a reload: the panel docked and the instrument (the website: its level and registration too).
//   - Narrow: the columns stack, a long list scrolls inside its column (the list-before-graphic rule is tested at several page sizes), nothing is wider than the panel.
//   - The website: its built-ins; the organ shows its Organ, Chorus and Rotary selectors, which reach the settings;
//     typed values in percent, seconds and milliseconds (each voice's own release curve); Escape cancels; nonsense is
//     refused; values clamp; at 390 the panel covers the frame and the list scrolls.
//   node tests/desktop-ui/sound-panel.mjs        (needs the TypeScript build)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow, suiteLibrary} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const ok = text => console.log('ok', text);
const J = JSON.stringify;
let page, close, launched;
const errors = [];
async function browser(width = 1440, height = 900) {
  close?.();
  launched = await launch({root: ROOT, width, height}); ({page, close} = launched);
  page.on(m => {
    if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
    if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
  });
}
const read = expression => page.eval(expression);
const shows = () => read(`__vizi.sidePanel.shows('sound')`);
const status = () => read(`document.getElementById('side-panel-status').textContent`);
const settle = () => sleep(450);
const untouched = async () => { await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1300, 200); await sleep(250); };
const center = sel => read(`(r => r && r.width ? {x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height, l: r.left, t: r.top} : null)(document.querySelector(${J(sel)})?.getBoundingClientRect())`);
const row = name => `#instrument-buttons button[aria-label=${J(name)}]`;
const rows = () => read(`[...document.querySelectorAll('#instrument-buttons .kit-row > button.main')].map(b => [b.getAttribute('aria-label'), b.getAttribute('aria-pressed'), b.disabled])`);
// The list scrolls in its column: a row is brought into its view first, as a player scrolls to it.
const choose = async name => {
  const family = await read(`document.querySelector(${J(row(name))})?.closest('.family-group')?.querySelector('[aria-expanded=false]')?.dataset.family`);
  if (family) { await page.clickOn(`#instrument-buttons [data-family="${family}"]`); await settle(); }
  await read(`document.querySelector(${J(row(name))})?.scrollIntoView({block: 'nearest'}), true`);
  await sleep(100);
  const b = await center(row(name)); assert.ok(b, 'the row ' + name + ' shows');
  await page.click(b.x, b.y); await settle();
};
const knob = label => `#side-panel .panel-row:not([hidden]) [role=slider][aria-label=${J(label)}]`;
// The knobs that show, by their names, with what they print.
const knobs = () => read(`[...document.querySelectorAll('#side-panel .sound-dials > .panel-row:not([hidden]) [role=slider]')].map(k => k.getAttribute('aria-label') + ' ' + k.getAttribute('aria-valuetext'))`);
const enter = async () => { for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', {type, key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, ...(type === 'keyDown' ? {text: '\r', unmodifiedText: '\r'} : {})}); };
const typeInto = async text => { for (const k of text) await page.send('Input.dispatchKeyEvent', {type: 'keyDown', key: k, text: k, unmodifiedText: k}), await page.send('Input.dispatchKeyEvent', {type: 'keyUp', key: k}); };
// Type a value into a knob: Return on the focused knob opens its field.
async function typeValue(label, text, finish = 'Enter') {
  await read(`document.body.classList.add('keyboard-navigation'), document.querySelector(${J(knob(label))}).focus(), true`);
  await enter(); await sleep(100);
  assert.equal(await read(`document.activeElement.classList.contains('kit-entry') && document.activeElement.getAttribute('aria-label')`), label + ' value', 'Return types a value into ' + label);
  await read(`document.activeElement.select(), true`);
  await typeInto(text);
  if (finish === 'Enter') await enter(); else await page.key(finish);
  await settle();
}

try {
  // ---- The first opening after launch stands where later ones do, its family's drawing in view: the layout settles
  // around the reveal, and it once stayed scrolled past the drawing.
  await browser(1440, 868);
  {
    const first = await installFakeDesktop(page);
    await first.boot(); await sleep(1200);
    await read(`__vizi.sidePanel.show('sound'), true`); await sleep(1500);
    assert.equal(await read(`(() => { const a = [...document.querySelectorAll('#side-panel .family-art')].find(a => a.offsetHeight), s = a.closest('.scroll').getBoundingClientRect(), r = a.getBoundingClientRect(); return r.top >= s.top - 1 && r.bottom <= s.bottom + 1; })()`), true, 'the first opening shows the family\'s drawing');
    ok('the first opening after launch shows the chosen family\'s drawing and its row');
  }

  // ======================================================================== desktop, on the fake host
  await browser();
  const fake = await installFakeDesktop(page);
  await fake.boot({query: 'deal=sunny', mute: false}); await sleep(1200);
  await page.clickOn('#kb-collapse'); await sleep(500);

  // ---- The door.
  assert.equal(await shows(), null);
  assert.equal(await read(`document.getElementById('instrument-buttons').closest('#panel-park') !== null && document.getElementById('mute-buttons').closest('#panel-park') !== null`), true, 'the view and Mute wait parked');
  assert.equal(await read(`document.getElementById('panel-audio-page-0')`), null, 'the old Sound card is gone');
  await page.clickOn('#audio-toggle'); await settle();
  assert.equal(await shows(), 'docked', 'the rail\'s Sound docks the Sound panel');
  assert.equal(await read(`document.getElementById('instrument-buttons').closest('#side-panel') !== null`), true, 'its view moved into the panel');
  assert.equal(await read(`!!document.getElementById('mute-buttons').closest('#side-panel .kit-shell > .head')`), true, 'Mute in the head');
  assert.deepEqual(await read(`[document.getElementById('audio-toggle').getAttribute('aria-expanded'), document.getElementById('audio-toggle').getAttribute('aria-controls')]`), ['true', 'side-panel']);
  assert.equal(await read(`document.getElementById('side-panel-pop-out').hidden`), false, 'Sound pops out (its window: pop-windows.mjs)');
  assert.equal(await read(`document.getElementById('panel-audio')`), null, 'no older card: it is gone');
  assert.equal(await read(`document.activeElement === document.querySelector('#instrument-buttons .kit-row.lit > button.main')`), true, 'focus on the chosen instrument\'s row');
  await page.clickOn('#audio-toggle'); await settle();
  assert.equal(await shows(), null, 'again: it closes');
  await page.waitFor(`document.getElementById('instrument-buttons').closest('#panel-park') !== null && document.getElementById('mute-buttons').closest('#panel-park') !== null`, {what: 'its view parked again'});
  await page.clickOn('#audio-toggle'); await settle();
  ok('the door: Sound docks it, focus on the chosen row, again closes it; it parks; the pop-out key');

  // ---- The instrument: the suite, the armed track's lit; a row chooses.
  const suite = ['Studio Piano', 'Piano', 'Organ', 'Phase 77', 'Electric piano', 'Reed 71', 'Clav',
    'Analog synth', 'Star Saw', 'Parlor Poly', 'Waves', 'Strings', 'Bass', 'Pocket Bass', 'Bells'];
  assert.deepEqual([...suite].sort(), suiteLibrary().map(i => i.name).sort(), 'all stock instruments');
  assert.deepEqual(await read(`[...document.querySelectorAll('#instrument-buttons .family-name')].map(h => h.dataset.family)`),
    ['Pianos', 'Electric', 'Synth', 'Strings', 'Percussion']);
  const artwork = async (target, name) => {
    const geometry = await target.eval(`(() => {
      const art = document.querySelector('#instrument-buttons .family-choices:not([hidden]) > .family-art');
      if (!art) return null;
      const a = art.getBoundingClientRect(), rail = art.closest('.family-rail').getBoundingClientRect();
      const heading = art.parentElement.previousElementSibling.getBoundingClientRect(), first = art.nextElementSibling.getBoundingClientRect();
      return {label: art.dataset.label, height: a.height, offset: a.x + a.width / 2 - rail.x - rail.width / 2,
        between: a.top >= heading.bottom - 1 && a.bottom <= first.top + 1};
    })()`);
    assert.equal(geometry?.label, name);
    assert.ok(geometry.between && geometry.height >= 42 && geometry.height <= 50, 'compact drawing between heading and names: ' + J(geometry));
    assert.ok(Math.abs(geometry.offset - 21) <= 1, 'centered over the choices, excluding the ruler');
  };
  await artwork(page, 'Studio Piano');
  // The ruler: every name on a mark (6px apart), the chosen one's dot centred on the ruler's edge and on its line.
  const ruler = await read(`(() => {
    const rail = document.querySelector('#instrument-buttons .family-rail'), box = rail.getBoundingClientRect(), dot = rail.querySelector('.kit-row.lit .lamp');
    const mid = e => { const r = e.getBoundingClientRect(); return r.top + r.height / 2; }, d = dot.getBoundingClientRect();
    return {off: [...rail.querySelectorAll('.family-name, .kit-row > .main')].filter(e => e.offsetHeight && (mid(e) - box.top - 2) % 6).map(e => e.textContent.trim()),
      across: d.left + d.width / 2 - box.left - 20.5, down: mid(dot) - mid(dot.parentElement) - .5};
  })()`);
  assert.deepEqual(ruler, {off: [], across: 0, down: 0}, 'names on the marks, the dot on the edge');
  const pianos = '#instrument-buttons [data-family=Pianos]';
  const expanded = () => read(`document.querySelector(${J(pianos)}).getAttribute('aria-expanded')`);
  const y = (await center(pianos)).y;
  await page.clickOn(pianos); await settle();
  assert.equal(await expanded(), 'false', 'clicking the open heading collapses it');
  assert.equal(await center('#instrument-buttons .family-art'), null, 'the drawing collapses with its rows');
  assert.equal((await center(pianos)).y, y, 'the heading stays under the pointer');
  assert.equal(await center(row('Studio Piano')), null, 'the current instrument can stay hidden');
  await page.key('Enter'); await settle();
  assert.equal(await expanded(), 'true', 'Enter opens the family');
  await page.key('ArrowLeft'); await settle();
  assert.equal(await expanded(), 'false', 'Left closes the family');
  await page.key('ArrowRight'); await settle();
  assert.equal(await read(`document.activeElement.getAttribute('aria-label')`), 'Studio Piano', 'Right enters the family');
  assert.deepEqual((await rows()).filter(([, lit]) => lit === 'true').map(([n]) => n), ['Studio Piano']);
  assert.deepEqual(await read(`[1, 2, 3].map(i => document.getElementById('set-k' + i + '-val').textContent)`), ['26%', '59%', '34%']);
  await choose('Electric piano');
  await artwork(page, 'Electric piano');
  let list = await rows();
  assert.deepEqual(list.map(([n]) => n), suite, 'the stock suite, in its order');
  assert.deepEqual(list.filter(([, p]) => p === 'true').map(([n]) => n), ['Electric piano'], 'the armed track\'s instrument is lit');
  await untouched();
  assert.match(await status(), /^sound Electric piano, tone \d+%, pedal \d+%, amp \d+%, level (?:Off|\u2212?\d+(?:\.\d)? dB)$/, 'the rest readout: sound and the instrument, then its knobs by name');
  await choose('Organ');
  assert.equal((await fake.messages('instrument')).at(-1)?.id, 'note-organ', 'the engine is asked for the Organ');
  await page.waitFor(`__vizi.readout.sound === 'Organ'`, {what: 'the Display\'s sound'});
  assert.deepEqual((await rows()).filter(([, p]) => p === 'true').map(([n]) => n), ['Organ'], 'its row lights');
  assert.equal(await read(`document.querySelector('#side-panel .instrument-editor .space-subtitle').textContent`), 'Organ', 'the controls are titled with its name');
  await untouched();
  assert.match(await status(), /^sound Organ, percussion \d+%, drive \d+%, room \d+%/, 'the display names it');
  // Up and Down between the rows.
  await read(`document.body.classList.add('keyboard-navigation'), document.querySelector(${J(row('Organ'))}).focus(), true`);
  await page.key('ArrowDown'); await sleep(100);
  assert.equal(await read(`document.activeElement.dataset.family`), 'Electric', 'Down from Organ moves to the next family');
  await page.key('ArrowUp'); await page.key('ArrowUp'); await sleep(100);
  assert.equal(await read(`document.activeElement.getAttribute('aria-label')`), 'Piano', 'Up to the one before');
  ok('the suite as rows, the chosen one lit; a row asks the engine, and the Display, the title and the display follow; Up/Down move');

  // ---- Each instrument's own controls.
  const own = {'Studio Piano': ['Hammer', 'Pedal', 'Wood'], Piano: ['Hammer', 'Pedal', 'Tape'], 'Electric piano': ['Tone', 'Pedal', 'Amp'], Organ: ['Percussion', 'Drive', 'Room'], Clav: ['Wah', 'Mute', 'Room'], Bells: ['Mallet', 'Decay', 'Space'], Waves: ['Swell', 'Drift', 'Space', 'Glide'],
    'Reed 71': ['Ring', 'Pedal', 'Amp'], 'Pocket Bass': ['Pickup', 'Body', 'Drive'], 'Parlor Poly': ['Motion', 'Resonance', 'Drive', 'Glide']};
  for (const [name, labels] of Object.entries(own)) {
    await choose(name);
    assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .sound-dials > .panel-row:not([hidden]) [role=slider]')].map(k => k.getAttribute('aria-label'))`), [...labels, 'Level'], name + ': its own knobs by name, then Level');
    assert.equal(await read(`document.getElementById('sound-pad').hidden`), false, name + ': its pad');
    assert.equal(await read(`document.getElementById('sound-square').hidden`), true, name + ': no square');
    assert.deepEqual(await read(`['organ-registration-row', 'organ-chorus-row', 'rotary-row'].filter(id => !document.getElementById(id).hidden)`), [], name + ': no organ or rotary selectors');
    assert.ok((await knobs()).every(k => / \S+$/.test(k)), name + ': each knob prints its value');
  }
  // A library instrument of the player's own, without a pad: the square and Release, Tone, Reverb; one not playing yet
  // is offered, says why and cannot be chosen.
  const porch = {id: 'porch-pluck', name: 'Porch pluck', description: 'A plucked guitar captured on the porch, with its room.', words: ['plucked'], family: 'sampled', status: 'ready', playing: true,
    errors: [], warnings: [], generation: 1, zones: 2, bytes: 0, loadSeconds: 0.1, bundled: false, controls: [], origin: 'recording'};
  const loading = {...porch, id: 'attic-harp', name: 'Attic harp', status: 'loading', playing: false, origin: 'import'};
  const built = {...porch, id: 'glass-choir', name: 'Glass choir', origin: 'builder'};
  await fake.set({library: {revision: 2, instruments: [...suiteLibrary(), built, porch, loading]}}); await settle();
  list = await rows();
  assert.deepEqual(list.map(([n]) => n), [...suite, 'Porch pluck', 'Attic harp', 'Glass choir'], 'the library\'s own after the suite, Builder\'s last');
  // The folders: System (the suite), Custom (a recording's and an import's), Builder (origin builder).
  const FOLDERS = `[...document.querySelectorAll('#instrument-buttons .sound-folder')].map(b => [b.dataset.folder, b.querySelector('.count').textContent, b.getAttribute('aria-expanded'), b.classList.contains('holds')])`;
  assert.deepEqual(await read(FOLDERS), [['system', String(suite.length), 'true', false], ['custom', '2', 'true', false], ['builder', '1', 'true', false]], 'three folders with their counts, open');
  assert.deepEqual(await read(`[...document.querySelectorAll('#instrument-buttons .sound-folder-group[data-folder=custom] .kit-row > button.main')].map(b => b.getAttribute('aria-label'))`), ['Porch pluck', 'Attic harp'], 'the library\'s own in Custom');
  assert.deepEqual(await read(`[[...document.querySelectorAll('.sound-folder-group[data-folder=builder] .kit-row > button.main')].map(b => b.getAttribute('aria-label')), !!document.querySelector('.sound-folder-group[data-folder=builder] .sound-folder-empty'), !!document.querySelector('.sound-folder-group[data-folder=builder] .sound-setup')]`),
    [['Glass choir'], false, true], 'a builder instrument in Builder (no empty line), and Set up…');
  // Set up… while no assistant is set up; Edit… once one is (a Connect done, or note-mcp's Last used), live: the
  // window coming back to the front reads it again. Either way it opens Settings at Assistant.
  const SETUP = `document.querySelector('.sound-folder-group[data-folder=builder] .sound-setup .kit-label').textContent`;
  assert.equal(await read(SETUP), 'Set up…', 'no assistant set up: Set up…');
  await fake.set({settings: {assistant: {claudeCode: 'connected', claudeApp: 'none', found: true, lastUsed: null, changes: [], fail: null}}});
  await read(`dispatchEvent(new Event('focus')), true`); await settle();
  assert.equal(await read(SETUP), 'Edit…', 'Claude Code connected: Edit…');
  await fake.set({settings: {assistant: {claudeCode: 'none', claudeApp: 'none', found: true, lastUsed: {client: 'Claude', at: Date.now() - 60000}, changes: [], fail: null}}});
  await read(`dispatchEvent(new Event('focus')), true`); await settle();
  assert.equal(await read(SETUP), 'Edit…', 'an assistant has used it: Edit…');
  await fake.set({settings: {assistant: {claudeCode: 'none', claudeApp: 'none', found: true, lastUsed: null, changes: [], fail: null}}});
  await read(`dispatchEvent(new Event('focus')), true`); await settle();
  assert.equal(await read(SETUP), 'Set up…', 'disconnected and never used: Set up… again');
  // Custom's New instrument…: no one-item Menu; it asks the native side for the file chooser at once (no path from the page).
  assert.equal(await read(`document.querySelector('.sound-folder-group[data-folder=custom] .sound-folder-head .sound-add')?.textContent.trim()`), 'New instrument…', 'New instrument… in Custom\'s header');
  await read(`document.querySelector('.sound-folder-group[data-folder=custom] .sound-add').click(), true`); await settle();
  assert.equal((await fake.state()).make.opened, 1, 'New instrument… opens the chooser (desktop_make fromRecording)');
  assert.equal(await read(`document.querySelector('.kit-pop [role=menu]')`), null, 'and no Menu');
  // Closed: kept; the header of a closed folder over the chosen instrument lights its lamp; Left/Right and Enter on a header.
  await read(`document.querySelector('.sound-folder[data-folder=system]').click(), true`); await settle();
  assert.deepEqual((await read(FOLDERS))[0], ['system', String(suite.length), 'false', true], 'System closed over the chosen Organ: its lamp lit');
  assert.equal(await read(`localStorage.getItem('note.sound-folders.v1')`), '{"system":true}', 'kept');
  const focusHead = sel => read(`document.body.classList.add('keyboard-navigation'), document.querySelector(${J(sel)}).focus(), true`);
  await focusHead('.sound-folder[data-folder=system]'); await page.key('ArrowRight'); await settle();
  assert.equal((await read(FOLDERS))[0][2], 'true', 'Right opens a header');
  await page.key('ArrowLeft'); await settle();
  assert.equal((await read(FOLDERS))[0][2], 'false', 'Left closes it');
  await page.key('ArrowDown');
  assert.equal(await read(`document.activeElement.dataset.folder || document.activeElement.getAttribute('aria-label')`), 'custom', 'Down travels from a closed header to the next header');
  await page.key('ArrowDown');
  assert.equal(await read(`document.activeElement.getAttribute('aria-label')`), 'Porch pluck', 'then into its rows');
  await page.key('Enter'); await settle();
  await focusHead('.sound-folder[data-folder=system]'); await page.key('Enter'); await settle();
  assert.equal((await read(FOLDERS))[0][2], 'true', 'Enter toggles a header');
  assert.equal(await read(`document.getElementById('sound-devices')`), null, 'no Audio & MIDI key on the desktop (its devices are in Settings)');
  ok('folders: System, Custom, Builder by origin with counts; New instrument… opens the chooser; open or closed kept; a closed header over the chosen instrument lit; Left, Right, Enter, Up and Down');
  assert.deepEqual(list.find(([n]) => n === 'Attic harp').slice(2), [true], 'one not playing yet cannot be chosen');
  assert.equal(await read(`document.querySelector(${J(row('Attic harp'))}).querySelector('.meta')?.textContent`), 'Loading', 'its row says why');
  await choose('Porch pluck');
  assert.deepEqual(await read(`[document.getElementById('sound-pad').hidden, document.getElementById('sound-square').hidden]`), [true, false], 'no pad of its own: the square');
  assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .sound-dials > .panel-row:not([hidden]) [role=slider]')].map(k => k.getAttribute('aria-label'))`), ['Release', 'Tone', 'Reverb', 'Level'], 'and Release, Tone, Reverb');
  await fake.set({library: {revision: 3, instruments: suiteLibrary()}});
  await settle();
  assert.equal(await read(`document.getElementById('sound-presets').hidden`), true, 'a capture without player controls has no preset slots');
  assert.equal(await read(`document.querySelector('.sound-folder-group[data-folder=custom] .sound-folder-empty')?.textContent`), 'Drop a NOTE instrument or recording here', 'Custom\'s empty line');
  await choose('Electric piano');
  ok('each instrument shows its own knobs by name and its pad; a library instrument the square and Release, Tone, Reverb; one loading is not offered');

  // ---- The knobs: drag, keys, typed values; the engine follows.
  const k1 = () => read(`+document.getElementById('set-k1').value`);
  const controls = async () => (await fake.messages('soundFields')).filter(m => m.action.kind === 'controls').map(m => m.action.values);
  const tone = await center(knob('Tone'));
  const v0 = await k1();
  await page.mouse('mouseMoved', tone.x, tone.y); await page.mouse('mousePressed', tone.x, tone.y);
  for (let i = 1; i <= 8; i++) await page.mouse('mouseMoved', tone.x, tone.y - i * 4, {held: true});
  assert.match(await status(), /^tone \d+%/, 'a turning knob names itself in the display');
  await page.mouse('mouseReleased', tone.x, tone.y - 32); await settle();
  assert.ok(Math.abs(await k1() - Math.min(1, v0 + 32 / 160)) < .011, 'a drag up 32 px turns it a fifth (' + v0 + ' → ' + await k1() + ')');
  await page.waitFor(`__fakeDesktop.messages('soundFields').some(m => m.action.kind === 'controls' && Math.abs(m.action.values.k1 - ${await k1()}) < 1e-9)`, {what: 'the engine told'});
  await read(`document.body.classList.add('keyboard-navigation'), document.querySelector(${J(knob('Tone'))}).focus(), true`);
  const v1 = await k1();
  await page.key('ArrowDown'); await page.key('ArrowDown'); await settle();
  assert.ok(Math.abs(await k1() - (v1 - .01)) < 1e-6, 'two arrow steps of 0.005 (' + v1 + ' → ' + await k1() + ')');
  await typeValue('Tone', '25');
  assert.ok(Math.abs(await k1() - .25) < 1e-6, 'a typed 25 is 25% (' + await k1() + ')');
  assert.equal(await read(`document.getElementById('set-k1-val').textContent`), '25%');
  assert.equal(await read(`document.querySelector(${J(knob('Tone'))}).getAttribute('aria-valuetext')`), '25%', 'the knob prints its readout');
  // The Pedal (the Electric piano's damper felts, in place of its Tremolo speed) reads in percent.
  await typeValue('Pedal', '40');
  assert.equal(await read(`document.getElementById('set-k2-val').textContent`), '40%', 'a typed 40 is 40% of Pedal');
  assert.ok((await controls()).some(v => v.k2 != null), 'the engine told');
  // A knob with its own units: the Strings' Section reads in players (1 to 4).
  await choose('Strings');
  await typeValue('Section', '3');
  assert.match(await read(`document.getElementById('set-k2-val').textContent`), /^3\.0 +players$/, 'a typed 3 is 3 players on its own scale');
  assert.ok((await controls()).filter(v => v.k2 != null).length >= 2, 'the engine told');
  // Every synth has Glide, and in the same place: the last knob before Level. No other instrument shows one.
  const shownKnobs = () => read(`[...document.querySelectorAll('.sound-dials > .panel-row')].filter(r => r.offsetHeight).map(r => r.querySelector('label').textContent)`);
  for (const name of ['Analog synth', 'Star Saw', 'Parlor Poly', 'Waves']) {
    await choose(name);
    assert.deepEqual((await shownKnobs()).slice(-2), ['Glide', 'Level'], name);
    assert.equal((await shownKnobs()).length, name === 'Analog synth' ? 4 : 5, name);
    const own = name === 'Analog synth' ? 'k2' : 'glide';
    assert.equal(await read(`+document.getElementById('set-${own}').value`), 0, name + ' plays chords until Glide is turned up');
    await typeValue('Glide', '40');
    assert.equal((await controls()).at(-1)?.[own], .4, name + ' tells the engine');
    assert.deepEqual(await read(`(() => { const d = document.querySelector('.sound-dials'), v = document.querySelector('.sound-view'); return [v.dataset.layout, d.scrollWidth <= d.clientWidth + 1, new Set([...d.children].filter(r => r.offsetHeight).map(r => r.offsetTop)).size]; })()`), ['under', true, 1], name + ': its knobs stand in one row');
  }
  await choose('Electric piano');
  assert.deepEqual(await shownKnobs(), ['Tone', 'Pedal', 'Amp', 'Level']);
  const listeningGain = await read(`__vizi.store.get().settings.volume`);
  await typeValue('Level', '-12');
  assert.equal(await read(`__vizi.mixer.get('track0').level`), -12);
  assert.equal(await read(`document.getElementById('set-volume-val').textContent`), '−12 dB');
  await typeValue('Level', '-30', 'Escape');
  assert.equal(await read(`__vizi.mixer.get('track0').level`), -12, 'Escape cancels a typed value');
  assert.equal(await read(`__vizi.store.get().settings.volume`), listeningGain);
  ok('the knobs turn by drag, keys and typed values in their own units; the engine and the display follow');

  await choose('Piano');
  await typeValue('Pedal', '55%');
  await typeValue('Tape', '89%');
  assert.equal(await read(`+document.getElementById('set-k3').value`), .89);
  await read(`document.querySelector(${J(knob('Tape'))}).dispatchEvent(new MouseEvent('dblclick', {bubbles:true}))`);
  await settle();
  assert.equal(await read(`+document.getElementById('set-k3').value`), .4);
  assert.equal(await read(`+document.getElementById('set-k2').value`), .55);
  assert.equal(await read(`__vizi.mixer.get('track0').level`), -12);
  assert.equal(await read(`__vizi.store.get().settings.volume`), listeningGain);
  await choose('Electric piano');
  // ---- The pad: a drag moves both axes; arrows nudge; the display reads both.
  const pad = await center('#sound-pad-surface');
  const at = (x, y) => [pad.l + x * pad.w, pad.t + (1 - y) * pad.h];
  let [px, py] = at(.2, .3);
  await page.mouse('mouseMoved', px, py); await page.mouse('mousePressed', px, py);
  // A held move names its button (as a real drag's do): without it Chrome lets the pad's pointer capture go.
  for (let i = 1; i <= 6; i++) await page.mouse('mouseMoved', ...at(.2 + i * .1, .3 + i * .08), {held: true, button: 'left'});
  assert.match(await status(), /^pad bite 80% · tremolo 78%/, 'held, the display reads both axes: ' + await status());
  await page.mouse('mouseReleased', ...at(.8, .78)); await settle();
  const last = (await controls()).filter(v => v.pad_x != null).at(-1);
  assert.ok(Math.abs(last.pad_x - .8) < .02 && Math.abs(last.pad_y - .78) < .02, 'the engine follows the drag: ' + J(last));
  assert.equal(await read(`document.querySelector('#sound-pad .sound-pad-point').style.left`), '80%', 'the point stays where the drag ended');
  const point = await center('#sound-pad .sound-pad-point');
  const beforePress = (await controls()).length;
  await page.mouse('mousePressed', point.l + point.w / 2 + 4, point.t + point.h / 2);
  await page.mouse('mouseReleased', point.l + point.w / 2 + 4, point.t + point.h / 2); await settle();
  assert.equal((await controls()).length, beforePress, 'grabbing the dot off-centre sends no edit');
  await read(`document.getElementById('sound-pad-surface').focus(), true`);
  await page.key('ArrowLeft'); await settle();
  assert.ok(Math.abs((await controls()).filter(v => v.pad_x != null).at(-1).pad_x - .78) < 1e-6, 'Left nudges across');
  assert.deepEqual(await read(`(s => [s.querySelector('.is-left').textContent, s.querySelector('.is-right').textContent, s.querySelector('.is-bottom').textContent, s.querySelector('.is-top').textContent])(document.getElementById('sound-pad'))`),
    ['Mellow', 'Bite', 'Dry', 'Tremolo'], 'the axes named at its edges');
  // Flat: no gradient, glow or canvas on the pad.
  assert.deepEqual(await read(`(s => [s.querySelector('canvas'), getComputedStyle(s).backgroundImage, getComputedStyle(s).boxShadow, getComputedStyle(s.querySelector('.sound-pad-point')).boxShadow])(document.getElementById('sound-pad-surface'))`),
    [null, 'none', 'none', 'none'], 'the pad is flat');
  await sleep(300);
  {
    // The list-before-graphic rule (kit.ts, data-want): the list takes the room
    // first, always. Its column runs the body's full height (to the display row, whatever the pad and knobs beside it
    // take); the display is one line unless the whole list shows and room is left, which the graphic grows into; where
    // the whole list cannot show even over a one-line display, the display stays one line and the list scrolls in all
    // the rest with its More cue. Never a tall graphic over a cut list, never a cut list beside or over an empty band.
    // Tested as the rule, not as a count of instruments: each page measures whether the whole list fits at a one-line
    // display (the list's rows plus what the page spends besides its column, against the body with a one-line display).
    // On the real pages (the keys shown), the stock suite, docked with the Tracks band closed and open, and in its
    // own window (720 x 760).
    const FOOT_LINE = 52, FOOT_CAP = 256;
    const MEASURE = `(() => {
      const d = document.querySelector('#side-panel .kit-display'), row = d.parentElement, v = document.querySelector('.sound-view'), body = document.getElementById('side-panel-body'),
        box = document.querySelector('.sound-list-col > .kit-scroller'), sc = box.querySelector(':scope > .scroll'), inst = document.getElementById('instrument-buttons'),
        cue = box.querySelector(':scope > .kit-more'), own = document.querySelector('.sound-own');
      const cs = getComputedStyle(sc), graphic = d.dataset.graphic || '', whole = v.clientHeight - box.clientHeight + inst.offsetHeight + parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom);
      const room = body.clientHeight + (graphic ? d.offsetHeight - ${FOOT_LINE} : 0);
      const view = sc.getBoundingClientRect(), lines = [...inst.querySelectorAll('.kit-row, .family-name, .family-art, .sound-folder-head, .sound-folder-empty')].map(e => e.getBoundingClientRect()).filter(r => r.height && r.top >= view.top - 1 && r.bottom <= view.bottom + 1);
      const cueShown = !!cue && !cue.hidden, rowTop = row.getBoundingClientRect().top;
      const listEnd = Math.max(lines.length ? Math.max(...lines.map(r => r.bottom)) : view.top, cueShown ? cue.getBoundingClientRect().bottom : 0);
      return {graphic, displayH: d.offsetHeight, fits: whole <= room + 1, whole: Math.round(whole), room, listScrolls: sc.scrollHeight > sc.clientHeight + 1, cueShown,
        rows: inst.querySelectorAll('.kit-row').length, gap: Math.round(rowTop - listEnd), band: Math.round(rowTop - Math.max(listEnd, own.getBoundingClientRect().bottom)), short: !!document.querySelector('#side-panel .kit-shell.short')};
    })()`;
    const judge = (r, why) => {
      console.log('·', why, J(r));
      assert.equal(r.rows, suite.length, why + ': the whole suite is listed (' + r.rows + ' rows)');
      if (r.fits) {
        assert.equal(r.listScrolls, false, why + ': the whole list fits at a one-line display, so the list is whole: ' + J(r));
        assert.equal(r.cueShown, false, why + ': a whole list has no More cue: ' + J(r));
        // The graphic takes only what the whole list leaves.
        if (r.graphic) assert.ok(r.displayH - FOOT_LINE <= r.room - r.whole + 1, why + ': the graphic takes only what the whole list leaves: ' + J(r));
      } else {
        assert.equal(r.listScrolls, true, why + ': the whole list does not fit, so it scrolls in its column: ' + J(r));
        assert.equal(r.cueShown, true, why + ': a scrolling list says there is more: ' + J(r));
        assert.equal(r.graphic, '', why + ': a list that scrolls has a one-line display under it, no graphic: ' + J(r));
        assert.equal(r.displayH, FOOT_LINE, why + ': the display is one line: ' + J(r));
        // The list runs down to the display row: no gap under its last row or its cue, no empty band under the columns.
        assert.ok(r.gap < 24, why + ': the list (its last row or its cue) ends within 24 px of the display row: ' + J(r));
        assert.ok(r.band <= 40, why + ': no empty band over 40 px under the pad and knobs while the list is cut: ' + J(r));
      }
      // The graphic takes the space left by the open family up to the kit display cap.
      if (r.graphic) { assert.equal(r.listScrolls, false, why + ': the graphic shows only when the list is whole: ' + J(r)); assert.ok(r.gap < 24 + Math.max(0, r.room - r.whole + FOOT_LINE - FOOT_CAP), why + ': the graphic took the room under the whole list up to the cap: ' + J(r)); }
    };
    const bandOpen = async open => {
      for (let i = 0; i < 3 && await read(`document.body.classList.contains('tracks-open')`) !== open; i++) { await page.clickOn('#tracks-toggle'); await sleep(900); }
      assert.equal(await read(`document.body.classList.contains('tracks-open')`), open, 'the band ' + (open ? 'open' : 'closed'));
    };
    await page.clickOn('#kb-restore'); await sleep(600);
    const seen = [];
    for (const [width, height, band, why] of [
      [1440, 900, false, 'the 1440 x 900 window\'s page, band closed'],
      [1440, 900, true, 'the 1440 x 900 window\'s page, band open'],
      [1280, 800, true, 'the 1280 x 800 window\'s page, band open'],
      [1728, 1117, false, 'the 1728 x 1117 window\'s page, band closed'],
      [1440, 1300, false, 'a 1440-wide page 1300 high, band closed'],
      [1440, 1600, false, 'room for the entire suite and the level graphic']]) {
      await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false}); await sleep(900);
      await bandOpen(band); await sleep(900);
      const r = await read(MEASURE); seen.push({why, fits: r.fits, graphic: !!r.graphic});
      judge(r, why);
    }
    // Its own window, at the native first size.
    await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(600);
    await page.clickOn('#side-panel-pop-out');
    await page.waitFor(`__vizi.sidePanel.shows('sound') === 'floating'`, {what: 'Sound floating'});
    {
      const w = await openPanelWindow(launched, 'sound', {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .kit-shell')`);
      await sleep(1500);
      const r = await w.eval(MEASURE); seen.push({why: 'its window', fits: r.fits, graphic: !!r.graphic});
      judge(r, 'its own window at 720 x 760');
      await w.clickOn('#side-panel-put-back');
      await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked'`, {what: 'Sound docked again after Put back'});
      w.close();
    }
    assert.ok(seen.some(x => x.fits) && seen.some(x => !x.fits) && seen.some(x => x.graphic), 'every branch of the rule was exercised: ' + J(seen));
    await bandOpen(false);
    await page.clickOn('#kb-collapse'); await sleep(500);
    await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 1300, deviceScaleFactor: 1, mobile: false}); await sleep(1500);
    // The family list fits here with room for the history over the display.
    const compact = await read(MEASURE);
    judge(compact, '1300 high, keys collapsed');
    assert.ok(compact.fits && compact.graphic, 'the family list leaves room for the history');
    await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 1440, deviceScaleFactor: 1, mobile: false}); await sleep(1500);
    judge(await read(MEASURE), '1440 high, keys collapsed');
    // The screen: the level over the last four seconds across its whole width (no pad square: the pad shows its own dot).
    const scr = await read(`(d => ({graphic: d.dataset.graphic || '', zone: d.dataset.zone || ''}))(document.querySelector('#side-panel .kit-display'))`);
    const m = /^level samples [1-9]\d* last \S+ width (\d+)$/.exec(scr.graphic);
    assert.ok(m, 'the screen: the level over the last seconds, no pad: ' + J(scr));
    assert.equal(Number(m[1]), Math.floor(Number(scr.zone.split('x')[0]) / 2), 'the history runs the whole width of the screen: ' + J(scr));
    await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(600);
  }
  ok('the pad: a drag moves both axes (the display reads both), Left nudges, the axes named at its edges, flat; the screen\'s level runs its whole width');

  // ---- Mute.
  const monitor = async () => (await fake.messages('monitor')).at(-1)?.enabled;
  await page.clickOn('#mute-buttons button');
  await page.waitFor(`document.querySelector('#mute-buttons button').getAttribute('aria-pressed') === 'true' && document.querySelector('#mute-buttons button').classList.contains('lit')`, {what: 'Mute lit'});
  assert.equal(await monitor(), false, 'Mute stops the engine\'s sound');
  await untouched();
  assert.match(await status(), /, mute on/, 'the display says so');
  await page.clickOn('#mute-buttons button');
  await page.waitFor(`document.querySelector('#mute-buttons button').getAttribute('aria-pressed') === 'false'`, {what: 'Mute off'});
  assert.equal(await monitor(), true, 'and again brings it back');
  assert.equal(await read(`document.querySelector('#mute-buttons button').textContent.trim()`), 'Mute', 'the latch keeps its noun');
  ok('Mute in the head: the engine is muted and unmuted, the latch lights, the display says so');

  // ---- Kept across a reload.
  await choose('Bells');
  await artwork(page, 'Bells');
  assert.equal(await read(`document.querySelector('#family-sound-Percussion button.main').dataset.value`), 'note-bells');
  assert.equal(await read(`document.querySelectorAll('#family-sound-Percussion button.main').length`), 1);
  await fake.boot({query: 'deal=sunny', mute: false}); await sleep(1200);
  assert.equal(await shows(), 'docked', 'Sound is docked again after the reload');
  assert.deepEqual((await rows()).filter(([, p]) => p === 'true').map(([n]) => n), ['Bells'], 'the instrument kept');
  ok('kept across a reload: docked, the instrument (the desktop keeps the fader in its mix; the website keeps it, below)');

  // ---- Narrow: stacked; the list whole, the body its one scroller.
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(600);
  assert.equal(await read(`document.querySelector('.sound-view').classList.contains('two')`), true, 'wide: two columns');
  assert.equal(await read(`(l => l.getBoundingClientRect().left < document.getElementById('sound-pad').getBoundingClientRect().left && Math.abs(l.getBoundingClientRect().top - document.getElementById('sound-pad').getBoundingClientRect().top) < 2)(document.getElementById('instrument-buttons'))`), true, 'the list beside its controls');
  await page.send('Emulation.setDeviceMetricsOverride', {width: 900, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(900);
  assert.equal(await read(`document.querySelector('.sound-view').classList.contains('two')`), false, 'narrow: stacked');
  assert.equal(await read(`(p => p.scrollWidth <= p.clientWidth + 1)(document.getElementById('side-panel-body'))`), true, 'nothing wider than the panel');
  const many = Array.from({length: 14}, (_, i) => ({...porch, id: 'own-' + i, name: 'Own sound ' + (i + 1)}));
  await fake.set({library: {revision: 4, instruments: [...suiteLibrary(), ...many]}}); await settle(); await sleep(300);
  // Stacked, the list is whole and the body is the one scroller (no list scrolling inside a body that
  // also scrolls), its cue saying there is more.
  const box = await read(`(s => { const b = document.getElementById('side-panel-body'); return {list: getComputedStyle(s).overflowY, body: b.scrollHeight > b.clientHeight + 1,
    cue: !document.querySelector('#side-panel .kit-shell > .body > .kit-more').hidden}; })(document.querySelector('.sound-list-col .kit-scroller > .scroll'))`);
  assert.deepEqual(box, {list: 'visible', body: true, cue: true}, 'stacked: a long list is whole, the body scrolls with its cue: ' + J(box));
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false}); await sleep(600);
  const two = await read(`(s => ({h: s.clientHeight, sh: s.scrollHeight, panel: document.getElementById('side-panel-body').scrollHeight <= document.getElementById('side-panel-body').clientHeight + 1}))(document.querySelector('.sound-list-col .kit-scroller > .scroll'))`);
  assert.ok(two.sh > two.h && two.panel, 'wide, the list scrolls in its column and the panel does not grow: ' + J(two));
  await fake.set({library: {revision: 5, instruments: suiteLibrary()}});
  ok('narrow: stacked, nothing wider than the panel, the list whole in the one scroller; wide, a long list scrolls inside its column, the panel never grows');
  assert.deepEqual(errors, [], 'no page errors on the desktop page');

  // ======================================================================== the website
  await browser();
  await page.goto(page.url('index.html?test&mute=1&scene=cloud&welcome=0'));
  await page.waitFor(`!!window.__vizi?.sidePanel && window.__vizi.inputReady && document.getElementById('audio-toggle')?.getClientRects().length`, {what: 'the website', timeout: 30000});
  await sleep(1000);
  await page.clickOn('#audio-toggle'); await settle();
  assert.equal(await shows(), 'docked', 'the website docks Sound from its door');
  assert.equal(await read(`document.getElementById('side-panel-pop-out')`), null, 'no pop out on the website');
  list = await rows();
  assert.deepEqual(await read(`[document.querySelectorAll('#instrument-buttons .sound-folder').length, !!document.getElementById('sound-devices')]`), [0, true], 'the website: a plain list, no folders; its Audio & MIDI key');
  assert.deepEqual(list.map(([n]) => n), await read(`__vizi.instruments ? __vizi.instruments.map(i => i.name) : [...document.querySelectorAll('#instrument-buttons button')].map(b => b.getAttribute('aria-label'))`));
  assert.ok(list.length >= 6, 'the built-ins');
  await page.clickOn(row('Organ')); await settle();
  assert.equal(await read(`__vizi.store.get().settings.instrument`), 'organ');
  assert.deepEqual(await read(`['organ-registration-row', 'organ-chorus-row', 'rotary-row'].filter(id => !document.getElementById(id).hidden)`), ['organ-registration-row', 'organ-chorus-row', 'rotary-row'], 'the organ shows its Organ, Chorus and Rotary');
  const radio = (group, name) => `[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label=${J(group)}] [role=radio]')].find(b => b.textContent.trim() === ${J(name)})`;
  for (const [group, name, key, value] of [['Organ', 'Gospel', 'organRegistration', 'gospel'], ['Chorus', 'Wide', 'organChorus', 'wide'], ['Rotary', 'Fast', 'rotary', 'fast']]) {
    const b = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${radio(group, name)}.getBoundingClientRect())`);
    await page.click(b.x, b.y); await settle();
    assert.equal(await read(`__vizi.store.get().settings.${key}`), value, group + ' ' + name);
    assert.equal(await read(`${radio(group, name)}.getAttribute('aria-checked')`), 'true');
  }
  assert.equal(await read(`document.getElementById('sound-pad').hidden && document.getElementById('sound-square').hidden`), true, 'no pad and no square on the website');
  // Typed values.
  await typeValue('Reverb', '42%'); assert.ok(Math.abs(await read(`+document.getElementById('set-reverb').value`) - .42) < .001, 'percent entry is percent, not the raw 0–1');
  await typeValue('Level', '-6');
  assert.equal(await read(`+document.getElementById('set-volume').value`), -6);
  assert.equal(await read(`__vizi.mixer.get('track0').level`), -6);
  await typeValue('Tone', '100%'); assert.equal(await read(`+document.getElementById('set-brightness').value`), 8500, 'Tone keeps its calibrated percentage');
  await typeValue('Reverb', '99%', 'Escape'); assert.ok(Math.abs(await read(`+document.getElementById('set-reverb').value`) - .42) < .001, 'Escape cancels');
  await typeValue('Reverb', 'nonsense'); assert.ok(Math.abs(await read(`+document.getElementById('set-reverb').value`) - .42) < .001, 'nonsense never reaches the sound');
  await typeValue('Level', '300%'); assert.equal(await read(`+document.getElementById('set-volume').value`), 6, 'values clamp to the range');
  let calibrated = 0;
  for (const [voice, shown, raw] of [['rhodes', '445ms', 700], ['lofi', '400ms', 900], ['waves', '1.2s', 1200]]) {
    const name = await read(`document.querySelector('#instrument-buttons button[data-value=${J(voice)}]')?.getAttribute('aria-label')`);
    if (!name) continue;   // a voice the website no longer lists
    calibrated++;
    await page.clickOn(`#instrument-buttons button[data-value=${J(voice)}]`); await settle();
    await typeValue('Release', shown);
    assert.equal(await read(`+document.getElementById('set-release').value`), raw, 'release calibration for ' + voice);
  }
  assert.ok(calibrated >= 2, 'at least two voices\' release curves checked (' + calibrated + ')');
  ok('the website: its built-ins; the organ\'s selectors reach the settings; typed values in their units, Escape, nonsense, clamping, each voice\'s release');
  // Kept across a reload: docked, the instrument, the level, the organ's registration.
  const kept = () => read(`(s => [s.instrument, __vizi.mixer.get('track0').level, s.organRegistration])(__vizi.store.get().settings)`);
  const before = await kept();
  await page.reload();
  await page.waitFor(`!!window.__vizi?.sidePanel && window.__vizi.inputReady`, {what: 'the website again', timeout: 30000}); await sleep(1200);
  assert.equal(await shows(), 'docked', 'Sound is docked again after the reload');
  assert.deepEqual(await kept(), before, 'the instrument, the level and the registration kept');
  assert.equal((await rows()).filter(([, p]) => p === 'true').length, 1, 'one row lit');
  ok('the website keeps Sound docked, the instrument, the level and the registration across a reload');
  // A small phone: the panel covers the frame; stacked, the list is whole and the body is the one scroller.
  await page.send('Emulation.setDeviceMetricsOverride', {width: 390, height: 700, deviceScaleFactor: 2, mobile: true}); await sleep(900);
  assert.equal(await read(`document.body.classList.contains('side-cover')`), true, 'at 390 the panel covers the frame');
  const phone = await read(`(s => { const b = document.getElementById('side-panel-body'); return {list: getComputedStyle(s).overflowY, body: b.scrollHeight > b.clientHeight + 1, wide: b.scrollWidth <= b.clientWidth + 1}; })(document.querySelector('.sound-list-col .kit-scroller > .scroll'))`);
  assert.deepEqual(phone, {list: 'visible', body: true, wide: true}, 'the list whole, the body the one scroller, nothing wider than the panel: ' + J(phone));
  ok('a phone: the panel covers the frame, the list whole in the body, its one scroller');
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS sound panel: the door, the instrument rows, each instrument\'s own controls, knobs, pad, Mute, the display, a reload, narrow, the website');
} catch (error) {
  if (errors.length) error.message += '\npage errors:\n  ' + errors.join('\n  ');
  throw error;
} finally { close?.(); }
