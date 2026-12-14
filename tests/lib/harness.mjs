// Runs one of the browser harness pages in tests/*.html (a #run button, a #report the harness writes PASS/FAIL lines
// into) in muted headless Chrome (tests/lib/browser.mjs), and resolves its report. The page is served from the repo
// root, so a harness's own iframe of the app (../?mute=1…) loads the app as it ships.
//
//   const report = await runHarness('tests/recording-integrity.html', {timeout: 150000, width: 1300, height: 1000});
//   // throws with the report when the harness says FAIL, or times out
import {join, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from './browser.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');

export async function runHarness(path, {timeout = 120000, width = 1440, height = 1000, verbose = false, done = /PASS ALL|FAIL/} = {}) {
  const {page, close} = await launch({root, width, height});
  const exceptions = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') exceptions.push((m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text).split('\n')[0]); });
  try {
    await page.send('Browser.setDownloadBehavior', {behavior: 'deny'}).catch(() => {});
    await page.goto(page.url(path));
    await page.waitFor(`document.getElementById('run') && !document.getElementById('run').disabled`, {what: 'the harness'});
    await page.eval(`document.getElementById('run').click(), 0`);
    const t0 = Date.now();
    let report = '', shown = 0;
    while (Date.now() - t0 < timeout) {
      report = await page.eval(`document.getElementById('report').textContent`);
      if (verbose) { const lines = report.split('\n'); for (; shown < lines.length - 1; shown++) console.log(lines[shown]); }
      if (done.test(report)) break;
      await sleep(500);
    }
    if (!done.test(report)) throw Error(`${path} timed out after ${timeout / 1000} s:\n${report}`);
    if (/FAIL/.test(report)) throw Error(`${path} failed:\n${report}`);
    if (exceptions.length) throw Error(`${path}: uncaught exceptions in the harness page: ${exceptions.join('; ')}`);
    return report;
  } finally { close(); }
}
