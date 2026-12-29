// Panels pop out into windows of their own, on the real desktop page and
// the fake host (headless, muted, no app window). Each panel's window is a second page on a peer of the main page's fake
// (one native side behind both), at the native first size, 720 x 760.
//   - The Mixer: the head's pop-out key; the window shows the strips and their values, which are the main window's (the
//     mixer bridge); a fader moved in the window is heard by the main window (and the engine); one moved in the main
//     window shows in the window; Mute there mutes the band's track; the meters move; Put back docks it again.
//   - The Library: pops out; the window lists the songs; New song there makes a song the main window's band then plays;
//     a song deleted there is undone by ⌘Z in the main window (and, deleted again, by ⌘Z in the window);
//     an export from it opens the Export window over the window that asked; Put back docks it.
//   - Sound: pops out; the window lists the instruments with the main window's lit; an instrument chosen, a knob turned
//     and the pad dragged in the window reach the main window and the engine (the window draws its pad's dot at once);
//     a choice made in the main window shows in the window; Put back docks it. An instrument chosen in either window
//     shows its own knobs (names and values) in both at once, never the previous instrument's under its name; the main
//     window's knobs always print a value; a knob gesture begun before the instrument changed never reaches the new
//     instrument's control, and a move the main window is sent for an instrument no longer playing is dropped.
//   - Play: pops out; the window shows the tempo; a drag on the tempo, the mode, root and scale chosen
//     in the window reach the main window (and the engine); the main window's tempo shows in the window; Put
//     back docks it.
//   - Visual: pops out; the window lists the scenes with the main window's lit; a scene chosen in either shows in both;
//     Put back docks it.
//   - Visual opens compact to fit all sixteen scenes, then returns to tall when enlarged. Other panels open tall.
// Pictures of each popped-out panel in artifacts/usability/final/pop-windows/.
//   node tests/desktop-ui/pop-windows.mjs        (needs npm run build:ts)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {sleep} from '../lib/browser.mjs';
import {openPanelWindow} from '../lib/fake-desktop.mjs';
import {SONG, withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const SHOTS = resolve(ROOT, 'artifacts/usability/final/pop-windows'); mkdirSync(SHOTS, {recursive: true});
const J = JSON.stringify, ok = t => console.log('ok', t);

await withDesktopPage(async ({page, fake, errors, launched}) => {
  const read = e => page.eval(e);
  const shoot = async (p, name) => { await sleep(500); const {data} = await p.send('Page.captureScreenshot', {format: 'png'}); writeFileSync(resolve(SHOTS, name + '.png'), Buffer.from(data, 'base64')); };
  const popOut = async id => {
    await read(`__vizi.sidePanel.show(${J(id)}), true`); await page.waitFor(`__vizi.sidePanel.shows(${J(id)}) === 'docked'`, {what: id + ' docked'}); await sleep(700);
    assert.equal(await read(`document.getElementById('side-panel-pop-out').hidden`), false, id + ' has a pop-out key');
    await page.clickOn('#side-panel-pop-out');
    await page.waitFor(`__vizi.sidePanel.shows(${J(id)}) === 'floating'`, {what: id + ' floating'});
    assert.ok(id in (await fake.state()).panels.open, id + ': its window asked for');
    const w = await openPanelWindow(launched, id, {}, {}, `!!document.querySelector('#side-panel:not([hidden]) .kit-shell')`);
    await sleep(900);
    assert.equal(await w.eval(`document.querySelector('#side-panel .kit-shell').classList.contains('short')`), id === 'visual', id + ': only Visual opens compact');
    return w;
  };
  const putBack = async (w, id) => {
    await w.clickOn('#side-panel-put-back');
    await page.waitFor(`__vizi.sidePanel.shows(${J(id)}) === 'docked'`, {what: id + ' docked again after Put back'});
    w.close();
  };
  await fake.set({loop: SONG}); await sleep(900);

  // ---- The Mixer.
  const mx = await popOut('mixer');
  await mx.waitFor(`document.querySelectorAll('#side-panel .mx-strip:not([hidden])').length >= 3`, {what: 'the strips in the window'});
  await read(`__vizi.mixer.set('track0', {level: -6}), true`);
  await mx.waitFor(`/-6|−6/.test(document.getElementById('mixer-track0-level')?.getAttribute('aria-valuetext') || document.getElementById('mixer-track0-level')?.getAttribute('aria-valuenow') || '')`, {what: 'the main window\'s fader move shown in the window'});
  await mx.eval(`document.getElementById('mixer-track0-high').focus(), true`);
  await mx.key('ArrowUp'); await mx.key('ArrowUp');
  await page.waitFor(`__vizi.mixer.get('track0').high === 1`, {what: 'two Up in the window heard by the main window mixer'});
  const muteBefore = await read(`__vizi.looper.muted(0)`);
  await mx.eval(`document.querySelector("#side-panel .mx-strip[data-channel=track0] [data-kit=latch]").click(), true`);
  await page.waitFor(`__vizi.looper.muted(0) === ${!muteBefore}`, {what: 'Mute in the window mutes the band track'});
  await mx.waitFor(`document.querySelector("#side-panel .mx-strip[data-channel=track0] [data-kit=latch]").getAttribute('aria-pressed') === '${!muteBefore}'`, {what: 'the window lit from the main window'});
  await mx.eval(`document.querySelector("#side-panel .mx-strip[data-channel=track0] [data-kit=latch]").click(), true`);
  await page.waitFor(`__vizi.looper.muted(0) === ${muteBefore}`, {what: 'and back'});
  assert.ok((await fake.commands()).some(c => c.name === 'desktop_command' && c.args.message.type === 'metering' && c.args.message.enabled), 'the window asks for the meters lane');
  await shoot(mx, 'mixer');
  await putBack(mx, 'mixer');
  ok('Mixer: pops out; its strips are the main window\'s both ways (a fader, a knob, Mute); the meters lane; Put back docks it');

  // ---- The Library.
  const lib = await popOut('library');
  await lib.waitFor(`document.querySelectorAll('#side-panel .lib-row').length >= 1`, {what: 'the songs in the window'});
  const before = (await fake.state()).songs.songs.length;
  await lib.clickOn('#side-panel .lib-tools > button');
  await page.waitFor(`__fakeDesktop.state().songs.songs.length === ${before + 1}`, {what: 'New song in the window makes a song'});
  await lib.waitFor(`document.querySelectorAll('#side-panel .lib-row').length === ${before + 1}`, {what: 'the window lists it'});
  // A song deleted in the window: ⌘Z in the main window undoes it (the undo is the app's, not one window's).
  const libRows = () => fake.state().then(st => st.songs.songs.length);
  const n2 = await libRows(), victim = await lib.eval(`[...document.querySelectorAll('#side-panel .lib-row')].find(r => !r.classList.contains('lit'))?.dataset.songId`);
  assert.ok(victim, 'a song other than the open one');
  await lib.eval(`document.querySelector('#side-panel .lib-row[data-song-id=${J(victim)}] [aria-label^="Options for "]').click(), true`);
  await lib.waitFor(`[...document.querySelectorAll('.kit-pop [role=menu] [role=menuitem]')].some(b => b.textContent === 'Delete song')`, {what: 'its row menu'});
  await lib.key('End'); await sleep(100); await lib.key('Enter');
  await page.waitFor(`__fakeDesktop.state().songs.songs.length === ${n2 - 1}`, {what: 'the song deleted in the window'});
  await lib.waitFor(`!document.getElementById('library-undo').hidden`, {what: 'the window offers Undo'});
  // The main window hears of it from the app's next state, later than the window on a busy machine.
  await page.waitFor(`document.body.textContent.includes('to undo')`, {what: 'the main window offers Undo too'});
  await read(`document.activeElement?.blur?.(), true`);
  await page.key('z', 4);
  await page.waitFor(`__fakeDesktop.state().songs.songs.some(s => s.id === ${J(victim)})`, {what: '⌘Z in the main window restores the song deleted in the window'});
  await lib.waitFor(`document.getElementById('library-undo').hidden`, {what: 'and the window\'s Undo goes'});
  // And the other way: deleted in the window again, undone with ⌘Z in the window.
  await lib.waitFor(`!!document.querySelector('#side-panel .lib-row[data-song-id=${J(victim)}] [aria-label^="Options for "]')`, {what: 'the window lists it again'});
  await lib.eval(`document.querySelector('#side-panel .lib-row[data-song-id=${J(victim)}] [aria-label^="Options for "]').click(), true`);
  await lib.waitFor(`[...document.querySelectorAll('.kit-pop [role=menu] [role=menuitem]')].some(b => b.textContent === 'Delete song')`, {what: 'its row menu again'});
  await lib.key('End'); await sleep(100); await lib.key('Enter');
  await page.waitFor(`__fakeDesktop.state().songs.songs.length === ${n2 - 1}`, {what: 'deleted again'});
  await lib.eval(`document.activeElement?.blur?.(), true`);
  await lib.key('z', 4);
  await page.waitFor(`__fakeDesktop.state().songs.songs.some(s => s.id === ${J(victim)})`, {what: '⌘Z in the window restores it'});
  // An export from it: the Export window over the window that asked.
  await fake.set({loop: SONG, exportMs: 600}); await sleep(600);
  await lib.eval(`(() => { const r = document.querySelector('#side-panel .lib-row.lit') || document.querySelector('#side-panel .lib-row'); r.querySelector('[aria-label^="Export "]').click(); return true; })()`); await sleep(300);
  await lib.eval(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].find(i => i.dataset.label === 'WAV').click(), true`);
  await lib.waitFor("!!document.querySelector('dialog.export-range[open]')", {what: 'the song range sheet in the Library window'});
  await lib.clickOn('.export-presets button[value=song]');
  await lib.clickOn('dialog.export-range button.primary');
  await page.waitFor(`__fakeDesktop.state().dialogs.export?.open === true`, {what: 'the Export window asked for from the Library window'});
  const asked = (await fake.commands()).filter(c => c.name === 'desktop_panel' && c.args.request.kind === 'dialog').length;
  assert.ok(asked >= 1, 'a dialog asked for');
  await shoot(lib, 'library');
  await page.waitFor(`!__fakeDesktop.state().songsState.exporting`, {what: 'the export over', timeout: 10000});
  await fake.panelWindow('export', 'closed');
  await putBack(lib, 'library');
  ok('Library: pops out; New song there; a song deleted there is undone by ⌘Z in either window; its export opens the Export window over it; Put back docks it');

  // ---- Sound: its state and actions are the main window's (the sound bridge), its view built in the window.
  const sd = await popOut('sound');
  const wrows = () => sd.eval(`[...document.querySelectorAll('#side-panel #instrument-buttons .kit-row > button.main')].map(b => [b.getAttribute('aria-label'), b.getAttribute('aria-pressed')])`);
  await sd.waitFor(`document.querySelectorAll('#side-panel #instrument-buttons .kit-row > button.main').length >= 6`, {what: 'the instruments in the window'});
  const litNow = async () => (await wrows()).filter(([, p]) => p === 'true').map(([n]) => n);
  assert.deepEqual(await litNow(), [await read(`__vizi.readout.sound`)], 'the window lights the main window\'s instrument');
  // Choose an instrument in the window: the engine is asked, the main window and the window follow.
  const wcenter = (w, sel) => w.eval(`(r => r && r.width ? {x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height, l: r.left, t: r.top} : null)(document.querySelector(${J(sel)})?.getBoundingClientRect())`);
  const wrow = name => `#side-panel #instrument-buttons button[aria-label=${J(name)}]`;
  // The knobs both windows show (name=printed value, in order), and the instrument whose knobs the Organ declares.
  const knobsIn = (w, scope) => w.eval(`[...document.querySelectorAll(${J(scope + ' .sound-pad-knob')})].filter(r => !r.hidden).map(r => r.querySelector('[role=slider]')?.getAttribute('aria-label') + '=' + document.getElementById(r.querySelector('input').id + '-val').textContent)`);
  const wknobs = () => knobsIn(sd, '#side-panel'), mknobs = () => knobsIn(page, '');
  const declared = name => read(`(window.NoteDesktop?.snapshot?.library?.instruments || __fakeDesktop.state().library?.instruments || []).find(e => e.name === ${J(name)})?.controls?.filter(c => /^k\\d$/.test(c.name)).map(c => c.label)`);
  const organKnobs = await declared('Organ');
  assert.ok(organKnobs?.length, 'the fake library declares the Organ\'s knobs');
  if (await sd.eval(`document.querySelector('#side-panel [data-family=Pianos]').getAttribute('aria-expanded') !== 'true'`)) {
    await sd.clickOn('#side-panel [data-family=Pianos]'); await sleep(200);
  }
  await sd.eval(`document.querySelector(${J(wrow('Organ'))}).scrollIntoView({block: 'nearest'}), true`); await sleep(150);
  { const b = await wcenter(sd, wrow('Organ')); await sd.click(b.x, b.y); }
  // At once, before the main window has served the choice back: the window shows the Organ's own knobs under its name.
  assert.deepEqual((await wknobs()).map(k => k.split('=')[0]), organKnobs, 'the window shows the Organ\'s knobs the moment it is chosen there');
  assert.equal(await sd.eval(`document.querySelector('#side-panel .instrument-editor .space-subtitle')?.textContent`), 'Organ', 'under the Organ\'s name');
  await page.waitFor(`__vizi.readout.sound === 'Organ'`, {what: 'Organ chosen in the window reaches the main window'});
  assert.equal((await fake.messages('instrument')).at(-1)?.id, 'note-organ', 'the engine is asked for the Organ');
  // The main window shows the same knobs, names and values, the moment it has the choice; every knob prints a value.
  { const m = await mknobs(); assert.deepEqual(m.map(k => k.split('=')[0]), organKnobs, 'the main window shows the Organ\'s knobs with the choice');
    assert.ok(m.every(k => k.split('=')[1]), 'the main window\'s knobs each print a value: ' + J(m)); }
  await sd.waitFor(`${J(await mknobs())}.join('|') === [...document.querySelectorAll('#side-panel .sound-pad-knob')].filter(r => !r.hidden).map(r => r.querySelector('[role=slider]')?.getAttribute('aria-label') + '=' + document.getElementById(r.querySelector('input').id + '-val').textContent).join('|')`, {what: 'both windows show the same knobs and values'});
  // A knob turned in the window: the engine follows.
  const wknob = label => `#side-panel .panel-row:not([hidden]) [role=slider][aria-label=${J(label)}]`;
  const firstKnob = await sd.eval(`document.querySelector('#side-panel .sound-pad-knob:not([hidden]) [role=slider]')?.getAttribute('aria-label')`);
  assert.equal(firstKnob, organKnobs[0], 'the Organ\'s first knob shows in the window');
  const kv = () => read(`+document.getElementById('set-k1').value`);
  const k0 = await kv(), kb = await wcenter(sd, wknob(firstKnob));
  assert.equal(await sd.eval(`+document.getElementById('set-k1').value`), k0, 'the window\'s knob starts where the main window\'s is');
  await sd.mouse('mouseMoved', kb.x, kb.y); await sd.mouse('mousePressed', kb.x, kb.y);
  for (let i = 1; i <= 8; i++) { await sd.mouse('mouseMoved', kb.x, kb.y - i * 4, {held: true, button: 'left'}); await sleep(16); }
  await sd.mouse('mouseReleased', kb.x, kb.y - 32);
  await page.waitFor(`Math.abs(+document.getElementById('set-k1').value - ${Math.min(1, k0 + .2)}) < .011`, {what: 'the knob turned in the window reaches the main window (' + k0 + ')'});
  await page.waitFor(`__fakeDesktop.messages('soundFields').some(m => m.action.kind === 'controls' && Math.abs(m.action.values.k1 - ${Math.min(1, k0 + .2)}) < .011)`, {what: 'and the engine'});
  // The pad dragged in the window: its dot follows at once, the engine follows.
  const pad = await wcenter(sd, '#side-panel #sound-pad-surface');
  await sd.mouse('mouseMoved', pad.l + pad.w * .5, pad.t + pad.h * .5); await sd.mouse('mousePressed', pad.l + pad.w * .5, pad.t + pad.h * .5);
  for (let i = 1; i <= 10; i++) { await sd.mouse('mouseMoved', pad.l + pad.w * (.5 + i * .03), pad.t + pad.h * (.5 - i * .025), {held: true, button: 'left'}); await sleep(16); }
  assert.equal(await sd.eval(`document.querySelector('#side-panel .sound-pad-point').style.left`), '80%', 'the window draws its own dot at once');
  await sd.mouse('mouseReleased', pad.l + pad.w * .8, pad.t + pad.h * .25);
  await page.waitFor(`(l => l && Math.abs(l.pad_x - .8) < .02 && Math.abs(l.pad_y - .75) < .02)(__fakeDesktop.messages('soundFields').filter(m => m.action.kind === 'controls' && m.action.values.pad_x != null).map(m => m.action.values).at(-1))`, {what: 'the pad drag in the window reaches the engine'});
  await sleep(700);
  assert.equal(await sd.eval(`document.querySelector('#side-panel .sound-pad-point').style.left`), '80%', 'the dot stays where the drag ended');
  // A change in the main window shows in the window: Electric piano chosen there.
  await read(`document.querySelector('#panel-park #instrument-buttons button[aria-label="Electric piano"]').click(), true`);
  await sd.waitFor(`document.querySelector('#side-panel #instrument-buttons .kit-row.lit > button.main')?.getAttribute('aria-label') === 'Electric piano'`, {what: 'the main window\'s choice shows in the window'});
  const epKnobs = await declared('Electric piano');
  await sd.waitFor(`${J(epKnobs)}.join('|') === [...document.querySelectorAll('#side-panel .sound-pad-knob')].filter(r => !r.hidden).map(r => r.querySelector('[role=slider]')?.getAttribute('aria-label')).join('|')`, {what: 'and its knobs'});
  // A gesture begun before a change: a knob pressed in the window on the Electric piano, the Organ chosen in the main
  // window meanwhile; the rest of the drag never reaches the Organ's knob.
  { const kb2 = await wcenter(sd, wknob(epKnobs[0]));
    await sd.mouse('mouseMoved', kb2.x, kb2.y); await sd.mouse('mousePressed', kb2.x, kb2.y);
    await sd.mouse('mouseMoved', kb2.x, kb2.y - 4, {held: true, button: 'left'}); await sleep(120);
    await read(`document.querySelector('#panel-park #instrument-buttons button[aria-label="Organ"]').click(), true`);
    await sd.waitFor(`${J(organKnobs)}.join('|') === [...document.querySelectorAll('#side-panel .sound-pad-knob')].filter(r => !r.hidden).map(r => r.querySelector('[role=slider]')?.getAttribute('aria-label')).join('|')`, {what: 'the main window\'s Organ shows in the window mid-gesture'});
    const sentBefore = (await fake.messages('soundFields')).filter(m => m.action.kind === 'controls' && m.action.values.k1 != null).length, organK1 = await kv();
    for (let i = 2; i <= 9; i++) { await sd.mouse('mouseMoved', kb2.x, kb2.y - i * 4, {held: true, button: 'left'}); await sleep(16); }
    await sd.mouse('mouseReleased', kb2.x, kb2.y - 36); await sleep(500);
    assert.equal((await fake.messages('soundFields')).filter(m => m.action.kind === 'controls' && m.action.values.k1 != null).length, sentBefore, 'the rest of a gesture begun on the Electric piano sends nothing');
    assert.equal(await kv(), organK1, 'the Organ\'s knob in the main window is untouched');
    assert.equal(await sd.eval(`+document.getElementById('set-k1').value`), organK1, 'and the window shows the Organ\'s value');
    // A move sent for an instrument no longer playing (a late ask from the window) is dropped by the main window.
    await sd.eval(`localStorage.setItem('note.panel-ask.v1', JSON.stringify({bridge: 'sound', action: 'pad', args: [{k1: 0.02}, 'note-electric-piano'], id: 'late-' + Date.now()})), true`); await sleep(400);
    assert.equal(await kv(), organK1, 'a move for the Electric piano does not reach the Organ');
    assert.equal((await fake.messages('soundFields')).filter(m => m.action.kind === 'controls' && m.action.values.k1 != null).length, sentBefore, 'nor the engine'); }
  // And back to the Electric piano from the main window, as the rest of this test left it.
  await read(`document.querySelector('#panel-park #instrument-buttons button[aria-label="Electric piano"]').click(), true`);
  await sd.waitFor(`document.querySelector('#side-panel #instrument-buttons .kit-row.lit > button.main')?.getAttribute('aria-label') === 'Electric piano'`, {what: 'the Electric piano again'});
  await shoot(sd, 'sound');
  await putBack(sd, 'sound');
  assert.equal(await read(`document.querySelector('#side-panel #instrument-buttons .kit-row.lit > button.main')?.getAttribute('aria-label')`), 'Electric piano', 'docked again, as it was left');
  ok('Sound: pops out; its instrument, knobs and pad are the main window\'s both ways (the engine follows a choice, a knob and the pad); Put back docks it');

  // ---- Play: the tempo and the key are the main window's (the play bridge).
  const pl = await popOut('play');
  const tempoNow = () => read(`__vizi.tempo`);
  await pl.waitFor(`document.getElementById('bpm-num')?.textContent === String(${await tempoNow()})`, {what: 'the window shows the tempo'});
  // The floating knob sends the same command. A change in the main window repaints it.
  const dial = await wcenter(pl, '#metronome-volume .dial');
  await pl.mouse('mouseMoved', dial.x, dial.y); await pl.mouse('mousePressed', dial.x, dial.y);
  await pl.mouse('mouseMoved', dial.x, dial.y + 16, {held: true, button: 'left'});
  await pl.mouse('mouseReleased', dial.x, dial.y + 16);
  await page.waitFor(`__vizi.metronomeVolume === 15 && __fakeDesktop.state().click.volume === 15`, {what: 'floating click volume reaches the engine'});
  await read(`__vizi.metronomeVolume = 0, true`);
  await pl.waitFor(`document.querySelector('#metronome-volume').getAttribute('aria-valuenow') === '0'`, {what: 'floating click volume follows the main window'});
  // The tempo's drag in the window.
  const t0 = await tempoNow(), bpm = await wcenter(pl, '#side-panel #bpm-display');
  await pl.mouse('mouseMoved', bpm.x, bpm.y); await pl.mouse('mousePressed', bpm.x, bpm.y);
  for (let i = 1; i <= 10; i++) { await pl.mouse('mouseMoved', bpm.x, bpm.y - i * 3, {held: true, button: 'left'}); await sleep(16); }
  await pl.mouse('mouseReleased', bpm.x, bpm.y - 30);
  await page.waitFor(`__vizi.tempo === ${t0 + 10}`, {what: 'a drag up 30 px in the window raises the tempo 10 bpm (' + t0 + ')'});
  assert.equal((await fake.messages('tempo')).at(-1)?.bpm, t0 + 10, 'the engine was asked');
  // A change in the main window shows in the window.
  await read(`__vizi.setTempo(${t0 + 20}), true`);
  await pl.waitFor(`document.getElementById('bpm-num')?.textContent === '${t0 + 20}'`, {what: 'the main window\'s tempo shows in the window'});
  // Mode, root, scale chosen in the window.
  const wradio = (group, name) => `[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label=${J(group)}] [role=radio]')].find(b => (b.getAttribute('aria-label') || b.textContent) === ${J(name)})`;
  const wchoose = async (group, name) => { const b = await pl.eval(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(${wradio(group, name)}.getBoundingClientRect())`); await pl.click(b.x, b.y); await sleep(300); };
  await wchoose('Mode', 'In key'); await wchoose('Root note', 'D');
  // The scale is a picker: its Menu in the window.
  const sp = await wcenter(pl, '#side-panel [data-kit=picker][aria-label^="Scale:"]');
  await pl.click(sp.x, sp.y); await sleep(250);
  const minor = await pl.eval(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))(document.querySelector('.kit-pop [role=menuitemradio][data-label="Minor"]').getBoundingClientRect())`);
  await pl.click(minor.x, minor.y); await sleep(300);
  await page.waitFor(`(s => s.scaleMode === 'scale' && s.root === 2 && s.scale === 'naturalMinor')(__vizi.store.get().settings)`, {what: 'mode, root and scale chosen in the window reach the main window'});
  assert.equal(await read(`__vizi.readout.key`), 'D minor', 'the Display\'s key follows');
  await shoot(pl, 'play-key-tempo');
  await shoot(pl, 'play');
  await putBack(pl, 'play');
  ok('Play: pops out; its tempo (a drag), mode, root and scale are the main window\'s both ways; Put back docks it');

  // ---- Visual: the scenes are the main window's scene shell's (the visual bridge).
  const vi = await popOut('visual');
  const scenes = await read(`window.NoteScenes.panel.map(s => s.id)`);
  await vi.waitFor(`document.querySelectorAll('#side-panel .vis-row').length === ${scenes.length}`, {what: 'the scenes in the window'});
  assert.deepEqual(await vi.eval(`[...document.querySelectorAll('#side-panel .vis-row')].map(r => r.dataset.sceneId)`), scenes);
  const wholeList = `(el => el.scrollHeight <= el.clientHeight + 1)(document.querySelector('.vis-list-col .kit-scroller > .scroll'))`;
  assert.ok(await vi.eval(wholeList), 'all scenes fit the compact window');
  const vlit = () => vi.eval(`document.querySelector('#side-panel .vis-row.lit')?.dataset.sceneId`);
  assert.equal(await vlit(), await read(`__vizi.sceneWorld`), 'the window lights the main window\'s scene');
  await vi.clickOn(`#side-panel .vis-row[data-scene-id=aquarium] > button.main`);
  await page.waitFor(`__vizi.sceneWorld === 'aquarium'`, {what: 'a scene chosen in the window switches the main window\'s'});
  await read(`__vizi.shell.visual.choose('constellation'), true`);
  await vi.waitFor(`document.querySelector('#side-panel .vis-row.lit')?.dataset.sceneId === 'constellation'`, {what: 'the main window\'s scene shows in the window'});
  await shoot(vi, 'visual');
  // (The tall form of the sixteen visuals needs a window a little past 860.)
  await vi.send('Emulation.setDeviceMetricsOverride', {width: 720, height: 920, deviceScaleFactor: 1, mobile: false});
  await vi.waitFor(`!document.querySelector('#side-panel .kit-shell').classList.contains('short')`, {what: 'Visual returns to tall with room for every row'});
  assert.ok(await vi.eval(wholeList), 'all scenes fit the tall window');
  await putBack(vi, 'visual');
  ok('Visual: pops out; its scenes are the main window\'s both ways; Put back docks it');

  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS pop windows: the Mixer, the Library, Sound, Play and Visual pop out, live both ways, and go back; pictures in ' + SHOTS);
});
