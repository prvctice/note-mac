// Trim notes away, then check the drawn notes before and after releasing the edge.
import assert from 'node:assert/strict';
import {sleep} from '../lib/browser.mjs';
import {withDesktopPage, arrangeKit} from '../../scripts/desktop-ui-shots.mjs';

await withDesktopPage(async ({page, fake, errors}) => {
  const {parts, ppbOf, drag, regions} = arrangeKit(page);
  const loop = {version: 2, length: 16, muted: [false,false], soloed: [false,false], quantize: [0,0],
    instruments: ['note-electric-piano','note-bells'],
    layers: [{track: 0, span: [4,12], notes: [5,7,9,11].map((beat,i) => ({id:i+1, beat, duration:.5, midi:60+i, velocity:.7}))}]};
  await sleep(800);
  await page.clickOn('#tracks-toggle');
  await page.waitFor("document.body.classList.contains('tracks-open')");
  await fake.set({tempo:100, loop});
  await page.waitFor('__vizi.looper.notes(false).length === 4');
  await page.eval('__vizi.timeline.zoomFit(), true');
  await sleep(900);
  const ids = await page.eval('__vizi.looper.notes(false).map(n=>n.id)');
  const visible = () => page.eval(JSON.stringify(ids)+'.filter(id=>__vizi.timeline.noteRect(id))');
  const edge = async (left, delta, hold) => {
    const {layer} = (await regions())[0], p = (await parts())[layer];
    await drag(left ? p.x0+2 : p.x1-2, p.y1-6, delta * await ppbOf(layer), 0, 0, 8, hold);
    await sleep(350);
  };
  assert.deepEqual(await visible(), ids);
  for (const left of [false,true]) {
    const delta = left ? 4 : -4;
    await edge(left,delta);
    assert.deepEqual(await visible(), left ? ids.slice(2) : ids.slice(0,2));
    assert.deepEqual(await page.eval('__vizi.looper.notes({all:true,pass:false}).map(n=>n.id)'),ids);
    await edge(left,-delta,async () => assert.deepEqual(await visible(),ids,'restored during expansion'));
    assert.deepEqual(await visible(),ids,'restored after release');
    assert.deepEqual(await page.eval('__vizi.looper.notes(false).map(n=>n.id)'),ids);
  }
  // A live loop must redraw the copies as its source changes, too.
  const {layer} = (await regions())[0], p = (await parts())[layer];
  await drag(p.x2-6, p.y0+6, 4 * await ppbOf(layer));
  await sleep(400);
  const end = (await regions())[0].loopEnd;
  assert.ok(end > 15.5);
  const repeats = () => page.eval(`(() => {
    const rect = document.querySelector('.note-timeline-canvas').getBoundingClientRect();
    const hits = new Set();
    for (let y=0; y<rect.height; y+=2) for (let x=0; x<rect.width; x+=5) {
      const n = __vizi.timeline.hit(x,y)?.note;
      if (n?.repeat) hits.add(n.beat);
    }
    return [...hits].sort((a,b)=>a-b);
  })()`);
  assert.deepEqual(await repeats(),[13,15]);
  await edge(false,-4,async () => assert.deepEqual(await repeats(),[9,11,13,15]));
  await edge(false,4,async () => assert.deepEqual(await repeats(),[13,15]));
  assert.deepEqual(await visible(),ids);
  assert.deepEqual(await repeats(),[13,15]);
  assert.equal((await regions())[0].loopEnd,end);
  assert.deepEqual(errors, []);
  console.log('PASS trim and expand both edges, all notes visible before and after release');
});
