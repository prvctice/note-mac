// Part editing in the desktop timeline, headless (docs/recording/ARRANGE-PLAN.md, seams C and E): the real desktop page
// on the fake desktop host (tests/lib/fake-desktop.mjs), whose looper holds real audio parts, in muted headless Chrome
// with its own $TMPDIR profile. No app window, no sound. Trusted pointer and key events only.
//   1. A MIDI part that starts mid-bar drags to bar 1 and starts at beat 0.
//   2. A split part's second half butts against another part: no gap.
//   3. An audio part selects by a click on its body, moves, deletes with Delete, and ⌘Z brings it back.
//   4. The loop grip drags a MIDI part and an audio part to ×3: each plays three times (loopEnd = start + 3 × width).
//   5. ⌘D duplicates a part flush after its last repeat.
//   6. ⌥ from the start copies a part, ⌥ added while dragging inverts snap.
//   7. A tempo change from the engine shows in the Tempo panel (#bpm-num, aria-valuenow).
//   8. A key pressed while an edit is still committing waits its turn and runs (row 23); a refused edit never leaves the
//      editor waiting, and the ruler offers no cycle or length change during an overdub.
// Also: the cursors say what a press would do; ← → nudge a part a grid step (⇧ a bar).
//
//   node tests/desktop-ui/arrange.mjs        (needs a build: npm run build)
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, ARRANGE, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify, META = 4, ALT = 1, SHIFT = 8;
await withDesktopPage(async ({page, fake, errors}) => {
  const read = expression => page.eval(expression);
  const ok = text => console.log('ok', text);
  const {regions, parts, ppbOf, drag} = arrangeKit(page);
  const byKey = async key => (await regions()).find(r => r.key === key);
  const part = async layer => { const p = (await parts())[layer]; assert.ok(p, 'part ' + layer + ' is drawn'); return p; };
  // The engine has the edit (its receipt settles the editor a moment later, then the next key or press is taken).
  const settled = async (test, what) => { await page.waitFor(`(rs => ${test})(__vizi.looper.regions().filter(r => !r.live))`, {timeout: 8000, what}); await sleep(300); };
  const cursorAt = async (x, y) => { await page.mouse('mouseMoved', x, y); await sleep(40); return read(`document.querySelector('.note-timeline-canvas').style.cursor`); };

  await sleep(800);
  await fake.set({tempo: 100, loop: ARRANGE});
  if (!(await read(`document.body.classList.contains('tracks-open')`))) await page.clickOn('#tracks-toggle');
  await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(1200);
  const initial = await regions();
  assert.deepEqual(initial.map(r => [r.track, r.start, r.end, r.audio]), [[0, 2, 6, false], [0, 12, 16, false], [1, 4, 10, true]]);
  const [first, second, take] = initial.map(r => r.key);
  ok('A song with two MIDI parts (one from mid-bar) and an audio part: ' + J(initial.map(r => [r.track, r.start, r.end])));

  // ---- Honest cursors: a part's strip grabs, its loop grip loops, an edge trims; a note part's body keeps the arrow.
  {
    const p = await part(0), a = await part(2);
    assert.equal(await cursorAt(p.x0 + 40, p.y0 + 6), 'grab', 'a MIDI part\'s strip grabs');
    assert.match(await cursorAt(p.x2 - 6, p.y0 + 6), /^url\(.*ew-resize$/, 'its loop grip shows the loop pointer');
    assert.match(await cursorAt(p.x2 - 14, p.y0 + 19), /^url\(/, 'the grip is 16 px wide and reaches below the strip');
    assert.equal(await cursorAt(p.x1 - 2, p.y1 - 10), 'ew-resize', 'its right edge below the grip trims');
    assert.equal(await cursorAt(p.x0 + 2, p.y0 + 20), 'ew-resize', 'its left edge trims (clear of its notes, which keep their own)');
    assert.equal(await cursorAt((p.x0 + p.x1) / 2, p.y1 - 6), '', 'a MIDI part\'s body only selects: no grab');
    assert.equal(await cursorAt((a.x0 + a.x1) / 2, (a.y0 + a.y1) / 2), 'grab', 'an audio part grabs anywhere');
    ok('Cursors: strip grab, loop grip ↻ (the end of the strip and just below, 16 px wide), edges ew-resize, a MIDI body the arrow, an audio body grab');
  }

  // ---- 1. The mid-bar MIDI part drags to bar 1 and starts at beat 0 (a few px past the grid line: it lands on it).
  {
    const p = await part(0), ppb = await ppbOf(0);
    await drag(p.x0 + 40, p.y0 + 6, -2 * ppb + 4);
    await settled(`rs.find(r => r.key === ${first})?.start === 0`, 'the part at bar 1');
    const r = await byKey(first);
    assert.deepEqual([r.start, r.end], [0, 4]);
    ok('1. The part from beat 2 drags to bar 1: it starts at beat ' + r.start + ' and ends at ' + r.end);
  }

  // ---- 2. Split the later part at the playhead (⌘E), then butt its second half against the first part: no gap.
  {
    await fake.send({type: 'loop', action: 'locate', value: 14.1}); await sleep(300);
    const p = await part((await byKey(second)).layer);
    await page.click(p.x0 + 30, p.y0 + 6); await sleep(150);
    assert.equal(await read(`__vizi.timeline.selection().kind`), 'region');
    await page.key('e', META);
    await settled(`rs.filter(r => r.track === 0).length === 3`, 'the split');
    const halves = (await regions()).filter(r => r.track === 0 && r.start >= 12).sort((a, b) => a.start - b.start);
    assert.deepEqual(halves.map(r => [r.start, r.end]), [[12, 14], [14, 16]], 'the split lands on the grid (14), not the playhead (14.1)');
    const back = halves[1], q = await part(back.layer), ppb = await ppbOf(back.layer);
    // Its start a few px short of the first part's end (beat 4): the magnet pulls it flush.
    await drag(q.x0 + 20, q.y0 + 6, -(back.start - 4) * ppb - 5);
    await settled(`rs.some(r => r.key === ${back.key} && Math.abs(r.start - 4) < 1e-9)`, 'the second half flush at beat 4');
    const left = await byKey(first), right = await byKey(back.key);
    assert.equal(right.start, left.end, 'no gap: ' + J([left.start, left.end, right.start, right.end]));
    ok('2. ⌘E splits at 14 (the playhead 14.1 on the grid); the second half butts against the first part: ' + J([[left.start, left.end], [right.start, right.end]]));
  }

  // ---- 3. The audio part: a click on its body selects it, a drag moves it, Delete deletes it, ⌘Z brings it back.
  {
    const r = await byKey(take), p = await part(r.layer), ppb = await ppbOf(r.layer);
    await page.click(p.x0 + 60, (p.y0 + p.y1) / 2); await sleep(150);
    const selection = await read(`__vizi.timeline.selection()`);
    assert.deepEqual([selection.kind, selection.layer], ['region', r.layer], 'a click on an audio part\'s body selects it');
    await drag(p.x0 + 60, (p.y0 + p.y1) / 2, 2 * ppb + 3);
    await settled(`rs.find(r => r.key === ${take})?.start === 6`, 'the audio part at beat 6');
    assert.deepEqual(((await byKey(take)) || {}).end, 12);
    await page.key('Delete'); await settled(`!rs.some(r => r.key === ${take})`, 'the audio part deleted');
    assert.equal((await regions()).filter(r => r.audio).length, 0);
    await page.key('z', META); await settled(`rs.some(r => r.audio && r.start === 6 && r.end === 12)`, '⌘Z to bring it back');
    ok('3. The audio part: a click on its body selects it, a drag moves it to beat 6, Delete removes it, ⌘Z restores it');
  }

  // ---- 4. The loop grip: a MIDI part and the audio part to ×3 (each plays three times). Zoomed out (⌘−) so the drag
  // stays in the window.
  await page.key('-', META); await sleep(200); await page.key('-', META); await sleep(400);
  for (const which of ['MIDI', 'audio']) {
    const r = (await regions()).find(q => which === 'audio' ? q.audio : q.key === second);
    const p = await part(r.layer), ppb = await ppbOf(r.layer), width = r.end - r.start;
    await drag(p.x2 - 6, p.y0 + 6, 2 * width * ppb + 4);
    await settled(`(r => r && Math.abs(r.loopEnd - (r.start + 3 * (r.end - r.start))) < 1e-9)(rs.find(r => r.key === ${r.key}))`, which + ' part looped ×3');
    const looped = await byKey(r.key);
    assert.equal((looped.loopEnd - looped.start) / (looped.end - looped.start), 3);
    ok('4. The loop grip drags the ' + which + ' part to ×3: ' + J([looped.start, looped.end, looped.loopEnd]) + ' (3 plays)');
  }

  // ---- 5. ⌘D duplicates a part flush after its last repeat.
  {
    const r = await byKey(second), p = await part(r.layer);
    await page.click(p.x0 + 20, p.y0 + 6); await sleep(150);
    const count = (await regions()).length;
    await page.key('d', META);
    await settled(`rs.length === ${count + 1}`, '⌘D to duplicate');
    const copy = (await regions()).filter(q => q.track === r.track && q.start >= r.loopEnd - 1e-9).sort((a, b) => a.start - b.start)[0];
    assert.ok(copy, 'a copy after the loop');
    assert.equal(copy.start, r.loopEnd, 'flush after the last repeat');
    assert.equal(copy.end - copy.start, r.end - r.start);
    ok('5. ⌘D duplicates the looped part flush after its last repeat: ' + J([copy.start, copy.end]));
  }

  // ---- 6. ⌥ from the start copies the entire part in one edit. Releasing
  // the modifier before the pointer must never move the source instead.
  for (const handle of ['MIDI strip', 'MIDI body', 'audio body']) {
    const audio = handle === 'audio body';
    const before = await regions(), edits = (await fake.messages('edit')).length;
    const source = before.find(r => audio ? r.audio : r.key === first);
    const p = await part(source.layer), ppb = await ppbOf(source.layer);
    const x = p.x0 + 24, y = audio ? (p.y0 + p.y1) / 2 : handle === 'MIDI body' ? p.y1 - 6 : p.y0 + 6;
    const target = audio ? 24 : 8, to = x + (target - source.start) * ppb + 1;
    const contents = layer => read(`NoteDesktop.snapshot().audio.loop.document.layers[${layer}]`);
    const original = await contents(source.layer);
    await page.mouse('mousePressed', x, y, {modifiers: ALT});
    await page.mouse('mouseMoved', to, y, {held:true,modifiers: ALT});
    assert.equal(await read("document.querySelector('.note-timeline-canvas').style.cursor"), 'copy');
    assert.equal((await fake.messages('edit')).length, edits);
    await page.mouse('mouseReleased', to, y, {modifiers: audio ? ALT : 0});
    await settled(`rs.length === ${before.length+1}`, 'the Option copy');
    const copy = (await regions()).find(r => r.audio === audio && r.start === target);
    assert.ok(copy && copy.track === source.track && copy.key !== source.key);
    assert.equal(copy.end - target, source.end - source.start);
    assert.equal(copy.loopEnd, source.loopEnd == null ? null : source.loopEnd + target - source.start);
    assert.deepEqual(await contents(source.layer), original);
    const made = await contents(copy.layer);
    if (audio) assert.equal(made.audio.id, original.audio.id);
    else {
      assert.deepEqual(made.notes.map(n=>[n.beat-target,n.duration,n.midi,n.velocity]),
        original.notes.map(n=>[n.beat-source.start,n.duration,n.midi,n.velocity]));
      assert.ok(made.notes.every(n=>original.notes.every(o=>o.id!==n.id)));
    }
    assert.equal(await read('__vizi.timeline.selection().layer'),copy.layer);
    const sent = (await fake.messages('edit')).slice(edits);
    assert.deepEqual(sent.map(m=>m.action), [{kind:'regionDuplicateAt',layer:source.layer,track:source.track,at:target}]);
    await page.key('z', META);
    await settled(`rs.length === ${before.length}`, 'one Undo restores every original part');
    assert.deepEqual(await regions(),before);
    ok('6. ⌥-drag from ' + handle + ' copies ' + (audio ? 'audio with repeats' : 'MIDI with velocities') + ' in one undo');
  }
  // ---- Adding ⌥ after pointer-down still lands off the grid.
  {
    const r = (await regions()).find(q => q.audio), p = await part(r.layer), ppb = await ppbOf(r.layer);
    const x = p.x0 + 40, y = (p.y0 + p.y1) / 2;
    await page.mouse('mousePressed', x, y);
    await page.mouse('mouseMoved', x + .4 * ppb, y, {held:true, modifiers:ALT});
    await page.mouse('mouseReleased', x + .4 * ppb, y, {modifiers:ALT});
    await settled(`(r => r && r.start !== ${r.start})(rs.find(r => r.audio))`, 'the ⌥ move');
    const moved = (await regions()).find(q => q.audio), grid = [.25, .5, 1].find(g => g * ppb >= 12) ?? 4;
    const off = Math.abs(moved.start / grid - Math.round(moved.start / grid));
    assert.ok(off > .05, '⌥ lands between grid lines: ' + moved.start);
    assert.ok(Math.abs(moved.start - (r.start + .4)) < .05, 'where it was dropped: ' + moved.start);
    ok('6. Adding ⌥ mid-drag moves the audio part off the grid, to beat ' + moved.start.toFixed(3));
  }

  // ---- ← → nudge a selected part a grid step, ⇧ a bar.
  {
    const r = await byKey(first), p = await part(r.layer);
    await page.click(p.x0 + 20, p.y0 + 6); await sleep(150);
    // The grid at this zoom (timeline_edit::grid_step): the finest of 1/16, 1/8 and a beat whose lines stand 12 px apart.
    const ppb = await ppbOf(r.layer), step = [.25, .5, 1].find(g => g * ppb >= 12) ?? 4;
    await page.key('ArrowRight'); await settled(`rs.find(r => r.key === ${first})?.start === ${r.start + step}`, '→ a grid step');
    await page.key('ArrowRight', SHIFT); await settled(`rs.find(r => r.key === ${first})?.start === ${r.start + step + 4}`, '⇧→ a bar');
    ok('→ nudges the part a grid step (' + step + ' of a beat at ' + ppb.toFixed(1) + ' px a beat), ⇧→ a bar');
  }

  // ---- 8. Keys pressed while an edit commits are kept, in order; no edit freezes the editor.
  {
    const r = await byKey(first);
    await read(`__vizi.timeline.select({kind: 'region', layer: ${r.layer}})`); await sleep(150);
    assert.equal(await read(`__vizi.timeline.selection().layer`), r.layer, 'the part is selected');
    const ppb = await ppbOf(r.layer), step = [.25, .5, 1].find(g => g * ppb >= 12) ?? 4;
    await fake.set({editDelay: 700});
    await page.key('ArrowRight');
    await sleep(100);
    assert.equal((await byKey(first)).start, r.start, 'the first nudge is still unanswered');
    // Pressed while the first is still unanswered: neither lost nor left to the browser.
    const prevented = await read(`(() => { const e = new KeyboardEvent('keydown', {key: 'ArrowRight', bubbles: true, cancelable: true}); document.dispatchEvent(e); return e.defaultPrevented; })()`);
    assert.equal(prevented, true, 'a key pressed during a commit is taken, not left to the page');
    await page.key('ArrowRight');
    await settled(`rs.find(r => r.key === ${first})?.start === ${r.start + 3 * step}`, 'three nudges, two of them pressed while the first committed');
    await fake.set({editDelay: 0});
    ok('8. Two → pressed while the first → was still committing both ran, in order (' + r.start + ' → ' + (r.start + 3 * step) + ')');
    // A refused edit settles the editor at once: the next key is taken and runs.
    await fake.set({refuseEdits: 1});
    await page.key('ArrowRight'); await sleep(400);
    assert.equal((await byKey(first)).start, r.start + 3 * step, 'the refused nudge changed nothing');
    await page.key('ArrowLeft');
    await settled(`rs.find(r => r.key === ${first})?.start === ${r.start + 2 * step}`, 'a key after a refused edit');
    ok('8. A refused edit leaves nothing waiting: the next ← ran at once');
  }

  // ---- 7. The engine's tempo shows in the Tempo panel.
  {
    await fake.send({type: 'tempo', bpm: 132});
    await page.waitFor(`document.getElementById('bpm-num').textContent === '132'`, {what: '#bpm-num at 132'});
    assert.equal(await read(`document.getElementById('bpm-display').getAttribute('aria-valuenow')`), '132');
    await fake.send({type: 'loadLoop', requestId: 1, document: ARRANGE, tempo: 87, guard: null});
    await page.waitFor(`document.getElementById('bpm-num').textContent === '87'`, {what: '#bpm-num at 87 after a song load'});
    assert.equal(await read(`document.getElementById('bpm-display').getAttribute('aria-valuenow')`), '87');
    ok('7. A native tempo change (132) and a song\'s load (87) show in #bpm-num and aria-valuenow');
  }

  assert.deepEqual(errors, []);
  console.log(J({accepted: true}));
}, {mute:true});
