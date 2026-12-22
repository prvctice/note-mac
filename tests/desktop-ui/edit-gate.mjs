// The timeline's edit lane against the engine's rules, headless: the real desktop page on the fake desktop host
// (tests/lib/fake-desktop.mjs, which refuses edits as rust/native-audio loop_host.rs does), in muted headless Chrome
// with its own $TMPDIR profile. No app window, no sound. Trusted pointer and key events only.
//   1. During an overdub the timeline offers no part edit (no key is taken, nothing is sent), and an edit the engine
//      refuses says why: a pass under way, its own limit, or a stale revision, each in its own words.
//   2. The ruler locates during an overdub (the engine takes a locate then).
//   3. A press while an edit commits is not lost: a click on another part selects it once the commit settles, a press
//      still held then drags it, and a ruler click locates at once.
//   4. While an edit commits, a key is taken only if it applies to the selection: ⌥↑ on a part is left to the page, and
//      Delete on a selected audio track clears it through the band's own path.
//   5. During an overdub what changes nothing in the song stays: ⌘A selects all, ⌘C copies the notes, Escape deselects
//      and a marquee selects; a delete, a nudge or a drag is still not offered or sent.
//
//   node tests/desktop-ui/edit-gate.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, ARRANGE, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify;
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  const {regions, parts, ppbOf} = arrangeKit(page);
  const mode = () => read(`window.__fakeDesktop.state().publication?.state ?? ''`);
  const toastSays = (text, what) => page.waitFor(`(window.__noteLast?.() ?? '') === ${J(text)}`, {timeout: 4000, what});
  const resetToast = () => read(`(window.__noteSaid = [], '')`);

  await sleep(800);
  await fake.set({tempo: 100, loop: ARRANGE});
  await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(1200);
  const [first] = await regions();

  // ---- 1. An overdub: no part edit is offered, and the engine's refusals are worded truly.
  {
    await read(`__vizi.timeline.select({kind: 'region', layer: ${first.layer}})`); await sleep(200);
    assert.equal(await read(`__vizi.timeline.can('nudge:ArrowRight')`), true, 'a selected part nudges while paused');
    await fake.send({type: 'loop', action: 'record'});
    await page.waitFor(`window.__fakeDesktop.state().publication?.state === 'overdubbing'`, {timeout: 8000, what: 'an overdub'});
    await sleep(300);
    await fake.clearCommands();
    assert.equal(await read(`__vizi.timeline.can('nudge:ArrowRight')`), false, 'no nudge is offered during the overdub');
    // Each thing tried says why, once: a key, a repeat of a held key, and a whole drag.
    const said = () => read(`(window.__noteSaid ?? []).filter(s => s.text === 'Stop recording to edit.').length`);
    const tries = [['ArrowRight', 0, '→'], ['Delete', 0, 'Delete'], ['d', 4, '⌘D'], ['e', 4, '⌘E'], ['x', 4, '⌘X']];
    for (const [key, mods, name] of tries) {
      await resetToast(); await page.key(key, mods); await sleep(250);
      assert.equal(await said(), 1, name + ' during the overdub says why, once');
    }
    await resetToast(); await fake.clearCommands();
    const q = (await parts())[first.layer];
    await page.mouse('mouseMoved', q.x0 + 30, q.y0 + 6); await page.mouse('mousePressed', q.x0 + 30, q.y0 + 6);
    for (let i = 1; i <= 12; i++) { await page.mouse('mouseMoved', q.x0 + 30 + 8 * i, q.y0 + 6, {held: true}); await sleep(16); }
    await page.mouse('mouseReleased', q.x0 + 126, q.y0 + 6); await sleep(300);
    assert.equal(await said(), 1, 'a drag says it once, not at every move');
    assert.deepEqual(await fake.messages('edit'), [], 'nothing tried during the overdub sends an edit the engine would refuse');
    // A direct edit (a host call, not the timeline's plan) is refused by the engine: the words say why.
    await resetToast();
    await read(`__vizi.looper.regionMove(${first.layer}, {dBeat: 1})`);
    await toastSays('Stop recording to edit.', 'the pass refusal');
    ok('1. During an overdub (' + await mode() + ') no nudge is offered or sent; an edit the engine refuses reads "Stop recording to edit."');
    await fake.send({type: 'loop', action: 'stop'});
    await page.waitFor(`window.__fakeDesktop.state().publication?.state === 'paused'`, {timeout: 4000, what: 'stopped'}); await sleep(300);
    // The engine's own limit: a move that moves nothing.
    await resetToast();
    await read(`__vizi.looper.regionMove(${first.layer}, {dBeat: 0})`);
    await toastSays('That edit does not fit in the song.', 'the engine refusal');
    // A stale revision.
    await resetToast();
    await fake.set({refuseEdits: 1});
    await read(`__vizi.looper.regionMove(${first.layer}, {dBeat: 1})`);
    await toastSays('This part changed while you were editing. Try that edit again.', 'the stale refusal');
    ok('1. The engine\'s limit reads "That edit does not fit in the song."; a stale revision "This part changed while you were editing. Try that edit again."');
  }

  // ---- 1b. A copied audio part on a notes track: the words say which kind of track to choose, and nothing is sent.
  {
    const audio = (await regions()).find(r => r.audio), notes = (await regions()).find(r => !r.audio);
    await read(`__vizi.timeline.select({kind: 'region', layer: ${audio.layer}})`); await sleep(200);
    await page.key('c', 4); await toastSays('Copied the part', 'the audio part copied');
    await read(`__vizi.timeline.select({kind: 'track', track: ${notes.track}})`); await sleep(200);
    await fake.clearCommands(); await resetToast();
    await page.key('v', 4); await toastSays('Choose an audio track to paste this part.', 'which track to choose');
    assert.deepEqual(await fake.messages('edit'), [], 'nothing is pasted');
    ok('1b. A copied audio part on a notes track: "Choose an audio track to paste this part."');
  }

  // ---- 2. The ruler locates during an overdub.
  {
    await fake.send({type: 'loop', action: 'record'});
    await page.waitFor(`window.__fakeDesktop.state().publication?.state === 'overdubbing'`, {timeout: 8000, what: 'an overdub'});
    await sleep(300); await fake.clearCommands(); await resetToast();
    const r = (await regions()).find(q => q.layer === first.layer), p = (await parts())[r.layer], ppb = await ppbOf(r.layer);
    const box = await read(`(b => ({left: b.left, top: b.top, width: b.width}))(document.querySelector('.note-timeline-canvas').getBoundingClientRect())`);
    const x = box.left + box.width * .6, beat = r.start + (x - p.x0) / ppb;
    await page.click(x, box.top + 28); await sleep(300);
    assert.deepEqual(await fake.messages('edit'), [], 'a locate is no edit');
    const sent = (await fake.messages('loop')).map(m => m.action);
    assert.deepEqual(sent, ['locate'], 'the ruler sends the transport\'s locate during the overdub');
    const at = await read(`window.__fakeDesktop.looper.position`);
    assert.ok(Math.abs(at - beat) < 2, 'the playhead moved to the click: ' + at.toFixed(2) + ' (clicked ' + beat.toFixed(2) + ')');
    assert.doesNotMatch(await read(`(window.__noteLast?.() ?? '')`), /Stop recording to edit|does not fit|changed while/, 'no refusal');
    ok('2. During an overdub a ruler click locates to beat ' + at.toFixed(2) + ' (clicked ' + beat.toFixed(2) + ')');
    await fake.send({type: 'loop', action: 'stop'});
    await page.waitFor(`window.__fakeDesktop.state().publication?.state === 'paused'`, {timeout: 4000, what: 'stopped'}); await sleep(300);
  }

  // ---- 3. Presses while an edit commits.
  {
    const SLOW = 700, byKey = async key => (await regions()).find(r => r.key === key);
    const [a, b] = (await regions()).filter(r => !r.audio);
    const commitNudge = async () => {
      await read(`__vizi.timeline.select({kind: 'region', layer: ${(await byKey(a.key)).layer}})`); await sleep(200);
      await fake.set({editDelay: SLOW}); await page.key('ArrowRight'); await sleep(60);
      assert.equal(await read(`__vizi.timeline.selection().layer`), (await byKey(a.key)).layer, 'the nudge is committing');
    };
    const settled = async () => { await sleep(SLOW + 600); await fake.set({editDelay: 0}); };
    // A click on another part: it is selected once the commit settles.
    await commitNudge();
    let q = (await parts())[(await byKey(b.key)).layer];
    await page.click(q.x0 + 30, q.y0 + 6);
    await settled();
    assert.equal(await read(`__vizi.timeline.selection().layer`), (await byKey(b.key)).layer, 'the clicked part is selected after the commit');
    ok('3. A click on another part while a nudge commits selects it once the nudge settles');
    // A press still held when the commit settles drags the part.
    const before = (await byKey(b.key)).start, ppb = await ppbOf((await byKey(b.key)).layer);
    await commitNudge();
    q = (await parts())[(await byKey(b.key)).layer];
    await page.mouse('mouseMoved', q.x0 + 30, q.y0 + 6); await page.mouse('mousePressed', q.x0 + 30, q.y0 + 6);
    await sleep(SLOW + 400);
    for (let i = 1; i <= 8; i++) { await page.mouse('mouseMoved', q.x0 + 30 - 4 * ppb * i / 8, q.y0 + 6, {held: true}); await sleep(16); }
    await page.mouse('mouseReleased', q.x0 + 30 - 4 * ppb, q.y0 + 6); await settled();
    await page.waitFor(`__vizi.looper.regions().some(r => r.key === ${b.key} && r.start === ${before - 4})`, {timeout: 4000, what: 'the held part dragged a bar back'});
    ok('3. A press held through the commit drags the part once it settles (' + before + ' → ' + (before - 4) + ')');
    // The ruler during a commit locates at once.
    await commitNudge(); await fake.clearCommands();
    const box = await read(`(b => ({left: b.left, top: b.top, width: b.width}))(document.querySelector('.note-timeline-canvas').getBoundingClientRect())`);
    await page.click(box.left + box.width * .3, box.top + 28); await sleep(100);
    // Requested at once (the transport's intent stands); the bridge's one input lane sends it after the edit's answer.
    assert.deepEqual(await read(`__vizi.looper.pending().map(i => i.action)`), ['locate'], 'the ruler locates while the nudge still commits');
    await settled();
    assert.deepEqual((await fake.messages('loop')).map(m => m.action), ['locate'], 'the locate reached the engine');
    ok('3. A ruler click while a nudge commits locates at once');
  }

  // ---- 4. Keys while an edit commits answer from the selection.
  {
    const SLOW = 700, [a] = (await regions()).filter(r => !r.audio);
    const keyTaken = (key, alt = false) => read(`(() => { const e = new KeyboardEvent('keydown', {key: ${J('Arrow')} + ${J(key)}, altKey: ${alt}, bubbles: true, cancelable: true}); document.dispatchEvent(e); return e.defaultPrevented; })()`);
    await read(`__vizi.timeline.select({kind: 'region', layer: ${a.layer}})`); await sleep(200);
    await fake.set({editDelay: SLOW}); await page.key('ArrowRight'); await sleep(60);
    assert.equal(await read(`__vizi.timeline.can('velocity:up')`), false, '⌥↑ does not apply to a part');
    assert.equal(await read(`__vizi.timeline.can('nudge:ArrowUp')`), false, '↑ does not apply to a part');
    assert.equal(await keyTaken('Up', true), false, '⌥↑ is left to the page during the commit');
    assert.equal(await read(`__vizi.timeline.can('nudge:ArrowLeft')`), true, '← applies and waits its turn');
    await sleep(SLOW + 600); await fake.set({editDelay: 0});
    ok('4. While a nudge commits, ⌥↑ and ↑ on a part are not taken; ← is');
    // A selected audio track (its parts hold no notes): Delete during a commit clears it through the band's own path.
    const audioTrack = (await regions()).find(r => r.audio).track;
    await read(`__vizi.timeline.select({kind: 'track', track: ${audioTrack}})`); await sleep(200);
    const box = await read(`(b => ({left: b.left, top: b.top, width: b.width}))(document.querySelector('.note-timeline-canvas').getBoundingClientRect())`);
    await fake.set({editDelay: SLOW});
    await page.mouse('mouseMoved', box.left + box.width * .2, box.top + 10); await page.mouse('mousePressed', box.left + box.width * .2, box.top + 10);
    for (let i = 1; i <= 6; i++) { await page.mouse('mouseMoved', box.left + box.width * (.2 + .05 * i), box.top + 10, {held: true}); await sleep(16); }
    await page.mouse('mouseReleased', box.left + box.width * .5, box.top + 10); await sleep(60);
    assert.equal(await read(`__vizi.timeline.selection().kind`), 'track', 'the audio track is still selected');
    await fake.clearCommands();
    await page.key('Delete'); await sleep(SLOW + 600); await fake.set({editDelay: 0});
    assert.deepEqual((await fake.messages('loop')).map(m => [m.action, m.track]), [['clearTrack', audioTrack]], 'Delete clears the audio track');
    await page.waitFor(`!__vizi.looper.regions().some(r => r.audio)`, {timeout: 4000, what: 'the audio part gone'});
    ok('4. Delete on a selected audio track while a cycle edit commits clears the track');
  }

  // ---- 5. During an overdub the timeline still reads and selects (nothing of it reaches the engine): ⌘A selects all,
  //         ⌘C copies the notes, Escape deselects and a marquee selects. A delete, a nudge or a drag is still not offered.
  {
    const META = 4, [a] = (await regions()).filter(r => !r.audio);
    const song = () => read(`JSON.stringify(__vizi.looper.notes(false).map(n => [n.beat, n.midi, n.duration, n.track]).sort())`);
    const selected = () => read(`(s => ({kind: s.kind, ids: s.ids.length}))(__vizi.timeline.selection())`);
    // Points on the part, as drawn: a note, and its body (no note, strip, grip or edge).
    const points = layer => read(`(() => { const view = __vizi.timeline, c = document.querySelector('.note-timeline-canvas'), r = c.getBoundingClientRect();
      let note = null, body = null;
      for (let y = 0; y < r.height; y += 2) for (let x = 0; x < r.width; x += 2) { const h = view.hit(x, y);
        if (!note && h?.note && h.track === 0) note = {x: r.left + x + 2, y: r.top + y + 1};
        if (!body && h && h.region === ${layer} && !h.note && !h.strip && !h.loop && !h.edge && x > h.x0 + 10) body = {x: r.left + x, y: r.top + y, x2: r.left + h.x2, y1: r.top + h.y1}; }
      return {note, body}; })()`);
    await read(`__vizi.timeline.select(null)`); await sleep(100);
    await fake.send({type: 'loop', action: 'record'});
    await page.waitFor(`window.__fakeDesktop.state().publication?.state === 'overdubbing'`, {timeout: 8000, what: 'an overdub'});
    await sleep(300); await fake.clearCommands(); await resetToast();
    const before = await song();
    // ⌘A from a selected part selects its track's notes.
    await read(`__vizi.timeline.select({kind: 'region', layer: ${a.layer}})`); await sleep(200);
    await page.key('a', META); await sleep(200);
    const all = await selected();
    assert.equal(all.kind, 'notes', '⌘A selects the notes during the overdub');
    assert.ok(all.ids > 0, '⌘A selected ' + all.ids + ' notes');
    // ⌘C copies them (the editor's own clipboard: no edit).
    await page.key('c', META);
    await toastSays('Copied ' + all.ids + ' notes', 'the copy');
    // A delete, a nudge and a drag are still not offered, and nothing is sent.
    assert.equal(await read(`__vizi.timeline.can('delete')`), false, 'no delete is offered during the overdub');
    assert.equal(await read(`__vizi.timeline.can('nudge:ArrowRight')`), false, 'no nudge is offered during the overdub');
    await page.key('Delete'); await page.key('ArrowRight'); await sleep(300);
    const {note, body} = await points(a.layer);
    assert.ok(note && body, 'found a note and the part\'s body');
    await page.mouse('mouseMoved', note.x, note.y); await page.mouse('mousePressed', note.x, note.y);
    for (let i = 1; i <= 8; i++) { await page.mouse('mouseMoved', note.x + 6 * i, note.y - 3 * i, {held: true}); await sleep(16); }
    await page.mouse('mouseReleased', note.x + 48, note.y - 24); await sleep(300);
    assert.deepEqual(await fake.messages('edit'), [], 'no delete, nudge or drag reaches the engine during the overdub');
    assert.equal(await song(), before, 'the notes did not change');
    ok('5. During an overdub ⌘A selects ' + all.ids + ' notes and ⌘C copies them; Delete, → and a drag change nothing');
    // Escape deselects.
    await page.key('Escape'); await sleep(200);
    assert.equal((await selected()).kind, null, 'Escape deselects during the overdub');
    // A marquee from the part's body across it selects notes.
    await page.mouse('mouseMoved', body.x, body.y); await page.mouse('mousePressed', body.x, body.y);
    const to = {x: body.x2 - 4, y: body.y1 - 2};
    for (let i = 1; i <= 8; i++) { await page.mouse('mouseMoved', body.x + (to.x - body.x) * i / 8, body.y + (to.y - body.y) * i / 8, {held: true}); await sleep(16); }
    await page.mouse('mouseReleased', to.x, to.y); await sleep(300);
    const swept = await selected();
    assert.equal(swept.kind, 'notes', 'a marquee selects notes during the overdub');
    assert.ok(swept.ids > 0, 'the marquee selected ' + swept.ids + ' notes');
    assert.deepEqual(await fake.messages('edit'), [], 'a marquee is no edit');
    assert.equal(await song(), before, 'the notes did not change');
    ok('5. During an overdub Escape deselects and a marquee selects ' + swept.ids + ' notes');
    await fake.send({type: 'loop', action: 'stop'});
    await page.waitFor(`window.__fakeDesktop.state().publication?.state === 'paused'`, {timeout: 4000, what: 'stopped'}); await sleep(300);
  }

  assert.deepEqual(errors, []);
  console.log(J({accepted: true}));
});
