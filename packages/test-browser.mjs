import {launch, sleep} from '../tests/lib/browser.mjs';
import assert from 'node:assert/strict';
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';

export async function checkBrowser(root, audio) {
  const browser = await launch({root, width: 1180, height: 900});
  try {
    const {page} = browser;
    const read = text => page.eval(text);
    const click = async selector => { await page.clickOn(selector); await sleep(140); };
    const errors = [];
    await page.send('Runtime.enable');
    page.on(event => {
      if (event.method === 'Runtime.exceptionThrown') errors.push(event.params.exceptionDetails.exception?.description?.slice(0, 300));
    });
    if (audio) await page.send('Page.addScriptToEvaluateOnNewDocument', {source:(await import('./test-audio.mjs')).probe});
    await page.goto(pathToFileURL(join(root, 'index.html')).href);
    await page.waitFor("document.querySelectorAll('#knobs [role=slider]').length===4");
    await click('#display .primary');
    await page.waitFor("document.querySelector('[role=timer]').getAttribute('aria-label') !== '00:00.0'");
    await click('#display .primary');
    await click('#knobs [role=slider]');
    await page.key('ArrowUp');
    assert.match(await read("document.querySelector('#knobs').innerText"), /73%/);
    await click('#buttons .latch');
    assert.equal(await read("document.querySelector('#buttons [role=radiogroup]').getAttribute('aria-disabled')"), 'true');
    await click('#faders .latch');
    await click('#faders [role=slider]');
    await page.key('Home');
    assert.match(await read("document.querySelector('#faders [role=slider]').getAttribute('aria-valuetext')"), /6.0/);
    // Mount the actual examples offered by the copy dialog in a different page.
    const snippets = [];
    for (const id of ['display','knobs','buttons','faders','type']) {
      await click('[data-demo="' + id + '"]');
      const source = await read("document.querySelector('dialog code').textContent");
      assert.ok(source.includes('./ui/index.js'));
      snippets.push('<section id="' + id + '"></section><script type="module">' +
        source.replace('#demo', '#' + id) + '</script>');
      await page.key('Escape');
    }
    await click('a[href="#color"]');
    await click('#generate');
    assert.match(await read("document.querySelector('#theme').value"), /^mix-/);
    await click('#suggest');
    assert.match(await read("document.querySelector('#ratio').textContent"), /Meets/);
    await click('#presets button[value=night]');
    await click('a[href="#ui"]');
    assert.equal(await read("document.querySelector('#display .demo').dataset.deal"), 'night');
    if (audio) snippets.unshift(await (await import('./test-audio.mjs')).checkPlayer(page, click));
    for (const width of [390, 768, 1024]) {
      await page.send('Emulation.setDeviceMetricsOverride', {width, height: 810, deviceScaleFactor: 1, mobile: true});
      for (const id of audio ? ['ui','color','audio'] : ['ui','color']) {
        await click('a[href="#' + id + '"]');
        assert.ok(await read('document.documentElement.scrollWidth <= innerWidth'), id + ' at ' + width);
      }
    }
    writeFileSync(join(root, 'consumer.html'), '<link rel="stylesheet" href="./ui/style.css">' + snippets.join('\n'));
    await page.goto(browser.base + 'consumer.html');
    await page.waitFor("document.querySelectorAll('[role=slider]').length===8 && !!document.querySelector('[role=timer]')");
    if (audio) {
      await click('#play');
      await page.waitFor('window.testPeak > .001', {what:'signal from standalone audio snippet over HTTP'});
      await page.waitFor("testContext.state === 'closed'");
      console.log('PASS live worklet signal, note release, shutdown and copied audio example over HTTP');
    }
    assert.deepEqual(errors, []);
    console.log('PASS offline gallery, controls, color, three widths and copied modules on a blank page');
  } finally {
    await browser.close();
  }
}
