// The footage scenes' clip sequencing (docs/architecture.md, "State and phases"): a next clip or shot that cannot load (a
// 404, a decode error, a dropped connection on the web) is skipped for the one after it, instead of the picture
// stopping on a still for good. Shimmer (scenes/shimmer/app-scene.ts): its deck's phase is published in stats
// (clipPhase: playing / preloading / jumping / dissolving) and the clips it skipped in stats.skipped. Signal
// (scenes/signal/app-scene.ts): a shot whose video fails is stepped over (canvas.dataset.skipped counts them).
// Only lifecycle: what the scenes draw is not looked at (a fake WebGL takes every call).
// Pure Node on stand-ins (tests/lib/fake-media.mjs).
//   node tests/scene-clip-deck.mjs
import assert from 'node:assert/strict';
import {installFakeMedia} from './lib/fake-media.mjs';

const media = installFakeMedia();
const {create} = await import('../scenes/shimmer/app-scene.js');
const settle = () => new Promise(r => setTimeout(r, 0));

// Shimmer: three clips, five seconds each; the second one's poster and video both fail.
{
  const canvas = media.canvas();
  const host = {canvas, settings: () => ({}), notes: () => null, expression: () => null, tempo: () => 100, quality: {scale: 1, cap: () => 1}, surface: null, signal: null, contexts: 'replace'};
  const scene = create(host, {clips: ['a', 'b', 'c'], clipSeconds: 5, mediaBase: 'file:///clips/'});
  const clip = id => ({video: media.videos.find(v => v.src.endsWith('/' + id + '.mp4') && v.src), image: media.images.find(i => i.src.endsWith('/' + id + '.jpg'))});
  const a = clip('a'); a.image.arrive(); a.video.arrive();
  await scene.ready;
  scene.setActive(true);
  const seen = new Set(), phases = new Set();
  for (let i = 0; i < 4 * 30; i++) {
    scene.frame(.25);
    // Each clip that opens arrives (or fails) as the browser would answer it.
    for (const id of ['b', 'c', 'a']) {
      const c = clip(id);
      if (c.video && c.video.readyState === 0 && !c.video.error) { if (id === 'b') { c.image?.fail(); c.video.fail(); } else { c.image?.arrive(); c.video.arrive(); } }
    }
    await settle();
    seen.add(String(scene.stats.clip).split(' ')[0]);
    if (scene.stats.clipPhase) phases.add(scene.stats.clipPhase);
  }
  assert.ok(seen.has('c'), 'the clip after the one that failed comes in (seen: ' + [...seen].join(', ') + ')');
  assert.ok(!seen.has('b'), 'the failed clip never shows');
  assert.ok(scene.stats.skipped >= 1, 'the skipped clip is counted');
  for (const p of ['playing', 'preloading', 'dissolving']) assert.ok(phases.has(p), 'the deck publishes its phase: ' + p);
  // A jump asked for goes through the jumping phase.
  scene.actions.clip(1); scene.frame(.016); await settle();
  assert.equal(scene.stats.clipPhase, 'jumping');
  scene.dispose();
}
console.log('PASS Shimmer skips a clip that cannot load and publishes its deck\'s phase');

// Signal: the next shot's video fails while a cut to it is wanted; the shot after it is cut to instead.
{
  const {create: signal} = await import('../scenes/signal/app-scene.js');
  const {SHOTS} = await import('../scenes/signal/shots.js');
  const canvas = media.canvas();
  const before = media.videos.length;
  const scene = signal(canvas, () => ({signalSource: 'portfolio'}), {storage: {getItem: () => null, setItem() {}}});
  await scene.ready;
  scene.setActive(true);
  scene.frame(1 / 60);
  const videos = () => media.videos.slice(before).filter(v => v.src);
  // The shot on screen and the preloaded next one.
  const [shown, next] = videos();
  assert.ok(shown && next, 'Signal opened its shot and preloaded the next one');
  const start = Number(/shot (\d+) of/.exec(canvas.dataset.source)[1]);
  shown.arrive();
  // The shot on screen reaches its end: a cut to the next is wanted; the next one fails.
  shown.currentTime = 1e6; scene.frame(1 / 60);
  next.fail(); await settle();
  for (let i = 0; i < 10; i++) {
    for (const v of videos()) if (v !== next && v !== shown && v.readyState === 0 && !v.error) v.arrive();
    scene.frame(1 / 60); await settle();
  }
  const now = Number(/shot (\d+) of/.exec(canvas.dataset.source)[1]);
  assert.equal(now, start + 2, 'the shot after the failed one is cut to (shot ' + start + ' -> ' + now + ')');
  assert.equal(canvas.dataset.skipped, '1', 'the skipped shot is counted');
  assert.ok(SHOTS.length > 2);
  scene.dispose();
}
console.log('PASS Signal steps over a shot that cannot load');
