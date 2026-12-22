/* Keep loading and graphics failures recoverable, even if main.js never boots. A classic script (no import or export)
   in <head>, before any module: it arms recovery before the first paint and publishes window.NoteRecovery
   (src/globals.d.ts; main.js fills its `instrument` hook). */
(() => {
  let timer: ReturnType<typeof setTimeout> | undefined, slow = false;
  // The app's own code: this file's folder's parent (…/src/), where src/app.js (the one module tag, data-note-script)
  // and every module it imports live, and the boot scenes src/app.js imports (BOOT_SCENES: their tags were
  // data-note-script, so their errors still open recovery). A file under src/ counts unless a tag
  // without data-note-script loads it. Other scene files
  // (Galaxy's, which main.js imports, and the module scenes loaded when shown) never open it, as before.
  const BOOT_SCENES = ['scenes/prism/prism-scene.js', 'scenes/walk/skate-scene.js'];
  let appCode: string | null = null, site: string | null = null;
  try { const own = (document.currentScript as HTMLScriptElement).src; appCode = new URL('../', own).pathname; site = new URL('../../', own).pathname; } catch (_) {}
  const sameFile = (a: URL, b: URL) => a.origin === b.origin && a.pathname === b.pathname;
  const tagged = (selector: string, url: URL) => Array.from(document.querySelectorAll<HTMLScriptElement>(selector)).some(script => sameFile(url, new URL(script.src || location.href, location.href)));
  // Embedded browsers may inject scripts. Their failures must not stop NOTE.
  function isNoteSource(source: string | null | undefined) {
    if (!source) return false;
    try {
      const url = new URL(source, location.href);
      if (tagged('script[data-note-script]', url)) return true;
      if (!appCode || url.origin !== location.origin || !(url.pathname.startsWith(appCode) || BOOT_SCENES.some(f => url.pathname === site + f))) return false;
      return !tagged('script:not([data-note-script])', url);
    } catch (_) { return false; }
  }
  // A module script's error event names the page script, though the file that failed to load may be one it imports:
  // name the app file the browser answered with an error status, when it says (Resource Timing), else the tag.
  function failedImport(tagSource: string) {
    try {
      // PerformanceResourceTiming.responseStatus (Chrome 109+) is not in TypeScript's DOM types yet.
      const failed = (performance.getEntriesByType('resource') as (PerformanceEntry & {responseStatus?: number})[]).find(e => (e.responseStatus as number) >= 400 && isNoteSource(e.name) && !sameFile(new URL(e.name), new URL(tagSource, location.href)));
      return failed ? failed.name : tagSource;
    } catch (_) { return tagSource; }
  }
  const api: NoteRecoveryApi = window.NoteRecovery = {
    active: false,
    show(message, waiting = false, detail = '') {
      if (api.active) return;
      if (!document.body) { document.addEventListener('DOMContentLoaded', () => api.show(message, waiting, detail), {once:true}); return; }
      clearTimeout(timer); slow = waiting; api.active = !waiting;
      document.documentElement.classList.remove('note-loading', 'pool-loading');
      document.body.setAttribute('aria-busy', 'false');
      // The screen is up and the loading cover gone (note-intro.js); unless it only asks to keep waiting, the instrument
      // is out of play (main.js: session.inputReady).
      window.dispatchEvent(new CustomEvent('note-recovery', {detail: {waiting}}));
      if (!waiting) {
        window.dispatchEvent(new Event('note-interrupted'));
        // main.js's hook (src/globals.d.ts), once it has built the instrument.
        api.instrument?.releaseAllNotes();
        api.instrument?.stopRecording('The app was interrupted. Download any available take before reloading.');
      }
      const overlay = document.getElementById('fatal-overlay') as HTMLElement;
      overlay.replaceChildren();
      const box = document.createElement('div');
      const text = document.createElement('p'); text.textContent = message; box.append(text);
      if (detail) {
        const details = document.createElement('details'); details.open = true;
        const summary = document.createElement('summary'); summary.textContent = 'Error details';
        const info = document.createElement('pre'); info.id = 'startup-error-details';
        info.style.cssText = 'max-width:480px;white-space:pre-wrap;overflow-wrap:anywhere;font:12px/1.5 monospace;text-align:left;user-select:text';
        info.textContent = detail + '\nBrowser: ' + navigator.userAgent;
        details.append(summary, info); box.append(details);
      }
      const retry = document.createElement('button'); retry.textContent = 'Reload';
      retry.onclick = () => {
        const native=(window as Window & {__TAURI__?:{core:{invoke(name:string):Promise<unknown>}}}).__TAURI__;
        if (native && '__TAURI_INTERNALS__' in window) native.core.invoke('desktop_restart').catch(() => location.reload());
        else location.reload();
      };
      box.append(retry);
      const close = document.createElement('button'); close.textContent = waiting ? 'Keep waiting' : 'Return to download takes';
      close.onclick = () => { overlay.style.display = 'none'; };
      box.append(close); overlay.append(box); overlay.style.display = 'flex'; retry.focus();
    },
    // WebKit reports deferred observations against the page (an owned inline
    // script) at 0:0. Keep drawing, and leave the notice visible to diagnostics.
    deferredResize(event) {
      return event.error == null && event.lineno === 0 && event.colno === 0 &&
        (event.message === 'ResizeObserver loop completed with undelivered notifications.' ||
         event.message === 'ResizeObserver loop limit exceeded');
    },
    recovers(target) {
      if (target && (target as Node).isConnected === false) return true;
      try { return !!api.graphics?.(target); } catch (_) { return false; }
    },
    ready() {
      clearTimeout(timer);
      if (slow) { (document.getElementById('fatal-overlay') as HTMLElement).style.display = 'none'; slow = false; }
    }
  };
  timer = setTimeout(() => api.show('Loading is taking longer than usual. Check your connection, keep waiting, or reload to retry.', true), 25000);
  window.addEventListener('error', event => {
    const script = event.target instanceof HTMLScriptElement;
    if (!script && api.deferredResize(event)) return;
    // A dynamic boot import reports a missing dependency against the document instead of its script tag.
    // Resource Timing still identifies the failed NOTE module, just as for a static module import.
    const dynamicFailure = !script && /Failed to fetch dynamically imported module/.test(event.message || '')
      ? failedImport(event.filename) : null;
    const missingImport = !!dynamicFailure && dynamicFailure !== event.filename && isNoteSource(dynamicFailure);
    if (script ? event.target.hasAttribute('data-note-script') : isNoteSource(event.filename) || missingImport) {
      const source = script ? (event.target.type === 'module' ? failedImport(event.target.src) : event.target.src)
        : missingImport ? dynamicFailure! : event.filename;
      let path = '';
      try { const url = new URL(source, location.href); path = url.pathname; } catch (_) {}
      const error = script || missingImport ? 'Script could not load: ' + path : String(event.message || event.error?.message || 'Unknown script error').slice(0, 500) + '\nAt: ' + path + ':' + (event.lineno || 0) + ':' + (event.colno || 0);
      api.show('The instrument could not finish loading or drawing. Download any available takes, then reload to retry.', false, error);

    }
  }, true);
  // A lost WebGL context. preventDefault lets the browser restore it. The app recovers its own canvases (Galaxy rebuilds
  // on the restored context, the scene host reloads a scene on a fresh canvas, src/core/main.ts graphics()), and a canvas
  // it has already taken off the page is one it released itself when it retired a scene: neither is an interruption.
  // Anything else, or a loss before main.js is up, is the recovery screen; so is Galaxy's context not coming back.
  document.addEventListener('webglcontextlost', event => {
    event.preventDefault();
    if (api.recovers(event.target)) return;
    api.show('Graphics were interrupted. Download your takes, then reload. Closing other graphics-heavy tabs may help.');
  }, true);
  // Offline play. The release builder versions this URL, which is how a release is told from an unbuilt copy:
  // unbuilt copies keep no worker unless ?sw=1, and ?sw=0 removes the worker and its caches anywhere.
  const worker = 'sw.js';
  if (!('__TAURI_INTERNALS__' in window) && 'serviceWorker' in navigator && window.isSecureContext) try {
    const choice = new URLSearchParams(location.search).get('sw'), own = new URL(worker, document.baseURI), ours = (r: ServiceWorkerRegistration) => [r.active, r.waiting, r.installing].some(w => w && new URL(w.scriptURL).pathname === own.pathname);
    if (choice === '0' || (choice !== '1' && !/\?v=[0-9a-f]{16}$/.test(worker))) {
      navigator.serviceWorker.getRegistrations().then(list => list.filter(ours).forEach(r => {
        [r.active, r.waiting, r.installing].forEach(w => w && w.postMessage('note-forget'));
        r.unregister();
      })).catch(() => {});
    } else window.addEventListener('load', () => navigator.serviceWorker.register(own.href).then(r => {
      // A page lets its own release's waiting worker take over, which sw.js allows only when no other page is open:
      // on load, when that worker finishes installing, and on returning to this page (other tabs may have closed).
      const release = /\?v=([0-9a-f]{16})$/.exec(worker)?.[1], ask = () => release && r.waiting?.postMessage({type: 'note-activate', release});
      ask();
      r.addEventListener('updatefound', () => { const w = r.installing; w?.addEventListener('statechange', () => { if (w.state === 'installed') ask(); }); });
      document.addEventListener('visibilitychange', () => { if (!document.hidden) ask(); });
    }).catch(() => {}), {once: true});
  } catch (_) { /* offline support is optional; never let it stop the instrument */ }
})();
