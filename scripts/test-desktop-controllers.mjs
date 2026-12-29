// node scripts/test-desktop-controllers.mjs --app="/path/to/NOTE Preview.app"
// The packaged app's private CoreMIDI test uses silent output, disposable
// storage and a private virtual port, without touching a player's library.
import assert from 'node:assert/strict';
import {mkdtempSync, mkdirSync, readFileSync, writeFileSync, rmSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';

const app = process.argv.find(v => v.startsWith('--app='))?.slice(6);
assert(app?.endsWith('.app'), 'Pass a packaged NOTE app: --app=<path>');
const executable = resolve(app, 'Contents/MacOS/note-desktop');
const dir = mkdtempSync(join(tmpdir(), 'note-controllers-'));
const data = join(dir, 'session-data');
try {
  mkdirSync(data);
  writeFileSync(join(data, 'settings.json'), JSON.stringify({schemaVersion:5, instrument:'note-piano', countIn:0}));
  const run = spawnSync(executable, [], {cwd:dir, timeout:90000, encoding:'utf8',
    env:{...process.env, NOTE_LIBRARY_DIR:data, NOTE_DESKTOP_DATA_DIR:data, NOTE_DESKTOP_QA_DIR:dir,
      NOTE_DESKTOP_SILENT:'1', NOTE_DESKTOP_QA_AUTORUN:'1', NOTE_DESKTOP_QA_MIDI:'controllers', NOTE_DESKTOP_QA_CLOSE:'midi'}});
  if (run.error) throw run.error;
  assert.equal(run.status, 0, run.stderr);
  const read = file => JSON.parse(readFileSync(join(dir,file),'utf8'));
  const result = read('results.json'), native = read('native.json');
  assert(result.success, result.error);
  assert.equal(result.phase, 'controllers');
  assert.equal(result.stages.length, 3);
  assert.deepEqual(result.diagnostics.errors, []);
  assert.equal(native.device.nonzeroOutputSamples, 0);
  assert.equal(native.clock.callbackFault, 0);
  assert.equal(native.cleanup.heldVoices, 0);
  assert.equal(native.midi.enabled, false);
  // The learn, the knob's turns, both fast sweeps, the jump after a rest, and the key.
  assert(native.midi.messages >= 133, 'Every packet of the sweeps arrived: ' + native.midi.messages);
  console.log('ok', result.stages.join(', '));
} finally {
  rmSync(dir, {recursive:true, force:true});
}
