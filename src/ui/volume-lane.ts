// A strip's automation, on the song clock: one lane a strip, its name the menu of
// what it shows. Volume is independent of the strip's mixer fader; every other
// lane has its control (automation.ts). A lane runs 0 to 1 along that control.
// Keep a gesture local until release so a drag sends exactly one edit.
import {fmtDb, fmtPan, openMenu, type KitMenu, type MenuItem} from './kit.js';
import {snapshot, desktopRack, desktopStateNow} from '../desktop/client.js';
import {trackChannel} from '../core/tracks.js';
import {stripOf} from '../drums/drum-model.js';
import {cutAt, cutPlace, laneAt, lanePoints} from './automation.js';
import {rackOf, rackText, sharedChannels, travel} from './panels/mixer-rack.js';
import type {RackStrip} from '../platform/protocol.generated.js';
import {NoteDeal} from './note-deal.js';
import type {TimelineView, TimelineLooper} from './note-timeline.js';

type Point = [number, number];
type Options = {
  timeline: TimelineView; looper: TimelineLooper; tools: HTMLElement; heads: HTMLElement; well: HTMLElement;
  names(): {name:string; instrument:string}[]; kit(): string; meter(): number; busy(): boolean; say(message: string): void;
};
const clamp = (v: number, low: number, high: number) => Math.max(low, Math.min(high, v));
const level = (gain: number) => fmtDb(20 * Math.log10(gain)) + ' dB';
const percent = (u: number) => Math.round(u * 100) + '%';
/** What a lane can move: its words, where it lies without points (as the control is set) and where a fade ends. */
interface Control { to: string; label: string; item: string; rest: number; floor: number; text(u: number): string }
const VOLUME: Control = {to: 'volume', label: 'Volume', item: 'Volume', rest: 1, floor: 0, text: level};
const addressOf = (key: string): RackStrip => key === 'master' || key === 'drums' ? {kind: key}
  : key.startsWith('shared') ? {kind: 'shared', track: +key.slice(6)} : {kind: 'track', track: +key.slice(5)};
/** The strip's own setting of a control, under any lane. */
function settingOf(key: string, k: 'pan' | 'reverb' | 'lowCut'): number {
  const strip = addressOf(key);
  if (strip.kind === 'drums') return stripOf(snapshot.drums?.machine ?? null)[k] ?? 0;
  if (strip.kind === 'shared') return k === 'reverb' ? 0 : sharedChannels().find(c => c.id === strip.track)?.[k] ?? 0;
  const mixer = snapshot.audio?.preferences?.mixer as Record<string, Partial<Record<string, unknown>> | undefined> | undefined;
  const v = mixer?.[strip.kind === 'track' ? trackChannel(strip.track) : 'master']?.[k];
  return typeof v === 'number' ? v : 0;
}
/** One control of a strip, or null when the strip has none by that name. */
function controlOf(key: string, to: string): Control | null {
  const {kind} = addressOf(key), sends = kind === 'track' || kind === 'drums';
  if (to === 'volume') return VOLUME;
  if (to === 'pan') return kind === 'master' ? null : {to, label: 'Pan', item: 'Pan', rest: (settingOf(key, 'pan') + 1) / 2, floor: .5, text: u => fmtPan(2 * u - 1)};
  if (to === 'lowCut') return {to, label: 'Low cut', item: 'Low cut', rest: cutPlace(settingOf(key, 'lowCut')), floor: 0, text: u => { const hz = Math.round(cutAt(u)); return hz ? hz + ' Hz' : 'Off'; }};
  if (to === 'reverb') return sends ? {to, label: 'Reverb', item: 'Reverb', rest: settingOf(key, 'reverb'), floor: 0, text: percent} : null;
  if (to.startsWith('send')) {
    const channel = sends && sharedChannels().find(c => 'send' + c.id === to);
    return channel ? {to, label: 'To ' + channel.name, item: channel.name, rest: channel.sends?.[key] ?? 0, floor: 0, text: percent} : null;
  }
  for (const unit of rackOf(addressOf(key))?.units ?? []) for (const p of unit.params) if (to === 'fx:' + unit.id + '.' + p.key) {
    const scale = travel(p), word = p.display.kind === 'percent' ? '%' : p.display.kind === 'db' ? ' dB' : '';
    return {to, label: unit.name + ' ' + p.label.toLowerCase(), item: p.label, rest: scale.pos(p.value), floor: 0, text: u => rackText(p.display, scale.val(u)) + word};
  }
  return null;
}
/** Everything a strip's lane can show. */
function controlsOf(key: string): {own: Control[]; sends: Control[]; effects: {name: string; controls: Control[]}[]} {
  const some = (names: string[]) => names.map(to => controlOf(key, to)).filter(c => !!c);
  return {own: some(['volume', 'pan', 'reverb', 'lowCut']), sends: some(sharedChannels().map(c => 'send' + c.id)),
    effects: (rackOf(addressOf(key))?.units ?? []).map(u => ({name: u.name, controls: some(u.params.map(p => 'fx:' + u.id + '.' + p.key))}))};
}

export function createVolumeLane({timeline, looper, tools, heads, well, names, kit, meter, busy, say}: Options) {
  const toggle = document.createElement('button');
  toggle.className = 'volume-toggle';
  toggle.title = 'Automation';
  toggle.setAttribute('aria-label', toggle.title);
  toggle.setAttribute('aria-pressed', 'false');
  toggle.innerHTML = '<svg width="23" height="20" viewBox="0 0 23 20" aria-hidden="true"><path d="M1 15H6L16 5H22" fill="none" stroke="currentColor" stroke-width="1.6"/><g fill="currentColor"><circle cx="6" cy="15" r="2.6"/><circle cx="16" cy="5" r="2.6"/></g></svg>';
  tools.append(toggle);
  const band = well.parentElement!, rows = document.createElement('div'), done = document.createElement('button');
  rows.className = 'volume-rows';
  const thumb = document.createElement('div');
  thumb.className = 'volume-scroll';
  done.className = 'volume-done';
  done.textContent = 'Done';
  done.onclick = close;
  const lanes = new Map<string, ReturnType<typeof makeRow>>();
  // What each strip's lane shows: its volume until another is chosen from its name.
  const showing = new Map<string, string>();
  let menu: KitMenu | null = null;
  let key = '', frame = 0, selected = -1, revision = -1, pending = false, again = false;
  let points: Point[] = [], drag: {id: number; before: Point[]; dx: number; dy: number; x: number; y: number} | null = null;
  const state = () => snapshot.audio?.loop;
  const shown = (strip = key): Control => {
    const control = controlOf(strip, showing.get(strip) ?? 'volume');
    if (!control) showing.delete(strip);
    return control ?? VOLUME;
  };
  const saved = (strip = key): Point[] => lanePoints(strip, shown(strip).to);
  const length = () => Math.min(4096, looper.length);
  const range = () => {
    const c = looper.loop && looper.cycle;
    return c && c.start < c.end && c.end <= length() ? [c.start, c.end] : [0, length()];
  };
  const step = () => timeline.beatAt(100) - timeline.beatAt(0) > 12.5 ? 1 : 0.25;
  function makeRow(strip: string) {
    const row = document.createElement('div');
    row.className = 'volume-row';
    row.dataset.strip = strip;
    row.innerHTML = '<div class="volume-head"><button class="volume-identity" aria-haspopup="menu"><strong></strong><span><b></b><svg viewBox="0 0 8 5" width="8" height="5" aria-hidden="true"><path d="M1 1l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.5"/></svg><i></i></span></button><output></output><button class="volume-more">•••</button></div><canvas class="volume-curve" tabindex="0"></canvas>';
    const name = row.querySelector('strong')!, shows = row.querySelector('b')!, others = row.querySelector('i')!;
    const identity = row.querySelector<HTMLButtonElement>('.volume-identity')!;
    const more = row.querySelector<HTMLButtonElement>('.volume-more')!;
    const canvas = row.querySelector('canvas')!, readout = row.querySelector('output')!;
    identity.onclick = event => {
      if (menu?.open) { menu.close(); return; }
      if (!activate(strip)) return;
      const now = shown(strip).to, drawn = (c: Control) => !!lanePoints(strip,c.to).length;
      const dot = (on: boolean) => on ? {mark:true, hint:'Has points'} : {};
      const item = (c: Control): MenuItem => ({label:c.item, checked:c.to === now, run:() => show(strip,c.to), ...dot(drawn(c))});
      const list = (items: MenuItem[], label: string) => {
        menu = openMenu(identity, items, {keyboard:event.detail === 0, label, onClose:() => { menu = null; }});
      };
      const label = name.textContent + ' automation', {own, sends, effects} = controlsOf(strip);
      // An effect opens its own controls: the first menu stays small however many effects there are.
      list([...own.map(item), ...(sends.length ? [{title:'Sends'}, ...sends.map(item)] : []),
        ...(effects.length ? [{title:'Effects'}, ...effects.map(({name: unit, controls}): MenuItem => ({label:unit + '…', checked:controls.some(c => c.to === now),
          run:() => list([{title:unit}, ...controls.map(item)], label), ...dot(controls.some(drawn))}))] : [])], label);
    };
    const options = (from: HTMLElement | {x: number; y: number}, keyboard: boolean) => {
      const control = shown(strip), title = name.textContent + ' · ' + control.label, still = resting(control);
      menu = openMenu(from, [
        {title}, {label:'Fade in', disabled:still && control.floor > 0, run:() => preset('in')}, {label:'Duck', disabled:still, run:() => preset('duck')},
        {label:'Fade out', disabled:still && control.floor > 0, run:() => preset('out')}, '-',
        {label:'Delete point', disabled:selected < 0, run:() => remove(selected)},
        {label:'Clear curve', disabled:!points.length, run:() => void commit([])}
      ], {keyboard, label:title, onClose:() => { menu = null; }});
    };
    more.onclick = event => { if (activate(strip)) options(more, event.detail === 0); };
    bind(canvas, strip, options);
    return {row, name, shows, others, identity, more, canvas, readout, ctx:canvas.getContext('2d')!,
      ink:'', lastDraw:'', lastPoints:null as Point[] | null};
  }
  const othersDrawn = (strip: string, to: string) => {
    const {own, sends, effects} = controlsOf(strip);
    return [...own, ...sends, ...effects.flatMap(e => e.controls)].some(c => c.to !== to && lanePoints(strip,c.to).length);
  };
  function sync() {
    if (drag || pending || revision === state()?.revision) return;
    menu?.close(false);
    const inks = timeline.trackInks();
    const labels = names().map((label,i) => ({...label, strip:'track'+i, ink:inks[i].bg}));
    labels.push({name:'Drums', instrument:kit(), strip:'drums', ink:NoteDeal.current.on.band.ink('#62cc64')},
      ...sharedChannels().map(c => ({name:c.name, instrument:'Effects', strip:'shared'+c.id, ink:NoteDeal.current.band?.text ?? NoteDeal.INK.white})),
      {name:'Master', instrument:'Full mix', strip:'master', ink:NoteDeal.current.band?.text ?? '#f9df52'});
    if (!labels.some(l => l.strip === key)) key = labels[0].strip;
    for (const [strip,lane] of lanes) if (!labels.some(l => l.strip === strip)) {
      lane.row.remove(); lanes.delete(strip);
    }
    labels.forEach(({strip, name, instrument, ink},i) => {
      const lane = lanes.get(strip) ?? makeRow(strip);
      lanes.set(strip,lane);
      if (lane.row !== rows.children[i]) rows.insertBefore(lane.row,rows.children[i] ?? null);
      lane.ink = ink;
      lane.row.style.setProperty('--volume-ink',ink); lane.row.style.setProperty('--volume-word',NoteDeal.current.on.band.block(ink,ink).word);
      const {label, to} = shown(strip), more = othersDrawn(strip,to);
      lane.name.textContent = name;
      lane.shows.textContent = label;
      lane.others.hidden = !more;
      lane.identity.title = name + ' · ' + instrument + '. Choose what this lane shows' + (more ? '. Others have points' : '');
      lane.identity.setAttribute('aria-label',name + ' · ' + label + (more ? ', others have points' : ''));
      lane.more.title = label + ' options for ' + name;
      lane.more.setAttribute('aria-label',lane.more.title);
      lane.canvas.setAttribute('aria-label',name + ' ' + label.toLowerCase() + '. Click to add a point. Drag or use arrows to adjust. Delete removes it.');
      lane.row.classList.toggle('is-active',strip === key);
    });
    revision = state()?.revision ?? -1;
    const next = saved();
    if (JSON.stringify(next) !== JSON.stringify(points)) selected = -1;
    points = next;
  }
  function activate(strip: string) {
    if (drag || pending) return false;
    sync();
    if (!lanes.has(strip)) return false;
    if (key !== strip) {
      menu?.close(false);
      lanes.get(key)?.row.classList.remove('is-active');
      key = strip; points = saved(); selected = -1;
      lanes.get(key)!.row.classList.add('is-active');
    }
    return true;
  }
  function show(strip: string, to: string) {
    if (!activate(strip)) return;
    showing.set(strip,to);
    revision = selected = -1; sync();
    lanes.get(strip)!.canvas.focus({preventScroll:true});
  }
  /** Nothing drawn, and set where a fade would end: there is nothing to fade. */
  const resting = (c: Control) => !points.length && Math.abs(c.rest - c.floor) < .02;
  let area = 0, count = 0, height = 0;
  function layout(reveal = false) {
    if (area !== rows.clientHeight || count !== lanes.size) {
      area = rows.clientHeight; count = lanes.size;
      height = clamp(Math.floor((area+8)/count)-8,52,96);
      rows.style.setProperty('--volume-height',height+'px');
      thumb.hidden = rows.scrollHeight <= area;
      if (!thumb.hidden) thumb.style.height = area * area / rows.scrollHeight + 'px';
      reveal = true;
    }
    if (reveal) {
      const top = lanes.get(key)!.row.offsetTop;
      rows.scrollTop = clamp(rows.scrollTop, top+height-area, top);
    }
    if (reveal) align();
  }
  function align() {
    if (!key) return;
    const offset = rows.scrollTop;
    timeline.setVolumeRows(height,offset);
    if (!thumb.hidden) thumb.style.transform = 'translateY(' + offset * area / rows.scrollHeight + 'px)';
  }
  rows.onscroll = () => { menu?.close(false); align(); };
  rows.addEventListener('wheel', e => {
    if (drag) { e.preventDefault(); return; }
    if (e.ctrlKey || e.metaKey) timeline.zoomBy(Math.exp(-e.deltaY*.01),e.clientX-well.getBoundingClientRect().left);
    else if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) timeline.scrollBy(e.deltaX);
    else if (e.shiftKey || rows.scrollHeight <= rows.clientHeight) timeline.scrollBy(e.deltaY);
    else return;
    e.preventDefault();
  },{passive:false});
  // A webview may deliver the rest of a drag to another row, or to
  // the ruler. Always measure against the canvas where the drag began.
  function unbindDrag() {
    window.removeEventListener('pointermove', move, true);
    window.removeEventListener('pointerup', finish, true);
    window.removeEventListener('pointercancel', abort, true);
  }
  function abort(e: PointerEvent) {
    if (drag?.id === e.pointerId) cancel();
  }
  function cancel() {
    if (!drag) return;
    unbindDrag();
    points = drag.before;
    drag = null;
    selected = -1;
  }
  function close() {
    if (!key) return;
    cancel(); menu?.close(false);
    cancelAnimationFrame(frame);
    window.removeEventListener('blur', cancel);
    rows.remove(); thumb.remove(); done.remove();
    heads.inert = false;
    band.classList.remove('has-volume');
    timeline.setVolumeRows(0,0);
    toggle.setAttribute('aria-pressed', 'false');
    key = '';
  }
  function open(strip: string) {
    if (pending) return;
    if (!length() || !state()?.document) { say('Add music to the song first.'); return; }
    if (busy()) { say('Finish recording to edit automation.'); return; }
    if (!key) {
      timeline.cancel(); timeline.select(null);
      heads.inert = true;
      band.classList.add('has-volume');
      tools.prepend(done); band.append(rows,thumb);
      toggle.setAttribute('aria-pressed', 'true');
      window.addEventListener('blur', cancel);
      frame = requestAnimationFrame(draw);
    }
    cancel(); menu?.close(false);
    key = strip; selected = revision = -1;
    sync(); layout(true);
    lanes.get(key)!.canvas.focus({preventScroll:true});
  }
  toggle.onclick = () => key ? close() : open('track' + looper.armed);

  /** The page has read the song an accepted edit made: the next edit names that revision, not the one before. */
  async function published(before: number) {
    const start = performance.now();
    while ((state()?.revision ?? -1) <= before) {
      if (snapshot.error) throw Error(snapshot.error);
      if (performance.now() - start > 15000) throw Error('The song is still updating. Check the curve before trying again.');
      await desktopStateNow();
      if ((state()?.revision ?? -1) <= before) await new Promise<void>(resolve => setTimeout(resolve, 16));
    }
  }
  async function commit(next: Point[], index = -1) {
    if (busy() || !state()?.document || (!pending && revision !== state()?.revision) || next.length > 512) {
      say(next.length > 512 ? 'A curve holds up to 512 points.' : 'Song changed. Please try that edit again.');
      revision = -1; sync(); return;
    }
    points = next; selected = index;
    // One edit at a time: what the hand makes meanwhile goes as one when this one shows.
    if (pending) { again = true; return; }
    const lane = key, strip = addressOf(lane), {to, label} = shown(), same = (curve: Point[]) => JSON.stringify(curve) === JSON.stringify(lanePoints(lane,to));
    if (same(next)) return;
    pending = true;
    try {
      do {
        again = false;
        const sent = next, from = revision;
        await desktopRack(to === 'volume' ? {kind: 'volume', strip, points: sent, revision: from} : {kind: 'lane', strip, to, points: sent, revision: from});
        await published(from);
        // Something else moved the curve since (an Undo): what was made on the old one goes.
        if (!same(sent)) throw Error('Song changed. Please try that edit again.');
        revision = state()!.revision;
        next = drag ? drag.before : points;
      } while (again && !same(next));
    } catch (error) {
      if (drag) cancel();
      revision = -1;
      say(error instanceof Error ? error.message : `Could not save the ${label.toLowerCase()} curve.`);
    } finally {
      pending = false;
      if (key && !drag) { revision = -1; sync(); }
    }
  }
  function remove(i: number) {
    if (!drag && i >= 0) void commit(points.filter((_, j) => j !== i));
  }
  function preset(name: string) {
    if (drag || pending) return;
    const [left, right] = range(), span = Math.min(meter(), (right - left) / 2);
    if (!(span > 0)) return;
    const {rest, floor} = shown();
    // A control that is off everywhere fades from or to its top.
    const flat = resting(shown()), gainAt = (curve: Point[], beat: number) => laneAt(curve, beat, rest);
    const a = name === 'in' ? left : name === 'out' ? right - span : clamp(looper.position, left, right - span);
    const b = a + span, before = flat ? 1 : gainAt(points, a), after = flat ? 1 : gainAt(points, b);
    let change: Point[], focus: number;
    if (name === 'duck') {
      // Follow the MCP envelope (native-audio/src/automation.rs). Include every
      // existing corner, even a zero in the middle or a point on a ramp.
      const ramp = span / 8, duck = 10 ** (-12 / 20);
      const beats = new Set([a, a + ramp, b - ramp, b]);
      for (const [beat] of points) if (a < beat && beat < b) beats.add(beat);
      change = [...beats].sort((x, y) => x - y).map(beat => {
        const depth = Math.min(1, (beat - a) / ramp, (b - beat) / ramp);
        return [beat, floor + (gainAt(points, beat) - floor) * (1 - depth * (1 - duck))];
      });
      focus = a + ramp;
    } else {
      change = name === 'in' ? [[a, floor], [b, after]] : [[a, before], [b, floor]];
      focus = name === 'in' ? a : b;
    }
    const prior = points.filter(([beat]) => beat < a), later = points.filter(([beat]) => beat > b);
    // Beyond the first/last point the engine holds its gain. Keep a cycle
    // fade local when looping is switched off, with a short return ramp.
    // A closer existing point already does this and must keep its gain.
    if (name === 'in' && a > 0) {
      const guard = Math.max(0, a - 1 / 32);
      if ((prior.at(-1)?.[0] ?? -1) < guard) prior.push([guard, gainAt(points, guard)]);
    }
    if (name === 'out' && b < length()) {
      const guard = Math.min(length(), b + 1 / 32);
      if ((later[0]?.[0] ?? Infinity) > guard) later.unshift([guard, gainAt(points, guard)]);
    }
    void commit([...prior, ...change, ...later], prior.length + change.findIndex(([beat]) => beat === focus));
  }
  const pad = 9;
  function geometry(canvas: HTMLCanvasElement) {
    const w = canvas.clientWidth, h = canvas.clientHeight, start = timeline.beatAt(0);
    const scale = 100 / (timeline.beatAt(100) - start), height = Math.max(1, h - 2*pad);
    const x = (b: number) => (b - start) * scale, y = (g: number) => pad + (1 - g) * height;
    return {w, h, start, scale, height, x, y};
  }
  function draw() {
    if (!length() || !state()?.document || busy()) { close(); return; }
    sync(); layout();
    frame = requestAnimationFrame(draw);
    const geo = geometry(lanes.get(key)!.canvas);
    if (!geo.w || !geo.h || !(geo.scale > 0)) return;
    const pos = looper.playhead ?? looper.position, dpr = window.devicePixelRatio || 1;
    const signature = [geo.w,geo.h,dpr,geo.start,geo.scale,length(),meter()].join('/');
    for (const [strip,lane] of lanes) {
      const control = shown(strip);
      // Its effect or shared channel went, or has another name.
      if (lane.shows.textContent !== control.label) { revision = -1; continue; }
      const curve = strip === key ? points : saved(strip), index = strip === key ? selected : -1;
      const value = control.text(curve[index]?.[1] ?? laneAt(curve,pos,control.rest));
      if (lane.readout.value !== value) lane.readout.value = value;
      // The timeline already paints the moving playhead. Only redraw changed envelopes.
      const stamp = signature + '/' + index + '/' + lane.ink + '/' + (curve.length ? '' : control.rest) + (index >= 0 && drag ? '/drag' : '');
      if (stamp === lane.lastDraw && curve === lane.lastPoints) continue;
      lane.lastDraw = stamp; lane.lastPoints = curve;
      paint(lane,control,curve,index,geo,dpr);
    }
  }
  // The curve's own surfaces: today's on a black band, the case's lanes and words on a colored one.
  function surface() {
    const css = getComputedStyle(band), of = (name: string, black: string) => css.getPropertyValue(name).trim() || black, worn = !!NoteDeal.current.band;
    const lane = of('--case-lane','#171612'), text = of('--case-white','#fff');
    return {grid: worn ? of('--note-rule','#ffffff12') + '88' : '#ffffff12', halo: worn ? lane + 'bb' : '#090909bb', chosen: text, edge: lane, label: worn ? of('--note-casing','#10100f') : '#10100f', words: text};
  }
  let faces: ReturnType<typeof surface> | null = null;
  NoteDeal.subscribe(() => { faces = null; revision = -1; for (const lane of lanes.values()) lane.lastDraw = ''; });
  function paint({canvas,ctx,ink}: ReturnType<typeof makeRow>, {rest, text: words}: Control, curve: Point[], index: number, geo: ReturnType<typeof geometry>, dpr: number) {
    const {w,h,start,scale,x,y} = geo;
    if (canvas.width !== Math.round(w*dpr) || canvas.height !== Math.round(h*dpr)) {
      canvas.width = Math.round(w*dpr); canvas.height = Math.round(h*dpr);
    }
    ctx.setTransform(dpr,0,0,dpr,0,0);
    ctx.clearRect(0,0,w,h);
    const bar = meter(), every = bar * Math.max(1, Math.ceil(16 / (bar * scale)));
    const face = faces ??= surface();
    ctx.fillStyle = face.grid;
    for (let b = Math.ceil(start / every) * every; b <= Math.min(length(), start + w / scale); b += every) ctx.fillRect(Math.round(x(b)),0,1,h);
    for (const gain of [0,.5,1]) ctx.fillRect(0,Math.round(y(gain)),w,1);
    ctx.beginPath(); ctx.moveTo(x(0),y(curve[0]?.[1] ?? rest));
    for (const [beat,gain] of curve) ctx.lineTo(x(beat), y(gain));
    ctx.lineTo(x(length()), y(laneAt(curve,length(),rest)));
    if (!curve.length) { ctx.setLineDash([5,4]); ctx.globalAlpha = .65; }
    ctx.strokeStyle = face.halo; ctx.lineWidth = 4; ctx.stroke();
    ctx.strokeStyle = ink; ctx.lineWidth = 2; ctx.stroke();
    ctx.setLineDash([]); ctx.globalAlpha = 1;
    curve.forEach(([beat,gain],i) => {
      if (x(beat) < -6 || x(beat) > w+6) return;
      ctx.beginPath(); ctx.arc(x(beat),y(gain),i === index ? 5.5 : 4.5,0,2*Math.PI);
      ctx.fillStyle = i === index ? face.chosen : ink; ctx.fill();
      ctx.strokeStyle = face.edge; ctx.lineWidth = 1.5; ctx.stroke();
    });
    const point = curve[index];
    if (point && drag && x(point[0]) >= 0 && x(point[0]) <= w) {
      const [b,g] = point, text = 'Bar ' + (1+Math.floor(b/bar)) + ' · ' + (1+b%bar).toFixed(2) + '   ' + words(g);
      ctx.font = '500 12px system-ui'; const tw = ctx.measureText(text).width + 16;
      const left = x(b)+tw+12 < w ? x(b)+10 : Math.max(1,x(b)-tw-10), top = clamp(y(g)-12,1,h-25);
      ctx.fillStyle = face.label; ctx.beginPath(); ctx.roundRect(left,top,tw,24,6); ctx.fill();
      ctx.fillStyle = face.words; ctx.fillText(text,left+8,top+16);
    }
  }
  function time(x: number, alt: boolean) {
    const beat = timeline.beatAt(x), grid = timeline.snap !== alt ? step() : .001;
    return clamp(Math.round(beat/grid)*grid,0,length());
  }
  function change(i: number, beat: number, gain: number) {
    const a = points[i-1]?.[0] ?? -1, b = points[i+1]?.[0] ?? Infinity;
    const next = points.slice();
    next[i] = [beat <= a || beat >= b ? points[i][0] : clamp(beat,0,length()), clamp(gain,0,1)];
    return next;
  }
  function bind(canvas: HTMLCanvasElement, strip: string, options: (from: {x: number; y: number}, keyboard: boolean) => void) {
    canvas.onfocus = () => activate(strip);
    function hit(e: MouseEvent, curve = points) {
      const r = canvas.getBoundingClientRect(), {x,y} = geometry(canvas);
      let index = -1, closest = 10;
      curve.forEach(([b,g],i) => {
        const d = Math.hypot(x(b) - (e.clientX-r.left), y(g) - (e.clientY-r.top));
        if (d < closest) { closest = d; index = i; }
      });
      return index;
    }
    canvas.onpointerdown = e => {
      if (e.button !== 0 || drag) return;
      if (pending ? strip !== key : !activate(strip)) return;
      canvas.focus({preventScroll:true});
      const r = canvas.getBoundingClientRect(), {x,y,height} = geometry(canvas);
      const px = e.clientX-r.left, py = e.clientY-r.top, before = points;
      if (px > x(length()) + 8) return;
      selected = hit(e);
      if (selected < 0) {
        const b = time(px,e.altKey), g = clamp(1-(py-pad)/height,0,1);
        const base: Point[] = points.length ? points : [[0,shown().rest],[length(),shown().rest]];
        points = base.filter(p => p[0] !== b);
        points.push([b,g]); points.sort((a,b) => a[0]-b[0]);
        selected = points.findIndex(p => p[0] === b);
      }
      const [b,g] = points[selected];
      drag = {id:e.pointerId, before, dx:x(b)-px, dy:y(g)-py, x:px, y:py};
      window.addEventListener('pointermove', move, true);
      window.addEventListener('pointerup', finish, true);
      window.addEventListener('pointercancel', abort, true);
      if (e.isTrusted) canvas.setPointerCapture(e.pointerId);
      e.preventDefault();
    };
    canvas.onpointermove = e => {
      if (!drag) canvas.style.cursor = hit(e, key === strip ? points : saved(strip)) < 0 ? 'crosshair' : 'grab';
    };
    canvas.onlostpointercapture = abort;
    // The lane's Menu at the pointer: Delete point is for the point under it.
    canvas.oncontextmenu = e => {
      e.preventDefault();
      if (!activate(strip)) return;
      selected = hit(e);
      options({x:e.clientX, y:e.clientY}, e.button !== 2);
    };
  }
  function move(e: PointerEvent) {
    if (!drag || drag.id !== e.pointerId) return;
    const canvas = lanes.get(key)!.canvas;
    const r = canvas.getBoundingClientRect(), {height} = geometry(canvas), px = e.clientX-r.left, py = e.clientY-r.top;
    const b = Math.abs(px-drag.x) < 2 ? points[selected][0] : time(px+drag.dx,e.altKey);
    points = change(selected,b,1-(py+drag.dy-pad)/height);
  }
  function finish(e: PointerEvent) {
    if (!drag || drag.id !== e.pointerId) return;
    const r = lanes.get(key)!.canvas.getBoundingClientRect();
    if (Math.hypot(e.clientX-r.left-drag.x,e.clientY-r.top-drag.y) >= 1) move(e);
    unbindDrag();
    drag = null; void commit(points,selected);
  }
  function handle(e: KeyboardEvent) {
    const target = e.target as Element;
    if (!key || menu?.open || target?.closest?.('input,textarea,select,dialog,[role=dialog],[role=menu],[contenteditable=true],#side-panel')) return false;
    if (e.key === 'Escape') drag ? cancel() : close();
    else if (e.key === 'Delete' || e.key === 'Backspace') deletePoint();
    else if (e.key.startsWith('Arrow')) {
      if (!drag && points[selected]) {
        const [b,g] = points[selected], delta = e.shiftKey ? 0.01 : 0.05;
        const dt = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
        const dg = e.key === 'ArrowUp' ? 1 : e.key === 'ArrowDown' ? -1 : 0;
        void commit(change(selected,b + dt * step(), g + dg * delta),selected);
      }
    } else if (!(e.metaKey || e.ctrlKey) || !['a','x','v','d','c','e'].includes(e.key.toLowerCase()) || (e.shiftKey && e.key.toLowerCase() === 'e')) return false;
    e.preventDefault(); e.stopPropagation(); return true;
  }
  const canDelete = () => !!key && !menu?.open && !drag && !!points[selected];
  function deletePoint() { if (canDelete()) remove(selected); }
  return {open,close,handle,isOpen:() => !!key,canDelete,deletePoint};
}
