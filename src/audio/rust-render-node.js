// Browser service adapter for the shared Rust renderer. No note scheduling,
// voice lifecycle, cache policy or signal-processing algorithms live here.
import {ENGINE_TRACK_COUNT} from '../platform/protocol.generated.js';
const installed = new WeakMap();
// The numeric wire's engine-sized parts (rust/browser-audio/src/wire.rs and
// lib.rs), derived from the engine's track capacity: mixer strips are every
// track, then the master; voice destination `backing` (= TRACKS) plays into
// the master. The website uses tracks 0 and 1. `ready` refuses a renderer
// whose layout differs.
const STRIPS = ENGINE_TRACK_COUNT + 1, STRIP_FIELDS = 5, STRIPS_FIRST = 3, STATE_METERS = 14;
export const RUST_RENDER_WIRE = Object.freeze({
  commandFields: Math.max(32, STRIPS_FIRST + STRIP_FIELDS * STRIPS + 1),
  tracks: ENGINE_TRACK_COUNT,
  strips: STRIPS,
  master: ENGINE_TRACK_COUNT,
  backing: ENGINE_TRACK_COUNT,
  stripFields: STRIP_FIELDS,
  stripsFirst: STRIPS_FIRST,
  stripsInitial: STRIPS_FIRST + STRIP_FIELDS * STRIPS,
  // State poll: fixed fields, then each strip's peak and rms (master last).
  state: Object.freeze({frame: 0, callbacks: 1, active: 2, tail: 3, fault: 4, lateStarts: 5, sampleCredits: 6, meterFrame: 7,
    monitoring: 8, metersRequested: 9, clickActive: 10, deviceNonzero: 11, alive: 12}),
  stateMeters: STATE_METERS,
  stateFields: STATE_METERS + 2 * STRIPS,
});
const command = (op, fields) => {const row = new Array(RUST_RENDER_WIRE.commandFields).fill(0); row[0] = op; for (const [i, v] of fields) row[i] = v; return row;};
const FIELDS = ['gain', 'pan', 'low', 'mid', 'high'];
function stripIndex(strip) {
  if (!Number.isInteger(strip) || strip < 0 || strip > RUST_RENDER_WIRE.master) throw RangeError('Invalid mixer strip ' + strip);
  return strip;
}
/** Command 11: one field of one strip (`RUST_RENDER_WIRE.master` is the master). */
export function rustStripPacket(strip, field, value) {
  const code = FIELDS.indexOf(field);
  if (code < 0) throw RangeError('Invalid strip field ' + field);
  return command(11, [[3, stripIndex(strip)], [4, code], [5, value]]);
}
/** Command 12: every strip, `strips[i] = {gain, pan, low, mid, high}`; strips
 * left out (the website's unused tracks) are unity. */
export function rustStripsPacket(strips, initial) {
  if (!Array.isArray(strips) || strips.length > STRIPS) throw RangeError('Invalid strip list');
  const fields = [];
  for (let strip = 0; strip < STRIPS; strip++) {
    const values = strips[strip] || {gain: 1, pan: 0, low: 0, mid: 0, high: 0};
    FIELDS.forEach((name, i) => fields.push([STRIPS_FIRST + strip * STRIP_FIELDS + i, values[name]]));
  }
  fields.push([RUST_RENDER_WIRE.stripsInitial, initial ? 1 : 0]);
  return command(12, fields);
}
/** A strip's cached meter from a state poll. */
export function rustMeter(state, strip) {
  const at = STATE_METERS + stripIndex(strip) * 2;
  return {peak: state[at], rms: state[at + 1]};
}
/** The layout a processor reports matches this side of the wire. */
export function rustRenderLayoutMatches(layout) {
  return !!layout && layout.commandFields === RUST_RENDER_WIRE.commandFields && layout.stateFields === RUST_RENDER_WIRE.stateFields
    && layout.strips === STRIPS && layout.stateMeters === STATE_METERS;
}
function entropy(rate) {
  const count = Math.floor(rate * 0.06), words = new Uint32Array(count * 2);
  for (let first = 0; first < words.length; first += 16384) {
    crypto.getRandomValues(words.subarray(first, Math.min(words.length, first + 16384)));
  }
  const values = new Float64Array(count);
  for (let i = 0; i < count; i++) values[i] = (words[i * 2 + 1] * 2097152 + (words[i * 2] >>> 11)) / 9007199254740992;
  return values;
}
export async function createRustRenderNode(ctx, module, options = {}) {
  let install = installed.get(ctx);
  if (!install) {
    install = ctx.audioWorklet.addModule(new URL('./rust-render-processor.js', import.meta.url));
    installed.set(ctx, install);
    install.catch(() => { if (installed.get(ctx) === install) installed.delete(ctx); });
  }
  await install;
  const node = new AudioWorkletNode(ctx, 'note-rust-render', {
    numberOfInputs: 2, numberOfOutputs: 2, outputChannelCount: [2, 2],
    channelCount: 2, channelCountMode: 'explicit', channelInterpretation: 'speakers',
    processorOptions: {module, entropy: options.entropy || entropy(ctx.sampleRate)},
  });
  let next = 0, suspensionEpoch = 0, closed = false, fault = null, closing = null, resuming = null, readyResolve, readyReject;
  const pending = new Map(), sampleReservations=new Map();
  const ready = new Promise((resolve, reject) => { readyResolve = resolve; readyReject = reject; });
  // The owner may need to start an OfflineAudioContext before awaiting ready.
  ready.catch(() => {});
  function fail(error) {
    fault = error;
    readyReject(error);
    for (const request of pending.values()) request.reject(error);
    pending.clear();
    options.onFault?.(error);
  }
  node.onprocessorerror = () => fail(Error('Rust audio processor stopped'));
  node.port.onmessage = ({data}) => {
    if (data.type === 'ready') {
      if (!rustRenderLayoutMatches(data.layout)) { fail(Error('Rust audio wire layout mismatch: ' + JSON.stringify(data.layout))); return; }
      readyResolve(data); return;
    }
    if (data.type === 'fault') { fail(Error('Rust audio render fault: ' + data.status + ' at ' + data.actualFrame + ', expected ' + data.expectedFrame)); return; }
    const request = pending.get(data.id);
    if (!request) return;
    pending.delete(data.id);
    if (data.type === 'error') {
      const error = Error(data.message); error.accepted = data.accepted; error.planes = data.planes;
      if(request.type==='commands'||['sample','sample-reserve','sample-release'].includes(request.type)){
        error.delivery=request.type==='commands'||data.accepted===0?'refused':'uncertain';error.status=data.status;
      }
      request.reject(error);
    } else request.resolve(data);
  };
  function request(type, fields, transfers) {
    const unsubmitted=reason=>{const error=Error(reason?.message||String(reason));error.delivery='not-delivered';return Promise.reject(error);};
    if (closed || (closing && type !== 'dispose')) return unsubmitted('Rust audio node is closed');
    if (fault && type !== 'dispose') return unsubmitted(fault);
    if (!Number.isSafeInteger(next + 1)) return unsubmitted('Audio message sequence exhausted');
    const id = ++next;
    return new Promise((resolve, reject) => {
      pending.set(id, {resolve, reject, type});
      try { node.port.postMessage({type, id, ...fields}, transfers || []); }
      catch (error) { pending.delete(id); const failure=Error(error.message||String(error));failure.delivery='not-delivered';reject(failure); }
    });
  }
  return {
    node, ready,
    submit: rows => request('commands', {rows}),
    publishSample: (key, rate, planes, transfer = false) => request('sample', {...key, rate, planes}, transfer ? [...new Set(planes.map(p => p.buffer))] : []),
    async reserveSample() {
      const response=await request('sample-reserve',{}),record=response.record;
      const reservation=Object.freeze({slot:record[1],generation:record[2]});
      sampleReservations.set(reservation,'available');return reservation;
    },
    async releaseSample(reservation) {
      if(sampleReservations.get(reservation)!=='available')throw Error('Sample reservation is not available in this renderer');
      sampleReservations.set(reservation,'releasing');
      try{const result=await request('sample-release',reservation);sampleReservations.delete(reservation);return result;}
      catch(error){if(!closed&&sampleReservations.has(reservation))sampleReservations.set(reservation,error.delivery==='not-delivered'||error.delivery==='refused'?'available':'uncertain');throw error;}
    },
    async publishReservedSample(reservation,key,rate,planes,transfer=false) {
      if(sampleReservations.get(reservation)!=='available')throw Error('Sample reservation is not available in this renderer');
      sampleReservations.set(reservation,'publishing');
      try{
        const result=await request('sample',{...key,rate,planes,reservation},transfer?[...new Set(planes.map(p=>p.buffer))]:[]);
        sampleReservations.delete(reservation);return result;
      }catch(error){if(!closed&&sampleReservations.has(reservation))sampleReservations.set(reservation,error.delivery==='not-delivered'||error.delivery==='refused'?'available':'uncertain');throw error;}
    },
    get reservedSamples(){return sampleReservations.size;},
    poll: () => request('poll', {}),
    rhodesGain: (slot,generation) => request('rhodes-gain',{slot,generation}),
    resume() {
      if(resuming)return resuming;
      resuming=(async()=>{
        if(ctx.state==='suspended'||ctx.state==='interrupted') {
          if(!Number.isSafeInteger(suspensionEpoch+1))throw Error('Suspension sequence exhausted');
          const frame=Math.round(ctx.currentTime*ctx.sampleRate);
          // baseLatency reports the host's processing-buffer latency. Where it
          // is absent, accept only the minimum one-quantum observed gap.
          const budget=options.suspensionBudgetFrames??Math.max(128,Math.ceil((ctx.baseLatency||0)*ctx.sampleRate/128)*128);
          await request('suspension',{epoch:++suspensionEpoch,frame,budget});
        }
        if(closed||closing)throw Error('Rust audio node is closed');
        return ctx.resume();
      })().finally(()=>{resuming=null;});
      return resuming;
    },
    dispose() {
      if (closing) return closing;
      closing = request('dispose', {}).then(result => {
        closed = true;
        node.disconnect();
        node.port.onmessage = null;
        node.onprocessorerror = null;
        node.port.close();
        for (const request of pending.values()) request.reject(Error('Rust audio node is closed'));
        pending.clear();
        sampleReservations.clear();
        return result;
      });
      return closing;
    },
  };
}
