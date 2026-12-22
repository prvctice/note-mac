// Wait for the real QA window to gain focus, then hold a native Piano note.
// The agent moves focus with CUA; Rust records the real window-focus event.
// Only NOTE_DESKTOP_QA_FOCUS injects this, and that launch is a normal
// foreground app (src-tauri/src/background.rs): it takes the keyboard
// by design, so it runs only when the person at the Mac agrees (docs/rust/QA-BACKGROUND.md).
(async () => {
  const wait=ms=>new Promise(r=>setTimeout(r,ms));
  while(!window.__vizi?.inputReady || !document.hasFocus() || !window.NoteDesktop?.snapshot().ready)await wait(50);
  const app=window.__vizi;await app.setTrackInstrument(0,'note-piano');
  while(window.NoteDesktop.snapshot().audio?.instrument!=='note-piano')await wait(20);
  app.noteOn(60,.7);
  while(!app.activeNotes.has(60))await wait(20);
  window.__noteDesktopFocusReady=true;
})();
