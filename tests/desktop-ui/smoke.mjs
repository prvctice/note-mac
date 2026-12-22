// The desktop UI, headless: the real index.html with the desktop entry on the fake desktop host
// (tests/lib/fake-desktop.mjs), muted headless Chrome with its own $TMPDIR profile. No app window, no sound.
// It walks the same states as scripts/desktop-ui-shots.mjs (runDesktopStates) and asserts each one's aria states,
// plus what the UI sent the native side.
//
//   npm run test:ui -- smoke        (or: node tests/desktop-ui/smoke.mjs [--verbose])
//
// Needs a build (npm run build). Not npm run test:app, which launches the packaged app.
import assert from 'node:assert/strict';
import {ENGINE_TRACK_COUNT} from '../../src/platform/protocol.generated.js';
import {STATES, runDesktopStates, withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {suiteLibrary} from '../lib/fake-desktop.mjs';
import {cloneEntries, cloneFaults} from '../lib/chrome-profile.mjs';

const verbose = process.argv.includes('--verbose');
const J = JSON.stringify;

// The harness leaves no code-sign clone of Chrome behind (tests/lib/chrome-profile.mjs): judged by this test's own
// launch, not by the clone folder, which every Chrome on the Mac shares (another's may come and go meanwhile). The
// launched Chrome's command line, read by its pid, turns the clone off, and the profile found no clone of its own.
let launch = null;
await withDesktopPage(async ({page, fake, errors, warnings, launched}) => {
  launch = launched.chrome();
  const read = expression => page.eval(expression);
  const attr = (sel, name) => read(`document.querySelector(${J(sel)})?.getAttribute(${J(name)}) ?? null`);
  const head = t => `.tracks-head[data-track="${t}"]`;
  const status = () => read(`document.querySelector('.tracks-status')?.textContent ?? ''`);
  const visible = sel => read(`(e => !!e && !e.hidden && !!(e.getBoundingClientRect().width && e.getBoundingClientRect().height))(document.querySelector(${J(sel)}))`);
  const seen = [];
  const checks = {
    async 'desktop-rest'() {
      // The desktop entry, not the website's: the native bridge, ● records the tracks itself (no record menu), the
      // stock suite in the Sound panel, audio-track controls built, and no Web Audio graph in the page.
      assert.ok(await read(`!!window.NoteDesktop && !!window.__TAURI__`), 'desktop bridge on the fake host');
      assert.equal(await attr('#display-record', 'aria-controls'), null, '● records tracks directly on desktop (no record menu)');
      assert.equal(await read(`document.getElementById('instrument-buttons').classList.contains('is-suite')`), true, 'the stock suite replaces the built-ins');
      assert.equal(await read(`document.querySelectorAll('.tracks-arm').length`), ENGINE_TRACK_COUNT, 'Arm is built for every track a song can use (hidden on MIDI tracks and on tracks the song does not use)');
      assert.equal(await read(`window.__audioContexts`), 0, 'the desktop page builds no AudioContext');
      // The stock suite's ids are its own instruments, not the website catalog's fallback.
      assert.equal(await read(`window.__vizi.readout.sound`), 'Studio Piano', 'the readout names the suite instrument');
      assert.deepEqual(warnings.filter(w => /unknown instrument/.test(w)), [], 'no unknown-instrument warning');
      assert.equal(await attr('#tracks-toggle', 'aria-expanded'), 'false');
      assert.equal(await read(`document.getElementById('tracks-band').inert`), true, 'the closed band is inert');
      assert.equal(await attr('#display-record', 'aria-label'), 'Record'); assert.equal(await attr('#display-record', 'aria-pressed'), 'false');
      assert.equal(await attr('#display-play', 'aria-label'), 'Play'); assert.equal(await attr('#display-play', 'aria-disabled'), 'true', 'nothing to play yet');
      assert.equal(await attr('#sound-toggle', 'aria-pressed'), 'true', 'sound on, as the app opens');
      const sent = await fake.messages();
      for (const type of ['ensure', 'initialize']) assert.ok(sent.some(m => m.type === type), 'the page sent ' + type);
    },
    async 'tracks-open'() {
      assert.equal(await attr('#tracks-toggle', 'aria-expanded'), 'true');
      assert.equal(await read(`document.getElementById('tracks-band').inert`), false);
      // A header for each available track. A new song shows one track and the Add track key.
      assert.equal(await read(`document.querySelectorAll('.tracks-head').length`), ENGINE_TRACK_COUNT);
      assert.equal(await read(`[...document.querySelectorAll('.tracks-head')].filter(h => !h.hidden).length`), 1, 'a new song shows one track');
      assert.equal(await read(`!!document.querySelector('#tracks-band .tracks-add:not([hidden])')`), true, 'the Add track key');
      assert.equal(await attr(head(0) + ' .tracks-name', 'aria-pressed'), 'true', 'Track 1 is the record target');
      assert.equal(await attr(head(1), 'hidden'), '', 'Track 2 is not shown');
      assert.equal(await attr(head(0) + ' .tracks-instrument', 'aria-label'), 'Track 1 instrument: Studio Piano');
      assert.equal(await attr(head(0) + ' .tracks-arm', 'hidden'), '', 'no Arm on a MIDI track');
      assert.equal(await status(), 'Ready when you are');
    },
    async armed() {
      assert.equal(await attr('.tracks-count-in', 'aria-label'), 'Count-in: off');
      assert.equal(await attr('#display-record', 'aria-pressed'), 'true'); assert.equal(await attr('#display-record', 'aria-label'), 'Stop recording');
      assert.equal(await attr(head(0), 'data-state'), 'armed');
      assert.equal(await status(), 'Waiting for your first note');
      assert.ok((await fake.messages('loop')).some(m => m.action === 'record'), '● sent record');
      assert.ok((await fake.messages('countIn')).some(m => m.bars === 0), 'the count-in cap sent 0 bars');
    },
    async 'count-in'() {
      assert.equal(await attr('.tracks-count-in', 'aria-label'), 'Count-in: 1 bar');
      assert.equal(await attr('#display-record', 'aria-pressed'), 'true');
      assert.equal(await attr(head(0), 'data-state'), 'armed', 'armed, not yet recording, during the count-in');
      assert.equal(await status(), 'Count-in · Track 1');
    },
    async recording() {
      assert.equal(await attr('#display-record', 'aria-pressed'), 'true'); assert.equal(await attr('#display-record', 'aria-label'), 'Stop recording');
      assert.equal(await attr('#display-play', 'aria-label'), 'Stop');
      assert.equal(await attr(head(0), 'data-state'), 'recording');
      assert.equal(await status(), 'Recording Track 1');
      const on = await fake.messages('on');
      assert.ok(on.length >= 7, 'computer keys A–J reached the native side as notes (' + on.length + ')');
      const pass = (await fake.state()).loop;
      assert.ok(pass, 'the looper publishes');
    },
    async overdub() {
      assert.equal(await status(), 'Overdubbing Track 2');
      assert.equal(await attr(head(1), 'data-state'), 'recording');
      assert.equal(await attr(head(1) + ' .tracks-name', 'aria-pressed'), 'true'); assert.equal(await attr(head(0) + ' .tracks-name', 'aria-pressed'), 'false');
      assert.equal(await attr('#display-play', 'aria-label'), 'Stop');
      assert.equal(await attr(head(1) + ' .tracks-instrument', 'aria-label'), 'Track 2 instrument: Bells');
      assert.equal(await attr(head(1) + ' .tracks-quantize', 'aria-label'), 'Quantize Track 2: 1/16');
    },
    async 'audio-armed-level'() {
      assert.equal(await attr(head(1), 'data-kind'), 'audio');
      assert.equal(await read(`document.querySelector(${J(head(1) + ' .tracks-quantize')}).hidden`), true, 'Arm stands where Quantize does');
      assert.equal(await read(`document.querySelector(${J(head(1) + ' .tracks-instrument')}).textContent`), 'Mono 1');
      assert.equal(await attr(head(1) + ' .tracks-arm', 'aria-pressed'), 'true'); assert.equal(await attr(head(1) + ' .tracks-arm', 'aria-label'), 'Armed Track 2 input');
      assert.equal(await attr(head(1) + ' .tracks-level', 'role'), 'meter');
      assert.ok(await visible(head(1) + ' .tracks-level'), 'the level shows');
      const a = +await attr(head(1) + ' .tracks-level', 'aria-valuenow'); await new Promise(r => setTimeout(r, 450));
      const b = +await attr(head(1) + ' .tracks-level', 'aria-valuenow');
      assert.ok(a > -60 || b > -60, 'the input has a level (' + a + ', ' + b + ' dB)');
      assert.notEqual(a, b, 'the level moves');
      assert.equal(await attr(head(0), 'data-kind'), 'midi');
      assert.ok((await fake.messages('trackKind')).some(m => m.track === 1 && m.kind === 'audio'), 'Audio sent trackKind');
      assert.ok((await fake.messages('audioArm')).some(m => m.enabled === true), 'Arm sent audioArm');
    },
    async 'takes-menu'() {
      const menu = await read(`(() => { const m = [...document.querySelectorAll('[role=menu]')].find(m => !m.hidden && /^Takes/.test(m.getAttribute('aria-label') || '')); if (!m) return null;
        return {label: m.getAttribute('aria-label'), items: [...m.querySelectorAll('[role=menuitemradio]')].map(b => [b.textContent.trim(), b.getAttribute('aria-checked')])}; })()`);
      assert.ok(menu, 'the takes menu is open');
      assert.equal(menu.label, 'Takes · Track 1');
      assert.deepEqual(menu.items, [['Take 1', 'false'], ['Take 2', 'true']]);
    },
    async 'sound-panel'() {
      assert.equal(await attr('#audio-toggle', 'aria-expanded'), 'true');
      assert.equal(await read(`__vizi.sidePanel.shows('sound')`), 'docked', 'the Sound panel docks in the split view');
      // No card and no web-only pages (Sampler, Song) anywhere.
      assert.equal(await read(`!document.getElementById('panel-audio') && !document.getElementById('sample-record') && !document.getElementById('song-load')`), true, 'no old card, no Sampler, no Song');
      const list = await read(`[...document.querySelectorAll('#instrument-buttons .kit-row > button.main')].map(b => [b.getAttribute('aria-label'), b.getAttribute('aria-pressed')])`);
      // The Sound test checks the family order. The engine catalogue has its own order.
      assert.deepEqual(list.map(([n]) => n).sort(), suiteLibrary().map(i => i.name).sort(), 'the whole stock suite exactly once');
      assert.equal(await read(`document.querySelector('#family-sound-Percussion button.main')?.dataset.value`), 'note-bells');
      assert.deepEqual(list.filter(([, p]) => p === 'true').map(([n]) => n), ['Electric piano'], 'the armed track’s instrument is chosen');
      for (const label of ['Tone', 'Pedal', 'Amp']) assert.ok(await read(`!!document.querySelector('#side-panel [role=slider][aria-label=${J(label)}]:not(.off)')`), 'the Electric piano knob ' + label);
      assert.equal(await read(`document.getElementById('sound-pad').hidden`), false, 'its pad');
    },
    async library() {
      assert.equal(await attr('#library-toggle', 'aria-expanded'), 'true');
      assert.equal(await read(`__vizi.sidePanel.shows('library')`), 'docked', 'the Library docks in the split view');
      assert.equal(await attr('#audio-toggle', 'aria-expanded'), 'false', 'one panel at a time');
      assert.ok(await read(`document.querySelectorAll('#side-panel [data-song-id]').length >= 1`), 'the songs as rows');
    },
  };
  await runDesktopStates({page, fake, log: name => verbose && console.log('·', name), visit: async name => {
    await checks[name](); seen.push(name);
  }});
  assert.deepEqual([...seen].sort(), [...STATES].sort(), 'every state was visited');
  const state = await fake.state();
  assert.deepEqual(state.unsupported, [], 'the UI sent nothing the fake cannot run');
  assert.deepEqual(errors, [], 'no page errors');
  console.log('desktop UI headless smoke: ' + seen.length + ' states ok');
});
{
  assert.deepEqual(cloneFaults(launch), [], 'no code-sign clone of Chrome made by this launch');
  const left = launch.clones.filter(e => cloneEntries().includes(e));
  assert.deepEqual(left, [], 'no code-sign clone of Chrome left behind by this launch');
  console.log(`no code-sign clone made or left behind (Chrome pid ${launch.pid}, the clone feature off)`);
}
