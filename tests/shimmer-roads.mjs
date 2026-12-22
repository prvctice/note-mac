// No camera or network. Run with node tests/shimmer-roads.mjs after build:ts.
import assert from 'node:assert/strict';
import {installFakeMedia} from './lib/fake-media.mjs';
import {ROADS, liveCredit, shuffleCredit} from '../src/input/shimmer-roads.js';
import {ShimmerCamera} from '../src/input/shimmer-camera.js';

const dom = installFakeMedia();
let time = 0, nextId = 0;
const timers = new Map();
globalThis.window = Object.assign(new EventTarget(), {
  setTimeout(fn, ms) { timers.set(++nextId, {fn, at: time + ms}); return nextId; }
});
globalThis.clearTimeout = id => timers.delete(id);
Object.defineProperty(performance, 'now', {value: () => time});
function advance(ms) {
  time += ms;
  for (const [id, task] of timers) if (task.at <= time) { timers.delete(id); task.fn(); }
}
let calls = 0, stopped = false;
const track = Object.assign(new EventTarget(), {getSettings: () => ({deviceId: 'private'}), stop() { stopped = true; }});
const devices = Object.assign(new EventTarget(), {
  enumerateDevices: async () => [{kind: 'videoinput', label: 'USB', deviceId: 'private'}],
  getUserMedia: async () => { calls++; return {getTracks: () => [track], getVideoTracks: () => [track]}; }
});
Object.defineProperty(navigator, 'mediaDevices', {value: devices});
const create = document.createElement;
document.createElement = tag => Object.assign(create(tag), {
  requestVideoFrameCallback(fn) { this.present = fn; return 1; },
  cancelVideoFrameCallback() { this.present = null; }
});
const c = new ShimmerCamera();
const open = id => { c.startRoad(id); return dom.videos.at(-1); };
function present(v) { v.arrive(); v.currentTime++; v.present(); }
c.startRoad('oslo');
c.setActive(true);
c.startRoad('https://example.org');
assert.equal(dom.videos.length, 0);
const first = open('bergen');
assert.equal(first.src, 'https://kamera.vegvesen.no/public/1229009_2/manifest.m3u8');
assert.ok(first.muted && first.playsInline && first.crossOrigin === 'anonymous');
assert.equal(c.feed, null);
assert.equal(c.state().phase, 'opening');
present(first);
assert.equal(c.state().phase, 'live');
assert.equal(c.sourceId, 'bergen');
const cancelled = open('oslo');
const late = cancelled.present;
assert.equal(c.feed.video, first);
open('bergen');
late();
assert.equal(cancelled.src, '');
assert.equal(c.state().road, 'bergen');
open('oslo').fail();
assert.equal(c.feed.video, first);
assert.ok(c.state().error);
const second = open('oslo');
assert.equal(second.src, 'https://kamera.vegvesen.no/public/0329034_1/manifest.m3u8');
present(second);
assert.equal(first.src, '');
assert.equal(c.sourceId, 'oslo');
assert.equal(c.state().error, '');
advance(20000);
present(second);
advance(5000);
assert.equal(c.feed.video, second);
advance(21000);
assert.equal(c.feed, null);
assert.equal(second.src, '');
assert.match(c.state().error, /Playing clips/);
assert.equal(c.state().road, '');
open('oslo');
advance(25000);
assert.equal(c.feed, null);
assert.equal(timers.size, 0);
const resumed = open('oslo');
present(resumed);
assert.equal(calls, 0);
await c.start();
assert.equal(calls, 1);
assert.equal(resumed.src, '');
present(dom.videos.at(-1));
assert.equal(c.sourceId, 'camera');
const afterCamera = open('bergen');
assert.equal(stopped, true);
assert.equal(c.feed, null);
present(afterCamera);
const pending = open('oslo');
window.dispatchEvent(new Event('pagehide'));
assert.equal(c.state().phase, 'off');
assert.equal(c.state().road, null);
assert.equal(afterCamera.src + pending.src, '');
assert.equal(timers.size, 0);
document.createElement = create;
const noCallbacks = open('oslo');
noCallbacks.arrive(); noCallbacks.currentTime++; noCallbacks.fire('timeupdate');
assert.equal(c.sourceId, 'oslo');
c.setActive(false);
assert.equal(noCallbacks.src, '');
assert.equal(timers.size, 0);
console.log('PASS Shimmer roads opt-in, switching, failure, timeout, retry, camera handoff and cleanup');

// Exercise the real catalogue, including provider changes, without contacting a camera.
const streets = ROADS.filter(r => 'mjpeg' in r);
assert.equal(new Set(ROADS.map(r => r.value)).size, ROADS.length);
assert.equal(new Set(streets.map(r => r.mjpeg)).size, streets.length);
assert.equal(liveCredit('https://example.org/'), null);
assert.equal(dom.images.length, 0);
const owners = new Set();
document.body = {append: frame => owners.add(frame)};
document.createElement = tag => {
  if (tag !== 'iframe') return create(tag);
  let img;
  const frame = {
    contentDocument: {createElement: create, body: {append: image => { img = image; }}},
    contentWindow: {stop() { img.stopped = true; }},
    remove() { owners.delete(frame); }
  };
  return frame;
};
dom.canvas = () => ({getContext: () => ({drawImage() {}, getImageData: () => ({data: new Uint8ClampedArray(4)})})});
c.setActive(true);
let previous = null;
for (const road of streets) {
  const credit = liveCredit(road.value);
  const source = new URL(road.mjpeg);
  assert.equal(source.protocol, 'https:');
  assert.match(source.pathname, /^\/[0-9a-f]{8}$/);
  assert.match(source.hostname, road.city === 'Keelung' ? /^cctv\.klcg\.gov\.tw$/ : /^tcnvr[13678]\.taichung\.gov\.tw$/);
  assert.ok(credit.label.startsWith(road.city));
  for (const required of [road.camera, road.mjpeg, road.label, road.city + ' City Government', 'Open Government Data License']) {
    assert.ok(credit.text.includes(required), required);
  }
  const playing = c.state().playingRoad;
  c.startRoad(road.value);
  const img = dom.images.at(-1);
  assert.equal(img.src, road.mjpeg);
  assert.equal(img.crossOrigin, 'anonymous');
  assert.equal(img.referrerPolicy, 'no-referrer');
  assert.equal(c.state().playingRoad, playing, 'retain previous video and attribution until first frame');
  img.arrive();
  assert.equal(c.state().playingRoad, road.value);
  assert.equal(c.feed.video.height, road.city === 'Keelung' ? 864 : 1080);
  if (previous) assert.ok(previous.stopped);
  assert.equal(owners.size, 1);
  previous = img;
}
c.startRoad('keelung');
dom.images.at(-1).fail();
assert.equal(c.state().playingRoad, streets.at(-1).value);
assert.ok(c.state().error);
advance(13000);
assert.equal(c.feed, null, 'a frozen MJPEG stream times out');
assert.ok(previous.stopped);
assert.equal(owners.size, 0);
c.startRoad('fengjia');
dom.images.at(-1).arrive();
c.setActive(false);
assert.ok(dom.images.at(-1).stopped);
assert.equal(owners.size, 0);
assert.equal(timers.size, 0);
assert.equal(calls, 1, 'street feeds never start the webcam');
console.log('PASS location credits, MJPEG framing, switching, frozen stream and cleanup for', streets.length, 'street feeds');

// Give the fake clock actual frame changes to distinguish 30-second switches
// from the frozen-camera watchdog. A full round should cover every street once.
dom.canvas = () => ({getContext: () => ({drawImage() {}, getImageData: () => ({data: [time]})})});
const elapse = ms => { while (ms > 0) { const step = Math.min(ms, 150); advance(step); ms -= step; } };
const currentImage = () => dom.images.at(-1);
const credit = shuffleCredit();
assert.equal(credit.label, 'Keelung + Taichung · OGDL 1.0');
assert.ok(credit.text.includes('Open Government Data License') && credit.text.includes('https://data.gov.tw/en/license'));
for (const r of streets) assert.ok(credit.text.includes(r.camera) && credit.text.includes(r.city + ' City Government'));
c.setActive(true);
c.shuffleCameras(true);
assert.equal(c.state().phase, 'off', 'shuffle only runs in Live');
c.startRoad('keelung');
c.shuffleCameras(true);
currentImage().arrive();
let last = null;
for (let round = 0; round < 2; round++) {
  const seen = new Set();
  for (const _ of streets) {
    const id = c.state().playingRoad;
    assert.notEqual(id, last);
    assert.ok(c.state().shuffling && streets.some(r => r.value === id));
    assert.ok(!seen.has(id));
    seen.add(id);
    last = id;
    elapse(29999);
    assert.equal(c.state().phase, 'live');
    elapse(1);
    assert.equal(c.state().phase, 'opening');
    assert.equal(c.state().playingRoad, id);
    assert.equal(owners.size, 2);
    currentImage().arrive();
    assert.equal(owners.size, 1);
  }
}
const held = c.state().playingRoad;
elapse(30000);
currentImage().fail();
assert.equal(c.state().playingRoad, held);
assert.ok(c.state().shuffling && c.state().error);
elapse(1000);
assert.equal(c.state().phase, 'opening');
const cancelledImage = currentImage();
c.shuffleCameras(false);
assert.ok(cancelledImage.stopped);
cancelledImage.arrive();
elapse(31000);
assert.equal(c.state().playingRoad, held);
assert.equal(c.state().phase, 'live');
assert.equal(c.state().error, '');
c.shuffleCameras(true);
const manual = open('oslo');
manual.arrive(); manual.currentTime++; manual.fire('timeupdate');
assert.equal(c.state().shuffling, false);
assert.equal(owners.size, 0);
c.shuffleCameras(true);
assert.equal(c.state().playingRoad, 'oslo', 'a manual view stays until the first city frame');
currentImage().arrive();
assert.equal(manual.src, '');
assert.ok(streets.some(r => r.value === c.state().playingRoad));
currentImage().fail();
elapse(1000);
currentImage().arrive();
assert.equal(c.state().phase, 'live', 'recover when the current camera disconnects');
c.setActive(false);
elapse(31000);
assert.equal(owners.size, 0);
assert.equal(timers.size, 0);
assert.equal(calls, 1);
console.log('PASS two city shuffle rounds, 30-second timing, retries, stop, manual selection and leaving Live');
