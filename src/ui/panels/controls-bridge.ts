/* Sound and Play in windows of their own (every desktop panel pops out). The two panels share one
   controller, sound-controls.ts, which renders their views (sound-panel.ts and play-panel.ts build them, with the ids it
   reads) from a host: the state and the actions of the instrument's choice, its character, its pad, Mute, the key, the
   tempo and the click. That host is the split:

     main window   serveControls() serves the host's state over two bridges (panel-bridge.ts): `sound` (the settings, the
                   instrument lists, the pad's controls, the square, Mute) and `play` (the tempo and the click, the key's
                   lists, the figure's beat and sounding notes); and runs a window's asks on the host's own objects
                   (instruments.select, the pad model, the engine, the click). It stays
                   the one owner: the docked panels keep running on the host itself, unchanged.
     panel window  remoteControls() builds the same controller (createSoundControls, createSoundPad, connectPlay) over a
                   remote host that reads the served state and asks for actions. Its views are built in the window's own
                   page from that state, never copied from the main window's page.

   A gesture in the window (the pad, a knob, the tempo's drag) shows at once in the window (the pad draws its own dot;
   a knob or the tempo keeps the value it was given until the main window has it, or for a moment), and reaches the main
   window as an ask at most once a frame (the latest value), so the engine follows as directly as it does docked. */
import {SIGNATURES, songMeter, type Signature} from '../time-signature.js';
import {soundView} from './sound-panel.js';
import {asGesture, handGesture} from '../hand.js';
import {serveBridge, bridgeClient} from '../panel-bridge.js';
import {createSoundControls} from '../sound-controls.js';
import type {TrackLevel, SoundControlsHost, SoundControls, ControlSettings, PlayerControlView, Instrument, Doc$} from '../sound-controls.js';
import {createSoundPad} from '../sound-pad.js';
import {DEFAULT_METRONOME_VOLUME} from '../../audio/click.js';
import {connectPlay} from './play-panel.js';
import {NoteInstruments} from '../../audio/audio-instruments.js';
import type {NoteDestination} from '../../core/note-bus.js';

/** The settings the two panels show and set. */
const SETTING_KEYS = ['instrument', 'attackMs', 'releaseMs', 'brightness', 'reverb', 'volume', 'rotary', 'organRegistration', 'organChorus',
  'scale', 'scaleMode', 'root', 'bpm'] as const;
/** The ones a window sets through `settings` (the rest have actions of their own: select, scale, mode, root, tempo). */
const PATCHED_KEYS: readonly string[] = ['attackMs', 'releaseMs', 'brightness', 'reverb', 'volume', 'rotary', 'organRegistration', 'organChorus'];
const PATCHED = {has: (k: string) => PATCHED_KEYS.includes(k), [Symbol.iterator]: () => PATCHED_KEYS[Symbol.iterator]()};
/** A value a window gave stands over the served one until the main window has it, or for this long. */
const HOLD_MS = 600;

interface LibraryState { list: {id: string; name: string; description: string; bundled?: boolean; origin?: string}[]; playable: Record<string, boolean>; word: Record<string, string> }
export interface SoundState {
  settings: Partial<ControlSettings>;
  level: TrackLevel;
  muted: boolean;
  instruments: Instrument[];
  library: LibraryState | null;
  /** The armed track's instrument's controls (null: none; absent model: false), and which instrument they are. */
  pad: PlayerControlView[] | null;
  padFor: string | null;
  /** Each listed instrument's controls as the armed track would show them playing it: what this window shows the moment
      an instrument is chosen here, before the main window has served the choice back. */
  padChoices: Record<string, PlayerControlView[]>;
  square: {position: [number, number] | null; ownRoom: boolean; moved?: boolean} | null;
}
export interface PlayState {
  tempo: number; range: {min: number; max: number}; click: boolean; clickVolume: number;
  scales: string[]; scaleLabels: Record<string, string>; rootNames: string[];
  /** The figure's live half: the click's beat (whole beats; null while silent), the bar's beats, the sounding pitches. */
  beat: number | null; signature: Signature; sounding: number[];
}

/** The main window's side: the host's state served, a window's asks run on the host's own objects. */
export function serveControls(o: {
  host: SoundControlsHost; controls: SoundControls;
  tempo(): number; range: {min: number; max: number}; clickOn(): boolean; clickVolume(): number; setClickVolume(percent: number): void; setTempo(bpm: number): void;
  clickBeat(): number | null;
  bus?: {subscribe(d: NoteDestination): () => void} | null;
  /** A Sound or Play window is open (while one is, the moving parts are published as they move). */
  floating(): boolean;
  /** Open a panel (the window's Set up…: Settings at Assistant). */
  open(id: string, page?: string): void;
}): void {
  const {host} = o, sounding = new Set<number>();
  const sound = serveBridge('sound', {
    state: (): SoundState => {
      const s = host.settings(), lib = host.library, list = lib?.list() || [];
      return {
        settings: Object.fromEntries(SETTING_KEYS.map(k => [k, s[k]])) as Partial<ControlSettings>,
        level: host.trackLevel(), muted: host.muted(),
        instruments: host.instruments.list.map(i => ({id: i.id, name: i.name, description: i.description, controls: [...i.controls]})),
        library: lib ? {list: list.map(r => ({id: r.id, name: r.name, description: r.description, bundled: r.bundled, origin: r.origin})),
          playable: Object.fromEntries(list.map(r => [r.id, lib.playable(r.id)])), word: Object.fromEntries(list.map(r => [r.id, lib.word(r.id)]))} : null,
        pad: host.pad?.controls()?.map(c => ({...c})) ?? null,
        padFor: host.pad?.instrument?.() ?? null,
        padChoices: Object.fromEntries(list.map(r => [r.id, host.pad?.controlsFor?.(r.id) ?? null]).filter(([, c]) => c)) as Record<string, PlayerControlView[]>,
        square: host.square ? {position: host.square.position(), ownRoom: host.square.ownRoom(), moved: host.square.moved()} : null,
      };
    },
    actions: acts({
      select: (id: string) => {
        if (typeof id !== 'string') return;
        window.dispatchEvent(new Event('note-manual-instrument'));
        host.selectInstrument(id);
      },
      trackLevel: (channel: string, db: number) => { host.setTrackLevel(channel, db); },
      muted: (on: boolean) => { host.setMuted(!!on); host.refresh(); },
      // A gesture's moves carry the instrument they were made on (sound-controls.ts): the pad model drops one made on
      // another instrument's control than the track now plays.
      pad: (values: Record<string, number>, forInstrument: string | undefined, channel: string, held?: boolean) => { if (channel === host.trackLevel().channel && values && typeof values === 'object') host.pad?.set(values, typeof forInstrument === 'string' ? forInstrument : undefined, held === true); },
      padLetGo: () => { host.pad?.letGo?.(); },
      squareMove: (x: number, y: number, channel: string, instrument: string) => {
        if (channel === host.trackLevel().channel && instrument === host.settings().instrument) host.square?.move(Number(x), Number(y));
      },
      squareReset: () => { host.square?.reset(); },
      settings: (patch: Record<string, unknown>, gesture?: number) => asGesture(gesture, () => {
        const s = host.settings(); let now = false;
        for (const [k, v] of Object.entries(patch || {})) {
          if (!PATCHED.has(k) || s[k] === v || (k === 'volume' && v !== 1)) continue;
          s[k] = v;
          if (k === 'reverb') host.engine.setReverb(Number(v));
          else if (k === 'volume') host.engine.setVolume(Number(v));
          else if (k === 'rotary') { host.engine.setRotary(String(v)); now = true; }
          else if (k === 'organChorus') { host.engine.setOrganChorus(String(v)); now = true; }
          else if (k === 'organRegistration') now = true;
        }
        host.save();
        // A choice renders at once; a knob's turn renders (the docked view, parked) once it rests.
        if (now) host.refresh(); else refreshSoon();
      }),
      open: (id: string, page?: string) => { if (id === 'settings') o.open(id, typeof page === 'string' ? page : undefined); },
    }),
  });
  const play = serveBridge('play', {
    state: (): PlayState => {
      const beat = o.clickBeat();
      return {
        tempo: Math.round(o.tempo()), range: o.range, click: o.clickOn(), clickVolume: o.clickVolume(),
        scales: host.scales, scaleLabels: host.scaleLabels, rootNames: [...host.rootNames],
        beat: beat == null ? null : Math.floor(beat * 2) / 2, signature: songMeter.value(), sounding: [...sounding].sort((a, b) => a - b),
      };
    },
    actions: acts({
      scale: (v: string) => { if (host.scales.includes(v)) host.setScale(v); },
      scaleMode: (v: string) => { if (v === 'scale' || v === 'chromatic') host.setScaleMode(v); },
      root: (n: number) => { const r = Math.round(Number(n)); if (r >= 0 && r < 12) host.setRoot(r); },
      signature: (v: Signature) => { if (SIGNATURES.includes(v)) songMeter.set(v); },
      clickTap: () => { host.click.tap(); },
      tapTempo: () => { host.click.tapTempo(); },
      /** The tempo's drag: a request, shown at once (as the docked drag's). */
      tempo: (bpm: number, gesture?: number) => {
        if (Number.isFinite(Number(bpm))) asGesture(gesture, () => host.click.requestTempo(host.clampTempo(Math.round(Number(bpm)))));
      },
      clickVolume: (percent: number) => o.setClickVolume(percent),
      /** A typed tempo, or the window's arrows. */
      setTempo: (bpm: number, gesture?: number) => {
        if (Number.isFinite(Number(bpm))) asGesture(gesture, () => o.setTempo(host.clampTempo(Math.round(Number(bpm)))));
      },
      save: () => { host.save(); },
    }),
  });
  const changed = () => { sound.changed(); play.changed(); };
  let soon = 0;
  function refreshSoon(): void { clearTimeout(soon); soon = window.setTimeout(() => host.refresh(), 150); }
  // Whatever renders the panels changes what is served; the pad, the square and the library say so themselves.
  o.controls.onRender(changed);
  window.addEventListener('note-mixer', () => sound.changed());
  host.pad?.onChange(() => sound.changed());
  host.square?.onChange(() => sound.changed());
  o.bus?.subscribe({name: 'play-window',
    lightOn(_note, event) { sounding.add(event.midi); if (o.floating()) play.changed(); },
    lightOff(_note, midi) { if (sounding.delete(midi) && o.floating()) play.changed(); }} as NoteDestination);
  // The tempo, the click and its beat have no event here: read while a window shows them (a timer: the main window may be
  // behind the panel's, where frames are throttled).
  window.setInterval(() => { if (o.floating()) changed(); }, 50);
}

/** A table of actions as panel-bridge.ts takes them. */
function acts<T extends Record<string, (...args: never[]) => void>>(t: T): Record<string, (...args: never[]) => void> { return t; }

/** A panel window's side: the Sound and Play panels' controller over a remote host. Call once, in a Sound or Play window. */
export function remoteControls(doc: Document = document): {controls: SoundControls} {
  const browse = bridgeClient<string>('instrumentBrowse');
  soundView?.browse(browse.state() || '');
  browse.subscribe(id => soundView?.browse(id || ''));
  const sb = bridgeClient<SoundState>('sound'), pb = bridgeClient<PlayState>('play');
  const sound = () => sb.state(), play = () => pb.state();
  const now = () => performance.now();

  // ===== The asks: a gesture's latest value at most once a frame; any other ask sends what waits first, so the order holds.
  const waiting = new Map<string, {bridge: typeof sb | typeof pb; action: string; args: unknown[]}>();
  let frame = 0, fallback = 0, settle = 0;
  const flush = () => { cancelAnimationFrame(frame); clearTimeout(fallback); frame = fallback = 0; for (const w of waiting.values()) w.bridge.ask(w.action, ...(w.args as never[])); waiting.clear(); };
  const later = (bridge: typeof sb | typeof pb, action: string, key: string, args: unknown[]) => {
    waiting.set(key, {bridge, action, args});
    // A frame, or (a window whose frames are held back) a frame's time.
    if (!frame) { frame = requestAnimationFrame(flush); fallback = window.setTimeout(flush, 32); }
  };
  // A choice shows here at once; should the main window not take it (its state does not move), everything is drawn
  // again from what it serves once the ask has had its time.
  const ask = (bridge: typeof sb | typeof pb, action: string, ...args: unknown[]) => {
    flush(); bridge.ask(action, ...(args as never[]));
    clearTimeout(settle); settle = window.setTimeout(() => { drawnKey = rangeKey = ''; following(); }, HOLD_MS + 50);
  };

  // ===== The settings: the served ones, with what this window set standing over them until the main window has it.
  const local = {} as ControlSettings, held = new Map<string, {v: unknown; at: number}>();
  let sent: Record<string, unknown> = {};
  function mergeSettings(): void {
    const s = sound()?.settings || {}, t = now();
    for (const k of SETTING_KEYS) {
      const h = held.get(k), v = (s as Record<string, unknown>)[k];
      if (h && (v === h.v || t - h.at > HOLD_MS)) held.delete(k);
      if (!held.has(k) && v !== undefined) (local as Record<string, unknown>)[k] = v;
    }
    sent = {...local};
  }
  function save(): void {
    const patch: Record<string, unknown> = {};
    for (const k of PATCHED) if (local[k] !== sent[k]) { patch[k] = local[k]; held.set(k, {v: local[k], at: now()}); }
    sent = {...local};
    if (!Object.keys(patch).length) return;
    const w = waiting.get('settings');
    later(sb, 'settings', 'settings', [{...(w?.args[0] as object || {}), ...patch}, handGesture()]);
  }

  // ===== The pad and the square: the served controls, a value this window gave standing until the main window has it.
  // The controls are always the instrument this window shows as chosen: one chosen here is shown at once with its own
  // controls (padChoices), never the previous instrument's under its name while the main window catches up; a move made
  // on one instrument's control is sent as that instrument's, and dropped here and there should it no longer play.
  const padHeld = new Map<string, {v: number; at: number}>(), padFns = new Set<() => void>(), squareFns = new Set<() => void>();
  const channel = () => sound()?.level.channel ?? '';
  let squareHeld: {channel: string; instrument: unknown; p: [number, number]; at: number} | null = null, heldFor: string | null = null;
  /** The instrument whose controls show: the one chosen here while the main window has not served it, else the served one. */
  const padInstrument = (): string | null => held.has('instrument') ? String(local.instrument) : sound()?.padFor ?? null;
  const padTarget = () => channel() + ':' + padInstrument();
  const pad = {
    controls(): PlayerControlView[] | null {
      const s = sound(); if (!s) return null;
      const id = padInstrument(), c = id === (s.padFor ?? null) ? s.pad : id ? s.padChoices?.[id] ?? null : null;
      if (!c) return null;
      if (heldFor !== padTarget()) { padHeld.clear(); heldFor = padTarget(); }
      return c.map(k => padHeld.has(k.name) ? {...k, value: padHeld.get(k.name)!.v} : k);
    },
    instrument: () => padInstrument() ?? '',
    controlsFor: (id: string) => sound()?.padChoices?.[id] ?? null,
    set(values: Record<string, number>, forInstrument?: string, down?: boolean) {
      const id = padInstrument();
      if (forInstrument && id && forInstrument !== id) return;
      if (heldFor !== padTarget()) { padHeld.clear(); heldFor = padTarget(); }
      const t = now(); for (const [k, v] of Object.entries(values)) padHeld.set(k, {v, at: t});
      const w = waiting.get('pad'), same = w && w.args[1] === (id ?? undefined) && w.args[2] === channel();
      later(sb, 'pad', 'pad', [{...(same ? w!.args[0] as object : {}), ...values}, id ?? undefined, channel(), down === true]);
      for (const fn of [...padFns]) fn();
    },
    letGo() { ask(sb, 'padLetGo'); },
    onChange(fn: () => void) { padFns.add(fn); },
  };
  const square = {
    position: (): [number, number] | null => squareHeld?.p ?? sound()?.square?.position ?? null,
    move(x: number, y: number) { squareHeld = {p: [x, y], at: now(), channel: channel(), instrument: local.instrument};
      later(sb, 'squareMove', 'square', [x, y, squareHeld.channel, squareHeld.instrument]); },
    ownRoom: () => !!sound()?.square?.ownRoom,
    moved: () => !!sound()?.square?.moved,
    reset() { ask(sb, 'squareReset'); },
    onChange(fn: () => void) { squareFns.add(fn); },
  };

  // ===== The tempo and the click: the served ones; the window's drag shows its own value until the main window has it.
  let tempoHeld: {v: number; at: number} | null = null, mutedHeld: {v: boolean; at: number} | null = null;
  let volumeHeld: {v: number; at: number} | null = null, lastVolume: number | undefined;
  const volume = () => volumeHeld?.v ?? play()?.clickVolume ?? DEFAULT_METRONOME_VOLUME;
  const volumeListeners = new Set<() => void>();
  let settleVolume = 0;
  const tempo = () => tempoHeld?.v ?? play()?.tempo ?? 120;
  function paintTempo(): void {
    const shown = String(Math.round(tempo()));
    const figure = doc.getElementById('bpm-num'), win = doc.getElementById('bpm-display');
    if (figure && figure.textContent !== shown) figure.textContent = shown;
    if (win && win.getAttribute('aria-valuenow') !== shown) win.setAttribute('aria-valuenow', shown);
  }
  function paintClick(): void {
    const on = !!play()?.click, b = doc.getElementById('metro-toggle');
    if (b && b.getAttribute('aria-pressed') !== String(on)) { b.classList.toggle('on', on); b.setAttribute('aria-pressed', String(on)); }
  }
  const range = () => play()?.range || {min: 40, max: 220};
  const clamp = (bpm: number) => Math.max(range().min, Math.min(range().max, bpm));

  // ===== The host the controller runs on in this window.
  let heldLevel: (TrackLevel & {at: number}) | null = null;
  const host: SoundControlsHost = {
    trackLevel() {
      const current = sound()?.level ?? {channel: '', db: 0};
      return heldLevel && current.channel === heldLevel.channel && now() - heldLevel.at < HOLD_MS ? heldLevel : current;
    },
    setTrackLevel(channel, db) {
      if (channel !== sound()?.level.channel) return;
      heldLevel = {channel, db, at: now()};
      later(sb, 'trackLevel', 'trackLevel', [channel, db]);
      clearTimeout(settle); settle = window.setTimeout(() => { drawnKey = rangeKey = ''; following(); }, HOLD_MS + 50);
    },
    document: doc as unknown as Doc$,
    settings: () => local,
    save,
    refresh: () => { if (ready()) controls.render(); },
    instruments: {
      get list() { return sound()?.instruments || []; },
      resolve: (id: string) => sound()?.instruments.find(i => i.id === id) || (() => { try { return NoteInstruments.resolve(id); } catch (_) { return {id, name: id, description: '', controls: []}; } })(),
      releaseTime: (id: string, value: number) => { try { return NoteInstruments.releaseTime(id, value); } catch (_) { return value / 1000; } },
    },
    // A choice shows at once here (held until the main window has it), as it does docked.
    selectInstrument: id => { local.instrument = id; held.set('instrument', {v: id, at: now()}); ask(sb, 'select', id); controls.render(); },
    library: {
      list: () => sound()?.library?.list || [],
      playable: id => !!sound()?.library?.playable[id],
      word: id => sound()?.library?.word[id] || '',
    },
    pad, square,
    muted: () => mutedHeld && now() - mutedHeld.at < HOLD_MS ? mutedHeld.v : !!sound()?.muted,
    setMuted: v => { mutedHeld = {v: !!v, at: now()}; ask(sb, 'muted', v); controls.render(); },
    // The engine's settings go with the patch (save): the main window sets each on its engine.
    engine: {setReverb() {}, setVolume() {}, setRotary() {}, setOrganChorus() {}},
    get scales() { return play()?.scales || []; },
    get scaleLabels() { return play()?.scaleLabels || {}; },
    get rootNames() { return play()?.rootNames || []; },
    setScale: v => { (local as Record<string, unknown>).scale = v; held.set('scale', {v, at: now()}); ask(pb, 'scale', v); controls.render(); },
    setScaleMode: v => { local.scaleMode = v; held.set('scaleMode', {v, at: now()}); ask(pb, 'scaleMode', v); controls.render(); },
    setRoot: r => { local.root = r; held.set('root', {v: r, at: now()}); ask(pb, 'root', r); controls.render(); },
    click: {
      tap: () => { ask(pb, 'clickTap'); },
      tapTempo: () => { ask(pb, 'tapTempo'); },
      showTempo: paintTempo,
      requestTempo: bpm => { tempoHeld = {v: bpm, at: now()}; paintTempo(); later(pb, 'tempo', 'tempo', [bpm, handGesture()]); },
      tempo,
    },
    clampTempo: clamp,
  };
  const ready = () => !!sound() && !!play();
  const controls = createSoundControls(host);
  const padEl = doc.getElementById('sound-pad');
  if (padEl) createSoundPad(padEl, pad, channel);

  // Play's own half: Tap, the tempo's typed entry (Return or a click on the window), its arrows, and the figure's beat and
  // sounding notes (a bus of its own, fed from the served pitches).
  const lights = new Set<NoteDestination>();
  songMeter.bind({get meter() { return play()?.signature; }, setMeter: v => { ask(pb, 'signature', v); }});
  connectPlay({tapTempo: () => { ask(pb, 'tapTempo'); }, get tempo() { return tempo(); },
    setTempo: bpm => { tempoHeld = {v: clamp(Math.round(bpm)), at: now()}; paintTempo(); ask(pb, 'setTempo', bpm, handGesture()); },
    get metronomeVolume() { return volume(); },
    set metronomeVolume(percent: number) {
      volumeHeld = {v: percent, at: now()};
      lastVolume = percent;
      later(pb, 'clickVolume', 'clickVolume', [percent]);
      // An immediate edit in the main window can supersede this drag before it echoes.
      // Identical snapshots are suppressed, so reconcile even if no further state arrives.
      clearTimeout(settleVolume);
      settleVolume = window.setTimeout(() => following(), HOLD_MS + 50);
    },
    onMetronomeVolume(fn) { volumeListeners.add(fn); return () => { volumeListeners.delete(fn); }; },
    get clickBeat() { return play()?.beat ?? null; }},
  // The range as served when the tempo is typed (not as it stood when this window connected).
  {get min() { return range().min; }, get max() { return range().max; }}, doc, {subscribe(d) { lights.add(d); return () => { lights.delete(d); }; }});
  doc.getElementById('bpm-display')?.addEventListener('keydown', event => {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault(); host.click.requestTempo(clamp(Math.round(tempo()) + (event.key === 'ArrowUp' ? 1 : -1)));
  });

  // ===== Following the main window: render what changed.
  let drawnKey = '', rangeKey = '', padKey = '', squareKey = '', shownSounding: number[] = [];
  function follow(): void {
    if (!ready()) return;
    const s = sound()!, p = play()!, t = now();
    mergeSettings();
    if (heldLevel && (s.level.channel !== heldLevel.channel || Math.abs(s.level.db - heldLevel.db) < 1e-5 || t - heldLevel.at >= HOLD_MS)) heldLevel = null;
    controls.renderLevel();
    for (const [k, h] of padHeld) { const v = s.level.channel + ':' + s.padFor === heldFor ? s.pad?.find(c => c.name === k)?.value : undefined; if (v === h.v || t - h.at > HOLD_MS) padHeld.delete(k); }
    if (squareHeld && (squareHeld.channel !== s.level.channel || squareHeld.instrument !== local.instrument || t - squareHeld.at > HOLD_MS || (s.square?.position && Math.abs(s.square.position[0] - squareHeld.p[0]) < 1e-6 && Math.abs(s.square.position[1] - squareHeld.p[1]) < 1e-6))) squareHeld = null;
    if (mutedHeld && s.muted === mutedHeld.v) mutedHeld = null;
    if (volumeHeld && (p.clickVolume === volumeHeld.v || t - volumeHeld.at > HOLD_MS)) volumeHeld = null;
    if (volume() !== lastVolume) { lastVolume = volume(); for (const fn of volumeListeners) fn(); }
    if (tempoHeld && (p.tempo === Math.round(tempoHeld.v) || t - tempoHeld.at > HOLD_MS)) tempoHeld = null;
    // Everything the controller renders but the pad's values, the square's point and the player's moments.
    // A knob's value renders here unless this window holds one (its own turn shows already).
    const ranges = JSON.stringify([...PATCHED].map(k => (s.settings as Record<string, unknown>)[k]));
    if (ranges !== rangeKey && ![...PATCHED].some(k => held.has(k))) { rangeKey = ranges; drawnKey = ''; }
    const key = JSON.stringify([Object.fromEntries(Object.entries(s.settings).filter(([k]) => !PATCHED.has(k))), held.size, s.muted, s.instruments, s.library, s.padFor, s.pad?.map(c => [c.name, c.label, c.poles, c.readout, c.default]) ?? null, s.square?.ownRoom, !!s.square?.position,
      p.scales, p.rootNames]);
    if (key !== drawnKey) { drawnKey = key; controls.render(); }
    const pk = JSON.stringify([s.level.channel, s.padFor, s.pad?.map(c => c.value) ?? null]);
    if (pk !== padKey) { padKey = pk; for (const fn of [...padFns]) fn(); }
    const sk = JSON.stringify([s.level.channel, s.settings.instrument, s.square?.position ?? null, !!s.square?.moved]);
    if (sk !== squareKey) { squareKey = sk; for (const fn of [...squareFns]) fn(); }
    paintTempo(); paintClick();
    // The figure's sounding notes, as the bus lights them.
    const next = p.sounding || [];
    for (const m of next) if (!shownSounding.includes(m)) for (const d of lights) d.lightOn?.(null as never, {midi: m} as never);
    for (const m of shownSounding) if (!next.includes(m)) for (const d of lights) d.lightOff?.(null as never, m as never);
    shownSounding = next;
  }
  const following = () => { try { follow(); } catch (error) { console.warn('The window could not follow the main window\'s controls.', error); (window as {__controlsError?: string}).__controlsError = String((error as Error)?.stack || error); } };
  sb.subscribe(following); pb.subscribe(following);
  following();
  return {controls};
}
