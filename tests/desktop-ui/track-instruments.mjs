// Check consistent instrument names on the real desktop page with the muted fake desktop host.
// Run at 1440×900 and 960×680 without an app window.
//   - Load a synthetic two-track session (rust/native-window/src/persistence/fixtures/synthetic-song-mode-*.json)
//     with preferences naming the old built-in "piano" and two Bells tracks. The old id used to stay on tracks
//     the song does not use (instrument_selection.rs keep); since the fix the suite's takeover moves those onto the suite
//     too (player_controls.rs adopt_suite) and a track added comes in empty (looper.rs add_track).
//   - Add tracks up to four: each new track starts on Studio Piano. For every track in the song, the header's word,
//     the Mixer strip's subtitle and the instrument the engine reports for it (its name in the stock suite) are one
//     name, from the stock suite (no retired name such as "Grand piano"), and the armed track's is the Display's sound.
//   - Remove the fourth and add it again; undo and redo the add; a two-track song opened, then added to.
//   node tests/desktop-ui/track-instruments.mjs [--only 1440x900]      (needs npm run build:ts and the WASM core)
import assert from 'node:assert/strict';
import {readFileSync, readdirSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';
import {DESKTOP_PAGES, windowName} from '../lib/page-sizes.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify, args = process.argv.slice(2), only = args.includes('--only') ? args[args.indexOf('--only') + 1] : null;
const fixture = name => JSON.parse(readFileSync(resolve(ROOT, 'rust/native-window/src/persistence/fixtures', name), 'utf8'));
// The stock suite's names (rust/instrument/suite): the only instrument names the page may show.
const STOCK = Object.fromEntries(readdirSync(resolve(ROOT, 'rust/instrument/suite')).filter(f => f.endsWith('.json') && !f.startsWith('._'))
  .map(f => JSON.parse(readFileSync(resolve(ROOT, 'rust/instrument/suite', f), 'utf8'))).map(d => [d.id, d.name]));
const SETTINGS = fixture('synthetic-song-mode-settings.json'), BELLS_DUET = fixture('synthetic-song-mode-loop.json');
assert.equal(SETTINGS.instrument, 'piano', 'legacy preferences name the old Piano');

// Every track in the song: the header's word, the Mixer strip's subtitle, the engine's instrument for it; the armed track
// and the Display's sound.
const READ = `(() => {
  const s = window.__fakeDesktop.state(), n = __vizi.looper.tracksInUse;
  const heads = [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden);
  const strip = t => document.querySelector('#side-panel .mx-strip[data-channel="track' + t + '"] .mx-what')?.textContent ?? null;
  const label = document.querySelector('#rail-display .note-display')?.getAttribute('aria-label') || '';
  return {n, armed: __vizi.looper.armed, display: (/Sound (.+?)\\. /.exec(label) || [])[1] ?? null,
    tracks: heads.map(h => ({track: +h.dataset.track, word: h.querySelector('.tracks-instrument').textContent.trim(), strip: strip(+h.dataset.track),
      engine: s.loop.instruments[+h.dataset.track] ?? s.music.instrument}))};
})()`;

const pages = DESKTOP_PAGES.filter(p => (only ? p.window === only : ['1440x900', '960x680'].includes(p.window)));
for (const pg of pages) {
  const {width, height} = pg, tag = windowName(pg);
  const {page, close} = await launch({root: ROOT, width, height});
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const read = e => page.eval(e);
  const counted = n => page.waitFor(`__vizi.looper.tracksInUse === ${n} && [...document.querySelectorAll('#tracks-band .tracks-head')].filter(h => !h.hidden).length === ${n}`, {what: tag + ' ' + n + ' tracks shown'});
  // One name per track, from the stock suite, everywhere; the armed track's is the Display's sound.
  const agree = async (what, expect = null) => {
    let b;
    const start = Date.now();
    for (;;) {
      b = await read(READ);
      const ok = b.tracks.length === b.n && b.tracks.every(t => STOCK[t.engine] && t.word === STOCK[t.engine] && t.strip === t.word)
        && b.display === b.tracks.find(t => t.track === b.armed)?.word;
      if (ok || Date.now() - start > 4000) break;
      await sleep(100);
    }
    for (const t of b.tracks) {
      assert.ok(STOCK[t.engine], `${tag} ${what}: Track ${t.track + 1} plays a stock instrument (${t.engine}): ${J(b)}`);
      assert.equal(t.word, STOCK[t.engine], `${tag} ${what}: Track ${t.track + 1}'s header names what it plays: ${J(b)}`);
      assert.equal(t.strip, t.word, `${tag} ${what}: Track ${t.track + 1}'s Mixer strip names it too: ${J(b)}`);
      assert.ok(Object.values(STOCK).includes(t.word), `${tag} ${what}: "${t.word}" is a stock instrument's name`);
    }
    assert.equal(b.display, b.tracks.find(t => t.track === b.armed)?.word, `${tag} ${what}: the Display's sound is the armed track's: ${J(b)}`);
    if (expect) assert.deepEqual(b.tracks.map(t => t.word), expect, `${tag} ${what}: the words`);
    return b;
  };
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(900);
    if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
    await read(`__vizi.sidePanel.show('mixer'), true`); await page.waitFor(`__vizi.sidePanel.shows('mixer') === 'docked'`, {what: 'the Mixer docked'}); await sleep(900);

    // ---- Load the synthetic duet and then the legacy preferences (the old "piano").
    await fake.set({tempo: 114, loop: BELLS_DUET}); await counted(2);
    await fake.send({type: 'initialize', settings: SETTINGS}); await sleep(600);
    const stale = await read(`window.__fakeDesktop.state().loop.instruments`);
    assert.ok(stale.slice(2).every(id => id === null || STOCK[id]), `${tag}: the tracks the song does not use name no retired instrument: ${J(stale)}`);
    await agree('the two Bells tracks', ['Bells', 'Bells']);
    for (let n = 3; n <= 4; n++) {
      await page.clickOn('#tracks-band .tracks-add'); await counted(n);
      await page.waitFor(`__vizi.looper.armed === ${n - 1}`, {what: `${tag} Track ${n} armed`});
      await agree('added to ' + n, ['Bells', 'Bells', 'Studio Piano', 'Studio Piano'].slice(0, n));
    }
    console.log('ok', tag, 'the Bells duet added to four: Bells, Bells, Studio Piano, Studio Piano everywhere');
    // Another track's instrument changes; the added ones keep theirs.
    await read(`__vizi.looper.arm(0), true`); await sleep(300);
    await read(`__vizi.setTrackInstrument(0, 'note-organ'), true`);
    await page.waitFor(`window.__fakeDesktop.state().loop.instruments[0] === 'note-organ'`, {what: 'Track 1 on the Organ'});
    await agree('Track 1 changed', ['Organ', 'Bells', 'Studio Piano', 'Studio Piano']);
    // Remove the fourth (after choosing another instrument for it) and add it again: Studio Piano again.
    await read(`__vizi.setTrackInstrument(3, 'note-synth'), true`);
    await page.waitFor(`window.__fakeDesktop.state().loop.instruments[3] === 'note-synth'`, {what: 'Track 4 on the Analog synth'});
    await agree('Track 4 changed', ['Organ', 'Bells', 'Studio Piano', 'Analog synth']);
    await read(`__vizi.looper.removeTrack(), true`); await counted(3);
    await agree('removed to three', ['Organ', 'Bells', 'Studio Piano']);
    await page.clickOn('#tracks-band .tracks-add'); await counted(4);
    await agree('added again', ['Organ', 'Bells', 'Studio Piano', 'Studio Piano']);
    // Undo the add, redo it.
    await read(`__vizi.looper.undo(), true`); await counted(3);
    await agree('undo the add', ['Organ', 'Bells', 'Studio Piano']);
    await read(`__vizi.looper.redo(), true`); await counted(4);
    await agree('redo the add', ['Organ', 'Bells', 'Studio Piano', 'Studio Piano']);
    console.log('ok', tag, 'remove and add again, undo and redo: every name agrees');

    // ---- A two-track song opened, then added to.
    await fake.set({loop: SONG}); await counted(2);
    await agree('a two-track song', ['Electric piano', 'Bells']);
    await page.clickOn('#tracks-band .tracks-add'); await counted(3);
    await agree('a two-track song added to', ['Electric piano', 'Bells', 'Studio Piano']);
    // ---- A new song: one track, then a second.
    await fake.songs({kind: 'new'}); await counted(1);
    await agree('a new song', ['Studio Piano']);
    await page.clickOn('#tracks-band .tracks-add'); await counted(2);
    await agree('a new song added to', ['Studio Piano', 'Studio Piano']);
    console.log('ok', tag, 'a two-track song and a new song, added to: the new track on Studio Piano, named so everywhere');
    assert.deepEqual(errors, [], tag + ': no page errors');
  } finally { close(); }
}
console.log('PASS track instruments: a track added to the song starts on Studio Piano; every track\'s header, Mixer strip, the Display (armed) and the engine name one stock instrument, through remove, add, undo and redo');
