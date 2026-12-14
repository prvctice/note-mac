// The open song's first-take time (src/desktop/songs.ts, watch()), headless on the fake desktop host
// (tests/lib/fake-desktop.mjs) in muted headless Chrome with its own $TMPDIR profile. No app window, no sound.
// It is stamped when the open song's music first appears, never while the session is still starting (its saved loop
// restoring: storage loading is part of the published phase) and never for a song that already held music when the
// session became ready.
//
//   node tests/desktop-ui/songs-first-take.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {SONG, withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake, errors}) => {
  const first = () => page.eval(`(s => s.songs.find(x => x.id === s.current).firstTake)(window.__fakeDesktop.state().songs)`);
  await sleep(800);
  assert.equal(await first(), null, 'a new song has no first take');
  // Music that arrives while the session still starts (its saved loop restoring) is not a first take.
  // (The native side publishes the session as starting while its storage loads: Health.phase.)
  await fake.set({storage: {loading: true}, health: {phase: 'starting', ready: false}}); await sleep(400);
  await fake.set({loop: SONG}); await sleep(800);
  assert.equal(await first(), null, 'music restored while starting is not a first take');
  await fake.set({storage: {loading: false}, health: {phase: 'ready', ready: true}}); await sleep(800);
  assert.equal(await first(), null, 'a song that held music when the session became ready is not stamped');
  // Cleared, then music again: that is its first take.
  await fake.send({type: 'loop', action: 'clear'}); await sleep(800);
  assert.equal(await first(), null);
  await fake.set({loop: SONG});
  await page.waitFor(`(s => s.songs.find(x => x.id === s.current)?.firstTake != null)(window.__fakeDesktop.state().songs)`, {timeout: 6000, what: 'the first take stamped'});
  assert.deepEqual(errors, []);
  console.log('ok songs: the first-take time is stamped when music first appears, not while starting, not for music it opened with');
});
