#!/usr/bin/env node
// Video export in the real app (tests/desktop/film-workflow.js; docs/files/VIDEO.md): a QA bundle launched silent, on a
// scratch data folder, the save sheet answered by NOTE_DESKTOP_QA_EXPORT_DIR. Then the films are read with ffprobe and
// ffmpeg (Homebrew's; the checks that need them are skipped, said, when they are missing):
//   sync    one H.264 track 1920 × 1080 at 30 fps, one AAC track, the picture as long as the sound to a frame; with the
//           flash hook every note's white frame within one frame of where its attack is heard; Stop left nothing.
//   scenes  each filmable visual's film at 1280 × 720, 30 fps; a still from its middle (<out>/stills) to look at.
//   speed   the three-minute song at 1080p · 30 fps: how long it took (--scene=<id>, default constellation).
//   node scripts/test-desktop-film.mjs --app=<NOTE QA.app> [--phase=sync|scenes|speed|all] [--scene=<id>] [--out=<dir>]
// The bundle: node scripts/package-desktop.mjs --qa (a bundle outside artifacts/ works the same).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';

const option = (name, fallback) => process.argv.find(v => v.startsWith(name + '='))?.slice(name.length + 1) || fallback;
const app = option('--app');
if (!app) throw Error('--app=<NOTE QA.app> is required.');
const executable = path.join(path.resolve(app), 'Contents/MacOS/note-desktop');
const phases = option('--phase', 'all') === 'all' ? ['sync', 'scenes', 'speed'] : [option('--phase')];
const output = path.resolve(option('--out', path.join(process.env.TMPDIR || os.tmpdir(), 'note-film-' + Date.now())));
fs.mkdirSync(output, {recursive: true});
const assert = (ok, message) => { if (!ok) throw Error(message); };
const tool = name => spawnSync('which', [name], {encoding: 'utf8'}).stdout.trim() || null;
const ffprobe = tool('ffprobe'), ffmpeg = tool('ffmpeg');

const BPM = 120, beat = b => b * 60 / BPM;
/** The sync song: short loud piano notes at uneven times (beats), one at a time. */
const SYNC_BEATS = [0.5, 1.25, 2, 3.1, 4.4, 5, 6.3, 7.7];
function song(kind) {
  const notes = [];
  let id = 1;
  if (kind === 'sync') for (const [i, b] of SYNC_BEATS.entries()) notes.push({id: id++, midi: 60 + (i * 5) % 24, velocity: .95, beat: b, duration: .1});
  else {
    const bars = kind === 'speed' ? 90 : 4;
    for (let bar = 0; bar < bars; bar++) {
      for (const [k, midi] of [48, 55, 64].entries()) notes.push({id: id++, midi: midi + (bar % 4) * 2, velocity: .6 + k * .1, beat: bar * 4, duration: 3.5});
      for (let s = 0; s < 8; s++) notes.push({id: id++, midi: 72 + (bar * 3 + s * 5) % 14, velocity: .5 + (s % 3) * .15, beat: bar * 4 + s * .5, duration: .4});
    }
  }
  const length = kind === 'sync' ? 8 : kind === 'speed' ? 360 : 16;
  return {version: 2, length, bpm: BPM, savedAt: 1, muted: [false, false], soloed: [false, false], quantize: [0, 0], instruments: ['piano', 'piano'],
    layers: [{track: 0, span: [0, length], notes}]};
}
function probe(file) {
  const r = spawnSync(ffprobe, ['-v', 'error', '-show_entries', 'stream=codec_type,codec_name,width,height,r_frame_rate,nb_frames,duration,sample_rate,channels', '-of', 'json', file], {encoding: 'utf8'});
  assert(r.status === 0, 'ffprobe: ' + r.stderr);
  const streams = JSON.parse(r.stdout).streams;
  return {streams, video: streams.filter(s => s.codec_type === 'video'), audio: streams.filter(s => s.codec_type === 'audio')};
}
/** One H.264 track at the size and rate, one AAC track, as long as each other to a frame. */
function checkFilm(file, width, height, fps) {
  const p = probe(file);
  assert(p.video.length === 1 && p.video[0].codec_name === 'h264', 'one H.264 track: ' + JSON.stringify(p.streams));
  assert(p.audio.length === 1 && p.audio[0].codec_name === 'aac' && p.audio[0].channels === 2, 'one stereo AAC track');
  const v = p.video[0], a = p.audio[0];
  assert(v.width === width && v.height === height, `the picture is ${v.width} × ${v.height}`);
  assert(v.r_frame_rate === fps + '/1', 'the frame rate is ' + v.r_frame_rate);
  const vd = Number(v.duration), ad = Number(a.duration), frames = Number(v.nb_frames);
  assert(Math.abs(vd - ad) <= 1 / fps + 1e-6, `picture ${vd} s, sound ${ad} s`);
  assert(frames === Math.max(1, Math.round(ad * fps)), `${frames} frames for ${ad} s`);
  // It decodes cleanly.
  const d = spawnSync(ffmpeg, ['-v', 'error', '-i', file, '-f', 'null', '-'], {encoding: 'utf8'});
  assert(d.status === 0 && !d.stderr.trim(), 'it decodes: ' + d.stderr);
  return {video: vd, audio: ad, frames, bytes: fs.statSync(file).size};
}
/** Every note's white frame against its attack in the film's own sound. */
function checkSync(file, fps) {
  const raw = spawnSync(ffmpeg, ['-v', 'error', '-i', file, '-vf', 'scale=16:9,format=gray', '-f', 'rawvideo', '-'], {maxBuffer: 1 << 28});
  const per = 16 * 9, luma = [];
  for (let at = 0; at + per <= raw.stdout.length; at += per) { let s = 0; for (let i = 0; i < per; i++) s += raw.stdout[at + i]; luma.push(s / per); }
  const white = luma.map(l => l > 128);
  const flashes = white.flatMap((w, i) => w && !white[i - 1] ? [i] : []);
  const pcm = spawnSync(ffmpeg, ['-v', 'error', '-i', file, '-ac', '1', '-ar', '48000', '-f', 'f32le', '-'], {maxBuffer: 1 << 28}).stdout;
  const samples = new Float32Array(pcm.buffer, pcm.byteOffset, Math.floor(pcm.length / 4));
  // The attacks: the energy of the sound's first difference (a hammer's transient stands out of the ring before it) in
  // 2 ms windows; a note's onset is where it first reaches half its peak within 60 ms of the note.
  const rate = 48000, win = 96, env = [];
  for (let i = 1; i + win <= samples.length; i += win) { let e = 0; for (let k = 0; k < win; k++) { const x = samples[i + k] - samples[i + k - 1]; e += x * x; } env.push(e); }
  const notes = SYNC_BEATS.map(beat);
  const rows = notes.map(t => {
    const lo = Math.max(0, Math.round((t - .06) * rate / win)), hi = Math.min(env.length, Math.round((t + .06) * rate / win));
    let peak = 0; for (let i = lo; i < hi; i++) peak = Math.max(peak, env[i]);
    let onset = null; for (let i = lo; i < hi; i++) if (env[i] > peak * .5) { onset = i * win / rate; break; }
    const flash = flashes.reduce((best, f) => Math.abs(f / fps - t) < Math.abs(best / fps - t) ? f : best, flashes[0] ?? -1e9);
    return {note: t, onset, flash, flashTime: flash / fps, error: onset == null ? null : flash / fps - onset};
  });
  for (const r of rows) {
    assert(r.onset != null && Math.abs(r.onset - r.note) < .03, `the note at ${r.note}s sounds at ${r.onset}s`);
    assert(Math.abs(r.error) <= 1 / fps + 1e-6, `the note at ${r.note}s: its flash is ${(r.error * 1000).toFixed(1)} ms from its attack`);
  }
  assert(flashes.length === notes.length, `${flashes.length} flashes for ${notes.length} notes`);
  return {flashes: flashes.length, worstMs: Math.max(...rows.map(r => Math.abs(r.error))) * 1000, rows};
}
function still(file, name) {
  const dir = path.join(output, 'stills'); fs.mkdirSync(dir, {recursive: true});
  const at = Number(probe(file).video[0].duration) * .6;
  const png = path.join(dir, name + '.png');
  spawnSync(ffmpeg, ['-v', 'error', '-y', '-ss', String(at), '-i', file, '-frames:v', '1', png]);
  return png;
}

const summary = {output, phases: {}};
for (const phase of phases) {
  const dir = path.join(output, phase), data = path.join(dir, 'session-data'), exports = path.join(dir, 'exports');
  fs.mkdirSync(data, {recursive: true}); fs.mkdirSync(exports, {recursive: true});
  fs.writeFileSync(path.join(data, 'current-loop.json'), JSON.stringify(song(phase)));
  fs.writeFileSync(path.join(data, 'settings.json'), JSON.stringify({schemaVersion: 5, instrument: 'piano', bpm: BPM, countIn: 0}));
  const log = fs.openSync(path.join(dir, 'app.log'), 'w');
  const started = Date.now();
  const run = spawnSync(executable, [], {cwd: os.tmpdir(), env: {...process.env, NOTE_LIBRARY_DIR: '', NOTE_DESKTOP_SILENT: '1', NOTE_DESKTOP_QA_AUTORUN: '1',
    NOTE_DESKTOP_QA_FILM: phase, NOTE_DESKTOP_QA_FILM_SCENE: option('--scene', 'constellation'), NOTE_DESKTOP_QA_DIR: dir, NOTE_DESKTOP_DATA_DIR: data,
    NOTE_DESKTOP_QA_EXPORT_DIR: exports, NOTE_DESKTOP_QA_EXPORT_SHEET_MS: '200'}, stdio: ['ignore', log, log], timeout: 1000000});
  fs.closeSync(log);
  const results = JSON.parse(fs.readFileSync(path.join(dir, 'results.json'), 'utf8'));
  const row = {seconds: (Date.now() - started) / 1000, exit: run.status, results};
  summary.phases[phase] = row;
  assert(results.success, phase + ': ' + results.error);
  const films = fs.readdirSync(exports);
  assert(!films.some(f => f.startsWith('.note-export')), 'no temporary file is left: ' + films.join(', '));
  if (!ffprobe || !ffmpeg) { console.log('ffprobe/ffmpeg are not installed: the files were not read.'); continue; }
  if (phase === 'sync') {
    assert(!films.some(f => f.startsWith('Stopped')), 'Stop left nothing');
    const file = films.find(f => f.endsWith('.mp4'));
    assert(file && films.length === 1, 'one film: ' + films.join(', '));
    row.film = checkFilm(path.join(exports, file), 1920, 1080, 30);
    row.sync = checkSync(path.join(exports, file), 30);
  } else if (phase === 'scenes') {
    row.films = {};
    for (const f of results.films) {
      const file = path.join(exports, 'Film ' + f.name + '.mp4');
      row.films[f.name] = {...checkFilm(file, 1280, 720, 30), wall: f.ended.wall, took: f.ended.took, still: still(file, f.name)};
    }
  } else {
    const f = results.films[0], file = path.join(exports, 'Speed ' + f.name + '.mp4');
    row.film = {...checkFilm(file, 1920, 1080, 30), wall: f.ended.wall, took: f.ended.took};
  }
}
fs.writeFileSync(path.join(output, 'summary.json'), JSON.stringify(summary, null, 2));
console.log(JSON.stringify(summary, (k, v) => k === 'results' ? undefined : v, 2));
