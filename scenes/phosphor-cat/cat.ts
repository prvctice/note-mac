/* How the cat behaves. Nothing here knows about drawing: it hears notes and decides where to look, how wide the pupils
   go, what each ear does, when to blink and when to fall asleep. Sizes are in units, one being the distance between the
   eyes. The glass stands a little in front of the nose, and notes land on it. */
type Point = [number, number, number];
interface Blink { t: number; down: number; rest: number; up: number }
/** Everything the picture needs to know about the cat at one moment. */
export interface Pose {
  yaw: number; pitch: number; roll: number; shift: Point;
  /** Each eye: how far its lids are open, and where it points (left x y, right x y). */
  open: number[]; gaze: number[]; pupil: number;
  ears: number[]; sniff: number; jaw: number; fan: number;
  /** Ten whiskers of six points: x y on the glass, and how solid. */
  whiskers: Float32Array;
}

const TAU = Math.PI * 2;
export const clamp = (v: number, a = 0, b = 1): number => v < a ? a : v > b ? b : v;
export const ease = (from: number, to: number, dt: number, tau: number): number => to + (from - to) * Math.exp(-dt / tau);
const smooth = (a: number, b: number, v: number): number => { v = clamp((v - a) / (b - a)); return v * v * (3 - 2 * v); };
const NECK: Point = [0, -.25, -1.15], EYES: Point[] = [[-.515, 0, -.3], [.515, 0, -.3]];
const CAMERA = 5.6, GLASS = 2.3, SEED = 7;
/* Three quarters, tipped a little. */
const REST = {yaw: .21, pitch: .05, roll: -.05}, YOU: Point = [0, -.05, CAMERA];

class Spring {
  v = 0;
  private readonly w: number;
  constructor(hz: number, private readonly d: number, public x = 0) { this.w = TAU * hz; }
  step(dt: number, target: number): number {
    for (let i = 0; i < 2; i++) { this.v += (this.w * this.w * (target - this.x) - 2 * this.d * this.w * this.v) * dt / 2; this.x += this.v * dt / 2; }
    return this.x;
  }
}

/** The cat as it first wakes. The same start plays the same way every time, so a film matches what was seen. */
const awake = () => ({
  seed: SEED, time: 0, quiet: 0, alert: .25, calm: 0, sleep: 0, fright: 0,
  held: new Map<number, {at: Point; vel: number; since: number}>(),
  look: [...YOU] as Point, from: [...YOU] as Point, to: [...YOU] as Point, jump: 1, jumpFor: .06,
  pending: null as {at: Point; wait: number} | null, glance: 3.5,
  yaw: new Spring(.75, .95, REST.yaw), pitch: new Spring(.8, .95, REST.pitch), roll: new Spring(.5, 1, REST.roll),
  pupil: .42, lids: 1, blink: null as Blink | null, nextBlink: 2.6,
  ears: [new Spring(3.2, .55), new Spring(3.2, .55)], flick: [0, 0], nextFlick: 5,
  breath: 0, sniffing: 0, nextSniff: 4, fan: new Spring(2.2, .5), quiver: 0
});

export class Cat {
  private s = awake();
  reset(): void { this.s = awake(); }
  /** 0 awake, 1 fast asleep. */
  get sleep(): number { return this.s.sleep; }
  private random(): number {
    const s = this.s;
    s.seed = Math.imul(s.seed ^ s.seed >>> 15, 0x2c1b3c6d) + 0x6d2b79f5 | 0;
    return ((s.seed ^ s.seed >>> 13) >>> 0) / 4294967296;
  }

  noteOn(midi: number, vel: number, [x, y]: readonly number[]): void {
    const s = this.s, asleep = s.sleep > .4, long = s.quiet > 6;
    s.held.set(midi, {at: [x, y, GLASS], vel, since: s.time});
    s.quiet = 0; s.sleep = 0;
    s.alert = clamp(s.alert + .12 + .38 * vel * vel);
    // A loud note, or any note out of a long silence, is a surprise.
    this.startle(clamp((vel - .78) * 3.2) + (asleep ? .9 : long ? .35 : 0));
    // It takes a cat about a tenth of a second to look.
    s.pending = {at: [x, y, GLASS], wait: asleep ? .28 : .07 + .05 * this.random()};
    const side = x < 0 ? 0 : 1; s.flick[side] = Math.max(s.flick[side], .45 + .4 * vel); s.flick[1 - side] = Math.max(s.flick[1 - side], .12);
    s.quiver = Math.min(1, s.quiver + .5 * vel);
    if (this.random() < .3) s.sniffing = .7;
  }
  noteOff(midi: number): void {
    const s = this.s, n = s.held.get(midi); s.held.delete(midi);
    // A long soft note let go earns the slow blink that cats keep for people they trust.
    if (n && !s.held.size && s.time - n.since > 1.6 && s.fright < .2 && !s.blink) s.blink = {t: -.35, down: .34, rest: .30, up: .55};
  }
  private startle(amount: number): void {
    const s = this.s;
    if (amount <= 0) return;
    s.fright = Math.max(s.fright, clamp(amount)); s.calm *= .3; s.blink = null; s.nextBlink = Math.max(s.nextBlink, 1.2);
  }

  private saccade(to: Point): void {
    const s = this.s, far = Math.hypot(to[0] - s.look[0], to[1] - s.look[1]);
    s.from = [...s.look]; s.to = to; s.jump = 0; s.jumpFor = .045 + .035 * Math.min(far, 1.4);
    // Big shifts of the eyes often take a blink along with them.
    if (far > 1.1 && !s.blink && s.fright < .15 && this.random() < .3) s.blink = {t: 0, down: .06, rest: .03, up: .13};
  }

  step(dt: number): Pose {
    const s = this.s;
    s.time += dt; if (!s.held.size) s.quiet += dt;
    s.alert = ease(s.alert, s.held.size ? .38 : .16, dt, 2.6);
    s.fright = ease(s.fright, 0, dt, .55);
    const loud = Math.max(0, ...[...s.held.values()].map(n => n.vel));
    s.calm = ease(s.calm, s.held.size && loud < .75 ? 1 : 0, dt, s.held.size ? 5 : 7);
    if (s.quiet > 32) s.sleep = clamp(s.sleep + dt / 9);

    // Where to look.
    if (s.pending && (s.pending.wait -= dt) <= 0) { this.saccade(s.pending.at); s.pending = null; s.glance = 1.6 + 1.6 * this.random(); }
    else if ((s.glance -= dt) <= 0) {
      const held = [...s.held.values()];
      if (s.sleep > .3) this.saccade([.2, -.6, 3]);
      else if (held.length && this.random() < .7) this.saccade(held[Math.floor(held.length * this.random())].at);
      else if (this.random() < .72 || held.length) this.saccade([YOU[0] + (this.random() - .5) * .3, YOU[1] + (this.random() - .5) * .2, CAMERA]);
      else this.saccade([(this.random() - .5) * 5, (this.random() - .4) * 1.6, 3.2]);
      s.glance = held.length ? 1.1 + 1.6 * this.random() : 1.8 + 3.8 * this.random();
    }
    if (s.jump < 1) { s.jump = Math.min(1, s.jump + dt / s.jumpFor); const k = smooth(0, 1, s.jump); s.look = s.from.map((v, i) => v + (s.to[i] - v) * k) as Point; }
    // Even a still eye drifts.
    const t = s.time, drift = .006 * Math.sin(t * 2.3) + .004 * Math.sin(t * 5.1 + 1);

    // The head follows the eyes, later and only part of the way.
    const [x, y, z] = s.to, near = z < 2.6;
    const breath = .5 - .5 * Math.cos(s.breath = (s.breath + dt * TAU / (3.6 - 1.1 * s.alert + 1.2 * s.sleep)) % TAU);
    const yaw = s.yaw.step(dt, REST.yaw - (near ? .14 * x : .06 * x) + .02 * Math.sin(t * .31));
    const pitch = s.pitch.step(dt, REST.pitch - (near ? .12 * (y + .25) : .04 * y) + .15 * s.sleep - .05 * s.fright + .008 * Math.sin(t * .47));
    const roll = s.roll.step(dt, REST.roll + (near ? .035 * x : 0) + .035 * s.calm * Math.sin(t * .23));
    const shift: Point = [0, -.004 + (.010 + .012 * s.sleep) * breath - .03 * s.sleep, .012 * breath - .06 * s.fright];

    // Pupils open fast and close slowly.
    const wants = clamp(.24 + .55 * s.alert + .75 * s.fright - .10 * s.calm);
    s.pupil = ease(s.pupil, wants, dt, wants > s.pupil ? .13 : .85);

    // Lids: alert, content, asleep, and blinks over the top.
    if (!s.blink && (s.nextBlink -= dt) <= 0) {
      s.blink = s.calm > .55 && this.random() < .6 ? {t: 0, down: .34, rest: .28, up: .55} : {t: 0, down: .075, rest: .035, up: .16};
      s.nextBlink = this.random() < .15 ? .35 : 3 + 5 * this.random();
    }
    let shut = 0;
    if (s.blink) {
      const b = s.blink, open = b.down + b.rest;
      b.t += dt; shut = b.t < b.down ? smooth(0, b.down, b.t) : 1 - smooth(open, open + b.up, b.t);
      if (b.t > open + b.up) s.blink = null;
    }
    const nod = s.sleep < 1 ? .12 * Math.sin(t * 1.3) * smooth(.1, .5, s.sleep) : 0;
    const wide = clamp(.93 + .10 * s.alert + .14 * s.fright - .30 * s.calm * (1 - s.alert) - 1.1 * smooth(0, .9, s.sleep) + nod, 0, 1.1);
    s.lids = ease(s.lids, wide, dt, s.fright > .3 ? .045 : .22);
    const open = [0, 1].map(i => clamp(s.lids * (1 - clamp(shut * (1 + .06 * i))), 0, 1.1));

    // Each ear minds its own side.
    if ((s.nextFlick -= dt) <= 0) { s.flick[Math.floor(this.random() * 2)] = .5; s.nextFlick = 4 + 8 * this.random(); }
    const ears = s.ears.map((e, i) => { s.flick[i] = ease(s.flick[i], 0, dt, .10); return e.step(dt, s.flick[i] + .75 * s.fright + .20 * s.sleep - .10 * s.alert); });

    if ((s.nextSniff -= dt) <= 0) { s.sniffing = .8; s.nextSniff = 5 + 7 * this.random(); }
    s.sniffing = Math.max(0, s.sniffing - dt);
    const sniff = s.sniffing ? Math.sin(s.sniffing * TAU * 5) * smooth(0, .2, s.sniffing) : 0;
    s.quiver = ease(s.quiver, 0, dt, .35);
    const fan = s.fan.step(dt, .5 * s.alert + .6 * s.fright - .3 * s.sleep) + .05 * sniff + .05 * s.quiver * Math.sin(t * 61);

    const space = frameOf(yaw, pitch, roll, shift);
    const gaze = EYES.flatMap(e => {
      const eye = space.out(e), d = space.turn([s.look[0] + drift - eye[0], s.look[1] - eye[1], s.look[2] - eye[2]]);
      return [clamp(d[0] / d[2], -.66, .66), clamp(d[1] / d[2], -.42, .42)];
    });
    return {yaw, pitch, roll, shift, open, gaze, pupil: s.pupil, ears, sniff, jaw: 0, fan, whiskers: whiskers(space.out, fan, t)};
  }
}

/* The same turn of the head that the picture uses, both ways. */
function frameOf(yaw: number, pitch: number, roll: number, shift: Point) {
  const cy = Math.cos(yaw), sy = Math.sin(yaw), cp = Math.cos(pitch), sp = Math.sin(pitch), cr = Math.cos(roll), sr = Math.sin(roll);
  return {
    turn([x, y, z]: Point): Point { [x, y] = [cr * x + sr * y, -sr * x + cr * y]; [x, z] = [cy * x + sy * z, -sy * x + cy * z]; [y, z] = [cp * y + sp * z, -sp * y + cp * z]; return [x, y, z]; },
    out([x, y, z]: Point): Point {
      x -= NECK[0]; y -= NECK[1]; z -= NECK[2];
      [y, z] = [cp * y - sp * z, sp * y + cp * z]; [x, z] = [cy * x - sy * z, sy * x + cy * z]; [x, y] = [cr * x - sr * y, sr * x + cr * y];
      return [x + NECK[0] + shift[0], y + NECK[1] + shift[1], z + NECK[2] + shift[2]];
    }
  };
}

/* Five a side: root on the pad, how far it reaches, how it climbs, how it droops. */
const HAIRS = [[.20, -.50, .62, .30, .10], [.23, -.53, .95, .17, .16], [.24, -.565, 1.12, .02, .20], [.23, -.60, 1.02, -.14, .20], [.20, -.63, .74, -.30, .16]];
function whiskers(out: (p: Point) => Point, fan: number, t: number): Float32Array {
  const points = new Float32Array(180); let o = 0;
  for (const side of [-1, 1]) HAIRS.forEach(([x, y, reach, climb, droop], i) => {
    const stir = .012 * Math.sin(t * 1.7 + i * 1.3 + side) + .02 * fan * Math.sin(t * 9 + i * 2.1);
    for (let k = 0; k < 6; k++) {
      const u = k / 5, p = out([side * (x + reach * u), y + (climb + stir) * u * reach - droop * u * u, .10 - (.55 - .75 * fan) * u * reach + .1 * u]);
      const near = CAMERA / (CAMERA - p[2]);
      points[o++] = p[0] * near; points[o++] = p[1] * near; points[o++] = (1 - u) * .9 + .1;
    }
  });
  return points;
}
