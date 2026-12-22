// Replay the observed MiniLab packets on the real desktop pages with an isolated host.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop, openPanelWindow} from '../lib/fake-desktop.mjs';

const browser = await launch({root: resolve(fileURLToPath(new URL('../../', import.meta.url))), width: 1440, height: 900});
const {page} = browser;
page.on(m => { if (m.method === "Runtime.exceptionThrown") console.error(m.params.exceptionDetails.exception?.description); });
const device = {id:'mini', name:'Minilab37 MIDI'};
const cc = (number, value, channel = 0) => page.eval(`__fakeDesktop.emit('midi', {event:{type:'control', program:false, number:${number}, value:${value}, channel:${channel}}})`);
const map = "JSON.parse(localStorage.getItem('note.panel-bridge.v1')).controllers";
const k1 = "Number(document.querySelector('#set-k1').value)";
const level = "__vizi.mixer.get('track0').level";
try {
  const fake = await installFakeDesktop(page);
  await fake.boot({query:'deal=sunny'});
  await sleep(900);
  await fake.set({midi: {enabled:true, devices:[device], input:device}});
  await page.waitFor(map + "?.mini");
  await page.eval("__vizi.sidePanel.show('settings', {page:'midi'}), true");
  await sleep(400);
  const win = await openPanelWindow(browser, 'settings', {width:720,height:760}, {}, "!!document.querySelector('#controller-learn')");
  await win.waitFor("document.querySelector('#settings-controllers').offsetWidth > 0");
  const scrollTo = async id => {
    await win.eval("document.getElementById('"+id+"').scrollIntoView({block:'center'}),true");
    await win.eval('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true))))');
  };
  const selected = "document.querySelector('#settings-key-response [aria-checked=true]')?.textContent";
  const activeCurve = "__fakeDesktop.messages('midiVelocity').at(-1)?.curve";
  await win.waitFor(selected + " === 'Normal'");
  assert.deepEqual(await win.eval("[...document.querySelectorAll('#settings-key-response [role=radio]')].map(b=>b.textContent)"), ['Soft','Normal','Hard']);
  assert.equal(await win.eval("!!document.querySelector('#settings-velocity, #velocity-amount')"), false);
  await page.waitFor(activeCurve + "?.[97] === 75");
  const normal = await page.eval(activeCurve);
  assert.deepEqual([1,50,98,127].map(v=>normal[v-1]), [1,30,75,127]);
  if(process.env.NOTE_VELOCITY_IMAGE) {
    const {writeFileSync} = await import('node:fs');
    await sleep(350);
    writeFileSync(process.env.NOTE_VELOCITY_IMAGE, Buffer.from((await win.send('Page.captureScreenshot')).data, 'base64'));
  }
  const choose = async (name, amount) => {
    await win.clickOn('#settings-key-response button:nth-child(' + (['Soft','Normal','Hard'].indexOf(name)+1) + ')');
    await page.waitFor(map + '.touch === ' + amount);
    await win.waitFor(selected + " === '" + name + "'");
    return page.eval(activeCurve);
  };
  const soft = await choose('Soft', 100);
  const hard = await choose('Hard', 50);
  for (const curve of [soft, normal, hard]) {
    assert.equal(curve.length, 127);
    assert.equal(curve[0], 1);
    assert.equal(curve[126], 127);
    assert.ok(curve.every((v,i) => Number.isInteger(v) && (!i || v >= curve[i-1])));
  }
  assert.ok(normal.every((v,i) => soft[i] <= v && v <= hard[i]));
  assert.ok(soft[97] < normal[97] && normal[97] < hard[97]);
  assert.deepEqual(await choose('Normal', 75),normal);
  await choose('Soft', 100);
  console.log('ok three response presets with former Heavy as Normal');
  await win.clickOn('#settings-custom-response');
  await win.waitFor("document.querySelector('.response-editor').open");
  await page.waitFor(map + '.usingCustom');
  const adjust = async value => {
    await win.eval("(()=>{const slider=document.getElementById('custom-amount');slider.value="+value+";slider.dispatchEvent(new Event('input'));return true})()");
    await page.waitFor(map + '.touch === ' + (100-value));
  };
  await adjust(100);
  assert.deepEqual(await page.eval(activeCurve),Array.from({length:127},(_,i)=>i+1));
  await adjust(60);
  const custom = await page.eval(activeCurve);
  await page.eval("__fakeDesktop.emit('midi',{event:{type:'press',midi:60,rawVelocity:98,velocity:"+custom[97]+"/127}})");
  await win.waitFor("document.querySelector('.response-live').textContent === 'Keyboard 98 → Played "+custom[97]+"'");
  if (process.env.NOTE_CUSTOM_IMAGE) {
    const {writeFileSync} = await import('node:fs');
    writeFileSync(process.env.NOTE_CUSTOM_IMAGE, Buffer.from((await win.send('Page.captureScreenshot')).data,'base64'));
  }
  await win.clickOn('#response-done');
  await win.waitFor("!document.querySelector('.response-editor').open");
  await choose('Normal',75);
  await win.clickOn('#settings-custom-response');
  await page.waitFor(map + '.usingCustom && '+ map + '.touch === 40');
  assert.deepEqual(await page.eval(activeCurve),custom);
  await win.key('Escape');
  await win.waitFor("!document.querySelector('.response-editor').open");
  await choose('Soft',100);
  console.log('ok Custom curve, live strike, Done, recall and Escape');
  await scrollTo('settings-controllers');
  await win.clickOn('#settings-controllers');
  await win.waitFor("document.querySelector('#controller-learn').offsetWidth > 0");
  await cc(76, 94);
  await page.waitFor("Math.abs(" + k1 + " - 94/127) < .006", {what:'knob on active instrument'});
  await win.waitFor("document.querySelector('#controller-monitor').textContent.includes('76')", {what:'live monitor'});
  if (process.env.NOTE_CONTROLLER_IMAGE) {
    const {writeFileSync} = await import('node:fs');
    writeFileSync(process.env.NOTE_CONTROLLER_IMAGE, Buffer.from((await win.send('Page.captureScreenshot')).data, 'base64'));
  }
  await win.clickOn('#controller-learn');
  await page.waitFor(map + ".learning === 'k1'");
  await cc(21, 7);
  await page.waitFor(map + ".assignments['0/21']?.target === 'k1'");
  assert.ok(Math.abs(await page.eval(k1)-94/127) < .006);
  await cc(21, 0, 1); await sleep(180);
  assert.ok(Math.abs(await page.eval(k1)-94/127) < .006);
  await cc(21, 20);
  await page.waitFor("Math.abs(" + k1 + " - 20/127) < .006");
  // A swipe must reach both the Sound pad and the instrument, without touching X.
  const y = "NoteDesktop.snapshot().soundFields.tracks[0].controls?.values?.pad_y";
  for (const v of [0, 110, 30]) {
    await cc(1, v, 12);
    await page.waitFor("Math.abs(" + y + " - " + v + "/127) < .001", {what:'CC1 reaches Sound Y'});
    await page.waitFor("Math.abs(parseFloat(document.querySelector('.sound-pad-point').style.top) - (1-" + v + "/127)*100) < .01", {what:'modulation visible'});
  }
  // Start well away from unity. A fast descent past 93 must not lose the
  // fader when the 0.1 dB readout rounded its previous position to 0 dB.
  await cc(82, 95); await cc(82, 93); await cc(82, 55);
  const db = v => Math.round((v >= 95.25 ? (v - 95.25) * 6 / 31.75 : -60 * (1 - v / 95.25) ** 2) * 10) / 10;
  await sleep(160);
  assert.equal(await page.eval('Number(' + level + ') + 0'), db(55), 'slider keeps control after crossing unity');
  for (let i=2; i<=4; ++i) {
    await page.eval('__vizi.looper.addTrack(), true');
    await page.waitFor('__vizi.looper.tracksInUse === ' + i);
    if (i === 3) {
      await cc(17, 10); await sleep(100);
      assert.equal(await page.eval("__vizi.mixer.get('master').level"),0,'fourth slider never falls through to Master');
    }
  }
  const faders = [82,83,85,17];
  for (const values of [[13,57,73,28],[127,104,96,0],[42,0,23,101]]) {
    for (const [i,v] of values.entries()) await cc(faders[i], v);
    await sleep(160);
    assert.deepEqual(await page.eval("[0,1,2,3].map(i=>__vizi.mixer.get('track'+i).level)"), values.map(db));
  }
  // Replay short bursts like a fast sweep. Check both the bridge and the mixer.
  if (process.env.NOTE_CONTROLLER_SWEEP) {
    const {readFileSync} = await import('node:fs');
    const rows = readFileSync(process.env.NOTE_CONTROLLER_SWEEP,'utf8').trim().split('\n').map(r=>r.split(' ').map(Number));
    for (const [i,number] of [...faders,1].entries()) {
      const moves=rows.filter(r=>r[1]===number);
      const peak=moves.findIndex(r=>r[2]===127);
      assert.ok(peak>0);
      for (const part of [moves.slice(0,peak+1),moves.slice(peak+1)]) {
        for(let j=0;j<part.length;j+=8) {
          await page.eval(JSON.stringify(part.slice(j,j+8))+".forEach(([ch,number,value])=>__fakeDesktop.emit('midi',{event:{type:'control',program:false,number,value,channel:ch-1}}))");
          await sleep(17);
        }
        const v=part.at(-1)[2];
        if (number===1) await page.waitFor("Math.abs("+y+" - "+v+"/127)<.001");
        else {
          const expected=db(v);
          await page.waitFor("__vizi.mixer.get('track"+i+"').level === "+expected);
          await page.waitFor("NoteDesktop.snapshot().audio.preferences.mixer.track"+i+".level === "+expected);
        }
      }
    }
    console.log('ok captured sweeps, both endpoints, all four strips and modulation');
  }
  const master = "__vizi.mixer.get('master').level";
  await cc(18, 1); await sleep(130);
  assert.equal(await page.eval(master),0);
  await cc(18, 127); await cc(18, 96);
  await page.waitFor("Math.abs(" + master + " - .1) < .2", {what:'Master soft takeover'});
  await cc(18, 93); await cc(18, 55);
  await sleep(150);
  assert.equal(await page.eval(master),db(55),'Master stays caught across 0 dB');
  await page.eval('__vizi.looper.arm(0), true');
  await page.waitFor('__vizi.looper.armed === 0');
  if (!await page.eval("__vizi.sidePanel.shows('sound')")) await page.clickOn('#audio-toggle');
  await sleep(450);
  const point = await page.box('[data-midi-target=k2] [role=slider]');
  assert.ok(point, 'the second Sound knob is visible');
  for (const type of ['mousePressed', 'mouseReleased'])
    await page.send('Input.dispatchMouseEvent', {type, x:point.x, y:point.y, modifiers:1, button:'left', clickCount:1});
  await page.waitFor(map + ".learning === 'k2'");
  await cc(25, 70);
  await page.waitFor(map + ".assignments['0/25']?.target === 'k2'");
  const preset = '#sound-presets [data-slot="1"]';
  await page.clickOn(preset);
  await page.waitFor(`!!document.querySelector('${preset}.lit')`);
  const saved = await page.eval(k1);
  await cc(76, 117);
  await page.waitFor("Math.abs(" + k1 + " - 117/127) < .006");
  await cc(112,64); await cc(112,65); await cc(113,127); await cc(113,0);
  await page.waitFor("Math.abs(" + k1 + " - " + saved + ") < .006", {what:'recall saved sound'});
  const sound = await page.eval('NoteDesktop.snapshot().audio.instrument');
  const candidate = '#instrument-buttons .kit-row.browsing';
  const lit = '#instrument-buttons .kit-row.lit .main';
  const floating = await openPanelWindow(browser, 'sound', {width:660,height:540}, {}, "!!document.querySelector('#instrument-buttons .kit-row.lit')");
  const selectedId = await page.eval("document.querySelector('" + lit + "').dataset.value");
  await page.clickOn('#instrument-buttons [data-folder=system] .sound-folder');
  await cc(114,64); await cc(114,65); await sleep(160);
  await page.waitFor("document.querySelector('" + candidate + ":not(.lit)')?.offsetHeight > 0");
  assert.equal(await page.eval("document.querySelector('" + lit + "').dataset.value"),selectedId);
  const pending = await page.eval("document.querySelector('" + candidate + " .main').dataset.value");
  const rowValue = selector => "document.querySelector('" + selector + " .main')?.dataset.value";
  await floating.waitFor(rowValue(candidate) + ' === ' + JSON.stringify(pending));
  const preview = (await fake.messages('midiDisplay')).at(-1);
  assert.equal(preview.browsing, true);
  assert.equal(preview.name, await page.eval("document.querySelector('" + candidate + " .name').textContent"));
  assert.equal((await fake.messages('midiModulation')).at(-1).channels, 65535);
  if (process.env.NOTE_BROWSE_IMAGE) {
    const shot = await page.send('Page.captureScreenshot', {format:'png'});
    (await import('node:fs')).writeFileSync(process.env.NOTE_BROWSE_IMAGE, Buffer.from(shot.data,'base64'));
  }
  assert.equal(await page.eval('NoteDesktop.snapshot().audio.instrument'),sound);
  await cc(115,127); await cc(115,0);
  await page.waitFor("NoteDesktop.snapshot().audio.instrument !== " + JSON.stringify(sound), {what:'click to select instrument'});
  await page.waitFor("!document.querySelector('" + candidate + "') && document.querySelector('" + lit + "').dataset.value === " + JSON.stringify(pending));
  await floating.waitFor("!document.querySelector('" + candidate + "') && document.querySelector('" + lit + "').dataset.value === " + JSON.stringify(pending));
  assert.deepEqual((await fake.messages('midiDisplay')).at(-1), {...preview, browsing:false});
  await cc(114,64); await cc(114,62); await cc(115,127); await cc(115,0);
  await page.waitFor("NoteDesktop.snapshot().audio.instrument === " + JSON.stringify(sound), {what:'reverse direction'});
  // A full turn visits every instrument in the order the list shows them, and comes back.
  const listed = await page.eval("[...document.querySelectorAll('#instrument-buttons .kit-row > button.main')].map(b => b.dataset.value)");
  assert.ok(listed.length >= 15 && listed.indexOf('note-piano') === listed.indexOf('note-overtone') + 1, 'the pianos stand together');
  const turned = [];
  await sleep(300);
  for (const _ of listed) {
    await cc(114, 65); await sleep(30);
    turned.push(await page.eval(rowValue(candidate)));
  }
  const first = listed.indexOf(sound) + 1;
  assert.deepEqual(turned, [...listed.slice(first), ...listed.slice(0, first)]);
  // Wrap from the first row to the last and make it visible in both layouts.
  await cc(114,62);
  for (const view of [page, floating]) {
    await view.waitFor("(() => { const el=document.querySelector('" + candidate + "'); if(!el) return false; const rect=el.getBoundingClientRect(), box=el.closest('.scroll').getBoundingClientRect(); return rect.top>=box.top-1 && rect.bottom<=box.bottom+1 })()", {what:'browse reveals last row'});
  }
  await cc(114,65);
  await page.waitFor("!!document.querySelector('" + candidate + ".lit')");
  await cc(115,127); await cc(115,0);
  await page.waitFor("!document.querySelector('" + candidate + "')");
  console.log('ok docked and floating browser, display names, wrap and click');
  // One Glide assignment turns the Glide of whichever synth is playing.
  await page.eval("document.querySelector('#instrument-buttons button[data-value=note-star-saw]').click()");
  await page.waitFor("NoteDesktop.snapshot().audio.instrument === 'note-star-saw'");
  const glide = id => "Number(document.querySelector('#set-" + id + "').value)";
  await sleep(300);
  const glideKnob = await page.box('[data-midi-target=glide] [role=slider]');
  for (const type of ['mousePressed', 'mouseReleased'])
    await page.send('Input.dispatchMouseEvent', {type, x:glideKnob.x, y:glideKnob.y, modifiers:1, button:'left', clickCount:1});
  await page.waitFor(map + ".learning === 'glide'");
  await cc(27, 64);
  await page.waitFor(map + ".assignments['0/27']?.target === 'glide'");
  await cc(27, 127);
  await page.waitFor(glide('glide') + ' === 1');
  await page.eval("document.querySelector('#instrument-buttons button[data-value=note-synth]').click()");
  await page.waitFor("NoteDesktop.snapshot().audio.instrument === 'note-synth'");
  await sleep(300);
  await cc(27, 127);
  await page.waitFor(glide('k2') + ' === 1');
  await page.eval("document.querySelector('#instrument-buttons button[data-value=" + sound + "]').click()");
  await page.waitFor("NoteDesktop.snapshot().audio.instrument === " + JSON.stringify(sound));
  await sleep(300);
  console.log('ok Glide on every synth from one control');
  const toggle = () => page.eval("__fakeDesktop.emit('midi', {event:{type:'dawButton',number:46,pressed:true}})");
  const initialLoop = await page.eval('__vizi.looper.loop');
  await toggle(); await toggle();
  await page.waitFor('__vizi.looper.loop !== ' + initialLoop, {what:'one loop toggle per DAW press'});
  await page.eval("__fakeDesktop.emit('midi', {event:{type:'dawButton',number:46,pressed:false}})");
  await toggle();
  await page.waitFor('__vizi.looper.loop === ' + initialLoop);
  const press = async number => {
    for (const pressed of [true,false]) await page.eval(`__fakeDesktop.emit('midi', {event:{type:'dawButton',number:${number},pressed:${pressed}}})`);
  };
  const phase = 'NoteDesktop.snapshot().audio.loop.state.phase';
  await fake.set({loop:{version:2,length:4,layers:[{track:0,notes:[{beat:0,duration:1,midi:60,velocity:.7}]}]}});
  await page.waitFor('__vizi.looper.layerCount === 1');
  await cc(108,127); await cc(108,0); await sleep(100);
  assert.equal(await page.eval(phase),'paused','ordinary CC108 is not a transport button');
  await press(94);
  await page.waitFor(phase+" === 'playing'", {what:'Shift Play'});
  await press(93);
  await page.waitFor(phase+" === 'paused'", {what:'Shift Stop'});
  await press(95);
  await page.waitFor("['countIn','waiting','recording','overdubbing'].includes("+phase+")",{what:'Shift Record'});
  await press(93);
  await page.waitFor(phase+" === 'paused'", {what:'Shift Stop during recording'});
  console.log('ok Shift Play, Stop, Record, Stop during pass, Loop and ordinary CC isolation');
  await fake.set({midi:{input:{id:'other', name:'Generic'}}});
  await page.waitFor(map + ".device === 'Generic'");
  assert.deepEqual(await page.eval(map + '.assignments'), {});
  assert.equal(await page.eval(map + '.touch'), 75, 'new keyboard defaults to Normal');
  await fake.set({midi:{input:device}});
  await page.waitFor(map + ".assignments['0/21']?.target === 'k1'");
  await page.waitFor(map + ".touch === 100 && " + activeCurve + "?.[97] === " + soft[97]);
  const savedDevice = "JSON.parse(localStorage.getItem('note.midi-device.v1'))";
  await fake.set({midi:{input:device, chosen:device, enabled:true}});
  await page.waitFor(savedDevice+"?.id === 'mini'");
  const channel = value => page.eval('NoteDesktop.send({type:"midiConfigure",configuration:{...NoteDesktop.snapshot().midi.configuration,channel:'+value+'}}),true');
  await channel(12);
  await page.waitFor(savedDevice+".channel === 12");
  await page.send('Page.addScriptToEvaluateOnNewDocument', {source:
    "window.__fakeDesktop.set({midi:{devices:[{id:'other',name:'Other'},"+JSON.stringify(device)+"]}})"});
  await page.reload();
  await page.waitFor("window.NoteDesktop?.snapshot().midi.input?.id === 'mini'", {what:'restore last keyboard, not first input'});
  await page.waitFor(map + '.touch === 100 && ' + activeCurve + '?.[97] === ' + soft[97], {what:'Soft restored after restart'});
  assert.equal((await fake.messages('midiConnect')).length,1);
  await page.waitFor("NoteDesktop.snapshot().midi.configuration.channel === 12", {what:'channel 13 restored'});
  await channel(0);
  await page.waitFor(savedDevice+".channel === 0");
  await page.reload();
  await page.waitFor("window.NoteDesktop?.snapshot().midi.input?.id === 'mini' && NoteDesktop.snapshot().midi.configuration.channel === 0", {what:'channel 1 survives reload'});
  await channel(null);
  await page.waitFor(savedDevice+".channel === null");
  const next = {...device, id:'next'};
  const change = async (input, devices) => {
    await fake.set({midi:{input:null,devices:[]}});
    await page.waitFor(map+".device === ''");
    await fake.set({midi:{input,chosen:input,devices}});
    await page.waitFor(map+".mini");
  };
  const bindings = await page.eval(map+'.assignments');
  assert.equal(bindings['0/21'].target,'k1');
  await change(next,[device,next]);
  assert.deepEqual(await page.eval(map+'.assignments'),{},'duplicate live names never borrow bindings');
  await change(next,[next]);
  assert.deepEqual(await page.eval(map+'.assignments'),bindings,'unique name follows a new port ID');
  const maps = 'note.midi-mappings.v1';
  const key = d => JSON.stringify([d.id,d.name]);
  const stored = await page.eval("JSON.parse(localStorage.getItem('"+maps+"'))");
  assert.equal(stored[key(device)],undefined);
  stored[key(next)].factory = false;
  await page.eval("localStorage.setItem('"+maps+"',"+JSON.stringify(JSON.stringify(stored))+"),true");
  await change(device,[device]);
  assert.equal(await page.eval(map+'.factory'),false,'factory preference moves too');
  assert.deepEqual(await page.eval(map+'.assignments'),bindings);
  stored[key(device)] = {factory:true,bindings:{}};
  await page.eval("localStorage.setItem('"+maps+"',"+JSON.stringify(JSON.stringify(stored))+"),true");
  const third = {...device,id:'third'};
  await change(third,[third]);
  assert.deepEqual(await page.eval(map+'.assignments'),{},'ambiguous saved names never borrow bindings');
  await change(next,[device,next]);
  assert.deepEqual(await page.eval(map+'.assignments'),bindings,'exact ID wins despite duplicate names');
  console.log('ok channel recall, ID change, factory preference, duplicate name isolation');
  await page.eval("NoteDesktop.send({type:'midiDisconnect'}), true");
  await page.waitFor(savedDevice+"?.enabled === false", {what:'explicit disconnect remembered'});
  await page.reload();
  await page.waitFor("window.NoteDesktop?.snapshot().audio?.initialized && window.__vizi");
  await sleep(350);
  assert.equal((await fake.messages('midiConnect')).length,0);
  console.log('ok auto-connect on launch and stay disconnected after explicit disconnect');
  console.log('ok monitor, Learn, CC1, four independent sliders, Master pickup, browse, click, device recall');
} finally { await browser.close(); }
