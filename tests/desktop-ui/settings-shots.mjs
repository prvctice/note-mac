// Stills of Settings and Help (docs/ui-pass/PLAN.md stage 4) for comparison with the approved pictures
// (docs/ui-pass/mock/settings-*.png), on the fake desktop host, muted headless Chrome, no app window, no sound, no mic.
// Help docked in the real desktop page (both pages, sunny and pink, 1728 × 1080; and at a 400 px panel with Play's Key & tempo
// and Sound there). Settings in its own window (it never docks: DIRECTION.md, the desktop rule): every page at the
// window's first size (720 × 760) in the sunny and pink deals and at 400 px wide, MIDI with no keyboards, and the output
// picker's screen menu open.
//   node tests/desktop-ui/settings-shots.mjs [out-dir]        (needs the TypeScript build; default artifacts/ui-pass/settings)
import {writeFileSync, mkdirSync} from 'node:fs';
import {resolve, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const OUT = resolve(process.argv[2] || resolve(ROOT, 'artifacts/ui-pass/settings'));
mkdirSync(OUT, {recursive: true});
const J = JSON.stringify;
const KEYBOARDS = {enabled: true, devices: [{id: 'keystep', name: 'Arturia KeyStep 37'}, {id: 'iac', name: 'IAC Driver Bus 1'}], input: {id: 'keystep', name: 'Arturia KeyStep 37'}};

async function shoot(page, name) {
  await page.eval(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 1, 1); await sleep(350);
  const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
  const file = resolve(OUT, name); writeFileSync(file, Buffer.from(data, 'base64')); console.log(file);
}
async function main(deal, {width = 1728, height = 1080, extras = false} = {}) {
  const {page, close} = await launch({root: ROOT, width, height});
  try {
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'constellation', mute: false, query: 'deal=' + deal}); await sleep(1500);
    await page.clickOn('#kb-collapse'); await sleep(500);
    await fake.set({midi: KEYBOARDS});
    const show = async (panel, p) => { await page.eval(`__vizi.sidePanel.show(${J(panel)}${p ? ', {page: ' + J(p) + '}' : ''}), true`); await sleep(700); };
    for (const p of ['playing', 'shortcuts']) { await show('help', p); await shoot(page, `help-${p}-${deal}.png`); }
    if (!extras) return;
    await show('play', 'key-tempo'); await shoot(page, `play-key-tempo-${deal}.png`);   // wide: side by side
    // A 400 px panel: Help, Play's Key & tempo and Sound, stacked.
    await show('help', 'shortcuts');
    await page.eval(`__vizi.sidePanel.setWidth(400), true`); await sleep(700);
    await shoot(page, `help-shortcuts-400-${deal}.png`);
    await show('play', 'key-tempo'); await shoot(page, `play-key-tempo-400-${deal}.png`);
    await show('sound'); await shoot(page, `sound-400-${deal}.png`);
  } finally { close(); }
}
/** Settings is a window of its own (DIRECTION.md, the desktop rule): every page in its window at a size, MIDI with and
    without keyboards, and the output picker's screen menu. */
async function settings(deal, {width = 720, height = 760, extras = false} = {}) {
  const {page, close} = await launch({root: ROOT, width, height});
  try {
    await installFakeDesktop(page);
    await page.goto(page.url(`panel.html?desktop=1&panel=settings&test&deal=${deal}`));
    await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .settings-view')`, {what: 'the Settings window'});
    await page.eval(`__fakeDesktop.set(${J({midi: KEYBOARDS})}), true`);
    await sleep(1200);
    const turn = async p => {
      const found = await page.eval(`(b => b ? (b.click(), true) : false)([...document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Settings pages"] [role=radio]')].find(b => b.textContent.trim().toLowerCase().startsWith(${J(p)})))`);
      if (!found) throw Error('No Settings page ' + p);
      await sleep(600);
    };
    const pages = width < 600 ? ['audio', 'assistant'] : ['audio', 'midi', 'export', 'assistant', 'general'];
    for (const p of pages) { await turn(p); await shoot(page, `settings-${p}-${deal}-${width}.png`); }
    if (!extras) return;
    // The output picker's screen menu.
    await turn('audio');
    await page.clickOn('#settings-output'); await sleep(500);
    const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(resolve(OUT, `settings-picker-menu-${deal}.png`), Buffer.from(data, 'base64')); console.log(resolve(OUT, `settings-picker-menu-${deal}.png`));
    await page.key('Escape'); await sleep(300);
    // MIDI with no keyboards.
    await page.eval(`__fakeDesktop.set(${J({midi: {enabled: true, devices: [], input: null}})}), true`);
    await turn('midi'); await shoot(page, `settings-midi-empty-${deal}.png`);
  } finally { close(); }
}

await main('sunny', {extras: true});
await main('pink');
await settings('sunny', {extras: true});
await settings('pink');
await settings('sunny', {width: 400, height: 700});
