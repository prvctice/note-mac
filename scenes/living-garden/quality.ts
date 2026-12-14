// Living Garden's adaptive pixel ratio is the 'garden' policy of the shared scene
// governor (scene-quality.js), with its original numbers: 2 s windows after a 3 s
// warmup, down .15 above 1/48 s, up .10 after four windows under 1/55 s (1/65 s before the
// 60-a-second frame cap: a capped frame counts as headroom), .65..max.
import {NoteSceneQuality, performanceEnabled} from '../../src/core/scene-quality.js';
export function createQuality(maxRatio=1.25) {
  const controller = NoteSceneQuality.controller('garden', maxRatio);
  const current = () => performanceEnabled() ? Math.min(controller.ratio, Math.max(.65, .7 * maxRatio)) : controller.ratio;
  let ratio = current();
  return {
    get ratio() { return ratio; },
    step(seconds: number) {
      controller.step(seconds);
      const before = ratio;
      ratio = current();
      return before !== ratio;
    },
    dispose() { controller.dispose?.(); },
  };
}
