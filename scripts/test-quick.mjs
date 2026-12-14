#!/usr/bin/env node
/* The quick check (npm run test:quick): run it before any build goes to the owner. No browser, no window, nothing
   plays aloud. A few minutes once the Rust test builds are warm (one shared CARGO_TARGET_DIR).

   It proves, in order:
   1. the page's side (pure Node, in parallel): the desktop and web key/note timing, the session phases, export and
      song-list state machines, saved songs and settings (formats and migrations), the looper's record / overdub /
      cycle / part spans, the editor's off-grid notes, drums, the web host's boot, engine queue and key ages, the scene
      host, the native bridge's short notes, the website's save rules, the update check's rules;
   2. the sound is unchanged: every shipped sound against tests/fixtures/render-hashes.txt (scripts/sound-hashes.mjs);
   3. the engine (Rust, optimised test builds): the instrument goldens, no allocation on the audio thread, record and
      overdub end to end, bounce/export, MIDI export, notes arriving on time, the piano callback, audio input;
   4. songs on disk: the song format, note-file, the desktop's songs folder (save and reopen).

     node scripts/test-quick.mjs          everything above; exit 1 on the first failing step
     node scripts/test-quick.mjs --node   step 1 only (seconds) */
import {spawn, spawnSync} from 'node:child_process';
import {cpus, homedir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const env = {...process.env, CARGO_TARGET_DIR: rustTarget, CARGO_INCREMENTAL: '0',
  PATH: path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin') + path.delimiter + (process.env.PATH || '')};
const started = performance.now(), times = [];
const since = t => ((performance.now() - t) / 1000).toFixed(1) + ' s';
function step(name, command, args) {
  const t = performance.now();
  console.log('\n== ' + name);
  const r = spawnSync(command, args, {cwd: root, env, stdio: 'inherit'});
  times.push([name, since(t)]);
  if (r.status !== 0) { console.error(`\nFAIL ${name} (exit ${r.status ?? r.signal}) after ${since(started)}`); process.exit(1); }
}

// ===== 1. The page's side. Each file passes when it exits 0.
const NODE = [
  'desktop-note-latency.mjs', 'desktop-lifecycle.mjs', 'export-voice.mjs', 'songs-watch.mjs', 'native-loop-files.mjs',
  'rust-loop-format.mjs', 'settings-golden.cjs', 'settings-migrations.cjs', 'rust-settings.mjs', 'note-looper.cjs',
  'rust-looper-workflow.mjs', 'rust-looper-cycle.mjs', 'rust-region-spans.mjs', 'note-snap-audition.mjs', 'drums-model.mjs', 'drum-grooves.mjs', 'video-output.mjs',
  'web-performance.mjs', 'picture-governor.cjs', 'web-engine-processor.mjs', 'web-host-boot.mjs', 'web-host-key-age.mjs', 'web-event-delivery.mjs', 'state-lane.mjs', 'scene-registry.cjs',
  'note-deal.cjs', 'scene-quality.cjs', 'scene-preview.cjs', 'scene-context-owner.mjs', 'scene-clip-deck.mjs', 'murmuration.mjs', 'release-references.mjs',
].map(f => ['tests/' + f, true]).concat([
  ['tests/motion-controls.cjs', false], ['tests/mixer-feedback.mjs', false],
  ['tests/desktop/bridge.mjs', false], ['tests/web/recall-host.mjs', false], ['tests/recall.mjs', false], ['tests/web/web-save.mjs', false], ['tests/web/song-file-session.mjs', false], ['tests/update-check.mjs', false],
]);

step('build the page (TypeScript) and the interface core (note_core.wasm)', process.execPath, ['scripts/build-rust.mjs', '--core-only']);
{
  const t = performance.now();
  console.log('\n== the page\'s side: ' + NODE.length + ' node files');
  let next = 0;
  const failed = [];
  const run = ([file, backend]) => new Promise(resolve => {
    const child = spawn(process.execPath, [...(backend ? ['-r', './tests/lib/rust-test-backend.cjs'] : []), file],
      {cwd: root, env: {...env, NOTE_TEST_CORE: 'rust', FORCE_COLOR: '0'}});
    let out = '';
    child.stdout.on('data', d => out += d); child.stderr.on('data', d => out += d);
    child.on('close', code => { if (code !== 0) failed.push([file, out]); process.stdout.write(code === 0 ? '.' : 'F'); resolve(); });
  });
  await Promise.all(Array.from({length: Math.min(6, cpus().length)}, async () => { while (next < NODE.length) await run(NODE[next++]); }));
  process.stdout.write('\n');
  times.push(['the page\'s side', since(t)]);
  for (const [file, out] of failed) console.log(`---- ${file} ----\n${out.trimEnd().split('\n').slice(-25).join('\n')}\n`);
  if (failed.length) { console.error(`FAIL ${failed.length} node file(s): ${failed.map(f => f[0]).join(', ')}`); process.exit(1); }
}
if (process.argv.includes('--node')) { console.log('\nPASS the page\'s side · ' + since(started)); process.exit(0); }

// ===== 2. The sound.
step('sound unchanged (152 renders against tests/fixtures/render-hashes.txt)', process.execPath, ['scripts/sound-hashes.mjs']);

const cargo = (manifest, ...args) => ['test', '--locked', '--manifest-path', manifest, ...args];
// ===== Songs: the format, the looper and the timeline (seconds; before the long engine steps).
step('song format, looper, timeline (note-core)', 'cargo', cargo('rust/Cargo.toml'));
step('NOTE files (note-file)', 'cargo', cargo('rust/note-file/Cargo.toml'));

// ===== 3. The engine. The test profile is optimised in each crate's Cargo.toml (debug assertions stay on).
step('instrument goldens and the audio thread (note-dsp)', 'cargo', cargo('rust/dsp/Cargo.toml', '--test', 'organ_render_golden',
  '--test', 'resonator_piano_golden', '--test', 'rhodes_ice_render_golden', '--test', 'piano_render_golden', '--test', 'no_alloc',
  '--test', 'resonator_piano_no_alloc'));
step('automation across the loop seam (note-dsp)', 'cargo', cargo('rust/dsp/Cargo.toml', '--lib', 'volume_wraps_'));
step('stock instruments live and the audio thread (note-instrument)', 'cargo', cargo('rust/instrument/Cargo.toml', '--test', 'golden_live', '--test', 'no_alloc_live'));
step('record and overdub end to end (native engine)', 'cargo', cargo('rust/native-audio/Cargo.toml', '--lib', 'audio_tracks::e2e'));
step('held notes, mute, solo and seek (native engine)', 'cargo', cargo('rust/native-audio/Cargo.toml', '--lib', '--',
  'live_solo_and_mute_', 'a_muted_strip_', 'mute_glides_prebuilt_', 'volume_lanes_drain_', 'seeking_past_an_attack_', 'middle_fades_'));
step('bounce and export (native engine)', 'cargo', cargo('rust/native-audio/Cargo.toml', '--lib', 'bounce'));
step('MIDI export, notes on time, parallel tracks, piano callback, audio input (native engine)', 'cargo', cargo('rust/native-audio/Cargo.toml',
  '--test', 'midi_export', '--test', 'live_arrival', '--test', 'parallel_tracks', '--test', 'piano_callback', '--test', 'audio_input_no_alloc'));

// ===== 4. Songs on disk: the desktop's songs folder.
step('the songs folder: save and reopen (native window)', 'cargo', cargo('rust/native-window/Cargo.toml', 'songs::'));

console.log('\nQuick check times:');
for (const [name, time] of times) console.log('  ' + time.padStart(8) + '  ' + name);
console.log('\nPASS quick check · ' + since(started));
