/* The stock suite as the packaged app's silent QA workflows see it. Injected after probe.js, ahead of any workflow, in
   an explicitly requested native QA run (src-tauri/src/main.rs). Its table is the engine's own: the app sets
   window.__noteSuiteSource from rust/instrument/src/suite.rs (SUITE, every stock instrument in the Sound panel's order, and
   MIGRATIONS, where each old id opens: its suite instrument and the player controls it starts at) just before this
   runs, so a retuned pad position never needs a second copy (tests/desktop-suite.cjs feeds it the same table read from
   suite.rs). Old songs open on the suite at the old sound's pad position; an old id chosen on purpose later (a
   workflow's setTrackInstrument, MCP) plays as it is, so a song saved with one reopens on the suite. */
(() => {
  if (window.__noteSuite) return;
  const source = window.__noteSuiteSource;
  if (!source || !Array.isArray(source.ids) || !source.migrations) throw Error('The app did not supply the suite table');
  const IDS = source.ids, MIGRATIONS = source.migrations;
  // As the engine publishes them: a track's controls name their instrument, values in name order.
  const sorted = values => Object.fromEntries(Object.entries(values).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
  // An old id the table opens at rest (no values, as the old Piano) has none: the engine clears the track's controls.
  const controls = id => (MIGRATIONS[id] && Object.keys(MIGRATIONS[id][1]).length
    ? {instrument: MIGRATIONS[id][0], values: sorted(MIGRATIONS[id][1])} : null);
  window.__noteSuite = {
    ids: IDS,
    migrations: MIGRATIONS,
    /** The suite instrument an id opens on (itself when it is not an old id). */
    to: id => (id != null && MIGRATIONS[id] ? MIGRATIONS[id][0] : id),
    /** The controls an old id opens with ({instrument, values}), or null (not an old id, or it opens at rest). */
    controls,
    /** Each track's own player controls as the engine publishes them (null: none). */
    trackControls: snapshot => (snapshot.soundFields?.tracks || []).map(t => t.controls || null),
    /** A record saved in one process as the next one reopens it: each track that names an old id plays its suite
        instrument, with its controls (when the record keeps them) at the old sound's pad position, or none (null)
        when the table opens it at rest. */
    reopened(expected) {
      if (!expected || !Array.isArray(expected.instruments)) return expected;
      const next = {...expected, instruments: expected.instruments.map(id => window.__noteSuite.to(id))};
      if (Array.isArray(expected.controls))
        next.controls = expected.controls.map((own, t) => {
          const id = expected.instruments[t];
          if (id === 'note-overtone-ii' && own?.instrument === id) return {...own, instrument: next.instruments[t]};
          return MIGRATIONS[id] ? controls(id) : own;
        });
      return next;
    },
  };
})();
