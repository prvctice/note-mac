// The transitions on film (scripts/film.mjs; DIRECTION.md, How we work: motion is checked on film). Every transition is
// filmed on an even 16 ms clock on the real desktop page and the fake host (headless, muted, no app window) and judged:
// it fails on a snap (a box jumping, or a surface that should fade leaving or appearing in one frame), a flash (the moving
// surface blank between frames where it shows) or a shift (something that should stay put moving more than 1 px); it
// prints stalls (frames with no change while the transition is under way) and pops (a surface appearing or leaving at
// once where that is the design, as a desktop menu does).
//
// KNOWN holds today's faults, each named with its numbers. A known case is expected to fail: it passes the suite only
// while it still shows exactly that fault, so the fault stays visible, and once it is fixed the suite says so (remove it
// from KNOWN). No threshold is loosened for them.
// Contact sheets in artifacts/usability/film/.
//   node tests/desktop-ui/film.mjs        (needs npm run build:ts)
import {filmAll, OUT} from '../../scripts/film.mjs';

/** Today's faults: transition → the kinds it is expected to fail on, and why. None today: the four found 2026-11-11
    (panel-close, pop-out, panel-swap: the docked panel's contents vanishing in one frame; toast-fade: a toast leaving at
    full opacity in one frame) were fixed with explicit leaving animations (side-panel.css side-panel-out,
    transport-ui.css note-toast-out). */
const KNOWN = {};

const results = await filmAll();
const failing = [], fixed = [], held = [];
for (const [name, r] of Object.entries(results)) {
  const f = r.faults, kinds = ['snap', 'flash', 'shift'].filter(k => f[k].length);
  const known = KNOWN[name];
  if (f.stall.length) console.log(`  ${name}: ${f.stall.length} stalled frame(s) (${f.stall.map(s => s.at).join(', ')} ms)`);
  if (f.pop.length) console.log(`  ${name}: pops ${f.pop.map(p => `${p.what} ${p.kind} at ${p.at} ms`).join('; ')}`);
  if (known) {
    if (!kinds.length) fixed.push(name);
    else if (kinds.join() !== known.kinds.join()) failing.push(`${name}: expected ${known.kinds.join(', ')}, found ${kinds.join(', ')}: ${JSON.stringify(f)}`);
    else held.push(`${name} (known: ${known.why}): ` + kinds.map(k => f[k].map(x => `${x.what} at ${x.at} ms ${x.kind}`).join('; ')).join('; '));
  } else if (kinds.length) failing.push(`${name}: ` + kinds.map(k => k + ' ' + f[k].map(x => `${x.what} at ${x.at} ms: ${x.kind}`).join('; ')).join(' · '));
  else console.log('ok', name + ':', r.what);
}
for (const line of held) console.log('expected to fail (known fault)', line);
if (fixed.length) failing.push('fixed, remove from KNOWN: ' + fixed.join(', '));
for (const name of Object.keys(KNOWN)) if (!results[name]) failing.push('KNOWN names a transition that was not filmed: ' + name);
if (failing.length) { console.error('FAIL film:\n  ' + failing.join('\n  ')); process.exit(1); }
console.log(`PASS film: ${Object.keys(results).length} transitions, no new snap, flash or shift (${held.length} known faults held); sheets in ${OUT}`);
