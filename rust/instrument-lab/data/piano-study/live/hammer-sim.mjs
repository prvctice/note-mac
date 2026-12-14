// LIVE.md pass 6, step 1: the hammer meeting the string, simulated.
//
// A stiff, lossy string pinned at both ends, in modal form: mode n has the
// key's own partial frequency f_n (fitted, inharmonicity included), its
// decay, and the pinned stiff string's shape phi_n(x) = sin(n pi x / L)
// (exact for a simply supported stiff string). Modal mass M_s / 2, where
// M_s is the struck unison's total mass (every string under the hammer).
// The hammer, mass m, meets it at x0 through Stulov's hysteretic felt:
//   F(t) = Q0 [ d^p(t) - (eps / tau0) int_0^t d^p(s) exp(-(t - s) / tau0) ds ]
// (o.alpha given: the slow-loading limit F = K [d^p + alpha d(d^p)/dt]
// instead, alpha = eps tau0 / (1 - eps): pass 7) with d the felt's compression (hammer position minus the string's at the
// contact, never negative) and F >= 0 (felt cannot pull). Q0 = K / (1 - eps):
// K is the slow (static) stiffness; for a contact much longer than tau0 the
// law is K d^p plus a loss term eps tau0 Q0 d(d^p)/dt (Hunt and Crossley's
// form). The contact can be a patch `width` (share of L) wide: the force and
// the compression are then averaged over it (phi_n times a sinc).
//
// Integration: every mode is advanced exactly over a step for the force held
// over it (zero-order hold: the damped oscillator around its shifted
// equilibrium), the hammer the same way. The coupling is explicit, so the
// step must be short against the felt's own contact frequency; `dt` is
// checked for convergence by the caller (verify()). It runs until the hammer
// can never meet the string again (it is further back than the string's
// largest possible excursion at the contact), allowing any number of
// contacts.
//
// Output: each mode's complex amplitude after the hammer has gone, carried
// back to t = 0 (so it is the free motion's amplitude and phase as if it had
// started at the strike), the force history, the contacts and an energy
// account: the hammer's kinetic energy in = its kinetic energy out + the
// string's energy + the felt's loss + the string's own loss.
//
// The string may already be moving (a restrike): `q0`, `qd0` are the modes'
// displacements and velocities at the instant the hammer arrives (the
// hammer arrives when the gap closes; with a moving string that is found by
// the integration).

export function simulate(o) {
  const N = o.f.length, x0 = o.x0, Ms = o.Ms, m = o.mH, p = o.p;
  const eps = o.eps ?? 0, tau0 = o.tau0 ?? 1e-6, Q0 = o.K / (1 - eps);
  const dt = o.dt ?? 2e-7, tmax = o.tmax ?? 0.04, width = o.width ?? 0;
  const mm = Ms / 2;
  // shapes at the contact (patch-averaged)
  const phi = new Float64Array(N);
  for (let n = 1; n <= N; n++) {
    const a = n * Math.PI * width / 2;
    phi[n - 1] = Math.sin(n * Math.PI * x0) * (a > 1e-9 ? Math.sin(a) / a : 1);
  }
  // exact damped-oscillator step coefficients
  const w = new Float64Array(N), sg = new Float64Array(N);
  const c11 = new Float64Array(N), c12 = new Float64Array(N), c21 = new Float64Array(N), c22 = new Float64Array(N);
  for (let i = 0; i < N; i++) {
    const s = o.t60 ? 3 * Math.LN10 / o.t60[i] : 0;
    const w0 = 2 * Math.PI * o.f[i], wd = Math.sqrt(Math.max(w0 * w0 - s * s, 1e-9));
    w[i] = w0; sg[i] = s;
    const e = Math.exp(-s * dt), c = Math.cos(wd * dt), sn = Math.sin(wd * dt);
    // x(t) = e^{-st}[x0 (c + s/wd sn) + v0/wd sn]; v(t) = e^{-st}[v0 (c - s/wd sn) - x0 w0^2/wd sn]
    c11[i] = e * (c + s / wd * sn); c12[i] = e * sn / wd;
    c21[i] = -e * w0 * w0 / wd * sn; c22[i] = e * (c - s / wd * sn);
  }
  const q = new Float64Array(N), qd = new Float64Array(N);
  if (o.q0) for (let i = 0; i < N; i++) { q[i] = o.q0[i]; qd[i] = o.qd0[i]; }
  const yAt = () => { let y = 0; for (let i = 0; i < N; i++) y += q[i] * phi[i]; return y; };
  const ydAt = () => { let y = 0; for (let i = 0; i < N; i++) y += qd[i] * phi[i]; return y; };
  // the hammer starts just touching the string where it is
  let xi = o.xiStart ?? yAt(), v = o.v0;
  const ed = Math.exp(-dt / tau0);
  let I = 0, t = 0, k = 0, stripPrev = 0, stripUs = 0, stripMax = 0;
  const keepF = o.keepForce !== false, account = o.account !== false, slow = o.alpha !== undefined;
  const F = keepF ? [] : null;
  let inContact = false; const contacts = [];
  let wIn = 0, wFelt = 0, wDamp = 0; // energy into the string, felt loss, string loss
  const E0h = 0.5 * m * v * v;
  const Es0 = strEnergy();
  function strEnergy() { let e = 0; for (let i = 0; i < N; i++) e += 0.5 * mm * (qd[i] * qd[i] + w[i] * w[i] * q[i] * q[i]); return e; }
  let lastContactEnd = 0;
  for (; t < tmax; k++, t += dt) {
    const y = yAt(), d = xi - y;
    const g = d > 0 ? Math.pow(d, p) : 0;
    let f;
    if (o.strip && d > 0) {
      // pass 10: a felt strip in series with the hammer's felt (the felt
      // side of a practice piano). The strip's compression us (0..0.95 of
      // its thickness) is found each step so the hammer felt's force equals
      // the strip's: K (d - us)^p = A E [(us/th)^q + alpha d/dt (us/th)^q]
      // (the strip's own rate term from its hereditary law's slow limit).
      // With S.hyst = r > 1 (pass 10, B: rate-independent hysteresis, the
      // fibres' dry friction, Masoudi and McPhee 2016) the strip unloads on
      // a steeper branch from the deepest strain reached this contact,
      // eMax^q (e / eMax)^(q r): a loop that loses 1 - (q + 1) / (q r + 1)
      // of the work at any speed; reloading below eMax follows it back.
      const S = o.strip, th = S.d, cap = Math.min(d, 0.95 * th);
      const r = S.hyst ?? 1;
      const law = e => (r > 1 && e < stripMax ? Math.pow(stripMax, S.q) * Math.pow(e / stripMax, S.q * r) : Math.pow(e, S.q));
      const fs = us => { const eq = law(us / th); return S.A * S.E * (eq + (S.alpha ?? 0) * (eq - stripPrev) / dt); };
      let lo = 0, hi = cap;
      for (let it = 0; it < 50; it++) { const mid = 0.5 * (lo + hi); if (o.K * Math.pow(d - mid, p) > fs(mid)) lo = mid; else hi = mid; }
      const us = 0.5 * (lo + hi); f = Math.max(0, o.K * Math.pow(d - us, p)); stripPrev = law(us / th); stripUs = us; stripMax = Math.max(stripMax, us / th);
    } else if (o.strip) { f = 0; stripPrev = 0; stripUs = 0; stripMax = 0; }
    else if (o.implicit) {
      // pass 7: the felt solved at the step's END (backward in the force):
      // the compression after the step is the free one minus f times the
      // contact's compliance over the step (the modes' zero-order-hold
      // response at the contact plus the hammer's), and f = K d_end^p.
      // Newton on f; then the step is taken with that f. (alpha ignored.)
      let yf = 0, cy = 0;
      for (let i = 0; i < N; i++) { yf += (c11[i] * q[i] + c12[i] * qd[i]) * phi[i]; cy += phi[i] * phi[i] * (1 - c11[i]) / (mm * w[i] * w[i]); }
      const A = cy + 0.5 * dt * dt / m, dfree = xi + v * dt - yf;
      f = 0;
      if (dfree > 0) {
        let x = Math.min(o.K * dfree ** p, dfree / A);
        for (let it = 0; it < 30; it++) { const dn = dfree - x * A; if (dn <= 0) { x *= 0.5; continue; } const gx = x - o.K * dn ** p, gp = 1 + o.K * p * dn ** (p - 1) * A; const nx = x - gx / gp; if (Math.abs(nx - x) <= 1e-12 * Math.max(1, x)) { x = nx; break; } x = nx > 0 ? nx : 0.5 * x; }
        f = x;
      }
    } else if (slow) {
      // Stulov's slow-loading limit (tau0 much shorter than the contact):
      // F = K [d^p + alpha d(d^p)/dt], alpha = eps tau0 / (1 - eps)
      const dd = v - ydAt();
      f = d > 0 ? o.K * (g + o.alpha * p * Math.pow(d, p - 1) * dd) : 0;
    } else {
      // memory integral over the step (g held)
      I = I * ed + g * tau0 * (1 - ed);
      f = Q0 * (g - eps / tau0 * I);
    }
    if (!(f > 0)) f = 0;
    if (keepF) F.push(f);
    if (f > 0 && !inContact) { inContact = true; contacts.push([t, t]); }
    if (f === 0 && inContact) { inContact = false; contacts[contacts.length - 1][1] = t; lastContactEnd = t; }
    // power bookkeeping (midpoint-free: rectangle rule, refined by dt)
    if (account) {
      const ydot = ydAt();
      wIn += f * ydot * dt; wFelt += f * (v - ydot) * dt;
      if (o.t60) for (let i = 0; i < N; i++) wDamp += 2 * sg[i] * mm * qd[i] * qd[i] * dt;
    }
    // modes: exact around the shifted equilibrium
    for (let i = 0; i < N; i++) {
      const qe = f * phi[i] / (mm * w[i] * w[i]);
      const u = q[i] - qe, ud = qd[i];
      q[i] = c11[i] * u + c12[i] * ud + qe; qd[i] = c21[i] * u + c22[i] * ud;
    }
    xi += v * dt - 0.5 * f / m * dt * dt; v -= f / m * dt;
    if (!inContact && t > 0 && contacts.length) {
      // can it ever meet again? the string's largest excursion at the contact
      if (v < 0) {
        let bound = 0; for (let i = 0; i < N; i++) bound += Math.hypot(q[i], qd[i] / w[i]) * Math.abs(phi[i]);
        if (xi < -bound - 1e-12) break;
      }
    }
  }
  if (inContact) contacts[contacts.length - 1][1] = t;
  // free amplitudes carried back to t = 0: q(t) = Re(c e^{(i w - s) t})
  const re = new Float64Array(N), im = new Float64Array(N);
  for (let i = 0; i < N; i++) {
    const wd = Math.sqrt(Math.max(w[i] * w[i] - sg[i] * sg[i], 1e-9));
    // at time t: q = A, qd = -s A + ... ; complex amplitude z with q = Re z, qd = Re((i wd - s) z)
    const A = q[i], Bq = (qd[i] + sg[i] * q[i]) / wd; // q = Re(z), Im part: z = A - i Bq  (q = A cos + Bq sin)
    const back = Math.exp(sg[i] * t), ph = -wd * t;
    const zr = A * back, zi = -Bq * back;
    re[i] = zr * Math.cos(ph) - zi * Math.sin(ph); im[i] = zr * Math.sin(ph) + zi * Math.cos(ph);
  }
  const Es = strEnergy();
  return {
    re, im, amp: Array.from(re, (r, i) => Math.hypot(r, im[i])), F, dt, contacts, t,
    energy: { hammerIn: E0h, hammerOut: 0.5 * m * v * v, stringStart: Es0, string: Es, felt: wFelt, damp: wDamp, intoString: wIn },
    vOut: v,
  };
}

// The string's own data for a key: partial frequencies and T60s from the
// tables (the first `N` partials; above the table's last one the
// stiff-string law from the key's own fitted B).
export function stringOf(key, N) {
  const ps = key.partials; const f1 = ps[0][0];
  // B from the last two table partials
  const n2 = ps.length, fn = ps[n2 - 1][0];
  const r = (fn / (n2 * f1)) ** 2; // (1 + B n^2)/(1 + B)
  const B = Math.max(0, (r - 1) / (n2 * n2 - r));
  const f0 = f1 / Math.sqrt(1 + B);
  const f = [], t60 = [];
  for (let n = 1; n <= N; n++) {
    if (n <= ps.length) { f.push(ps[n - 1][0]); t60.push(Math.max(0.05, ps[n - 1][3][1])); }
    else { f.push(n * f0 * Math.sqrt(1 + B * n * n)); t60.push(Math.max(0.05, ps[ps.length - 1][3][1] * (ps.length / n))); }
  }
  return { f, t60, f0, B };
}

// The struck unison's physical prior (a 2 m grand; literature scale values,
// not fitted): speaking length, strings per unison, per-string tension.
// Only the unison's total mass M_s = strings * T / (4 L f0^2) enters the
// interaction (with x0 as a share of L the round trip to the agraffe is
// (x0/L) / f0 whatever L is).
export function unisonOf(midi, f0) {
  const strings = midi <= 28 ? 1 : midi <= 44 ? 2 : 3;
  // treble: 5.25 cm at C8 growing 2^(0.93) per octave; the bass is held by
  // the case (wound strings) to at most 1.45 m.
  const L = Math.min(1.45, 0.0525 * 2 ** (0.93 * (108 - midi) / 12));
  const T = midi <= 44 ? 1100 : 780; // N per string; wound bass strings run higher
  return { strings, L, T, Ms: strings * T / (4 * L * f0 * f0) };
}
