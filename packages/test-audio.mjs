import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import assert from 'node:assert/strict';

const peak = data => data.reduce((max, n) => Math.max(max, Math.abs(n)), 0);
export async function checkAudio({loadEngine, createRenderer}, root) {
  const engine = await loadEngine(readFileSync(join(root, 'audio/engine.wasm')));
  const p = await createRenderer({engine});
  assert.equal(p.instruments.length, 15);
  assert.deepEqual(p.instruments.slice(12), ['note-reed-71', 'note-pocket-bass', 'note-parlor-poly']);
  assert.deepEqual(p.instruments.slice(0, 2), ['note-overtone', 'note-piano']);
  assert.throws(() => p.noteOn(60.5));
  assert.throws(() => p.mix('high', 13));
  assert.throws(() => p.volume(NaN));
  assert.throws(() => p.select('missing'));
  assert.ok(peak(p.render(512).left) < 1e-6);
  for (const id of p.instruments) {
    p.select(id);
    for (const [index, name] of p.controlNames.entries()) {
      if (name) p.control(index, .5);
      else assert.throws(() => p.control(index, .5));
    }
    p.noteOn(60);
    const {left,right} = p.render(24001);
    for (const channel of [left,right]) {
      assert.equal(channel.length, 24001);
      const level = peak(channel);
      assert.ok(level > .001 && level <= 1, id + ' peak ' + level);
    }
    p.sustain(true);
    p.noteOff(60);
    p.releaseAll();
    p.render(24000);
  }
  p.close();
  assert.throws(() => p.render(1));
  const render = async settings => {
    const r = await createRenderer({engine, sampleRate:44100, instrument:'note-organ'});
    for (const [name, value] of Object.entries(settings)) r.mix(name, value);
    r.render(8192);
    r.noteOn(60);
    const {left} = r.render(16000);
    r.close();
    return left;
  };
  const dry = await render({});
  assert.ok(peak(dry) > .01);
  assert.ok(peak(await render({level:-60})) < .01 * peak(dry));
  assert.deepEqual(await render({}), dry);
  const eq = await render({low:6, mid:3, high:-6});
  assert.ok(peak(eq.map((v,i) => v - dry[i])) > .001);
  console.log('PASS fifteen instruments, offline stereo, repeatable rendering, strip gain and EQ at 44.1 and 48 kHz');
}

// Measure real worklet output before the browser's muted destination.
export const probe = `
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function(...args) {
    if (this instanceof AudioWorkletNode) {
      const analyser = this.context.createAnalyser();
      connect.call(this, analyser);
      window.testContext = this.context;
      window.testPeak = 0;
      const data = new Float32Array(analyser.fftSize);
      const timer = setInterval(() => {
        if (this.context.state === 'closed') return clearInterval(timer);
        analyser.getFloatTimeDomainData(data);
        window.testPeak = Math.max(window.testPeak, ...data);
      }, 15);
    }
    return connect.apply(this, args);
  };
`;
export async function checkPlayer(page, click) {
  await click('a[href="#audio"]');
  await click('.piano button');
  await page.waitFor('window.testPeak > .001', {what:'signal from local audio worklet'});
  await page.waitFor("!document.querySelector('.piano .down')");
  await page.eval("const picker = document.querySelector('#instrument select'); picker.value='note-organ'; picker.dispatchEvent(new Event('change')); window.testPeak = 0;");
  await page.keyDown('s');
  await page.waitFor("document.querySelector('.piano .down')?.getAttribute('aria-label')==='D4' && window.testPeak > .001");
  await page.keyUp('s');
  await click('#stop');
  await page.waitFor("testContext.state === 'closed'");
  await click('[data-demo=audio]');
  const snippet = await page.eval("document.querySelector('dialog code').textContent");
  await page.key('Escape');
  return snippet;
}
