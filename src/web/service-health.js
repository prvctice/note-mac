// The engine's housekeeping health (docs/architecture.md, "State and phases"): whether the web session's `service` (the
// work after each rendered block: the renderer's answers, the song's due notes, ended voices, rebuilt fields) is
// working. Owned by the production processor (engine-processor.js), changed only by `serviceStep`, published in each
// state message (`service`). A failed service does not stop the sound: the block it followed was rendered, and the
// next quantum's service tries again.
//
//   'healthy'   the last service worked;
//   'retrying'  the last `failures` services in a row failed; the next quanta try again;
//   'gaveUp'    SERVICE_RETRIES failed in a row: the processor faults and posts the reason (the page's recovery
//               screen, with its Reload). Final.
//
// `recovered` counts the times it went from retrying back to healthy. Allocates nothing.

/** Failures in a row before it gives up: 64 quanta, about 0.17 s at 48 kHz. */
export const SERVICE_RETRIES = 64;
/** The code EngineSession.render returns when the block rendered but its service failed (a renderer's pull never
    returns 4: audio-render's Fault does not reuse it). */
export const SERVICE_FAILED = 4;
const PHASES = ['healthy', 'retrying', 'gaveUp'];

export function createServiceHealth() {
  return {phase: 'healthy', failures: 0, recovered: 0};
}

/** One quantum's service, `ok` or failed: the one transition. The phase after it. */
export function serviceStep(s, ok) {
  if (!PHASES.includes(s.phase)) throw Error('engine service: no phase ' + s.phase);
  if (s.phase === 'gaveUp') return s.phase;
  if (ok) {
    if (s.phase === 'retrying') { s.phase = 'healthy'; s.failures = 0; s.recovered++; }
  } else {
    s.failures++;
    s.phase = s.failures >= SERVICE_RETRIES ? 'gaveUp' : 'retrying';
  }
  return s.phase;
}
