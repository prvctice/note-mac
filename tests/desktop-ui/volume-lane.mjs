// A trusted pointer drag makes one volume edit. Escape and Delete never edit the notes.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';
import {SONG} from '../../scripts/desktop-ui-shots.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const {page, close} = await launch({root: ROOT, width: 1440, height: 900});
const errors = [];
page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
const read = e => page.eval(e);
try {
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});
  const fake = await installFakeDesktop(page);
  await fake.boot({scene: 'cloud'}); await sleep(900);
  if (!(await read(`document.body.classList.contains('tracks-open')`))) { await page.clickOn('#tracks-toggle'); await sleep(900); }
  const quiet = [[0,1],[.25,.4],[.5,1],[1,.2],[2,0],[3,.1],[4,1],[6,.75]];
  await fake.set({tempo: 100, loop: {...SONG, cycle: undefined, racks:{volume:{track1:quiet}}}}); await sleep(800);
  await read(`__vizi.looper.setLoop?.(false), true`); await sleep(200);
  await page.clickOn('.volume-toggle');
  await page.waitFor("document.querySelector('.volume-curve')");
  const edits = async () => (await fake.messages('rack')).filter(m => m.action.kind === 'volume');
  const points = key => read("NoteDesktop.snapshot().audio.loop.document.racks?.volume?." + key);
  const row = key => '.volume-row[data-strip="'+key+'"]';
  const act = async (key, label) => {
    await read("document.querySelector('" + row(key) + "').scrollIntoView({block:'nearest'}),true");
    await sleep(300);
    await page.clickOn(row(key)+' .volume-more');
    await sleep(150);
    await page.clickOn('.kit-pop [data-label="'+label+'"]');
    await sleep(350);
  };
  assert.deepEqual(await read("Array.from(document.querySelectorAll('.volume-row'),r=>r.dataset.strip)"),['track0','track1','drums','master']);
  const notes = () => read("__vizi.looper.notes()");
  const original = await notes();
  assert.ok(original.length);
  const menu = name => read("window.NoteDesktop.menu('" + name + "'),true");
  await menu('select-all');
  await page.key('a',12); // ⇧⌘A
  assert.equal(await read("__vizi.timeline.selection().kind"), null);
  await menu('delete');
  await sleep(300);
  assert.deepEqual(await notes(),original);
  const rect = await read("document.querySelector('.volume-row[data-strip=track0] canvas').getBoundingClientRect().toJSON()");
  assert.ok(rect.height >= 52 && rect.height <= 96);
  const dy = (rect.height-18)/10;
  const x = rect.x + rect.width / 2, y = rect.y + rect.height / 2;
  await page.mouse('mousePressed', x, y);
  for (let i = 1; i <= 25; i++) await page.mouse('mouseMoved', x+i, y+dy*i/25, {buttons: 1});
  assert.equal((await edits()).length, 0);
  await page.mouse('mouseReleased', x+25, y+dy);
  await sleep(400);
  assert.equal((await edits()).length, 1);
  const lane = await points('track0');
  assert.equal(lane.length, 3);
  assert.ok(lane[1][1] > .35 && lane[1][1] < .45);
  await page.mouse('mousePressed', x, y);
  await page.mouse('mouseMoved', x+50,y+50,{buttons:1});
  await page.key('Escape');
  await page.mouse('mouseReleased', x+50,y+50);
  assert.equal((await edits()).length, 1);
  const hitX = await read(`(() => {const t = __vizi.timeline; return (${lane[1][0]} - t.beatAt(0))*100/(t.beatAt(100)-t.beatAt(0));})()`);
  // A right-click opens the lane's Menu and deletes nothing by itself: Delete point is for the point under it.
  const rightClick = async (px, py) => {
    await page.send('Input.dispatchMouseEvent', {type:'mousePressed',x:px,y:py,button:'right',clickCount:1});
    await page.send('Input.dispatchMouseEvent', {type:'mouseReleased',x:px,y:py,button:'right',clickCount:1});
    await page.waitFor("!!document.querySelector('.kit-pop [data-label=\"Delete point\"]')");
    return read("document.querySelector('.kit-pop [data-label=\"Delete point\"]').getAttribute('aria-disabled')");
  };
  assert.equal(await rightClick(rect.x + hitX - 60, y+dy+20), 'true', 'no point there');
  await page.key('Escape');
  assert.equal(await rightClick(rect.x + hitX, y+dy), null);
  assert.equal((await points('track0')).length,3);
  await page.key('Escape'); await sleep(200);
  await page.click(rect.x + hitX, y+dy); await sleep(200);
  await page.key('Delete'); await sleep(350);
  assert.equal((await points('track0')).length,2);
  await page.click(x, y);
  await page.waitFor("NoteDesktop.snapshot().audio.loop.document.racks.volume.track0.length === 3");
  await menu('delete');
  await page.waitFor("NoteDesktop.snapshot().audio.loop.document.racks.volume.track0.length === 2");
  await page.click(x, y);
  await page.waitFor("NoteDesktop.snapshot().audio.loop.document.racks.volume.track0.length === 3");
  await rightClick(x, y);
  await page.clickOn('.kit-pop [data-label="Delete point"]');
  await page.waitFor("NoteDesktop.snapshot().audio.loop.document.racks.volume.track0.length === 2");
  assert.deepEqual(await notes(),original);
  await act('track1','Duck');
  const dipped = await points('track1');
  assert.deepEqual(dipped.map(p=>p[0]), [0,.25,.5,1,2,3,3.5,4,6], 'Duck keeps old points and merges ramp corners');
  for (const [beat,gain] of quiet) {
    const g = dipped.find(p=>p[0] === beat)[1];
    assert.ok(g <= gain, 'Duck must not increase gain at ' + beat);
    if (beat === .25 || beat === 1) assert.ok(Math.abs(g - gain * (1 - (beat === .25 ? .5 : 1) * (1 - 10 ** (-12 / 20)))) < 1e-6);
  }
  await act('track1','Fade out');
  const other = await points('track1');
  assert.equal(other.at(-1)[1],0);
  await act('track0','Clear curve');
  assert.ok(!(await points('track0')));
  await act('drums','Duck');
  assert.equal((await points('drums')).length,4);
  for (const label of ['Fade in','Fade out','Duck']) await act('master', label);
  assert.deepEqual(await points('track1'),other);
  const master = await points('master');
  assert.ok(master.some(p => p[1] < 1 && p[1] > 0));
  assert.equal(master.at(-1)[1],0);
  await page.clickOn('.volume-done');
  assert.ok(!await read("!!document.querySelector('.volume-curve')"));
  // An internal cycle must not turn a first/last zero into an open-ended
  // mute. Preserve nearby points and the original level outside the cycle.
  const outside = [[0,.8],[3.99,.7],[12.01,.5],[16,.6]];
  await fake.set({loop:{...SONG,cycle:[4,12],racks:{volume:{track1:outside}}}});
  await fake.send({type:'loop',action:'loop',value:1});
  await page.waitFor('__vizi.looper.loop && __vizi.looper.cycle.start===4 && __vizi.looper.cycle.end===12');
  await page.clickOn('.volume-toggle');
  for (const strip of ['track0','track1']) {
    await act(strip,'Fade in');
    await act(strip,'Fade out');
  }
  await fake.send({type:'loop',action:'loop',value:0});
  await page.waitFor('!__vizi.looper.loop');
  assert.deepEqual(await points('track0'), [[4-1/32,1],[4,0],[8,1],[12,0],[12+1/32,1]]);
  const scoped = await points('track1');
  assert.deepEqual(scoped.filter(([b])=>b<4 || b>12),outside);
  assert.deepEqual(scoped.filter(([b])=>b===4 || b===12),[[4,0],[12,0]]);
  assert.ok(Math.abs(scoped.find(([b])=>b===8)[1]-.6) < 1e-6);
  await page.clickOn('.volume-done');
  // The hand is faster than the page's next read of the song: a held arrow key and two drags in a row all count.
  await fake.set({loop:{...SONG,cycle:undefined,racks:{volume:{track0:[[0,1],[4,.2],[8,.5],[16,1]]}}}});
  await sleep(500);
  await page.clickOn('.volume-toggle'); await sleep(350);
  const said = () => read("document.body.innerText.includes('edit again')");
  const lane0 = row('track0') + ' canvas';
  const at = (beat, gain) => read(`(() => { const t = __vizi.timeline, r = document.querySelector('${lane0}').getBoundingClientRect();
    return [r.x + (${beat} - t.beatAt(0)) * 100 / (t.beatAt(100) - t.beatAt(0)), r.y + 9 + (1 - ${gain}) * (r.height - 18)]; })()`);
  await page.click(...await at(4, .2)); await sleep(200);
  await read(`(async () => { for (let i = 0; i < 5; i++) { document.querySelector('${lane0}').dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowUp', bubbles: true, cancelable: true, repeat: i > 0})); await new Promise(r => setTimeout(r, 30)); } })()`);
  await sleep(400);
  assert.ok(!await said(), 'a held arrow key is never refused');
  assert.ok(Math.abs((await points('track0'))[1][1] - .45) < 1e-6, 'five presses move the point five steps');
  await page.key('ArrowUp'); await sleep(300);
  assert.ok(Math.abs((await points('track0'))[1][1] - .5) < 1e-6, 'the point is still selected');
  const from = [await at(4, .5), await at(8, .5)], to = [await at(4, .9), await at(8, .1)];
  await read(`(async () => { const c = document.querySelector('${lane0}'), from = ${JSON.stringify(from)}, to = ${JSON.stringify(to)};
    const send = (type, [clientX, clientY], buttons) => c.dispatchEvent(new PointerEvent(type, {pointerId: 1, clientX, clientY, button: type === 'pointermove' ? -1 : 0, buttons, bubbles: true, cancelable: true}));
    for (const i of [0, 1]) { send('pointerdown', from[i], 1); send('pointermove', to[i], 1); send('pointerup', to[i], 0); await new Promise(r => setTimeout(r, 20)); } })()`);
  await sleep(400);
  assert.ok(!await said(), 'the second of two quick drags is never refused');
  const both = await points('track0');
  assert.deepEqual(both.map(p => p[0]), [0,4,8,16]);
  assert.ok(Math.abs(both[1][1] - .9) < .01 && Math.abs(both[2][1] - .1) < .01, 'both drags are kept');
  await page.clickOn('.volume-done');
  // Six instruments still leave separate Drums and Master rows. Captured
  // vertical drags must never leak into a neighbouring instrument.
  await fake.set({loop:{...SONG,version:6,tracks:6, muted:Array(6).fill(false), soloed:Array(6).fill(false),
    quantize:Array(6).fill(0), instruments:Array(6).fill('note-piano'),
    layers:Array.from({length:6},(_,track)=>({...SONG.layers[track%2],track}))}});
  await sleep(900);
  await page.clickOn('.volume-toggle'); await sleep(350);
  assert.equal(await read("document.querySelectorAll('.volume-row').length"),8);
  const first = await read("document.querySelector('.volume-row[data-strip=track0] canvas').getBoundingClientRect().toJSON()");
  const beforeCross = await edits(), cx = first.x+first.width*.4, cy = first.y+first.height/2;
  await page.mouse('mouseMoved',cx,cy);
  await page.mouse('mousePressed',cx,cy);
  await page.mouse('mouseMoved',cx,cy+5,{buttons:1});
  await page.mouse('mouseMoved',cx,cy+first.height+8,{buttons:1});
  await page.mouse('mouseReleased',cx,cy+first.height+8); await sleep(350);
  const afterCross = await edits();
  assert.equal(afterCross.length,beforeCross.length+1);
  assert.equal(afterCross.at(-1).action.strip.track,0);
  assert.ok((await points('track0')).some(p=>p[1]===0));
  await page.send('Emulation.setDeviceMetricsOverride', {width: 1210, height: 780, deviceScaleFactor: 1, mobile: false});
  await sleep(750);
  await act('master','Fade out');
  assert.ok(await read("document.querySelector('.volume-rows').scrollTop > 0"));
  assert.ok(await read(`[...document.querySelectorAll('.volume-row')].every(row=>{
    const rect = el=>el.getBoundingClientRect();
    const head=rect(row.querySelector('.volume-head')), canvas=rect(row.querySelector('canvas')), well=rect(document.querySelector('.tracks-well'));
    return head.top===canvas.top && head.height===canvas.height && canvas.left===well.left && canvas.width===well.width;
  })`));
  await page.clickOn('.volume-done');
  assert.ok(await read("!document.querySelector('.tracks-heads').inert"));
  assert.deepEqual(errors, []);
  console.log('PASS volume drag, cancel, delete, clear, presets, six-track cross-row drag, resize, scroll and Done');
} finally { close(); }
