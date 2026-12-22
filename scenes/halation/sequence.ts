// A shuffled set visits each light once. The next set cannot open with
// the current light. Retain only the current and following cues for long sets.
interface Cue {light: number; end: number; fade: number}

function ease(a: number, b: number, x: number) {
  const u = Math.max(0, Math.min(1, (x - a) / (b - a)));
  return u * u * (3 - 2 * u);
}

const lights = ['foil', 'rays', 'prism', 'silver', 'spray'];

export function lightingSequence(seed: number) {
  let state = seed >>> 0, end = 0, last = -1;
  function random() {
    state = (Math.imul(1664525, state) + 1013904223) >>> 0;
    return state / 4294967296;
  }
  const bag: number[] = [];
  function next(): Cue {
    if (!bag.length) bag.push(0, 1, 2, 3, 4);
    const choices = bag.filter(i => i !== last);
    last = choices[Math.floor(random() * choices.length)];
    bag.splice(bag.indexOf(last), 1);
    end += 7 + random() * 5;
    return {light: last, end, fade: 2.8 + 2.6 * random()};
  }
  let current = next(), following = next();
  // The foil is the base layer. The four weights dissolve toward the other lights.
  return (t: number, mode: string) => {
    const held = lights.indexOf(mode);
    if (held >= 0) return [1, 2, 3, 4].map(i => Number(i === held));
    if (mode === 'all') {
      const phase = t % 60;
      const cue = (a: number, b: number, c: number, d: number) => ease(a, b, phase) * (1 - ease(c, d, phase));
      return [cue(6, 11, 13, 17), cue(13, 17, 20, 24), cue(19, 23, 26, 30), cue(36, 43, 49, 57)];
    }
    while (t >= current.end) {
      current = following;
      following = next();
    }
    const blend = ease(current.end - current.fade, current.end, t);
    const weights = [0, 0, 0, 0, 0];
    weights[current.light] = 1 - blend;
    weights[following.light] = blend;
    return weights.slice(1);
  };
}

// Leave room for the first four flashes to show colour before the lens clips.
// Only the beginning of a performance is softened, even as the lights cycle.
export function openingGain(elapsed: number, strike: number, mix: readonly number[]) {
  const intro = .55 * (1 - ease(.65, 2.35, elapsed)) + .45 * (1 - ease(1.5, 6.5, elapsed));
  return 1 - intro * (.20 + .23 * strike) * (1 - .72 * (mix[1] + mix[2]) - .5 * mix[3]);
}
