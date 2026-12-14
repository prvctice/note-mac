/* Injected only in an explicitly requested, silent native QA run. */
(() => {
  if (window.__noteDesktopProbe) return;
  window.__noteDesktopProbe = true;
  const errors = [];
  const outputClicks = [];
  document.addEventListener('click', e => {
    const id=e.target.closest?.('button')?.id;
    if(['audio-output-select','audio-output-default','audio-output-test'].includes(id)&&outputClicks.length<64)
      outputClicks.push({id,trusted:e.isTrusted,time:performance.now()});
  },true);
  window.addEventListener('error', e => errors.push(e.message));
  // Rendering evidence for a background QA window (scripts/check-qa-background.mjs):
  // animation frames keep arriving while the window sits behind other windows.
  let frames = 0;
  const frame = () => { frames++; requestAnimationFrame(frame); };
  requestAnimationFrame(frame);
  window.addEventListener('unhandledrejection', e => errors.push(String(e.reason)));
  setInterval(() => {
    const value = {url:location.href, title:document.title, ready:!!window.__vizi,
      recovery:window.NoteRecovery?.active,frames,visibility:document.visibilityState,hasFocus:document.hasFocus(),focusReady:!!window.__noteDesktopFocusReady, body:document.body?.innerText.slice(0,1800),
      canvas:[...document.querySelectorAll('canvas')].map(c => ({id:c.id,width:c.width,height:c.height,visible:!!c.getClientRects().length})),
      outputClicks,outputControls:['audio-output-select','audio-output-default','audio-output-test'].map(id=>{
        const el=document.getElementById(id);if(!el)return {id,missing:true};const r=el.getBoundingClientRect();
        return {id,disabled:el.disabled,hidden:el.hidden,inert:!!el.closest('[inert]'),x:r.x,y:r.y,width:r.width,height:r.height};
      }),errors, editWorkflow:window.__noteEditProgress, controlsWorkflow:window.__noteControlsProgress, scenesWorkflow:window.__noteScenesProgress, libraryWorkflow:window.__noteLibraryStage, diagnostics:window.NoteDesktop?.diagnostics()};
    window.__TAURI__.core.invoke('desktop_diagnostic', {value}).catch(() => {});
  }, 1000);
})();
