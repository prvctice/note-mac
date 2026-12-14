// Run after the loader markup and before modules. Keep scene changes out of the site's inline script hashes.
(function () {
  try {
    const scenes = window.NoteScenes;
    if (!scenes) return;
    let scene = scenes.resolve(new URLSearchParams(location.search).get('scene'));
    if (!scene) {
      try {
        // Match STORAGE_KEYS.settings and its legacy key before storage.ts is available.
        const raw = localStorage.getItem('note.settings') ?? localStorage.getItem('vizi-light-v1');
        const saved = JSON.parse(raw || 'null');
        if (saved && typeof saved === 'object') scene = scenes.resolve(saved.world) || scenes.resolve(saved.ground);
      } catch (_) { /* Unavailable or malformed settings use the default scene. */ }
    }
    scene = scene || scenes.list[0];
    if (!scene) return;
    const line = document.getElementById('loading-scene');
    if (line) line.textContent = scene.name;
    document.getElementById('pool-loader')?.setAttribute('aria-label', 'Loading NOTE · ' + scene.name);
  } catch (_) { /* A loading label must never interrupt startup. */ }
})();
