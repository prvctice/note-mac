// node tests/desktop-ui/video-folder.mjs (ffmpeg and a built desktop page)
// Use a real directory selection. Only the OS chooser is handled by DevTools.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {sleep} from '../lib/browser.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {filmFrames} from '../lib/film-page.mjs';

async function selectFolder(page, control, path) {
  assert.ok(await page.eval("document.querySelector('.vis-files').webkitdirectory"));
  await page.send('Page.setInterceptFileChooserDialog', {enabled: true});
  const chooser = page.once('Page.fileChooserOpened', 5000);
  await page.clickOn(control);
  const {backendNodeId} = await chooser;
  await page.send('DOM.setFileInputFiles', {backendNodeId, files: [path]});
  await page.send('Page.setInterceptFileChooserDialog', {enabled: false});
}

async function checkFolderInfo(page, visible) {
  const info = await page.eval(`(() => {
    const hint = document.getElementById('vis-folder-info');
    const key = document.querySelector('.vis-source [aria-describedby=vis-folder-info]');
    return [key.textContent, !!hint.offsetHeight, hint.textContent, hint.scrollWidth <= hint.clientWidth];
  })()`);
  assert.deepEqual(info, ['Folder', visible, 'MP4, MOV, M4V, WebM No file size limit per clip', true]);
}

// Use the visible slider, including in the pop-out. Check the decoder in the
// main window as well as the thumb so a cosmetic seek cannot pass.
async function scrub(page, controls, duration, drag = false) {
  const slider = "document.querySelector('.vis-folder-seek')";
  await controls.waitFor(`${slider}?.offsetWidth && !${slider}.disabled &&
    Math.abs(Number(${slider}.max) - ${duration}) < 0.1 && ${slider}.valueAsNumber < 3`,
    {what: 'scrubber starts near zero with the current clip duration', timeout: 2500});
  await page.eval('window.scrubClip = filesPlayed.at(-1); true');
  const {x, y, w} = await controls.box('.vis-folder-seek');
  if (drag) {
    await controls.mouse('mousePressed', x, y);
    await controls.mouse('mouseMoved', x + w / 4, y, {held: true});
    await controls.mouse('mouseReleased', x + w / 4, y);
  } else await controls.click(x + w / 4, y);
  const landed = await page.waitFor(`scrubClip === filesPlayed.at(-1) && !scrubClip.seeking &&
    !scrubClip.paused && scrubClip.currentTime > ${duration * .68} && scrubClip.currentTime`,
    {what: 'the playing video jumps to the chosen position', timeout: 2500});
  await controls.waitFor(`${slider}.valueAsNumber > ${landed + .15}`, {what: 'thumb follows resumed playback', timeout: 2000});
  assert.ok(await page.eval(`scrubClip === filesPlayed.at(-1) && scrubClip.currentTime > ${landed}`));
  assert.equal(await controls.eval("document.querySelector('.vis-folder-duration').textContent"), '0:' + String(duration).padStart(2, '0'));
  assert.match(await controls.eval(`${slider}.getAttribute('aria-valuetext')`), /^0:\d{2} of 0:\d{2}$/);
}

function observe() {
  const play = HTMLMediaElement.prototype.play;
  window.filesPlayed = [];
  HTMLMediaElement.prototype.play = function (...args) {
    if (this.src.startsWith('blob:')) window.filesPlayed.push(this);
    return play.apply(this, args);
  };
  // Sample the centre of the actual visual after effects.
  window.folderColour = () => new Promise(resolve => {
    const channel = new BroadcastChannel('note.scene.pixels.v1');
    const timer = setTimeout(() => { channel.close(); resolve(''); }, 1500);
    channel.onmessage = ({data: {image}}) => {
      clearTimeout(timer); channel.close();
      if (!image) return resolve('');
      const i = 4 * ((image.height >> 1) * image.width + (image.width >> 1));
      const [r, g, b] = image.data.subarray(i, i + 3);
      resolve(r > 170 && g < 90 && b < 90 ? 'red' : b > 170 && r < 90 && g < 90 ? 'blue' : '');
    };
    channel.postMessage({kind: 'pull', token: 1, high: false});
  });
}

const root = mkdtempSync(join(tmpdir(), 'video-folder-'));
const clips = join(root, 'clips'), replacement = join(root, 'replacement');
try {
  mkdirSync(clips); mkdirSync(replacement);
  for (const [name, colour] of [['10.mp4', 'blue'], ['2.mp4', 'red']]) {
    execFileSync('ffmpeg', ['-loglevel', 'error', '-f', 'lavfi', '-i', 'color=' + colour + ':s=320x240:r=24',
      '-f', 'lavfi', '-i', 'sine=frequency=440', '-t', colour === 'red' ? '12' : '8',
      // A seek into the second half of the first clip must visibly change Video Out.
      ...(colour === 'red' ? ['-vf', "drawbox=color=blue:t=fill:enable='gte(t,6)'"] : []),
      '-c:v', 'libx264', '-pix_fmt', 'yuv420p',
      '-c:a', 'aac', join(clips, name)]);
  }
  writeFileSync(join(clips, '3.mp4'), 'bad movie');
  writeFileSync(join(clips, '1.txt'), 'skip me');
  copyFileSync(join(clips, '10.mp4'), join(replacement, 'only.mp4'));

  await withDesktopPage(async ({page, launched, errors}) => {
    const state = '__vizi.shell.visual.state().camera', stats = "__vizi.sceneStats('shimmer')";
    const folder = '#side-panel .vis-source [role=radio]:nth-of-type(3)';
    const colour = name => page.waitFor(`folderColour().then(c => c === '${name}')`, {what: name + ' in Video Out'});
    await page.eval(`(${observe.toString()})()`);
    await sleep(1000);
    await page.clickOn('#scene-browse');
    await page.waitFor("__vizi.sidePanel.shows('visual') === 'docked'");
    await sleep(700);
    await page.clickOn('#side-panel .vis-row[data-scene-id=shimmer] > button.main');
    await page.waitFor(`${state}?.available && ${stats}?.clip`);
    await checkFolderInfo(page, false);
    assert.equal(await page.box('.vis-folder-seek'), null);
    const button = await page.box(folder);
    await page.mouse('mouseMoved', button.x, button.y);
    await checkFolderInfo(page, true);
    await selectFolder(page, folder, clips);
    await page.waitFor(`${stats}.clip === 'folder' && ${state}.folder?.skipped === 1 && ${state}.folder.count === 2`);
    await page.mouse('mouseMoved', 10, 10);
    await checkFolderInfo(page, true);
    assert.equal(await page.eval("document.querySelector('.vis-folder-title').textContent"), '2.mp4');
    await colour('red');
    await page.keyDown('a');
    await page.waitFor(`${stats}.gusts > 0`);
    await scrub(page, page, 12, true);
    assert.ok(await page.eval(`${stats}.gusts > 0`), 'the held note survives scrubbing');
    await page.keyUp('a');
    await page.waitFor(`${stats}.gusts === 0`);
    await page.keyDown('a');
    await page.waitFor(`${stats}.gusts > 0`, {what: 'playable keys after pointer scrubbing'});
    await page.keyUp('a');
    await colour('blue');
    assert.equal(await page.eval(`${state}.folder.position`), 1, 'drag stays on the first clip');
    await page.clickOn('.vis-folder-next');
    await page.waitFor(`${state}.folder.position === 2`, {timeout: 2500, what: 'manual Next'});
    await colour('blue');
    await scrub(page, page, 8);
    await page.waitFor(`${state}.folder.position === 1`, {what: 'automatic wrap'});
    await colour('red');
    // A video export films the folder from its files: the red clip (blue from 6 s, 12 s long), then the blue one, 8 s, then round.
    const film = await filmFrames(page, 21, stats + '.clip', {fps: 5});
    assert.ok(film.every(f => f.at === 'folder'), 'the film shows the folder');
    assert.deepEqual([1, 5.6, 6.4, 13, 19.6, 20.6].map(t => film[Math.round(t * 5)].colour), ['red', 'red', 'blue', 'blue', 'blue', 'red'], 'each clip through once, in order');
    await page.waitFor(`${stats}.clip === 'folder' && ${state}.phase === 'live'`, {what: 'the folder live again'});
    console.log('PASS Shimmer folder film from the files');
    console.log('PASS Shimmer folder, numeric sort, unreadable skip, drag, Next, scrubber reset and automatic loop');

    await page.clickOn('#side-panel .vis-row[data-scene-id=signal] > button.main');
    await page.waitFor(`__vizi.sceneWorld === 'signal' && ${state}?.available && ${state}.hasFolder && !${state}.folder`);
    await checkFolderInfo(page, false);
    await page.clickOn(folder);
    await page.waitFor(`document.querySelector('#signal-canvas').dataset.source === 'folder' && ${state}.folder.count === 2`);
    await colour('red');
    await scrub(page, page, 12);
    await colour('blue');
    assert.equal(await page.eval(`${state}.folder.position`), 1, 'Signal seeks within the current clip');
    await page.waitFor(`${state}.folder.position === 2`, {what: 'automatic advance'});
    await colour('blue');
    await checkFolderInfo(page, true);
    await page.clickOn('#side-panel-pop-out');
    await page.waitFor("__vizi.sidePanel.shows('visual') === 'floating'");
    const panel = await openPanelWindow(launched, 'visual', {}, {}, "document.querySelector('.vis-folder-change')?.offsetWidth");
    await checkFolderInfo(panel, true);
    await selectFolder(panel, '.vis-folder-change', replacement);
    await page.waitFor(`${state}.folder?.count === 1 && ${state}.phase === 'live'`);
    await colour('blue');
    await scrub(page, panel, 8);
    await panel.clickOn('#side-panel .vis-source [role=radio]:first-of-type');
    await page.waitFor(`${state}.phase === 'off' && filesPlayed.every(v => v.paused && !v.src)`);
    await panel.waitFor("document.querySelector('.vis-source [role=radio]:first-of-type').getAttribute('aria-checked') === 'true'", {what: 'Clips selected in pop-out'});
    await checkFolderInfo(panel, false);
    assert.equal(await panel.box('.vis-folder-seek'), null, 'leaving Folder hides the scrubber');
    assert.ok(await page.eval('filesPlayed.length >= 6 && filesPlayed.every(v => v.muted)'), 'all movie soundtracks muted');
    assert.deepEqual(errors, []);
    panel.close();
    console.log('PASS Signal folder reuse, playback, docked and pop-out seeking, replacement, muted audio and release');
  });
} finally {
  rmSync(root, {recursive: true, force: true});
}
