// LIVE.md pass 11, the muffled extreme: is the darkening even along the pad's
// felt axis? A phrase (C2 G2 C3 G3 C4 G4 C5 G5 C6 G6, velocity 0.7, one note
// every 0.6 s held 0.5 s) at pad x from 0.5 (bare) to 0 (the full strip) in
// STEPS equal steps, the other controls at the owner's Nov 11 song's (y,
// Hammer, Pedal, Tape), through the app path (song_render, his.wav), with
// the given tables (NOTE_GRAND_LAB_TABLES) and definition. Per position:
// the share above 2 kHz (dB re the whole), the spectral centroid, and the
// A-weighted-ish level (the 0.5-4 kHz octaves' energy, dB). Then the steps
// between neighbouring positions in the top share: the largest against
// twice the mean (the Pedal knob's rule).
// usage: node felt-axis-even.mjs <tables.json> <definition.json> <work dir> [STEPS=20]
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
import { readWav, biquad } from './wav.mjs';
const [tab, def, dir] = process.argv.slice(2), STEPS = +(process.env.STEPS ?? 20);
const W = new URL('../../../../..', import.meta.url).pathname.replace(/%20/g, ' ');
const base = JSON.parse(fs.readFileSync(W + 'artifacts/piano-live/p10/song/song.json'));
const t = base.sound.tracks.findIndex(x => x.controls.instrument === 'note-piano'), L = base.layers.find(l => Math.round(l.track) === t), spb = 60 / base.bpm;
const keys = [36, 43, 48, 55, 60, 67, 72, 79, 84, 91];
fs.mkdirSync(dir, { recursive: true });
const db = x => 10 * Math.log10(x + 1e-30);
const OCT = [63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const rows = [];
for (let i = 0; i <= STEPS; i++) { const x = 0.5 * (1 - i / STEPS);
  const s = JSON.parse(JSON.stringify(base)); s.sound.tracks[t].controls.values.pad_x = x;
  s.layers = [{ ...L, notes: keys.map((k, n) => ({ ...L.notes[0], midi: k, velocity: 0.7, beat: (0.3 + 0.6 * n) / spb, duration: 0.5 / spb })) }];
  const sf = `${dir}/axis-${i}.json`; fs.writeFileSync(sf, JSON.stringify(s));
  execFileSync((process.env.CARGO_TARGET_DIR || (process.env.TMPDIR || '/tmp') + '/note-lab-target') + '/release/examples/song_render', [sf, `${dir}/r${i}`, def], { env: { ...process.env, NOTE_GRAND_LAB_TABLES: tab, ONLY_HIS_AND_REST: '1' }, stdio: 'ignore' });
  const w = readWav(`${dir}/r${i}/his.wav`); const e = OCT.map(fc => { let s = 0; for (const c of w.ch.slice(0, 2)) { let y = biquad(biquad(c, 'hp', fc / Math.SQRT2, w.rate), 'hp', fc / Math.SQRT2, w.rate); if (fc * Math.SQRT2 < w.rate / 2.2) y = biquad(biquad(y, 'lp', fc * Math.SQRT2, w.rate), 'lp', fc * Math.SQRT2, w.rate); for (const v of y) s += v * v; } return s; });
  const tot = e.reduce((a, b) => a + b, 0), top = e.slice(5).reduce((a, b) => a + b, 0), cen = e.reduce((a, b, j) => a + b * Math.log2(OCT[j]), 0) / tot;
  rows.push({ x: +x.toFixed(3), top: db(top) - db(tot), centroid: 2 ** cen, mid: db(e[4] + e[5] + e[6]) });
  fs.rmSync(`${dir}/r${i}`, { recursive: true, force: true }); }
const steps = rows.slice(1).map((r, i) => r.top - rows[i].top), mean = steps.reduce((a, b) => a + Math.abs(b), 0) / steps.length, mx = Math.max(...steps.map(Math.abs));
console.log(rows.map(r => `x ${r.x.toFixed(3)}: top ${r.top.toFixed(2)} dB, centroid ${r.centroid.toFixed(0)} Hz, 1-4k level ${r.mid.toFixed(2)}`).join('\n'));
console.log(`top-share steps: mean ${mean.toFixed(2)} dB, largest ${mx.toFixed(2)} (${(mx / mean).toFixed(2)} x the mean; rule: under 2)`);
fs.writeFileSync(`${dir}/axis.json`, JSON.stringify(rows));
