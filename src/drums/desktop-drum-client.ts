/* The drum client on the native protocol (v21): edits are Message::Drum {edit, gesture} (desktopDrum, answered with the
   slot and the loop revision that shows them), Fill is DrumFill, a live pad is DrumHit; the machine is the state lane's
   `drums` ({revision, machine}), the kits its `drumKits`, the playhead the transport's `state.drums`, and every hit an
   event of type `hit` (step null for a live pad). Every window polls the same lanes, so the docked panel and its
   floating window show one machine.

   An edit shows at once (drum-predictions.ts): it is applied once, to the machine last shown, and the list is rebased
   on the engine's machine only when that machine publishes something else. A refused edit is never swallowed: it says
   why on the status line and the panel shows the engine's machine again. 'machine' changes are told once per task, so a
   burst of edits redraws the panel once. */
import type {DrumMachine, DrumEdit} from '../platform/protocol.generated.js';
import {snapshot, subscribe, subscribeEvents, desktopDrum, desktopDrumSample, desktopSend, pickDrumSound, onFileDrag, dropTarget, fail, panelWindow, desktop, playhead} from '../desktop/client.js';
import {askTransport} from '../ui/transport-ask.js';
import {desktopCapabilities} from '../desktop/capabilities.js';
import {openGetApp} from '../ui/get-app.js';
import {createPredictions} from './drum-predictions.js';
import {advanceView} from './drum-model.js';
import {createMemoryDrumClient, nextGesture, type DrumClient, type DrumChange, type DrumKit, type DrumTransport} from './drum-client.js';

export function createDesktopDrumClient(): DrumClient {
  const listeners = new Set<(c: DrumChange) => void>();
  const emit = (c: DrumChange): void => { for (const fn of [...listeners]) { try { fn(c); } catch (error) { fail(error); } } };
  const predictions = createPredictions(snapshot.drums?.machine ?? null, snapshot.drums?.revision ?? -1);
  let lastDrums = snapshot.drums, lastKits = snapshot.drumKits, lastSamples = snapshot.drumSamples, lastLoop = snapshot.audio?.loop ?? null, lastView = JSON.stringify(lastLoop?.state.drums ?? null);
  let transportKey = '', machineTold = false, lastSignature = snapshot.audio?.loop?.state.meter ?? '4/4';
  /** 'machine', once per task however many edits changed it. */
  const machineChanged = (): void => {
    if (machineTold) return;
    machineTold = true;
    queueMicrotask(() => { machineTold = false; emit('machine'); });
  };
  const transport = (): DrumTransport => {
    const loop = snapshot.audio?.loop, phase = loop?.state.phase;
    return {playing: phase === 'playing' || phase === 'recording' || phase === 'overdubbing', recording: phase === 'recording' || phase === 'overdubbing',
      tempo: loop?.tempo ?? 100, bar: 4, beat: loop ? playhead.read(performance.now()) : null,
      running: !!phase && phase !== 'empty' && phase !== 'paused', playable: !!loop?.state.playable};
  };
  /** The step marker's view at the beat being heard: the engine publishes it ten times a second, the marker moves
      with the playhead. */
  const heardView = () => {
    const loop = snapshot.audio?.loop, view = loop?.state.drums ?? null, machine = predictions.shown;
    if (!loop || !view || !machine) return view;
    const s = loop.state, cycle = s.loop && s.beats > 0 ? s.cycle.end - s.cycle.start : 0;
    return advanceView(machine, view, s.beat, playhead.read(performance.now()), cycle);
  };
  // Frames are watched only while the song travels; 'view' is told when a marker's step changes.
  let frame = 0, told = '';
  const watch = (): void => {
    if (frame || typeof requestAnimationFrame !== 'function' || !listeners.size || !playhead.moving || !snapshot.audio?.loop?.state.drums) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      const steps = String(heardView()?.steps ?? '');
      if (steps !== told) { told = steps; emit('view'); }
      watch();
    });
  };
  const unsubscribe = subscribe(s => {
    if (s.drums !== lastDrums) {
      lastDrums = s.drums;
      if (predictions.publish(s.drums?.machine ?? null, s.drums?.revision ?? -1)) machineChanged();
      // A new time signature is told even with no machine yet: the bar has other steps.
      const signature = s.audio?.loop?.state.meter ?? '4/4';
      if (signature !== lastSignature) { lastSignature = signature; machineChanged(); }
    }
    if (s.drumKits !== lastKits) { lastKits = s.drumKits; emit('kits'); }
    if (s.drumSamples !== lastSamples) { lastSamples = s.drumSamples; emit('samples'); }
    const loop = s.audio?.loop ?? null;
    if (loop !== lastLoop) {
      lastLoop = loop;
      const t = transport(), key = [t.playing, t.recording, t.tempo, t.running, t.playable].join();
      if (key !== transportKey) { transportKey = key; emit('transport'); }
      const view = JSON.stringify(loop?.state.drums ?? null);
      if (view !== lastView) { lastView = view; emit('view'); }
      watch();
    }
  });
  const unsubscribeEvents = subscribeEvents(s => {
    for (const e of s.events) if (e.type === 'hit') emit({hit: {voice: e.voice, pad: e.pad, velocity: e.velocity, step: e.step, live: e.step == null}});
  });
  // The sampler (your own sounds and kits) is the desktop app's: the web host (docs/web/WEB-DRUMS.md) plays the stock kits
  // and leads the sampler's controls to the app's plate instead.
  const sampler: Pick<DrumClient, 'sample' | 'pickSound' | 'onFileDrag' | 'dropTarget' | 'getApp'> = desktopCapabilities.desktopApp ? {
    sample: action => desktopDrumSample(action),
    pickSound: () => pickDrumSound(),
    onFileDrag, dropTarget,
  } : {getApp: () => { openGetApp(); }};
  return {
    get machine(): DrumMachine | null { return predictions.shown; },
    get signature() { return snapshot.audio?.loop?.state.meter ?? '4/4'; },
    get kitChanged(): boolean { return !!snapshot.drums?.kitChanged; },
    get view() { return transport().playing ? heardView() : null; },
    get kits(): readonly DrumKit[] { return snapshot.drumKits ?? []; },
    ...sampler,
    // Read each time, never spread in: a spread copies what a getter says once.
    get samples() { return desktopCapabilities.desktopApp ? snapshot.drumSamples ?? null : null; },
    get transport() { return transport(); },
    // In the main window the page's ⌘Z is the song's one history; the floating window has no page to reach it.
    undoInPage: !panelWindow,
    async send(edit: DrumEdit, gesture = null) {
      const p = predictions.predict(edit);
      if (p.changed) machineChanged();
      try {
        const receipt = await desktopDrum(edit, gesture);
        if (predictions.settle(p, receipt.drum, receipt.revision)) machineChanged();
        return receipt.drum;
      } catch (error) {
        // Refused (a full queue, the engine stopping): said on the status line, and the engine's machine shows again.
        if (predictions.refuse(p)) machineChanged();
        fail(error);
        throw error;
      }
    },
    fill(on) { void desktopSend({type: 'drumFill', on}).catch(fail); },
    hit(pad, velocity, o) { void desktopSend({type: 'drumHit', pad, velocity, quantize: o.quantize, strength: o.strength, erase: o.erase}).catch(fail); },
    undo() { void desktopSend({type: 'loop', action: 'undo', track: null, value: null, ticket: null}).catch(fail); },
    redo() { void desktopSend({type: 'loop', action: 'redo', track: null, value: null, ticket: null}).catch(fail); },
    // The one transport's ▶, run by the main window (it owns the transport), docked or floating.
    playStop() { askTransport('playStop', panelWindow); },
    gesture: nextGesture,
    subscribe(fn) { listeners.add(fn); watch(); return () => { listeners.delete(fn); }; },
    dispose() { unsubscribe(); unsubscribeEvents(); listeners.clear(); if (frame) cancelAnimationFrame(frame); },
  };
}

let shared: DrumClient | null = null;
/** This window's drum client: the native one on desktop, else one in memory (the website has no drum host). */
export function defaultDrumClient(): DrumClient {
  return shared ||= desktop ? createDesktopDrumClient() : createMemoryDrumClient();
}
