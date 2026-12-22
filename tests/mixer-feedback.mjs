// Run after the TypeScript build with node tests/mixer-feedback.mjs.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {fmtDb} from '../src/ui/kit.js';
import {eqDb, MIXER_EQ_BANDS, peakHold} from '../src/ui/panels/mixer-panel.js';
import {rackText} from '../src/ui/panels/mixer-rack.js';

// The sample peak can be negative. A short transient holds independently of the limiter.
const peak = peakHold(1500), reduction = peakHold(800);
assert.equal(peak(-12, 0), -12);
assert.equal(peak(-8, 125), -8);
assert.equal(peak(-20, 1624), -8);
assert.equal(peak(-20, 1625), -20);
assert.equal(peak(null, 1630), -Infinity);
assert.equal(peak(-27, 1640), -27);
assert.equal(reduction(1.4, 0), 1.4);
assert.equal(fmtDb(-reduction(0, 799)), '−1.4');
assert.equal(fmtDb(-reduction(0, 800)), '0.0');
assert.equal(reduction(NaN, 825), -Infinity);
assert.equal(rackText({kind: 'db'}, -1.4), '−1.4');
assert.equal(rackText({kind: 'db'}, -0), '0.0');

// The frequency hints describe the actual response of individual EQ bands.
const flat = {low: 0, mid: 0, high: 0};
for (const band of Object.keys(flat)) {
  const {hz} = MIXER_EQ_BANDS[band];
  assert.equal(eqDb(hz, flat), 0);
  for (const gain of [-12, 12]) {
    const atCentre = eqDb(hz, {...flat, [band]: gain});
    assert.ok(Math.abs(atCentre - (band === 'mid' ? gain : gain / 2)) < .001, band);
  }
}

// Check the serialized preset the desktop UI actually receives.
const catalog = JSON.parse(readFileSync(new URL('./fixtures/rack-catalog.json', import.meta.url)));
const gentle = catalog.chains.find(c => c.builtin && c.id.startsWith('master-'));
assert.equal(gentle.id, 'master-gentle');
assert.deepEqual(gentle.units.map(u => u.type), ['compressor']);
const [comp] = gentle.units;
assert.deepEqual(comp.params.filter(p => p.front != null).sort((a, b) => a.front - b.front).map(p => p.key),
  ['threshold_db', 'ratio', 'attack', 'release']);
const values = Object.fromEntries(comp.params.map(p => [p.key, p.value]));
assert.equal(values.range_db, 2);
assert.equal(values.makeup_db, 0);
assert.equal(values.ratio, 1.5);
assert.equal(values.key_highpass, 75);
console.log('PASS mixer holds, recovery, EQ response, compressor controls and Gentle preset');
