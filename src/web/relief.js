// Overload relief, the web's only (docs/web/WEB-SPEED.md, "Overload relief" and section 8): when the engine cannot keep
// up, first the picture gives way, then, if that was not enough, ringing tails are quietly shortened in the owner's
// order before the output breaks up. The production processor (engine-processor.js) runs it on its own measured time;
// the speed reading (tests/web/engine-speed.mjs) runs the same code on its measured time. Allocates nothing.
//
// It keeps a running mean of the time per quantum (1/32 per quantum) and the audio's strain, one phase
// (docs/state-machines/web-scenes.md, B11), changed only by `relieve`:
//   'clear'      the mean is under 90 % of the quantum's time (or came back under 75 %);
//   'strained'   it went over 90 %, `since` that quantum: the picture gives way (the processor publishes the phase; the
//                web host puts it in health as `audioPressure.strain`, src/core/picture-pressure.ts reads any phase
//                but clear as strained audio, and the picture governor steps down on its first strained window,
//                src/core/scene-quality.ts). No voice is shed yet;
//   'relieving'  still strained GRACE_SECONDS after it began, longer than the governor takes to step: the picture was
//                not enough. One voice stops every 8th quantum, every 2nd while the mean is over the whole quantum (the
//                session's shed: the shared short fade). The session decides which voice (WebSession::shed_tails): the
//                song's release tails on the tracks the player is not playing, then the song's tails on the armed
//                track, then the song's notes still held on the other tracks, then the player's own tails; never a key
//                the player or the pedal holds, nor a song note held on the armed track.
// Back under 75 % from either is clear; a new strain waits its own grace. `level` is the place in the shedding order of
// the last voice stopped while relieving (1-4; 0: not relieving or nothing stopped yet), for the page to show or log;
// `engaged` counts the times relieving began.

/** How long the audio stays strained before voices are shed. 0: voices go as soon as the strain begins, together with
    the picture's step. A 2 s grace was tried (2026-11-23) so the picture could give way first, and measured worse: the
    picture cannot give the audio thread its time back, so a held Waves chord ran over budget in 45 % of quanta during
    the grace against 2 % without it (tests/web/engine-stress). The phases stay: 'strained' is where a grace would go. */
export const GRACE_SECONDS = 0;
const PHASES = ['clear', 'strained', 'relieving'];

/** Relief's state for a context at `rate` (Hz) rendering `quantum` frames per process() call. */
export function createRelief(rate, quantum = 128) {
  return {phase: 'clear', since: 0, engaged: 0, shed: 0, load: 0, level: 0, budget: quantum / rate * 1000,
    grace: Math.round(GRACE_SECONDS * rate / quantum)};
}

/** One quantum taking `ms` (the `quanta`-th): the strain's one transition, and the voices relief stops through
    `session` (an EngineSession) while relieving. Whether it is relieving. */
export function relieve(r, session, ms, quanta) {
  if (!PHASES.includes(r.phase)) throw Error('relief: no phase ' + r.phase);
  r.load += (ms - r.load) / 32;
  const over = r.load > 0.9 * r.budget, under = r.load < 0.75 * r.budget;
  if (r.phase === 'clear') { if (over) { r.phase = 'strained'; r.since = quanta; } }
  else if (under) { r.phase = 'clear'; r.level = 0; }
  else if (r.phase === 'strained' && quanta - r.since >= r.grace) { r.phase = 'relieving'; r.engaged++; }
  if (r.phase !== 'relieving') return false;
  if (quanta % (r.load > r.budget ? 2 : 8) === 0) {
    const n = session.shed(1);
    if (n) { r.shed += n; r.level = session.reliefLevel(); }
  }
  return true;
}
