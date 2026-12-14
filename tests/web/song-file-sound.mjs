// Open, edit and reopen independent instrument envelopes through the real
// browser host. A second instrument keeps its own settings.
import assert from 'node:assert/strict';
import {launch} from '../lib/browser.mjs';

const browser = await launch({root: process.cwd()});
try {
  const {page} = browser;
  await page.goto(page.url('index.html?engine=web&test&mute=1&midi=0&welcome=0'));
  await page.waitFor("globalThis.NoteDesktop?.snapshot()?.audio?.initialized", {timeout: 45000});
  const result = await page.eval(`(async () => {
    const {readSongFile, writeSongFile} = await import('/src/web/song-file.js');
    const {desktopSend} = await import('/src/desktop/client.js');
    const {invoke} = __NOTE_WEB_HOST__.core;
    const globals = {attackMs: 24, releaseMs: 495, brightness: 5600, volume: .8, reverb: .2};
    const sounds = {'note-piano': {attackMs: 36, reverb: .32}, rhodes: {attackMs: 9, releaseMs: 240},
      'custom-reed': {attackMs: 196}, 'legacy-instrument': {brightness: 4721}};
    const doc = {version: 5, bpm: 100, length: 4, instruments: ['note-piano', 'rhodes'],
      layers: [0, 1].map(track => ({track, notes: [{id: track + 1, midi: 60 + track, beat: 0, duration: .5, velocity: .8}]})),
      mix: {sound: globals, sounds}};
    const original = await writeSongFile(doc, 'Sound check');
    const load = bytes => invoke('web_open_song_file', {bytes});
    const settings = async () => (await invoke('desktop_state',{afterRevision:0})).changes.find(c => c.type === 'music').value.preferences;
    const arm = track => desktopSend({type:'loop', action:'arm', track, value:null, ticket:track + 1});
    await load(original);
    const initial = await settings();
    await desktopSend({type:'sound', attack:.087, release:.495, brightness:5600/8500, volume:.61, reverb:.32});
    const dirty = (await invoke('web_song_file_status')).dirty;
    await arm(1);
    const other = await settings();
    const saved = await invoke('web_save_song_file');
    const written = (await readSongFile(saved.bytes)).document;
    await load(saved.bytes);
    await arm(0);
    const edited = await settings();
    await load(original);
    const restored = await settings();
    return {initial, other, edited, restored, dirty, globals, sounds, written: written.mix};
  })()`);
  assert.equal(result.initial.attackMs, 36);
  assert(result.dirty);
  assert.equal(result.other.attackMs, 9);
  assert.equal(result.other.releaseMs, 240);
  assert.equal(result.other.volume, .61);
  assert.deepEqual(result.written.sound, {...result.globals, volume: .61});
  assert.deepEqual(result.written.sounds, {...result.sounds, 'note-piano': {attackMs: 87, reverb: .32}});
  assert.equal(result.edited.attackMs, 87);
  assert.equal(result.edited.releaseMs, result.globals.releaseMs);
  assert.equal(result.restored.attackMs, 36);
  assert.equal(result.restored.volume, .8);
  console.log('Browser song envelopes follow armed tracks, survive save and reopen, and retain global volume and untouched sounds.');
} finally {
  await browser.close();
}
