// The Sound panel's square (ts-ui #12): its first drag chooses the track's fields, then sends where the point is. A
// move made while that last send is still on its way is sent too, so the square rests where the drag ended (before,
// it was kept in `latest` and never sent). The real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs) with a slow bridge, muted headless Chrome with its own $TMPDIR profile. No app window,
// no sound.
//
//   node tests/desktop-ui/sound-square.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {SONG, withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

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
  // A controller arms a second copy of Studio Piano in the middle of one gesture.
  await fake.set({loop: {...SONG, instruments: ['note-overtone', 'note-overtone']}});
  const arm = async track => {
    await fake.send({type: 'loop', action: 'arm', track, value: null});
    await page.waitFor('NoteDesktop.snapshot().audio.loop.state.armed === '+track);
    await sleep(250);
  };
  await arm(0);
  const pad = '#sound-pad-surface';
  await page.waitFor("!!document.querySelector('#sound-pad-surface')?.offsetWidth");
  const r = await page.box(pad);
  await fake.clearCommands();
  await page.mouse('mousePressed', r.x, r.y);
  await page.mouse('mouseMoved', r.x+22, r.y+20, {held:true});
  await sleep(200);
  await arm(1);
  await page.mouse('mouseMoved', r.x-28, r.y-20, {held:true});
  await page.mouse('mouseReleased', r.x-28, r.y-20);
  await sleep(350);
  const moves = async () => (await fake.messages('soundFields')).filter(m => m.action.kind === 'controls' && 'pad_x' in m.action.values);
  const first = await moves();
  assert.ok(first.length && first.every(m => m.action.track === 0), 'one drag only changes the track it began on: '+JSON.stringify(first));
  await page.click(r.x-20, r.y+15); await sleep(250);
  assert.equal((await moves()).at(-1).action.track, 1, 'a fresh gesture changes the new track');
  console.log('ok a pad drag stays on one track when both use Studio Piano');

  // Move a live patch, change gear twice and abandon the sweep. Its raw
  // starting values should be the final engine command, even after lag.
  const dot = '#sound-pad-surface .sound-pad-point';
  const point = () => read(`(el=>[parseFloat(el.style.left)/100,1-parseFloat(el.style.top)/100])(document.querySelector('${dot}'))`);
  const beforePoint = await point(), at = await page.box(dot);
  const size = await read("document.querySelector('#sound-pad-surface').getBoundingClientRect().toJSON()");
  await fake.clearCommands();
  await page.mouse('mouseMoved', at.x, at.y);
  await page.mouse('mousePressed', at.x, at.y);
  for (const [distance, modifiers, expected] of [[12,0,12],[32,8,14],[28,0,10]]) {
    await page.mouse('mouseMoved', at.x+distance, at.y-distance, {held:true, modifiers});
    const now = await point();
    for (const [i, extent] of [[0,size.width],[1,size.height]])
      assert.ok(Math.abs((now[i]-beforePoint[i])*extent-expected)<.05, JSON.stringify({now,beforePoint,expected,extent}));
  }
  await page.key('Escape');
  await page.mouse('mouseMoved', at.x+40, at.y+10, {held:true});
  await page.mouse('mouseReleased', at.x+40, at.y+10);
  await sleep(500);
  const lastMove = (await moves()).at(-1).action;
  assert.equal(lastMove.track,1);
  assert.ok(Math.abs(lastMove.values.pad_x-beforePoint[0])<1e-6 && Math.abs(lastMove.values.pad_y-beforePoint[1])<1e-6);
  console.log('ok changing precision under a held pad, then Escape, restores the original patch');

  // A separate move made on Track 2 while Track 1's initial fields are
  // still being chosen must have its own destination and final position.
  await arm(0);
  const tracks = (await read('NoteDesktop.snapshot().soundFields.tracks')).map(() => ({}));
  await fake.set({soundFields:{tracks}, commandDelay:350});
  await sleep(300); await fake.clearCommands();
  await key('ArrowRight');
  await page.waitFor(`__fakeDesktop.messages('soundFields').some(m => m.action.kind === 'choose')`);
  await arm(1);
  await key('ArrowUp');
  await fake.set({commandDelay:0});
  await sleep(2100);
  const points = (await fake.messages('soundFields')).filter(m => m.action.kind === 'axes').map(m => m.action);
  for (const t of [0,1]) {
    const own = points.filter(a => a.track === t);
    for (const [i,field] of ['attitude','environment'].entries()) {
      const expected = Math.min(1, start[i] + (i === t ? .1 : 0));
      const actual = own.filter(a => a.field === field).at(-1)?.x;
      assert.ok(Math.abs(expected - actual) < 1e-9, 'separate square moves by track: '+JSON.stringify(points));
    }
  }
  console.log('ok independent square moves on two tracks while first choices are pending');
  console.log(JSON.stringify({accepted: true}));
});
