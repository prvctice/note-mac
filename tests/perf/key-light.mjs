// Measure trusted keydown to the on-screen piano key's pressed state in the actual web app.
// Run from the checkout with its browser WASM and emitted JS: node tests/perf/key-light.mjs
import assert from 'node:assert/strict';
import {launch} from '../lib/browser.mjs';

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const browser = await launch({root: process.cwd()});
try {
  const page = browser.page;
  await page.goto(page.url('index.html?engine=web&test&mute=1&welcome=0&midi=0'));
  await page.waitFor('window.__vizi && window.__NOTE_WEB_HOST__?.boot.phase === "ready" && document.querySelector("#keys [aria-pressed]")', {what: 'ready web host and piano keys'});
  await page.key('a', 0, 65);
  await page.waitFor('NoteDesktop.snapshot().receipts.voiceOff > 0', {what: 'first note played and released'});
  await page.eval(`(() => {
    const core = window.__NOTE_WEB_HOST__.core, wake = core.waitForEvents;
    const keys = document.getElementById('keys');
    const samples = {poll: [], wake: []};
    let start = null, mode = 'poll';
    addEventListener('keydown', e => { if (e.key === 'a' && !e.repeat) start = performance.now(); }, true);
    new MutationObserver(records => {
      if (start === null || !records.some(r => r.target.getAttribute('aria-pressed') === 'true')) return;
      samples[mode].push(performance.now() - start);
      start = null;
    }).observe(keys, {subtree: true, attributes: true, attributeFilter: ['aria-pressed']});
    window.keyLight = {samples, use(next) { mode = next; core.waitForEvents = next === 'wake' ? wake : undefined; }};
  })()`);

  // Exercise both policies on the same warmed page twice, in opposite orders.
  const rest = [9, 31, 17, 47, 23, 37, 13, 29, 19, 43, 11, 41];
  for (const mode of ['poll', 'wake', 'wake', 'poll']) {
    await page.eval(`keyLight.use('${mode}')`);
    await sleep(90);
    for (const gap of rest) {
      await page.key('a', 0, 50);
      await sleep(gap);
    }
  }
  const samples = await page.eval('keyLight.samples');
  const report = {};
  for (const [mode, list] of Object.entries(samples)) {
    assert.equal(list.length, rest.length * 2, `${mode} registered every key light`);
    list.sort((a, b) => a - b);
    const at = p => +list[Math.ceil(p * list.length) - 1].toFixed(2);
    report[mode] = {samples: list.length, medianMs: at(.5), p95Ms: at(.95), maxMs: at(1)};
  }

  // Fast overlapping presses must still leave every light and voice released.
  await page.eval("keyLight.use('wake')");
  await sleep(90);
  const before = await page.eval('NoteDesktop.snapshot().receipts');
  const chord = ['a', 'd', 'g', 'j'];
  const lit = 'document.querySelectorAll("#keys [aria-pressed=true]").length';
  for (let i = 0; i < 10; i++) {
    for (const key of chord) await page.keyDown(key);
    await page.waitFor(lit + ' === 4', {interval: 2, what: 'all four chord keys lit'});
    for (const key of chord) await page.keyUp(key);
    await page.waitFor(lit + ' === 0', {interval: 2, what: 'all chord keys released'});
  }
  const after = await page.eval('NoteDesktop.snapshot().receipts');
  const presses = after.voiceOn - before.voiceOn, releases = after.voiceOff - before.voiceOff;
  assert.equal(presses, chord.length * 10);
  assert.equal(releases, presses);
  assert.equal(after.dropped, before.dropped);
  report.rapidChords = {presses, releases, dropped: after.dropped - before.dropped};
  console.log(JSON.stringify(report, null, 2));
} finally { await browser.close(); }

