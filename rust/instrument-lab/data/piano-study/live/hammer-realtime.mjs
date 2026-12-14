// LIVE.md pass 7, item 7: could the voice run the hammer meeting the string
// itself, in real time, only while they touch? Against the converged
// result (0.05 us, all modes), each partial's level error at audio-rate
// steps (48 kHz x4, x8, x16), with the explicit coupling and with the felt
// solved implicitly (hammer-sim.mjs `implicit`), for fewer modes, and the
// time it takes here (JS; the Rust estimate is in LIVE.md).
// Hammer: Stulov's measured set without the rate term (the recordings
// reject it, pass 7). usage: node hammer-realtime.mjs
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
import { keyOf } from './hammer-data.mjs';
import { stulovOf, unpackS } from './hammer-fit.mjs';
const db = x => 20 * Math.log10(x + 1e-300);
for (const midi of [33, 57, 84]) {
  const key = keyOf(midi), np = key.partials.length;
  const th = unpackS(stulovOf(midi), midi);
  const full = Math.min(160, Math.ceil(np * 1.6) + 10);
  const s = stringOf(key, full), u = unisonOf(midi, s.f0);
  const run = (N, dt, v0, implicit) => simulate({ f: s.f.slice(0, N), t60: s.t60.slice(0, N), Ms: u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, v0, dt, implicit, keepForce: false, account: false });
  console.log(`key ${midi}: ${np} partials in the tables (${s.f[np - 1].toFixed(0)} Hz); Stulov hammer m ${(th.m * 1e3).toFixed(2)} g p ${th.p.toFixed(2)}`);
  for (const v0 of [0.5, 4]) {
    const ref = run(full, 5e-8, v0, false);
    const err = r => { let mx = 0, ss = 0, wsum = 0; const e0 = Math.max(...ref.amp.slice(0, np)); for (let i = 0; i < np; i++) { const e = db(r.amp[i]) - db(ref.amp[i]); const w = (ref.amp[i] / e0) ** 2; if (ref.amp[i] / e0 > 1e-3) mx = Math.max(mx, Math.abs(e)); ss += w * e * e; wsum += w; } return `max ${mx.toFixed(2)} dB (partials within 60 dB), energy-weighted rms ${Math.sqrt(ss / wsum).toFixed(3)}`; };
    const tc = ((ref.contacts[ref.contacts.length - 1][1] - ref.contacts[0][0]) * 1e3).toFixed(2);
    console.log(`  v ${v0} m/s, contact ${tc} ms`);
    for (const os of [4, 8, 16]) {
      const dt = 1 / (48000 * os);
      for (const implicit of [false, true]) {
        const t0 = process.hrtime.bigint(); const r = run(full, dt, v0, implicit); const ms = Number(process.hrtime.bigint() - t0) / 1e6;
        console.log(`    48k x${os} ${implicit ? 'implicit' : 'explicit'}: ${err(r)}; ${(ms / Number(tc)).toFixed(3)} ms CPU (JS) per ms of contact`);
      }
    }
    for (const N of [np, Math.ceil(np * 1.25), Math.ceil(np * 1.6)]) { if (N > full) continue; const r = run(N, 1 / (48000 * 8), v0, true); console.log(`    ${N} modes (x8 implicit): ${err(r)}`); }
  }
}
