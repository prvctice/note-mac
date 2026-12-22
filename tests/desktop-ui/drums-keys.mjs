// What the computer keys play (src/input/keys-target.ts): one "Keys play" switch value, on the real desktop page and the
// fake desktop host: muted headless Chrome, its own $TMPDIR profile, no app window, no sound, no mic. Each check runs on
// its own and every failure is reported.
//   0. The drums closed: no switch anywhere (the rail never has one: "Keys play" lives only in the drum panel since the
//      faceplate), ⌘K does nothing (and opens nothing), another window's Drums is refused, and A plays the piano. The keys
//      play drums only while the drums show.
//   1. The switch: in the drum panel while it shows (never on the rail), "Keys play" with the armed track's instrument
//      by name (it follows a change) and Drums.
//   2. Opening the drum panel leaves the keys on the instrument (the drums are opt-in): A S D play the piano, no pad.
//   2b. The switch's Drums, or ⌘K → drums (the header's switch agrees, the rows show their keys); its letters play pads,
//      never the piano, wherever focus is.
//   3. Clicking around never changes it: the scene, a step, the panel, a track; with the keys on the instrument, a
//      letter typed with focus in the panel plays the piano.
//   4. Only the switch (either copy) and ⌘K change it; ⌘K in a text field does not; no bare key does.
//   5. A key held across a flip ends on its release where it started: a piano note's off is sent, a pad plays again.
//   6. Closing → instrument and the switch goes with the panel; opening again stays on the instrument; popping out and
//      putting back keep it; the floating window closed → instrument.
//   7. Across windows: the other window's change (a storage event) moves this window's value; its forwarded instrument
//      keys play.
//   8. The floating window: its header's switch on the title's line, letters only while it says Drums; Drums → pads;
//      the instrument → its keys go to the main window (note.panel-keys.v1), down and up; ⌘K there too.
//   9. A launch starts on the instrument: Drums stored and the drum panel restored docked, the page reloaded → the
//      instrument, and A plays the piano.
//   node tests/desktop-ui/drums-keys.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage} from '../../scripts/desktop-ui-shots.mjs';

const failures = [];
const only = process.env.ONLY ? process.env.ONLY.split(',') : null;
const check = async (name, fn) => {
  if (only && !only.some(o => name.startsWith(o + '.'))) return;
  try { await fn(); console.log('ok', name); } catch (error) { failures.push(name); console.log('FAIL', name + ':', error.message.split('\n')[0]); }
};
const META = 4;
const J = JSON.stringify;
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const target = () => read(`localStorage.getItem('note.keys-target.v1')`);
  const switchSays = sel => read(`(() => { const s = document.querySelector(${J(sel)}); if (!s) return null;
    const on = s.querySelector('.keys-play-word[role=radio][aria-checked=true]'); return {target: s.dataset.target, on: on?.dataset.target, label: s.querySelector('.keys-play-label')?.textContent,
      instrument: s.querySelector('.keys-play-word[data-target=instrument]').textContent, drums: s.querySelector('.keys-play-word[data-target=drums]').textContent}; })()`);
  // The one switch in this window: the docked drum panel's (on its head or the line under it).
  const RAIL = '#side-panel .keys-play', HEAD = RAIL;
  // This window's value as its keys-target state holds it (not the store's text).
  const here = () => read(`import('/src/input/keys-target.js').then(m => m.keysTarget().target)`);
  const count = async type => (await fake.messages(type)).length;
  const pads = async from => (await fake.messages('drumHit')).slice(from).map(m => m.pad);
  const blur = () => read(`document.activeElement?.blur?.(), true`);
  // The drums' place as the older one-panel state said it ({kind}), read from the host's {docked, floating}.
  const state = () => read(`(s => ({kind: s.docked?.panel === 'drums' ? 'docked' : s.floating.includes('drums') ? 'floating' : 'closed'}))(__vizi.sidePanel.state)`);
  const open = async () => {
    if ((await state()).kind === 'closed') await page.clickOn('#drums-toggle');
    await page.waitFor(`!!document.querySelector('#side-panel .dm .dm-grid, #side-panel .dm .dm-bars') && !document.querySelector('#side-panel.side-leaving')`, {what: 'the drum panel'});
    await sleep(500);
  };
  const close = async () => { if ((await state()).kind !== 'closed') { await read(`__vizi.sidePanel.close(), true`); await sleep(800); } };
  const railShown = () => read(`(e => !!e && !e.hidden && getComputedStyle(e).display !== 'none')(document.querySelector('#instrument-rail > .keys-play'))`);
  const panelShown = () => read(`(e => !!e && !!e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden')(document.querySelector('#side-panel:not([hidden]) .keys-play'))`);
  const flip = async (where, to) => { await page.clickOn(`${where} .keys-play-word[data-target=${to}]`); await sleep(200); };
  await sleep(1200);
  await page.clickOn('#kb-collapse'); await sleep(600);

  await check('0. the drums closed: no rail switch, ⌘K does nothing, another window\'s Drums is refused, A plays the piano', async () => {
    await close();
    assert.equal(await railShown(), false, 'no switch on the rail');
    await blur();
    await page.key('k', META); await sleep(200);
    assert.equal(await target(), 'instrument', '⌘K does nothing');
    assert.equal((await state()).kind, 'closed', 'and opens nothing');
    await read(`(() => { localStorage.setItem('note.keys-target.v1', 'drums');
      window.dispatchEvent(new StorageEvent('storage', {key: 'note.keys-target.v1', newValue: 'drums'})); return true; })()`);
    await sleep(150);
    assert.equal(await target(), 'instrument', 'another window\'s Drums is refused while the drums are closed');
    const ons = await count('on'), from = await count('drumHit');
    await page.key('a', 0, 40); await sleep(250);
    assert.equal(await count('on'), ons + 1, 'A plays the piano');
    assert.deepEqual(await pads(from), [], 'and no pad');
    await open();
    await page.key('k', META); await sleep(150);
    assert.equal(await target(), 'drums', 'open, ⌘K: drums');
    await close();
    assert.equal(await target(), 'instrument', 'closed: the instrument');
    assert.equal(await railShown(), false, 'and no switch on the rail');
    assert.equal(await panelShown(), false, 'nor anywhere: the panel is closed');
  });

  await check('1. the rail switch says "Keys play", the armed track\'s instrument and Drums; it follows the instrument', async () => {
    await open();
    assert.equal(await railShown(), false, 'open: no switch on the rail');
    assert.equal(await panelShown(), true, 'the switch is in the panel');
    const s = await switchSays(RAIL);
    assert.ok(s, 'a switch on the rail');
    assert.equal(s.label, 'Keys play');
    assert.equal(s.drums, 'Drums');
    const sound = await read(`__vizi.readout.sound`);
    assert.ok(sound, 'the readout names the instrument');
    assert.equal(s.instrument, sound, 'the instrument word is its name');
    assert.equal(s.target, 'instrument', 'opened: the keys play the instrument');
    assert.equal(s.on, 'instrument');
    // Bells chosen (the Sound panel's word): the instrument the keys play.
    await read(`document.querySelector('#instrument-buttons button[aria-label="Bells"]').click(), true`);
    await page.waitFor(`__vizi.readout.sound === 'Bells'`, {what: 'Bells chosen'}); await sleep(200);
    const bells = await read(`__vizi.readout.sound`);
    assert.notEqual(bells, sound, 'the instrument changed');
    assert.equal((await switchSays(RAIL)).instrument, bells, 'the switch names the new instrument');
    assert.equal(await read(`localStorage.getItem('note.keys-instrument.v1')`), bells, 'and shares it with a floating window');
  });

  await check('2. opening the panel leaves the keys on the instrument: A S D play the piano, not pads', async () => {
    await close();
    assert.equal(await target(), 'instrument');
    await open();
    assert.equal(await target(), 'instrument', 'opened: still the instrument');
    assert.equal((await switchSays(RAIL)).target, 'instrument', 'the panel\'s switch says the instrument');
    assert.equal((await switchSays(HEAD)).target, 'instrument', 'and so does the header');
    assert.equal(await read(`document.querySelector('.dm').dataset.keys`), 'instrument');
    await sleep(400);
    assert.equal(await read(`getComputedStyle(document.querySelector('.dm-padkey')).opacity`), '0', 'the rows show no keys');
    await blur();
    const ons = await count('on'), from = await count('drumHit');
    for (const k of ['a', 's', 'd']) await page.key(k, 0, 40);
    await sleep(250);
    assert.equal(await count('on'), ons + 3, 'A S D play three piano notes');
    assert.deepEqual(await pads(from), [], 'and no pad');
  });

  await check('2b. the switch or ⌘K → drums; the letters play pads, never the piano, wherever focus is', async () => {
    await open();
    // The Display's sound names what the keys play: Drums while they play the drums, the instrument again after.
    const soundWord = () => read(`(document.querySelector('#rail-display .note-display')?.getAttribute('aria-label').match(/Sound ([^.]+)\\./) || [])[1] || ''`);
    const instrumentWord = await soundWord();
    await flip(RAIL, 'drums');
    assert.equal(await target(), 'drums', 'the rail\'s Drums');
    assert.equal(await soundWord(), 'Drums', 'the Display says Drums');
    assert.ok(!await read(`/Track [0-9]/.test(document.querySelector('#rail-display .note-display').getAttribute('aria-label'))`), 'Drums has no instrument track number');
    await flip(RAIL, 'instrument');
    assert.equal(await soundWord(), instrumentWord, 'the Display names the instrument again');
    await blur();
    await page.key('k', META); await sleep(150);
    assert.equal(await target(), 'drums', '⌘K');
    assert.equal((await switchSays(RAIL)).target, 'drums', 'the panel\'s switch says Drums');
    const head = await switchSays(HEAD);
    assert.ok(head, 'a switch in the panel\'s header');
    assert.deepEqual([head.target, head.on, head.label], ['drums', 'drums', 'Keys play'], 'the header agrees');
    assert.equal(await read(`document.querySelector('${HEAD}').style.getPropertyValue('--keys-ink') !== ''`), true, 'Drums wears the pattern\'s ink');
    assert.equal(await read(`document.querySelector('.dm').dataset.keys`), 'drums');
    await sleep(400);
    assert.equal(await read(`getComputedStyle(document.querySelector('.dm-padkey')).opacity`), '1', 'the rows show their keys');
    assert.equal(await read(`[...document.querySelectorAll('.dm-padkey')].map(k => k.textContent).join('')`), 'AWSEDFTGYHUJ');
    await blur();
    const ons = await count('on'), from = await count('drumHit');
    for (const k of ['a', 's']) await page.key(k, 0, 40);
    await read(`document.querySelector('.dm-grid').focus(), true`);
    await page.key('d', 0, 40); await sleep(200);
    assert.deepEqual(await pads(from), [36, 38, 42], 'A S D play kick, snare, closed hat from the scene and from the grid');
    assert.equal(await count('on'), ons, 'and never the piano');
  });

  await check('3. clicking around never changes what the keys play', async () => {
    await open();
    if (await target() !== 'drums') await flip(RAIL, 'drums');
    const around = async () => {
      await page.clickOn('#light-canvas'); await sleep(150);
      await page.clickOn('#dm-cell-0-3'); await sleep(150);
      await page.clickOn('#side-panel-title'); await sleep(150);
      await page.clickOn('#tracks-toggle'); await sleep(500); await page.clickOn('#tracks-toggle'); await sleep(500);
      await read(`document.querySelector('.dm-grid').focus(), true`); await sleep(100);
    };
    await around();
    assert.equal(await target(), 'drums', 'still drums after the scene, a step, the panel and Tracks');
    await flip(RAIL, 'instrument');
    await around();
    assert.equal(await target(), 'instrument', 'still the instrument after the same clicks');
    // Focus in the panel: its letters play the piano now.
    await read(`document.querySelector('.dm-grid').focus(), true`);
    const ons = await count('on'), from = await count('drumHit');
    await page.key('a', 0, 40); await sleep(250);
    assert.equal(await count('on'), ons + 1, 'A in the panel plays a piano note');
    assert.deepEqual(await pads(from), [], 'and no pad');
  });

  await check('4. only the switch and ⌘K change it; ⌘K in a text field does not', async () => {
    await open();
    await flip(HEAD, 'drums');
    assert.equal(await target(), 'drums', 'the header\'s Drums');
    assert.equal(await here(), 'drums', 'this window\'s value follows');
    await flip(HEAD, 'instrument');
    assert.equal(await target(), 'instrument', 'the header\'s instrument word');
    assert.equal(await read(`document.querySelector('.dm').dataset.keys`), 'instrument');
    await sleep(400);
    assert.equal(await read(`getComputedStyle(document.querySelector('.dm-padkey')).opacity`), '0', 'the rows\' keys go');
    await blur();
    await page.key('k', META); await sleep(150);
    assert.equal(await target(), 'drums', '⌘K flips to drums');
    await page.key('k', META); await sleep(150);
    assert.equal(await target(), 'instrument', '⌘K flips back');
    // A text field keeps ⌘K.
    await read(`(() => { const i = document.createElement('input'); i.id = 'keys-test-field'; document.body.append(i); i.focus(); return true; })()`);
    await page.key('k', META); await sleep(150);
    assert.equal(await target(), 'instrument', '⌘K in a text field changes nothing');
    await read(`document.getElementById('keys-test-field').remove(), true`);
    // No bare key flips it.
    await blur();
    for (const k of ['k', 'b', 'Escape']) await page.key(k, 0, 30);
    await sleep(150);
    assert.equal(await target(), 'instrument', 'no bare key changes it');
  });

  await check('5. a key held across a flip ends where it started', async () => {
    await open();
    if (await target() !== 'instrument') await flip(RAIL, 'instrument');
    await blur();
    // A piano note held, the switch flipped to Drums: its release ends the note, and plays no pad.
    const offs = await count('off'), from = await count('drumHit'), ons0 = (await fake.messages('on')).length;
    await page.keyDown('a'); await sleep(150);
    const on = (await fake.messages('on')).slice(ons0).map(m => m.midi);
    assert.equal(on.length, 1, 'the piano note started');
    await page.key('k', META); await sleep(150);
    assert.equal(await target(), 'drums');
    await page.keyUp('a'); await sleep(250);
    const off = (await fake.messages('off')).slice(offs).map(m => m.midi);
    assert.ok(off.includes(on[0]), 'its note-off was sent: on ' + J(on) + ', off ' + J(off));
    assert.deepEqual(await pads(from), [], 'no pad from the release');
    // A pad held, flipped to the instrument: its release starts and ends nothing on the piano, and it plays again later.
    const ons = await count('on'), offs2 = await count('off');
    await page.keyDown('s'); await sleep(100);
    assert.deepEqual(await pads(from), [38], 'the pad played');
    await flip(RAIL, 'instrument');
    await blur();
    await page.keyUp('s'); await sleep(200);
    assert.equal(await count('on'), ons, 'no piano note');
    assert.equal(await count('off'), offs2, 'and no piano release');
    await page.key('k', META); await sleep(150);
    await page.key('s', 0, 40); await sleep(200);
    assert.deepEqual(await pads(from), [38, 38], 'the pad was let go: it plays again');
  });

  await check('6. closing → instrument; opening again stays there; pop out and put back keep it; the floating window closed → instrument', async () => {
    await open();
    if (await target() !== 'drums') await flip(RAIL, 'drums');
    await close();
    assert.equal(await target(), 'instrument', 'closed: the instrument');
    assert.equal(await panelShown(), false, 'and the switch went with the panel');
    await open();
    assert.equal(await panelShown(), true, 'opened again: the switch is back');
    assert.equal(await target(), 'instrument', 'and still says the instrument');
    await read(`__vizi.sidePanel.popOut(), true`); await sleep(900);
    assert.equal((await state()).kind, 'floating');
    assert.equal(await target(), 'instrument', 'popped out: still the instrument');
    await read(`__vizi.sidePanel.putBack(), true`); await sleep(900);
    assert.equal((await state()).kind, 'docked');
    assert.equal(await target(), 'instrument', 'put back: still the instrument');
    await flip(RAIL, 'drums');
    await read(`__vizi.sidePanel.popOut(), true`); await sleep(900);
    assert.equal((await state()).kind, 'floating');
    assert.equal(await target(), 'drums', 'popped out: still drums');
    await blur(); await page.key('k', META); await sleep(150);   // floating, this window has no switch: ⌘K
    assert.equal(await target(), 'instrument');
    await read(`__vizi.sidePanel.putBack(), true`); await sleep(900);
    assert.equal((await state()).kind, 'docked');
    assert.equal(await target(), 'instrument', 'put back: as it was');
    await flip(RAIL, 'drums');
    await read(`__vizi.sidePanel.popOut(), true`); await sleep(500);
    // Floating, the main window's keys still play the drums (its own pads).
    await blur();
    const from = await count('drumHit'), ons = await count('on');
    await page.key('d', 0, 40); await sleep(200);
    assert.deepEqual(await pads(from), [42], 'floating: the main window\'s D plays the closed hat');
    assert.equal(await count('on'), ons, 'and not the piano');
    await fake.panelWindow('drums', 'closed'); await sleep(1000);
    assert.equal((await state()).kind, 'closed', 'the window closed: the panel closed');
    assert.equal(await target(), 'instrument', 'and the keys play the instrument');
  });

  await check('7. across windows: the other window\'s change moves the switch; its forwarded keys play here', async () => {
    await open();
    await read(`__vizi.sidePanel.popOut(), true`); await sleep(900);
    const other = value => read(`(() => { localStorage.setItem('note.keys-target.v1', ${J(value)});
      window.dispatchEvent(new StorageEvent('storage', {key: 'note.keys-target.v1', newValue: ${J(value)}})); return true; })()`);
    await other('drums'); await sleep(150);
    assert.equal(await here(), 'drums', 'the floating window chose Drums: this window\'s value follows');
    await blur();
    const from = await count('drumHit'), ons = await count('on'), offs = await count('off');
    await page.key('a', 0, 40); await sleep(200);
    assert.deepEqual(await pads(from), [36], 'and the keys here play the drums');
    await other('instrument'); await sleep(150);
    assert.equal(await here(), 'instrument');
    const forward = (type, key) => read(`(() => { const v = JSON.stringify({type: ${J(type)}, key: ${J(key)}, code: 'Key' + ${J(key.toUpperCase())}, shift: false, at: Math.random()});
      window.dispatchEvent(new StorageEvent('storage', {key: 'note.panel-keys.v1', newValue: v})); return true; })()`);
    await forward('keydown', 'g'); await sleep(200);
    assert.equal(await count('on'), ons + 1, 'a key forwarded from the floating window plays the piano here');
    await forward('keyup', 'g'); await sleep(200);
    assert.equal(await count('off'), offs + 1, 'and its release ends it');
    await read(`__vizi.sidePanel.putBack(), true`); await sleep(900);
  });

  await check('8. the floating window: its switch, its letters, pads or the main window\'s instrument, ⌘K', async () => {
    await open();
    await flip(RAIL, 'drums');
    await read(`__vizi.sidePanel.popOut(), true`); await sleep(300);
    const name = await read(`localStorage.getItem('note.keys-instrument.v1')`);
    await page.goto(page.url('panel.html?desktop=1&panel=drums&test&mute=1'));
    await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .dm .dm-grid')`, {what: 'the floating drum machine'});
    await sleep(500);
    const s = await switchSays('#side-panel .keys-play');
    assert.ok(s, 'a switch in the floating window');
    assert.equal(await read(`!!document.querySelector('#side-panel .dm-params > .keys-play')`), true, 'in the settings (the wide layout too)');
    assert.deepEqual([s.target, s.instrument, s.label], ['drums', name, 'Keys play'], 'it says Drums, and names the main window\'s instrument');
    assert.equal(await read(`document.querySelector('.dm').dataset.keys`), 'drums', 'the rows show their keys');
    await blur();
    let from = await count('drumHit');
    await page.key('a', 0, 40); await page.key('w', 0, 40); await sleep(200);
    assert.deepEqual(await pads(from), [36, 37], 'Drums: the keys play pads');
    await flip('#side-panel', 'instrument');
    assert.equal(await target(), 'instrument');
    assert.equal(await read(`document.querySelector('.dm').dataset.keys`), 'instrument', 'the rows\' keys go');
    await read(`window.__sent = []; window.addEventListener('keydown', () => {}); (() => { const write = Storage.prototype.setItem; Storage.prototype.setItem = function (k, v) { if (k === 'note.panel-keys.v1') window.__sent.push(JSON.parse(v)); return write.call(this, k, v); }; })(), true`);
    await read(`document.querySelector('.dm-grid').focus(), true`);
    from = await count('drumHit');
    await page.keyDown('a'); await sleep(60); await page.keyDown('a'); await sleep(60); await page.keyUp('a'); await sleep(150);
    assert.deepEqual(await read(`__sent.map(m => m.type + ':' + m.key)`), ['keydown:a', 'keyup:a'], 'the instrument\'s key goes to the main window, down once and up');
    assert.deepEqual(await pads(from), [], 'and plays no pad');
    // Held when the window loses focus: its release is sent at once.
    await page.keyDown('s'); await sleep(60);
    await read(`window.dispatchEvent(new Event('blur')), true`); await sleep(60);
    assert.deepEqual(await read(`__sent.slice(2).map(m => m.type + ':' + m.key)`), ['keydown:s', 'keyup:s'], 'a key held as the window loses focus is released');
    await page.keyUp('s');
    await blur();
    await page.key('k', META); await sleep(150);
    assert.equal(await target(), 'drums', '⌘K flips it here too');
    from = await count('drumHit');
    await page.key('j', 0, 40); await sleep(200);
    assert.deepEqual(await pads(from), [56], 'and the keys play pads again');
  });

  await check('9. a launch starts on the instrument: Drums stored, the panel restored, reloaded → the instrument', async () => {
    await fake.boot({scene: 'passage'});
    if ((await state()).kind === 'floating') { await read(`__vizi.sidePanel.putBack(), true`); await sleep(900); }
    await open();
    await flip(RAIL, 'drums');
    assert.equal(await target(), 'drums', 'Drums stored');
    await fake.boot({scene: 'passage'});
    await page.waitFor(`!!window.__vizi?.sidePanel && __vizi.sidePanel.shows('drums') === 'docked'`, {what: 'the drum panel restored'});
    await page.waitFor(`!!document.querySelector('#side-panel .dm .dm-grid')`, {what: 'the drum machine'});
    await sleep(800);
    assert.equal(await target(), 'instrument', 'the store says the instrument again');
    assert.equal((await switchSays(RAIL)).target, 'instrument', 'and so does the panel\'s switch');
    await blur();
    const ons = await count('on'), from = await count('drumHit');
    await page.key('a', 0, 40); await sleep(250);
    assert.equal(await count('on'), ons + 1, 'A plays the piano');
    assert.deepEqual(await pads(from), [], 'and no pad');
  });

  assert.deepEqual(failures, [], 'failed: ' + failures.join('; '));
  assert.deepEqual(errors, [], 'no page errors');
  // A resize loop (the header's switch changing lines inside a ResizeObserver) reaches only the fatal overlay.
  assert.equal(await read(`(o => !o || getComputedStyle(o).display === 'none')(document.getElementById('fatal-overlay'))`), true, 'no fatal overlay');
}, {scene: 'passage'});
console.log('PASS keys play: one switch, in the drum panel only (never the rail), opt-in drums only while they show (closed: no switch, ⌘K does nothing; open stays on the instrument, launch starts there), close → instrument, clicks never change it, held keys end where they started, both windows');
