/* Browser effects for shared click/tempo policy. Opaque DOM/settings objects,
   callback receivers and timer IDs stay here; musical decisions live in Rust. */
import {DEFAULT_METRONOME_VOLUME} from './click.js';
import type {Click, ClickBackend, ClickHost, ClickSettings, Classy, Button, LoopTiming} from './click.js';
import type {Metronome} from './metronome.js';
import type {BeatGrid} from './audio-transport.js';
import {defaultTimers} from '../core/host.js';
export interface RustClickControllerCore {
  note_click_controller_version(): number;
  note_click_next_count_in(bars: number): number;
  note_click_valid_count_in(bars: number): number;
  note_click_controller_reset_ms(): number;
  note_click_controller_new(): number;
  note_click_controller_free(owner: number): void;
  note_click_controller_live(kind: number): number;
  note_click_controller_operation(owner: number, code: number, a: number, b: number, c: number, d: number): number;
  note_click_controller_advance(id: number, kind: number, value: number): number;
  note_click_controller_value(id: number, field: number): number;
  note_click_controller_result(id: number, field: number): number;
  note_click_controller_operation_free(id: number): void;
}
const FUNCTIONS = ['note_click_valid_count_in', 'note_click_next_count_in', 'note_click_controller_version', 'note_click_controller_reset_ms', 'note_click_controller_new',
  'note_click_controller_free', 'note_click_controller_live', 'note_click_controller_operation',
  'note_click_controller_advance', 'note_click_controller_value', 'note_click_controller_result', 'note_click_controller_operation_free'] as const;
export function readRustClickControllerCore(exports: WebAssembly.Exports): RustClickControllerCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust click controller is missing ' + name);
  const core = exports as unknown as RustClickControllerCore;
  if (core.note_click_controller_version() !== 1) throw new Error('Rust click controller has an unsupported ABI; rebuild the website.');
  return core;
}
interface Captured { receiver: unknown; fn: Function; numeric?: boolean }
interface LedTimer { led: Classy; returned: boolean; active: boolean; value: unknown }
export function createRustClickControllerBackend(exports: WebAssembly.Exports): ClickBackend {
  const core = readRustClickControllerCore(exports);
  return {backend:'rust', validCountIn:bars => !!core.note_click_valid_count_in(bars), nextCountIn:bars => core.note_click_next_count_in(bars), create(host: ClickHost): Click {
    // Preserve original getter/destructure order and captured receiver identity.
    const timers = host.timers || defaultTimers, now = host.now || (() => performance.now());
    const {transport, Transport} = host;
    const owner = core.note_click_controller_new();
    if (!owner) throw new Error('Rust click controller could not allocate its state.');
    let metronome: Metronome, disposed = false;
    const handles = new Map<number, LedTimer>();
    // A DOM flash can precede a throwing timer getter. Retain it independently
    // from returned timer handles so explicit disposal still owns that cleanup.
    const flashes = new Set<Classy>();
    function run<T = void>(code: number, a = 0, b = 0, c = 0, d = 0, initial?: unknown): T {
      if (disposed) throw new Error('The Rust click controller has been disposed.');
      const id = core.note_click_controller_operation(owner, code, a, b, c, d);
      if (!id) throw new Error('Rust click controller could not allocate an operation.');
      const refs: unknown[] = [undefined, initial];
      const keep = (value: unknown): number => { refs.push(value); return refs.length - 1; };
      const object = (value: unknown): [number, number] => [3, value ? keep(value) : 0];
      const scalar = (value: unknown): [number, number] => value === undefined ? [5, 0] : value === null ? [4, 0]
        : typeof value === 'number' ? [1, value] : typeof value === 'boolean' ? [2, Number(value)] : [3, keep(value)];
      // Values belong to this yielded effect. A host getter may synchronously
      // free its operation, so snapshot pure ABI fields before entering it.
      let fields: number[] = [];
      const field = (index = 0): number => fields[index];
      const invoke = (receiver: unknown, name: string, args: unknown[]): unknown => {
        if (disposed) return;
        const fn = (receiver as Record<string, Function>)[name];
        if (disposed) return;
        return Reflect.apply(fn, receiver, args);
      };
      let reply: [number, number] = [0, 0];
      try {
        for (;;) {
          if (disposed) return undefined as T;
          const effect = core.note_click_controller_advance(id, ...reply); reply = [0, 0];
          if (!effect) {
            const value = (index: number): number => core.note_click_controller_result(id, index);
            switch (value(0)) {
              case 0: case 5: return undefined as T;
              case 1: return value(1) as T;
              case 2: return !!value(1) as T;
              case 3: return refs[value(1)] as T;
              case 4: return null as T;
              case 6: return (['off', 'armed', 'sounding'] as const)[value(1)] as T;
              case 7: return {click:loopClick, countIn:() => run<number>(17), cancel:refs[value(1)],
                lookahead:value(2), lead:value(3), interval:value(4), meter} as T;
              default: throw new Error('Rust click controller returned an invalid result.');
            }
          }
          fields = [0, 1, 2, 3].map(index => core.note_click_controller_value(id, index));
          switch (effect) {
            case 1: switch (field()) {
              case 0: reply = object(invoke(host, 'settings', [])); break;
              case 1: reply = object(invoke(host, 'ctx', [])); break;
              case 2: reply = object(invoke(host, 'looper', [])); break;
              case 4: reply = object(invoke(transport, 'grid', [])); break;
            } break;
            case 2: {
              const ref = refs[field()];
              switch (field(1)) {
                case 0: reply = [2, Number(!!(ref as ClickSettings).metronomeOn)]; break;
                case 1: reply = [1, (ref as ClickSettings).bpm]; break;
                case 2: reply = scalar((ref as ClickSettings).countIn); break;
                case 3: reply = [1, (ref as BaseAudioContext).currentTime]; break;
                case 4: reply = scalar((ref as {beat: unknown}).beat); break;
                case 5: reply = [1, (ref as BeatGrid).meter]; break;
                case 8: reply = [2, Number(!!(ref as {accent: unknown}).accent)]; break;
              } break;
            }
            case 3: (refs[field()] as ClickSettings).metronomeOn = !!field(1); break;
            case 4: (refs[field()] as ClickSettings).bpm = field(1); break;
            case 5: invoke(host, 'save', []); break;
            case 6: invoke(host, 'ensureAudio', []); break;
            case 7: invoke(metronome, 'start', field() ? [{free:true}] : []); break;
            case 8: invoke(metronome, 'stop', []); break;
            case 9: invoke(metronome, 'quiet', []); break;
            case 10: switch (field()) {
              case 0: reply = [2, Number(!!metronome.free)]; break;
              case 1: reply = [2, Number(!!metronome.running)]; break;
              case 2: reply = [1, metronome.beat]; break;
              case 3: reply = [1, metronome.next]; break;
            } break;
            case 11: invoke(metronome, 'at', [field(), !!field(1), 'loop']); break;
            case 12: invoke(host, 'loopBeat', [field(), field(1)]); break;
            case 13: invoke(host.store, 'setSession', [{metronomeOn:!!field()}]); break;
            case 14: reply = object(invoke(host.document, 'getElementById', [['metro-led','metro-toggle','rail-metronome','bpm-num','bpm-display'][field()]])); break;
            case 15: invoke((refs[field()] as Button).classList, 'toggle', ['on', !!field(1)]); break;
            case 16: invoke(refs[field()], 'setAttribute', ['aria-pressed', String(!!field(1))]); break;
            case 17: (refs[field()] as {textContent: string}).textContent = String(field(1)); break;
            case 18: {
              let receiver: unknown, fn: Function, numeric = false;
              switch (field()) {
                case 0: receiver = Transport; fn = Transport.clampTempo; numeric = true; break;
                case 1: receiver = host; fn = host.showBpm; break;
                case 2: { const element = refs[field(1)] as Button; receiver = element; fn = element.setAttribute; break; }
                case 3: { const style = (refs[field(1)] as {style: {setProperty(name: string, value: string): void}}).style; if (disposed) return undefined as T; receiver = style; fn = style.setProperty; break; }
                case 4: receiver = timers; fn = timers.setTimeout; break;
                default: throw new Error('Rust click controller requested an invalid method.');
              }
              reply = [3, keep({receiver, fn, numeric})]; break;
            }
            case 19: {
              const call = refs[field()] as Captured, kind = field(1), value = field(2);
              const args = kind === 1 ? ['aria-valuenow', String(value)] : kind === 2 ? ['--beat', value + 's'] : [value];
              const result = Reflect.apply(call.fn, call.receiver, args);
              if (call.numeric) reply = [1, result]; break;
            }
            case 20: reply = [1, now()]; break;
            case 21: {
              const led = refs[field()] as Classy; flashes.add(led);
              try { invoke(led.classList, 'add', ['tick']); }
              catch (error) { if (disposed) { try { led.classList.remove('tick'); } catch { /* preserve original error */ } } throw error; }
              if (disposed) led.classList.remove('tick');
              break;
            }
            case 22: {
              const led = refs[field()] as Classy;
              invoke(led.classList, 'remove', ['tick']); flashes.delete(led); break;
            }
            case 23: {
              const token = field(), led = refs[field(1)] as Classy, milliseconds = field(2), call = refs[field(3)] as Captured;
              const record: LedTimer = {led, returned:false, active:true, value:undefined}; handles.set(token, record);
              const elapsed = (): void => {
                record.active = false;
                try { if (!disposed) run(18, token, 1, 0, 0, led); }
                finally { if (record.returned) handles.delete(token); }
              };
              record.value = Reflect.apply(call.fn, call.receiver, [elapsed, milliseconds]); record.returned = true;
              if (disposed) { timers.clearTimeout(record.value); handles.delete(token); }
              else if (!record.active) handles.delete(token);
              break;
            }
            case 24: reply = [3, keep(invoke(transport, 'canceller', ['loop']))]; break;
            case 25: { const timing = Transport.timing; if (!disposed) reply = [1, timing[(['LOOKAHEAD','LEAD','TICK_MS'] as const)[field()]]]; break; }
            default: throw new Error('Rust click controller received an invalid reply or disposed operation.');
          }
        }
      } finally { core.note_click_controller_operation_free(id); }
    }
    const meter = (): number => run(0), tracksRunning = (): boolean => run(1);
    const loopClick = (when: number, accent: boolean, beat: number, count?: boolean): void => run(3, when, Number(!!accent), beat, Number(!!count));
    function dispose(): void {
      if (disposed) return;
      disposed = true; core.note_click_controller_free(owner);
      const owned = [...handles.values()], leds = [...flashes]; handles.clear(); flashes.clear();
      let failed = false, first: unknown;
      const attempt = (fn: () => void): void => { try { fn(); } catch (error) { if (!failed) { failed = true; first = error; } } };
      for (const timer of owned) {
        if (timer.returned) attempt(() => timers.clearTimeout(timer.value));
      }
      for (const led of leds) attempt(() => led.classList.remove('tick'));
      if (metronome) attempt(() => { if (metronome.dispose) metronome.dispose(); else metronome.quiet(); });
      if (failed) throw first;
    }
    try {
      metronome = host.Metronome.create({ctx:() => host.ctx(), destination:() => host.clickBus(), transport,
        yields:tracksRunning, meter,
        ...(host.interval ? {setTimer:host.interval.set, clearTimer:host.interval.clear} : {}),
        onTick:tick => { if (!disposed) run(2, 1, 0, 0, 0, tick); },
      });
    } catch (error) { try { dispose(); } catch { /* construction error remains authoritative */ } throw error; }
    return {backend:'rust', metronome, loopClick, beat:() => run(4), state:() => run(5),
      start:() => run(6), stop:() => run(7), sync:() => run(8), set:on => run(9, Number(!!on)), tap:() => run(10),
      showTempo:() => run(11), tapTempo:() => run(12), setTempo:bpm => run(13, bpm),
      // The website's tempo and count-in are the settings' (one owner each): the drag writes the figure and shows it.
      requestTempo:bpm => { host.settings().bpm = Transport.clampTempo(bpm); run(11); }, tempo:() => host.settings().bpm,
      countIn:{value:() => Number(host.settings().countIn) || 0, set:bars => { host.settings().countIn = bars; host.save(); }},
      volume:{value:() => host.settings().metronomeVolume ?? DEFAULT_METRONOME_VOLUME, set:percent => {
        host.settings().metronomeVolume = percent;
        const ctx = host.ctx(), gain = ctx && host.clickBus()?.gain;
        if (ctx && gain) gain.setTargetAtTime(0.5 * percent / 100, ctx.currentTime, .003);
        host.save();
      }},
      started:() => run(15), loopTiming:() => run<LoopTiming>(16), dispose};
  }};
}
