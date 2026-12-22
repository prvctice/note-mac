/* The web host's hook (docs/web/WEB-HOST.md). A classic script, run before the page's modules: on a page opened with
   ?engine=web outside the desktop app (or the play build, where it is the default), it installs window.__NOTE_WEB_HOST__, the in-page host the desktop interface
   talks to through the same `invoke` seam as the app's native side (src/desktop/client.ts), with the capabilities this
   host has (src/desktop/capabilities.ts reads them). The play build starts its host alongside the interface. */
(function () {
  var query = new URLSearchParams(location.search);
  // The play build (scripts/build-release.mjs --play) makes the web engine its page's own: <meta name="note-engine"
  // content="web">, and the host's data comes bundled with it. ?engine= still chooses on any page.
  var meta = document.querySelector('meta[name="note-engine"]'), engine = query.get('engine') || (meta && meta.content);
  if (window.__TAURI__ || engine !== 'web') return;
  var base = document.currentScript ? document.currentScript.src : location.href;
  // The host's boot (docs/architecture.md, "State and phases"): one phase, owned here and changed only by `enter`:
  //   {phase: 'loading', pending}  the host's module, data and engine are on their way;
  //   {phase: 'ready', host}       every call goes to the host;
  //   {phase: 'failed', error, at} the boot failed (a download, the engine's compile, the worklet, the processor's own
  //                                start): every lane answers a failed health with the reason, so the page's recovery
  //                                screen shows with its Reload; desktop_restart reloads the page (the retry). Final.
  // Published as __NOTE_WEB_HOST__.boot ({phase, error}) for tests and tools.
  var boot = {phase: 'loading', pending: null};
  function enter(next) {
    var legal = boot.phase === 'loading' && (next.phase === 'ready' || next.phase === 'failed');
    if (!legal) throw Error('web host boot: ' + boot.phase + ' cannot become ' + next.phase);
    boot = next;
  }
  // The page's own slow-loading screen ends with its first picture, which can come long before the engine's files. Files
  // still on their way after this long bring it back (Reload or Keep waiting): a slow download is not a failed one.
  var SLOW_MS = 60000, slowTimer = null, slowShown = false;
  function filesHere() {
    clearTimeout(slowTimer);
    if (slowShown) { slowShown = false; window.NoteRecovery.ready(); }
  }
  function load() {
    if (boot.phase === 'ready') return Promise.resolve(boot.host);
    if (boot.phase === 'failed') return Promise.reject(Error(boot.error));
    if (boot.pending) return boot.pending;
    slowTimer = setTimeout(function () {
      if (!window.NoteRecovery || window.NoteRecovery.active) return;
      slowShown = true;
      window.NoteRecovery.show('The sound is taking longer than usual to load. Check your connection, keep waiting, or reload to retry.', true);
    }, SLOW_MS);
    boot.pending = import(new URL('host.js', base).href)
      .then(function (m) { return m.createWebHost({query: query, bundled: !!meta, loaded: filesHere}); })
      .then(function (host) { enter({phase: 'ready', host: host}); return host; },
        function (error) {
          filesHere();
          var text = String((error && error.message) || error || 'The web host could not start.');
          console.error('NOTE: the web host could not start:', error);
          enter({phase: 'failed', error: text, at: Date.now()});
          throw error;
        });
    return boot.pending;
  }
  /** What a failed boot answers (the desktop interface's lanes, src/desktop/client.ts): its health says failed. */
  function failed(command) {
    if (command === 'desktop_restart') { setTimeout(function () { location.reload(); }, 0); return Promise.resolve(null); }
    // The bridge's version comes from the interface's own module, which the page has already loaded.
    return import(new URL('../platform/protocol.generated.js', base).href).then(function (m) { return failedLane(command, m.DESKTOP_BRIDGE_VERSION); });
  }
  function failedLane(command, version) {
    var health = {phase: 'failed', ready: false, done: false, error: boot.error, monitor: false, hardMuted: false};
    switch (command) {
      case 'desktop_events': return {version: version, closeRequest: null, health: health, clock: null, events: [],
        receipts: {received: 0, voiceOn: 0, voiceOff: 0, lightOn: 0, lightOff: 0, moves: 0, resets: 0, dropped: 0, lastSequence: 0, lastAudioFrame: null, lastControlSeconds: null, producerClosed: false, fault: null}};
      case 'desktop_state': return {version: version, revision: 1, baseRevision: 0, full: true, changes: [{type: 'health', value: health}]};
      case 'desktop_meters': return {version: version, audioTime: 0, peak: 0, rms: 0, strips: [], inputs: null, drums: null, spectrum: null};
      default: throw Error(boot.error);
    }
  }
  function invoke(command, args) {
    if (boot.phase === 'failed') return failed(command);
    return load().then(function (h) { return h.invoke(command, args); }, function () { return failed(command); });
  }
  window.__NOTE_WEB_HOST__ = {
    // What this host cannot do: the interface leaves these out (capabilities.ts). The keyboard instruments, the pad,
    // the knobs, the Sound square, the volume and the visuals; the transport, the tempo, the click and the Tracks band
    // recording MIDI tracks and editing the timeline (docs/web/WEB-TIMELINE.md); the drum machine on the stock kits
    // (docs/web/WEB-DRUMS.md); the Mixer without its effects racks (docs/web/WEB-MIXER.md); Export MIDI as a download (docs/web/WEB-EXPORT.md).
    capabilities: {
      recording: true, tracks: true, trackEditing: true, files: false, exportAudio: false, exportMidi: true, audioSettings: false, assistant: false,
      drumKits: true, library: false, popOut: false, home: false, mixer: true, effects: false, chords: false,
      audioTracks: false, songs: false, songFiles: true, filmRecording: false, titleStrip: false, midiHardware: false,
      desktopApp: false
    },
    core: {invoke: invoke, waitForEvents: function (maxWaitMs) {
      return boot.phase === 'ready' && boot.host.waitForEvents ? boot.host.waitForEvents(maxWaitMs)
        : new Promise(function (resolve) { setTimeout(resolve, maxWaitMs); });
    }},
    performanceReport: function () { return boot.phase === 'ready' ? boot.host.performanceReport() : 'Audio ' + boot.phase; },
    ready: function () { return load(); },
    /** The boot's phase now: {phase: 'loading' | 'ready' | 'failed', error} (tests, tools). */
    get boot() { return {phase: boot.phase, error: boot.phase === 'failed' ? boot.error : null}; }
  };
  // A published play page always needs this host. Start it while the interface's modules load.
  // A rejected start already publishes failed health, including to UI callers that arrive later.
  if (meta) load().catch(function () {});
})();
