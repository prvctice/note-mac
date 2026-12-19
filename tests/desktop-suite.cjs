// The packaged app's QA workflows see the stock suite through tests/desktop/suite.js (injected ahead of every native
// workflow). Its table is the engine's own: the app hands it rust/instrument/src/suite.rs's SUITE and MIGRATIONS
// (src-tauri/src/main.rs qa_suite_source, whose unit test checks it entry for entry), so no pad position is ever
// retyped. Here the same table is read from suite.rs and handed to suite.js the same way; the workflows' view must say
// what the engine says (the suite in order, every old id at its suite instrument and controls, values in name order),
// and its reopen transform must match the engine's: old ids move, their controls become the table's, and suite ids
// and their own controls stay as they are.
const assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');

const root = path.join(__dirname, '..');
const rust = fs.readFileSync(path.join(root, 'rust', 'instrument', 'src', 'suite.rs'), 'utf8');
const suiteBlock = rust.slice(rust.indexOf('pub const SUITE'), rust.indexOf('];', rust.indexOf('pub const SUITE')));
const ids = [...suiteBlock.matchAll(/\(\s*"([a-z0-9-]+)",\s*include_str!/g)].map(m => m[1]);
const table = rust.slice(rust.indexOf('pub const MIGRATIONS'), rust.indexOf('\n];', rust.indexOf('pub const MIGRATIONS')));
const preview = rust.match(/pub const STUDIO_PREVIEW: Migration = (Migration \{[\s\S]*?\n\});/)[1];
const definitions = table.replace('STUDIO_PREVIEW,', preview.replace(/\n\}/, '\n    }') + ',');
const migrations = [...definitions.matchAll(/Migration\s*\{([\s\S]*?)\n\s{4}\}/g)].map(([, body]) => ({
  from: body.match(/from:\s*"([^"]+)"/)[1],
  to: body.match(/to:\s*"([^"]+)"/)[1],
  controls: Object.fromEntries([...body.slice(body.indexOf('controls')).matchAll(/\("([a-z0-9_]+)",\s*([0-9.]+)\)/g)].map(m => [m[1], Number(m[2])])),
}));
// The suite grew past the first six (Bass, Analog synth, Strings, then Phase 77 in dc971172): every entry SUITE
// declares is read, ids with digits included.
assert.equal(ids.length, Number(rust.match(/SUITE: \[\(&str, &str\); (\d+)\]/)[1]), 'every suite id in suite.rs parsed');
assert.deepEqual(ids.slice(0, 9), ['note-overtone', 'note-piano', 'note-phase-77', 'note-electric-piano', 'note-organ', 'note-clav', 'note-bells', 'note-waves', 'note-bass'], 'the first nine, in the Sound panel order');
assert.equal(migrations.length, Number(rust.match(/MIGRATIONS: \[Migration; (\d+)\]/)[1]), 'every migration parsed');

const window = {__noteSuiteSource: {ids, migrations: Object.fromEntries(migrations.map(m => [m.from, [m.to, m.controls]]))}};
vm.runInNewContext(fs.readFileSync(path.join(root, 'tests', 'desktop', 'suite.js'), 'utf8'), {window});
const suite = window.__noteSuite;
assert.deepEqual([...suite.ids], ids, 'the suite, in the Sound panel order');
assert.deepEqual(Object.keys(suite.migrations).sort(), migrations.map(m => m.from).sort(), 'the same old ids');
for (const m of migrations) {
  assert.equal(suite.to(m.from), m.to, m.from + ' opens on ' + m.to);
  const controls = suite.controls(m.from);
  if (!Object.keys(m.controls).length) {
    // Opened at rest (the old Piano): the engine keeps no controls for the track.
    assert.equal(controls, null, m.from + ' opens at rest');
    assert.ok(ids.includes(m.to), m.to + ' is a suite instrument');
    continue;
  }
  assert.equal(controls.instrument, m.to);
  assert.deepEqual({...controls.values}, m.controls, m.from + "'s pad position");
  assert.deepEqual(Object.keys(controls.values), Object.keys(m.controls).sort(), 'values in name order, as the engine publishes them');
  assert.ok(ids.includes(m.to), m.to + ' is a suite instrument');
}
assert.throws(() => vm.runInNewContext(fs.readFileSync(path.join(root, 'tests', 'desktop', 'suite.js'), 'utf8'), {window: {}}),
  /did not supply the suite table/, 'without the engine\'s table the workflows refuse to start');
console.log('PASS the QA view of the suite and its old-id table is rust/instrument/src/suite.rs');

const saved = {preferences: {instrument: 'piano'}, instruments: ['piano', 'note-bells'], tempo: 137,
  controls: [{instrument: 'note-piano', values: {pad_x: 0.2}}, {instrument: 'note-bells', values: {k1: 0.9}}]};
const reopened = suite.reopened(saved);
assert.deepEqual(Object.keys(reopened), Object.keys(saved), 'the record keeps its shape (JSON comparisons are order-sensitive)');
assert.deepEqual([...reopened.instruments], ['note-piano', 'note-bells']);
// The old Piano opens on the stock Piano at rest: the controls the record kept for note-piano while it named piano go.
assert.deepEqual(JSON.parse(JSON.stringify(reopened.controls)), [null, {instrument: 'note-bells', values: {k1: 0.9}}]);
assert.deepEqual(migrations.find(m => m.from === 'piano').controls, {}, 'the old Piano opens at rest');
const felt = suite.reopened({instruments: ['lofi', null], controls: [null, null]});
const lofi = migrations.find(m => m.from === 'lofi').controls;
assert.equal(JSON.stringify(felt.controls[0].values), JSON.stringify(Object.fromEntries(Object.keys(lofi).sort().map(k => [k, lofi[k]]))),
  'an old id\'s controls reopen as the table gives them, in name order');
assert.deepEqual([...suite.reopened({instruments: ['lofi', null]}).instruments], ['note-piano', null]);
assert.equal(saved.instruments[0], 'piano', 'the saved record is not mutated');
console.log('PASS a saved record reopens with its old ids on the suite at the old sounds\' pad positions');
