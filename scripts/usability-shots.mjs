#!/usr/bin/env node
// The usability sweep: every surface of the desktop UI at every window size, headless, with a mechanical layout check
// per state. index.html?desktop=1 on the fake desktop host (tests/lib/fake-desktop.mjs) in muted headless Chrome (its
// own profile under $TMPDIR, removed afterwards), one Chrome at a time. No packaged app, no window, no sound.
// Needs the build outputs that are already in the tree (the emitted .js and assets/wasm/note_core.wasm).
//
//   node scripts/usability-shots.mjs <out-dir> [--only desktop,popout,web,export] [--sizes 1440x900,960x680] [--match <regex>]
// (desktop sizes are windows, shot at their real pages: tests/lib/page-sizes.mjs)
// `export`: the Export window (src/ui/export-window.ts, its own window, 460 x 264) in its states, preparing, rendering at
// 42 %, finished, failed and stopped, into <out-dir>/export-window/, and the main window (the 1440 x 900 window's page,
// the Library docked, the band open) before and during an export, to show that it does not change.
//
// Writes <out-dir>/<WxH>/<state>.png (device scale 2) and <out-dir>/checks.json (every state's check, merged with what
// is already there, so parts can be run on their own). The check, per state, in the page:
//   clipped     controls or text cut off by an ancestor that clips and does not scroll, or by the window
//   hidden      controls below the fold of a scroller (reachable by scrolling; listed with how far)
//   truncated   text whose scrollWidth exceeds its box (ellipsis or cut), and keys whose label wraps to more lines
//               than their neighbours
//   small       interactive elements whose hit area is under 28 x 28 CSS px
//   overlaps    interactive elements overlapping each other (neither containing the other)
//   hscroll     a horizontal scroll bar on the page or an element that scrolls sideways
//   panelBody   the docked panel's body: its height, content height, what is below the fold
//   layout      panel width, scene width and height (and whether it is under 320), Tracks band height, keys height,
//               each .kit-section's share of the panel body
// States are reached through the page's own controls where it has one (the rail's doors, the page selectors, the band's
// caps, Esc); Settings and Help through the menu bar's actions (NoteDesktop.menu, as src-tauri/src/menu.rs calls it).
import {execFileSync} from 'node:child_process';
import {existsSync, mkdirSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../tests/lib/browser.mjs';
import {installFakeDesktop, openExportWindow} from '../tests/lib/fake-desktop.mjs';
import {SONG, ARRANGE, arrangeKit} from './desktop-ui-shots.mjs';
import {DESKTOP_PAGES, pageOf} from '../tests/lib/page-sizes.mjs';

const ROOT = fileURLToPath(new URL('../', import.meta.url)).replace(/[\/]+$/, '');
// The desktop's sizes are windows; each is shot at its real page (the whole window, its own title strip at the top:
// tests/lib/page-sizes.mjs) and its folder is named by the window.
export const DESKTOP_SIZES = DESKTOP_PAGES.map(p => p.window);
export const POPOUT_SIZES = ['360x400', '480x700', '760x900'];
export const WEB_SIZES = ['390x844', '820x1180', '1440x900'];
const META = 4, J = JSON.stringify;

/** The in-page check: returns a plain object (see the header). `scope` limits the element scan (default the document). */
export const CHECK = `(() => {
  const vw = innerWidth, vh = innerHeight, round = r => [r.left, r.top, r.width, r.height].map(Math.round);
  const visible = e => { if (!e.isConnected) return false; const r = e.getBoundingClientRect(); if (r.width < 1 || r.height < 1) return false;
    for (let a = e; a && a !== document.documentElement; a = a.parentElement) { const s = getComputedStyle(a); if (s.display === 'none' || s.visibility === 'hidden' || +s.opacity === 0 || a.hidden || a.inert) return false; }
    return true; };
  const name = e => (e.getAttribute('aria-label') || e.dataset?.label || e.textContent || e.title || e.id || e.className || e.tagName).toString().trim().replace(/\\s+/g, ' ').slice(0, 40);
  const where = e => { const p = e.closest('#side-panel, #tracks-band, #instrument-rail, #console, .kit-pop, .tracks-sheet, dialog, .kit-shell'); return p ? (p.id || p.className.split(' ')[0] || p.tagName) : 'page'; };
  const INTERACTIVE = 'button, a[href], input:not([type=hidden]), select, textarea, [role=button], [role=radio], [role=menuitem], [role=menuitemradio], [role=menuitemcheckbox], [role=slider], [role=spinbutton], [role=tab], [role=checkbox], [role=switch], [role=option], [tabindex]:not([tabindex="-1"])';
  const all = [...document.querySelectorAll(INTERACTIVE)].filter(e => visible(e) && !e.closest('[aria-hidden=true]') && !(e.tagName === 'INPUT' && getComputedStyle(e).opacity === '0'));
  // Clipping: the nearest ancestor that clips; does the element leave it, and does that ancestor scroll?
  const clipper = e => { for (let a = e.parentElement; a && a !== document.body; a = a.parentElement) { const s = getComputedStyle(a); if (/(hidden|clip|auto|scroll)/.test(s.overflowX + s.overflowY)) return a; } return null; };
  const clipped = [], hidden = [];
  const texts = [...document.querySelectorAll('body *')].filter(e => e.childElementCount === 0 && e.textContent.trim() && !/^(SCRIPT|STYLE|OPTION)$/.test(e.tagName) && !e.classList.contains('kit-sr') && visible(e) && !e.closest('[aria-hidden=true], .kit-sr'));
  const seen = new Set();
  for (const e of [...all, ...texts]) {
    if (seen.has(e)) continue; seen.add(e);
    const r = e.getBoundingClientRect();
    if (r.right > vw + 1 || r.bottom > vh + 1 || r.left < -1 || r.top < -1) {
      const c = clipper(e);
      if (!(c && (c.scrollHeight > c.clientHeight + 1 || c.scrollWidth > c.clientWidth + 1))) { clipped.push({what: name(e), where: where(e), by: 'window', box: round(r)}); continue; }
    }
    for (let c = clipper(e); c; c = clipper(c)) {
      const b = c.getBoundingClientRect(), out = r.bottom > b.bottom + 1 || r.right > b.right + 1 || r.top < b.top - 1 || r.left < b.left - 1;
      if (!out) continue;
      const scrolls = c.scrollHeight > c.clientHeight + 1 || c.scrollWidth > c.clientWidth + 1, s = getComputedStyle(c);
      const canScroll = scrolls && /(auto|scroll)/.test(s.overflowX + s.overflowY);
      if (canScroll) hidden.push({what: name(e), where: where(e), scroller: c.id || c.className.split(' ').slice(0, 2).join('.'), below: Math.round(Math.max(r.bottom - b.bottom, r.right - b.right, b.top - r.top, b.left - r.left))});
      else if (r.width > 2 && r.height > 2) clipped.push({what: name(e), where: where(e), by: c.id || c.className.split(' ').slice(0, 2).join('.') || c.tagName, box: round(r), clip: round(b)});
      break;
    }
  }
  // Truncated text: wider than its box, or an ellipsis.
  const truncated = [];
  for (const e of [...document.querySelectorAll('body *')]) {
    if (!e.textContent.trim() || !visible(e) || e.closest('[aria-hidden=true], .kit-sr') || e.classList.contains('kit-sr')) continue;
    const s = getComputedStyle(e);
    if (e.scrollWidth > e.clientWidth + 1 && e.clientWidth > 0 && /(hidden|clip)/.test(s.overflowX) ) truncated.push({what: name(e), where: where(e), cut: e.scrollWidth - e.clientWidth, ellipsis: s.textOverflow === 'ellipsis'});
  }
  // Keys whose label wraps to more lines than their neighbours'.
  const lines = e => { const rg = document.createRange(); rg.selectNodeContents(e); const tops = new Set([...rg.getClientRects()].filter(q => q.width > 1).map(q => Math.round(q.top))); return tops.size; };
  const wraps = [];
  const groups = new Map();
  for (const e of all) { if (!e.textContent.trim() || e.matches('input, textarea, select')) continue; const p = e.parentElement; if (!groups.has(p)) groups.set(p, []); groups.get(p).push(e); }
  for (const [, kids] of groups) { const n = kids.map(lines), min = Math.min(...n); kids.forEach((k, i) => { if (n[i] > 1 && n[i] > min) wraps.push({what: name(k), where: where(k), lines: n[i], neighbours: min}); }); }
  for (const e of all) if (!e.matches('input, textarea, select') && e.textContent.trim() && lines(e) > 1 && !wraps.some(w => w.what === name(e)) && (e.matches('.kit-key, [role=radio], [role=menuitem], [role=menuitemradio]'))) wraps.push({what: name(e), where: where(e), lines: lines(e), neighbours: null});
  // Hit areas under 28 x 28.
  const small = all.filter(e => { const r = e.getBoundingClientRect(); return (r.width < 28 || r.height < 28) && !e.matches('input[type=range]'); })
    .map(e => { const r = e.getBoundingClientRect(); return {what: name(e), where: where(e), size: [Math.round(r.width), Math.round(r.height)]}; });
  // Overlaps between interactive elements (neither containing the other), by more than 2 px each way.
  const overlaps = [];
  const rects = all.map(e => [e, e.getBoundingClientRect()]);
  for (let i = 0; i < rects.length; i++) for (let j = i + 1; j < rects.length; j++) {
    const [a, ra] = rects[i], [b, rb] = rects[j]; if (a.contains(b) || b.contains(a)) continue;
    const w = Math.min(ra.right, rb.right) - Math.max(ra.left, rb.left), h = Math.min(ra.bottom, rb.bottom) - Math.max(ra.top, rb.top);
    if (w > 2 && h > 2) { const top = document.elementFromPoint((Math.max(ra.left, rb.left) + Math.min(ra.right, rb.right)) / 2, (Math.max(ra.top, rb.top) + Math.min(ra.bottom, rb.bottom)) / 2);
      overlaps.push({a: name(a), b: name(b), where: where(a) + '/' + where(b), area: [Math.round(w), Math.round(h)], onTop: top ? name(top) : null}); }
  }
  // Horizontal scroll.
  const se = document.scrollingElement, hscroll = [];
  if (se.scrollWidth > vw + 1) hscroll.push({what: 'page', by: se.scrollWidth - vw});
  for (const e of document.querySelectorAll('body *')) { if (!visible(e)) continue; const s = getComputedStyle(e); if (/(auto|scroll)/.test(s.overflowX) && e.scrollWidth > e.clientWidth + 1) hscroll.push({what: e.id || e.className.split(' ').slice(0, 2).join('.'), by: e.scrollWidth - e.clientWidth}); }
  // The panel body and the layout.
  const box = sel => { const e = document.querySelector(sel); if (!e || !visible(e)) return null; return round(e.getBoundingClientRect()); };
  const body = document.getElementById('side-panel-body');
  let panelBody = null;
  if (body && visible(body)) {
    const b = body.getBoundingClientRect();
    const below = [...body.querySelectorAll(INTERACTIVE)].filter(visible).filter(e => e.getBoundingClientRect().top >= b.bottom - 4).map(name);
    const sections = [...body.querySelectorAll('.kit-section')].filter(visible).map(s => { const r = s.getBoundingClientRect(); return {title: s.querySelector('.sh')?.textContent || '', h: Math.round(r.height), w: Math.round(r.width), share: +(r.height * r.width / (body.scrollHeight * b.width)).toFixed(2)}; });
    panelBody = {view: Math.round(b.height), content: body.scrollHeight, hiddenBelow: Math.max(0, body.scrollHeight - body.clientHeight), hiddenSideways: Math.max(0, body.scrollWidth - body.clientWidth), belowTheFold: below.slice(0, 30), belowCount: below.length, sections};
  }
  const sceneEl = [...document.querySelectorAll('canvas[id$=-canvas]')].find(visible);
  const scene = sceneEl ? round(sceneEl.getBoundingClientRect()) : null;
  const panel = box('#side-panel');
  const layout = {window: [vw, vh], panel, scene, sceneSmall: scene ? scene[2] < 320 || scene[3] < 320 : null,
    sceneCovered: (() => { if (!scene || !panel) return false; const w = Math.min(scene[0] + scene[2], panel[0] + panel[2]) - Math.max(scene[0], panel[0]), h = Math.min(scene[1] + scene[3], panel[1] + panel[3]) - Math.max(scene[1], panel[1]); return w > 2 && h > 2; })(),
    rail: box('#instrument-rail'), band: box('#tracks-band'), keys: box('#console'), side: document.body.classList.contains('side-cover') ? 'cover' : document.body.classList.contains('side-open') ? 'beside' : 'none',
    pop: box('.kit-pop'), sheet: box('.tracks-sheet')};
  return {layout, panelBody, clipped: clipped.slice(0, 60), clippedCount: clipped.length, hidden: hidden.slice(0, 40), hiddenCount: hidden.length, truncated: truncated.slice(0, 40), wraps: wraps.slice(0, 30), small: small.slice(0, 80), smallCount: small.length, overlaps: overlaps.slice(0, 40), hscroll};
})()`;

/** One size's sweep on the desktop page. `visit(name)` shoots and checks. */
async function desktopSweep({page, fake, visit, match, log}) {
  const read = e => page.eval(e), settle = (ms = 600) => sleep(ms);
  const want = name => !match || match.test(name);
  const expanded = sel => read(`document.querySelector(${J(sel)})?.getAttribute('aria-expanded')`);
  const bandOpen = () => read(`document.body.classList.contains('tracks-open')`);
  const setBand = async open => { if (await bandOpen() !== open) { await page.clickOn('#tracks-toggle'); await page.waitFor(`document.body.classList.contains('tracks-open') === ${open}`, {what: 'the band ' + open}); } await settle(700); };
  const closePanel = async () => {
    for (let i = 0; i < 3 && await read(`!!__vizi.sidePanel.state.docked`); i++) { await page.clickOn('#side-panel-close').catch(() => read(`__vizi.sidePanel.close?.(), true`)); await settle(500); }
  };
  const escapeAll = async () => { for (let i = 0; i < 3 && await read(`!!document.querySelector('.kit-pop, .tracks-sheet')`); i++) { await page.key('Escape'); await settle(250); } };
  const choosePage = async title => {
    const ok = await read(`(() => { const b = [...document.querySelectorAll('#side-panel .head [role=radio]')].find(b => b.textContent.trim() === ${J(title)}); if (!b) return false; return b.getAttribute('aria-checked'); })()`);
    if (ok === false) throw Error('no page ' + title);
    if (ok !== 'true') { const b = await read(`(r => ({x: r.left + r.width / 2, y: r.top + r.height / 2}))([...document.querySelectorAll('#side-panel .head [role=radio]')].find(b => b.textContent.trim() === ${J(title)}).getBoundingClientRect())`); await page.click(b.x, b.y); }
    await settle(700);
  };
  const door = async (id, sel) => {
    if (await read(`__vizi.sidePanel.state.docked?.panel`) === id) return;
    if (sel && await page.box(sel)) await page.clickOn(sel);
    else if (id === 'settings' || id === 'help') await read(`window.NoteDesktop.menu(${J(id)}), true`);
    else await read(`__vizi.sidePanel.show(${J(id)}), true`);
    await page.waitFor(`__vizi.sidePanel.state.docked?.panel === ${J(id)}`, {what: id + ' docked'});
    await settle(900);
  };
  const shoot = async name => { if (want(name)) { log(name); await visit(name); } };
  // A surface that cannot be reached at this size is recorded as such, and the sweep goes on.
  const attempt = async (name, fn) => { try { await fn(); } catch (e) { log(name + ' unreachable: ' + e.message.split('\n')[0]); await visit(name + '-unreachable'); await escapeAll().catch(() => {}); } };

  await fake.set({tempo: 100, loop: SONG}); await settle(1200);
  await shoot('rest');
  if (await page.box('#kb-collapse')) { await page.clickOn('#kb-collapse'); await settle(700); await shoot('rest-keys-hidden'); await page.clickOn('#kb-restore').catch(() => {}); await settle(700); }
  await setBand(true); await read(`__vizi.timeline?.zoomFit?.(), true`); await settle(400); await shoot('band-open');

  const PANELS = [
    ['play', '#play-toggle', ['Key & tempo', 'Chords']], ['sound', '#audio-toggle', null], ['mixer', '#mixer-toggle', null],
    ['drums', '#drums-toggle', ['Pattern', 'Song']], ['library', '#library-toggle', null],
    // Settings is a window of its own: its pictures are the windows' (below).
    ['help', null, ['Playing', 'Keyboard shortcuts']],
  ];
  for (const band of [false, true]) {
    await closePanel(); await setBand(band);
    for (const [id, sel, pages] of PANELS) {
      const tag = band ? 'band' : 'noband';
      if (!pages) { if (!want(`${id}-${tag}`)) continue; await door(id, sel); await shoot(`${id}-${tag}`); }
      else for (const p of pages) {
        const name = `${id}-${p.toLowerCase().replace(/[^a-z]+/g, '-')}-${tag}`; if (!want(name)) continue;
        await door(id, sel); await choosePage(p); await shoot(name);
      }
      // Leave the first page chosen for the next run.
      if (pages && await read(`__vizi.sidePanel.state.docked?.panel`) === id) await choosePage(pages[0]).catch(() => {});
    }
    await closePanel();
  }

  // ---- The Tracks band's own surfaces.
  await setBand(true);
  const head = t => `.tracks-head[data-track="${t}"]`;
  if (want('menu-more')) await attempt('menu-more', async () => { await page.clickOn(head(0) + ' .tracks-more'); await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`); await settle(400); await shoot('menu-more'); await escapeAll(); });
  if (want('menu-instrument')) await attempt('menu-instrument', async () => { await page.clickOn(head(0) + ' .tracks-instrument'); await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`); await settle(400); await shoot('menu-instrument'); await escapeAll(); });
  if (want('menu-quantize')) await attempt('menu-quantize', async () => { await page.clickOn(head(0) + ' .tracks-quantize'); await page.waitFor(`!!document.querySelector('.kit-pop [role=menu]')`); await settle(400); await shoot('menu-quantize'); await escapeAll(); });
  // A selected clip: a click on Track 1's part.
  if (want('clip-selected')) {
    const {parts} = arrangeKit(page); const p = Object.values(await parts()).find(q => q.track === 0);
    if (p) { await page.click(p.x0 + 30, (p.y0 + p.y1) / 2); await settle(500); await shoot('clip-selected'); await page.key('Escape'); await settle(300); }
  }
  // The audio track's input sheet (ARRANGE: Track 2 is an audio track).
  if (want('input-sheet') || want('audio-armed')) {
    await fake.send({type: 'loop', action: 'clear'}); await fake.set({loop: ARRANGE}); await settle(1000);
    await attempt('input-sheet', async () => { await page.clickOn(head(1) + ' .tracks-instrument');
      await page.waitFor(`!!document.querySelector('.tracks-sheet[role=dialog]')`, {what: 'the input sheet'}).catch(() => {});
      await settle(500); await shoot('input-sheet'); await escapeAll(); });
    const arm = await page.box(head(1) + ' .tracks-arm');
    if (arm) { await page.clickOn(head(1) + ' .tracks-arm'); await settle(1200); await shoot('audio-armed'); await page.clickOn(head(1) + ' .tracks-arm'); await settle(400); }
    await fake.send({type: 'loop', action: 'clear'}); await fake.send({type: 'trackKind', track: 1, kind: 'midi'}); await fake.set({loop: SONG}); await settle(800);
  }
  // Armed, waiting, and recording on an empty loop.
  if (want('armed') || want('recording')) {
    await fake.send({type: 'loop', action: 'clear'}); await settle(500);
    for (let i = 0; i < 4 && await read(`document.querySelector('.tracks-count-in')?.getAttribute('aria-label')`) !== 'Count-in: off'; i++) { await page.clickOn('.tracks-count-in'); await settle(150); }
    await page.clickOn('#display-record'); await page.waitFor(`window.__fakeDesktop.state().publication?.waiting === true`, {what: 'waiting'}).catch(() => {});
    await settle(500); await shoot('armed');
    for (const k of ['a', 's', 'd', 'f']) await page.key(k, 0, 200);
    await page.keyDown('g'); await settle(400); await shoot('recording'); await page.keyUp('g');
    await page.clickOn('#display-record'); await settle(500);
    if ((await read(`window.__fakeDesktop.state().publication?.state`)) === 'playing') await page.clickOn('#display-play');
    await settle(400); await fake.send({type: 'loop', action: 'clear'}); await fake.set({loop: SONG}); await settle(800);
  }
  // The Drums lane: a beat on pattern 1.
  if (want('drums-lane')) {
    await fake.send({type: 'drum', edit: {kind: 'select', pattern: 0}, gesture: null});
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 0, steps: [0, 4, 8, 12], on: true}, gesture: null});
    await fake.send({type: 'drum', edit: {kind: 'paint', pattern: 0, voice: 2, steps: [4, 12], on: true}, gesture: null});
    await page.waitFor(`__vizi.timeline.footSpace > 0`, {what: 'the lane'}).catch(() => {}); await settle(600);
    await shoot('drums-lane');
  }
  // Export: the Library row's Export Menu, and the hint after one.
  await setBand(false);
  if (want('export-menu') || want('export-done')) {
    await door('library', '#library-toggle');
    const exp = await read(`(() => { const b = [...document.querySelectorAll('#side-panel button')].find(b => /^Export/.test(b.getAttribute('aria-label') || b.textContent.trim())); if (!b) return null; const r = b.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; })()`);
    if (exp) { await page.click(exp.x, exp.y); await settle(500); await shoot('export-menu');
      const wav = await read(`(() => { const i = document.querySelector('.kit-pop [role=menu] [data-label=WAV]'); if (!i) return null; const r = i.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; })()`);
      if (wav) { await page.click(wav.x, wav.y); await settle(1200); await shoot('export-done'); } else await escapeAll(); }
    await closePanel();
  }
  // About (the one dialog).
  if (want('about')) { await page.clickOn('#about-toggle'); await settle(600); await shoot('about'); await page.key('Escape'); await settle(400); }
}

/** A floating panel's own page (panel.html?panel=…), at one size. */
async function popoutSweep({page, visit, match, log}) {
  for (const [panel, pages] of [['settings', ['Audio', 'MIDI', 'Export', 'Assistant', 'Skills', 'General']], ['drums', ['Pattern', 'Song']], ['library', null], ['help', ['Playing', 'Keyboard shortcuts']]]) {
    if (match && !match.test('pop-' + panel)) continue;
    await page.goto(page.url(`panel.html?desktop=1&panel=${panel}&test&mute=1`));
    await page.waitFor(`!!document.querySelector('.kit-shell')`, {what: panel + ' popped out', timeout: 20000}).catch(() => {});
    await sleep(1500);
    for (const p of pages || [null]) {
      if (p) {
        const b = await page.eval(`(() => { const b = [...document.querySelectorAll('[role=radio]')].find(b => b.textContent.trim() === ${J(p)}); if (!b) return null; const r = b.getBoundingClientRect(); return {x: r.left + r.width / 2, y: r.top + r.height / 2}; })()`);
        if (b) { await page.click(b.x, b.y); await sleep(700); }
      }
      const name = 'pop-' + panel + (p ? '-' + p.toLowerCase().replace(/[^a-z]+/g, '-') : '');
      log(name); await visit(name);
    }
  }
}

/** The website entry at one size: at rest, the band, each of its panels. */
async function webSweep({page, visit, match, log}) {
  const read = e => page.eval(e), want = n => !match || match.test(n);
  await page.goto(page.url('index.html?test&mute=1&scene=cloud&welcome=0'));
  await page.waitFor(`!!window.__vizi?.sidePanel && !!document.getElementById('tracks-toggle')`, {what: 'the website', timeout: 30000});
  await sleep(1500);
  const shoot = async n => { if (want(n)) { log(n); await visit(n); } };
  await shoot('web-rest');
  const ids = await read(`__vizi.sidePanel.panels().map(p => p.id)`);
  for (const id of ids) {
    if (!want('web-' + id)) continue;
    await read(`__vizi.sidePanel.show(${J(id)}), true`); await sleep(1000);
    await shoot('web-' + id);
    await read(`__vizi.sidePanel.close?.(${J(id)}) ?? __vizi.sidePanel.show(${J(id)}), true`); await sleep(500);
    if (await read(`!!__vizi.sidePanel.state.docked`)) { await page.clickOn('#side-panel-close').catch(() => {}); await sleep(500); }
  }
  if (want('web-band')) { await page.clickOn('#tracks-toggle').catch(() => {}); await sleep(900); await shoot('web-band'); }
}

async function run({kind, size, out, match, checks}) {
  // A desktop size is a window: the page is the window, its own title strip at the top. Pop-out and website sizes are pages.
  const [width, height] = kind === 'desktop' ? [pageOf(size).width, pageOf(size).height] : size.split('x').map(Number);
  if (kind === 'desktop') size = pageOf(size).window;
  const dir = resolve(out, kind === 'web' ? 'web-' + size : kind === 'popout' ? 'pop-' + size : size); mkdirSync(dir, {recursive: true});
  const {page, close} = await launch({root: ROOT, width, height, flags: (process.env.USABILITY_CHROME_FLAGS || '').split(' ').filter(Boolean)});
  const errors = [];
  page.on(m => { if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text); });
  const key = kind + ' ' + size;
  checks[key] ||= {};
  const visit = async name => {
    // A large PNG over the DevTools socket drops the connection (above about 4 MB), so the shot travels as a JPEG
    // (quality 95) and becomes a PNG on disk (sips).
    const {data} = await page.send('Page.captureScreenshot', {format: 'jpeg', quality: 95});
    const jpg = resolve(process.env.TMPDIR || '/tmp', `usability-${process.pid}.jpg`);
    writeFileSync(jpg, Buffer.from(data, 'base64'));
    execFileSync('sips', ['-s', 'format', 'png', jpg, '--out', resolve(dir, name + '.png')], {stdio: 'ignore'}); rmSync(jpg, {force: true});
    try { checks[key][name] = await page.eval(CHECK); } catch (e) { checks[key][name] = {error: e.message.slice(0, 300)}; }
  };
  const log = name => console.log('·', key, name);
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor: 2, mobile: kind === 'web' && width < 600});
    // The website gets no fake host (it would make the page a desktop one).
    const fake = kind === 'web' ? null : await installFakeDesktop(page);
    if (kind === 'desktop') { await fake.boot({scene: 'cloud'}); await sleep(1200); await desktopSweep({page, fake, visit, match, log}); }
    else if (kind === 'popout') { await fake.boot({scene: 'cloud'}); await sleep(800); await popoutSweep({page, visit, match, log}); }
    else await webSweep({page, visit, match, log});
  } catch (error) {
    console.error('✗', key, error.message.split('\n')[0]); checks[key].__error = error.message.slice(0, 500);
  } finally {
    if (errors.length) checks[key].__pageErrors = [...new Set(errors)].slice(0, 20);
    close();
  }
}

/** The Export window's states at its real size, and the main window during an export (unchanged). */
async function exportSweep({out, checks}) {
  const dir = resolve(out, 'export-window'); mkdirSync(dir, {recursive: true});
  const pg = pageOf('1440x900'), launched = await launch({root: ROOT, width: pg.width, height: pg.height}), {page} = launched;
  const key = 'export-window 460x264'; checks[key] ||= {};
  const shot = async (on, name) => {
    const {data} = await on.send('Page.captureScreenshot', {format: 'png'});
    writeFileSync(resolve(dir, name + '.png'), Buffer.from(data, 'base64'));
    try { checks[key][name] = await on.eval(CHECK); } catch (e) { checks[key][name] = {error: e.message.slice(0, 300)}; }
    console.log('·', key, name);
  };
  try {
    await page.send('Emulation.setDeviceMetricsOverride', {width: pg.width, height: pg.height, deviceScaleFactor: 2, mobile: false});
    const fake = await installFakeDesktop(page);
    await fake.boot({scene: 'cloud'}); await sleep(1200);
    await fake.set({tempo: 100, loop: SONG}); await sleep(800);
    await page.clickOn('#tracks-toggle'); await sleep(900);
    await page.clickOn('#library-toggle'); await page.waitFor(`__vizi.sidePanel.state.docked?.panel === 'library'`, {what: 'the Library'}); await sleep(1200);
    let asked = 0, win = null;
    const open = async () => {
      await page.waitFor(`(d => !!d && d.asked > ${asked} && d.open)(__fakeDesktop.state().dialogs.export)`, {what: 'the Export window asked for', timeout: 10000});
      asked++;
      win = await openExportWindow(launched);
      await win.send('Emulation.setDeviceMetricsOverride', {width: 460, height: 264, deviceScaleFactor: 2, mobile: false});
      await sleep(300);
    };
    const at = async (name, test) => { await win.waitFor(`(e => !!e && (${test}))(document.getElementById('export-screen'))`, {what: name, timeout: 10000}); await sleep(700); await shot(win, name); };
    const done = async () => { await win.clickOn('#export-done'); await page.waitFor(`!__fakeDesktop.state().dialogs.export.open`, {what: 'Done'}); await win.close(); win = null; await sleep(400); };
    await shot(page, 'main-before-export');
    await fake.set({exportMs: 4000, exportHold: 'preparing', exportSheetMs: 0});
    await page.eval(`window.NoteDesktop.menu('export-audio'), true`);
    await open();
    await at('preparing', `e.dataset.phase === 'preparing'`);
    await fake.set({exportHold: .42});
    await at('rendering-42', `e.dataset.percent === '42%'`);
    await shot(page, 'main-during-export');
    await win.clickOn('#export-stop');
    await at('stopped', `e.dataset.state === 'stopped'`); await done();
    await fake.set({exportHold: null, exportMs: 0});
    await page.eval(`window.NoteDesktop.menu('export-audio'), true`);
    await open();
    await at('finished', `e.dataset.state === 'finished'`); await done();
    await fake.set({exportMs: 300, exportFail: 'The file could not be written: the disk is full.'});
    await page.eval(`window.NoteDesktop.menu('export-audio'), true`);
    await open();
    await at('failed', `e.dataset.state === 'failed'`); await done();
  } catch (error) {
    console.error('✗', key, error.message.split('\n')[0]); checks[key].__error = error.message.slice(0, 500);
  } finally { launched.close(); }
}

async function main() {
  const args = process.argv.slice(2), flag = n => { const i = args.indexOf('--' + n); return i >= 0 ? args.splice(i, 2)[1] : undefined; };
  const only = (flag('only') || 'desktop,popout,web').split(','), sizes = flag('sizes')?.split(','), m = flag('match'), match = m ? new RegExp(m) : null;
  const out = args[0];
  if (!out) { console.error('usage: node scripts/usability-shots.mjs <out-dir> [--only desktop,popout,web,export] [--sizes WxH,…] [--match regex]'); process.exit(2); }
  mkdirSync(resolve(out), {recursive: true});
  const file = resolve(out, 'checks.json'), checks = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {};
  const plan = [];
  if (only.includes('desktop')) for (const s of sizes || DESKTOP_SIZES) plan.push(['desktop', s]);
  if (only.includes('popout')) for (const s of sizes || POPOUT_SIZES) plan.push(['popout', s]);
  if (only.includes('web')) for (const s of sizes || WEB_SIZES) plan.push(['web', s]);
  for (const [kind, size] of plan) { await run({kind, size, out, match, checks}); writeFileSync(file, JSON.stringify(checks, null, 1)); }
  if (only.includes('export')) { await exportSweep({out, checks}); writeFileSync(file, JSON.stringify(checks, null, 1)); }
  console.log('wrote', file);
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main().catch(error => { console.error(error); process.exit(1); });
