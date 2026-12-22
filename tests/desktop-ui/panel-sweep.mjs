// The panels between the listed sizes (a window is resized freely, and a scroller can appear inside Sound's body at a
// size between the listed ones). On the real desktop page and
// the fake desktop host, muted headless Chrome, no app window, no sound: at page widths 960, 1280 and 1440, every page
// height from 680 to 1117 in steps of 32 (the page with its own 32 px title strip), band open (two tracks and the Drums lane) and closed, every panel page docked,
// the page resized in place (no reload): the structural checks only (tests/lib/panel-checks.mjs: no sideways scroll, no
// scroller in a scroller, no label cut, no selector's words wrapped or touching, the head not overlapping, the "More" cue
// only with content below, no control past the body's content edge). No pictures.
// KNOWN lists failures that need a panel's layout reworked, by panel page and check (named in the report, not hidden):
// they are printed, and the sweep fails only on the rest.
//   node tests/desktop-ui/panel-sweep.mjs [--widths 960,1280] [--only sound,play]     (needs npm run build:ts)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';
import {COMMON} from '../lib/panel-checks.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const J = JSON.stringify;
const args = process.argv.slice(2), flag = n => { const i = args.indexOf('--' + n); return i >= 0 ? args[i + 1] : null; };
const WIDTHS = (flag('widths') || '960,1280,1440').split(',').map(Number);
const ONLY = flag('only')?.split(',') || null;
const HEIGHTS = []; for (let h = 680; h <= 1117; h += 32) HEIGHTS.push(h);
const CHECKS = ['sideways', 'nested', 'labels', 'selectors', 'cue', 'head', 'edge'];
const PAGES = [['play', null], ['chords', null], ['sound', null], ['visual', null], ['mixer', null], ['drums', 'pattern'], ['drums', 'song'], ['library', null],
  // Settings is a window only (never docked): not swept in the dock.
  ['help', 'playing'], ['help', 'shortcuts']];
/** Failures that need a panel's layout reworked: `panel page: check text start` (none known). */
const KNOWN = [];

const failures = [], known = [];
let checked = 0;
for (const width of WIDTHS) {
  const {page, close} = await launch({root: ROOT, width, height: HEIGHTS[0]});
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const read = e => page.eval(e);
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height: HEIGHTS[0], deviceScaleFactor: 1, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(1200);
    await fake.set({tempo: 100, loop: SONG}); await sleep(900);
    // Chords at its tallest: with the bass on, its Sound row shows.
    await read(`(__vizi.store.get().settings.chords = {bass: 'walking'}, true)`);
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}, gesture: null});
    await page.waitFor(`document.body.classList.contains('tracks-drums')`, {what: 'the Drums lane'});
    for (const band of [true, false]) {
      for (let i = 0; i < 3 && await read(`document.body.classList.contains('tracks-open')`) !== band; i++) { await page.clickOn('#tracks-toggle'); await sleep(900); }
      for (const [id, pg] of PAGES) {
        if (ONLY && !ONLY.includes(id)) continue;
        await read(`(() => { const sp = __vizi.sidePanel; if ((${J(id)} === 'settings' || ${J(id)} === 'help') && sp.state.docked?.panel !== ${J(id)}) window.NoteDesktop.menu(${J(id)}); sp.show(${J(id)}${pg ? `, {page: ${J(pg)}}` : ''}); return true; })()`);
        await page.waitFor(`__vizi.sidePanel.state.docked?.panel === ${J(id)}`, {what: id + ' docked'});
        await sleep(700);
        for (const height of HEIGHTS) {
          await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 1, mobile: false});
          // The frame travels with the page (its heights' transitions), then the shell measures on the next frame.
          await sleep(450);
          const out = await read(`${COMMON}(${J(CHECKS)})`);
          checked++;
          const tag = `page ${width}x${height} band ${band ? 'open' : 'closed'} ${id}${pg ? ' ' + pg : ''}`;
          for (const t of out) (KNOWN.some(k => `${id}${pg ? ' ' + pg : ''}: ${t}`.startsWith(k)) ? known : failures).push(`${tag}: ${t}`);
        }
        await page.send('Emulation.setDeviceMetricsOverride', {width, height: HEIGHTS[0], deviceScaleFactor: 1, mobile: false}); await sleep(300);
      }
      await read(`__vizi.sidePanel.close?.(), true`); await sleep(700);
    }
    if (errors.length) failures.push(`width ${width}: page errors ${J([...new Set(errors)])}`);
  } finally { close(); }
}
if (known.length) console.log('known (a panel layout to rework):\n  ' + known.join('\n  '));
if (failures.length) console.error(failures.join('\n'));
assert.deepEqual(failures, [], 'every panel page holds its structure between the listed sizes');
console.log(`PASS panel sweep: ${checked} panel pages at widths ${WIDTHS.join(', ')} and heights 680–1117 (step 32), band open and closed: no sideways scroll, no scroller in a scroller, no label cut, no selector words wrapped or touching, no head overlap, the cue only with content below, no control past the edge${known.length ? ` (${known.length} known)` : ''}`);
