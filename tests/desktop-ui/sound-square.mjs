// The Sound panel's square (ts-ui #12): its first drag chooses the track's fields, then sends where the point is. A
// move made while that last send is still on its way is sent too, so the square rests where the drag ended (before,
// it was kept in `latest` and never sent). The real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs) with a slow bridge, muted headless Chrome with its own $TMPDIR profile. No app window,
// no sound.
//
//   node tests/desktop-ui/sound-square.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake}) => {
  const read = expression => page.eval(expression);
  const key = (name, shift = true) => read(`document.getElementById('sound-square-plane').dispatchEvent(new KeyboardEvent('keydown', {key: '${name}', shiftKey: ${shift}, bubbles: true})), true`);
  const axes = async field => (await fake.messages('soundFields')).filter(m => m.action.kind === 'axes' && m.action.field === field && m.action.track === 0).map(m => m.action.x);
  await page.waitFor(`!!document.getElementById('sound-square-plane') && !!window.NoteDesktop.snapshot().soundFields`, {what: 'the square'});
  // In the Sound panel (src/ui/panels/sound-panel.ts), docked: the square and the pad's knobs keep their ids there.
  await read(`document.getElementById('audio-toggle').click(), true`);
  await page.waitFor(`__vizi.sidePanel.shows('sound') === 'docked' && !!document.getElementById('sound-square-plane').closest('#side-panel') && !!document.getElementById('set-k1').closest('#side-panel')`, {what: 'the square and the knobs in the Sound panel'});
  // Where the square starts (Worn cassette, Small wood room).
  const start = await read(`(c => [c.find(x => x.id === 'worn-cassette' && x.field === 'attitude').axes[0], c.find(x => x.id === 'small-wood-room' && x.field === 'environment').axes[0]])(window.NoteDesktop.snapshot().soundFields.characters)`);
  await fake.clearCommands(); await fake.set({commandDelay: 250});
  // The first move: across (Worn). It chooses both fields, then sends the point.
  await key('ArrowRight');
  await page.waitFor(`__fakeDesktop.messages('soundFields').some(m => m.action.kind === 'axes' && m.action.field === 'attitude')`, {timeout: 10000, what: 'the first drag\'s last send under way'});
  // Up (Far) while that send is on its way.
  await key('ArrowUp');
  await sleep(100); await fake.set({commandDelay: 0}); await sleep(1500);
  const environment = await axes('environment'), attitude = await axes('attitude');
  assert.ok(Math.abs(environment.at(-1) - Math.min(1, start[1] + .1)) < 1e-9, `the square rests where the drag ended: environment ${JSON.stringify(environment)} from ${start[1]}`);
  assert.ok(Math.abs(attitude[0] - Math.min(1, start[0] + .1)) < 1e-9, 'the first move went too');
  console.log('ok a move made during the first drag\'s last send was sent: the square rests where it ended');

  // The pad's knobs (ts-ui #12): a turn made after the armed track changed, while a send for the other track is on
  // its way, goes to the track it was made on (before, the running send's track took it).
  await page.waitFor(`!!document.getElementById('set-k1')`, {what: 'the pad\'s knobs'});
  const turn = v => read(`(i => { i.value = '${v}'; i.dispatchEvent(new Event('input', {bubbles: true})); return true; })(document.getElementById('set-k1'))`);
  await fake.clearCommands(); await fake.set({commandDelay: 300});
  await turn(.2);
  await page.waitFor(`__fakeDesktop.messages('soundFields').some(m => m.action.kind === 'controls')`, {what: 'the first send under way'});
  await turn(.3); // still Track 1: queued behind the send
  await fake.send({type: 'loop', action: 'arm', track: 1, value: null});
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.state?.armed === 1`, {what: 'Track 2 armed'});
  await turn(.7); // Track 2 now
  await sleep(100); await fake.set({commandDelay: 0}); await sleep(1200);
  const sent = (await fake.messages('soundFields')).filter(m => m.action.kind === 'controls').map(m => [m.action.track, m.action.values.k1]);
  assert.deepEqual(sent, [[0, .2], [0, .3], [1, .7]], 'each turn went to its own track');
  console.log('ok a knob turned after arming another track went to that track, not the one a running send held');
  console.log(JSON.stringify({accepted: true}));
});
