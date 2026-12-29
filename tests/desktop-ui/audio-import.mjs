// Audio files onto a track, headless: the real desktop page on the fake desktop host (tests/lib/fake-desktop.mjs, which
// stands in for drop.rs and decodes nothing), muted headless Chrome with its own profile. No app window, no sound.
//   Files dragged over the lanes show where they would land and name that place to the native side (snapping as a part
//   does, ⌥ freely), nowhere else; a drop goes there; a file coming in shows its progress and a ✕ that stops it; the
//   tempo question and its answers; Import audio file… in the Song menu and the menu bar; Follow tempo in the part's
//   Menu; a part catching up with the tempo shows its progress and nothing to stop. A fade's drag is one edit, and none
//   when the song changes under it.
//   node tests/desktop-ui/audio-import.mjs [--shots DIR]     (needs a build: node scripts/build-ts.mjs)
import assert from 'node:assert/strict';
import {writeFileSync, mkdirSync} from 'node:fs';
import {resolve} from 'node:path';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';

const J = JSON.stringify;
const ok = text => console.log('ok', text);
const shots = process.argv.includes('--shots') ? resolve(process.argv[process.argv.indexOf('--shots') + 1]) : null;
const notes = list => list.map(([beat, duration, midi], i) => ({id: i + 1, beat, duration, midi, velocity: .7}));
// Track 1 holds notes; Track 2 is empty; Track 3 holds one audio part.
const SONG = {version: 6, tracks: 3, length: 16, muted: [false, false, false], soloed: [false, false, false], quantize: [0, 0, 0],
  instruments: ['note-electric-piano', null, null], kinds: ['midi', 'midi', 'audio'], layers: [
    {track: 0, span: [0, 4], notes: notes([[0, 1, 60], [1, 1, 64], [2, 1, 67]])},
    {track: 2, span: [8, 12], notes: [], audio: {id: 'take-3', at: 8}}]};

async function run(width, height) {
  await withDesktopPage(async ({page, fake, errors}) => {
    const read = expression => page.eval(expression);
    const {parts} = arrangeKit(page);
    const tag = width + 'x' + height;
    const shot = async name => {
      if (!shots) return;
      mkdirSync(shots, {recursive: true});
      const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
      writeFileSync(resolve(shots, `${name}-${tag}.png`), Buffer.from(data, 'base64'));
    };
    await sleep(600);
    await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open')`); await sleep(800);
    await fake.set({tempo: 120, loop: SONG});
    await page.waitFor(`__vizi.looper.tracksInUse === 3 && __vizi.looper.regions().length === 2`, {what: 'the song'});
    await read(`__vizi.timeline.zoomFit(), true`); await sleep(800);

    // The lanes' places on the page.
    const geo = await read(`(() => { const c = document.querySelector('.note-timeline-canvas').getBoundingClientRect(), t = __vizi.timeline, h = t.lanes.heights;
      let top = c.top + 36; const lanes = h.map(height => { const y = top + height / 2; top += height + 8; return y; });
      const b0 = t.beatAt(2), per = (t.beatAt(102) - b0) / 100; return {lanes, x: beat => 0, left: c.left, top: c.top, b0, per}; })()`);
    const xAt = beat => geo.left + 2 + (beat - geo.b0) / geo.per;
    const lane = async () => (await fake.state()).dropLanes.main ?? null;
    const drag = async (x, y, {names = ['/Users/me/drum loop.wav'], alt = false, phase = 'over'} = {}) => {
      await fake.nativeDrag(phase, x, y, names, alt); await sleep(150);
    };

    // Over the empty lane: on the grid; ⌥, where the pointer is.
    await drag(xAt(4.3), geo.lanes[1], {phase: 'enter'});
    let at = await lane();
    assert.equal(at?.lane, 1, 'the lane under the pointer: ' + J(at));
    assert.ok(Math.abs(at.at * 4 - Math.round(at.at * 4)) < 1e-9 && Math.abs(at.at - 4.3) <= .5, 'on the grid: ' + J(at));
    await shot('drag-preview');
    await drag(xAt(4.3), geo.lanes[1], {alt: true});
    at = await lane();
    assert.ok(Math.abs(at.at - 4.3) < .05 && Math.abs(at.at * 4 - Math.round(at.at * 4)) > 1e-3, '⌥ places freely: ' + J(at));
    // A neighbour's edge pulls, as it does for a part.
    await drag(xAt(8) + 4, geo.lanes[2]);
    assert.deepEqual(await lane(), {lane: 2, at: 8}, 'the edge of the part there');
    // Over notes the engine takes the first empty track: the lane under the pointer is named, the preview stands on Track 2.
    await drag(xAt(4), geo.lanes[0], {names: ['/Users/me/verse.wav', '/Users/me/bass.wav']});
    assert.equal((await lane())?.lane, 0);
    await shot('drag-preview-over-notes');
    ok(tag + ': held files name the lane and the beat, on the grid or ⌥ freely, and onto a neighbour’s edge');

    // Off the lanes, or not audio: nothing is named.
    await drag(xAt(4), geo.top + 12); assert.equal(await lane(), null, 'the ruler');
    await drag(xAt(4), 60); assert.equal(await lane(), null, 'the picture');
    await drag(xAt(4), geo.lanes[1], {names: ['/Users/me/notes.txt'], phase: 'enter'}); assert.equal(await lane(), null, 'not audio');
    await drag(xAt(4), geo.lanes[1], {names: ['/Users/me/song.notesong'], phase: 'enter'}); assert.equal(await lane(), null, 'a song file');
    await fake.nativeDrag('leave');
    ok(tag + ': the ruler, the picture, other files and song files name no lane');

    await drag(xAt(4), geo.lanes[1], {phase: 'enter'});
    await fake.nativeDrag('drop', xAt(4), geo.lanes[1]); await sleep(150);
    assert.deepEqual((await fake.state()).audioDrops, [{lane: 1, at: 4, names: ['drum loop.wav']}]);
    ok(tag + ': a drop goes to that place');

    // Coming in: its progress on the lane, and a ✕.
    await fake.set({audioTracks: {imports: [{id: 7, track: 1, at: 4, name: 'a long recording of the whole band playing live.wav', progress: .42, matching: false}]}});
    await sleep(400);
    await shot('progress');
    const stopper = id => read(`(() => { const c = document.querySelector('.note-timeline-canvas'), r = c.getBoundingClientRect(), t = __vizi.timeline;
      for (let y = 0; y < r.height; y += 3) for (let x = 0; x < r.width; x += 3) if (t.hit(x, y)?.cancel === ${id}) return {x: r.left + x + 4, y: r.top + y + 4};
      return null; })()`);
    const stop = await stopper(7);
    assert.ok(stop, 'a ✕ to stop it');
    await page.click(stop.x, stop.y); await sleep(400);
    assert.deepEqual((await fake.state()).audioLog.at(-1), {type: 'audioImportCancel', id: 7});
    ok(tag + ': a file coming in shows on its lane with a ✕ that stops it');
    // A recorded part and an imported one catching up with the tempo.
    await fake.set({audioTracks: {imports: [{id: 8, track: 2, at: 8, name: '', progress: .3, matching: true}, {id: 9, track: 1, at: 0, name: 'loop.wav', progress: .8, matching: true}]}});
    await sleep(400);
    await shot('catching-up');
    assert.equal(await stopper(8), null); assert.equal(await stopper(9), null);
    await fake.set({audioTracks: {imports: []}}); await sleep(200);
    ok(tag + ': a part catching up with the tempo has nothing to stop');

    // The question about tempo.
    const question = () => read(`(d => d && [d.querySelector('.note-alert-message').textContent, [...d.querySelectorAll('button')].map(b => b.textContent)])(document.querySelector('dialog.note-question[open]'))`);
    const press = word => read(`[...document.querySelectorAll('dialog.note-question button')].find(b => b.textContent === ${J(word)}).click(), true`);
    const offer = async value => { await fake.set({audioTracks: {tempoOffer: value}}); await sleep(400); };
    await offer({files: [96], song: 120, canUse: false});
    assert.deepEqual(await question(), ['This file is 96 BPM. The song is 120 BPM.', ['Keep as is', 'Match the song']]);
    await shot('question');
    await press('Match the song'); await sleep(400);
    assert.deepEqual((await fake.state()).audioLog.at(-1), {type: 'audioTempoAnswer', answer: 'match'});
    await offer({files: [87.46], song: 120, canUse: true});
    assert.deepEqual(await question(), ['This file is 87.5 BPM. The song is 120 BPM.', ['Keep as is', 'Use its tempo']]);
    await shot('question-empty-song');
    await press('Keep as is'); await sleep(400);
    assert.deepEqual((await fake.state()).audioLog.at(-1), {type: 'audioTempoAnswer', answer: 'keep'});
    await offer({files: [96, 140], song: 120, canUse: false});
    assert.equal((await question())[0], 'These files are 96 and 140 BPM. The song is 120 BPM.');
    // Playback: the engine takes the question back, and nothing is answered.
    const answered = (await fake.state()).audioLog.length;
    await offer(null);
    assert.equal(await question(), null);
    assert.equal((await fake.state()).audioLog.length, answered);
    ok(tag + ': the tempo question asks once, answers, and goes when it no longer stands');

    // Import audio file…: the Song menu and the menu bar, onto the armed track at the playhead.
    await read(`document.querySelector('.tracks-song').click(), true`); await sleep(400);
    await read(`[...document.querySelectorAll('.kit-pop [role^=menuitem]')].find(i => i.dataset.label === 'Import audio file…').click(), true`); await sleep(300);
    await read(`window.NoteDesktop.menu('import-audio-file'), true`); await sleep(700);
    const chosen = (await fake.state()).audioChooser;
    assert.equal(chosen.length, 2, J(chosen));
    assert.deepEqual(chosen[0], {lane: 0, at: 0});
    ok(tag + ': Import audio file… from the Song menu and the menu bar');

    // The part's own Menu.
    const partMenu = async () => {
      const p = (await parts())[1];
      await page.mouse('mousePressed', p.x0 + 20, p.y1 - 8, {button: 'right'}); await page.mouse('mouseReleased', p.x0 + 20, p.y1 - 8, {button: 'right'});
      await read(`document.querySelector('.note-timeline-canvas').dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: ${p.x0 + 20}, clientY: ${p.y1 - 8}})), true`);
      await sleep(400);
      return read(`[...document.querySelectorAll('.kit-pop [role^=menuitem]')].map(i => i.dataset.label)`);
    };
    const choose = label => read(`[...document.querySelectorAll('.kit-pop [role^=menuitem]')].find(i => i.dataset.label === ${J(label)}).click(), true`);
    const takes = async patch => {
      const list = (await fake.state()).audioTracks.takes.map(t => t.id === 'take-3' ? {...t, ...patch} : t);
      await fake.set({audioTracks: {takes: list}}); await sleep(400);
    };
    const ticked = () => read(`[...document.querySelectorAll('.kit-pop [role^=menuitem]')].find(i => i.dataset.label === 'Follow tempo')?.getAttribute('aria-checked') ?? null`);
    await partMenu();
    assert.equal(await ticked(), null, 'a take whose tempo is not known is offered nothing');
    await page.key('Escape'); await sleep(200);
    await takes({tempo: 96, reach: [.75, 4 / 3]});
    await partMenu();
    assert.equal(await ticked(), 'true', 'what is recorded or imported with a tempo follows');
    await shot('part-menu');
    await choose('Follow tempo'); await sleep(300);
    assert.deepEqual((await fake.state()).audioLog.at(-1), {type: 'audioFollow', index: 1, on: false});
    const kept = structuredClone(SONG); kept.version = 9; kept.layers[1].audio.tempo = 0;
    await fake.set({loop: kept}); await sleep(600);
    await takes({tempo: 96, reach: [.75, 4 / 3]});
    await partMenu();
    assert.equal(await ticked(), 'false', 'told to keep its own speed');
    await choose('Follow tempo'); await sleep(300);
    assert.deepEqual((await fake.state()).audioLog.at(-1), {type: 'audioFollow', index: 1, on: true});
    ok(tag + ': Follow tempo in the part’s Menu');
    // The song and the clipboard keep what the part was told.
    await partMenu(); await choose('Copy'); await sleep(300);
    await partMenu(); await choose('Paste'); await sleep(500);
    const audio = (await fake.state()).loop.document.layers.map(l => l.audio).filter(Boolean);
    assert.deepEqual(audio.map(a => [a.id, a.tempo]), [['take-3', 0], ['take-3', 0]], J(audio));
    ok(tag + ': a copy of a part that keeps its speed keeps its speed');
    // A fade's drag: one edit. The song changed under it, it goes: the part it began on may be another by then.
    await fake.set({loop: SONG}); await sleep(600);
    const part = () => read(`__vizi.timeline.audioPart()`), shapes = async () => (await fake.messages('edit')).filter(m => m.action.kind === 'audioShape');
    const fadeIn = async meanwhile => {
      await read(`__vizi.timeline.select({kind: 'region', layer: 1}), true`); await sleep(200);
      const {rect, fadeIn: was} = await part(), x = Math.min(rect.left + was / geo.per + 8, rect.right - 20);
      let y = rect.top + 4;
      for (; y < rect.top + 40; y += 2) { await page.mouse('mouseMoved', x, y); if (await read(`document.querySelector('.note-timeline-canvas').title === 'Drag to fade in'`)) break; }
      assert.ok(y < rect.top + 40, 'the fade handle is under the pointer');
      await page.mouse('mousePressed', x, y);
      for (let i = 1; i <= 5; i++) await page.mouse('mouseMoved', x + 1 / geo.per * i / 5, y, {held: true});
      await meanwhile?.();
      await page.mouse('mouseMoved', x + 1.2 / geo.per, y, {held: true});
      await page.mouse('mouseReleased', x + 1.2 / geo.per, y); await sleep(300);
    };
    await fadeIn();
    assert.equal((await shapes()).length, 1);
    const faded = (await part()).fadeIn;
    assert.ok(faded > .5, 'the part fades in: ' + faded);
    await fadeIn(async () => { await fake.send({type: 'loop', action: 'undo'}); await sleep(300); });
    assert.equal((await shapes()).length, 1, 'a fade under way when the song changes is let go');
    ok(tag + ': a fade is one edit, let go when the song changes under it');
    assert.deepEqual(errors, [], 'no page errors');
  }, {width, height});
}

await run(1440, 868);
if (shots) await run(1024, 640);
