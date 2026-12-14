// The desktop note bus's pending note-ons, headless (tests/lib/fake-desktop.mjs; muted headless Chrome, its own $TMPDIR
// profile, no app window, no sound). A note-on the native side never received (its IPC call rejected, as when the
// session stops mid-queue) gets no voiceOn and no voiceRefused, so the page must drop its pending request itself:
// otherwise the next voiceOn for that pitch binds the stale request, and the real one waits forever as the pitch's
// "current" voice with no identity (src/desktop/bus.ts).
//
//   node tests/desktop-ui/note-bus.mjs          (needs a build: npm run build)
import assert from 'node:assert/strict';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake}) => {
  const read = expression => page.eval(expression);
  const sent = async () => (await fake.commands()).filter(c => c.name === 'desktop_command' && c.args.message.type === 'on').length;

  // The native side refuses to receive the first note-on.
  await fake.set({rejectNoteOns: 1});
  const before = await sent();
  await read(`void window.__vizi.bus.on({source: 'facade', midi: 60, velocity: 0.7})`);
  await page.waitFor(`window.__fakeDesktop.state().rejectNoteOns === 0`, {what: 'the refused note-on'});
  assert.equal(await sent(), before + 1, 'the page sent the note-on once');
  assert.equal(await read(`window.__vizi.bus.voiceAt(60) ?? null`), null, 'a note the native side never received has no voice');

  // The next press of the same pitch is received and sounds: its voice is its own, bound to the native voice.
  await read(`void window.__vizi.bus.on({source: 'facade', midi: 60, velocity: 0.7})`);
  await page.waitFor(`window.__vizi.bus.held.get(60)?.voices.get('player') !== undefined`, {what: 'the voiceOn'});
  assert.equal(await read(`typeof window.__vizi.bus.voiceAt(60)?.startAt`), 'number',
    'the current voice is the bound one, not an unbound request left behind the stale one');
  assert.equal(await read(`window.__vizi.bus.voiceAt(60) === window.__vizi.bus.held.get(60).voices.get('player')`), true);

  // Releasing it ends it; nothing for that pitch is left pending.
  await read(`void window.__vizi.bus.off({source: 'facade', midi: 60})`);
  await page.waitFor(`!window.__vizi.bus.held.get(60)?.voices.size`, {what: 'the voiceOff'});
  assert.equal(await read(`window.__vizi.bus.voiceAt(60) ?? null`), null, 'no stale request is current after the release');
  console.log('PASS desktop note bus: a refused note-on is withdrawn; the next press binds its own voice.');
});
