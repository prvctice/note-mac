/* Reveal only after the renderer has presented; the casing shares this black. The opening scene's hold (Pool's first
   frame: html.pool-loading, session.loading) lifts first; the recovery screen lifts it too (note-recovery). */
// What it reads: index.html's start time and startup.js's recovery screen (globals: src/globals.d.ts), and the store.
import {NoteStore} from '../core/store.js';

/** The intro's reveal (src/app.ts starts it, after the scene shell). */
export function startIntro(): void {
  const root = document.documentElement;
  let revealing = false, stop: (() => void) | null = null;
  function revealWhenReady() {
    if (revealing || root.classList.contains('pool-loading')) return;
    revealing = true;
    stop?.();
    // Give a warm start one clear logo beat; a slow load holds it naturally.
    const remaining = Math.max(0, 850 - (performance.now() - window.noteIntroStarted));
    setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(() => {
      if (window.NoteRecovery.active) return;
      root.classList.remove('note-loading');
      window.NoteRecovery.ready();
      document.getElementById('pool-loader')!.setAttribute('aria-hidden', 'true');
    })), remaining);
  }
  stop = NoteStore.subscribe(state => state.session.loading, revealWhenReady);
  window.addEventListener('note-recovery', revealWhenReady);
  revealWhenReady();
}
