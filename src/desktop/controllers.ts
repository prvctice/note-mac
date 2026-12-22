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
  let device = '', name = '', mini = false, profile = loadMap('');
  let monitor = '', result = '', learning: Target | null = null, mode: Mode = 'absolute';
  let watching = false, timeout = 0;
  let touchError = '', revision = 0;
  let measuring = false, strike: number | null = null;
  function applyTouch(amount: number, save: boolean, usingCustom = false) {
    const input = snapshot.midi.input;
    if (!input || !Number.isInteger(amount) || amount < 0 || amount > 100) return;
    const ticket = ++revision;
    touchError = '';
    void desktopSend({type: 'midiVelocity', device: {id: input.id, name: input.name}, curve: velocityTable(amount)}).then(() => {
      if (ticket !== revision) return;
      profile = {...profile, touch: amount, usingCustom, custom: usingCustom ? amount : profile.custom};
      if (save && !saveMap(device, profile)) touchError = 'Applied for this session only. Could not save.';
      bridge.changed();
    }, () => {
      if (ticket !== revision) return;
      touchError = 'Could not apply the velocity curve. Try again.';
      bridge.changed();
    });
  }
  const pickup = new Pickup();
  let lastHint = '', hintAt = -Infinity;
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
    const input = snapshot.midi.input;
    if (!mini || !input) return;
    const name = label.normalize('NFKD').replace(/[\u0300-\u036f]/g, '').slice(0, 20);
    void desktopSend({type: 'midiDisplay', device: {id: input.id, name: input.name}, browsing, name}).catch(() => {});
  }
  function clearBrowse() { browse(''); playing = ''; }
  window.addEventListener('note-manual-instrument', clearBrowse);
  const down = new Set<string>();
  function cancel() {
    const wasLearning = learning;
    learning = null;
    if (wasLearning) routeModulation();
    window.clearTimeout(timeout);
  }
  // Timestamp CC1 alongside keys in the native recorder, but only on
  // channels where it actually drives the Sound pad's vertical axis.
  function routeModulation() {
    const input = snapshot.midi.input;
    if (!input) return;
    let channels = 0;
    for (let i = 0; i < 16; i++) {
      const route = binding(profile, mini, i, 1);
      if (!learning && route?.target === 'pad_y' && route.mode === 'absolute') channels |= 1 << i;
    }
    void desktopSend({type: 'midiModulation', device: {id: input.id, name: input.name}, channels}).catch(() => {});
  }
  function commit(next: Profile) {
    if (!device || !saveMap(device, next)) { result = 'Could not save mapping'; return; }
    clearBrowse();
    profile = next;
    routeModulation();
    down.clear();
    pickup.clear();
    result = 'Mapping saved';
  }
  function learn(target: Target, kind: Mode) {
    cancel();
    if (!device) { say('Connect a MIDI keyboard in Settings'); return; }
    if (!isTarget(target)) return;
    mode = kind === 'relative' ? kind : 'absolute';
    learning = target;
    routeModulation();
    result = 'Move a control';
    say('Move a MIDI control · ' + targetLabel(target));
    timeout = window.setTimeout(() => { cancel(); result = 'Learn timed out'; bridge.changed(); }, 20000);
    bridge.changed();
  }
  controllerShortcuts(target => learn(target, 'absolute'));
  const bridge = serveBridge('controllers', {
    state: (): ControllerView => ({device: name, mini, factory: profile.factory,
      monitor, result, learning, assignments: profile.bindings,
      touch: profile.touch, custom: profile.custom, usingCustom: profile.usingCustom,
      touchError, strike, port: device}),
    actions: {
      touch(amount: number) {
        if (responses.some(p => p.value === amount)) applyTouch(amount, true);
      },
      custom(amount: number, port: string) {
        if (port === device) applyTouch(amount, true, true);
      },
      measure(on: boolean) { measuring = !!on; strike = null; },
      watch(on: boolean) { watching = on; if (!on) cancel(); },
      learn,
      cancel() { cancel(); result = ''; },
      forget(target: Target) {
        cancel();
        commit({...profile, bindings: Object.fromEntries(Object.entries(profile.bindings).filter(([, b]) => b.target !== target))});
      },
      factory(on: boolean) { cancel(); commit({...profile, factory: !!on}); }
    }
  });
  function syncDevice() {
    const input = snapshot.midi.input;
    const id = input ? JSON.stringify([input.id, input.name]) : '';
    if (device === id) {
      const active = snapshot.audio?.instrument;
      if (choice && (context !== looper.armed + '/' + active || inPass(phaseOf(snapshot.audio?.loop?.state)))) browse('');
      if (playing && active === playing) {
        const sound = (host.library?.list() || []).find(s => s.id === active) || host.instruments.list.find(s => s.id === active);
        playing = '';
        if (sound) display(false, sound.name);
      }
      return;
    }
    device = id; name = input?.name || ''; mini = isMini(name);
    const sameName = snapshot.midi.devices.filter(d => d.name === name);
    const unique = sameName.length === 1 && sameName[0].id === input?.id;
    profile = loadMap(device, unique ? name : '');
    revision++; touchError = ''; strike = null;
    routeModulation();
    if (input) applyTouch(profile.touch, false, profile.usingCustom);
    down.clear(); pickup.clear(); cancel();
    clearBrowse(); monitor = result = context = ''; slot = -1;
    bridge.changed();
  }
  subscribe(syncDevice);
  function move(target: Target, value: number, kind: Mode, source: string) {
    const active = looper.armed;
    const relative = kind === 'relative';
    const scale = (n: number) => relative ? Math.max(0, Math.min(1, n + relativeTicks(value) / 200)) : value / 127;
    const controls = host.pad?.controls() || [];
    const control = controls.find(c => c.name === target) || (target === 'glide' ? controls.find(isGlide) : undefined);
    if (control && host.pad) {
      const position = scale(control.value);
      if (position !== control.value) host.pad.set({[control.name]: position}, host.pad.instrument?.());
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
        const hint = label + ' · move ' + (position < current ? 'up' : 'down') + ' to ' + Math.round(current * 127);
        const now = performance.now();
        if (lastHint !== hint || now - hintAt > 1500) say(hint);
        lastHint = hint; hintAt = now;
        return hint;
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
      if (!dial) host.pad?.set(saved[slot]!, id);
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
  function receive(event: NativeEvent) {
    if (event.type === 'control' && !event.program) {
      const {number, channel, value} = event;
      const source = channel + '/' + number;
      monitor = 'Ch ' + (channel + 1) + ' · CC ' + number + ' · ' + value;
      if (mini && (number === 114 || number === 112) && value === 64) return;
      if (learning) {
        if (number >= 120 || number === 64 || (mini && number === 9)) return;
        const target = learning;
        cancel();
        commit({...profile, bindings: {...profile.bindings, [source]: {target, mode}}});
        if (value) down.add(source);
        say(result + ' · ' + targetLabel(target));
        bridge.changed();
      } else {
        const b = binding(profile, mini, channel, number);
        result = b ? action(b.target, value, b.mode, source) : 'Unassigned';
      }
    } else if (event.type === 'dawButton') {
      monitor = 'DAW · ' + event.number;
      const target = mackie[event.number];
      result = profile.factory && target && !learning ? action(target, +event.pressed, 'absolute', 'daw/' + event.number) : '';
    } else if (event.type === 'pad') {
      monitor = 'Ch 10 · Pad ' + event.key + ' · ' + event.velocity;
      result = 'Drum ' + event.pad;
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
    syncDevice();
    if (!device || document.body.inert || state.storage.loading) return;
    for (const e of state.events) {
      if (e.type === 'reset') { down.clear(); pickup.clear(); }
      if (e.type === 'midi') receive(e.event);
    }
  });
}
