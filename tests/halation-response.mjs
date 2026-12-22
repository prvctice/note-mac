import assert from 'node:assert/strict';
import {HalationResponse} from '../scenes/halation/response.js';

for (const fps of [24, 30, 60, 120]) {
  const r = new HalationResponse();
  const advance = (seconds, level = 0) => {
    for (let i = 0; i < Math.round(seconds * fps); i++) r.step(1 / fps, level);
  };
  const play = (midi, vel = 1) => r.on({midi, vel, continuous: !Number.isInteger(midi)});
  advance(.3, .81);
  assert.equal(r.hit, 0, 'a sound already ringing on scene entry is not a new bass hit');
  r.clear();
  play(36.25);
  r.step(1 / fps, .81);
  assert.equal(r.hit, 1, 'a real kick on the very first frame still opens the lens');
  r.clear();
  advance(.3);
  assert.equal(r.hit, 0);
  play(33);
  advance(.04);
  assert.ok(r.strike > .84 && r.kick > .75, 'a bass note immediately opens the lens');
  advance(.28);
  assert.ok(r.strike < .1 && r.glow > .44, 'warmth outlasts the white core');
  const warm = r.glow;
  advance(.38);
  assert.ok(r.glow < warm && r.glow > .1);
  advance(1);
  assert.ok(r.glow < .05);
  assert.equal(r.hit, 1, 'sustain does not retrigger the flare');
  assert.ok(r.low > .6 && r.kick < .01 && r.swell > .3);
  r.off(33);
  advance(2);
  assert.ok(r.low < .001 && r.body < .001);

  // Upper laptop keys and normal-velocity MIDI often sit above the flare
  // range. Their motion must work without a meter reading.
  for (const [midi, vel] of [[54, .7], [60, 64 / 127], [64, .7], [81, .7]]) {
    r.clear();
    play(midi, vel);
    r.off(midi);
    r.step(1 / fps, 0);
    const {kick, glint} = r;
    assert.ok(kick > .35 && glint > .4, `short tap at ${midi} moves and lights the stars`);
    advance(.1);
    assert.ok(r.kick < kick && r.glint < glint);
    play(midi, vel);
    r.step(1 / fps, 0);
    assert.equal(r.kick, kick, 'a second tap responds inside the meter guard');
    assert.equal(r.glint, glint);
    assert.equal(r.hit, 0, 'upper notes never need a bass flare');
  }

  r.clear();
  play(60, .18);
  r.step(1 / fps, 0);
  const quiet = r.kick;
  assert.ok(quiet > .15, 'soft notes still move the stars');
  r.clear();
  play(60, .7);
  r.step(1 / fps, 0);
  const {kick: motion, glint: sparkle} = r;
  assert.ok(motion > quiet, 'harder strikes move the stars further');
  r.clear();
  for (const note of [60, 64, 67]) play(note, .7);
  r.step(1 / fps, 0);
  assert.equal(r.kick, motion, 'simultaneous notes move together without stacking');
  assert.equal(r.hit, 0);
  r.clear();
  play(36);
  play(60, .7);
  r.step(1 / fps, 0);
  assert.equal(r.hit, 1);
  assert.equal(r.glint, sparkle, 'the bass flare preserves the upper key glint');

  r.clear();
  r.on({midi: 60, vel: .7, continuous: true});
  r.step(1 / fps, 0);
  assert.ok(r.kick < motion && r.glint < sparkle, 'continuous input is not a key strike');

  r.clear();
  play(88);
  advance(.08);
  advance(.12, .91);
  assert.ok(r.air > .6 && r.glint > .08 && r.air > r.low);
  advance(1, .91);
  assert.equal(r.hit, 0, 'a delayed meter reading under a high note stays light');
  r.clear();
  for (const id of [37.25, 38.25, 39.25, 42.25, 46.25]) play(id);
  r.step(1 / fps, 0);
  assert.ok(r.glint > .7 && r.kick < .3);
  assert.equal(r.hit, 0, 'snares, rims and hats are not bass notes');

  play(36.25, .36);
  advance(.08);
  const soft = r.strike;
  play(36.25);
  r.step(1 / fps, 0);
  assert.equal(r.hit, 1);
  assert.ok(r.strike > soft, 'a fast double brightens the same flare');
  advance(.39);
  for (const id of [36.25, 33, 45, 67, 84]) {
    play(id);
    r.off(id);
  }
  advance(.04);
  assert.equal(r.hit, 2, 'a chord released in one film frame gets one new flare');
  assert.ok(r.strike > .84);
  advance(3);
  assert.ok(r.low < .001 && r.body < .001 && r.air < .001, 'pulses release without a note-off');

  r.clear();
  advance(1, .012);
  assert.equal(r.hit, 0, 'ignore low meter noise');
  advance(.08, .8);
  assert.ok(r.strike > .4 && r.body > .3, 'audio without note events can still light the picture');
  advance(.8, .8);
  assert.equal(r.hit, 1);
  advance(.42);
  advance(.08, .8);
  assert.equal(r.hit, 2);
  r.clear();
  assert.deepEqual(r, new HalationResponse(), 'reactivation has no stale light or held pitches');
}

const stress = new HalationResponse();
for (let i = 0; i < 128; i++) stress.on({midi: i, vel: 2});
stress.on({midi: NaN, vel: 1});
stress.on({midi: 64, vel: NaN});
for (const dt of [0, NaN, .02, .1, .3]) {
  stress.step(dt, NaN);
  for (const key of ['strike', 'kick', 'glow', 'low', 'body', 'air', 'glint', 'swell']) {
    assert.ok(stress[key] >= 0 && stress[key] <= 1, key);
  }
}
console.log('Halation response passed at 24, 30, 60 and 120 fps.');
