// Shimmer and Signal live sources in the desktop page. Two moving canvas streams stand in for cameras.
// Read the actual rendered pixels through Video Out. No camera, microphone or second display needed.
// Without the film clips, what plays or films them is left out, and said so; the cameras are tested all the same.
//   node tests/desktop-ui/shimmer-camera.mjs [--shots <dir>]
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {sleep} from '../lib/browser.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {filmFrames} from '../lib/film-page.mjs';
import {hasFootage} from '../lib/footage.mjs';

const at = process.argv.indexOf('--shots');
const shots = at >= 0 ? resolve(process.argv[at + 1]) : null;
if (shots) mkdirSync(shots, {recursive: true});

// Runs inside the test page. Only the acquisition API is faked. Video playback, texture
// uploads, the shader passes, keyboard events and track stop all run as they do in the app.
function installCameras() {
  const cameras = ['Built-in camera', 'Studio USB'].map((label, i) => ({kind: 'videoinput', label, deviceId: 'cam' + i}));
  const test = window.cameraTest = {calls: [], tracks: [], deny: false, firstColour: '#f54024'};
  const media = new EventTarget();
  Object.defineProperty(navigator, 'mediaDevices', {value: media});
  media.enumerateDevices = async () => test.tracks.length ? cameras : [{kind: 'videoinput', label: '', deviceId: ''}];
  media.getUserMedia = async constraints => {
    test.calls.push(constraints);
    if (test.deny) throw new DOMException('Permission denied', 'NotAllowedError');
    const id = constraints.video.deviceId;
    const device = cameras.find(c => c.deviceId === (id?.exact || id || 'cam0'));
    if (!device) throw new DOMException('Unknown camera', 'NotFoundError');
    const canvas = document.createElement('canvas');
    canvas.width = 640; canvas.height = 480;
    const ctx = canvas.getContext('2d');
    const stream = canvas.captureStream(24), track = stream.getVideoTracks()[0];
    test.tracks.push(track);
    Object.defineProperty(track, 'label', {value: device.label});
    const settings = track.getSettings.bind(track);
    track.getSettings = () => ({...settings(), deviceId: device.deviceId, facingMode: device === cameras[0] ? 'user' : 'environment'});
    let tick = 0;
    const paint = () => {
      if (track.readyState === 'ended') return;
      // Different left and right halves to verify actual input switching and mirroring.
      ctx.fillStyle = device === cameras[0] ? test.firstColour : '#205eef'; ctx.fillRect(0, 0, 320, 480);
      ctx.fillStyle = '#24df6b'; ctx.fillRect(320, 0, 320, 480);
      ctx.fillStyle = '#fff2b8';
      for (let i = 0; i < 100; i++) {
        ctx.beginPath();
        ctx.arc(320 + 68 * Math.sin(tick * .05 + i), (11 * i + tick) % 480, 1 + i % 5, 0, Math.PI * 2);
        ctx.fill();
      }
      tick++;
      requestAnimationFrame(paint);
    };
    paint();
    return stream;
  };

  // Sample the two broad colour patches in the output that a projector would receive.
  test.colours = () => new Promise(resolve => {
    const channel = new BroadcastChannel('note.scene.pixels.v1');
    const timer = setTimeout(() => { channel.close(); resolve(''); }, 2000);
    channel.onmessage = ({data: {image}}) => {
      clearTimeout(timer); channel.close();
      if (!image) { resolve(''); return; }
      const colour = fraction => {
        const i = 4 * (Math.floor(image.height / 2) * image.width + Math.floor(fraction * image.width));
        const [r, g, b] = image.data.subarray(i, i + 3);
        return r > 180 && b < 100 ? 'red' : g > 180 && r < 100 ? 'green' : b > 180 && r < 100 ? 'blue' : '?';
      };
      resolve(colour(.20) + ' ' + colour(.80));
    };
    channel.postMessage({kind: 'pull', token: 1, high: false});
  });
}

const footage = hasFootage('scenes/signal/assets/', 'filming Shimmer, and Signal playing its own clips');

await withDesktopPage(async ({page, errors, launched}) => {
  const read = e => page.eval(e);
  const shot = async name => {
    if (!shots) return;
    const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(resolve(shots, name + '.png'), Buffer.from(data, 'base64'));
  };
  const state = '__vizi.shell.visual.state().camera', stats = "__vizi.sceneStats('shimmer')";
  const source = '#side-panel .vis-source [role=radio]';
  const camera = source + ':nth-of-type(2)', clips = source + ':first-of-type';
  const scene = id => '#side-panel .vis-row[data-scene-id=' + id + '] > button.main';
  const live = () => page.waitFor(`${state}?.phase === 'live' && ${stats}?.clip === 'camera'`, {what: 'live frames in Shimmer'});
  const colours = async primary => {
    const expected = await read(`${state}.mirror`) ? 'green ' + primary : primary + ' green';
    await page.waitFor(`cameraTest.colours().then(got => got === '${expected}')`, {what: expected + ' in Video Out'});
  };
  await read(`(${installCameras.toString()})()`);
  await sleep(1000);
  await page.clickOn('#scene-browse');
  await page.waitFor(`__vizi.sidePanel.shows('visual') === 'docked'`);
  await sleep(700);
  await page.clickOn(scene('shimmer'));
  await page.waitFor(`${state}?.phase === 'off' && ${stats}?.clip && document.querySelector('${camera}') != null`);
  assert.equal(await read('cameraTest.calls.length'), 0, 'choosing Shimmer alone leaves cameras off');
  const choose = async label => {
    await page.waitFor(`${state}.phase === 'choose' || ${state}.phase === 'live'`);
    await page.clickOn('.vis-camera');
    const item = '.kit-pop [role=menu] [data-label="' + label + '"]';
    await page.waitFor(`!!document.querySelector('${item}')`);
    if (label === 'Studio USB') await shot('camera-menu');
    await page.clickOn(item);
  };
  const firstCamera = async () => {
    await page.waitFor(`${state}.device === ${state}.devices[0]?.value &&
      document.querySelector('.vis-camera').textContent.trim() === 'Built-in camera'`,
      {what: 'first camera selected in the dropdown'});
  };
  await page.clickOn(camera);
  await live();
  await firstCamera();
  assert.equal(await read('cameraTest.calls.length'), 1, 'the first permission stream is reused');
  assert.equal(await read(state + '.mirror'), true, 'the front camera starts mirrored');
  await colours('red');
  // A frozen first frame would pass the first check. Change the same stream while it is on screen.
  await read("cameraTest.firstColour = '#205eef'");
  await colours('blue');
  await read("cameraTest.firstColour = '#f54024'");
  await colours('red');
  // A video export cannot replay a camera: it says so, films the clips, and the camera is still live afterwards.
  await read(`window.NoteDesktop.menu('export-video'), true`);
  await page.waitFor(`document.querySelector('.kit-pop [data-kit=menuitem]')?.dataset.label === 'Uses clips, not live video'`, {what: 'the export step names the clips'});
  await shot('export-step');
  await page.key('Escape'); await sleep(200);
  if (footage) {
    const filmed = await filmFrames(page, .5, stats + '.clip');
    assert.ok(filmed.every(f => f.at === 'c03-1'), 'the film shows the clips: ' + filmed[0].at);
  }
  await live();
  await colours('red');
  assert.equal(await read('cameraTest.calls.length'), 1, 'the camera stayed open under the film');
  await page.waitFor(`${state}.devices.some(d => d.label === 'Studio USB')`);
  await choose('Studio USB');
  await page.waitFor(`cameraTest.tracks.length === 2 && cameraTest.tracks[0].readyState === 'ended'`);
  await live();
  await colours('blue');
  const mirror = await read(`${state}.mirror`);
  assert.equal(mirror, false, 'the other camera starts unmirrored');
  await page.clickOn('.vis-mirror');
  await page.waitFor(`${state}.mirror === ${!mirror} && document.querySelector('.vis-mirror').getAttribute('aria-pressed') === '${!mirror}'`);
  await colours('blue');
  assert.equal(await read('cameraTest.calls.length'), 2, 'mirroring keeps the same stream');
  await shot('camera-live');

  await page.keyDown('a');
  await page.waitFor(`${stats}.gusts > 0 && ${stats}.treat > .5 && ${stats}.clip === 'camera'`, {what: 'Shimmer reacts to a held key'});
  await shot('camera-playing');
  await page.keyUp('a');
  await page.waitFor(`${stats}.gusts === 0`);
  await page.clickOn(clips);
  await page.waitFor(`${state}.phase === 'off' && cameraTest.tracks[1].readyState === 'ended' && ${stats}.clip !== 'camera'`);
  await page.clickOn(camera);
  await live();
  await firstCamera();
  await choose('Studio USB');
  await live();
  assert.equal(await read(state + '.mirror'), true, 'the player’s adjustment survives reconnecting this camera');
  await colours('blue');
  await page.clickOn(scene('cloud'));
  await page.waitFor(`__vizi.sceneWorld === 'cloud' && cameraTest.tracks.every(t => t.readyState === 'ended')`);
  await read('cameraTest.deny = true');
  await page.clickOn(scene('shimmer'));
  await page.waitFor(`${state}?.phase === 'off' && document.querySelector('${camera}') != null`);
  assert.equal(await read('cameraTest.calls.length'), 4, 'returning to a warm Shimmer scene keeps the camera off');
  await page.clickOn(camera);
  await page.waitFor(`${state}.phase === 'off' && !!${state}.error && ${stats}.clip !== 'camera'`, {what: 'permission denied, original clips still playing'});
  await shot('camera-denied');
  assert.ok(await read('cameraTest.calls.every(c => c.audio === false && c.video)'), 'camera-only requests');
  // Signal has its own source controller. Verify its rendered pixels change while
  // the same camera is open, then exercise both ways to release that stream.
  const signal = "document.getElementById('signal-canvas')?.dataset";
  const calls = await read('cameraTest.calls.length');
  await read('cameraTest.deny = false');
  await page.clickOn(scene('signal'));
  await page.waitFor(`__vizi.sceneWorld === 'signal' && ${state}?.available && ${state}.phase === 'off'${footage ? ` && ${signal}?.footage === 'true'` : ''}`,
    {what: 'Signal starts with its own clips'});
  assert.equal(await read('cameraTest.calls.length'), calls, 'switching to Signal never opens a camera');
  const signalLive = () => page.waitFor(`${state}.phase === 'live' && ${signal}?.source === 'camera'`, {what: 'live frames in Signal'});
  await page.clickOn(camera);
  await signalLive();
  await firstCamera();
  assert.equal(await read(state + '.mirror'), true, 'Signal mirrors a front camera');
  await colours('red');
  await read("cameraTest.firstColour = '#205eef'");
  await colours('blue');
  await page.clickOn('.vis-mirror');
  await page.waitFor(`!${state}.mirror`);
  await colours('blue');
  assert.equal(await read('cameraTest.calls.length'), calls + 1, 'Signal keeps the stream through frame and mirror changes');
  await shot('signal-camera');
  await page.clickOn(clips);
  await page.waitFor(`${state}.phase === 'off' && cameraTest.tracks.every(t => t.readyState === 'ended') &&
    ${signal}?.source?.startsWith('Mosh mix')${footage ? ` && ${signal}.footage === 'true'` : ''}`, {what: 'Signal releases the camera and resumes its own footage'});
  if (footage) {
    const resumedAt = await read(`${signal}.mediaTime`);
    await page.waitFor(`${signal}.mediaTime !== '${resumedAt}'`, {what: 'the restored Signal footage plays'});
  }
  await read("cameraTest.firstColour = '#f54024'");
  await page.clickOn(camera);
  await signalLive();
  await firstCamera();
  await colours('red');
  await page.clickOn(scene('shimmer'));
  await page.waitFor(`__vizi.sceneWorld === 'shimmer' && ${state}?.available && ${state}.phase === 'off' &&
    cameraTest.tracks.every(t => t.readyState === 'ended')`, {what: 'leaving Signal releases the camera'});
  console.log('PASS Signal camera, moving Video Out, mirror, ' + (footage ? 'clip recovery ' : '') + 'and scene exit');
  // The popped-out controls address the same camera. The main window owns the stream.
  await read('cameraTest.deny = false');
  await page.clickOn('#side-panel-pop-out');
  await page.waitFor("__vizi.sidePanel.shows('visual') === 'floating'");
  const panel = await openPanelWindow(launched, 'visual', {}, {}, "!!document.querySelector('#side-panel:not([hidden]) .vis-source')");
  await panel.clickOn(camera);
  await live();
  await panel.waitFor("document.querySelector('.vis-camera')?.textContent.trim() === 'Built-in camera'");
  await panel.clickOn('.vis-camera');
  const item = '.kit-pop [role=menu] [data-label="Studio USB"]';
  await panel.waitFor(`!!document.querySelector('${item}')`);
  await panel.clickOn(item);
  await live();
  await colours('blue');
  await panel.waitFor("document.querySelector('.vis-mirror')?.offsetWidth > 0");
  await panel.waitFor("document.querySelector('.vis-mirror').getAttribute('aria-pressed') === 'true'");
  await panel.clickOn('.vis-mirror');
  await page.waitFor(`!${state}.mirror`);
  await colours('blue');
  await panel.clickOn(clips);
  await page.waitFor(`${state}.phase === 'off' && cameraTest.tracks.every(t => t.readyState === 'ended')`);
  panel.close();
  assert.deepEqual(errors, []);
  console.log('PASS Shimmer camera selection, Video Out pixels, mirror, key response, release and denial');
});
