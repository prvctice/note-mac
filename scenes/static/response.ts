import type {SceneRegistryNote} from '../../src/core/scene-registry.js';
import {hash32} from '../gl/random.js';

// The eight original phosphor colors still trade places in pairs.
const INK = [
  [.33,.245,.081], [.264,.55,.59], [.29,.541,.267], [.784,.708,.753],
  [1,.185,.745], [1,.042,.04], [1,.464,.975], [.43,.098,.83]
];
const PAIRS = [[1,4],[2,5],[3,6],[0,7],[2,4],[1,6],[0,3],[5,7]];

// Eight inks per key, from C to B. Each set uses a dark ground,
// several colored midtones and one or two hot phosphors. Last two
// colors set the low and high thresholds of the video keyer.
const PALETTES = [
  // C — smoked gold, olive, walnut
  '452508 a67916 446313 eac04e 151f07 84411d 768423 301607 b5981a ffe5a4',
  // C sharp — burnt sienna, chalk, black
  '2c1007 a33810 e19641 572207 a06826 1a100b e8c892 722d0f b35015 fcd384',
  // D — malachite, bracken, old gold
  '071d12 128747 254a1a 98bb36 083022 34752d c79d3c 122b12 359a34 dcf8ac',
  // E flat — deep sea green, oxidized copper
  '176357 112e23 0fa595 947532 041e1b 568b66 abdfaf 273f22 219879 edc467',
  // E — Prussian blue, cobalt, cool silver
  '08133d 1a3ba0 12365c 3785db 040d29 135478 b6cbd6 111950 224bb8 8fd8f0',
  // F — lacquer red, charcoal and ember
  '430908 eb210b 7c0d05 f56824 200606 a31a09 e7ae66 4b0905 e62009 ffba59',
  // F sharp — petrol, brass, ink
  '082739 166680 aa842a 288a9c 161c17 093955 e5c078 144044 117092 eab74b',
  // G — tarnished brass, green-black, ochre
  '305213 a47b20 254310 d8af3a 081b0b 484a13 7a9927 532c10 b58513 ffdb6c',
  // A flat — ultramarine and burnt orange
  '151052 202488 962409 e97823 081333 344cb8 e7bd74 151242 262bb0 ff8221',
  // A — iron oxide, madder, honey
  '281008 a61509 701a0a de420d 390706 963913 efab48 180c09 c4370a f8ca61',
  // B flat — lichen, moss, parchment
  '1e2611 737e21 283b10 b3af47 22180a 397138 d6c084 2a3716 82922c fce894',
  // B — aubergine, indigo, candlelight
  '1f0c39 59359b 210d5a 7851c0 160918 361130 e6b15e 321444 68289e f9c159'
].map(row => row.split(' ').flatMap(hex =>
  [0,2,4].map(i => parseInt(hex.slice(i, i + 2), 16) / 255)));

export const MAX_NOTES = 16;
const unit = (v: number) => Number.isFinite(v) ? Math.max(0, Math.min(1, v)) : 0;

interface Pulse {
  midi: number; x: number; y: number; velocity: number; start: number; end: number;
  dx: number; dy: number; turn: number;
}

// Each onset pushes a different patch of the cloud. The strike is short,
// but the current continues to carry the particles under sustained notes.
export class StaticResponse {
  private strokes: Pulse[] = [];
  private serial = 0;
  // Make a single, eased move on the first sound. Neither a loud
  // attack nor silence can restart it while this scene is on screen.
  private startedAt = Infinity;
  get push() {
    const u = unit((this.time - this.startedAt) / 4.8);
    return .05 * unit(u * u * u * (10 + u * (-15 + 6 * u)));
  }
  private impulse = 0;
  private kick = 0;
  private bed = 0;
  get impact() { return Math.min(1, this.kick); }
  readonly jets = new Float32Array(MAX_NOTES * 4);
  readonly field = new Float32Array(MAX_NOTES * 4);
  time = 0;
  light = 0;
  count = 0;
  // Travel is cumulative so a phrase leaves a different mix behind.
  scan = 0;
  private slip = 0;
  // Color and exposure settle more slowly than the initial impulse.
  charge = 0;
  tuning = 0;
  palette = -1;
  // The broad movement follows elapsed time, including in film exports.
  readonly grain = new Float32Array(4);
  overload = 0;
  private average = 0;
  private strike = 0;
  private upper = -1;
  private pass = 0;
  private lastChange = 0;
  private lastKey = -Infinity;
  private restAt = 4.9;
  readonly highlight = new Float32Array(INK[7].map(x => .94 - .89 * x));
  readonly bands = new Float32Array(INK.flat());
  private order = INK.map((_, i) => i);
  private lastSwap = -1;
  // Each attack favors a different kind of breakup in the signal.
  // An attack group (including a whole chord) shares one impulse.
  readonly reactions = new Float32Array(4);
  readonly bias = new Float32Array(INK[7]);
  readonly drive = new Float32Array(4);
  // The first four quiet seconds retain the original opening. Once the
  // current builds, transport continues between notes and in silence.
  readonly sources = new Float32Array(8 * 4);
  private age = 0;
  // Work through every arrangement before drawing another set. Keep
  // the opening and the first transition repeatable for film export.
  private orderOfForms = [0,1,2,3,4,5,6,7];
  private turn = 0;
  private changeAt = 16;
  private finishAt = 21;
  readonly form = new Float32Array([0,1,0,0]);

  private advanceForm() {
    const n = this.orderOfForms.length;
    if (this.age >= this.finishAt) {
      this.form[0] = this.form[1];
      const next = ++this.turn % n;
      const forms = this.orderOfForms;
      if (next === n - 1) {
        const recent = forms.slice(-3);
        for (let i = n - 1; i > 0; i--) {
          const j = hash32(this.turn * 277 + i * 19) % (i + 1);
          [forms[i], forms[j]] = [forms[j], forms[i]];
        }
        // Three intervening arrangements even at the join.
        for (let i = 0; i < 3; i++) {
          if (!recent.includes(forms[i])) continue;
          const j = forms.findIndex((f,k) => k >= 3 && !recent.includes(f));
          [forms[i], forms[j]] = [forms[j], forms[i]];
        }
      }
      this.form[1] = forms[(next + 1) % n];
      const seed = hash32(311 * this.turn);
      this.changeAt = this.finishAt + 3.8 + (seed & 255) * .009;
      this.finishAt = this.changeAt + 4.1 + ((seed >>> 8) & 255) * .008;
    }
    const u = unit((this.age - this.changeAt) / (this.finishAt - this.changeAt));
    this.form[2] = u * u * (3 - 2 * u);
    this.form[3] = .5 + .32 * Math.sin(this.age * .137) + .18 * Math.sin(this.age * .327);
  }

  drift = 0;
  private peak = 0;
  bleed = 0;
  private attack = -1;
  private lastAttack = -Infinity;
  private used = 0;
  private strikes = 0;
  private pitch = 60;
  private pending = false;
  bloom = 0;
  private lastStrike = -Infinity;
  private flare = 0;

  clear() {
    this.startedAt = Infinity;
    this.lastKey = -Infinity;
    this.restAt = this.time + 4.9;
    this.palette = this.upper = -1;
    this.overload = this.average = this.strike = 0;
    this.grain.fill(0);
    this.orderOfForms = [0,1,2,3,4,5,6,7];
    this.turn = 0;
    this.changeAt = 16;
    this.finishAt = 21;
    this.form.set([0,1,0,0]);
    this.lastChange = this.time;
    this.bias.set(INK[7]);
    this.highlight.set(INK[7].map(x => .94 - .89 * x));
    this.bands.set(INK.flat());
    this.order = INK.map((_, i) => i);
    this.lastSwap = Math.floor(this.tuning);
    this.lastStrike = this.lastAttack = -Infinity;
    this.pending = false;
    this.reactions.fill(0);
    this.drive.fill(0);
    this.slip = this.kick = this.bed = 0;
    this.age = this.drift = 0;
    this.peak = this.bleed = this.charge = this.bloom = this.flare = 0;
    this.strokes.length = this.count = this.impulse = this.light = 0;
  }

  on(note: SceneRegistryNote) {
    const midi = note.midi, velocity = unit(note.vel);
    if (!Number.isFinite(midi) || !velocity) return;
    const hit = note.continuous || !Number.isInteger(midi);
    // A fresh attack after silence flares up. Fast runs share one glow.
    if (this.time - this.lastStrike > 1.8 && !this.strokes.length) this.flare = hit ? .4 : 1;
    this.lastStrike = this.time;
    this.pitch = midi;
    this.pending = true;
    this.slip = Math.min(.19, this.slip + velocity * (hit ? .009 : .024));
    if (!hit) this.off(midi);
    if (this.strokes.length === MAX_NOTES) {
      const expired = this.strokes.findIndex(s => s.end <= this.time);
      this.strokes.splice(Math.max(0, expired), 1);
    }
    const seed = hash32(++this.serial * 97 + Math.round(midi * 13));
    const azimuth = (seed >>> 11) * (2 * Math.PI / 2097152);
    this.strokes.push({
      dx: Math.cos(azimuth), dy: Math.sin(azimuth), turn: (seed & 1024) ? -1 : 1,
      midi, velocity, start: this.time, end: hit ? this.time + .085 : Infinity,
      x: note.positioned && note.x != null ? unit(note.x) : .06 + .88 * unit((midi - 36) / 54),
      y: note.positioned && note.y != null ? unit(note.y) : .16 + .68 * (seed & 1023) / 1023
    });
    // Give even a single key a full attack without accumulating pedal
    // pressure across a run. Meter-only input has its own transient.
    // Retain playing dynamics in film mode, which has no output meter.
    const hitPower = velocity * velocity * (hit ? .42 : 1);
    this.strike = Math.min(1, Math.hypot(this.strike, hitPower));
    this.peak = Math.max(this.peak, Math.sqrt(velocity) * (hit ? .95 : 1.28));
    this.kick = Math.min(1.6, this.kick + (.12 + .69 * velocity) * (hit ? .61 : 1));
    this.impulse = Math.min(2, this.impulse + velocity * (hit ? .27 : .5));
  }

  off(midi: number) {
    for (const s of this.strokes) if (s.midi === midi) s.end = Math.min(s.end, this.time);
  }

  // Outer voices select two inks. Neither is connected to the grain.
  private conduct(dt: number, transient: number) {
    let low = Infinity, high = -Infinity, voices = 0;
    for (const s of this.strokes) {
      if (s.end <= this.time) continue;
      low = Math.min(low, s.midi);
      high = Math.max(high, s.midi);
      voices++;
    }
    const active = voices > 0 || this.pending;
    if (active) {
      this.lastKey = this.time;
      this.lastChange = this.time;
      this.restAt = this.time + 5.5;
      if (!voices) low = high = this.pitch;
      const span = Math.round(high - low);
      this.palette = ((Math.round(low) % 12) + 12) % 12;
      this.upper = span > 0 ? ((Math.round(high) % 12) + 12) % 12 : -1;
    } else if (this.time >= this.restAt ||
               (transient > .12 && this.time - this.lastKey > 1.6 && this.time - this.lastChange > 1.2)) {
      // With no keys, follow the audio transients, or let an unattended
      // receiver find a new image slowly. Never retune over a held note.
      const seed = hash32(++this.pass * 241 + Math.round(97 * this.tuning));
      let next = this.palette < 0 ? 0 : (seed >>> 12) % 12;
      if (next === this.palette) next = (next + 5) % 12;
      this.palette = next;
      this.upper = (next + 3 + ((seed >>> 5) & 7)) % 12;
      this.restAt = this.time + 5 + (seed >>> 28) * .19;
      this.lastChange = this.time;
    }
    if (this.palette < 0) return;
    const inks = PALETTES[this.palette];
    const played = this.time - this.lastKey < 1.5;
    const k = -Math.expm1(-dt / (played ? .061 : .59));
    // Borrow a bright and a shadow ink from the melody. Put them
    // through the same transport and exposure as the bass pigment.
    const upper = PALETTES[this.upper];
    for (let i = 0; i < 24; i++) {
      let target = inks[i];
      if (upper) {
        const channel = i % 3;
        if (i >= 18 && i < 21) target = .09 * target + .91 * upper[9+channel];
        if (i >= 6 && i < 9) target = .24 * target + .52 * upper[3+channel];
      }
      this.bands[i] += (target - this.bands[i]) * k;
    }
    for (let i = 0; i < 3; i++) {
      this.bias[i] += (inks[24+i] - this.bias[i]) * k;
      this.highlight[i] += (inks[27+i] - this.highlight[i]) * k;
    }
  }

  private retune() {
    if (this.palette >= 0) return;
    const n = Math.floor(this.tuning);
    if (this.lastSwap === n) return;
    this.lastSwap = n;
    if (!n) return;
    const [a,b] = PAIRS[(n - 1) % PAIRS.length];
    [this.order[a],this.order[b]] = [this.order[b],this.order[a]];
    this.bands.set(INK[this.order[a]], a * 3);
    this.bands.set(INK[this.order[b]], b * 3);
  }

  private trigger(dt: number, transient: number) {
    if ((this.pending || transient > .085) && this.time - this.lastAttack > .27) {
      const random = hash32(++this.strikes * 137 + Math.round(this.pitch * 17));
      if (this.used === 15) this.used = 0;
      let next = this.attack === -1 ? 0 : random & 3;
      while (next === this.attack || (this.used & (1 << next))) next = (next + 1) % 4;
      this.attack = next;
      this.used |= 1 << next;
      this.lastAttack = this.time;
    }
    this.pending = false;
    for (let i = 0; i < 4; i++) {
      const target = i === this.attack ? this.impact : 0;
      const time = target > this.reactions[i] ? .049 : i === 3 ? .48 : i === 0 ? .34 : .29;
      this.reactions[i] += (target - this.reactions[i]) * -Math.expm1(-dt / time);
    }
  }

  // The keyer and the feedback keep finding shapes in the live current,
  // even in silence. Tuning also advances with the player's phrasing.
  // Only the electrical mix changes here. No simulated notes or motion
  // of the camera, and no crossfade between rendered pictures.
  private develop(dt: number, meter: number, power: number) {
    const held = 1 - Math.exp(-1.15 * power - 1.8 * meter);
    this.peak *= Math.exp(-dt / .31);
    const demand = unit(Math.max(this.peak, .19 * this.charge + .96 * this.impact + .22 * meter) + .13 * held);
    this.bleed += (demand - this.bleed) * -Math.expm1(-dt / (demand > this.bleed ? .046 : .15));
    this.age += dt;
    this.advanceForm();
    const warm = unit((this.age - 4) / 2.3);
    const idle = .43 * warm * warm * (3 - 2 * warm);
    const stir = unit(idle + .94 * demand + .31 * this.bleed);
    this.drift += (stir - this.drift) * -Math.expm1(-dt / (stir > this.drift ? .058 : 1.18));
    // Two deposits of each color start on opposite sides of the field.
    // The ordering stays broadly left to right while the two rows overlap.
    for (let i = 0; i < 8; i++) {
      const x = (i + .5) / 8;
      const a = i * 2.39 + this.age * .249;
      const c = i * 3.97 - this.age * .205;
      this.sources[4 * i] = x + .117 * Math.cos(a);
      this.sources[4 * i + 1] = .24 + .185 * Math.sin(c + .4);
      this.sources[4 * i + 2] = x + .13 * Math.sin(c);
      this.sources[4 * i + 3] = .75 + .17 * Math.cos(a + 1.7);
    }
    const b = this.bleed;
    const form = 1 - b * b * (2.1 - 1.1 * b);
    const t = this.time, phase = this.tuning;
    const key = unit(.48 + .48 * Math.cos(1.09 * t + .44 * phase) + .21 * Math.sin(2.2 * t - .28 * phase));
    const heat = .5 + .5 * Math.sin(t * 1.64 - .39 * phase - .88);
    const echo = .5 + .5 * Math.sin(.91 * t + .19 * phase + .62);
    const smoke = .5 + .5 * Math.sin(.79 * t + .18 * phase + 2.62);
    const [flare, snow, , trail] = this.reactions;
    this.drive[0] = form * (.022 + (.47 + .31 * smoke) * heat * (1 - key)) + b * (.02 + .125 * flare);
    this.drive[1] = form * (.045 + .075 * echo + .17 * (1 - smoke) * (1 - key)) + b * (.16 + .42 * snow + .065 * trail);
    this.drive[2] = form * (.085 + .73 * key);
    this.drive[3] = form * (.035 + (.17 + .59 * echo) * (1 - key) * (1 - heat) * (.73 + .27 * smoke)) + b * .09 * trail;
    // Vary the density and contrast of the ink deposits continuously.
    // The phrase can stress the signal without cueing a new composition.
    const a = this.age, intro = unit((a - 1.45) / 3.75);
    this.grain[0] = a;
    this.grain[1] = intro * intro * (3 - 2 * intro);
    this.grain[2] = .48 + .33 * Math.sin(.216 * a - 1.05) + .16 * Math.sin(.503 * a);
    // Linger near full focus without moving the peaks or lifting the troughs.
    const focus = .5 + .5 * Math.cos(.66 * (a - 15) + .22 * Math.sin(.29 * a));
    this.grain[3] = focus + .24 * focus * (1 - focus);
    this.drive[0] *= 1 - .35 * this.grain[1];
    this.drive[2] *= 1 - .65 * this.grain[1];
    this.drive[3] *= 1 - .38 * this.grain[1];

    // Fast diode / slower level reference. A loud chord outruns the
    // gain control, a held chord gradually becomes intelligible again.
    const signal = Math.max(meter, this.strike, .13 * held);
    this.average += (signal - this.average) * -Math.expm1(-dt / (signal > this.average ? .52 : 1.36));
    const crest = Math.max(0, signal - this.average);
    const target = unit(.44 * signal * signal + .86 * crest + .37 * this.strike);
    this.overload += (target - this.overload) * -Math.expm1(-dt / (target > this.overload ? .038 : .21));
    this.strike *= Math.exp(-dt / .21);
  }

  step(seconds: number, level: number) {
    const dt = Math.min(.1, unit(seconds));
    this.time += dt;
    // Audio-only material can excite the whole field on rising edges.
    const meter = unit(level);
    if (this.pending || meter > .035) this.startedAt = Math.min(this.startedAt, this.time - dt);
    const transient = Math.max(0, meter - this.bed - .035);
    this.bed += (meter - this.bed) * -Math.expm1(-dt / (meter > this.bed ? .058 : .23));
    this.kick = Math.max(this.kick * Math.exp(-dt / .14), transient * 1.45);
    const travel = this.slip * -Math.expm1(-dt / .24);
    this.scan += dt * (.063 + .029 * unit(level)) + travel;
    this.slip -= travel;
    this.conduct(dt, transient);
    this.trigger(dt, transient);
    const drive = unit(this.kick);
    this.charge += (drive - this.charge) * -Math.expm1(-dt / (drive > this.charge ? .028 : .34));
    this.tuning += dt * (.52 + .23 * meter + .64 * this.charge) + 3.7 * travel;
    this.retune();
    this.count = 0;
    let power = 0;
    for (const s of this.strokes) {
      const age = this.time - s.start;
      const fall = unit((this.time - s.end) / .47);
      if (fall >= 1) continue;
      const attack = .36 + .64 * (1 - Math.exp(-age / .042));
      const strength = attack * (1 - fall) ** 2;
      const i = this.count * 4;
      this.field[i] = s.x;
      this.field[i + 1] = s.y;
      this.field[i + 2] = (.46 + .88 * s.velocity) * strength;
      this.field[i + 3] = .105 + .123 * s.velocity;
      this.jets[i] = s.dx;
      this.jets[i + 1] = s.dy;
      this.jets[i + 2] = s.turn;
      this.jets[i + 3] = (.26 + .96 * s.velocity) * Math.exp(-age / .115);
      power += strength * s.velocity;
      this.strokes[this.count++] = s;
    }
    this.strokes.length = this.count;
    this.develop(dt, meter, power);
    this.flare *= Math.exp(-dt / .84);
    this.bloom += (this.flare - this.bloom) * -Math.expm1(-dt / .19);
    this.impulse *= Math.exp(-dt / .34);
    const exposure = 1 - Math.exp(-(.47 * power + .86 * this.impulse + 1.25 * unit(level)));
    this.light += (exposure - this.light) * -Math.expm1(-dt / (exposure > this.light ? .055 : .62));
  }
}
