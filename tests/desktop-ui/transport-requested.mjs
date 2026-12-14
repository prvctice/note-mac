// The transport's requested state (docs/state-machines/README.md pass 3, rows 16 and 17): each press of ●, ▶/■, ↻ or a
// track does exactly one thing and matches what the screen shows, while the engine has not answered yet. The real
// desktop page on the fake desktop host (tests/lib/fake-desktop.mjs), muted headless Chrome with its own $TMPDIR
// profile. No app window, no sound, no mic. The fake holds loop messages (holdLoop) as a busy engine's queue does.
//   - A double click on ● sends record once; ● shows the take starting until the engine answers.
//   - ↻ twice before the engine answers turns the loop off and on again (the second press is not lost).
//   - ■ while a Play is still preparing cancels it: no play is sent. ■ right after a Play the engine has not answered
//     sends stop, and the transport ends stopped.
//   - ● right after selecting a track records that track: selecting MIDI Track 1 after audio Track 2 and pressing ●
//     records Track 1 at once instead of opening Track 2's input and dropping the take.
//   - The record target reads the published phase: the engine's phase is in every loop state the page reads.
//   - A reloaded page issues no ticket below what the engine last answered: before its first loop state a press goes
//     without one, after it the tickets start above the engine's.
//
//   node tests/desktop-ui/transport-requested.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  const head = t => `.tracks-head[data-track="${t}"]`;
  const loops = async action => (await fake.messages('loop')).filter(m => !action || m.action === action);
  const phase = () => read(`window.NoteDesktop.snapshot().audio?.loop?.state?.phase ?? null`);
  const recordCap = () => read(`(b => ({label: b.getAttribute('aria-label'), pressed: b.getAttribute('aria-pressed')}))(document.getElementById('display-record'))`);
  const playCap = () => read(`document.getElementById('display-play').getAttribute('aria-label')`);
  const pending = () => read(`(__vizi.looper.pending?.() || []).map(i => i.action)`);
  await read(`__vizi.setTempo(120), true`); await fake.set({tempo: 120});
  await read(`__vizi.countIn = 1, true`);
  await sleep(800);
  assert.equal(await phase(), 'empty', 'the published phase reaches the page');

  // ---- A double click on ● records once.
  await fake.clearCommands(); await fake.set({holdLoop: true});
  await page.clickOn('#display-record'); await page.clickOn('#display-record');
  await sleep(150);
  assert.deepEqual((await loops()).map(m => m.action), ['record'], 'two clicks, one record');
  assert.ok((await loops('record'))[0].ticket > 0, 'the request carries its ticket');
  assert.deepEqual(await recordCap(), {label: 'Stop recording', pressed: 'true'}, '● shows the take requested');
  assert.deepEqual(await pending(), ['record']);
  await fake.releaseLoop();
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.state?.phase === 'countIn'`, {what: 'the engine counts in'});
  await page.waitFor(`!(__vizi.looper.pending?.() || []).length`, {what: 'the request answered'});
  assert.deepEqual(await recordCap(), {label: 'Stop recording', pressed: 'true'});
  ok('A double click on ● sent record once; ● showed it requested until the engine counted in');
  // ● stops it: the count-in ends with nothing recorded.
  await page.clickOn('#display-record');
  await page.waitFor(`['empty', 'paused'].includes(window.NoteDesktop.snapshot().audio?.loop?.state?.phase)`, {what: '● to stop the count-in'});

  // A loop to play: a bar of notes, as a saved song brings.
  await fake.set({loop: {version: 2, length: 4, layers: [{track: 0, notes: [{beat: 0, duration: 1, midi: 60, velocity: .7}, {beat: 2, duration: 1, midi: 64, velocity: .7}]}]}});
  await page.waitFor(`__vizi.looper.layerCount === 1`, {what: 'the loop to load'});

  // ---- ↻ twice before the engine answers: off, then on again.
  assert.equal(await read(`__vizi.looper.loop`), true);
  await fake.clearCommands(); await fake.set({holdLoop: true});
  await page.clickOn('#display-loop'); await page.clickOn('#display-loop');
  assert.deepEqual((await loops('loop')).map(m => m.value), [0, 1], 'the second ↻ flips the requested value');
  assert.equal(await read(`document.getElementById('display-loop').getAttribute('aria-pressed')`), 'true', '↻ shows the requested loop');
  await fake.releaseLoop();
  await page.waitFor(`!(__vizi.looper.pending?.() || []).length`, {what: 'the loop requests answered'});
  assert.equal(await read(`window.NoteDesktop.snapshot().audio.loop.state.loop`), true, 'the loop is on, as the screen said');
  ok('↻ twice before the engine answered sent off then on; the loop stayed on');

  // ---- ■ while Play prepares cancels it.
  await fake.clearCommands(); await fake.set({commandDelay: 600});
  // A command still on its way: Play prepares (it waits for the page's command lanes) until it lands.
  await read(`void window.NoteDesktop.send({type: 'metering', enabled: false}), true`);
  await page.clickOn('#display-play');
  await sleep(80);
  assert.equal(await playCap(), 'Stop', '▶ shows the play requested while it prepares');
  await page.clickOn('#display-play');
  await sleep(1000); await fake.set({commandDelay: 0}); await sleep(200);
  assert.deepEqual(await loops('play'), [], 'no play was sent');
  assert.equal(await phase(), 'paused');
  assert.equal(await playCap(), 'Play');
  ok('■ while Play prepared cancelled it: no play sent, still paused');

  // ---- ■ after a Play the engine has not answered: one stop, ends stopped.
  await fake.clearCommands(); await fake.set({holdLoop: true});
  await page.clickOn('#display-play');
  await page.waitFor(`(__vizi.looper.pending?.() || []).some(i => i.action === 'play')`, {what: 'the play sent'});
  assert.equal(await playCap(), 'Stop', '▶ reads ■ for the requested play');
  await page.clickOn('#display-play');
  assert.deepEqual((await loops()).map(m => m.action), ['play', 'stop'], 'one play, then one stop');
  await fake.releaseLoop();
  await page.waitFor(`!(__vizi.looper.pending?.() || []).length`, {what: 'the play and stop answered'});
  assert.equal(await phase(), 'paused', 'stopped, as the screen said');
  assert.equal(await playCap(), 'Play');
  ok('■ right after ▶ sent one stop; the transport ended stopped');

  // ---- ● right after selecting a track records that track.
  await fake.send({type: 'trackKind', track: 1, kind: 'audio'});
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`);
  await page.waitFor(`document.querySelector(${JSON.stringify(head(1))}).dataset.kind === 'audio'`, {what: 'Track 2 an audio track'});
  const select = t => read(`document.querySelector(${JSON.stringify(head(t) + ' .tracks-name')}).click(), true`);
  await select(1);
  await page.waitFor(`__vizi.looper.armed === 1 && !(__vizi.looper.pending?.() || []).length`, {what: 'Track 2 selected'});
  await fake.clearCommands(); await fake.set({holdLoop: true});
  await select(0);
  assert.equal(await read(`__vizi.looper.armed`), 0, 'the requested target is Track 1 before the engine answers');
  await page.clickOn('#display-record');
  assert.deepEqual((await loops()).map(m => [m.action, m.track ?? null]), [['arm', 0], ['record', null]], 'arm Track 1, then record');
  assert.deepEqual(await fake.messages('audioArm'), [], 'Track 2\'s input was not opened for it');
  await fake.releaseLoop();
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.state?.phase === 'countIn'`, {what: 'Track 1 to count in'});
  assert.equal(await read(`window.NoteDesktop.snapshot().audio.loop.state.armed`), 0);
  ok('● right after selecting Track 1 recorded Track 1 (arm, then record), never Track 2\'s input');
  await page.clickOn('#display-record');
  await page.waitFor(`!['countIn', 'waiting', 'recording', 'overdubbing'].includes(window.NoteDesktop.snapshot().audio?.loop?.state?.phase)`, {what: 'the take to stop'});

  // ---- A reload: the engine keeps the newest ticket it answered; the new page never issues one below it.
  const before = await read(`window.NoteDesktop.snapshot().audio.loop.answered`);
  assert.ok(before >= 3, 'the engine has answered tickets: ' + before);
  await page.reload();
  await page.waitFor(`!!(window.__vizi && window.NoteDesktop?.snapshot().audio?.initialized)`, {timeout: 30000, what: 'the page after a reload'});
  await fake.clearCommands();
  // The moment before the page's first loop state (held off here by hand: it is that short).
  await read(`(a => { const loop = a.loop; a.loop = null; __vizi.looper.setLoop(true); a.loop = loop; return true; })(window.NoteDesktop.snapshot().audio)`);
  await page.waitFor(`window.NoteDesktop.snapshot().audio?.loop?.answered >= 0`, {what: 'the loop state'});
  await read(`__vizi.looper.setLoop(true), true`);
  await sleep(200);
  const tickets = (await loops('loop')).map(m => m.ticket ?? null);
  assert.equal(tickets[0], null, 'no ticket before the engine\'s answered is read (it would read as answered at once)');
  assert.ok(tickets[1] > before, 'the next ticket starts above the engine\'s ' + before + ': ' + tickets[1]);
  ok('After a reload: a press before the first loop state carries no ticket; the next one ' + tickets[1] + ' (the engine had answered ' + before + ')');
  console.log(JSON.stringify({accepted: true}));
});
