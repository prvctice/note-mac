// Signal copies a video into its texture only when the video has a picture the texture does not hold
// (scenes/gl/video-frames.ts): a 24 fps shot drawn at 60 fps is copied 24 times a second, not 60; a paused or seeking
// one is not copied again; a new shot and a file's video are copied at once. The same frames reach the texture.
// Pure Node on stand-ins (tests/lib/fake-media.mjs: a fake WebGL that records every call). Nothing is drawn or played.
//   node tests/picture-video-frames.mjs
import assert from 'node:assert/strict';
import {installFakeMedia} from './lib/fake-media.mjs';
import {createVideoFrameGate} from '../scenes/gl/video-frames.js';

const media = installFakeMedia();
const settle = () => new Promise(r => setTimeout(r, 0));

// ===== The gate itself.
{
  const v = {readyState: 2, paused: true, seeking: false, currentTime: 0};
  const g = createVideoFrameGate();
  assert.equal(g.fresh({readyState: 1}), false, 'nothing to copy before the first frame');
  assert.equal(g.fresh(v), true, 'a video not copied yet is fresh, paused or not');
  g.copied(v); assert.equal(g.fresh(v), false, 'paused at the same time: the texture holds its picture');
  v.currentTime = 2; v.seeking = true; assert.equal(g.fresh(v), false, 'seeking: not until it lands');
  v.seeking = false; assert.equal(g.fresh(v), true, 'landed at a new time: fresh'); g.copied(v);
  // Playing without frame callbacks: its time moving is a new picture.
  v.paused = false; v.currentTime = 2.01; assert.equal(g.fresh(v), true); g.copied(v); assert.equal(g.fresh(v), false);
  // Playing with frame callbacks: only a presented frame is a new picture, whatever the clock says.
  let cb = null; const w = {readyState: 2, paused: false, seeking: false, currentTime: 0, requestVideoFrameCallback(f) { cb = f; return 1; }};
  assert.equal(g.fresh(w), true, 'another video: fresh'); g.copied(w);
  w.currentTime = .01; assert.equal(g.fresh(w), false, 'the clock moved, no frame presented: the same picture');
  cb(); assert.equal(g.fresh(w), true, 'a presented frame: fresh'); g.copied(w); assert.equal(g.fresh(w), false);
  assert.equal(g.copies, 5);
  console.log('PASS the gate: new video, seek landing, time moving (no callbacks) or a presented frame (callbacks) are fresh; nothing else');
}

// ===== Signal: uploads of the shot on screen, per second of drawing at 60 fps.
{
  const {create} = await import('../scenes/signal/app-scene.js');
  const canvas = media.canvas(), before = media.videos.length, imagesBefore = media.images.length;
  const uploads = new Map();
  media.record = (name, args) => { if (name === 'texImage2D' && args.length === 6 && args[5]?.constructor?.name === 'FakeVideo') uploads.set(args[5], (uploads.get(args[5]) || 0) + 1); };
  const scene = create(canvas, () => ({signalSource: 'portfolio'}), {storage: {getItem: () => null, setItem() {}}});
  for (const image of media.images.slice(imagesBefore)) image.arrive();
  await scene.ready;
  scene.setActive(true);
  scene.frame(1 / 60);
  const [shown] = media.videos.slice(before).filter(v => v.src);
  shown.arrive(); // at its shot's start (Signal seeks there on loadedmetadata)
  const count = () => uploads.get(shown) || 0;
  scene.frame(1 / 60); await settle();
  assert.equal(shown.paused, false, 'the shot plays');
  assert.equal(count(), 1, 'the first frame of the shot is copied');
  // One second at 60 drawn frames; the video presents 24 new pictures (its clock moves only with them here: no callbacks).
  let n = count();
  for (let i = 1; i <= 60; i++) { if (Math.floor(i * 24 / 60) !== Math.floor((i - 1) * 24 / 60)) shown.currentTime += 1 / 24; scene.frame(1 / 60); }
  assert.equal(count() - n, 24, '24 new pictures in a second: 24 copies (was 60)');
  n = count();
  shown.pause(); for (let i = 0; i < 60; i++) scene.frame(1 / 60);
  assert.equal(count() - n, 0, 'paused: no copies (was one every frame)');
  shown.currentTime += 3; shown.seeking = true; for (let i = 0; i < 10; i++) scene.frame(1 / 60);
  assert.equal(count() - n, 0, 'seeking: no copies');
  shown.seeking = false; scene.frame(1 / 60); scene.frame(1 / 60);
  assert.equal(count() - n, 1, 'the landed seek is copied once');
  // A video file the player loads: copied at once, then only when its picture moves.
  const opened = scene.loadFile(new File([new Uint8Array(8)], 'take.mp4', {type: 'video/mp4'}));
  const file = media.videos.at(-1); file.arrive(); await opened;
  const fileCount = () => uploads.get(file) || 0;
  scene.frame(1 / 60); assert.equal(fileCount(), 1, 'the file\'s first picture is copied');
  for (let i = 0; i < 30; i++) scene.frame(1 / 60);
  assert.equal(fileCount(), 1, 'its picture did not move: not copied again (was every frame)');
  file.currentTime += .04; scene.frame(1 / 60); assert.equal(fileCount(), 2, 'it moved: copied');
  scene.dispose();
  console.log('PASS Signal copies its shot only when it has a new picture: 24 a second at 24 fps, none while paused or seeking');
}

// ===== Signal with presented-frame callbacks (WebKit, Chromium): the clock moving alone copies nothing.
{
  const {create} = await import('../scenes/signal/app-scene.js');
  const canvas = media.canvas(), before = media.videos.length, imagesBefore = media.images.length;
  // Videos made from here on announce presented frames.
  const made = media.videos.length;
  const callbacks = new Map();
  const realPush = media.videos.push.bind(media.videos);
  media.videos.push = v => { v.requestVideoFrameCallback = f => { callbacks.set(v, f); return 1; }; return realPush(v); };
  const uploads = new Map();
  media.record = (name, args) => { if (name === 'texImage2D' && args.length === 6 && args[5]?.constructor?.name === 'FakeVideo') uploads.set(args[5], (uploads.get(args[5]) || 0) + 1); };
  const scene = create(canvas, () => ({signalSource: 'portfolio'}), {storage: {getItem: () => null, setItem() {}}});
  for (const image of media.images.slice(imagesBefore)) image.arrive();
  await scene.ready; scene.setActive(true); scene.frame(1 / 60);
  const [shown] = media.videos.slice(before).filter(v => v.src);
  assert.ok(media.videos.length > made);
  shown.arrive(); scene.frame(1 / 60); await settle();
  const n = uploads.get(shown) || 0;
  for (let i = 1; i <= 60; i++) {
    shown.currentTime += 1 / 60;
    if (Math.floor(i * 24 / 60) !== Math.floor((i - 1) * 24 / 60)) { const f = callbacks.get(shown); callbacks.delete(shown); f?.(); }
    scene.frame(1 / 60);
  }
  assert.equal((uploads.get(shown) || 0) - n, 24, 'a presented frame each 1/24 s: 24 copies, though the clock moved every frame');
  media.videos.push = realPush;
  scene.dispose();
  console.log('PASS Signal with frame callbacks copies presented frames only');
}
media.record = null;
