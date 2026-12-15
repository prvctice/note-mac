// The desktop record UI, headless (docs/recording/AUDIT-UX.md, packages A and F): the real desktop page on the fake
// desktop host (tests/lib/fake-desktop.mjs), muted headless Chrome with its own $TMPDIR profile. No app window, no sound.
//   - With the band closed, ⌘R records Track 1 directly (no record menu), the scene's line counts in and says the track
//     and bar, ⌘R stops it, ⌘Z undoes it and the scene says so. The live regions announce each state once (count-in,
//     recording, stopped), never a beat or a bar.
//   - The header holds "Electric piano" whole.
//   - An audio track in 3 clicks (Track 2 added first: a new song has one track): Track 2's instrument word, Audio (the kit Menu's second item, after MIDI; it closes; Arm, Monitor and the level are on
//     the header), ● (it arms the input; the engine counts in a bar even with the count-in off, and the level runs
//     during it).
//   - Monitor is on the header, and the input sheet's Monitor latch shows the same state; no input opens before Arm or ●.
//   - While ● waits for an input to open, songs stay put ("Stop recording first.") and ● again cancels; after about 8 s
//     it gives up in plain words, and a failing input's error is said each time ● meets it.
//
//   node tests/desktop-ui/record-ui.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';

// Pictures of the Display while it shows a state: artifacts/usability/final/record-ui/.
const SHOTS = resolve(fileURLToPath(new URL('../../', import.meta.url)), 'artifacts/usability/final/record-ui'); mkdirSync(SHOTS, {recursive: true});

const J = JSON.stringify, META = 4, RECORD_KEY = process.platform === 'darwin' ? '⌘R' : 'Ctrl+R';
await withDesktopPage(async ({page, fake, errors}) => {
  const shootDisplay = async name => {
    const r = await page.eval(`(r => ({x: r.left, y: r.top, width: r.width, height: r.height}))(__vizi.display.el.getBoundingClientRect())`);
    const {data} = await page.send('Page.captureScreenshot', {format: 'png', clip: {...r, scale: 2}});
    writeFileSync(resolve(SHOTS, name + '.png'), Buffer.from(data, 'base64'));
  };
  const read = expression => page.eval(expression);
  const scene = () => read(`(window.__noteLast?.() ?? '')`);
  const head = t => `.tracks-head[data-track="${t}"]`;
  const ok = text => console.log('ok', text);
  await read(`__vizi.setTempo(90), true`); await fake.set({tempo: 90});
  await sleep(800);

  // What assistive tech hears: every text change of a live region that is in the accessibility tree (not aria-hidden,
  // not in the closed band, which is inert).
  await read(`(() => { window.__heard = []; const regions = [...document.querySelectorAll('[role=status]')];
    const heard = el => !el.closest('[aria-hidden=true],[inert]') && window.__heard.push(el.textContent);
    for (const el of regions) new MutationObserver(() => { if (el.textContent) heard(el); }).observe(el, {childList: true, characterData: true, subtree: true}); })(), true`);
  // ---- No bare key is a command: the keyboard is an instrument. R, C, M, ⇧M, [ ], { } change nothing in the transport,
  // the click, the loop or the scene (they play no command), and the recording starts only with ⌘R below.
  const SHIFT = 8, quiet = () => read(`[__vizi.looper.state, !!__vizi.looper.countIn, __vizi.looper.loop, __vizi.metronomeState, __vizi.countIn, __vizi.sceneWorld, __vizi.looper.layerCount]`);
  const idle = await quiet(), sentBefore = (await fake.messages('loop')).length;
  for (const [k, m] of [['r', 0], ['c', 0], ['m', 0], ['M', SHIFT], ['[', 0], [']', 0], ['{', SHIFT], ['}', SHIFT], ['R', SHIFT], ['C', SHIFT]]) { await page.key(k, m); await sleep(120); }
  assert.deepEqual(await quiet(), idle, 'a bare r, c, m, [, ], { or } leaves the transport, click, loop and scene alone');
  assert.equal((await fake.messages('loop')).length, sentBefore, 'and sends the native loop nothing');
  assert.equal(await read(`document.getElementById('display-record').getAttribute('aria-pressed')`), 'false');
  ok('Bare r, c, m, ⇧M, [ ], { } do nothing');
  // The named Recall control is reachable before the first take, with Tracks tucked away.
  assert.equal(await read(`document.querySelector('#rail-recall .note-icon-label')?.textContent`), 'Recall');
  assert.match(await read(`document.querySelector('#rail-recall').title`), /^Recall .*before pressing Record/);
  const caps = await read(`['rail-recall', 'mixer-toggle', 'tracks-toggle'].map(id => {
    const canvas = document.querySelector('#' + id + '.has-icon > .note-icon > canvas');
    const {left, top, width, height} = canvas.getBoundingClientRect();
    return {left, top, width, height};
  })`);
  const [clock, mixer, tracks] = caps;
  assert.ok(clock.height && clock.width && clock.height === mixer.height && clock.width === mixer.width);
  assert.equal(clock.top, mixer.top);
  assert.ok(mixer.left > clock.left && Math.abs((mixer.left - clock.left) - (tracks.left - mixer.left)) <= 1,
    'Recall, Mixer and Tracks have even spacing');
  await page.clickOn('#rail-recall');
  await page.waitFor(`document.querySelector('.tracks-sheet[data-kind=recall] .recall-status')?.textContent.includes('Play a few notes')`);
  assert.equal((await fake.messages('recall')).at(-1).action.kind, 'open');
  assert.equal(await read(`document.querySelector('#rail-recall').getAttribute('aria-expanded')`), 'true');
  await page.key('Escape');
  await page.waitFor(`document.activeElement?.id === 'rail-recall' && !document.querySelector('.tracks-sheet[data-kind=recall]')`);
  await page.key('r', META | SHIFT);
  await page.waitFor(`document.querySelector('#rail-recall').getAttribute('aria-expanded') === 'true'`);
  await page.clickOn('#rail-recall');
  await page.waitFor(`document.querySelector('#rail-recall').getAttribute('aria-expanded') === 'false' && !document.querySelector('.tracks-sheet[data-kind=recall]')`);
  // ---- Band closed: ⌘R records directly, the scene says what is happening, ⌘Z undoes.
  assert.equal(await read(`document.body.classList.contains('tracks-open')`), false);
  assert.equal(await read(`document.getElementById('display-record').title`), 'Record Track 1 (' + RECORD_KEY + ')');
  await page.key('r', META);
  await page.waitFor(`__vizi.looper.countIn`, {timeout: 8000, what: '⌘R to count in'});
  await page.waitFor(`/^Count-in [1-4]( · \\d)*$/.test((window.__noteLast?.() ?? ''))`, {what: 'the count-in on the scene'});
  // The count-in is a state: the Display shows it in the time code's place while it lasts (beside ●).
  const shownStatus = () => read(`__vizi.display.el.dataset.status ?? ''`);
  await page.waitFor(`/^count( in)? \\d/.test(__vizi.display.el.dataset.status ?? '')`, {what: 'the count-in on the Display'});
  assert.match(await read(`__vizi.display.el.getAttribute('aria-label')`), /\. count( in)? \d/, 'and in its accessible name');
  assert.equal(await read(`document.querySelector('#rail-recall').disabled`), true);
  await shootDisplay('display-count-in');
  assert.equal(await read(`document.getElementById('record-menu')?.classList.contains('open') ?? false`), false, 'no record menu on desktop');
  ok('⌘R counts in with the band closed; the scene says ' + J(await scene()));
  await page.waitFor(`!__vizi.looper.countIn && __vizi.looper.state === 'recording'`, {timeout: 8000});
  await page.waitFor(`!__vizi.display.el.dataset.status`, {what: 'the count-in gone from the Display as recording starts', timeout: 2000});
  ok('the Display showed the count-in for as long as it lasted');
  for (const k of ['a', 'd', 'g', 'k', 'g', 'd', 'a']) { await page.key(k, 0, 250); await sleep(150); }
  await page.waitFor(`/^Recording Track 1 · bar [1-9]$/.test((window.__noteLast?.() ?? ''))`, {what: 'Recording Track 1 · bar n'});
  ok('The scene says ' + J(await scene()) + ' while it records');
  await page.key('r', META);
  await page.waitFor(`__vizi.looper.state === 'paused' && __vizi.looper.layerCount === 1`, {timeout: 8000, what: '⌘R to stop'});
  await page.waitFor(`/^Stopped · \\d+ bars?$/.test((window.__noteLast?.() ?? ''))`, {what: 'Stopped · n bars'});
  assert.equal(await read(`document.querySelector('#rail-recall').disabled`), false);
  ok('⌘R stops it; the scene says ' + J(await scene()));
  const heard = await read(`window.__heard`);
  assert.deepEqual(heard.filter(t => /bar \d|^Count-in \d|\d · \d/.test(t)), [], 'no beat or bar is announced: ' + J(heard));
  assert.deepEqual(heard, ['Count-in · Track 1', 'Recording Track 1', heard.at(-1)], 'each state once: ' + J(heard));
  assert.match(heard.at(-1), /^Stopped · \d+ bars?$/);
  ok('Announced, once each: ' + J(heard) + ' (the scene line counts, unannounced)');
  await page.key('z', META);
  await page.waitFor(`__vizi.looper.layerCount === 0`, {timeout: 8000, what: '⌘Z with the band closed'});
  assert.ok((await fake.messages('loop')).some(m => m.action === 'undo'), '⌘Z sent the native undo');
  await page.waitFor(`(window.__noteLast?.() ?? '') === 'Last layer undone.'`, {what: 'the undo on the scene'});
  ok('⌘Z undoes it natively with the band closed; the scene says "Last layer undone."');

  // ---- README row 24: a line that lasts (waiting for the first note) comes back after another writer's passing line.
  await read(`__vizi.countIn = 0, true`); await sleep(200);
  await page.key('r', META);
  await page.waitFor(`(window.__noteLast?.() ?? '') === 'Waiting for your first note'`, {what: 'the waiting line'});
  await page.waitFor(`/^waiting /.test(__vizi.display.el.dataset.status ?? '')`, {what: 'waiting for the first note on the Display'});
  await shootDisplay('display-waiting');
  ok('the Display shows ' + J(await shownStatus()) + ' while it waits');
  await read(`__vizi.shell.say('A passing line', 400), true`);
  assert.equal(await scene(), 'A passing line');
  await page.waitFor(`((window.__noteSaid || []).filter(e => e.kind === 'state').at(-1)?.text ?? '') === 'Waiting for your first note'`, {what: 'the waiting state kept under the toast', timeout: 3000});
  await page.key('r', META);
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.state?.phase === 'empty'`, {what: '⌘R to end the wait'});
  await page.waitFor(`((window.__noteSaid || []).filter(e => e.kind === 'state').at(-1)?.text ?? '') !== 'Waiting for your first note'`, {what: 'the waiting state gone'});
  await page.waitFor(`!__vizi.display.el.dataset.status`, {what: 'the wait gone from the Display with it', timeout: 2000});
  ok('"Waiting for your first note" comes back after a passing line on the scene, and goes with the wait');

  // ---- The header holds the longest stock instrument's word whole.
  await fake.send({type: 'trackInstrument', track: 0, id: 'note-electric-piano'});
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(900);
  const word = await read(`(b => ({text: b.textContent, fits: b.scrollWidth <= b.clientWidth}))(document.querySelector(${J(head(0) + ' .tracks-instrument')}))`);
  assert.deepEqual(word, {text: 'Electric piano', fits: true});
  ok('The header holds "Electric piano" whole');

  // ---- An audio track in 3 clicks, with the count-in off.
  await read(`__vizi.countIn = 0, true`); await sleep(200);
  // A new song has one track: Track 2 comes from the Add track key (it is armed), then back to Track 1 as before.
  await page.clickOn('#tracks-band .tracks-add'); await page.waitFor(`__vizi.looper.tracksInUse === 2 && __vizi.looper.armed === 1`, {what: 'Track 2 added and armed'});
  await read(`__vizi.looper.arm(0), true`); await page.waitFor(`__vizi.looper.armed === 0`, {what: 'Track 1 armed again'}); await sleep(300);
  await fake.clearCommands();
  await page.clickOn(head(1) + ' .tracks-instrument');                                                      // 1
  await page.waitFor(`!!document.querySelector('.kit-pop [role=menu][aria-label="Instrument · Track 2"] [data-label=Audio]')`, {what: 'the instrument Menu, MIDI and Audio first'});
  const firsts = await read(`[...document.querySelectorAll('.kit-pop [role=menu] [role^=menuitem]')].slice(0, 2).map(i => [i.dataset.label, i.getAttribute('aria-checked')])`);
  assert.deepEqual(firsts, [['MIDI', 'true'], ['Audio', 'false']], 'what the track plays, first');
  await page.clickOn('.kit-pop [role=menu] [data-label=Audio]');                                            // 2
  await page.waitFor(`!document.querySelector('.kit-pop [role=menu]')`, {what: 'Audio to close the Menu'});
  await page.waitFor(`document.querySelector(${J(head(1))}).dataset.kind === 'audio'`, {what: 'Track 2 to become an audio track'});
  const header = await read(`(h => ({kind: h.dataset.kind, arm: !h.querySelector('.tracks-arm').hidden, monitor: !h.querySelector('.tracks-monitor').hidden, level: !h.querySelector('.tracks-level').hidden, word: h.querySelector('.tracks-instrument').textContent}))(document.querySelector(${J(head(1))}))`);
  assert.deepEqual(header, {kind: 'audio', arm: true, monitor: true, level: true, word: 'Mono 1'});
  assert.equal((await fake.messages('audioArm')).length, 0, 'choosing Audio opens no input');
  ok('Track 2: instrument word, then Audio: the Menu closes and the header shows ' + J(header));
  await page.clickOn('#display-record');                                                                    // 3
  await page.waitFor(`__vizi.looper.countIn`, {timeout: 8000, what: '● to count in on the audio track'});
  const sent = (await fake.messages()).filter(m => ['audioArm', 'countIn', 'loop'].includes(m.type)).map(m => m.type === 'loop' ? m.action : m.type + ':' + (m.enabled ?? m.bars));
  const at = sent.indexOf('audioArm:true'), record = sent.indexOf('record');
  assert.ok(at >= 0 && at < record, '● arms, then records: ' + sent.join(' '));
  assert.ok(!sent.some(m => m.startsWith('countIn:')), 'the count-in setting is never touched: the bar is the engine’s rule');
  assert.equal(await read(`__vizi.countIn`), 0, 'the count-in setting is as it was');
  // The fake input is a sung phrase (1.6 s of sound, 0.6 s rest, on the wall clock): wait for a sound, not a fixed beat.
  await page.waitFor(`+document.querySelector(${J(head(1) + ' .tracks-level')}).dataset.level >= .1`, {timeout: 2500, what: 'the level in the count-in'});
  const level = await read(`(m => ({live: m.dataset.live, shown: m.dataset.level}))(document.querySelector(${J(head(1) + ' .tracks-level')}))`);
  assert.equal(level.live, 'true'); assert.ok(+level.shown >= .1, 'the level runs during the count-in: ' + level.shown);
  assert.equal(await read(`__vizi.looper.countIn`), true, 'still counting in while the level shows');
  // The count-in is a state that lasts: spoken (the band's live region), printed nowhere (DIRECTION.md, Alerts and toasts:
  // no line is laid out in the band).
  assert.match(await read(`(window.__noteSaid || []).filter(e => e.kind === 'state').map(e => e.text).join('|')`), /Count-in /, 'the count-in said as a state');
  assert.equal(await read(`!!document.querySelector('#tracks-band .tracks-held')`), false, 'no line laid out in the band');
  assert.equal(await read(`document.querySelector(${J(head(1) + ' .tracks-arm')}).getAttribute('aria-pressed')`), 'true', 'Arm is lit');
  ok('● armed the input (' + sent.join(' ') + '); the level runs during the one-bar count-in (' + level.shown + ')');
  await page.waitFor(`!__vizi.looper.countIn`, {timeout: 8000});
  const midiOnly = async on => {
    await fake.set({health: {midiOutEnabled: on, monitor: !on}});
    await page.waitFor(`(document.querySelector('#sound-toggle').dataset.monitorMode || '') === ${J(on ? 'MIDI Only' : '')}`,
      {what: on ? 'MIDI Only' : 'back to local monitoring'});
  };
  await midiOnly(true);
  assert.equal(await read(`document.querySelector('#display-record').getAttribute('aria-label')`), 'Stop recording');
  await page.clickOn('#display-record'); await sleep(500);
  ok('3 clicks from an empty Track 2 to an audio take: instrument word, Audio, ●');

  // ---- README row 4: an audio-only take whose input cannot start never runs with nothing capturing. The engine
  // refuses it, the transport stays where it was, and the band says so.
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.state?.phase === 'paused'`, {what: 'the take stopped'});
  await page.waitFor(`document.querySelector('#display-record').getAttribute('aria-disabled') === 'true'`,
    {what: 'MIDI Only blocks Record only after Stop'});
  await page.clickOn('#display-play');
  await page.waitFor(`__vizi.looper.state === 'playing'`, {what: 'MIDI Only allows playing a local song'});
  await page.clickOn('#display-play');
  await page.waitFor(`__vizi.looper.state === 'paused'`, {what: 'MIDI Only allows stopping local playback'});
  await midiOnly(false);
  ok('MIDI Only preserves Stop for an active local take and permits timeline playback');
  await fake.set({refuseTakes: true});
  await page.clickOn('#display-record');
  await page.waitFor(`/nothing was recorded/.test(document.querySelector('.tracks-status')?.textContent || '')`, {what: 'the refusal said'});
  assert.equal(await read(`window.NoteDesktop.snapshot().audio.loop.state.phase`), 'paused', 'no count-in, no take: still paused');
  assert.equal(await read(`document.getElementById('display-record').getAttribute('aria-label')`), 'Record');
  await fake.set({refuseTakes: false});
  ok('An audio take the input cannot start is refused: ' + J(await read(`document.querySelector('.tracks-status').textContent`)));

  // ---- Monitor on the header, not in the input menu.
  // The built-in microphone through the built-in speakers: the feedback guard refuses, and says why.
  await page.clickOn(head(1) + ' .tracks-monitor'); await sleep(300);
  assert.equal((await fake.messages('audioInput')).some(m => m.monitor === true), false, 'no monitoring of the built-in microphone through the speakers');
  const refusal = await read(`(window.__noteLast?.() ?? '')`);
  assert.ok(refusal.length > 0, 'the refusal is said');
  await fake.set({audioTracks: {input: {selected: 'usb-2i2', name: 'Scarlett 2i2 USB', channels: 2}}}); await sleep(400);
  await page.clickOn(head(1) + ' .tracks-monitor'); await sleep(300);
  assert.ok((await fake.messages('audioInput')).some(m => m.track === 1 && m.monitor === true), 'Monitor sent monitor on');
  await page.waitFor(`document.querySelector(${J(head(1) + ' .tracks-monitor')}).getAttribute('aria-pressed') === 'true'`, {what: 'Monitor lit'});
  await page.clickOn(head(1) + ' .tracks-instrument'); await sleep(400);
  // The input sheet (DIRECTION, Corrections from the code: Monitor and latency trim stay on the track's input sheet): its
  // Monitor latch is the header word's state, one setting shown in both.
  const panel = await read(`(m => m && ({open: true, input: !!m.querySelector('.tracks-input'), monitor: m.querySelector('[data-kit=latch][aria-label="Monitor Track 2 input"]')?.getAttribute('aria-pressed')}))(document.querySelector('.tracks-sheet[role=dialog]'))`);
  assert.deepEqual(panel, {open: true, input: true, monitor: 'true'});
  await page.key('Escape'); await sleep(200);
  ok('Monitor is a word on the header (lit while on; the built-in microphone is refused: ' + J(refusal) + ') and the input sheet’s Monitor latch shows the same');

  // ---- ● waiting on an input that does not open: songs stay where they are ("Stop recording first."), ● cancels.
  await page.clickOn(head(1) + ' .tracks-arm'); await page.waitFor(`!window.NoteDesktop.snapshot().audioTracks?.input.open`, {what: 'the input closed'});
  await fake.set({armFails: {error: null}});
  await page.clickOn('#display-record');
  await page.waitFor(`document.getElementById('display-record').getAttribute('aria-label') !== 'Record'`, {what: '● waiting for the input'});
  const NEW = '#side-panel .lib-tools > button';
  await page.clickOn('#library-toggle'); await page.waitFor(`document.querySelectorAll('#side-panel .lib-row').length >= 1 && !document.querySelector(${J(NEW)}).disabled`, {what: 'the Library'});
  await page.waitFor(`(s => { const r = s?.getBoundingClientRect(); return !!r?.width && s.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); })(document.querySelector(${J(NEW)}))`, {what: 'New song on screen'});
  // The panel's way in (its contents rise and fade, side-panel.css) has ended: a press lands where the key stands.
  await page.waitFor(`!document.getElementById('side-panel').getAnimations({subtree: true}).some(a => a.playState === 'running')`, {what: 'the Library settled'});
  const songsBefore = (await fake.songs({kind: 'list'})).songs.length;
  await page.clickOn(NEW);
  await page.waitFor(`document.querySelector('.lib-page').dataset.hint === 'Stop recording first.'`, {what: 'New song refused while ● opens the input'});
  assert.equal((await fake.songs({kind: 'list'})).songs.length, songsBefore, 'no song made');
  await page.clickOn('#library-toggle'); await page.waitFor(`document.getElementById('library-toggle').getAttribute('aria-expanded') === 'false'`, {what: 'the Library closed'}); await sleep(300);
  await page.clickOn('#display-record');
  await page.waitFor(`document.getElementById('display-record').getAttribute('aria-label') === 'Record'`, {what: '● again to cancel'});
  ok('While ● opens the input, New song is refused ("Stop recording first."); ● again cancels');

  // ---- ● gives up on an input that never opens after about 8 s, in plain words; a failing input's error is said, and
  // said again when ● meets the same error.
  const toastText = () => read(`((window.__noteSaid || []).filter(e => e.kind !== 'state').at(-1)?.text ?? '')`);
  await read(`(window.__noteSaid = [], ''), true`);
  const pressed = Date.now();
  await page.clickOn('#display-record');
  await page.waitFor(`document.getElementById('display-record').getAttribute('aria-label') === 'Stop recording'`, {what: '● waiting'});
  await page.waitFor(`document.getElementById('display-record').getAttribute('aria-label') === 'Record'`, {what: '● giving up', timeout: 12000});
  const waited = Date.now() - pressed;
  assert.ok(waited > 7000 && waited < 11000, 'about 8 s: ' + waited);
  assert.equal(await toastText(), 'The input didn’t open. Check Track 2’s input, then press ● again.');
  await page.waitFor(`!/Opening the input/.test((window.__noteLast?.() ?? ''))`, {what: '"Opening the input…" gone', timeout: 2000});
  ok('● gave up after ' + (waited / 1000).toFixed(1) + ' s: ' + J(await toastText()));
  const denied = 'Microphone access is off for NOTE. Turn it on in System Settings › Privacy & Security.';
  await fake.set({armFails: {error: denied}});
  await read(`(window.__noteSaid = [], ''), true`);
  await page.clickOn('#display-record');
  await page.waitFor(`((window.__noteSaid || []).filter(e => e.kind !== 'state').at(-1)?.text ?? '') === ${J(denied)}`, {what: 'the error said'});
  await page.waitFor(`document.getElementById('display-record').getAttribute('aria-label') === 'Record'`, {what: '● ending on the error'});
  await read(`(window.__noteSaid = [], ''), true`);
  await page.clickOn('#display-record');
  await page.waitFor(`((window.__noteSaid || []).filter(e => e.kind !== 'state').at(-1)?.text ?? '') === ${J(denied)}`, {what: 'the same error said again', timeout: 12000});
  await page.waitFor(`document.getElementById('display-record').getAttribute('aria-label') === 'Record'`, {what: '● ending on the same error'});
  ok('A failing input: ● says ' + J(denied) + ', and says it again the next time');
  // A slow input may finish opening after the musician already switched to the DAW and back.
  await fake.set({armFails: {error: null}, audioTracks: {input: {open: false, error: null}}});
  await fake.clearCommands();
  await page.clickOn('#display-record');
  await page.waitFor(`__fakeDesktop.messages('audioArm').some(m => m.enabled)`, {what: 'input opening'});
  await midiOnly(true);
  await page.waitFor(`document.querySelector('#display-record').getAttribute('aria-disabled') === 'true'`,
    {what: 'MIDI Only cancels the pending local take'});
  await fake.clearCommands();
  await page.clickOn('#display-record');
  await page.key('r', META);
  await midiOnly(false);
  await fake.set({armFails: null, audioTracks: {input: {armed: true, open: true, channels: 2, sampleRate: 48000}}});
  await page.waitFor(`NoteDesktop.snapshot().audioTracks.input.open`, {what: 'late input opened'});
  await sleep(300);
  assert.equal((await fake.messages('audioArm')).some(m => m.enabled), false, 'MIDI Only cannot open a microphone');
  assert.equal((await fake.messages('loop')).some(m => m.action === 'record'), false, 'delayed input cannot start a take');
  ok('MIDI Only cancels a pending take before the microphone opens');

  assert.deepEqual(errors, []);
  console.log(J({accepted: true}));
});
