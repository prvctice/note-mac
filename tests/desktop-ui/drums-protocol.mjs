// The drum machine's desktop protocol (version 21) on the fake desktop host (tests/lib/fake-desktop.mjs), which runs the
// real WASM looper: muted headless Chrome, no app window, no sound, no mic.
//   - `drum` edits answer {drum, revision}; the `drums` state shows the machine at that revision; `drumKits` lists kits.
//   - A drums-only song plays: the transport's `state.drums` playhead moves, and every step sounds as a `hit` event
//     (pad, velocity, voice, step) with a `drums` light, at its moment.
//   - A live pad (`drumHit`) is a hit at once (step null); while recording it is written into the pattern playing.
//   - Undo takes a drum edit back; a recordHit edit is refused (a live pad is a drumHit).
//   - The sampler (version 26): `drumSample` puts a file on a pad (`drumSamples` shows its source), refuses an MP3 in
//     words, saves a user kit (listed after the stock kits), loads it back and deletes it.
//   node tests/desktop-ui/drums-protocol.mjs     (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  const snap = () => read(`(s => ({drums: s.drums, kits: s.drumKits, transport: s.audio?.loop ?? null}))(NoteDesktop.snapshot())`);
  const drum = (edit, gesture) => read(`NoteDesktop.drum(${JSON.stringify(edit)}, ${JSON.stringify(gesture ?? null)})`);
  const hits = async () => JSON.parse(await read(`JSON.stringify(window.__hits || [])`));
  await sleep(800);

  // ---- Kits and an empty machine.
  let s = await snap();
  assert.deepEqual(s.kits.map(k => k.id), ['note-kit-basement', 'note-kit-boom', 'note-kit-tight', 'note-kit-dust']);
  assert.equal(s.drums.machine, null, 'no drum machine before the first edit');
  ok('drumKits lists the stock kits; drums.machine is null before the first edit');

  // ---- Edits answer the slot and the revision that shows them.
  const a = await drum({kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}, 7);
  const b = await drum({kind: 'paint', pattern: 0, voice: 4, steps: [2, 6, 10, 14], on: true}, 7);
  assert.equal(a.drum, 0); assert.equal(b.drum, 0);
  await page.waitFor(`NoteDesktop.snapshot().drums?.revision >= ${b.revision}`, {what: 'the drums state at the edit revision'});
  s = await snap();
  assert.equal(s.drums.machine.kit, 'note-kit-basement');
  const lanes = s.drums.machine.patterns[0].lanes;
  assert.deepEqual(lanes[0].steps.map(x => x.at), [0, 4, 8, 12]);
  assert.deepEqual(lanes[4].steps.map(x => x.at), [2, 6, 10, 14]);
  const none = await drum({kind: 'paint', pattern: 0, voice: 0, steps: [0], on: true}, 7);
  assert.equal(none.drum, null, 'an edit that changes nothing answers null');
  await assert.rejects(drum({kind: 'recordHit', pad: 36, velocity: 1}), /drumHit/);
  await assert.rejects(drum({kind: 'setKit', kit: 'note-kit-nope'}), /no drum kit/);
  ok('drum edits answer {drum, revision}; drums state shows them; recordHit and unknown kits are refused');

  // ---- Play: the playhead moves and every hit is seen.
  // Every hit edge the page's events lane received (deduplicated by sequence).
  await read(`(() => { const seen = window.__hits = [], known = new Set(); const poll = () => { for (const e of NoteDesktop.snapshot().events || []) if (e.type === 'hit' && !known.has(e.sequence)) { known.add(e.sequence); seen.push(e); } }; window.__hitPoll = setInterval(poll, 5); return true; })()`);
  await fake.send({type: 'tempo', bpm: 120});
  await fake.send({type: 'loop', action: 'play'});
  await page.waitFor(`NoteDesktop.snapshot().audio?.loop?.state?.state === 'playing'`, {what: 'a drums-only song playing'});
  await sleep(2300);
  s = await snap();
  const view = s.transport.state.drums;
  assert.equal(view.pattern, 0); assert.equal(view.steps.length, 12);
  assert.ok(view.steps[0] != null, 'the kick lane has a playhead');
  const seen = await hits();
  const kicks = seen.filter(e => e.pad === 36), hats = seen.filter(e => e.pad === 42);
  assert.ok(kicks.length >= 3, 'kicks were hit: ' + kicks.length);
  assert.ok(hats.length >= 3, 'hats were hit: ' + hats.length);
  assert.ok(kicks.every(e => e.voice === 0 && [0, 4, 8, 12].includes(e.step) && e.velocity > 0));
  assert.ok(hats.every(e => e.voice === 4 && [2, 6, 10, 14].includes(e.step)));
  ok(`a drums-only song plays: ${kicks.length} kicks and ${hats.length} hats seen as hit events with their steps`);

  // ---- A live pad sounds at once; recording writes it.
  const before = seen.length;
  await fake.send({type: 'drumHit', pad: 38, velocity: .9});
  await sleep(200);
  const live = (await hits()).slice(before).find(e => e.pad === 38);
  assert.ok(live && live.step === null && live.voice === 2, 'a live snare is a hit with no step');
  await fake.send({type: 'loop', action: 'record'});
  await page.waitFor(`['recording','overdubbing'].includes(NoteDesktop.snapshot().audio?.loop?.state?.state) && !NoteDesktop.snapshot().audio?.loop?.state?.countIn`, {what: 'recording', timeout: 8000});
  await fake.send({type: 'drumHit', pad: 39, velocity: .7});
  await sleep(300);
  s = await snap();
  assert.ok(s.drums.machine.patterns[0].lanes[3].steps?.length === 1, 'the clap was recorded into the pattern');
  const recorded = (await hits()).filter(e => e.pad === 39 && e.step != null);
  assert.ok(recorded.length >= 1, 'the recorded clap names its step');
  ok('a live pad is a hit at once (step null); while recording it is written into the pattern (step ' + recorded[0].step + ')');
  await fake.send({type: 'loop', action: 'stop'});

  // ---- Undo takes the recorded pads back as one step.
  await fake.send({type: 'loop', action: 'undo'});
  await sleep(300);
  s = await snap();
  assert.ok(!s.drums.machine.patterns[0].lanes[3].steps?.length, 'undo takes the recorded clap back');
  ok('undo takes the pass of recorded pads back');
  await read(`(clearInterval(window.__hitPoll), true)`);

  // ---- The sampler (protocol 26): a file on a pad, refused formats, user kits.
  const sampler = () => read(`(s => ({pads: s.drumSamples, kits: s.drumKits, machine: s.drums?.machine}))(NoteDesktop.snapshot())`);
  const action = async a => fake.send({type: 'drumSample', action: a});
  await action({kind: 'setPadSample', voice: 0, path: '/Users/you/Samples/Big Kick.wav'});
  await page.waitFor(`NoteDesktop.snapshot().drumSamples?.pads?.[0]?.kind === 'sample'`, {what: 'the kick pad on its sample'});
  let k = await sampler();
  assert.deepEqual(k.pads.pads[0], {kind: 'sample', name: 'Big Kick.wav', missing: false, loading: false});
  assert.equal(k.pads.pads[1].kind, 'synth');
  assert.equal(k.machine.samples[k.machine.voices[0].sample].name, 'Big Kick.wav');
  await action({kind: 'setPadSample', voice: 2, path: '/Users/you/Loop.mp3'});
  await page.waitFor(`/MP3 files/.test(NoteDesktop.snapshot().drumSamples?.notice || '')`, {what: 'the MP3 refused in words'});
  assert.equal((await sampler()).pads.pads[2].kind, 'synth', 'a refused file leaves the pad');
  await action({kind: 'saveKit', name: 'My kit'});
  await page.waitFor(`NoteDesktop.snapshot().drumKits?.some(k => k.user)`, {what: 'the saved kit listed'});
  k = await sampler();
  const mine = k.kits.find(x => x.user);
  assert.deepEqual(mine, {id: 'user-1', name: 'My kit', user: true});
  assert.ok(k.kits.slice(0, 4).every(x => !x.user), 'stock kits first');
  await action({kind: 'clearPadSample', voice: 0});
  await page.waitFor(`NoteDesktop.snapshot().drumSamples?.pads?.[0]?.kind === 'synth'`, {what: 'the kick back on the kit'});
  await action({kind: 'loadKit', id: mine.id});
  await page.waitFor(`NoteDesktop.snapshot().drumSamples?.pads?.[0]?.kind === 'sample'`, {what: 'the user kit restoring its sample'});
  await action({kind: 'renameKit', id: mine.id, name: 'Boom room'});
  await action({kind: 'deleteKit', id: mine.id});
  await page.waitFor(`!NoteDesktop.snapshot().drumKits?.some(k => k.user)`, {what: 'the kit deleted'});
  assert.equal((await sampler()).pads.pads[0].name, 'Big Kick.wav', 'the song keeps its sample');
  ok('a file goes on a pad (drumSamples), an MP3 is refused in words, a user kit saves, loads its sample back and deletes');
});
console.log('drums protocol: ok');
