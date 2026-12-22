// Media lifetimes can outlive a scene switch, a canceled permission prompt, or a new choice.
// No physical devices. Run with node tests/shimmer-camera.mjs after build:ts.
import assert from 'node:assert/strict';
import {ShimmerCamera} from '../src/input/shimmer-camera.js';
import {installFakeMedia} from './lib/fake-media.mjs';

const dom = installFakeMedia();
const media = new EventTarget();
globalThis.window = Object.assign(new EventTarget(), {setTimeout});
Object.defineProperty(navigator, 'mediaDevices', {value: media, configurable: true});
const cam = new ShimmerCamera(), tick = () => new Promise(r => setImmediate(r));
const devices = ['Front', 'Desk'].map(label => ({kind: 'videoinput', label, deviceId: 'private-' + label}));
let listed = devices, last, calls = 0;
media.enumerateDevices = async () => [{kind: 'audioinput', label: 'Mic', deviceId: 'mic'}, ...listed];
function stream(id) {
  const track = Object.assign(new EventTarget(), {readyState: 'live', label: id.slice(8), getSettings: () => ({deviceId: id}),
    stop() { this.readyState = 'ended'; }});
  const tracks = () => [track];
  return last = {track, getTracks: tracks, getVideoTracks: tracks};
}
const capture = async c => {
  calls++;
  assert.equal(c.audio, false);
  return stream(c.video.deviceId?.exact || devices[0].deviceId);
};
media.getUserMedia = capture;
const choose = label => cam.start(cam.state().devices.find(d => d.label === label).value);
const element = document.createElement;
document.createElement = tag => Object.assign(element(tag), {
  requestVideoFrameCallback(fn) { this.present = fn; return 1; },
  cancelVideoFrameCallback() { this.present = null; }
});
const frame = async () => {
  await tick();
  const video = dom.videos.at(-1);
  video.arrive();
  video.present();
  await tick();
};

await cam.start();
assert.equal(calls, 0, 'inactive scene cannot open a camera');
cam.setActive(true);
await cam.start();
await frame();
assert.equal(calls, 1, 'Camera starts the first device without a second click');
assert.equal(cam.state().phase, 'live');
assert.deepEqual(cam.state().devices.map(d => d.label), ['Front', 'Desk']);
assert.equal(cam.state().device, cam.state().devices[0].value);
assert.equal(cam.feed.id, 'private-Front');
assert.ok(!JSON.stringify(cam.state()).includes('private-'));
const front = last;
await choose('Desk');
await frame();
assert.equal(front.track.readyState, 'ended');
assert.equal(cam.feed.id, 'private-Desk');
const desk = last;
media.getUserMedia = async () => { throw new DOMException('busy', 'NotReadableError'); };
await choose('Front');
assert.ok(cam.state().error);
assert.equal(cam.feed.stream, desk, 'busy replacement leaves the live feed alone');
media.getUserMedia = capture;
await choose('Front');
assert.equal(cam.feed.stream, desk, 'new camera has no frame yet');
const waiting = last;
cam.setActive(false);
assert.deepEqual([desk.track.readyState, waiting.track.readyState], ['ended', 'ended']);
assert.equal(cam.feed, null);

cam.setActive(true);
// The system default may differ from the first item in the dropdown.
listed = [devices[1], devices[0]];
await cam.start();
await frame();
assert.equal(cam.feed.id, 'private-Desk');
assert.equal(cam.state().device, cam.state().devices[0].value);
listed = devices;
media.dispatchEvent(new Event('devicechange'));
await tick();
assert.equal(cam.feed.id, 'private-Desk', 'reordering the list does not switch a live feed');
cam.stop();

// A permission grant can reveal a different first device. Keep the discovery
// stream off Video Out, and release it before requesting the correct camera.
listed = [];
let discovery;
media.getUserMedia = async c => {
  if (!c.video.deviceId) {
    listed = [devices[1], devices[0]];
    return discovery = await capture(c);
  }
  assert.equal(discovery.track.readyState, 'ended');
  assert.equal(cam.feed, null);
  return capture(c);
};
await cam.start();
await frame();
assert.equal(cam.feed.id, 'private-Desk');
assert.equal(cam.state().device, cam.state().devices[0].value);
cam.stop();

media.getUserMedia = async () => { throw new DOMException('busy', 'NotReadableError'); };
await cam.start();
assert.equal(cam.state().phase, 'choose', 'a busy first camera leaves the dropdown available');
assert.ok(cam.state().error);
media.getUserMedia = capture;
await choose('Front');
await frame();
assert.equal(cam.feed.id, 'private-Front');
cam.stop();
console.log('PASS first camera selection, permission discovery, device reordering and busy camera recovery');

listed = [devices[0]];
let resolve;
media.getUserMedia = () => new Promise(r => resolve = r);
const permission = cam.start();
await tick();
cam.stop();
resolve(stream('private-Front'));
await permission;
assert.equal(last.track.readyState, 'ended', 'cancel wins even if the permission dialog succeeds later');
assert.equal(cam.state().phase, 'off');
media.getUserMedia = capture;
for (const event of ['mute', 'ended', 'pagehide']) {
  const opening = cam.start();
  await frame(); await opening;
  assert.equal(cam.state().phase, 'live');
  listed = devices;
  media.dispatchEvent(new Event('devicechange'));
  await tick();
  assert.equal(cam.state().devices.length, 2);
  (event === 'pagehide' ? window : last.track).dispatchEvent(new Event(event));
  assert.equal(cam.state().phase, 'off', event);
  assert.equal(last.track.readyState, 'ended', event);
  assert.deepEqual(cam.state().devices, []);
  listed = [devices[0]];
}
console.log('PASS Shimmer device discovery, busy input, cancellation, interruption and page exit');

// Only a front camera starts mirrored. Unknown capture cards and rear cameras keep
// their physical orientation, even when the previous feed was a built-in camera.
async function openCamera(label, facingMode) {
  const deviceId = 'private-' + label;
  listed = [{kind: 'videoinput', deviceId, label}];
  media.getUserMedia = async () => {
    const s = stream(deviceId);
    s.track.getSettings = () => ({deviceId, facingMode});
    return s;
  };
  const start = cam.start();
  await frame(); await start;
  assert.equal(cam.state().phase, 'live');
}
await openCamera('FaceTime HD Camera (Built-in)');
assert.equal(cam.mirror, true);
cam.setMirror(false);
cam.stop();
await openCamera('FaceTime HD Camera (Built-in)');
assert.equal(cam.mirror, false, 'manual choice retained');
cam.stop();
for (const [label, facing, expected] of [
  ['USB camera', 'user', true], ['Studio Display Camera', undefined, true],
  ['MacBook Pro Camera', undefined, true], ['Front Camera', 'environment', false],
  ['OBS Virtual Camera', undefined, false], ['iPhone Camera', undefined, false],
  ['FaceTime Desk View', undefined, false], ['HDMI capture', undefined, false]
]) {
  await openCamera(label, facing);
  assert.equal(cam.mirror, expected, label);
  cam.stop();
}
console.log('PASS Shimmer front camera detection and per-device mirror overrides');
