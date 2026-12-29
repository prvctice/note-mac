// The Mixer's Drums strip (src/ui/panels/mixer-panel.ts) on the real desktop page and the fake desktop host (the WASM looper):
// muted headless Chrome, no app window, no sound.
//   - No strip while the song has no drums; it appears (a fourth column, before Master) once it has them, with the
//     kit's name, and goes when they go.
//   - Level (keys on the fader), Pan (the knob), Mute and Solo write the song's drums strip (setStrip), and Reset
//     puts level and pan back; the strip shows the machine the engine publishes.
//   - Its meter reads the drums' own meter.
//   node tests/desktop-ui/drums-mixer-strip.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, errors}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  const strip = () => read(`NoteDesktop.snapshot().drums?.machine?.strip ?? null`);
  const S = '#side-panel .mx-strip[data-channel=drums]';
  const shown = () => read(`[...document.querySelectorAll('#side-panel .mx-strip')].filter(e => !e.hidden).map(e => e.dataset.channel)`);
  await sleep(1200);
  await read(`document.getElementById('mixer-toggle').click()`); await sleep(900);
  assert.equal(await read(`__vizi.sidePanel.shows('mixer')`), 'docked', 'the Mixer opens');
  assert.equal(await read(`document.querySelector('${S}').hidden`), true, 'no drums: no strip');
  assert.deepEqual(await shown(), ['track0', 'master'], 'a new song: its one track and Master');
  ok('no drums strip while the song has no drums');

  await read(`NoteDesktop.drum({kind: 'toggle', pattern: 0, voice: 0, step: 0})`); await sleep(700);
  assert.equal(await read(`document.querySelector('${S}').hidden`), false, 'the strip appears');
  assert.deepEqual(await shown(), ['track0', 'drums', 'master'], 'before Master');
  assert.equal(await read(`document.querySelector('${S} .mx-what').textContent`), 'Basement');
  assert.equal(await read(`document.querySelectorAll('${S} [data-kit=knob]').length`), 3, 'Low cut, Pan and Reverb: no EQ bands');
  ok('the strip appears with the drums: the kit named, Low cut, Pan, Reverb, level, Mute, Solo, Reset');

  // Level: four steps down on the fader's keys (0.5 dB each).
  await read(`document.getElementById('mixer-drums-level').focus()`);
  for (let i = 0; i < 4; i++) await page.key('ArrowDown');
  await sleep(900);
  assert.equal((await strip())?.level, -2, 'the level is the song\'s');
  // Pan: the knob, fifty steps of 0.01 to the left.
  await read(`document.getElementById('mixer-drums-pan').focus()`);
  for (let i = 0; i < 50; i++) await page.key('ArrowLeft');
  await sleep(900);
  assert.equal((await strip())?.pan, -0.5);
  // Mute and Solo: latches, lit when on.
  await read(`document.querySelector('${S} button[aria-label="Drums mute"]').click()`); await sleep(700);
  assert.equal((await strip())?.mute, true);
  assert.equal(await read(`document.querySelector('${S} button[aria-label="Drums mute"]').getAttribute('aria-pressed')`), 'true');
  await read(`document.querySelector('${S} button[aria-label="Drums solo"]').click()`); await sleep(700);
  assert.equal((await strip())?.solo, true);
  ok('level, pan, mute and solo write the song\'s drums strip');

  await read(`document.querySelector('${S} button[aria-label="Reset Drums"]').click()`); await sleep(900);
  const after = await strip();
  assert.equal(after?.level, 0); assert.equal(after?.pan, 0);
  assert.equal(await read(`document.querySelector('#mixer-drums-level').getAttribute('aria-valuetext')`), '0.0 dB');
  ok('Reset puts level and pan back');

  // Its meter reads the drums' own.
  await sleep(600);
  const meter = await read(`(b => b.hidden ? 0 : b.parentElement.clientHeight - parseFloat(b.style.top))(document.querySelector('${S} .meter > i'))`);
  assert.ok(meter > 0, 'the drums meter moves: ' + meter);
  ok('its meter reads the drums\' own');

  // The drums go (Clear): the strip goes.
  await read(`NoteDesktop.send({type: 'loop', action: 'clear'})`); await sleep(900);
  assert.equal(await read(`document.querySelector('${S}').hidden`), true, 'cleared: no strip');
  ok('Clear takes the strip away');
  assert.deepEqual(errors, [], 'no page errors');
});
console.log('PASS drums mixer strip');
