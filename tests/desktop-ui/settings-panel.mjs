// The Settings panel (src/ui/panels/settings-panel.ts) on the real desktop page and the
// fake desktop host: muted headless Chrome, its own $TMPDIR profile, no window, no sound.
//   - ⌘, opens it in its own window (never docked: what is docked stays), or brings that window to the front; its pages
//     are Audio, MIDI, DAW, Video Out, Export, Assistant, Skills, Look, General; the window has no Put back. A docked Settings stored by an earlier run
//     opens as the window. Everything below runs in that window's own page (a peer of the main page's fake: one native
//     side behind both).
//   - Audio: the output picker lists what desktop_settings outputs reports ("System default" first); choosing one
//     selects it (selectOutput), is remembered (note.output-device.v1) and chosen again once on the next start; one
//     that is gone is let go quietly. Test sound sends testOutput. The input picker lists the engine's inputs and
//     follows its audio tracks both ways (available, then not). The display reads out output · rate · buffer, and
//     drops the buffer when the engine reports none.
//   - MIDI: the keyboards are rows; every one that plays is lit; a press turns one off or on (midiSwitch),
//     a press on the lit row disconnects; Look again scans; the empty state says so; Channel and Release reach the
//     engine; the display reads keyboard · channel.
//   - Export: the format and the WAV depth persist; float reaches desktop_export for 32-bit; MP3 only with the add-on.
//   - Assistant (its states in assistant-settings.mjs): Copy setup copies the server's snippet exactly; without the
//     server, nothing to connect or copy, and the screen says so. General: the instrument library's and the songs' folders (Show in Finder sends
//     reveal with a folder id only) and the version.
//   - The window wears the main window's deal; Sound's Set up… opens it at Assistant and leaves Sound docked.
//   node tests/desktop-ui/settings-panel.mjs        (needs the TypeScript build)
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const ok = text => console.log('ok', text);
const J = JSON.stringify;
let page, close, launched, win, P;
const errors = [];
const listen = p => p.on(m => {
  if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
  if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
});
async function browser(width = 1728, height = 1080) {
  close?.();
  launched = await launch({root: ROOT, width, height}); ({page, close} = launched);
  listen(page); P = page;
}
/** Settings' own window (as the native side opens it once the main page asks), its page a peer of the main page's fake. */
async function settingsWindow() {
  win = await openPanelWindow(launched, 'settings', {width: 720, height: 760}, {}, `!!document.querySelector('#side-panel:not([hidden]) .settings-view')`);
  listen(win); P = win; await settle();
  return win;
}
const read = expression => P.eval(expression);
const main = expression => page.eval(expression);
const settle = () => sleep(450);
const status = () => read(`document.getElementById('side-panel-status').textContent`);
const untouched = async () => { await read(`document.activeElement?.blur?.(), true`); await P.mouse('mouseMoved', P === page ? 1700 : 700, 200); await sleep(250); };
const toPage = async id => { await read(`[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Settings pages"] [role=radio]')].find(b => b.textContent.toLowerCase() === ${J(id)}).click(), true`); await settle(); await untouched(); };
/** Settings mounted again (its window's page loaded anew), at a page. */
const reopen = async id => { await main(`__vizi.sidePanel.setPage('settings', ${J(id)}), true`); await win.reload(); await win.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .settings-view')`, {what: 'Settings again'}); await settle(); await untouched(); };
const commaKey = async () => { for (const type of ['keyDown', 'keyUp']) await page.send('Input.dispatchKeyEvent', {type, key: ',', code: 'Comma', windowsVirtualKeyCode: 188, modifiers: 4}); };
/** Open a picker and choose an item by its words. */
async function pick(selector, words) {
  await P.clickOn(selector); await sleep(250);
  const items = await read(`[...document.querySelectorAll('[role=menu] [role^=menuitem]')].map(b => b.textContent.trim())`);
  const at = items.findIndex(t => t === words);
  assert.ok(at >= 0, words + ' in ' + J(items));
  await read(`[...document.querySelectorAll('[role=menu] [role^=menuitem]')][${at}].click(), true`); await settle();
  return items;
}
const menuItems = async selector => { await P.clickOn(selector); await sleep(250); const items = await read(`[...document.querySelectorAll('[role=menu] [role^=menuitem]')].map(b => b.textContent.trim())`); await P.key('Escape'); await sleep(200); return items; };
const messages = async (fake, type) => (await fake.messages(type));

try {
  await browser();
  const fake = await installFakeDesktop(page);
  // Simulate normal local monitoring. The fake host has no audio device and Chrome itself stays muted.
  await fake.boot({mute: false, query: 'deal=sunny'}); await sleep(1000);
  await page.clickOn('#kb-collapse'); await sleep(400);

  // ---- ⌘, opens its window (the docked panel stays), or brings it to the front.
  assert.equal(await read(`__vizi.sidePanel.shows('settings')`), null);
  await read(`__vizi.sidePanel.show('sound'), true`); await settle();
  await read(`document.activeElement?.blur?.(), true`);
  await commaKey(); await settle();
  assert.equal(await read(`__vizi.sidePanel.shows('settings')`), 'floating', '⌘, opens Settings in its window');
  assert.equal(await read(`__vizi.sidePanel.state.docked?.panel`), 'sound', 'what was docked stays docked');
  assert.ok('settings' in (await fake.state()).panels.open, 'the native side was asked for its window');
  await fake.clearCommands();
  await commaKey(); await settle();
  assert.deepEqual((await fake.commands()).filter(c => c.name === 'desktop_panel' && c.args.request.action !== 'status').map(c => c.args.request.action + ' ' + c.args.request.panel), ['focus settings'], 'again: its window to the front, no second one');
  assert.equal(await read(`__vizi.sidePanel.popOut('settings') || __vizi.sidePanel.putBack('settings')`), false, 'it never docks');
  await read(`window.NoteDesktop.menu('settings'), true`); await settle();
  assert.equal(await read(`__vizi.sidePanel.shows('settings') + ' ' + __vizi.sidePanel.state.docked?.panel`), 'floating sound', 'NOTE → Settings… the same');
  await settingsWindow();
  assert.equal(await read(`document.getElementById('side-panel-title').textContent`), 'Settings');
  assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Settings pages"] [role=radio]')].map(b => b.textContent)`),
    ['Audio', 'MIDI', 'DAW', 'Video Out', 'Export', 'Assistant', 'Skills', 'Look', 'General']);
  assert.equal(await read(`!!document.getElementById('side-panel-put-back') || [...document.querySelectorAll('#side-panel button')].some(b => b.getAttribute('aria-label') === 'Put back')`), false, 'no Put back in its window');
  ok('⌘, and NOTE → Settings… open Settings in its own window (Sound stays docked), again bring it to the front; its pages; no Put back');
  // There is no Settings card (no Audio & MIDI page, footer word or help link), and the website's Audio & MIDI panel
  // is not the desktop's.
  assert.deepEqual(await main(`[!!document.getElementById('panel-audio'), !!document.getElementById('audio-input-connect'), __vizi.sidePanel.panels().some(p => p.id === 'audio-midi')]`),
    [false, false, false], 'no old card, no browser Audio & MIDI on desktop');

  // ---- Audio: the outputs, the display, the choice remembered.
  await untouched();
  assert.equal(await status(), 'output MacBook Pro Speakers, rate 48 kHz, buffer 256 · 5.3 ms', 'the rest readout: output, rate, buffer');
  assert.equal(await read(`document.querySelector('.settings-page[data-page=audio]').textContent.includes('kHz')`), false, 'rate and buffer in use are not repeated in the body');
  assert.deepEqual(await menuItems('#settings-output'), ['System default', 'MacBook Pro Speakers', 'Studio Display Speakers'], 'the outputs desktop_settings reports');
  await fake.clearCommands();
  await pick('#settings-output', 'Studio Display Speakers');
  assert.deepEqual((await messages(fake, 'selectOutput')).map(m => m.deviceId), ['AppleUSBAudioEngine:Studio'], 'the choice selects it');
  await win.waitFor(`localStorage.getItem('note.output-device.v1') === 'AppleUSBAudioEngine:Studio'`, {what: 'the choice remembered'});
  await untouched();
  await win.waitFor(`document.getElementById('side-panel-status').textContent.startsWith('output Studio Display Speakers')`, {what: 'the display follows'});
  await fake.set({output: {bufferFrames: null}}); await pick('#settings-output', 'System default'); await untouched();
  await win.waitFor(`document.getElementById('side-panel-status').textContent === 'output MacBook Pro Speakers, rate 48 kHz'`, {what: 'no buffer when the engine reports none'});
  assert.equal(await read(`localStorage.getItem('note.output-device.v1')`), '', 'the system default remembered as such');
  await fake.set({output: {bufferFrames: 256}});
  await pick('#settings-output', 'Studio Display Speakers');
  assert.match(await read(`document.querySelector('#side-panel .kit-display').dataset.graphic || ''`), /^meter rms \S+ peak \S+$/, 'the screen: the output meter from the master strip');
  ok('Audio: the outputs listed; choosing one selects it, is remembered and read out; no buffer when the engine has none; the output meter on the screen');

  await fake.clearCommands(); await win.clickOn('#settings-test-sound'); await settle();
  assert.equal((await messages(fake, 'testOutput')).length, 1, 'Test sound');
  // The input: the engine's devices; off without audio tracks, back with them.
  assert.deepEqual(await menuItems('#settings-input'), ['System default', 'MacBook Pro Microphone', 'Scarlett 2i2 USB']);
  await fake.clearCommands(); await pick('#settings-input', 'Scarlett 2i2 USB');
  assert.deepEqual((await messages(fake, 'audioDevice')).map(m => m.deviceId), ['usb-2i2']);
  await fake.set({noAudioTracks: true});
  await win.waitFor(`document.getElementById('settings-input').disabled`, {what: 'the input unavailable without audio tracks'});
  await fake.set({noAudioTracks: false});
  await win.waitFor(`!document.getElementById('settings-input').disabled`, {what: 'the input available again'});
  ok('Audio: Test sound; the input picker lists the engine\'s inputs, chooses one, and follows the audio tracks both ways');

  // ---- The output chosen again on start; one that is gone is let go quietly (the main window's start).
  P = page;
  await page.reload();
  await page.waitFor(`!!(window.__vizi && window.NoteDesktop?.snapshot().audio?.initialized)`, {timeout: 30000, what: 'the page after a reload'});
  await page.waitFor(`__fakeDesktop.messages('selectOutput').some(m => m.deviceId === 'AppleUSBAudioEngine:Studio')`, {what: 'the remembered output chosen again'});
  assert.equal((await messages(fake, 'selectOutput')).length, 1, 'once');
  await read(`localStorage.setItem('note.output-device.v1', 'unplugged-interface'), true`);
  const before = errors.length;
  await page.reload();
  await page.waitFor(`!!(window.__vizi && window.NoteDesktop?.snapshot().audio?.initialized)`, {timeout: 30000, what: 'the page after a reload'});
  await page.waitFor(`__fakeDesktop.commands().some(c => c.name === 'desktop_command' && c.args.message.type === 'selectOutput')`, {what: 'the gone output asked for'});
  await sleep(400);
  assert.equal(errors.length, before, 'a gone output is let go quietly: ' + J(errors.slice(before)));
  assert.equal(await read(`localStorage.getItem('note.output-device.v1')`), 'unplugged-interface', 'and the choice is kept for next time');
  ok('The output chosen last is chosen again once on start; one that is gone is let go quietly and kept');

  // ---- MIDI.
  await page.clickOn('#kb-collapse').catch(() => {}); await sleep(300);
  assert.equal(await read(`__vizi.sidePanel.shows('settings')`), 'floating', 'Settings opens as its window after a reload too');
  // The main page reloads above replaced the fake native host. Reconnect the panel so a state poll
  // sent over BroadcastChannel during the reload cannot strand its reader waiting on the old host.
  await win.reload();
  await win.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .settings-view')`, {what: 'Settings on the new host'});
  await read(`__vizi.sidePanel.show('settings', {page: 'midi'}), true`); await settle();
  P = win; await win.waitFor(`document.querySelector('#side-panel [role=radiogroup][aria-label="Settings pages"] [aria-checked=true]')?.textContent === 'MIDI'`, {what: 'its window turned to MIDI from the main window'});
  await untouched();
  assert.equal(await read(`document.querySelector('.settings-page[data-page=midi] .list-empty')?.textContent`), 'No keyboards found. Connect a USB or Bluetooth MIDI keyboard, then press Look again.', 'the empty state says what to do');
  assert.equal(await status(), 'keyboard none, channel all');
  const linkCalls = async action => (await fake.commands()).filter(c => c.name === 'desktop_settings' && c.args.request.action === action).map(c => c.args.request);
  assert.deepEqual(await linkCalls('setLink'), [], 'opening Settings never enables Link');
  for (const route of ['setMidiOut', 'setLinkAudio'])
    assert.deepEqual(await linkCalls(route), [], 'opening Settings leaves outputs off');
  const enabled = await read(`window.NoteDesktop.snapshot().midi.enabled`);
  await fake.clearCommands(); await win.clickOn('#settings-midi-look'); await settle();
  assert.equal((await messages(fake, enabled ? 'midiRefresh' : 'midiConnect')).length, 1, 'Look again scans (connecting MIDI first while it is off)');
  // The scan finds two; the engine opens both.
  const found = [{id: 'keystep', name: 'Arturia KeyStep 37'}, {id: 'pads', name: 'MPD218'}];
  await fake.set({midi: {enabled: true, devices: found, inputs: found.map((d, i) => ({...d, handle: i + 1, channel: null}))}});
  const rows = `[...document.querySelectorAll('.settings-page[data-page=midi] .kit-row')]`;
  const litRows = `${rows}.filter(r => r.classList.contains('lit')).map(r => r.textContent).join()`;
  await win.waitFor(`${rows}.length === 2`, {what: 'the keyboards as rows'});
  await win.waitFor(`${litRows} === 'Arturia KeyStep 37,MPD218'`, {what: 'both lit'});
  await fake.clearCommands();
  await read(`${rows}[1].querySelector('button.main').click(), true`); await settle();
  assert.deepEqual((await messages(fake, 'midiSwitch')).map(m => [m.id, m.on]), [['pads', false]], 'a press on a lit row turns it off');
  await win.waitFor(`${litRows} === 'Arturia KeyStep 37'`, {what: 'its row unlit'});
  await untouched();
  assert.equal(await status(), 'keyboard Arturia KeyStep 37, channel all');
  await fake.clearCommands();
  await read(`${rows}[1].querySelector('button.main').click(), true`); await settle();
  assert.deepEqual((await messages(fake, 'midiSwitch')).map(m => [m.id, m.on]), [['pads', true]], 'and again turns it on');
  await win.waitFor(`${litRows} === 'Arturia KeyStep 37,MPD218'`, {what: 'both lit again'});
  await read(`window.NoteDesktop.send({type: 'midiDisconnect'}), true`);
  await win.waitFor(`${rows}.every(r => !r.classList.contains('lit'))`, {what: 'no row lit'});
  await fake.clearCommands();
  await read(`${rows}[0].querySelector('button.main').click(), true`); await settle();
  assert.deepEqual((await messages(fake, 'midiConnect')).map(m => m.off.map(d => d.id)), [[]], 'with MIDI off, a press turns it on');
  await win.waitFor(`${litRows} === 'Arturia KeyStep 37,MPD218'`, {what: 'every keyboard back'});
  await fake.clearCommands(); await win.clickOn('#settings-midi-look'); await settle();
  assert.equal((await messages(fake, 'midiRefresh')).length, 1, 'Look again scans while connected');
  await fake.clearCommands();
  await pick('#settings-midi-channel', 'Channel 3');
  await win.waitFor(`window.NoteDesktop.snapshot().midi.inputs[0].channel === 2`, {what: 'the channel reaches the engine'});
  assert.deepEqual((await messages(fake, 'midiChannel')).map(m => [m.device.id, m.channel]), [['keystep', 2]], 'for the keyboard shown');
  // A key change (the main window's own configure) leaves each keyboard's channel alone.
  await fake.clearCommands();
  await main(`[...document.querySelectorAll('#root-grid [role=radio]')].find(b => (b.getAttribute('aria-label') || b.textContent) === 'D').click(), true`); await settle();
  await page.waitFor(`__fakeDesktop.messages('midiConfigure').some(m => m.configuration.root === 2)`, {what: 'the key change reconfigures MIDI'});
  await untouched();
  assert.equal(await status(), 'keyboard Arturia KeyStep 37, channel 3');
  await fake.clearCommands(); await win.clickOn('#settings-midi-release'); await settle();
  assert.equal((await messages(fake, 'midiPanic')).length, 1, 'Release');
  // Held notes come from the native side here (midi.held: [key, pitch]): no instrument in this window.
  await fake.set({midi: {held: [[1, 60], [2, 64]]}}); await sleep(400);
  const keysHeld = await read(`document.querySelector('#side-panel .kit-display').dataset.graphic || ''`);
  await fake.set({midi: {held: []}}); await sleep(400);
  assert.match(keysHeld, /^midi held \d+,\d+$/, 'the screen: 88 keys, two held MIDI notes lit');
  assert.equal(await read(`document.querySelector('#side-panel .kit-display').dataset.graphic || ''`), 'midi held -', 'then let go');
  ok('MIDI: empty state, a lit row per keyboard that plays, off and on, Look again, Channel and Release; held notes on the screen');

  // ---- Link is owned by the session, independently of MIDI and the floating Settings window.
  assert.equal(await read("document.querySelector('#settings-link-enabled').offsetWidth"), 0);
  await toPage('daw');
  assert.equal(await read("document.querySelector('#settings-key-response').offsetWidth"), 0);
  const link = '#settings-link-enabled', startStop = '#settings-link-start-stop';
  const pressLink = async id => {
    await read(`document.querySelector('${id}').scrollIntoView({block:'nearest'}), true`);
    // Let the window repaint the scrolled controls before dispatching a pointer event.
    await read('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))))');
    await win.clickOn(id);
  };
  const linkStatus = text => win.waitFor(`document.querySelector('#settings-link-status').textContent.includes(${J(text)})`, {what: text});
  const switches = () => read(`['${link}', '${startStop}'].map(id => document.querySelector(id)).map(b => [b.getAttribute('aria-pressed'), b.disabled])`);
  await linkStatus('Off');
  assert.deepEqual(await switches(), [['false', false], ['false', true]]);
  const midiOut = '#settings-midi-out', mix = '#settings-link-audio';
  const isOn = selector => read(`document.querySelector('${selector}').getAttribute('aria-pressed')==='true'`);
  const outputStatus = (selector, text) => win.waitFor(`document.querySelector('${selector}-status').textContent.includes(${J(text)})`, {what: text});
  assert.equal(await read(`document.querySelector('${mix}').disabled`), true);
  assert.equal(await isOn(midiOut), false);
  // A guide is local help. Trying each recipe must never opt in to any output.
  const guide = '#settings-daw-guide', detail = '#settings-daw-steps';
  const recipes = new Map([
    ['Ableton Live', 'Arrangement Record'], ['Bitwig Studio', 'Global Record'],
    ['Cubase', 'Input Routing'], ['Digital Performer', 'Patch Thru'],
    ['Fender Studio Pro', 'Receive From'], ['FL Studio', 'Channel Rack'],
    ['GarageBand', 'Library'], ['Logic Pro', 'MIDI In Port'], ['Maschine', 'Focus'],
    ['MPC Beats', 'Overdub'], ['Nuendo', 'Inspector'], ['Pro Tools', 'MIDI Thru'],
    ['REAPER', 'Virtual instrument on new track'], ['Reason', 'Easy MIDI Inputs'],
    ['Studio One', 'New Keyboard'], ['Waveform', 'Enable Input Monitoring'],
    ['Other DAW', 'refresh the input list']
  ]);
  assert.equal(await read(`document.querySelector('${guide}').closest('section').querySelector('.sh').textContent`), 'Connect to a DAW');
  assert.ok(await read(`document.querySelector('${detail}').hidden`));
  await fake.clearCommands();
  for (const [name, cue] of recipes) {
    await pressLink(guide);
    await win.waitFor("!!document.querySelector('.kit-pop [role=menuitemradio]')", {what: 'DAW menu for ' + name});
    const rows = await read(`[...document.querySelectorAll('.kit-pop [role=menuitemradio]')].map(r => r.dataset.label)`);
    assert.deepEqual(rows, [...recipes.keys()], 'list when choosing ' + name);
    await win.clickOn(`.kit-pop [data-label="${name}"]`);
    const body = await read(`document.querySelector('${detail}').innerText`);
    assert.ok(body.includes(cue) && body.includes('MIDI Out'), name + ' has its own recording steps');
    assert.equal(body.includes('Link Audio'), name === 'Ableton Live', 'no implied audio streaming for ' + name);
  }
  await pressLink(detail + ' button');
  assert.ok(await read(`document.querySelector('${detail}').hidden && document.activeElement.id === 'settings-daw-guide'`));
  for (const route of ['setLink', 'setMidiOut', 'setLinkAudio']) assert.deepEqual(await linkCalls(route), []);
  ok('Connect to a DAW offers 16 Mac apps and a generic guide without changing any routes');
  const monitor = async (mode, local) => {
    await page.waitFor(`(document.querySelector('#sound-toggle').dataset.monitorMode || '') === ${J(mode)}
      && NoteDesktop.snapshot().monitor === ${local}`, {what: mode || 'regular speaker'});
    const label = await main(`document.querySelector('#sound-toggle').getAttribute('aria-label')`);
    assert.equal(label, mode ? mode + ' · NOTE sound' : 'Sound');
    const blocked = mode === 'MIDI Only';
    await page.waitFor(`(document.querySelector('#display-record').getAttribute('aria-disabled') === 'true') === ${blocked}`,
      {what: (mode || 'MIDI Out off') + (blocked ? ' blocks local Record' : ' permits local Record')});
    if (blocked) assert.match(await main(`document.querySelector('#display-record').title`), /DAW/i);
  };
  await monitor('', true);
  await pressLink(midiOut); await outputStatus(midiOut, '0 notes sent');
  await monitor('NOTE + MIDI', true);
  await settle();
  assert.ok(await read(`document.querySelector('.settings-view').innerText.includes('MIDI Only')`));
  const localBox = await page.clickOn('#sound-toggle');
  await monitor('MIDI Only', false);
  assert.deepEqual(await page.box('#sound-toggle'), localBox, 'the monitor button stays put');
  assert.equal(await isOn(midiOut), true, 'local mute leaves MIDI on');
  await fake.clearCommands();
  await page.clickOn('#display-record');
  await page.key('r', 4); // Cmd+R
  await main(`window.NoteDesktop.menu('record'), true`);
  await main(`window.dispatchEvent(new CustomEvent('note-transport-ask', {detail: {name: 'record'}}))`);
  await settle();
  assert.equal(await main(`document.querySelectorAll('.note-toast[data-key="midi-only-record"]').length`), 1,
    'repeat presses share one recording hint');
  assert.deepEqual((await fake.messages('loop')).filter(m => m.action === 'record'), [],
    'MIDI Only rejects local Record from the rail, shortcut, menu and panel');
  await page.clickOn('#sound-toggle'); await monitor('NOTE + MIDI', true);
  await page.clickOn('#sound-toggle'); await monitor('MIDI Only', false);
  ok('MIDI Only blocks starting a local take and restoring NOTE sound brings Record back');
  await fake.set({settings: {link: {midiOut: {notes: 1, held: 1}}}});
  await outputStatus(midiOut, '1 note sent · 1 held');
  assert.equal(await isOn(link), false, 'MIDI works without joining the network');
  await fake.set({settings: {linkError: 'Could not join the local network.'}});
  await pressLink(link); await linkStatus('Could not join');
  assert.deepEqual(await switches(), [['false', false], ['false', true]], 'a failed request leaves both switches off');
  await fake.clearCommands();
  await pressLink(link); await linkStatus('Waiting for peers');
  assert.deepEqual(await switches(), [['true', false], ['false', false]], 'tempo alone is the default');
  assert.equal(await isOn(mix), false, 'Link by itself sends no audio');
  await pressLink(mix); await outputStatus(mix, 'Waiting for a listener');
  assert.equal(await isOn(mix), true);
  await monitor('MIDI + Mix', false);
  await fake.set({settings: {link: {peers: 1, audioSending: true}}, tempo: 121.5});
  await outputStatus(mix, 'Sending NOTE');
  await pressLink(mix); await outputStatus(mix, 'Instruments and effects');
  assert.equal(await isOn(link), true, 'stopping audio keeps the shared clock');
  await pressLink(mix); await outputStatus(mix, 'Waiting for a listener');
  await linkStatus('1 peer · 121.5 BPM');
  await pressLink(startStop);
  await win.waitFor(`document.querySelector('${startStop}').getAttribute('aria-pressed') === 'true'`, {what: 'Sync Start/Stop on'});
  await fake.set({settings: {link: {peers: 2, waiting: true}}, tempo: 112});
  await linkStatus('2 peers · 112 BPM · Starting next bar');
  assert.deepEqual(await linkCalls('setLink'), [
    {action: 'setLink', enabled: true, syncStartStop: false},
    {action: 'setLink', enabled: true, syncStartStop: true},
  ]);
  assert.deepEqual((await fake.messages()).filter(m => /^(midi|loop|play|tempo)/i.test(m.type)), [], 'the panel never drives MIDI or transport for Link');
  await toPage('export'); await fake.clearCommands(); await sleep(700);
  assert.deepEqual(await linkCalls('linkStatus'), [], 'status polling stops off the DAW page');
  await reopen('daw'); await linkStatus('2 peers');
  assert.deepEqual(await switches(), [['true', false], ['true', false]], 'a new panel reads the existing session');
  assert.equal(await isOn(mix), true);
  assert.equal(await isOn(midiOut), true);
  await fake.set({settings: {link: {peers: 0, waiting: false}}});
  await linkStatus('Waiting for peers');
  await pressLink(link); await linkStatus('Off');
  assert.deepEqual(await linkCalls('setLink'), [{action: 'setLink', enabled: false, syncStartStop: false}]);
  assert.deepEqual(await switches(), [['false', false], ['false', true]]);
  assert.equal(await isOn(mix), false, 'leaving Link stops audio');
  assert.equal(await isOn(midiOut), true, 'leaving Link preserves local MIDI');
  await monitor('MIDI Only', false);
  await pressLink(midiOut); await outputStatus(midiOut, 'Play keys');
  await monitor('', false);
  await pressLink(link); await linkStatus('Waiting for peers');
  await monitor('', false);
  await pressLink(link); await linkStatus('Off');
  await settle();
  await page.clickOn('#sound-toggle');
  await monitor('', true);
  ok('MIDI Only follows the active port, preserves loudspeaker mute and reports independent stereo sharing');
  assert.deepEqual(await linkCalls('setMidiOut'), [{action:'setMidiOut', enabled:false}]);
  ok('MIDI and stereo sends are independent, opt in, update and stop');
  ok('Ableton Link: explicit opt-in, independent start/stop, peer and bar updates, window lifetime and disconnect');

  // ---- Export.
  await toPage('export');
  assert.equal(await status(), 'format WAV, rate Device, depth 24-bit');
  const rates = `[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Sample rate"] [role=radio]')].map(b => b.textContent)`;
  assert.deepEqual(await read(rates), ['Device', '44.1 kHz', '48 kHz', '96 kHz'], 'the rates, Device first');
  const formats = `[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Format"] [role=radio]')].map(b => b.textContent)`;
  assert.deepEqual(await read(formats), ['WAV', 'AIFF', 'FLAC', 'M4A', 'MP3'], 'MP3 offered with the add-on');
  const radio = (group, name) => `[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label=${J(group)}] [role=radio]')].find(b => b.textContent === ${J(name)})`;
  await read(`${radio('Format', 'FLAC')}.click(), true`); await read(`${radio('Bit depth', '32-bit float')}.click(), true`); await settle(); await untouched();
  assert.equal(await read(`localStorage.getItem('note.export-format.v1')`), 'flac');
  assert.equal(await read(`localStorage.getItem('note.export-wav-depth.v1')`), '32f');
  assert.equal(await status(), 'format FLAC, rate Device, depth 32-bit float');
  // A WAV export carries float: true; a FLAC one does not.
  await fake.set({loop: {version: 2, length: 4, layers: [{track: 0, notes: [{beat: 0, duration: 1, midi: 60, velocity: .7}]}]}});
  await page.waitFor(`__vizi.looper.layerCount === 1`, {what: 'a song to export'});
  const exports = () => read(`__fakeDesktop.commands().filter(c => c.name === 'desktop_export').map(c => c.args.request)`);
  const exportsMain = () => main(`__fakeDesktop.commands().filter(c => c.name === 'desktop_export').map(c => c.args.request)`);
  const exportSong = async () => {
    await main(`window.NoteDesktop.menu('export-audio'), true`);
    await page.waitFor("!!document.querySelector('dialog.export-range[open]')", {what: 'export range'});
    await page.clickOn('.export-presets button[value=song]');
    await page.clickOn('dialog.export-range button.primary');
  };
  await exportSong();
  await page.waitFor(`__fakeDesktop.commands().filter(c => c.name === 'desktop_export').length === 1`, {what: 'an export'});
  await sleep(700);
  await read(`${radio('Format', 'WAV')}.click(), true`); await settle();
  await exportSong();
  await page.waitFor(`__fakeDesktop.commands().filter(c => c.name === 'desktop_export').length === 2`, {what: 'a WAV export'});
  const [flac, wav] = (await exportsMain()).map(r => ({kind: r.kind, float: r.float ?? false}));
  assert.deepEqual([flac, wav], [{kind: 'flac', float: false}, {kind: 'wav', float: true}], '32-bit float reaches desktop_export for WAV only');
  assert.ok((await exportsMain()).every(r => !('rate' in r)), 'Device asks for no rate (the device’s, as before)');
  // A rate chosen is remembered, reads out, and reaches every export.
  await read(`${radio('Sample rate', '96 kHz')}.click(), true`); await settle(); await untouched();
  assert.equal(await read(`localStorage.getItem('note.export-rate.v1')`), '96000');
  assert.equal(await status(), 'format WAV, rate 96 kHz, depth 32-bit float');
  await sleep(700);
  await main(`window.NoteDesktop.menu('export-midi'), true`); await page.waitFor(`__fakeDesktop.commands().filter(c => c.name === 'desktop_export').length === 3`, {what: 'an export at 96 kHz'});
  assert.deepEqual((await exportsMain()).at(-1).rate, 96000, 'the rate reaches desktop_export');
  await sleep(700);
  await read(`${radio('Sample rate', 'Device')}.click(), true`); await settle();
  assert.equal(await read(`localStorage.getItem('note.export-rate.v1')`), 'device');
  await read(`${radio('Bit depth', '24-bit')}.click(), true`); await settle();
  // Without the add-on: no MP3.
  await fake.set({mp3Addon: false});
  await reopen('export');
  await win.waitFor(`J(${formats}) === J(['WAV', 'AIFF', 'FLAC', 'M4A'])`.replace(/J\(/g, 'JSON.stringify('), {what: 'no MP3 without the add-on'})
    .catch(async e => { throw Error(e.message + ' ' + J(await read(`__fakeDesktop.commands().filter(c => c.name === 'desktop_settings').map(c => c.args.request.action)`))); });
  await fake.set({mp3Addon: true});
  ok('Export: format, sample rate and depth persist and read out; the rate reaches every export; float reaches a WAV export only; MP3 only with the add-on');

  // ---- Assistant: Copy setup copies the snippet exactly; then no server in this copy.
  await win.send('Browser.grantPermissions', {permissions: ['clipboardReadWrite', 'clipboardSanitizedWrite'], origin: new URL(win.url('')).origin}).catch(() => {});
  await toPage('assistant');
  assert.doesNotMatch(await status(), /access|choose what/, 'no access switches to speak of');
  await read(`document.getElementById('settings-mcp-snippet-copy').scrollIntoView({block: 'nearest'}), true`);
  await win.clickOn('#settings-mcp-snippet-copy'); await sleep(300);
  assert.equal(await read(`navigator.clipboard.readText()`), '{"mcpServers":{"note":{"command":"/Applications/NOTE.app/Contents/MacOS/note-mcp"}}}', 'the exact snippet on the clipboard');
  await untouched();
  assert.match(await status(), /setup copied/, 'the display says it was copied');
  await fake.set({settings: {mcp: null}});
  await reopen('assistant');
  await win.waitFor(`document.querySelector('#side-panel .kit-display')?.dataset.graphic === 'no server'`, {what: 'the screen: not in this copy'});
  assert.equal(await read(`document.getElementById('settings-claude-code-key').disabled && document.getElementById('settings-claude-app-key').disabled`), true, 'nothing to connect');
  assert.equal(await read(`document.getElementById('settings-mcp-snippet-copy').disabled`), true, 'nothing to copy');
  await fake.set({settings: {mcp: '/Applications/NOTE.app/Contents/MacOS/note-mcp'}});
  ok('Assistant: Copy setup copies the snippet exactly and says so; without the server nothing to connect or copy');

  // ---- General.
  await toPage('general');
  assert.equal(await read(`document.getElementById('settings-version').textContent`), '0.1.0');
  assert.equal(await read(`document.getElementById('settings-songs-path').title`), '~/Library/Application Support/NOTE/songs');
  await win.clickOn('#settings-reveal-instruments'); await settle();
  assert.equal(await read(`document.getElementById('settings-library-path').title`), '~/Library/Application Support/NOTE/instruments');
  await win.clickOn('#settings-reveal-songs'); await settle();
  assert.deepEqual((await fake.state()).settings.revealed, ['instruments', 'songs'], 'reveal names a folder id only');
  assert.equal((await fake.commands()).filter(c => c.name === 'desktop_settings' && c.args.request.action === 'reveal').every(c => J(Object.keys(c.args.request).sort()) === J(['action', 'folder'])), true, 'never a path');
  await untouched();
  assert.equal(await status(), 'version 0.1.0, songs ~/Library/Application Support/NOTE/songs');
  ok('General: the instrument library\'s and the songs\' folders (Show in Finder by id) and the version');

  // ---- Its deal is the main window's; Sound's Set up… opens it at Assistant and Sound stays docked; a docked Settings
  // stored by an earlier run opens as the window.
  P = win;
  const mainDeal = await main(`import('/src/ui/note-deal.js').then(m => m.NoteDeal.current.id)`);
  assert.equal(await read(`import('/src/ui/note-deal.js').then(m => m.NoteDeal.current.id)`), mainDeal, 'it wears the main window\'s deal');
  await main(`__vizi.sidePanel.show('sound'), true`); await settle();
  await main(`document.querySelector('.sound-setup').click(), true`); await settle();
  assert.equal(await main(`__vizi.sidePanel.shows('settings') + ' ' + __vizi.sidePanel.state.docked?.panel`), 'floating sound', 'Set up… leaves Sound docked');
  await win.waitFor(`document.querySelector('#side-panel [role=radiogroup][aria-label="Settings pages"] [aria-checked=true]')?.textContent === 'Assistant'`, {what: 'its window at Assistant'});
  await main(`__vizi.sidePanel.close('settings'), localStorage.setItem('note.side-panel.v1', JSON.stringify({docked: 'settings', floating: []})), true`);
  P = page; await page.reload();
  await page.waitFor(`!!(window.__vizi && window.NoteDesktop?.snapshot().audio?.initialized)`, {timeout: 30000, what: 'the page after a reload'});
  await page.waitFor(`__vizi.sidePanel.shows('settings') === 'floating'`, {what: 'a stored docked Settings opens as the window'});
  assert.equal(await read(`__vizi.sidePanel.state.docked`), null, 'nothing docked for it');
  ok('Its window wears the main window\'s deal; Set up… opens it at Assistant with Sound still docked; a stored docked Settings opens as the window');

  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS settings window: its own window from ⌘, and the menu, never docked; every page in it on the fake host, the output remembered, MIDI rows, export depth, Assistant');
} finally { close?.(); }
