// Desktop Library songs remember manual Tracks navigation. The fake host boots a fresh Rust looper on each launch.
// Muted headless Chrome with an isolated profile. Run with node tests/desktop-ui/song-view.mjs after npm run build.
import assert from 'node:assert/strict';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const song = {version: 3, length: 128, instruments: ['note-electric-piano'], kinds: ['midi'],
  layers: [{track: 0, span: [0, 128], notes: [{midi: 60, beat: 0, duration: .5, velocity: .7}]}]};
await withDesktopPage(async ({page, fake, errors}) => {
  const wait = (test, what) => page.waitFor(test, {what, timeout: 8000});
  const press = async selector => {
    await wait(`(b => { const r = b?.getBoundingClientRect();
      return r?.width && b.contains(document.elementFromPoint(r.x + r.width/2, r.y + r.height/2)); })(document.querySelector(${JSON.stringify(selector)}))`, selector + ' ready');
    await page.clickOn(selector);
  };
  const current = id => wait(`document.querySelector('.lib-row.lit')?.dataset.songId === '${id}' &&
    !document.querySelector('.lib-tools > button')?.disabled`, id + ' open');
  const view = () => page.eval(`({zoom: __vizi.timeline.zoom, beat: __vizi.timeline.beatAt(2)})`);
  const check = async ({zoom, beat}, what) => {
    await wait(`__vizi.timeline.zoom === ${zoom} && Math.abs(__vizi.timeline.beatAt(2) - ${beat}) < 1e-6`, what);
    await wait(`(() => { const t = __vizi.timeline, {min,max} = t.zoomRange;
      return +document.querySelector('.tracks-zoom-slider').value === Math.round(Math.log(t.zoom/min) / Math.log(max/min) * 1000); })()`, 'slider matches restored zoom');
    assert.equal(await page.eval('__vizi.timeline.follow'), true, 'Follow is still on');
    assert.equal(await page.eval('__vizi.looper.position'), 0, 'recall never seeks');
    assert.equal(await page.eval('__vizi.timeline.selection().kind'), null, 'selection stays behind');
  };
  const load = async () => {
    await fake.set({loop: song});
    await wait('__vizi.looper.length === 128', 'music in the active song');
  };
  const navigate = async delta => {
    const {x, y} = await page.box('.note-timeline-canvas');
    await page.mouse('mouseWheel', x, y, {deltaX: 0, deltaY: delta, modifiers: 4, button: 'none', clickCount: 0});
    await wait('__vizi.timeline.zoom > 1', 'wheel zoom');
    const before = await view();
    await page.mouse('mouseWheel', x, y, {deltaX: 900, deltaY: 0, button: 'none', clickCount: 0});
    await wait(`__vizi.timeline.beatAt(2) > ${before.beat + 4}`, 'manual pan away from the playhead');
    return view();
  };
  await load();
  await press('#tracks-toggle');
  await wait(`document.body.classList.contains('tracks-open')`, 'Tracks open');
  await press('#library-toggle');
  await current('song-1');
  await wait(`Math.abs(document.querySelector('#side-panel').getBoundingClientRect().left - 14) < 1`, 'Library docked');
  const original = await page.eval('__fakeDesktop.looper.snapshot()');
  const first = await navigate(-100);
  await page.eval("__vizi.timeline.select({kind:'track', track:0})");
  assert.equal(await page.eval('__vizi.timeline.selection().kind'), 'track');
  await press('.lib-tools > button');
  await current('song-2');
  await check({zoom: 1, beat: 0}, 'new song starts at the default view');
  await load();
  const second = await navigate(-50);
  assert.notEqual(first.zoom, second.zoom);
  const open = async (id, expected) => {
    await press(`.lib-row[data-song-id="${id}"] > .main`);
    await current(id);
    await check(expected, id + ' remembered its own view');
  };
  await open('song-1', first);
  assert.deepEqual(await page.eval('__fakeDesktop.looper.snapshot()'), original, 'music unchanged');
  await open('song-2', second);
  await open('song-1', first);
  assert.deepEqual(await fake.messages('edit'), []);
  assert.deepEqual((await fake.messages('loop')).filter(m => m.action === 'locate'), []);
  // Follow resumes when play begins. Its scrolling must not replace the view chosen by hand.
  await fake.send({type: 'loop', action: 'play'});
  await wait('__vizi.timeline.beatAt(2) < 1', 'Follow resumes at the playhead');
  await fake.send({type: 'loop', action: 'stop'});
  // A fresh host each time. The Library can arrive before storage has loaded the music.
  for (let n = 1; n <= 2; n++) {
    await page.eval(`sessionStorage.setItem('fake-desktop:next-launch', JSON.stringify({storage: {loading: true}}))`);
    if (n === 2) {
      await press('#tracks-toggle');
      await wait(`!document.body.classList.contains('tracks-open')`, 'Tracks closed');
    }
    await fake.boot({mute: true});
    await fake.set({loop: song, storage: {loading: false}});
    await wait('__vizi.looper.length === 128', 'music restored on launch');
    if (n === 2) {
      await wait(`!document.body.classList.contains('tracks-open')`, 'Tracks stayed closed');
      await press('#tracks-toggle');
    }
    await check(first, 'manual view restored on launch ' + n);
    assert.deepEqual(await fake.messages('edit'), []);
    assert.deepEqual((await fake.messages('loop')).filter(m => m.action === 'locate'), []);
  }
  assert.deepEqual(errors, []);
  console.log('ok: two Library songs recall their own zoom and beat, Follow resumes, two fresh launches, no edits or seek');
}, {mute: true});
