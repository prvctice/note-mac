/* Browser policy/visibility effects for the shared quality governor. Frame
   state, default policy values and every scale decision belong to Rust. */
import type {SceneQualityBackend, SceneQualityPolicy, SceneQualityOptions, SceneQualityController, SceneQualityGovernor} from './scene-quality.js';
export interface RustSceneQualityCore {
  note_quality_version(): number;
  note_quality_policy(kind: number, field: number): number;
  note_quality_threshold(kind: number, fast: number, refresh: number): number;
  note_quality_fixed(off: number, value: number): number;
  note_quality_new(max: number): number;
  note_quality_state(id: number, field: number): number;
  note_quality_free(id: number): void;
  note_quality_live(kind: number): number;
  note_quality_operation(owner: number, code: number, dt: number): number;
  note_quality_advance(id: number, kind: number, value: number): number;
  note_quality_field(id: number): number;
  note_quality_operation_free(id: number): void;
}
const FUNCTIONS = ['note_quality_version', 'note_quality_policy', 'note_quality_threshold', 'note_quality_fixed',
  'note_quality_new', 'note_quality_state', 'note_quality_free', 'note_quality_live', 'note_quality_operation',
  'note_quality_advance', 'note_quality_field', 'note_quality_operation_free'] as const;
export function readRustSceneQualityCore(exports: WebAssembly.Exports): RustSceneQualityCore {
  for (const name of FUNCTIONS) if (typeof exports[name] !== 'function') throw new Error('Rust scene quality is missing ' + name);
  const core = exports as unknown as RustSceneQualityCore;
  if (core.note_quality_version() !== 1) throw new Error('Rust scene quality has an unsupported ABI; rebuild the website.');
  return core;
}
export function createRustSceneQualityBackend(exports: WebAssembly.Exports): SceneQualityBackend {
  const core = readRustSceneQualityCore(exports);
  const fields = ['warmup', 'window', 'gap', 'min', 'down', 'up', 'recover', 'engage', 'engaged'] as const;
  function policy(kind: number): SceneQualityPolicy {
    const p = {} as SceneQualityPolicy;
    for (let index = 0; index < 7; index++) (p as unknown as Record<string, unknown>)[fields[index]] = core.note_quality_policy(kind, index);
    if (kind === 0) p.engage = core.note_quality_policy(kind, 7); else p.engaged = !!core.note_quality_policy(kind, 8);
    p.slow = kind === 0 ? function (refresh) { return core.note_quality_threshold(kind, 0, refresh); } : function () { return core.note_quality_threshold(kind, 0, 0); };
    p.fast = kind === 0 ? function (refresh) { return core.note_quality_threshold(kind, 1, refresh); } : function () { return core.note_quality_threshold(kind, 1, 0); };
    return p;
  }
  function controller(p: SceneQualityPolicy, max: number, o: SceneQualityOptions): SceneQualityController {
    const owner = core.note_quality_new(max);
    if (!owner) throw new Error('Rust scene quality could not allocate its state.');
    let disposed = false;
    const check = (): void => { if (disposed) throw new Error('The Rust scene quality model has been disposed.'); };
    function run(code: number, dt = 0): boolean {
      check(); const operation = core.note_quality_operation(owner, code, typeof dt === 'number' ? dt : NaN);
      if (!operation) throw new Error('Rust scene quality could not allocate an operation.');
      let reply = 0, value = 0;
      try {
        while (!disposed) {
          const effect = core.note_quality_advance(operation, reply, value);
          if (effect === 100 || effect === 101) return effect === 101;
          reply = 0; value = 0;
          switch (effect) {
            case 1: {
              const field = core.note_quality_field(operation), result = p[fields[field]];
              reply = field === 8 ? 2 : 1; value = field === 8 ? Number(!!result) : Number(result); break;
            }
            case 2: reply = 2; value = Number(!!o.constrained); break;
            case 3: {
              const exists = o.hidden;
              if (disposed) break;
              if (exists) {
                const call = o.hidden; if (disposed) break;
                value = Number(!!Reflect.apply(call!, o, []));
              }
              reply = 2; break;
            }
            case 4: case 5: {
              const call = effect === 4 ? p.slow : p.fast;
              if (disposed) break;
              // A getter may reenter a frame before the argument is evaluated.
              value = Number(Reflect.apply(call, p, [core.note_quality_state(owner, 2)])); reply = 1; break;
            }
            default: throw new Error('Rust scene quality received an invalid or disposed operation.');
          }
        }
        return false;
      } finally { core.note_quality_operation_free(operation); }
    }
    function dispose(): void { if (disposed) return; disposed = true; core.note_quality_free(owner); }
    try {
      run(0);
      const result: SceneQualityController = {
        get scale() { check(); return core.note_quality_state(owner, 0); },
        get ratio() { check(); return core.note_quality_state(owner, 0); },
        get engaged() { check(); return !!core.note_quality_state(owner, 1); },
        step(dt) { return run(1, dt); }, restart() { run(2); },
      };
      Object.defineProperties(result, {backend: {value: 'rust'}, dispose: {value: dispose}});
      return result;
    } catch (error) { dispose(); throw error; }
  }
  function create(o: SceneQualityOptions & {mode?: string | number | null}, getPolicy: () => SceneQualityPolicy): SceneQualityGovernor {
    const mode = o.mode == null || o.mode === '' ? 'auto' : String(o.mode), numeric = Number(mode);
    const fixed = core.note_quality_fixed(Number(mode === 'off'), numeric);
    if (Number.isFinite(fixed)) {
      const result: SceneQualityGovernor = {get scale() { return fixed; }, sample() {}, restart() {}, mode: 'fixed'};
      Object.defineProperties(result, {backend: {value: 'rust'}, dispose: {value() {}}}); return result;
    }
    const c = controller(getPolicy(), 1, o);
    const result: SceneQualityGovernor = {get scale() { return c.scale; }, get engaged() { return c.engaged; },
      sample(ms) { c.step(ms / 1000); }, restart: c.restart, mode: 'auto'};
    Object.defineProperties(result, {backend: {value: 'rust'}, dispose: {value: c.dispose}}); return result;
  }
  return {backend: 'rust', policies: {auto: policy(0), garden: policy(1)}, controller, create};
}
