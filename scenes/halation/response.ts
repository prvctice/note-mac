import type {SceneRegistryNote} from '../../src/core/scene-registry.js';

const unit = (v: number) => Number.isFinite(v) ? Math.max(0, Math.min(1, v)) : 0;
const follow = (from: number, to: number, dt: number, attack: number, release: number) =>
  from + (to - from) * -Math.expm1(-dt / (to > from ? attack : release));

interface Pressure {low: number; body: number; air: number}

// The desktop sends pitches and pad strikes, plus one full-mix RMS reading.
// Films replay those same events with the live meter disconnected.
export class HalationResponse {
  low = 0;
  body = 0;
  air = 0;
  kick = 0;
  glint = 0;
  swell = 0;
  strike = 0;
  glow = 0;
  hit = 0;
  private held = new Map<number, Pressure>();
  private keyAttack = 0;
  private bassAttack = 0;
  private midAttack = 0;
  private topAttack = 0;
  private age = Infinity;
  private strength = 0;
  private memory = 0;
  private bed: number | null = null;
  private peak = .45;
  private guard = 0;

  clear() {
    this.held.clear();
    this.low = this.body = this.air = this.kick = this.glint = this.swell = 0;
    this.strike = this.glow = this.hit = 0;
    this.keyAttack = this.bassAttack = this.midAttack = this.topAttack = 0;
    this.age = Infinity;
    this.strength = this.memory = this.guard = 0;
    this.bed = null;
    this.peak = .45;
  }

  on({midi, vel, continuous}: SceneRegistryNote) {
    const v = unit(vel);
    if (!Number.isFinite(midi) || !v) return;
    // Pad IDs are GM note + .25. A rim or hat can sit below middle C
    // without ever firing the bass flash. Audio pulses use .5 instead.
    const pad = Math.floor(midi);
    const drum = midi - pad === .25;
    const bass = drum ? (pad === 36 ? 1 : pad === 41 || pad === 45 ? .55 : 0)
      : unit((59 - midi) / 14);
    const treble = drum ? (pad === 36 ? .08 : [42, 46, 49, 51].includes(pad) ? 1 : .63)
      : unit((midi - 49) / 26);
    const low = bass * v, body = (1 - .53 * bass - .39 * treble) * v, air = treble * v;
    const attack = Math.sqrt(v);
    const key = !continuous && Number.isInteger(midi);
    if (key) this.held.set(midi, {low, body, air});

    // Even a tap released between frames should move the stars. Keep the
    // strongest key in a chord and leave the white flare to the bass.
    const touch = key ? attack : 0;
    this.keyAttack = Math.max(this.keyAttack, touch);
    this.bassAttack = Math.max(this.bassAttack, bass * attack);
    this.midAttack = Math.max(this.midAttack, body);
    // Weight each pitch before combining so a low note can't hide a high glint.
    this.topAttack = Math.max(this.topAttack, air, .86 * touch * (1 - bass));
    this.guard = .19;
  }

  off(midi: number) { this.held.delete(midi); }

  step(seconds: number, level: number) {
    const dt = Math.min(.1, unit(seconds));
    if (!dt) return;
    // Audio tracks have no pitch events. Use a rising level as a fallback
    // there. Suppress the delayed meter edge of a known key or pad strike.
    const meter = unit(level);
    // A track can already be sounding when the scene opens. Establish its
    // level before looking for new attacks. Played notes still fire immediately.
    this.bed ??= meter;
    this.peak = Math.max(.18, meter, this.peak * Math.exp(-dt / 2.6));
    const rise = unit((meter - 1.08 * this.bed - .075 * this.peak) / (.48 * this.peak));
    const pulse = this.guard > 0 ? 0 : rise * unit((meter - .035) / (.83 * this.peak));
    this.bed = follow(this.bed, meter, dt, .071, .093);
    this.guard = Math.max(0, this.guard - dt);

    // A 38 ms white core, a much longer warm afterimage. Rapid doubles
    // refresh the light in place. Only a new attack moves it across the lens.
    const force = Math.max(this.bassAttack, .86 * pulse);
    this.age += dt;
    if (this.age > .32 && force > .34) {
      this.age = 0;
      this.strength = force;
      this.hit++;
    }
    if (this.age < .15) this.strength = Math.max(this.strength, force);
    this.strike = Math.max(this.age < .15 ? force : 0,
      this.strength * Math.exp(-Math.max(0, this.age - .038) / .074));
    this.memory = Math.max(this.memory * Math.exp(-dt / .41), this.strike);
    this.glow = follow(this.glow, this.memory, dt, .079, .13);

    // Event peaks are instantaneous. The three registers and scene travel
    // continue to breathe with sustained notes after the onset dies away.
    this.kick = Math.max(this.kick * Math.exp(-dt / .145), this.bassAttack,
      .58 * this.keyAttack, .21 * this.midAttack, pulse);
    this.glint = Math.max(this.glint * Math.exp(-dt / .1), this.topAttack, .55 * this.midAttack, .67 * pulse);
    let low = 0, body = 0, air = 0;
    for (const key of this.held.values()) {
      low += key.low * key.low;
      body += key.body * key.body;
      air += key.air * key.air;
    }
    this.low = follow(this.low, unit(Math.max(.72 * Math.sqrt(low), this.kick, .29 * meter)), dt, .027, .165);
    this.body = follow(this.body, unit(Math.max(.66 * Math.sqrt(body), this.midAttack, .76 * meter)), dt, .054, .26);
    this.air = follow(this.air, unit(Math.max(.6 * Math.sqrt(air), this.glint, .28 * meter)), dt, .018, .145);
    this.swell = follow(this.swell, .67 * this.low + .33 * this.body, dt, .5, 1.25);
    this.keyAttack = this.bassAttack = this.midAttack = this.topAttack = 0;
  }
}
