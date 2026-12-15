// One owner per setting (docs/state-machines/README.md pass 4): a setting changed anywhere shows the same value
// everywhere, at once, and stays after a reload. The real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs), muted headless Chrome with its own $TMPDIR profile. No app window, no sound, no mic.
//   - Tempo (README row 13, ts-ui #1): changed by the engine (a song, tap tempo, MCP), by a drag on the Tempo panel's
//     figure, by its arrow keys, and by typing it: the Display's readout, the store's readout, the panel's figure and
//     its spinbutton value, the instrument's tempo and the saved settings all show it. Two quick arrow presses make
//     two steps (each starts from the requested tempo, not the engine's older one); a slow engine never flicks the
//     figure back while it catches up.
//   - Count-in (ts-ui #14): the engine's changes reach the band's Count-in cap; the cap's press reaches the engine.
//   - The click (ts-ui #15): the engine's on/off reaches the session, both buttons, the Play panel's Click latch (lit); a press on the
//     button reaches the engine; the Display reads the session, never a button's attribute.
//   - Sound on/off (ts-ui #11): a press shows at once and a snapshot sent before the engine took it never flicks it
//     back; the engine's own change shows.
//   - Preferences before the first projection (ts-ui #14): a slider moved while the session still loads is kept and
//     sent once the engine's preferences are in, never dropped.
//   - After a reload, every surface shows what was set.
//
//   node tests/desktop-ui/settings.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {desktopPath, openPanelWindow} from '../lib/fake-desktop.mjs';

await withDesktopPage(async ({page, fake, launched}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  // Every tempo surface, as the page shows them.
  const TEMPOS = `({readout: __vizi.readout.bpm, session: __vizi.store.get().session.readout.bpm,
    figure: document.getElementById('bpm-num').textContent, spin: document.getElementById('bpm-display').getAttribute('aria-valuenow'),
    tempo: __vizi.tempo, settings: __vizi.store.get().settings.bpm})`;
  const tempos = () => read(TEMPOS);
  const tempoIs = (bpm, what) => page.waitFor(`(t => t.readout === ${bpm} && t.session === ${bpm} && t.figure === '${bpm}' && t.spin === '${bpm}' && t.tempo === ${bpm})(${TEMPOS})`, {what})
    .catch(async error => { throw Error(error.message + ' ' + JSON.stringify(await tempos())); });
  const engineTempo = async () => (await fake.state()).tempo;

  // ---- Tempo from the engine (a song's load, tap tempo, MCP): every surface, and the saved settings.
  await fake.set({tempo: 133});
  await tempoIs(133, 'the engine\'s tempo on every surface');
  await page.waitFor(`__vizi.store.get().settings.bpm === 133`, {what: 'the engine\'s tempo saved with the settings'});
  ok('The engine\'s tempo (133) shows on the Display, the store, the Tempo panel\'s figure and spinbutton, and is saved');

  // ---- A drag on the Tempo panel's figure.
  const drag = (from, to) => read(`(() => {
    const el = document.getElementById('bpm-display'), at = y => ({clientY: y, pointerId: 7, bubbles: true});
    el.dispatchEvent(new PointerEvent('pointerdown', at(${from})));
    for (let y = ${from}; y >= ${to}; y -= 3) el.dispatchEvent(new PointerEvent('pointermove', at(y)));
    el.dispatchEvent(new PointerEvent('pointerup', at(${to})));
    return true;
  })()`);
  await drag(400, 370); // 30 px up: +10
  await tempoIs(143, 'the dragged tempo on every surface');
  await page.waitFor(`__vizi.store.get().settings.bpm === 143`, {what: 'the drag saved'});
  assert.equal(await engineTempo(), 143, 'the drag reached the engine');
  ok('A drag on the figure (+10) showed 143 everywhere and reached the engine');

  // ---- Arrow keys, twice before a slow engine answers: two steps, and no flick back.
  await fake.set({commandDelay: 700});
  const arrow = () => read(`document.getElementById('bpm-display').dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowUp', bubbles: true})), true`);
  await arrow(); await arrow();
  assert.deepEqual(await tempos(), {readout: 145, session: 145, figure: '145', spin: '145', tempo: 145, settings: 143}, 'two presses, two steps, shown at once (saved when the engine takes it)');
  assert.deepEqual(await read(`__vizi.tempoReaders`), {scenes: 145, transport: 145}, 'the scenes and the transport read the tempo shown, not the saved cache');
  await sleep(350); // state polls carrying the engine's 143 arrive meanwhile
  assert.equal((await tempos()).figure, '145', 'a snapshot sent before the engine took it never flicks the figure back');
  await fake.set({commandDelay: 0});
  await page.waitFor(`__vizi.store.get().settings.bpm === 145`, {what: 'the engine takes 145, and it is saved'});
  await tempoIs(145, 'the stepped tempo');
  assert.equal(await engineTempo(), 145);
  ok('Two quick ↑ on the Tempo panel made two steps (145), never flicked back while the engine caught up');

  // ---- Typing it (the panel's direct entry, as Return commits it).
  await read(`__vizi.setTempo(96), true`);
  await tempoIs(96, 'the typed tempo');
  await page.waitFor(`__vizi.store.get().settings.bpm === 96`, {what: 'the typed tempo saved'});
  assert.equal(await engineTempo(), 96);
  ok('A typed tempo (96) showed everywhere, reached the engine and was saved');

  // ---- Count-in: the engine's change reaches the band's cap; the cap's press reaches the engine.
  const capCountIn = () => read(`document.querySelector('.tracks-count-in').getAttribute('aria-label')`);
  await fake.set({click: {countIn: 2}});
  await page.waitFor(`__vizi.countIn === 2 && __vizi.store.get().settings.countIn === 2`, {what: 'the engine\'s count-in'});
  await page.waitFor(`document.querySelector('.tracks-count-in').getAttribute('aria-label') === 'Count-in: 2 bars'`, {what: 'the cap shows 2 bars'});
  await read(`document.querySelector('.tracks-count-in').click(), true`);
  assert.equal(await capCountIn(), 'Count-in: off', 'the press shows at once');
  await page.waitFor(`__fakeDesktop.state().click.countIn === 0 && __vizi.store.get().settings.countIn === 0`, {what: 'the press reaches the engine and is saved'});
  await read(`document.querySelector('.tracks-count-in').click(), true`);
  await page.waitFor(`__fakeDesktop.state().click.countIn === 1 && __vizi.countIn === 1`, {what: 'count-in 1'});
  // A slow engine: the press shows at once, but the saved cache keeps the engine's value until the engine takes it.
  await page.waitFor(`__vizi.store.get().settings.countIn === 1`, {what: 'count-in 1 saved'});
  await fake.set({commandDelay: 600});
  await read(`document.querySelector('.tracks-count-in').click(), true`);
  assert.equal(await capCountIn(), 'Count-in: 2 bars', 'the press shows at once');
  assert.equal(await read(`__vizi.store.get().settings.countIn`), 1, 'an unanswered request is never saved');
  await sleep(300);
  assert.equal(await read(`__vizi.store.get().settings.countIn`), 1, 'still the engine\'s while it has not answered');
  await fake.set({commandDelay: 0});
  await page.waitFor(`__fakeDesktop.state().click.countIn === 2 && __vizi.store.get().settings.countIn === 2`, {what: 'the engine takes 2 bars, and it is saved'});
  ok('The engine\'s count-in (2) reached the band\'s cap; the cap\'s presses (off, 1 bar, 2 bars) reached the engine, each saved only once the engine took it');

  // A slow snapshot cannot replace a newer dial position. Save only the final acknowledged level.
  await fake.set({click: {volume: 17}});
  await page.waitFor(`__vizi.metronomeVolume === 17 && __vizi.store.get().settings.metronomeVolume === 17`, {what: 'click volume from the engine'});
  await fake.set({commandDelay: 450});
  await read(`__vizi.metronomeVolume = 36, __vizi.metronomeVolume = 0, true`);
  assert.deepEqual(await read(`[__vizi.metronomeVolume, __vizi.store.get().settings.metronomeVolume]`), [0, 17]);
  await fake.set({commandDelay: 0});
  await page.waitFor(`__fakeDesktop.state().click.volume === 0 && __vizi.store.get().settings.metronomeVolume === 0`, {what: 'silent click saved'});
  assert.equal(await read(`__vizi.countIn`), 2, 'volume does not change count-in length');

  // ---- The click: the engine's on/off on every surface; a press reaches the engine.
  const click = () => read(`({session: __vizi.store.get().session.metronomeOn, toggle: document.getElementById('metro-toggle').getAttribute('aria-pressed'),
    rail: document.getElementById('rail-metronome').getAttribute('aria-pressed'), lit: document.getElementById('metro-toggle').classList.contains('lit'),
    word: document.getElementById('metro-toggle').textContent.trim(), saved: __vizi.store.get().settings.metronomeOn})`);
  await fake.set({click: {enabled: true}});
  await page.waitFor(`__vizi.store.get().session.metronomeOn === true`, {what: 'the engine turns the click on'});
  assert.deepEqual(await click(), {session: true, toggle: 'true', rail: 'true', lit: true, word: 'Click', saved: true});
  // The Play panel's Click latch (lit, its label the noun) and the Display read the click's published state, not a button's attribute.
  await read(`document.getElementById('metro-toggle').setAttribute('aria-pressed', 'false'), true`);
  await fake.set({click: {enabled: false}});
  await page.waitFor(`__vizi.store.get().session.metronomeOn === false`, {what: 'the engine turns the click off'});
  assert.deepEqual(await click(), {session: false, toggle: 'false', rail: 'false', lit: false, word: 'Click', saved: false});
  await read(`document.getElementById('metro-toggle').click(), true`);
  await page.waitFor(`__fakeDesktop.state().click.enabled === true && __vizi.store.get().session.metronomeOn === true`, {what: 'a press turns it on in the engine'});
  assert.deepEqual(await click(), {session: true, toggle: 'true', rail: 'true', lit: true, word: 'Click', saved: true});
  ok('The click: the engine\'s on and off reached the session, both buttons, the Click latch\'s light; a press reached the engine');

  // ---- Sound on/off: a press shows at once, never flicks back while the engine catches up.
  const sound = () => read(`({pressed: document.getElementById('sound-toggle').getAttribute('aria-pressed'), muted: __vizi.store.get().session.muted})`);
  await page.waitFor(`document.getElementById('sound-toggle').getAttribute('aria-pressed') === 'true'`, {what: 'sound on'});
  await fake.set({commandDelay: 600});
  await read(`document.getElementById('sound-toggle').click(), true`);
  assert.deepEqual(await sound(), {pressed: 'false', muted: true}, 'the press shows at once');
  await sleep(300); // polls with the engine still monitoring
  assert.deepEqual(await sound(), {pressed: 'false', muted: true}, 'no flick back while the engine catches up');
  await fake.set({commandDelay: 0});
  await page.waitFor(`__fakeDesktop.state().health.monitor === false`, {what: 'the engine stops monitoring'});
  await sleep(200);
  assert.deepEqual(await sound(), {pressed: 'false', muted: true});
  await fake.set({health: {monitor: true}});
  await page.waitFor(`document.getElementById('sound-toggle').getAttribute('aria-pressed') === 'true' && __vizi.store.get().session.muted === false`, {what: 'the engine\'s own change shows'});
  ok('Sound off showed at once and never flicked back; the engine\'s sound on showed');

  // ---- A track's mute, pressed twice before the engine answers: muted, then not (the second press is not lost).
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`, {what: 'the band open'});
  const muteCap = `document.querySelector('.tracks-head[data-track="0"] .tracks-mute')`;
  await fake.clearCommands(); await fake.set({holdLoop: true});
  await read(`${muteCap}.click(), true`);
  assert.equal(await read(`${muteCap}.getAttribute('aria-pressed')`), 'true', 'the press shows at once');
  await read(`${muteCap}.click(), true`);
  assert.deepEqual((await fake.messages('loop')).filter(m => m.action === 'mute').map(m => m.value), [1, 0], 'mute, then unmute');
  await fake.releaseLoop();
  await page.waitFor(`!(__vizi.looper.pending?.() || []).length`, {what: 'the engine answers'});
  assert.equal(await read(`${muteCap}.getAttribute('aria-pressed')`), 'false');
  assert.equal(await read(`window.NoteDesktop.snapshot().audio.loop.state.tracks[0].muted`), false);
  ok('A track\'s mute pressed twice before the engine answered: muted, then unmuted, as the cap showed');

  // ---- The audio input has one owner (ts-ui #16): Settings → Audio's input picker (which replaced Audio & MIDI's
  // Connect and Refresh on desktop) is available while the engine publishes its audio tracks, unavailable again when it
  // stops (the capability gate's one-way release never re-latched), and available once they are back.
  // Settings is a window of its own: its page, a peer of this page's fake (one native side behind both).
  await read(`__vizi.sidePanel.show('settings', {page: 'audio'}), true`);
  const win = await openPanelWindow(launched, 'settings', {}, {}, `!!document.getElementById('settings-input')`);
  await win.waitFor(`!document.getElementById('settings-input').disabled`, {what: 'the input available with the engine\'s audio tracks'});
  await fake.set({noAudioTracks: true});
  await win.waitFor(`document.getElementById('settings-input').disabled`, {what: 'the input unavailable without audio tracks'});
  assert.equal(await win.eval(`document.getElementById('settings-input').getAttribute('aria-label')`), 'Input device: System default');
  await fake.set({noAudioTracks: false});
  await win.waitFor(`!document.getElementById('settings-input').disabled`, {what: 'available again once they are published'});
  win.close(); await read(`__vizi.sidePanel.close('settings'), true`);
  ok('Settings → Audio\'s input follows the engine\'s audio tracks both ways');

  // ---- A missed state delta (ts-ui #13): the page marks its state stale until the full state arrives, and an edit
  // asked for meanwhile reads the revision only then.
  await fake.set({loop: {version: 2, length: 4, layers: [{track: 0, notes: [{beat: 0, duration: 1, midi: 60, velocity: .7}]}]}});
  await page.waitFor(`__vizi.looper.layerCount === 1 && window.NoteDesktop.snapshot().sync === 'ok'`, {what: 'a loop, in sync'});
  await fake.clearCommands(); await fake.set({desync: 8});
  await page.waitFor(`window.NoteDesktop.snapshot().sync === 'stale'`, {what: 'the page marks its state stale'});
  await read(`__vizi.looper.setCycle(0, 2), true`);
  await sleep(150);
  assert.deepEqual(await fake.messages('edit'), [], 'the edit waits for fresh state');
  await page.waitFor(`window.NoteDesktop.snapshot().sync === 'ok'`, {what: 'the full state'});
  await page.waitFor(`__fakeDesktop.messages('edit').length === 1`, {what: 'the edit, once fresh'});
  const [edit] = await fake.messages('edit');
  assert.ok(edit.revision > 0, 'with the revision read after the resync');
  ok('A missed delta marked the state stale; an edit asked for meanwhile went once it was fresh');

  // ---- The one timeline lane (pass 6) with the stale marker (pass 4): two direct edits asked while stale both wait,
  // then go in order, the second reading the revision the first made.
  await page.waitFor(`__vizi.looper.revision >= ${edit.revision} && window.NoteDesktop.snapshot().sync === 'ok'`, {what: 'the first edit shown'});
  await fake.clearCommands(); await fake.set({desync: 8});
  await page.waitFor(`window.NoteDesktop.snapshot().sync === 'stale'`, {what: 'stale again'});
  const id = await read(`__vizi.looper.notes()[0].id`);
  await read(`__vizi.looper.editNote(${id}, {velocity: .5}), __vizi.looper.editNote(${id}, {velocity: .6}), true`);
  await sleep(150);
  assert.deepEqual(await fake.messages('edit'), [], 'both edits wait for fresh state');
  await page.waitFor(`__fakeDesktop.messages('edit').length === 2`, {what: 'both edits, once fresh'});
  const [first, second] = await fake.messages('edit');
  assert.deepEqual([first.action.edits[0].velocity, second.action.edits[0].velocity], [.5, .6], 'in the order they were asked');
  assert.ok(second.revision > first.revision, 'the second reads the revision the first made: ' + first.revision + ' → ' + second.revision);
  ok('Two edits asked while stale went in order once fresh, the second on the first\'s revision (' + first.revision + ' → ' + second.revision + ')');

  // A full state that never comes does not hold the lane: the waiting edit is let go with a message after 15 s, and
  // the next edit goes once the state is fresh. (The second edit's own answer shows first: its lane turn ends there.)
  await page.waitFor(`__vizi.looper.notes().find(n => n.id === ${id})?.velocity === .6 && window.NoteDesktop.snapshot().sync === 'ok'`, {what: 'the second edit shown'});
  await fake.clearCommands(); await fake.set({desync: 1e9});
  await page.waitFor(`window.NoteDesktop.snapshot().sync === 'stale'`, {what: 'stale, with no full state coming'});
  await read(`__vizi.looper.setCycle(0, 2), true`);
  await page.waitFor(`document.body.textContent.includes('The timeline is still updating')`, {timeout: 20000, what: 'the message after 15 s'});
  await fake.set({desync: 0});
  await page.waitFor(`window.NoteDesktop.snapshot().sync === 'ok'`, {what: 'fresh again'});
  await read(`__vizi.looper.setCycle(2, 4), true`);
  await page.waitFor(`__fakeDesktop.messages('edit').length >= 1`, {what: 'the next edit'});
  await sleep(200);
  assert.deepEqual((await fake.messages('edit')).map(m => m.action.start), [2], 'the edit let go never reached the engine; the next one did');
  ok('A full state that never came let the waiting edit go with a message after 15 s; the next edit went once fresh');

  // ---- After a reload: what was set shows everywhere (the saved settings are the engine's).
  await read(`__vizi.setTempo(121), true`);
  await page.waitFor(`__vizi.store.get().settings.bpm === 121`, {what: 'tempo 121 saved'});
  await page.reload();
  await page.waitFor(`!!(window.__vizi && window.NoteDesktop?.snapshot().audio?.initialized)`, {timeout: 30000, what: 'the page after a reload'});
  await tempoIs(121, 'the tempo after a reload');
  await page.waitFor(`__vizi.countIn === 2 && document.querySelector('.tracks-count-in').getAttribute('aria-label') === 'Count-in: 2 bars'`, {what: 'the count-in after a reload'});
  ok('After a reload: tempo 121 and count-in 2 on every surface');

  // ---- A slider moved before the engine's preferences are in is kept and sent, never dropped.
  await read(`sessionStorage.setItem('fake-desktop:initialize-delay', '2500'), true`);
  await page.goto(page.url(desktopPath({mute: false})));
  await page.waitFor(`!!(window.__vizi && document.getElementById('set-reverb'))`, {timeout: 30000, what: 'the page, still loading its session'});
  assert.equal(await read(`!!window.NoteDesktop.snapshot().audio?.initialized`), false, 'the engine\'s preferences are not in yet');
  const before = await read(`__vizi.store.get().settings.reverb`), moved = before > .5 ? .21 : .79;
  await read(`(i => { i.value = '${moved}'; i.dispatchEvent(new Event('input', {bubbles: true})); return true; })(document.getElementById('set-reverb'))`);
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.initialized === true`, {timeout: 15000, what: 'the engine\'s preferences arrive'});
  await page.waitFor(`__fakeDesktop.messages('sound').some(m => Math.abs(m.reverb - ${moved}) < 1e-9)`, {what: 'the early move sent to the engine'});
  assert.equal(await read(`__vizi.store.get().settings.reverb`), moved, 'the early move kept over the engine\'s older value');
  ok(`A reverb move made while the session loaded (${moved}) was kept and sent once the engine's preferences came in`);
  console.log(JSON.stringify({accepted: true}));
});
