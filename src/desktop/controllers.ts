// The main window alone runs controller actions. Only live native events
// enter here, never scene replays or a second copy from a floating panel.
import type {Instrument} from '../core/instrument.js';
import type {Looper} from '../record/note-looper.js';
import type {TransportApi} from '../ui/transport-ui.js';
import {isGlide, knobWords, type SoundControlsHost} from '../ui/sound-controls.js';
import type {NativeEvent} from '../platform/protocol.generated.js';
import {inPass, phaseOf, runs} from '../record/transport-phase.js';
import {serveBridge} from '../ui/panel-bridge.js';
import {savedPositions, soundView} from '../ui/panels/sound-panel.js';
import {responses, velocityTable} from './velocity.js';
import {desktopSend, snapshot, subscribe, subscribeEvents} from './client.js';
import {FADER, fmtDb, fmtPan} from '../ui/kit.js';
import {targetLabel, controllerShortcuts, direction, relativeTicks, relativeLevel, isMini, binding, loadMap, saveMap, Pickup, continuous, isTarget, mackie,
  type Mode, type Target, type ControllerView, type Profile} from './controller-map.js';

export function connectControllers(instrument: Instrument, host: SoundControlsHost, looper: Looper,
  transport: TransportApi, say: (line: string) => void) {
  // Every open keyboard, by its connection handle, each with its own saved
  // settings. `shown` is the one last played: the panel's controls are its.
  type Keyboard = {handle: number; device: {id: string; name: string}; key: string; mini: boolean; profile: Profile};
  const keyboards = new Map<number, Keyboard>();
  const none = loadMap('');
  let shown: Keyboard | null = null;
  let monitor = '', result = '', learning: Target | null = null, mode: Mode = 'absolute';
  let watching = false, timeout = 0;
  let touchError = '', revision = 0;
  let measuring = false, strike: number | null = null;
  function applyTouch(k: Keyboard, amount: number, save: boolean, usingCustom = false) {
    if (!Number.isInteger(amount) || amount < 0 || amount > 100) return;
    const ticket = ++revision;
    touchError = '';
    void desktopSend({type: 'midiVelocity', device: k.device, curve: velocityTable(amount)}).then(() => {
      if (!save) return;
      if (ticket !== revision) return;
      k.profile = {...k.profile, touch: amount, usingCustom, custom: usingCustom ? amount : k.profile.custom};
      if (!saveMap(k.key, k.profile)) touchError = 'Applied for this session only. Could not save.';
      bridge.changed();
    }, () => {
      if (ticket !== revision) return;
      touchError = 'Could not apply the velocity curve. Try again.';
      bridge.changed();
    });
  }
  const pickup = new Pickup();
  let lastHint = '', hintAt = -Infinity;
  // Pickup re-arms when the track or its instrument changes. `wrote` is what a knob just set: the published
  // state can trail a sweep by a poll, which must not let go of it.
  let armedOn = '', wrote: {source: string; name: string; value: number; at: number} | null = null;
  const rearm = () => { pickup.clear(); wrote = null; };
  function hintFor(label: string, position: number, current: number): string {
    const hint = label + ' · move ' + (position < current ? 'up' : 'down') + ' to ' + Math.round(current * 127);
    const now = performance.now();
    if (lastHint !== hint || now - hintAt > 1500) say(hint);
    lastHint = hint; hintAt = now;
    return hint;
  }
  let choice = '', slot = -1, context = '';
  const browseBridge = serveBridge('instrumentBrowse', {state: () => choice, actions: {}});
  function browse(id: string) {
    if (choice === id) return;
    choice = id;
    soundView?.browse(id);
    browseBridge.changed();
  }
  let playing = '';
  function display(browsing: boolean, label: string) {
    const k = [...keyboards.values()].find(k => k.mini);
    if (!k) return;
    const name = label.normalize('NFKD').replace(/[\u0300-\u036f]/g, '').slice(0, 20);
    void desktopSend({type: 'midiDisplay', device: k.device, browsing, name}).catch(() => {});
  }
  function clearBrowse() { browse(''); playing = ''; }
  window.addEventListener('note-manual-instrument', clearBrowse);
  const down = new Set<string>();
  function cancel() {
    const wasLearning = learning;
    learning = null;
    if (wasLearning) keyboards.forEach(routeModulation);
    window.clearTimeout(timeout);
  }
  // Timestamp CC1 alongside keys in the native recorder, but only on
  // channels where it actually drives the Sound pad's vertical axis.
  function routeModulation(k: Keyboard) {
    let channels = 0;
    for (let i = 0; i < 16; i++) {
      const route = binding(k.profile, k.mini, i, 1);
      if (!learning && route?.target === 'pad_y' && route.mode === 'absolute') channels |= 1 << i;
    }
    void desktopSend({type: 'midiModulation', device: k.device, channels}).catch(() => {});
  }
  function commit(k: Keyboard | null, next: Profile) {
    if (!k || !saveMap(k.key, next)) { result = 'Could not save mapping'; return; }
    clearBrowse();
    k.profile = next;
    routeModulation(k);
    down.clear();
    pickup.clear();
    result = 'Mapping saved';
  }
  function learn(target: Target, kind: Mode) {
    cancel();
    if (!shown) { say('Connect a MIDI keyboard in Settings'); return; }
    if (!isTarget(target)) return;
    mode = kind === 'relative' ? kind : 'absolute';
    learning = target;
    keyboards.forEach(routeModulation);
    result = 'Move a control';
    say('Move a MIDI control · ' + targetLabel(target));
    timeout = window.setTimeout(() => { cancel(); result = 'Learn timed out'; bridge.changed(); }, 20000);
    bridge.changed();
  }
  controllerShortcuts(target => learn(target, 'absolute'));
  const bridge = serveBridge('controllers', {
    state: (): ControllerView => {
      const k = shown, profile = k?.profile ?? none;
      return {device: k?.device.name ?? '', mini: !!k?.mini, factory: profile.factory,
        monitor, result, learning, assignments: profile.bindings,
        touch: profile.touch, custom: profile.custom, usingCustom: profile.usingCustom,
        touchError, strike, port: k?.key ?? ''};
    },
    actions: {
      touch(amount: number) {
        if (shown && responses.some(p => p.value === amount)) applyTouch(shown, amount, true);
      },
      custom(amount: number, port: string) {
        const k = [...keyboards.values()].find(k => k.key === port);
        if (k) applyTouch(k, amount, true, true);
      },
      channel(channel: number | null) {
        const k = shown;
        if (!k || !(channel === null || Number.isInteger(channel) && channel >= 0 && channel < 16)) return;
        k.profile = {...k.profile, channel};
        saveMap(k.key, k.profile);
        void desktopSend({type: 'midiChannel', device: k.device, channel}).catch(() => {});
      },
      measure(on: boolean) { measuring = !!on; strike = null; },
      watch(on: boolean) { watching = on; if (!on) cancel(); },
      learn,
      cancel() { cancel(); result = ''; },
      forget(target: Target) {
        cancel();
        const profile = shown?.profile ?? none;
        commit(shown, {...profile, bindings: Object.fromEntries(Object.entries(profile.bindings).filter(([, b]) => b.target !== target))});
      },
      factory(on: boolean) { cancel(); commit(shown, {...(shown?.profile ?? none), factory: !!on}); }
    }
  });
  function syncDevices() {
    const inputs = snapshot.midi.inputs;
    let changed = false;
    for (const [handle, k] of keyboards) {
      if (inputs.some(i => i.handle === handle && i.id === k.device.id && i.name === k.device.name)) continue;
      keyboards.delete(handle);
      for (const source of down) if (source.startsWith(handle + ':')) down.delete(source);
      changed = true;
    }
    for (const input of inputs) {
      if (keyboards.has(input.handle)) continue;
      const device = {id: input.id, name: input.name}, key = JSON.stringify([input.id, input.name]);
      const unique = snapshot.midi.devices.filter(d => d.name === input.name).length === 1;
      const k: Keyboard = {handle: input.handle, device, key, mini: isMini(input.name), profile: loadMap(key, unique ? input.name : '')};
      keyboards.set(input.handle, k);
      routeModulation(k);
      applyTouch(k, k.profile.touch, false, k.profile.usingCustom);
      if (k.profile.channel !== undefined) void desktopSend({type: 'midiChannel', device, channel: k.profile.channel}).catch(() => {});
      changed = true;
    }
    if (changed) {
      pickup.clear(); revision++; touchError = '';
      if (!keyboards.size) cancel();
      if (![...keyboards.values()].some(k => k.mini)) { clearBrowse(); context = ''; slot = -1; }
    }
    const next = keyboards.get(snapshot.midi.current) ?? (shown && keyboards.get(shown.handle)) ?? keyboards.values().next().value ?? null;
    if (next !== shown) {
      shown = next; touchError = ''; strike = null; monitor = result = '';
      changed = true;
    }
    if (changed) bridge.changed();
  }
  function sync() {
    syncDevices();
    const active = snapshot.audio?.instrument;
    const on = looper.armed + '/' + (host.pad?.instrument?.() ?? active);
    if (on !== armedOn) { armedOn = on; rearm(); }
    if (choice && (context !== looper.armed + '/' + active || inPass(phaseOf(snapshot.audio?.loop?.state)))) browse('');
    if (playing && active === playing) {
      const sound = (host.library?.list() || []).find(s => s.id === active) || host.instruments.list.find(s => s.id === active);
      playing = '';
      if (sound) display(false, sound.name);
    }
  }
  subscribe(sync);
  function move(target: Target, value: number, kind: Mode, source: string) {
    const active = looper.armed;
    const relative = kind === 'relative';
    const scale = (n: number) => relative ? Math.max(0, Math.min(1, n + relativeTicks(value) / 200)) : value / 127;
    const controls = host.pad?.controls() || [];
    const control = controls.find(c => c.name === target) || (target === 'glide' ? controls.find(isGlide) : undefined);
    if (control && host.pad) {
      const position = scale(control.value);
      const name = control.name, id = host.pad.instrument?.();
      let current = control.value;
      // The mod wheel is momentary: it answers at once. An absolute knob or strip waits until it passes the
      // value, as Master and pan do.
      if (!relative && !/:\d+\/1$/.test(source)) {
        // With the wheel up, pad Y is heard above the setting the knob moves.
        if (name === 'pad_y' && snapshot.midi.modulation > 0)
          current = snapshot.soundFields?.tracks[active]?.controls?.values?.pad_y ?? control.default;
        if (wrote && wrote.source === source && wrote.name === name && performance.now() - wrote.at < 600) current = wrote.value;
        if (!pickup.accepts(source + '/' + active + '/' + id + '/' + name, position, current, position))
          return hintFor(knobWords(control.label).name, position, current);
        wrote = {source, name, value: position, at: performance.now()};
      }
      if (position !== current) host.pad.set({[name]: position}, id);
      return knobWords(control.label).name + ' ' + Math.round(position * 100) + '%';
    }
    const fixed = /^(track(\d+)|master)-(level|pan|high|mid|low)$/.exec(target);
    if (!fixed && !/^(level[1-4]?|pan|master)$/.test(target)) return 'Unavailable on this sound';
    // The four physical faders follow the armed bank. A learned Mixer
    // control stays on the exact channel selected with Option-click.
    const index = fixed ? Number(fixed[2]) : target.startsWith('level') && target.length > 5
      ? Math.floor(active / 4) * 4 + Number(target.slice(5)) - 1 : active;
    const master = target === 'master' || fixed?.[1] === 'master';
    if (!master && (index < 0 || index >= (looper.tracksInUse ?? looper.tracks))) return 'Track ' + (index + 1) + ' is empty';
    const channel = master ? 'master' : 'track' + index;
    const strip = instrument.mixer.get(channel);
    const param = fixed ? fixed[3] as keyof typeof strip : target === 'pan' ? 'pan' : 'level';
    const range = param === 'pan' ? 1 : 12;
    const current = param === 'level' ? FADER.posOf(strip.level) / 1000 : ((strip[param] ?? 0) / range + 1) / 2;
    const position = scale(current);
    const label = (master ? 'Master' : 'Track ' + (index + 1)) + (param === 'level' ? '' : ' ' + param);
    // Bank faders and fixed track faders follow the hardware from the first
    // packet. Never use the last published mix as a gate on an absolute move.
    // Keep pickup for Master, the shared armed-track knob, pan and EQ.
    const direct = !master && param === 'level' && target !== 'level';
    const n = param === 'level'
      ? (relative ? relativeLevel(strip.level, relativeTicks(value)) : Math.round(FADER.dbOf(position * 1000) * 10) / 10 || 0)
      : Math.abs(position - .5) < .005 ? 0 : (position * 2 - 1) * range;
    if (!relative && !direct) {
      // At unity several MIDI steps round to the same 0.0 dB. Compare the
      // next readback to the value actually written, not the raw CC step.
      const expected = param === 'level' ? FADER.posOf(n) / 1000 : (n / range + 1) / 2;
      if (!pickup.accepts(source + '/' + channel + '/' + target, position, current, expected)) {
        return hintFor(label, position, current);
      }
    }
    if (strip[param] !== n) instrument.mixer.set(channel, {[param]: n});
    return label + ' ' + (param === 'pan' ? fmtPan(n) : fmtDb(n) + ' dB');
  }
  function action(target: Target, value: number, kind: Mode, source: string): string {
    if (target === 'none') return '';
    if (continuous(target)) return move(target, value, kind, source);
    const dial = target === 'browse' || target === 'presets';
    if (!dial) {
      if (!value) { down.delete(source); return result; }
      if (down.has(source)) return result;
      down.add(source);
    }
    const id = host.pad?.instrument?.() || host.settings().instrument;
    const phase = phaseOf(snapshot.audio?.loop?.state);
    const locked = inPass(phase) || transport.preparing();
    const key = looper.armed + '/' + id;
    if (key !== context) { context = key; browse(''); slot = -1; }
    const step = direction(value);
    if (dial && !step) return result;
    if (target === 'browse' || target === 'select') {
      if (locked) return 'Finish recording first';
      const library = host.library?.list() || [];
      const stock = library.filter(s => s.bundled);
      const sounds = [...(stock.length ? stock : host.instruments.list), ...library.filter(s => !s.bundled && host.library?.playable(s.id))];
      if (!sounds.length) return 'No instruments';
      if (dial) {
        const index = Math.max(0, sounds.findIndex(s => s.id === (choice || id)));
        const sound = sounds[(index + step + sounds.length) % sounds.length];
        playing = ''; browse(sound.id); display(true, sound.name); say(sound.name + ' · click to select'); return sound.name;
      }
      const sound = sounds.find(s => s.id === choice);
      if (!sound) return 'Turn to browse';
      browse('');
      if (id !== sound.id) {
        playing = sound.id;
        host.selectInstrument(sound.id);
      } else display(false, sound.name);
      say(sound.name); return sound.name;
    }
    if (target === 'presets' || target === 'recall') {
      const saved = savedPositions(id, host.pad?.controls() || []);
      const available = saved.flatMap((p, i) => p ? [i] : []);
      if (!available.length) { say('No saved presets for this sound'); return 'No presets'; }
      if (dial || !available.includes(slot)) {
        const at = available.indexOf(slot);
        slot = available[at < 0 ? (step < 0 ? available.length - 1 : 0) : (at + step + available.length) % available.length];
      }
      if (!dial) { rearm(); host.pad?.set(saved[slot]!, id); }
      const line = 'Preset ' + (slot + 1) + (dial ? ' · Shift-click to recall' : '');
      say(line); return line;
    }
    if (target === 'next' || target === 'previous') {
      if (locked) return 'Finish recording first';
      const count = looper.tracksInUse ?? looper.tracks;
      if (count) looper.arm((looper.armed + (target === 'next' ? 1 : -1) + count) % count);
    } else if (target === 'play' && !runs(phase) && !locked) transport.transport('playStop');
    else if (target === 'stop' && (runs(phase) || transport.preparing())) transport.transport('playStop');
    else if (target === 'record') transport.transport('record');
    else if (target === 'loop') transport.toggleLoop();
    else if (target === 'click') instrument.toggleMetronome();
    return targetLabel(target);
  }
  function receive(k: Keyboard, event: NativeEvent) {
    const {mini} = k;
    if (event.type === 'control' && !event.program) {
      const {number, channel, value} = event;
      const control = channel + '/' + number, source = k.handle + ':' + control;
      monitor = 'Ch ' + (channel + 1) + ' · CC ' + number + ' · ' + value;
      if (mini && (number === 114 || number === 112) && value === 64) return;
      if (learning) {
        if (number >= 120 || number === 64 || (mini && number === 9)) return;
        const target = learning;
        cancel();
        commit(k, {...k.profile, bindings: {...k.profile.bindings, [control]: {target, mode}}});
        if (value) down.add(source);
        say(result + ' · ' + targetLabel(target));
        bridge.changed();
      } else {
        const b = binding(k.profile, mini, channel, number);
        // The engine plays the wheel on the pad itself (it rests at the player's own setting): only say so here.
        result = !b ? 'Unassigned' : number === 1 && b.target === 'pad_y' && b.mode === 'absolute'
          ? targetLabel(b.target) + ' ' + Math.round(value / 127 * 100) + '%' : action(b.target, value, b.mode, source);
      }
    } else if (event.type === 'dawButton') {
      monitor = 'DAW · ' + event.number;
      const target = mackie[event.number];
      result = k.profile.factory && target && !learning ? action(target, +event.pressed, 'absolute', k.handle + ':daw/' + event.number) : '';
    } else if (event.type === 'pad') {
      monitor = 'Ch 10 · Pad ' + event.key + ' · ' + event.velocity;
      result = 'Drum ' + event.pad;
    } else if (event.type === 'pressure') {
      // The engine adds it to the pad; only the monitor says so.
      monitor = 'Ch ' + (event.channel + 1) + ' · ' + (event.key == null ? 'Aftertouch ' : 'Key ' + event.key + ' aftertouch ') + event.value;
      result = '';
    } else if (event.type === 'pedal') {
      monitor = 'Sustain · ' + (event.value >= 64 ? 'on' : 'off');
      result = '';
    } else if (event.type === 'control' && event.program) {
      monitor = 'Ch ' + (event.channel + 1) + ' · Program ' + event.number;
      result = 'Scene';
    } else if (event.type === 'press') {
      const raw = event.rawVelocity ?? Math.round(event.velocity * 127);
      monitor = 'Note ' + event.midi + ' · ' + raw;
      if (measuring && raw >= 1 && raw <= 127) { strike = raw; bridge.changed(); }
      result = '';
    } else return;
    if (watching || learning) bridge.changed();
  }
  subscribeEvents(state => {
    if (!state.events.length) return;
    syncDevices();
    if (!keyboards.size || document.body.inert || state.storage.loading) return;
    for (const e of state.events) {
      if (e.type === 'reset') { down.clear(); pickup.clear(); }
      if (e.type !== 'midi') continue;
      const k = keyboards.get(e.device);
      if (!k) continue;
      if (k !== shown) { shown = k; touchError = ''; strike = null; bridge.changed(); }
      receive(k, e.event);
    }
  });
}
