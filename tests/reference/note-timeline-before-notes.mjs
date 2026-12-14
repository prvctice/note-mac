import { NoteDeal } from './note-deal.js';
import { Edit, LANES, lane, clamp, fn, EPS } from './timeline-edit.js';
import { createTimelineViewport } from './rust-timeline-view.js';
export const NoteTimeline = (function (root) {
    // The La Duelle poster inks and this load's deal (note-deal.js): each track is a curated pair, a block ink and
    // its letter ink; the cycle bar wears the deal's loop ink, as the Display's ↻ does.
    const POSTER = NoteDeal.INK;
    const NAMES = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B'], SHARP = [0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 1, 0];
    const EMPTY = ['Record with ● to fill the tracks'], EMPTY_2 = ['Record with ●', 'to fill the tracks'];
    const BAR = 4, RULER = 36, GAP = 8, RADIUS = 10, LANE_PAD = 4, ROW_MAX = 15, ROW_READ = 11, TINT = .14, TINT_MUTED = .07, EDGE_INK = .4, STRIP = 14, STRIP_INK = .3;
    const ZOOM_MIN = .25, ZOOM_MAX = 4, SPLIT_MIN = .2, SPLIT_MAX = .8;
    // A lane per track the band shows (LANES, lane(): timeline-edit.ts); perLane: one per lane. laneBox() divides the
    // height among them, laneAt() finds one.
    const isLane = (t) => Number.isInteger(t) && t >= 0 && t < LANES;
    const perLane = (fn) => Array.from({ length: LANES }, fn);
    const CYCLE_Y = 5, CYCLE_H = 8, CYCLE_ZONE = 20, GRAB = 8, EDGE = 7, LOOP_GRIP = 12, MOVED = 3, EMPTY_ROWS = [62, 63, 64, 65, 66, 67, 68, 69];
    const mod = (a, n) => (a % n + n) % n;
    const OCTAVE = (m) => NAMES[mod(m, 12)] + (Math.floor(m / 12) - 1);
    let probe = null;
    const rgbs = new Map();
    function rgb(css) {
        let v = rgbs.get(css);
        if (v)
            return v;
        let s = String(css || '').trim();
        if (!/^#([0-9a-f]{3}){1,2}$/i.test(s)) {
            probe = probe || document.createElement('canvas').getContext('2d');
            probe.fillStyle = '#000';
            probe.fillStyle = s || '#000';
            s = probe.fillStyle;
        }
        if (s[0] === '#') {
            if (s.length === 4)
                s = '#' + s[1] + s[1] + s[2] + s[2] + s[3] + s[3];
            const n = parseInt(s.slice(1), 16);
            v = [n >> 16 & 255, n >> 8 & 255, n & 255];
        }
        else {
            const m = s.match(/[\d.]+/g) || [0, 0, 0];
            v = [+m[0], +m[1], +m[2]];
        }
        rgbs.set(css, v);
        return v;
    }
    const css = (c, a = 1) => a === 1 ? `rgb(${c[0] | 0},${c[1] | 0},${c[2] | 0})` : `rgba(${c[0] | 0},${c[1] | 0},${c[2] | 0},${a})`;
    const over = (c, a, b) => [c[0] * a + b[0] * (1 - a), c[1] * a + b[1] * (1 - a), c[2] * a + b[2] * (1 - a)];
    function create(host, { looper, tempo = () => 120, deal = NoteDeal.current, meter = () => BAR, onTakes = null, onView = null, onSelect = null, follow: followAt = true, split: splitAt = .5 } = {}) {
        const canvas = document.createElement('canvas'), ctx = canvas.getContext('2d');
        canvas.className = 'note-timeline-canvas';
        canvas.setAttribute('aria-hidden', 'true');
        host.classList.add('note-timeline');
        host.appendChild(canvas);
        const motion = matchMedia('(prefers-reduced-motion: reduce)');
        let reduced = motion.matches;
        let removeMotion = () => { };
        let W = 0, H = 0, dpr = 0, active = false, raf = 0, dead = false, tone = null, geo = null, lastFrame = 0, msg = null;
        // The view: zoom (1 = VIEW_BARS bars across), scroll (the beat at the left edge), the follow (and its pause by
        // hand), the lanes' split.
        let drag = null;
        let viewport;
        let ro = null, listeners = [];
        try {
            const onMotion = (e) => { reduced = e.matches; kick(); };
            removeMotion = () => motion.removeEventListener('change', onMotion);
            motion.addEventListener('change', onMotion);
            const model = viewport = createTimelineViewport(LANES, followAt !== false, +splitAt);
            let inset = 0; // inset: the ruler's right px kept clear for the band's tools
            const widths = new Map(), cur = perLane(() => null), lanes = perLane(() => []), laneGeo = perLane(() => null), badges = [], boxes = [];
            const told = () => { if (onView)
                onView({ zoom: model.zoom, follow: model.follow, split: model.split }); };
            function readTokens() {
                const cs = getComputedStyle(host), g = (n) => cs.getPropertyValue(n).trim(), font = g('--note-font') || 'Helvetica Neue, Helvetica, Arial, sans-serif';
                const casing = rgb(g('--note-casing') || '#0d0d0c');
                tone = { font, text: rgb(g('--note-text') || '#f2efe8'), muted: rgb(g('--note-text-muted') || '#bdbab3'), faint: rgb(g('--note-text-faint') || '#a19e98'), casing,
                    cream: rgb(POSTER.cream), rec: rgb(POSTER.vermilion), loop: rgb(deal.ink('loop') || POSTER.sunny),
                    lane: over([255, 255, 255], .03, casing), laneArmed: over([255, 255, 255], .05, casing),
                    ruler: `400 12px ${font}`, line: `400 14px ${font}` };
                widths.clear();
                for (const k of tracks)
                    k.paints.clear();
            }
            function width(font, text) { const k = font + text; let w = widths.get(k); if (w === undefined) {
                ctx.font = font;
                w = ctx.measureText(text).width;
                if (widths.size > 600)
                    widths.clear();
                widths.set(k, w);
            } return w; }
            // The deal's track pairs. The selection ring is sunny, or white when a track's block is sunny itself.
            // A sounding note lights in the playhead's cream with its letter in the pair ink. (Swapping to the pair would fill it
            // with the letter ink: every deal's is dark, offblack, navy, royal, forest, and would vanish on the band.)
            const named = deal.tracks.map(i => ({ bg: i.bg, fg: i.fg }));
            const tracks = named.map(i => ({ bg: rgb(i.bg), fg: rgb(i.fg), pop: rgb(POSTER.cream), popText: rgb(i.fg), paints: new Map() }));
            const ringHex = named.some(i => i.bg.toLowerCase() === POSTER.sunny) ? POSTER.white : POSTER.sunny, ring = rgb(ringHex);
            // A track's ink at a tint over a lane colour, opaque (flat: overlapping regions merge into one block).
            function tint(t, a, bg) { const k = tracks[t], key = a + '|' + bg.join(); let p = k.paints.get(key); if (!p) {
                p = css(over(k.bg, a, bg));
                k.paints.set(key, p);
            } return p; }
            // Notes from the looper, per track: committed (sorted and indexed only when the looper's committed array changes)
            // and live (the pass being recorded: draft and open notes, read each frame).
            let src = null;
            const sorted = perLane(() => []), span = perLane(() => 0), live = perLane(() => []), byId = new Map();
            // The selection: kind 'notes' (ids), 'region' (a layer) or 'track', or null.
            const sel = new Set();
            let selKind = null, selLayer = null, selTrack = null;
            const NONE = [];
            function index(all, pass) {
                for (const l of live)
                    l.length = 0;
                for (const n of pass)
                    live[lane(n.track)].push(n);
                if (all === src)
                    return;
                src = all;
                const c = perLane(() => []);
                byId.clear();
                for (const n of all) {
                    const t = lane(n.track);
                    if (n.open || n.draft)
                        live[t].push(n);
                    else {
                        c[t].push(n);
                        if (n.id != null)
                            byId.set(n.id, n);
                    }
                }
                for (const id of [...sel])
                    if (!byId.has(id))
                        sel.delete(id);
                if (selKind === 'notes' && !sel.size) {
                    selKind = null;
                    if (onSelect)
                        queueMicrotask(selChanged);
                }
                for (let t = 0; t < LANES; t++) {
                    sorted[t] = c[t].sort((x, y) => x.beat - y.beat);
                    let d = 0;
                    for (const n of c[t])
                        if (n.duration > d)
                            d = n.duration;
                    span[t] = d;
                }
            }
            // The pitches a track uses (committed and live), ascending; cached per notes array.
            const used = perLane(() => null);
            let usedSrc = null;
            function pitches(t) {
                const mv = preview();
                if (mv && mv.dPitch) {
                    const set = new Set(pitches0(t));
                    for (const id of sel) {
                        const n = byId.get(id);
                        if (n && (lane(n.track)) === t) {
                            set.add(n.midi + mv.dPitch);
                        }
                    }
                    return [...set].sort((a, b) => a - b);
                }
                return pitches0(t);
            }
            function pitches0(t) {
                if (usedSrc !== src) {
                    usedSrc = src;
                    used.fill(null);
                }
                if (!used[t]) {
                    const set = new Set();
                    for (const n of sorted[t])
                        set.add(n.midi);
                    used[t] = [...set].sort((a, b) => a - b);
                }
                let list = used[t];
                // The pass being recorded adds its pitches (a new list only when one is new).
                if (live[t].length && live[t].some(n => !list.includes(n.midi))) {
                    const set = new Set(list);
                    for (const n of live[t])
                        set.add(n.midi);
                    list = [...set].sort((a, b) => a - b);
                }
                return !list.length && editable() && looper.length ? EMPTY_ROWS : list;
            }
            // A note drag being previewed (a move or resize that has travelled), drawn before the looper commits it.
            const preview = () => drag && (drag.kind === 'move' || drag.kind === 'resize') && drag.moved ? drag : null;
            // A note as drawn: a selected one follows the drag being previewed.
            function shown(n) {
                const d = preview();
                if (!d || n.id == null)
                    return n;
                if (d.kind === 'move' && sel.has(n.id))
                    return { beat: n.beat + d.dBeat, midi: n.midi + d.dPitch, duration: n.duration };
                if (d.kind === 'resize' && d.id === n.id)
                    return { beat: n.beat, midi: n.midi, duration: d.duration };
                return n;
            }
            function first(list, beat) { let a = 0, b = list.length; while (a < b) {
                const m = (a + b) >> 1;
                if (list[m].beat < beat)
                    a = m + 1;
                else
                    b = m;
            } return a; }
            function resize() {
                if (dead)
                    return false;
                const r = host.getBoundingClientRect(), w = Math.round(r.width), h = Math.round(r.height), d = root.devicePixelRatio || 1;
                if (w === W && h === H && d === dpr)
                    return false;
                W = w;
                H = h;
                dpr = d;
                model.resize(w, h);
                canvas.width = Math.max(1, Math.round(w * d));
                canvas.height = Math.max(1, Math.round(h * d));
                widths.clear();
                if (active)
                    draw();
                return true;
            }
            function rrect(x, y, w, h, r) { r = Math.max(0, Math.min(r, w / 2, h / 2)); ctx.beginPath(); ctx.moveTo(x + r, y); ctx.arcTo(x + w, y, x + w, y + h, r); ctx.arcTo(x + w, y + h, x, y + h, r); ctx.arcTo(x, y + h, x, y, r); ctx.arcTo(x, y, x + w, y, r); ctx.closePath(); }
            // The time axis: pixels per beat from the zoom (about four bars across at 1); x from a beat and back.
            const xOf = (b) => 2 + (b - model.scroll) * model.pixelsPerBeat, beatOf = (x) => model.scroll + (x - 2) / model.pixelsPerBeat;
            const regionStep = () => model.pixelsPerBeat >= 48 ? 1 : model.meter;
            const laneBox = () => model.laneBox();
            // Where the music is: the looper's position (a loop's phase, the first take counting up), and whether it runs.
            function where() {
                const st = looper ? looper.state : 'empty', L = looper && looper.length || 0, b = looper ? looper.beat : null;
                const running = b != null && Number.isFinite(b);
                let play = looper && Number.isFinite(looper.position) ? looper.position : 0;
                if (st === 'empty')
                    play = 0;
                return { st, L, running, play, recording: st === 'recording' || st === 'overdubbing', loop: !looper || looper.loop !== false };
            }
            // The cycle: the looper's own range when it has one (it can start anywhere), else the whole length.
            const canCycle = () => fn(looper, 'setCycle') && !!looper.cycle;
            function cycle(L) {
                if (canCycle()) {
                    const c = looper.cycle;
                    return { start: Math.max(0, +c.start || 0), end: +c.end || L };
                }
                return { start: 0, end: L };
            }
            // Regions: the looper's own, active takes only (a take group shows the take it plays; the others are not drawn,
            // so looping passes never pile up); the pass being recorded ends at the playhead.
            function regions(w) {
                const out = [];
                for (const r of looper.regions() || [])
                    if (r.active !== false)
                        out.push({ track: lane(r.track), layer: r.layer, start: Math.max(0, +r.start || 0),
                            end: r.live ? Math.max(+r.end || 0, w.play) : +r.end || 0, live: !!r.live, group: r.group || null, take: r.take || 1, takes: r.takeCount || 1 });
                return out;
            }
            function draw() {
                const rawMeter = +meter();
                if (dead)
                    return false;
                model.setMeter(rawMeter);
                if (!W || !H || dead)
                    return false;
                if (!tone)
                    readTokens();
                const now = performance.now(), dt = lastFrame ? Math.min(.1, (now - lastFrame) / 1000) : 0;
                lastFrame = now;
                const w = where(), { L, running, play, recording } = w;
                index(looper && looper.notes ? looper.notes(false) || NONE : NONE, fn(looper, 'pass') ? looper.pass() || NONE : NONE);
                const info = looper && looper.trackInfo ? looper.trackInfo() || [] : [], armed = looper && lane(looper.armed);
                const regs = regions(w);
                if (selKind === 'region' && !regs.some(g => g.layer === selLayer && !g.live)) {
                    selKind = null;
                    selLayer = null;
                    queueMicrotask(selChanged);
                }
                if (dead)
                    return false;
                let regionEnd = -Infinity;
                for (const r of regs)
                    regionEnd = Math.max(regionEnd, r.end);
                let easing = model.advance(dt, L, play, running, regionEnd, !!drag, reduced);
                const viewBeats = (W - 4) / model.pixelsPerBeat;
                const lb = laneBox(), top = (t) => lb.top[t], laneH = (t) => lb.h[t];
                geo = { lb, L, viewBeats };
                const b0 = beatOf(0), b1 = beatOf(W);
                ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
                ctx.clearRect(0, 0, W, H);
                const px = (v) => Math.round(v * dpr) / dpr, T = tone.text;
                // The ruler: the cycle bar on top (its ends grips), bar numbers and ticks below it. Bars past the end are fainter.
                // Its right `inset` px are the band's tools'.
                ctx.save();
                ctx.beginPath();
                ctx.rect(0, 0, Math.max(0, W - inset), RULER);
                ctx.clip();
                const cy = drag && drag.cycle ? drag.cycle : cycle(L);
                if (cy.end > cy.start) {
                    const x0 = xOf(cy.start), x1 = xOf(cy.end), on = w.loop, ink = on ? css(tone.loop) : css([255, 255, 255], .2), grip = on ? css(tone.loop) : css([255, 255, 255], .34);
                    ctx.fillStyle = ink;
                    rrect(px(x0), CYCLE_Y, Math.max(4, px(x1) - px(x0)), CYCLE_H, CYCLE_H / 2);
                    ctx.fill();
                    // The grips: a taller tab at each end that can move (the start only when the cycle can start anywhere).
                    ctx.fillStyle = grip;
                    if (canCycle() || fn(looper, 'setLength')) {
                        rrect(px(x1) - 5, CYCLE_Y - 3, 5, CYCLE_H + 6, 2.5);
                        ctx.fill();
                    }
                    if (canCycle()) {
                        rrect(px(x0), CYCLE_Y - 3, 5, CYCLE_H + 6, 2.5);
                        ctx.fill();
                    }
                    ctx.fillStyle = css(tone.casing, on ? .55 : .6);
                    ctx.fillRect(px(x1) - 3.5, CYCLE_Y, 1, CYCLE_H);
                    if (canCycle())
                        ctx.fillRect(px(x0) + 2.5, CYCLE_Y, 1, CYCLE_H);
                }
                const grid = [], fine = model.pixelsPerBeat / 4 >= 11 ? .25 : model.pixelsPerBeat >= 14 ? 1 : model.meter;
                for (let i = Math.max(0, Math.floor(b0 / fine) * fine); i <= b1 + fine; i += fine) {
                    const x = px(xOf(i));
                    if (x < -1 || x > W + 1)
                        continue;
                    const bar = Math.abs(i / model.meter - Math.round(i / model.meter)) < 1e-6, beat = Math.abs(i - Math.round(i)) < 1e-6, inside = !L || i < L + 1e-6;
                    grid.push([x, bar ? 2 : beat ? 1 : 0]);
                    if (beat) {
                        ctx.fillStyle = css(T, (bar ? .26 : .13) * (inside ? 1 : .6));
                        ctx.fillRect(x, RULER - (bar ? 9 : 4), 1, bar ? 9 : 4);
                    }
                    if (bar) {
                        const near = L > 0 || recording ? clamp((Math.abs(x + 8 - xOf(play)) - 10) / 14, 0, 1) : 1;
                        ctx.font = tone.ruler;
                        ctx.fillStyle = css(i === 0 ? T : tone.faint, (inside ? .85 : .45) * near);
                        ctx.fillText(String(Math.round(i / model.meter) + 1), x + 5, RULER - 8);
                    }
                }
                ctx.restore();
                // The lanes: a faint flat strip each (lifted for the armed track), a piano roll's rows and the grid, then the
                // regions and their notes.
                badges.length = 0;
                boxes.length = 0;
                for (let t = 0; t < LANES; t++) {
                    const y0 = top(t), lh = laneH(t), laneBg = t === armed ? tone.laneArmed : tone.lane, muted = !!(info[t] && info[t].muted), soloOut = !muted && info.some((q, i) => i !== t && q && q.soloed) && !(info[t] && info[t].soloed);
                    ctx.save();
                    rrect(0, y0, W, lh, RADIUS);
                    ctx.clip();
                    ctx.fillStyle = css(laneBg);
                    ctx.fillRect(0, y0, W, lh);
                    // Rows: one per semitone over the pitches present (a semitone of air each side, rows no taller than ROW_MAX)
                    // while that leaves rows tall enough to letter (ROW_READ); a wider range keeps only the rows of the pitches it
                    // uses, still in pitch order, so every note keeps a readable height. The regions' strips keep the top.
                    const pad = 2 + STRIP + 3, inner = lh - pad - LANE_PAD, used = pitches(t);
                    let r = null;
                    if (used.length && inner > 4) {
                        let lo = used[0] - 1, hi = used[used.length - 1] + 1;
                        const need = Math.ceil(inner / ROW_MAX);
                        let rows = hi - lo + 1;
                        if (rows < need) {
                            const add = need - rows;
                            lo -= Math.floor(add / 2);
                            hi += Math.ceil(add / 2);
                            rows = need;
                        }
                        if (inner / rows >= ROW_READ) {
                            const c = cur[t];
                            if (!c || c.used || reduced || !dt)
                                cur[t] = { lo, hi };
                            else {
                                const e = 1 - Math.exp(-dt / .18);
                                c.lo += (lo - c.lo) * e;
                                c.hi += (hi - c.hi) * e;
                                if (Math.abs(c.lo - lo) > .01 || Math.abs(c.hi - hi) > .01)
                                    easing = true;
                                else {
                                    c.lo = lo;
                                    c.hi = hi;
                                }
                            }
                            const k = cur[t], rp = inner / (k.hi - k.lo + 1);
                            r = { rp, rows: [], yOf: m => y0 + pad + (k.hi - m) * rp };
                            for (let m = Math.ceil(k.lo); m <= Math.floor(k.hi); m++)
                                r.rows.push(m);
                        }
                        else {
                            const rp = Math.min(ROW_MAX, inner / used.length), off = (inner - rp * used.length) / 2, at = new Map(used.map((m, i) => [m, used.length - 1 - i]));
                            cur[t] = { used: true };
                            r = { rp, rows: used, yOf: m => y0 + pad + off + at.get(m) * rp };
                        }
                    }
                    else
                        cur[t] = null;
                    const rp = r ? r.rp : 0, yOf = r ? r.yOf : null;
                    laneGeo[t] = { y0, h: lh, r };
                    // Black-key rows a shade darker, as on a piano roll, when the rows are tall enough to tell apart.
                    if (r && rp >= 5) {
                        ctx.fillStyle = css(tone.casing, .38);
                        for (const m of r.rows)
                            if (SHARP[mod(m, 12)])
                                ctx.fillRect(0, px(yOf(m)), W, px(yOf(m) + rp) - px(yOf(m)));
                    }
                    for (const [x, k] of grid) {
                        if (k === 0 && !r)
                            continue;
                        ctx.fillStyle = css(T, k === 2 ? .075 : k === 1 ? .035 : .018);
                        ctx.fillRect(x, y0, 1, lh);
                    }
                    if (L > 0 && xOf(L) < W) {
                        ctx.fillStyle = css(tone.casing, .35);
                        ctx.fillRect(px(xOf(L)), y0, W, lh);
                    }
                    // Regions: a rounded block at a low tint of the ink, its top strip (the handle) a stronger tint with its take
                    // badge, "2/3", at the left and the loop handle at the right; the region being moved stays, faint, where it was.
                    const rTop = y0 + 2, rH = lh - 4, regionBg = tint(t, muted ? TINT_MUTED : TINT, laneBg), stripBg = tint(t, muted ? STRIP_INK / 2 : STRIP_INK, laneBg), k = tracks[t];
                    for (const g of regs) {
                        if (g.track !== t)
                            continue;
                        const x0 = xOf(g.start), x1 = xOf(g.end);
                        if (x1 < 0 || x0 > W || x1 - x0 < .5)
                            continue;
                        const rx = px(x0), rw = Math.max(2, px(x1) - px(x0)), moving = drag && drag.kind === 'region' && drag.moved && drag.layer === g.layer;
                        if (moving)
                            ctx.globalAlpha = .4;
                        ctx.fillStyle = regionBg;
                        rrect(rx, rTop, rw, rH, 6);
                        ctx.fill();
                        ctx.save();
                        rrect(rx, rTop, rw, rH, 6);
                        ctx.clip();
                        ctx.fillStyle = stripBg;
                        ctx.fillRect(rx, rTop, rw, STRIP);
                        ctx.restore();
                        ctx.globalAlpha = 1;
                        if (!g.live)
                            boxes.push({ x0, x1, y0: rTop, y1: rTop + rH, track: t, layer: g.layer, start: g.start, end: g.end });
                        let left = x0 + 5;
                        if (g.takes > 1) {
                            const label = g.take + '/' + g.takes, f = `600 10px ${tone.font}`, bw = Math.round(width(f, label)) + 10, bx = clamp(Math.max(x0, 0) + 5, x0 + 5, x1 - bw - 5);
                            if (bx >= x0 + 2) {
                                ctx.fillStyle = css(k.bg);
                                rrect(bx, rTop + 1, bw, STRIP - 2, 4);
                                ctx.fill();
                                ctx.font = f;
                                ctx.fillStyle = css(k.fg);
                                ctx.fillText(label, bx + 5, rTop + STRIP / 2 + 3.6);
                                badges.push({ x: bx, y: rTop + 1, w: bw, h: STRIP - 2, track: t, group: g.group, live: g.live });
                                left = bx + bw + 5;
                            }
                        }
                        // The loop handle: a small loop glyph at the strip's right end, in the ink.
                        if (!g.live && rw > 40 && fn(looper, 'regionLoop')) {
                            const hx = x1 - 9, hy = rTop + STRIP / 2;
                            ctx.strokeStyle = css(k.bg);
                            ctx.lineWidth = 1.5;
                            ctx.beginPath();
                            ctx.arc(hx, hy, 3.5, Math.PI * .15, Math.PI * 1.85);
                            ctx.stroke();
                            ctx.beginPath();
                            ctx.moveTo(hx + 3.6, hy - 4.2);
                            ctx.lineTo(hx + 3.6, hy - .6);
                            ctx.lineTo(hx + .2, hy - 1.4);
                            ctx.stroke();
                        }
                    }
                    // Notes: a bar on its row, as long as it lasts, one row tall (a hair of air between rows).
                    const list = lanes[t] = [];
                    if (r) {
                        const h = Math.max(2, rp - (rp >= 11 ? 1.5 : 1)), rad = Math.min(3.5, h / 2);
                        const put = (n, b, d, midi = n.midi) => {
                            const x = xOf(b), wd = Math.max(3, d * model.pixelsPerBeat - 1); // a pixel of air before the next note on the row
                            if (x > W || x + wd < 0)
                                return;
                            const sounding = (running || n.open) && !muted && !soloOut && play >= b - 1e-6 && play < b + d + .02;
                            const y = yOf(midi);
                            if (y == null || Number.isNaN(y))
                                return;
                            list.push({ x, y: y + (rp - h) / 2, w: wd, h, midi, note: n.open || n.draft ? null : n, pop: sounding && !(drag && drag.moved && sel.has(n.id)), sel: n.id != null && sel.has(n.id),
                                past: L > 0 && !n.open && !n.draft && b >= L - 1e-6, dim: drag && drag.kind === 'region' && drag.moved && n.layer === drag.layer });
                        };
                        const add = (n0) => {
                            const n = shown(n0), e = n.beat + n.duration;
                            if (L > 0 && w.loop && e > L + 1e-6 && n.beat < L) {
                                put(n0, n.beat, L - n.beat, n.midi);
                                put(n0, 0, e - L, n.midi);
                            }
                            else
                                put(n0, n.beat, n.duration, n.midi);
                        };
                        const s = sorted[t];
                        if (preview())
                            for (const n of s)
                                add(n);
                        else
                            for (let i = first(s, b0 - span[t] - 1); i < s.length && s[i].beat <= b1; i++)
                                add(s[i]);
                        for (const n of live[t])
                            add(n);
                        // Letters: inside the bar where they fit; else just after it, on the region, when the row is clear.
                        const fs = clamp(Math.round(h * .85), 8, 11), font = `600 ${fs}px ${tone.font}`, base = fs * .36, lettered = h >= 7.5;
                        const rows = new Map();
                        for (const e of list) {
                            let a = rows.get(e.midi);
                            if (!a)
                                rows.set(e.midi, a = []);
                            a.push(e);
                        }
                        for (const a of rows.values()) {
                            a.sort((p, q) => p.x - q.x);
                            for (let i = 0; i < a.length; i++) {
                                const e = a[i], name = NAMES[mod(e.midi, 12)], tw = width(font, name);
                                if (!lettered || muted)
                                    continue;
                                if (e.w >= tw + 8) {
                                    e.tx = e.x + Math.min(5, (e.w - tw) / 2);
                                    e.inside = true;
                                }
                                else {
                                    const next = i + 1 < a.length ? a[i + 1].x : Infinity;
                                    if (next - (e.x + e.w) >= tw + 6)
                                        e.tx = e.x + e.w + 3, e.inside = false;
                                }
                                if (e.tx != null) {
                                    e.font = font;
                                    e.base = base;
                                }
                            }
                        }
                        // A block is its ink, flat; the sounding one lights. Letters inside a block are the pair ink; a letter set just
                        // after a short note sits on the region, so it takes the block ink.
                        for (const e of list) {
                            rrect(e.x, e.y, e.w, e.h, rad);
                            if (muted) {
                                ctx.lineWidth = 1;
                                ctx.setLineDash([2, 2]);
                                ctx.strokeStyle = tint(t, .6, laneBg);
                                ctx.stroke();
                                ctx.setLineDash([]);
                                continue;
                            }
                            if (e.past || soloOut || e.dim)
                                ctx.globalAlpha = .38; // past the end, another track soloed (silent), or being moved
                            ctx.fillStyle = css(e.pop ? k.pop : k.bg);
                            ctx.fill();
                            if (e.tx != null) {
                                ctx.font = e.font;
                                ctx.fillStyle = e.inside ? css(e.pop ? k.popText : k.fg) : css(e.pop ? k.pop : k.bg);
                                ctx.fillText(NAMES[mod(e.midi, 12)], e.tx, e.y + e.h / 2 + e.base);
                            }
                            ctx.globalAlpha = 1;
                        }
                        // Overlapping notes on a row (allowed, as in GarageBand): a note that starts inside the one before it is set
                        // off by a hairline of the casing at its start, so the two never read as one bar.
                        ctx.fillStyle = css(tone.casing);
                        if (!muted)
                            for (const a of rows.values())
                                for (let i = 1; i < a.length; i++) {
                                    const p = a[i - 1], e = a[i];
                                    if (e.x < p.x + p.w - .5 && e.x > p.x + .5)
                                        ctx.fillRect(e.x - .75, e.y, 1.5, e.h);
                                }
                        // Selected notes: a ring a hair outside the bar (the bar keeps its inks).
                        ctx.lineWidth = 1.5;
                        ctx.strokeStyle = css(ring);
                        for (const e of list)
                            if (e.sel) {
                                rrect(e.x - 2.25, e.y - 2.25, e.w + 4.5, e.h + 4.5, rad + 2);
                                ctx.stroke();
                            }
                    }
                    // The selected region wears the ring round its block; the selected track round its lane.
                    ctx.lineWidth = 1.5;
                    ctx.strokeStyle = css(ring);
                    if (selKind === 'region')
                        for (const b of boxes)
                            if (b.track === t && b.layer === selLayer) {
                                rrect(b.x0 + .75, b.y0 + .75, b.x1 - b.x0 - 1.5, b.y1 - b.y0 - 1.5, 6);
                                ctx.stroke();
                            }
                    ctx.restore();
                    if (selKind === 'track' && selTrack === t) {
                        ctx.lineWidth = 1.5;
                        ctx.strokeStyle = css(ring);
                        rrect(.75, y0 + .75, W - 1.5, lh - 1.5, RADIUS);
                        ctx.stroke();
                    }
                }
                // A region being moved: its block where it would land (in the other lane when dragged there), ringed, with its
                // notes when it stays on its track. A loop drag: its repeats, ghosted, whole regions to the right.
                if (drag && drag.kind === 'region' && drag.moved) {
                    const b = drag.box, t = drag.toTrack, y0 = top(t) + 2, h = laneH(t) - 4, x0 = xOf(b.start + drag.dBeat), x1 = xOf(b.end + drag.dBeat);
                    ctx.fillStyle = tint(t, TINT * 1.6, t === armed ? tone.laneArmed : tone.lane);
                    rrect(x0, y0, x1 - x0, h, 6);
                    ctx.fill();
                    ctx.lineWidth = 1.5;
                    ctx.strokeStyle = css(ring);
                    rrect(x0 + .75, y0 + .75, x1 - x0 - 1.5, h - 1.5, 6);
                    ctx.stroke();
                    if (t === b.track)
                        for (const e of lanes[t])
                            if (e.dim) {
                                ctx.fillStyle = css(tracks[t].bg);
                                rrect(e.x + drag.dBeat * model.pixelsPerBeat, e.y, e.w, e.h, Math.min(3.5, e.h / 2));
                                ctx.fill();
                            }
                    const label = (drag.dBeat >= 0 ? '+' : '−') + fmtBeats(Math.abs(drag.dBeat)) + (t !== b.track ? ' · Track ' + (t + 1) : ''), f = `500 11px ${tone.font}`, tw = width(f, label);
                    ctx.fillStyle = css(tone.casing, .85);
                    rrect(x0 + 6, y0 + STRIP + 6, tw + 10, 16, 4);
                    ctx.fill();
                    ctx.font = f;
                    ctx.fillStyle = css(tone.cream);
                    ctx.fillText(label, x0 + 11, y0 + STRIP + 18);
                }
                if (drag && drag.kind === 'loop' && drag.times > 0) {
                    const b = drag.box, len = b.end - b.start, y0 = b.y0, h = b.y1 - b.y0;
                    ctx.setLineDash([3, 3]);
                    ctx.lineWidth = 1.5;
                    ctx.strokeStyle = css(tracks[b.track].bg, .8);
                    for (let i = 1; i <= drag.times; i++) {
                        const x0 = xOf(b.start + i * len), x1 = xOf(b.end + i * len);
                        ctx.fillStyle = tint(b.track, TINT * .7, b.track === armed ? tone.laneArmed : tone.lane);
                        rrect(x0 + 1, y0, x1 - x0 - 2, h, 6);
                        ctx.fill();
                        rrect(x0 + 1.75, y0 + .75, x1 - x0 - 3.5, h - 1.5, 6);
                        ctx.stroke();
                    }
                    ctx.setLineDash([]);
                    const label = '×' + (drag.times + 1), f = `600 11px ${tone.font}`, tw = width(f, label), lx = xOf(b.start + (drag.times + 1) * len) - tw - 14;
                    ctx.fillStyle = css(tone.casing, .85);
                    rrect(lx - 5, y0 + STRIP + 6, tw + 10, 16, 4);
                    ctx.fill();
                    ctx.font = f;
                    ctx.fillStyle = css(tone.cream);
                    ctx.fillText(label, lx, y0 + STRIP + 18);
                }
                // While notes move: the anchor's pitch and octave beside it. A marquee: a faint cream frame.
                if (preview() && drag.kind === 'move') {
                    const n = byId.get(drag.id), t = n && (lane(n.track)), e = n && lanes[t].find(q => q.note === n);
                    if (e) {
                        const label = OCTAVE(n.midi + drag.dPitch), f = `500 11px ${tone.font}`, tw = width(f, label), lx = Math.min(e.x + e.w + 8, W - tw - 6);
                        ctx.fillStyle = css(tone.casing, .85);
                        rrect(lx - 4, e.y + e.h / 2 - 8, tw + 8, 16, 4);
                        ctx.fill();
                        ctx.font = f;
                        ctx.fillStyle = css(tone.cream);
                        ctx.fillText(label, lx, e.y + e.h / 2 + 4);
                    }
                }
                if (drag && drag.kind === 'marquee' && drag.moved) {
                    const x = Math.min(drag.x0, drag.x1), y = Math.min(drag.y0, drag.y1), mw = Math.abs(drag.x1 - drag.x0), mh = Math.abs(drag.y1 - drag.y0);
                    ctx.fillStyle = css(tone.cream, .07);
                    ctx.fillRect(x, y, mw, mh);
                    ctx.strokeStyle = css(tone.cream, .55);
                    ctx.lineWidth = 1;
                    ctx.strokeRect(px(x) + .5, px(y) + .5, px(mw), px(mh));
                }
                // The playhead: a flat 2px cream line from the ruler down, its disc in the ruler (vermilion while recording)
                // ticking with the beat.
                const X = xOf(play);
                if (X >= -6 && X <= W + 6 && (L > 0 || recording)) {
                    const secs = 60 / (tempo() || 120), tick = running && !reduced ? Math.max(0, 1 - mod(play, 1) * secs / .16) * (mod(play, model.meter) < 1 ? 1 : .55) : 0;
                    ctx.fillStyle = css(tone.cream);
                    ctx.fillRect(px(X) - 1, RULER - 6, 2, H - RULER + 6);
                    ctx.fillStyle = css(recording ? tone.rec : tone.cream);
                    ctx.beginPath();
                    ctx.arc(px(X), RULER - 10, 4.5 + 1.5 * tick, 0, Math.PI * 2);
                    ctx.fill();
                }
                // Empty: one quiet line on the armed lane.
                const want = w.st === 'empty' ? 1 : 0;
                msg = msg === null || reduced ? want : msg + (want - msg) * (1 - Math.exp(-dt / .12));
                if (Math.abs(msg - want) < .01)
                    msg = want;
                if (msg > 0) {
                    let copy = EMPTY, lw = width(tone.line, EMPTY[0]);
                    if (lw > W - 48) {
                        copy = EMPTY_2;
                        lw = Math.max(...copy.map(l => width(tone.line, l)));
                    }
                    const my = top(armed) + laneH(armed) / 2 + 5;
                    ctx.globalAlpha = msg;
                    ctx.font = tone.line;
                    ctx.fillStyle = css(tone.muted);
                    ctx.textAlign = 'center';
                    copy.forEach((l, i) => ctx.fillText(l, W / 2, my + (i - (copy.length - 1) / 2) * 19));
                    ctx.textAlign = 'left';
                    ctx.globalAlpha = 1;
                }
                // Frames go on only while something moves: time, an easing, a gesture, the empty line's fade.
                return running || easing || !!drag || msg !== want;
            }
            // Beats as words for a drag's label: whole bars ("2 bars"), else beats.
            function fmtBeats(b) { const n = b / model.meter; return Number.isInteger(Math.round(n * 1e6) / 1e6) ? Math.round(n) + (Math.round(n) === 1 ? ' bar' : ' bars') : (Math.round(b * 100) / 100) + (b === 1 ? ' beat' : ' beats'); }
            function frame() {
                raf = 0;
                if (!active || dead)
                    return;
                if ((root.devicePixelRatio || 1) !== dpr && resize())
                    return void (raf = requestAnimationFrame(frame));
                if (draw())
                    raf = requestAnimationFrame(frame);
                else
                    lastFrame = 0;
            }
            // The one frame loop: it runs while something moves and sleeps otherwise; refresh() (the looper's publish), input
            // and a resize wake it.
            function kick() { if (!active || dead || raf)
                return; raf = requestAnimationFrame(frame); }
            // ===== Zoom, scroll, follow and split
            function zoomTo(z, x) {
                if (!W)
                    return;
                const old = model.scaleAt(model.zoom);
                if (!old)
                    return;
                // The scale is captured before where(); current view state is read after it.
                const play = x == null ? where().play : 0;
                if (dead)
                    return;
                if (model.zoomTo(z, x, play, old)) {
                    kick();
                    told();
                }
            }
            const zoomBy = (f, x) => zoomTo(model.zoom * f, x);
            function zoomFit() {
                if (!W)
                    return;
                let end = looper.length || 0;
                for (const r of looper.regions() || [])
                    end = Math.max(end, +r.end || 0);
                if (dead)
                    return;
                if (!end) {
                    zoomTo(1, 0);
                    if (!dead)
                        model.resetScroll();
                    return;
                }
                model.fit(end);
                kick();
                told();
            }
            function scrollBy(px) { if (model.pan(px))
                kick(); }
            function onWheel(e) {
                if (!active)
                    return;
                const r = canvas.getBoundingClientRect(), x = e.clientX - r.left, unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? W : 1;
                if (e.ctrlKey || e.metaKey) {
                    e.preventDefault();
                    zoomBy(Math.exp(-e.deltaY * unit * .01), x);
                    return;
                }
                const d = (Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY) * unit;
                if (!d)
                    return;
                e.preventDefault();
                scrollBy(d);
            }
            function setFollow(on) { if (model.setFollow(!!on)) {
                kick();
                told();
            } }
            function setSplit(v) { if (model.setSplit(+v)) {
                kick();
                told();
            } }
            // ===== Selection and commands
            const editable = () => fn(looper, 'editNotes') && fn(looper, 'batch');
            const selected = () => [...sel].map(id => byId.get(id)).filter(Boolean);
            let told2 = '';
            function selChanged() { const k = selKind + ':' + selTrack; if (k !== told2) {
                told2 = k;
                if (onSelect)
                    onSelect(selection());
            } kick(); }
            function setSelection(ids) {
                const next = new Set([...ids].filter(id => byId.has(id)));
                sel.clear();
                for (const id of next)
                    sel.add(id);
                selKind = next.size ? 'notes' : null;
                selLayer = selTrack = null;
                selChanged();
            }
            function select(s) {
                sel.clear();
                selKind = null;
                selLayer = selTrack = null;
                if (s && s.kind === 'notes')
                    return setSelection(s.ids || []);
                if (s && s.kind === 'region' && s.layer != null) {
                    selKind = 'region';
                    selLayer = s.layer;
                }
                else if (s && s.kind === 'track' && isLane(s.track)) {
                    selKind = 'track';
                    selTrack = s.track;
                }
                selChanged();
            }
            function regionOf(layer) { for (const r of looper.regions() || [])
                if (r.layer === layer && !r.live)
                    return r; return null; }
            function selection() {
                if (selKind === 'notes') {
                    const notes = selected();
                    return { kind: 'notes', track: notes.length ? (lane(notes[0].track)) : null, ids: notes.map(n => n.id), layer: null };
                }
                if (selKind === 'region') {
                    const r = regionOf(selLayer);
                    return r ? { kind: 'region', track: lane(r.track), ids: [], layer: selLayer, start: r.start, end: r.end } : { kind: null, track: null, ids: [], layer: null };
                }
                if (selKind === 'track')
                    return { kind: 'track', track: selTrack, ids: [], layer: null };
                return { kind: null, track: null, ids: [], layer: null };
            }
            // The track a command acts on: the selection's, else the armed one.
            const targetTrack = () => { const s = selection(); return s.track != null ? s.track : lane(looper.armed); };
            let clipboard = null; // {kind: 'notes', notes, span} | {kind: 'regions', clip}
            // Whether a command applies now (menus enable from it).
            function can(name) {
                const s = selection();
                switch (name) {
                    case 'delete': return s.kind === 'notes' || s.kind === 'region' && fn(looper, 'regionDelete') || s.kind === 'track' && ((looper.trackInfo()[s.track] || {}).notes > 0);
                    case 'selectAll': return byId.size > 0;
                    case 'copy': return s.kind === 'notes' || s.kind === 'region' && fn(looper, 'regionsCopy');
                    case 'paste': return !!clipboard && (looper.length > 0) && (clipboard.kind === 'notes' || fn(looper, 'regionsPaste'));
                    case 'duplicate': return s.kind === 'notes' || s.kind === 'region' && fn(looper, 'regionDuplicate');
                    case 'split': {
                        const p = where().play;
                        return s.kind === 'region' && fn(looper, 'regionSplit') && p > s.start + EPS && p < s.end - EPS;
                    }
                    case 'cycleToSelection': return canCycle() && (s.kind === 'region' || s.kind === 'notes');
                    case 'deselect': return s.kind != null;
                    default: return name.startsWith('nudge:') ? s.kind === 'notes' : false;
                }
            }
            // Runs a command on the selection (keys and menus; the pointer calls the same Edit commands). {done, message}.
            function run(name) {
                if (drag || !editable() || !can(name))
                    return { done: false };
                const s = selection(), play = where().play, L = looper.length || 0;
                switch (name) {
                    case 'delete':
                        if (s.kind === 'notes') {
                            Edit.remove(looper, s.ids);
                            setSelection([]);
                            return { done: true };
                        }
                        if (s.kind === 'region') {
                            Edit.regionDelete(looper, s.layer);
                            select(null);
                            return { done: true, message: 'Region deleted' };
                        }
                        Edit.clearTrack(looper, s.track);
                        return { done: true, message: 'Track ' + (s.track + 1) + ' cleared' };
                    case 'selectAll': {
                        const t = s.kind ? s.track : null;
                        setSelection([...byId.values()].filter(n => t == null || (lane(n.track)) === t).map(n => n.id));
                        return { done: true };
                    }
                    case 'copy':
                        if (s.kind === 'notes') {
                            clipboard = { kind: 'notes', ...Edit.clip(selected()) };
                            return { done: true, message: 'Copied ' + s.ids.length + (s.ids.length === 1 ? ' note' : ' notes') };
                        }
                        clipboard = { kind: 'regions', clip: looper.regionsCopy([s.layer]) };
                        return { done: true, message: 'Copied the region' };
                    case 'paste': {
                        const t = targetTrack();
                        if (clipboard.kind === 'notes') {
                            const g = Edit.grid(looper, t), at = clamp(Math.round(play / g) * g, 0, Math.max(0, L - g));
                            setSelection(Edit.place(looper, t, clipboard.notes, at));
                            return { done: true };
                        }
                        const made = looper.regionsPaste(clipboard.clip, { track: t, beat: clamp(Math.floor(play / model.meter + 1e-9) * model.meter, 0, Math.max(0, L)) });
                        if (made && made.length)
                            select({ kind: 'region', layer: made[0] });
                        return { done: !!made };
                    }
                    case 'duplicate':
                        if (s.kind === 'notes') {
                            const c = Edit.clip(selected()), t = s.track, g = Edit.grid(looper, t), at = c.from + Math.max(g, Math.ceil(c.span / g - 1e-9) * g);
                            if (at >= L)
                                return { done: false, message: 'No room after the notes' };
                            setSelection(Edit.place(looper, t, c.notes, at));
                            return { done: true };
                        }
                        {
                            const r = Edit.regionDuplicate(looper, s.layer);
                            if (Number.isInteger(r))
                                select({ kind: 'region', layer: r });
                            return { done: Number.isInteger(r) };
                        }
                    case 'split':
                        Edit.regionSplit(looper, s.layer, play);
                        select(null);
                        return { done: true };
                    case 'cycleToSelection': {
                        let a, b;
                        if (s.kind === 'region') {
                            a = s.start;
                            b = s.end;
                        }
                        else {
                            const c = Edit.clip(selected());
                            a = c.from;
                            b = c.from + c.span;
                        }
                        const c = Edit.cycleBars(a, b, model.meter);
                        looper.setCycle(c.start, c.end);
                        return { done: true };
                    }
                    case 'deselect':
                        select(null);
                        return { done: true };
                    default: {
                        const [, key, big] = name.split(':');
                        return { done: !!Edit.nudge(looper, selected(), key, !!big) };
                    }
                }
            }
            // ===== Input: one state machine. drag is the gesture under way, null when idle:
            //   locate (the ruler), cycle (draw, move or resize the cycle), length (the end, with no cycle range), split (the
            //   divider), pan and pinch (touch), marquee (from a region's body or an empty lane), region (a region by its
            //   strip), loop (its loop handle), move and resize (a note). A press that has not travelled MOVED px only selects.
            // Each holds pointer capture and ends one of two ways: end() commits it (pointerup), cancel() drops it and changes
            // nothing (Esc, pointercancel, lost capture, the window losing focus, the band closing).
            const touches = new Map();
            const local = (e) => { const r = canvas.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top }; };
            function locateAt(x) {
                if (!fn(looper, 'locate'))
                    return;
                const L = looper.length || 0;
                if (!L)
                    return;
                // Bar 1's number (the ruler's start) goes to the start; elsewhere the nearest beat.
                looper.locate(x < xOf(0) + 24 ? 0 : clamp(Math.round(beatOf(x)), 0, L - 1e-9));
                kick();
            }
            // What the ruler's cycle zone offers under x: 'start'/'end' (a grip), 'body', 'new' (draw one), or 'length'.
            function cycleZone(x, y) {
                if (y >= CYCLE_ZONE || y < 0 || x > W - inset)
                    return null;
                const L = looper.length || 0;
                if (!L)
                    return null;
                if (!canCycle())
                    return fn(looper, 'setLength') && Math.abs(x - xOf(L)) <= GRAB + 2 ? 'length' : null;
                const c = cycle(L), x0 = xOf(c.start), x1 = xOf(c.end);
                if (Math.abs(x - x1) <= GRAB)
                    return 'end';
                if (Math.abs(x - x0) <= GRAB)
                    return 'start';
                return x > x0 && x < x1 ? 'body' : 'new';
            }
            // Lanes, the divider, regions, notes and rows under a point, from the last frame.
            function laneAt(y) { if (!geo)
                return -1; const { top, h } = geo.lb; for (let t = 0; t < top.length; t++)
                if (y >= top[t] && y < top[t] + h[t])
                    return t; return -1; }
            // The divider under Track 1's lane drags the split (none with one lane).
            function onDivider(y) { if (!geo || geo.lb.top.length < 2)
                return false; const { top, h } = geo.lb; return y >= top[0] + h[0] - 3 && y < top[1] + 3; }
            function noteAt(x, y) {
                const t = laneAt(y);
                if (t < 0)
                    return null;
                const list = lanes[t];
                for (let i = list.length - 1; i >= 0; i--) {
                    const e = list[i];
                    if (!e.note || e.note.id == null)
                        continue;
                    if (x >= e.x - 1 && x <= e.x + e.w + 1 && y >= e.y - 2 && y <= e.y + e.h + 2)
                        return { n: e.note, track: t, edge: e.w >= 10 && x >= e.x + e.w - EDGE };
                }
                return null;
            }
            const badgeAt = (x, y) => badges.find(b => x >= b.x - 2 && x <= b.x + b.w + 2 && y >= b.y - 3 && y <= b.y + b.h + 3) || null;
            // A region under the point: its box, and whether the point is on its strip or its loop handle.
            function regionAt(x, y) {
                for (let i = boxes.length - 1; i >= 0; i--) {
                    const b = boxes[i];
                    if (x >= b.x0 && x <= b.x1 && y >= b.y0 && y <= b.y1) {
                        const strip = y <= b.y0 + STRIP + 1;
                        return { box: b, strip, loop: strip && x >= b.x1 - LOOP_GRIP && fn(looper, 'regionLoop') };
                    }
                }
                return null;
            }
            function pitchAt(t, y) {
                const g = laneGeo[t];
                if (!g || !g.r)
                    return null;
                let best = null, bd = Infinity;
                for (const m of g.r.rows) {
                    const yy = g.r.yOf(m);
                    if (yy == null || Number.isNaN(yy))
                        continue;
                    const d = Math.abs(y - (yy + g.r.rp / 2));
                    if (d < bd) {
                        bd = d;
                        best = m;
                    }
                }
                return best;
            }
            function begin(e, g) { drag = { ...g, pointer: e.pointerId }; try {
                canvas.setPointerCapture(e.pointerId);
            }
            catch (_) { } }
            function cancel() {
                if (!drag)
                    return false;
                const d = drag;
                drag = null;
                touches.clear();
                if (d.kind === 'marquee')
                    setSelection(d.base);
                if (d.kind === 'split')
                    model.previewSplit(d.from);
                kick();
                return true;
            }
            function end() {
                const d = drag;
                drag = null;
                if (!d)
                    return;
                if (d.kind === 'length' && d.length !== looper.length)
                    looper.setLength(d.length);
                else if (d.kind === 'cycle') {
                    if (d.moved)
                        looper.setCycle(d.cycle.start, d.cycle.end);
                    else if (d.zone === 'new')
                        locateAt(d.x0);
                }
                else if (d.kind === 'split') {
                    if (d.moved)
                        told();
                }
                else if (d.kind === 'move') {
                    if (d.moved && byId.has(d.id))
                        Edit.move(looper, selected(), d.dBeat, d.dPitch);
                    else if (!d.moved && d.wasSelected)
                        setSelection([d.id]);
                }
                else if (d.kind === 'resize' && d.moved) {
                    const n = byId.get(d.id);
                    if (n)
                        Edit.resize(looper, n, d.duration);
                }
                else if (d.kind === 'region') {
                    if (d.moved && (Math.abs(d.dBeat) > 1e-9 || d.toTrack !== d.box.track))
                        Edit.regionMove(looper, d.layer, d.dBeat, d.toTrack !== d.box.track ? d.toTrack : null);
                } // it keeps its layer, and the selection
                else if (d.kind === 'loop') {
                    if (d.times > 0)
                        Edit.regionLoop(looper, d.layer, d.times);
                }
                else if (d.kind === 'pan' && d.tap)
                    select(null);
                kick();
            }
            function onDown(e) {
                if (!active || (e.button != null && e.button > 0))
                    return;
                const p = local(e), touch = e.pointerType === 'touch';
                if (touch) {
                    touches.set(e.pointerId, p);
                    if (touches.size === 2) { // a second finger turns the gesture into a pinch; what the first was doing is dropped
                        if (drag && drag.kind === 'marquee')
                            setSelection(drag.base);
                        const [a, b] = [...touches.values()];
                        drag = { kind: 'pinch', dist: Math.hypot(a.x - b.x, a.y - b.y) || 1, zoom: model.zoom, mid: (a.x + b.x) / 2 };
                        try {
                            canvas.setPointerCapture(e.pointerId);
                        }
                        catch (_) { }
                        kick();
                        return;
                    }
                }
                if (drag)
                    return;
                const zone = cycleZone(p.x, p.y);
                if (zone === 'length') {
                    e.preventDefault();
                    begin(e, { kind: 'length', length: looper.length });
                    kick();
                    return;
                }
                if (zone) {
                    e.preventDefault();
                    const c = cycle(looper.length || 0);
                    begin(e, { kind: 'cycle', zone, x0: p.x, from: c, cycle: { ...c }, anchor: beatOf(p.x), moved: false });
                    kick();
                    return;
                }
                if (p.y < RULER) {
                    if (p.x > W - inset)
                        return;
                    e.preventDefault();
                    begin(e, { kind: 'locate' });
                    locateAt(p.x);
                    return;
                }
                if (onDivider(p.y)) {
                    e.preventDefault();
                    begin(e, { kind: 'split', from: model.split, moved: false });
                    return;
                }
                const t = laneAt(p.y);
                if (t < 0)
                    return;
                // A take badge opens its takes (not the one being recorded): the band's menu, at the badge.
                const badge = badgeAt(p.x, p.y);
                if (badge) {
                    e.preventDefault();
                    if (!badge.live && onTakes) {
                        const r = canvas.getBoundingClientRect();
                        onTakes({ track: badge.track, group: badge.group,
                            rect: { left: r.left + badge.x, top: r.top + badge.y, right: r.left + badge.x + badge.w, bottom: r.top + badge.y + badge.h } });
                    }
                    return;
                }
                const hit = editable() ? noteAt(p.x, p.y) : null;
                if (hit) {
                    e.preventDefault();
                    const id = hit.n.id, was = selKind === 'notes' && sel.has(id);
                    if (e.shiftKey && !touch) {
                        const next = new Set(selKind === 'notes' ? sel : []);
                        if (was)
                            next.delete(id);
                        else
                            next.add(id);
                        setSelection(next);
                        return;
                    }
                    if (!was)
                        setSelection([id]);
                    const g = laneGeo[t];
                    begin(e, { kind: hit.edge && !touch ? 'resize' : 'move', id, track: t, x0: p.x, y0: p.y, moved: false, wasSelected: was,
                        rp: g && g.r ? g.r.rp : 12, dBeat: 0, dPitch: 0, duration: hit.n.duration });
                    return;
                }
                const reg = editable() ? regionAt(p.x, p.y) : null;
                // A region's strip: select it, and drag it (or its loop handle).
                if (reg && reg.strip) {
                    e.preventDefault();
                    select({ kind: 'region', layer: reg.box.layer });
                    if (reg.loop)
                        begin(e, { kind: 'loop', layer: reg.box.layer, box: reg.box, x0: p.x, times: 0, moved: false });
                    else if (fn(looper, 'regionMove'))
                        begin(e, { kind: 'region', layer: reg.box.layer, box: reg.box, x0: p.x, y0: p.y, dBeat: 0, toTrack: reg.box.track, moved: false });
                    return;
                }
                if (touch) {
                    begin(e, { kind: 'pan', x: p.x, x0: p.x, tap: true });
                    return;
                }
                if (!editable())
                    return;
                // A region's body or an empty lane: a click selects the region (or nothing), a drag is a marquee over notes.
                e.preventDefault();
                const base = e.shiftKey && selKind === 'notes' ? new Set(sel) : new Set();
                begin(e, { kind: 'marquee', x0: p.x, y0: p.y, x1: p.x, y1: p.y, base, moved: false, region: reg ? reg.box.layer : null });
            }
            function hover(p) {
                let c = '';
                const zone = cycleZone(p.x, p.y);
                if (zone)
                    c = zone === 'body' ? 'grab' : zone === 'new' ? 'crosshair' : 'ew-resize';
                else if (p.y < RULER && fn(looper, 'locate'))
                    c = 'pointer';
                else if (onDivider(p.y))
                    c = 'row-resize';
                else if (badgeAt(p.x, p.y))
                    c = badgeAt(p.x, p.y).live ? '' : 'pointer';
                else if (editable()) {
                    const h = noteAt(p.x, p.y);
                    if (h)
                        c = h.edge ? 'ew-resize' : 'move';
                    else {
                        const r = regionAt(p.x, p.y);
                        if (r && r.strip)
                            c = r.loop ? 'e-resize' : 'grab';
                    }
                }
                if (canvas.style.cursor !== c)
                    canvas.style.cursor = c;
            }
            function onMove(e) {
                if (dead)
                    return;
                const p = local(e);
                if (touches.has(e.pointerId))
                    touches.set(e.pointerId, p);
                if (!drag) {
                    hover(p);
                    return;
                }
                const d = drag;
                if (d.kind === 'pinch') {
                    if (touches.size === 2) {
                        const [a, b] = [...touches.values()];
                        zoomBy((d.zoom * (Math.hypot(a.x - b.x, a.y - b.y) || 1) / d.dist) / model.zoom, d.mid);
                    }
                    return;
                }
                if (d.pointer !== e.pointerId)
                    return;
                const travelled = Math.hypot(p.x - (d.x0 ?? p.x), p.y - (d.y0 ?? p.y));
                if (d.kind === 'length') {
                    const n = Math.max(model.meter, Math.round(beatOf(p.x) / model.meter) * model.meter);
                    if (n !== d.length) {
                        d.length = n;
                        kick();
                    }
                }
                else if (d.kind === 'cycle') {
                    if (!d.moved && Math.abs(p.x - d.x0) < MOVED)
                        return;
                    d.moved = true;
                    const b = beatOf(p.x), f = d.from;
                    let c;
                    if (d.zone === 'body') {
                        const dB = Math.round((b - d.anchor) / model.meter) * model.meter, len = f.end - f.start;
                        c = { start: Math.max(0, f.start + dB), end: Math.max(0, f.start + dB) + len };
                    }
                    else if (d.zone === 'end')
                        c = Edit.cycleBars(f.start, Math.max(b, f.start + model.meter), model.meter);
                    else if (d.zone === 'start')
                        c = Edit.cycleBars(Math.min(b, f.end - model.meter), f.end, model.meter);
                    else
                        c = Edit.cycleBars(d.anchor, b, model.meter);
                    if (c.start !== d.cycle.start || c.end !== d.cycle.end) {
                        d.cycle = c;
                        kick();
                    }
                }
                else if (d.kind === 'locate')
                    locateAt(p.x);
                else if (d.kind === 'split') {
                    const total = Math.max(1, H - RULER - GAP);
                    model.previewSplit((p.y - RULER - GAP / 2) / total);
                    d.moved = true;
                    kick();
                }
                else if (d.kind === 'pan') {
                    if (Math.abs(p.x - d.x0) > MOVED * 2)
                        d.tap = false;
                    scrollBy(d.x - p.x);
                    d.x = p.x;
                }
                else if (d.kind === 'region') {
                    if (!d.moved && travelled < MOVED)
                        return;
                    d.moved = true;
                    d.dBeat = Edit.dragRegion(d.box.start, (p.x - d.x0) / model.pixelsPerBeat, regionStep(), e.altKey);
                    const t = laneAt(p.y);
                    if (t >= 0)
                        d.toTrack = t;
                    kick();
                }
                else if (d.kind === 'loop') {
                    if (!d.moved && travelled < MOVED)
                        return;
                    d.moved = true;
                    const n = Edit.loopTimes(d.box.end - d.box.start, (p.x - d.x0) / model.pixelsPerBeat);
                    if (n !== d.times) {
                        d.times = n;
                        kick();
                    }
                }
                else if (d.kind === 'move' || d.kind === 'resize') {
                    const dx = p.x - d.x0, dy = p.y - d.y0;
                    if (!d.moved && Math.hypot(dx, dy) < MOVED)
                        return;
                    const n = byId.get(d.id);
                    if (!n) {
                        cancel();
                        return;
                    }
                    d.moved = true;
                    const grid = Edit.grid(looper, d.track), free = e.altKey;
                    if (d.kind === 'move') {
                        // Up and down move by semitone: one row of the lane as it was when the drag began (a row appears wherever the
                        // new pitch needs one).
                        const m = Edit.dragMove(n, dx / model.pixelsPerBeat, -dy / d.rp, grid, free), c = Edit.clampMove(selected(), m.dBeat, m.dPitch, looper.length || 0);
                        if (c.dBeat !== d.dBeat || c.dPitch !== d.dPitch) {
                            d.dBeat = c.dBeat;
                            d.dPitch = c.dPitch;
                        }
                    }
                    else
                        d.duration = Edit.dragResize(n, dx / model.pixelsPerBeat, grid, free);
                    kick();
                }
                else if (d.kind === 'marquee') {
                    d.x1 = p.x;
                    d.y1 = p.y;
                    if (!d.moved && Math.hypot(p.x - d.x0, p.y - d.y0) < MOVED)
                        return;
                    d.moved = true;
                    const x0 = Math.min(d.x0, p.x), x1 = Math.max(d.x0, p.x), y0 = Math.min(d.y0, p.y), y1 = Math.max(d.y0, p.y), next = new Set(d.base);
                    for (const list of lanes)
                        for (const q of list)
                            if (q.note && q.note.id != null && q.x <= x1 && q.x + q.w >= x0 && q.y <= y1 && q.y + q.h >= y0)
                                next.add(q.note.id);
                    setSelection(next);
                    kick();
                }
            }
            function onUp(e) {
                if (dead)
                    return;
                touches.delete(e.pointerId);
                if (!drag)
                    return;
                if (drag.kind === 'pinch') {
                    if (touches.size < 2) {
                        drag = null;
                        touches.clear();
                        kick();
                    }
                    return;
                }
                if (drag.pointer !== e.pointerId)
                    return;
                // A marquee that never travelled was a click: on a region's body it selects the region, elsewhere nothing.
                if (drag.kind === 'marquee' && !drag.moved) {
                    const layer = drag.region;
                    drag = null;
                    select(layer != null ? { kind: 'region', layer } : null);
                    return;
                }
                end();
            }
            function onCancel(e) { touches.delete(e.pointerId); if (drag && (drag.kind === 'pinch' || drag.pointer === e.pointerId))
                cancel(); }
            function onLost(e) { if (drag && drag.kind !== 'pinch' && drag.pointer === e.pointerId)
                cancel(); }
            // Double-click: on the divider, even lanes; on an empty lane, a new note at the grid step under the pointer, on the
            // row's pitch.
            function onDouble(e) {
                if (!active)
                    return;
                const p = local(e);
                if (onDivider(p.y)) {
                    setSplit(.5);
                    return;
                }
                if (!editable() || !fn(looper, 'addNote'))
                    return;
                const t = laneAt(p.y);
                if (t < 0 || noteAt(p.x, p.y) || badgeAt(p.x, p.y))
                    return;
                const r = regionAt(p.x, p.y);
                if (r && r.strip)
                    return;
                const id = Edit.add(looper, t, beatOf(p.x), pitchAt(t, p.y), Edit.grid(looper, t));
                if (id != null)
                    setSelection([id]);
            }
            const onBlur = () => cancel();
            // Safari's trackpad pinch arrives as gesture events.
            let gz = 1;
            const onGesture = (e) => { if (dead)
                return; e.preventDefault(); if (e.type === 'gesturestart')
                gz = 1;
            else {
                zoomBy(e.scale / gz);
                gz = e.scale;
            } };
            listeners = [[canvas, 'wheel', onWheel, { passive: false }], [canvas, 'pointerdown', onDown], [canvas, 'pointermove', onMove], [canvas, 'pointerup', onUp],
                [canvas, 'pointercancel', onCancel], [canvas, 'lostpointercapture', onLost], [canvas, 'dblclick', onDouble], [canvas, 'gesturestart', onGesture],
                [canvas, 'gesturechange', onGesture], [root, 'blur', onBlur]];
            canvas.style.touchAction = 'none';
            for (const [target, type, f, o] of listeners)
                target.addEventListener(type, f, o);
            function setActive(on) {
                on = !!on;
                if (dead || on === active)
                    return;
                active = on;
                if (on) {
                    readTokens();
                    if (dead)
                        return;
                    resize();
                    if (dead)
                        return;
                    lastFrame = 0;
                    model.activate();
                    kick();
                }
                else {
                    cancel();
                    if (raf)
                        cancelAnimationFrame(raf);
                    raf = 0;
                }
            }
            ro = typeof ResizeObserver === 'function' ? new ResizeObserver(() => resize()) : null;
            if (ro)
                ro.observe(host);
            resize();
            return {
                setActive, resize, zoomBy, zoomTo, zoomFit, setFollow, setSplit, select, selection, run, can, cancel,
                // Keeps the ruler's right px clear (the band's tools sit there).
                setRulerInset(px) { px = Math.max(0, +px || 0); if (px !== inset) {
                    inset = px;
                    kick();
                } },
                get zoom() { return model.zoom; }, get follow() { return model.follow; }, get split() { return model.split; },
                get ring() { return ringHex; },
                // The track inks in use (the deal's pairs), as css: [{bg, fg}, {bg, fg}] (the band's headers wear them).
                trackInks() { return named.map(i => ({ ...i })); },
                // What is under a point in the host (CSS px from its top left), as of the last frame:
                // {track, note} on a committed note (the looper's own object), {track, region: layer, strip, loop} on a region,
                // {track} in a lane, {ruler: true, beat, cycle} on the ruler, {divider: true}, null elsewhere.
                hit(x, y) {
                    if (!geo || x < 0 || y < 0 || x > W || y > H)
                        return null;
                    if (y < RULER)
                        return { ruler: true, beat: beatOf(x), cycle: cycleZone(x, y) };
                    if (onDivider(y))
                        return { divider: true };
                    const track = laneAt(y);
                    if (track < 0)
                        return null;
                    const list = lanes[track];
                    for (let i = list.length - 1; i >= 0; i--) {
                        const e = list[i];
                        if (e.note && x >= e.x && x <= e.x + e.w && y >= e.y && y <= e.y + e.h)
                            return { track, note: e.note };
                    }
                    const r = regionAt(x, y);
                    if (r)
                        return { track, region: r.box.layer, strip: r.strip, loop: !!r.loop, x0: r.box.x0, x1: r.box.x1, y0: r.box.y0 };
                    return { track };
                },
                refresh() { if (!active || dead)
                    return; if (!tone)
                    readTokens(); kick(); },
                destroy() {
                    if (dead)
                        return;
                    dead = true;
                    active = false;
                    let first, failed = false;
                    const attempt = (f) => { try {
                        f();
                    }
                    catch (error) {
                        if (!failed) {
                            first = error;
                            failed = true;
                        }
                    } };
                    attempt(() => cancel());
                    attempt(() => { if (raf)
                        cancelAnimationFrame(raf); });
                    raf = 0;
                    attempt(() => ro?.disconnect());
                    attempt(() => motion.removeEventListener('change', onMotion));
                    for (const [target, type, f, o] of listeners)
                        attempt(() => target.removeEventListener(type, f, o));
                    attempt(() => canvas.remove());
                    attempt(() => host.classList.remove('note-timeline'));
                    attempt(() => model.dispose());
                    if (failed)
                        throw first;
                }
            };
        }
        catch (error) {
            dead = true;
            active = false;
            // Construction failure retires the new native owner and every host
            // resource acquired by this factory; cleanup never replaces first error.
            const attempt = (f) => { try {
                f();
            }
            catch { } };
            attempt(() => { if (raf)
                cancelAnimationFrame(raf); });
            attempt(() => ro?.disconnect());
            attempt(() => removeMotion());
            for (const [target, type, f, o] of listeners)
                attempt(() => target.removeEventListener(type, f, o));
            attempt(() => canvas.remove());
            attempt(() => host.classList.remove('note-timeline'));
            attempt(() => viewport?.dispose());
            throw error;
        }
    }
    return { create, Edit, RULER, GAP, ZOOM: { min: ZOOM_MIN, max: ZOOM_MAX }, SPLIT: { min: SPLIT_MIN, max: SPLIT_MAX } };
})(globalThis);
