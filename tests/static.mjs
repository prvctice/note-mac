import assert from 'node:assert/strict';
import {MAX_NOTES, StaticResponse} from '../scenes/static/response.js';

const play = (midi, vel) => {
  const r = new StaticResponse();
  r.on({midi, vel});
  r.step(.08, 0);
  return r;
};

const low = play(40, .25), high = play(80, .25), hard = play(40, .94);
assert.ok(low.field[0] < high.field[0], 'pitch locates the current');
assert.ok(low.field[2] < hard.field[2] && low.field[3] < hard.field[3], 'velocity changes force and area');
assert.ok(hard.light > low.light);
assert.ok(hard.charge > low.charge && hard.charge <= 1, 'harder strikes build a stronger charge');
assert.ok(hard.impact > low.impact, 'a hard strike gives the dots a stronger kick');
assert.ok(hard.scan > low.scan, 'stronger strikes make the color pattern travel further');
assert.deepEqual(hard, play(40, .94), 'a fresh performance replays the same field');

for (const fps of [24, 30, 60, 120]) {
  const r = new StaticResponse();
  const advance = seconds => {
    for (let i = 0; i < Math.round(seconds * fps); i++) r.step(1 / fps, 0);
  };
  for (const midi of [55, 57, 65, 69]) r.on({midi, vel: .6});
  advance(.25);
  assert.equal(r.count, 4);
  assert.ok(r.bloom > .5);
  const attack = r.light;
  assert.ok(r.charge > r.impact, 'exposure settles more slowly than the initial impulse');
  const jet = r.jets[3];
  assert.ok(jet > 0 && Math.abs(1 - Math.hypot(r.jets[0], r.jets[1])) < 1e-6);
  assert.notDeepEqual(r.jets.slice(0, 2), r.jets.slice(4, 6), 'each note pushes in a different direction');
  assert.ok(r.impact > .2 && r.impact <= 1, 'the attack drives the grain');
  advance(2);
  assert.ok(r.impact < .001, 'the first jolt passes while the notes sustain');
  assert.ok(r.jets[3] < jet * .001 && r.field[2] > .5, 'sustained flow outlasts the short initial push');
  assert.ok(r.charge < .02, 'exposure recovers under a held chord');
  assert.ok(r.bloom < .15 && r.light < attack, 'the first flare settles under a held chord');
  assert.equal(r.count, 4);
  for (const midi of [55, 57, 65, 69]) r.off(midi);
  advance(.25);
  assert.ok(r.field[2] > 0 && r.field[2] < .35, 'a short release');
  advance(.25);
  assert.equal(r.count, 0, 'the current releases after the chord');
  assert.ok(r.light > .2, 'phosphors stay lit after release');
  advance(4);
  assert.ok(r.light < .002);
  const after = r.scan;
  advance(2);
  assert.ok(r.scan > after && r.count === 0, 'colors drift in silence');
  const quiet = new StaticResponse();
  for (let i = 0; i < Math.round(8.75 * fps); i++) quiet.step(1 / fps, 0);
  assert.ok(r.scan > quiet.scan, 'the chord leaves the picture in a different place');
  assert.ok(r.tuning > quiet.tuning && quiet.tuning > 2, 'color changes in silence and advances faster with music');
  const phase = r.scan, dial = r.tuning;
  r.clear();
  assert.equal(r.charge, 0);
  assert.equal(r.tuning, dial);
  assert.equal(r.scan, phase, 'hiding the scene preserves the color phase');
}

const pulses = new StaticResponse();
pulses.on({midi: 60, vel: .65, positioned: true, x: .25, y: .75, continuous: true});
pulses.step(.03, 0);
assert.deepEqual([...pulses.field.slice(0, 2)], [.25, .75]);
for (let i = 0; i < 6; i++) pulses.step(.1, 0);
assert.equal(pulses.count, 0, 'drum pulses clear without key-up');
for (let i = 0; i < 256; i++) pulses.on({midi: i % 32 + 48, vel: 1});
pulses.step(.04, .9);
assert.equal(pulses.count, MAX_NOTES);
assert.ok(pulses.field.every(Number.isFinite) && pulses.jets.every(Number.isFinite));
assert.ok(pulses.impact <= 1 && pulses.charge > 0 && pulses.charge <= 1);
pulses.clear();
assert.equal(pulses.impact, 0);
pulses.on({midi: NaN, vel: 1});
pulses.on({midi: 64, vel: NaN});
pulses.step(NaN, NaN);
assert.equal(pulses.count, 0);
assert.equal(pulses.light, 0);
pulses.step(.1, .75);
assert.ok(pulses.light > .4, 'the live meter can light an audio-only passage');

assert.ok(pulses.charge > .5 && pulses.impact > .8 && pulses.count === 0, 'an audio transient excites the signal without MIDI');
for (let i = 0; i < 90; i++) pulses.step(1 / 60, .75);
assert.ok(pulses.impact < .001 && pulses.light > .5, 'steady audio keeps a current without repeated attacks');
for (let i = 0; i < 90; i++) pulses.step(1 / 60, 0);
pulses.step(1 / 60, .75);
assert.ok(pulses.impact > .8, 'the meter recovers for the next attack');
pulses.clear();
pulses.step(1 / 60, .75);
assert.ok(pulses.impact > .8, 'meter history is cleared on scene change');

// Onsets in one chord share a response. Four separated strikes visit
// all four responses even at a fixed pitch and velocity.
const playFour = () => {
  const r = new StaticResponse(), result = [];
  for (let beat = 0; beat < 8; beat++) {
    for (const midi of [55, 57, 65, 69]) r.on({midi, vel: .9});
    r.step(.05, 0);
    const chosen = r.reactions.indexOf(Math.max(...r.reactions));
    assert.notEqual(chosen, result.at(-1));
    result.push(chosen);
    for (const midi of [55, 57, 65, 69]) r.off(midi);
    for (let i = 0; i < 10; i++) r.step(.05, 0);
  }
  r.clear();
  assert.ok(r.reactions.every(x => x === 0));
  return result;
};
const sequence = playFour();
assert.equal(new Set(sequence.slice(0,4)).size, 4);
assert.equal(new Set(sequence.slice(4)).size, 4);
assert.deepEqual(playFour(), sequence);
const quiet = new StaticResponse(), colors = Array.from(quiet.bands);
for (let i = 0; i < 120; i++) quiet.step(1/60, 0);
assert.deepEqual(Array.from(quiet.bands.slice(3,6)), colors.slice(12,15));
assert.deepEqual(Array.from(quiet.bands.slice(12,15)), colors.slice(3,6));
assert.deepEqual(Array.from(quiet.bands).sort(), colors.sort());
assert.ok(quiet.reactions.every(x => x === 0));

// The silent signal evolves without manufacturing input events. A single
// note opens the bands even offline, where there is no live meter.
for (const fps of [24, 30, 60, 120]) {
  const idle = new StaticResponse(), key = new StaticResponse(), audio = new StaticResponse();
  const dt = 1 / fps;
  let darkest = 1, brightest = 0;
  for (let frame = 0; frame < fps * 12; frame++) {
    idle.step(dt, 0);
    assert.equal(idle.count + idle.light + idle.bleed + idle.push + idle.impact, 0);
    if (frame < 4 * fps) assert.ok(idle.drift < 1e-9, 'retain the opening before a note');
    assert.ok(idle.drive.every(x => x >= 0 && x <= 1));
    darkest = Math.min(darkest, idle.drive[2]);
    brightest = Math.max(brightest, idle.drive[2]);
  }
  assert.ok(darkest < .15 && brightest > .79, 'the keyer forms and releases shapes in silence');
  assert.ok(idle.drift > .4 && idle.drift < .45, 'color keeps circulating after the opening');
  const positions = idle.sources.slice();
  idle.step(dt, 0);
  assert.notDeepEqual(idle.sources, positions);
  for (let i = 0; i < 8; i++) {
    const [x, y, x2, y2] = idle.sources.slice(i*4,i*4+4);
    assert.ok(y < .5 && y2 > .5, 'pigment originates in two separated regions');
    assert.ok(Math.max(Math.abs(x-x2), y2-y) > .1);
    assert.ok(Math.abs(x - (i+.5)/8) < .14 && Math.abs(x2 - (i+.5)/8) < .14);
  }
  key.on({midi: 60, vel: .68});
  let peak = 0, sound = 0, drift = 0, soundDrift = 0;
  for (let frame = 0; frame < fps * 2; frame++) {
    key.step(dt, 0);
    audio.step(dt, frame < fps ? .86 : 0);
    peak = Math.max(peak, key.bleed);
    drift = Math.max(drift, key.drift);
    soundDrift = Math.max(soundDrift, audio.drift);
    assert.ok(key.drift >= 0 && key.drift <= 1);
    sound = Math.max(sound, audio.bleed);
    if (key.bleed > .74) assert.ok(key.drive[2] < .3, 'the attack opens the contours');
  }
  assert.ok(peak > .74 && peak <= 1 && sound > .45, 'a solo note and audio alone both excite the phosphors');
  assert.ok(drift > .76 && soundDrift > .39, 'notes and audio both carry pigment');
  assert.ok(key.drift > key.bleed && key.drift < drift, 'color continues moving after the burst');
  assert.ok(key.bleed < .13 && key.count === 1, 'the shape reforms under a held note');
  key.off(60);
  for (let frame = 0; frame < fps * 3; frame++) key.step(dt, 0);
  assert.ok(key.bleed < .001 && key.drive[2] > 0);
  key.clear();
  assert.equal(key.bleed, 0);
  assert.equal(key.drift, 0);
  assert.ok(key.drive.every(x => x === 0));
}
assert.ok(hard.bleed > low.bleed, 'velocity affects the amount of bleed');

// Only the first sound starts the camera. Check quiet lead-in, repeated
// attacks, long rests and audio without note events at every film rate.
for (const fps of [24, 30, 60, 120]) {
  const keys = new StaticResponse(), meter = new StaticResponse();
  const dt = 1 / fps;
  for (let frame = 0; frame < fps; frame++) {
    keys.step(dt, 0);
    meter.step(dt, .01);
  }
  assert.equal(keys.push, 0);
  assert.equal(meter.push, 0);
  for (let frame = 0; frame < fps * 12; frame++) {
    if (frame % (fps / 2) === 0 && (frame < 6 * fps || frame >= 10 * fps)) {
      keys.on({midi: 55, vel: 1});
      keys.off(55);
    }
    const before = keys.push;
    keys.step(dt, 0);
    meter.step(dt, frame === 0 ? .9 : 0);
    assert.ok(keys.push >= before - 1e-12 && keys.push <= .05 + 1e-12);
    assert.ok(keys.push - before < .02 * dt, 'scale cannot jump on an attack');
    assert.equal(keys.push, meter.push, 'subsequent notes cannot retrigger the camera');
    if (frame >= 5 * fps) assert.equal(keys.push, .05, 'hold after the move');
  }
  keys.clear();
  assert.equal(keys.push, 0);
}

// Silently running, live and offline instances have the same timing,
// including across whole chords, note-offs and meter-only transients.
for (const fps of [24, 30, 60, 120]) {
  const silent = new StaticResponse(), keys = new StaticResponse(), meter = new StaticResponse();
  let visible = 0, low = 1, high = 0, focused = 0;
  const palettes = new Set();
  for (let i=0; i<fps*28; i++) {
    const step = Math.floor(i / fps);
    if (i % fps === 0 && step < 12) {
      for (const midi of [71 + step, 48 + step, 53 + step]) keys.on({midi,vel:.81});
    }
    silent.step(1/fps,0);
    keys.step(1/fps,0);
    meter.step(1/fps,step===8 ? .95 : 0);
    assert.deepEqual(silent.form, keys.form);
    assert.deepEqual(silent.form, meter.form);
    assert.deepEqual(silent.grain, keys.grain);
    assert.deepEqual(silent.grain, meter.grain);
    assert.equal(silent.overload, 0);
    if (step >= 6) {
      const depth = silent.grain[2];
      const focus = silent.grain[3];
      assert.ok(focus >= 0 && focus <= 1);
      if (i >= fps*11 && i < fps*19 && focus > .8) focused++;
      if (silent.grain[1] > .86) visible++;
      low = Math.min(low, depth);
      high = Math.max(high, depth);
    }
    if (step < 12) {
      assert.equal(keys.palette, step);
      if (i % fps === Math.floor(.16*fps)) assert.ok(keys.overload>.56, 'exported chords break up the signal');
      if (i % fps === fps - 1) {
        palettes.add(Array.from(keys.bands, v => Math.round(255*v)).join(','));
        if (step < 11) for(const midi of [71+step,48+step,53+step]) keys.off(midi);
      }
    }
    if (step===8 && i % fps===Math.floor(.15*fps)) assert.ok(meter.overload>.78);
  }
  assert.ok(visible>2*fps && high-low>.6);
  assert.ok(focused / fps > 3.1 && focused / fps < 3.5, 'slightly longer focus around the violet passage');
  assert.equal(keys.palette, 11, 'a sustained note keeps its color as geometry develops');
  assert.equal(palettes.size, 12);
  assert.ok(keys.overload<.05 && meter.overload<.001);
  const accent=keys.bands.slice(18,21);
  keys.off(82);
  for(let i=0;i<fps;i++)keys.step(1/fps,0);
  assert.notDeepEqual(keys.bands.slice(18,21),accent,'melody colors the second ink');
  keys.off(59);
  keys.off(64);
  for(let i=0;i<fps*7;i++)keys.step(1/fps,0);
  assert.notEqual(keys.palette,11,'independent color returns after release');
  keys.clear();
  assert.equal(keys.overload,0);
  assert.equal(keys.palette,-1);
  assert.ok(keys.grain.every(x=>x===0));
}
assert.ok(hard.overload > 5 * low.overload, 'a hard attack drives more overload');
// The same moving seam is present at the end of one transition and
// the start of the next. Check long holds and joins across four sets.
function sequenceOfForms(fps) {
  const r = new StaticResponse(), order = [];
  let last = -1, next = -1, fraction = 0;
  for (let i = 0; i < 360 * fps; ++i) {
    r.step(1/fps, 0);
    const [from,to,blend,bias] = r.form;
    if (i < 16*fps) assert.ok(from === 0 && blend < 1e-8);
    assert.ok(from !== to && from >= 0 && from < 8 && to >= 0 && to < 8);
    assert.ok(blend >= 0 && blend <= 1 && bias >= 0 && bias <= 1);
    if (last !== from) {
      if (last !== -1) assert.ok(next === from && fraction > .998 && blend === 0);
      assert.ok(!order.slice(-3).includes(from), 'leave space before a return');
      order.push(from);
      last=from;
      next=to;
    } else {
      assert.ok(next === to && blend >= fraction && blend - fraction < .38/fps);
    }
    fraction=blend;
  }
  assert.ok(order.length >= 32);
  for (let i = 0; i < 32; i += 8) assert.equal(new Set(order.slice(i,i+8)).size, 8);
  assert.notDeepEqual(order.slice(0,8), order.slice(8,16));
  r.clear();
  assert.deepEqual([...r.form], [0,1,0,0]);
  return order.slice(0,32);
}
const route = sequenceOfForms(24);
for (const fps of [30,60,120]) assert.deepEqual(sequenceOfForms(fps),route);
console.log('PASS Static eight evolving arrangements, independent stepped boundary, twelve palettes, velocity, audio and export overload, recovery, pigment, opening, release, camera and bounded particle response');
