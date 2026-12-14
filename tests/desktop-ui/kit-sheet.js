// The faceplate kit's specimen sheet, built from the real kit (src/ui/kit.js) over the real page: every control in its
// states, quietly labelled, on the casing (as docs/ui-pass/mock/kit-sheet.png). tests/desktop-ui/kit.mjs mounts it,
// drives every control through it and photographs it. A browser module, not a node test.
//
//   const {mountSheet} = await import('/tests/desktop-ui/kit-sheet.js');
//   const sheet = mountSheet();          // an overlay over the page, dealt from NoteDeal.current; sheet.state, sheet.log
//
// Pointer states (hover, pressed) and keyboard focus are real pseudo-classes in kit.css, so the sheet marks the cells
// that show them with data-force="hover" | "active" | "focus-visible" and the test forces them through DevTools
// (CSS.forcePseudoState). The "on" column uses each control's own on state.
import * as kit from '/src/ui/kit.js';
import {NoteDeal} from '/src/ui/note-deal.js';

const {h} = kit;
const text = (cls, t, tag = 'div') => { const e = h(tag, cls); e.textContent = t; return e; };
const STYLE = `
.kit-sheet { position: fixed; inset: 0; z-index: 2147483000; overflow: auto; background: var(--note-casing); }
.kit-sheet .sheet { width: 1600px; padding: 48px 56px 64px; box-sizing: border-box; }
.kit-sheet .top { display: grid; grid-template-columns: 1fr auto; align-items: end; column-gap: 48px; padding-bottom: 24px; border-bottom: 1px solid var(--note-rule); }
.kit-sheet h1 { margin: 0; font-size: 18px; line-height: 24px; font-weight: 500; }
.kit-sheet .top p { margin: 4px 0 0; font-size: 12px; line-height: 16px; color: var(--note-text-muted); }
.kit-sheet .swatches { display: flex; gap: 10px; }
.kit-sheet .sw { display: grid; row-gap: 6px; width: 92px; white-space: nowrap; }
.kit-sheet .sw > i { display: block; height: 28px; border-radius: 6px; outline: 1px solid var(--note-rule); outline-offset: -1px; }
.kit-sheet .sw > i.ink { display: flex; align-items: center; padding-left: 10px; font-size: 14px; font-style: normal; font-weight: 500; outline: none; }
.kit-sheet .sw > span { font-size: 12px; line-height: 16px; color: var(--note-text-muted); }
.kit-sheet .sw > span + span { color: var(--note-text-faint); margin-top: -6px; }
.kit-sheet .band { margin-top: 40px; }
.kit-sheet .band > h2 { margin: 0 0 4px; font-size: 12px; line-height: 16px; font-weight: 500; color: var(--note-text-muted); }
.kit-sheet table { width: 100%; border-collapse: collapse; table-layout: fixed; }
.kit-sheet th { text-align: left; font-size: 12px; line-height: 16px; font-weight: 400; color: var(--note-text-faint); padding: 16px 0 12px; border-bottom: 1px solid var(--note-rule); }
.kit-sheet th:first-child, .kit-sheet td:first-child { width: 208px; }
.kit-sheet td { vertical-align: middle; padding: 20px 16px 20px 0; border-bottom: 1px solid var(--note-rule); }
.kit-sheet td .nm { font-size: 14px; line-height: 18px; font-weight: 500; }
.kit-sheet td .ds { font-size: 12px; line-height: 16px; color: var(--note-text-muted); margin-top: 2px; }
.kit-sheet td .na { font-size: 14px; color: var(--note-text-disabled); }
.kit-sheet .groups { display: grid; grid-template-columns: repeat(12, 1fr); column-gap: 32px; row-gap: 32px; padding-top: 24px; }
.kit-sheet .cell { display: grid; row-gap: 12px; align-content: start; justify-items: start; min-width: 0; }
.kit-sheet .cell > .kit-display { width: 100%; }
.kit-sheet .cell > .cap { font-size: 12px; line-height: 16px; color: var(--note-text-faint); }
.kit-sheet .s3 { grid-column: span 3; } .kit-sheet .s4 { grid-column: span 4; } .kit-sheet .s5 { grid-column: span 5; }
.kit-sheet .s6 { grid-column: span 6; } .kit-sheet .s7 { grid-column: span 7; } .kit-sheet .s8 { grid-column: span 8; } .kit-sheet .s12 { grid-column: span 12; }
.kit-sheet .icons { display: flex; gap: 8px; }
.kit-sheet .pairs { display: flex; gap: 12px; padding-top: 20px; }
.kit-sheet .cell .kit-list { width: 100%; }
.kit-sheet .readings { display: grid; row-gap: 16px; width: 100%; }
.kit-sheet .readings .pair { display: flex; gap: 32px; }
.kit-sheet .path-row { display: flex; align-items: center; gap: 16px; min-width: 0; width: 100%; }
.kit-sheet .path-row > .kit-path { flex: 0 1 auto; }
.kit-sheet .readings .kit-ctl:has(> .path-row) { justify-items: stretch; }
.kit-sheet .mini { position: relative; width: 100%; height: 440px; border: 1px solid var(--note-rule); border-radius: 28px; overflow: hidden; }
.kit-sheet .pg { padding: 20px 24px 24px; display: grid; row-gap: 28px; align-content: start; }
.kit-sheet .st-pair { display: flex; gap: 32px; }
.kit-sheet .st-full { width: 100%; }
.kit-sheet .menu-host { height: 330px; width: 100%; display: grid; justify-items: end; align-content: start; }
`;

/** Build the sheet over the page. Returns {root, state, log, parts}: the model every control reads and writes, a log of
    every input (control, value, gesture), and the parts the test drives by name. */
export function mountSheet() {
  document.querySelector('.kit-sheet')?.remove();
  document.getElementById('kit-sheet-style')?.remove();
  const style = document.createElement('style'); style.id = 'kit-sheet-style'; style.textContent = STYLE; document.head.append(style);
  const deal = NoteDeal.current;
  const root = kit.dealKit(h('div', 'kit kit-sheet')), sheet = h('div', 'sheet');
  root.append(sheet);
  const log = [], parts = {};
  const S = {latch: false, choice: 'free', scale: 'major-pentatonic', octave: 0, swing: 56, tempo: 120, trim: 0, knob: .62, eq: 1.5, level: -3.5,
    picker: 'basement', field: '', row: 'after', page: 'audio', range: 40};
  const note = (what, v, g) => log.push({what, v, g});

  // ---------- the materials and the deal's inks by role
  const SW = [['Casing', 'var(--note-casing)'], ['Key', 'var(--note-key)'], ['Key, hover', 'var(--note-key-hover)'], ['Key, pressed', 'var(--note-key-press)'],
    ['Key, disabled', 'var(--note-key-off)'], ['Window', 'var(--note-window)'], ['Lamp, track', 'var(--note-lamp)']];
  const swatch = (n, c, value, letters) => { const i = h('i'); i.style.background = c; if (letters) { i.textContent = 'Aa'; i.style.color = letters; i.className = 'ink'; } return h('div', 'sw', i, text('', n, 'span'), text('', value, 'span')); };
  const token = v => getComputedStyle(document.documentElement).getPropertyValue(v.slice(4, -1)).trim();
  sheet.append(h('div', 'top',
    h('div', null, text(null, 'Faceplate kit', 'h1'),
      text(null, `Every control in every state, in the deal “${deal.id}”: inks come from the Display’s deal by role, never fixed. Helvetica Neue 12 / 14 / 18, weights 400 and 500; figures and icons are the Display’s own dots.`, 'p')),
    h('div', 'swatches', ...SW.map(([n, c]) => swatch(n, c, token(c))))));
  const inks = h('div', 'swatches', ...['on', 'tempo', 'metronome', 'sound', 'time', 'labels'].map(r => swatch(r === 'on' ? 'On (selections)' : r[0].toUpperCase() + r.slice(1), deal.ink(r), deal.ink(r), kit.pairOf(deal.ink(r)))),
    ...deal.tracks.map((t, i) => swatch(`Track ${i + 1}`, t.bg, t.bg, kit.pairOf(t.bg))));
  inks.style.marginTop = '16px';
  sheet.append(h('div', 'band', text(null, 'The deal’s inks, each with the pair letter ink it lights with', 'h2'), inks));

  // ---------- the states table
  const force = (el, st) => { if (st === 'hover' || st === 'pressed' || st === 'focus') el.dataset.force = st === 'pressed' ? 'active' : st === 'focus' ? 'focus-visible' : 'hover'; return el; };
  const na = () => text('na', '—');
  const off = st => st === 'disabled';
  const ROWS = [
    ['Key', 'An action', st => st === 'on' ? na() : force(kit.key('Tap', {disabled: off(st)}), st)],
    ['Icon key', 'Close, pop out, plus, minus, more, search', st => { const k = force(kit.iconKey('popOut', 'Pop out', {compact: true, disabled: off(st)}), st); if (st === 'on') k.classList.add('lit'); return k; }],
    ['Primary key', 'At most one per page', st => st === 'on' ? na() : force(kit.key('Export', {primary: true, disabled: off(st)}), st)],
    ['Danger key', 'A destructive action', st => st === 'on' ? na() : force(kit.key('Delete song', {danger: true, disabled: off(st)}), st)],
    ['Latch', 'On and off; the label is the noun', st => force(kit.latch('Click', {on: () => st === 'on', set() {}, disabled: () => off(st)}).el, st)],
    ['Selector', 'Choose one; the lit plate is its on state', st => {
      if (st === 'on') return na();
      const s = kit.selector({label: 'Scale mode', options: [{value: 'free', label: 'Free'}, {value: 'key', label: 'In key'}], value: () => 'free', choose() {}, disabled: () => off(st)});
      if (st !== 'disabled' && st) force(s.el.querySelectorAll('[role=radio]')[st === 'focus' ? 0 : 1], st);
      return s.el; }],
    ['Picker', 'Choose from a list; opens the menu', st => {
      const p = kit.picker({label: 'Kit', options: [{value: 'basement', label: 'Basement'}], value: () => 'basement', choose() {}, width: 168, disabled: () => off(st)});
      if (st === 'on') p.el.classList.add('lit'); return force(p.el, st); }],
    ['Window', 'A number you set; on while typing', st => {
      const w = kit.windowed({label: 'Swing', value: () => 56, unit: '%', reserve: '100', min: 0, max: 100, step: 1, steps: true, disabled: () => off(st), input() {}});
      const win = w.el.querySelector('[role=spinbutton]'); force(win, st);
      if (st === 'on') win.classList.add('editing');   // its outline; the hero below types for real
      return w.el; }],
    ['Knob, standing', 'Label above, value below', st => { const k = kit.knob({label: 'Swing', min: 0, max: 1, read: () => ({value: .62, text: '56%'}), input() {}, disabled: () => off(st)}); if (st === 'on') k.el.classList.add('turning'); return force(k.el, st); }],
    ['Knob, compact', 'For dense columns: a mixer strip', st => { const k = kit.knob({label: 'High', min: -12, max: 12, bipolar: true, setting: 'compact', read: () => ({value: 6, text: '+1.5'}), input() {}, disabled: () => off(st)}); if (st === 'on') k.el.classList.add('turning'); return force(k.el, st); }],
    ['Fader', 'A level, its meter and its window', st => {
      if (st === 'on') return na();
      const f = kit.fader({label: 'Level', read: () => ({db: -3.5, text: '−3.5'}), input() {}, meter: () => ({level: [-12, -13], peak: [-6, -7]}), height: 120, disabled: () => off(st)});
      if (st === 'pressed') f.el.classList.add('dragging'); else force(f.el.querySelector('[role=slider]'), st);
      return f.el; }],
    ['Field', 'Text and search; on while typing', st => { const f = kit.field({label: 'Search songs', placeholder: 'Search songs', width: 184, disabled: () => off(st), value: () => st === 'on' ? 'Rain' : ''}); if (st === 'on') f.el.dataset.force = 'focus-within'; else if (st === 'focus') { f.el.dataset.force = 'focus-within'; } else force(f.el, st); return f.el; }],
    ['Row', 'An item in a list; on when open', st => { const r = kit.row({name: 'Blue hour', meta: '1:48', lit: () => st === 'on', choose() {}, disabled: () => off(st), keys: [kit.iconKey('more', 'More', {compact: true})]}); r.el.style.width = '200px';
      if (st === 'hover') r.el.dataset.force = 'hover'; else if (st === 'pressed') force(r.el.querySelector('.main'), 'pressed'); else if (st === 'focus') force(r.el.querySelector('.main'), 'focus');
      return kit.list([r]); }],
  ];
  const table = h('table'), headRow = h('tr', null, h('th'));
  for (const s of ['Rest', 'Hover', 'Pressed', 'On', 'Disabled', 'Keyboard focus']) headRow.append(text('', s, 'th'));
  const tbody = h('tbody');
  for (const [name, desc, make] of ROWS) {
    const tr = h('tr', null, h('td', null, text('nm', name), text('ds', desc)));
    for (const s of [null, 'hover', 'pressed', 'on', 'disabled', 'focus']) tr.append(h('td', null, make(s)));
    tbody.append(tr);
  }
  table.append(h('thead', null, headRow), tbody);
  const pairs = h('div', 'pairs', ...['on', 'tempo', 'metronome'].map(r => { const k = kit.key(deal.roles[r]); k.classList.add('lit'); kit.inked(k, r); k.dataset.role = r; return k; }));
  sheet.append(h('div', 'band', text(null, 'Lit is solid: a block of the ink, its label in the ink’s first curated pair that reads at 4.5:1', 'h2'), table, pairs));

  // ---------- the live controls: the ones the test drives (and groups and readouts in use)
  const cell = (span, cap, ...kids) => h('div', 'cell ' + span, text('cap', cap), ...kids);
  parts.tempo = kit.windowed({label: 'Tempo', value: () => S.tempo, unit: 'bpm', reserve: '000', min: 40, max: 240, step: 1, hero: true, steps: true, ink: 'tempo',
    input: (v, g) => { S.tempo = v; note('tempo', v, g); }});
  parts.tempoTyping = kit.windowed({label: 'Tempo, typing', value: () => 120, unit: 'bpm', reserve: '000', min: 40, max: 240, step: 1, hero: true, steps: true, ink: 'tempo', input() {}});
  parts.octave = kit.octave({value: () => S.octave, choose: n => { S.octave = n; note('octave', n); }});
  const SCALES = [['chromatic', 'Chromatic'], ['major', 'Major'], ['minor', 'Minor'], ['major-pentatonic', 'Major pentatonic'], ['minor-pentatonic', 'Minor pentatonic']].map(([value, label]) => ({value, label}));
  parts.scaleOff = kit.selector({label: 'Scale (off)', options: SCALES, value: () => 'chromatic', choose: v => note('scaleOff', v), fill: true, disabled: () => true});
  parts.scale = kit.selector({label: 'Scale', options: SCALES.map(o => o.value === 'minor' ? {...o, disabled: true} : o), value: () => S.scale, choose: v => { S.scale = v; note('scale', v); }, fill: true});
  parts.octaveLarge = kit.octave({value: () => 0, choose() {}, size: 'large', label: 'Root note, large'});
  parts.choice = kit.selector({label: 'Page', options: [{value: 'free', label: 'Key & tempo'}, {value: 'chords', label: 'Chords'}], value: () => S.choice, choose: v => { S.choice = v; note('choice', v); }, compact: true});
  parts.latch = kit.latch('Click', {on: () => S.latch, set: v => { S.latch = v; note('latch', v); }, ink: 'metronome'});
  parts.swing = kit.windowed({label: 'Swing', value: () => S.swing, unit: '%', reserve: '100', min: 0, max: 100, step: 1, steps: true, input: (v, g) => { S.swing = v; note('swing', v, g); }});
  parts.knob = kit.knob({label: 'Swing amount', min: 0, max: 1, step: .01, read: () => ({value: S.knob, text: Math.round(S.knob * 100) + '%'}),
    input: (v, g) => { S.knob = v; note('knob', v, g); }, reset: g => { S.knob = .5; note('knobReset', .5, g); }, parse: t => defaultPct(t)});
  parts.eq = kit.knob({label: 'High', min: -12, max: 12, step: .5, bipolar: true, setting: 'compact', ink: deal.tracks[0].bg,
    read: () => ({value: S.eq, text: (S.eq > 0 ? '+' : S.eq < 0 ? '−' : '') + Math.abs(S.eq).toFixed(1)}), input: (v, g) => { S.eq = v; note('eq', v, g); }, reset: g => { S.eq = 0; note('eqReset', 0, g); }});
  parts.knobOff = kit.knob({label: 'Locked', min: 0, max: 1, read: () => ({value: .3, text: '30%'}), input: v => note('knobOff', v), disabled: () => true});
  const range = h('input'); range.type = 'range'; range.id = 'kit-sheet-range'; range.min = '0'; range.max = '100'; range.step = '1'; range.value = String(S.range); range.setAttribute('aria-label', 'Room');
  range.addEventListener('input', () => { S.range = Number(range.value); note('range', S.range); });
  parts.range = kit.knobForRange(range, {format: v => v + '%'});
  const fmtDb = db => !(db > kit.FADER.FLOOR) ? '−∞' : (db > 0 ? '+' : db < 0 ? '−' : '') + Math.abs(db).toFixed(1);
  parts.fader = kit.fader({label: 'Track 1 level', read: () => ({db: S.level, text: fmtDb(S.level)}), input: (db, g) => { S.level = db; note('fader', db, g); }, ink: deal.tracks[0].bg,
    meter: () => ({level: [-12, -14], peak: [-6, -8]}), height: 160, parse: t => Number(String(t).replace('−', '-'))});
  const PICKS = [{value: 'basement', label: 'Basement'}, {value: 'boom', label: 'Boom'}, {value: 'tight', label: 'Tight'}, {value: 'dust', label: 'Dust'}];
  parts.picker = kit.picker({label: 'Kit', options: PICKS, value: () => S.picker, choose: v => { S.picker = v; note('picker', v); }, width: 168});
  parts.field = kit.field({label: 'Search songs', placeholder: 'Search songs', width: 280, input: v => { S.field = v; note('field', v); }});
  const ROWS2 = [['after', 'After the rain', '2:14'], ['blue', 'Blue hour', '1:48'], ['coast', 'Coastline', '3:02'], ['lantern', 'Lantern walk', '0:56']];
  parts.rows = ROWS2.map(([id, name, meta]) => kit.row({name, meta, lit: () => S.row === id, choose: () => { S.row = id; note('row', id); parts.rows.forEach(r => r.sync()); },
    keys: [kit.key('Export', {compact: true}), kit.iconKey('more', 'More', {compact: true})]}));
  const plain = kit.list([kit.row({name: 'Arturia KeyStep 37', lit: () => true}), kit.row({name: 'IAC Driver Bus 1', lit: () => false})], {label: 'Keyboards'});
  parts.menuKey = kit.iconKey('more', 'More', {compact: true});
  parts.menuItems = () => [{label: 'Duplicate', shortcut: '⌘D', run: () => note('menu', 'Duplicate')}, {label: 'Rename…', run: () => note('menu', 'Rename')},
    {label: 'Show in Finder', run: () => note('menu', 'Show in Finder')}, '-',
    {label: 'Snap to grid', checked: true, run: () => note('menu', 'Snap')}, {label: 'Follow playhead', checked: false, run: () => note('menu', 'Follow')}, '-',
    {label: 'Export audio…', shortcut: '⇧⌘E', disabled: true, run: () => note('menu', 'Export')}, {label: 'Delete song', danger: true, shortcut: '⌫', run: () => note('menu', 'Delete')}];
  parts.menuKey.addEventListener('click', e => { parts.menu = kit.openMenu(parts.menuKey, parts.menuItems(), {label: 'Song', keyboard: e.detail === 0}); });
  parts.contextTarget = h('div', 'cap'); parts.contextTarget.textContent = 'Right-click here for the same Menu'; parts.contextTarget.tabIndex = 0;
  kit.contextMenu(parts.contextTarget, parts.menuItems, {label: 'Song'});

  const groups = h('div', 'groups',
    cell('s4', 'Window, the page’s one hero reading (tempo ink)', parts.tempo.el),
    cell('s4', 'Hero window while typing', parts.tempoTyping.el),
    cell('s4', 'Octave: seven naturals, five sharps above', parts.octave.el),
    cell('s8', 'Selector across the room, disabled: the chosen one stays legible', parts.scaleOff.el),
    cell('s4', 'Latch in the metronome ink; a window with its keys', h('div', 'icons', parts.latch.el, parts.swing.el)),
    cell('s8', 'The same selector enabled (Minor not offered)', parts.scale.el),
    cell('s4', 'Selector, compact (a page selector in a panel head)', parts.choice.el),
    cell('s4', 'Icon keys at rest: close, pop out, plus, minus, more, search', h('div', 'icons', ...['close', 'popOut', 'plus', 'minus', 'more', 'search'].map(i => kit.iconKey(i, i)))),
    cell('s4', 'The same, compact; the last under the pointer', h('div', 'icons', ...['close', 'popOut', 'plus', 'minus', 'more'].map(i => kit.iconKey(i, i, {compact: true})), force(kit.iconKey('search', 'search', {compact: true}), 'hover'))),
    cell('s4', 'Octave, large (Play): naturals 48 × 56, sharps 48 × 40', parts.octaveLarge.el),
    cell('s4', 'Knobs: standing, compact in a track ink, disabled, over a native range', h('div', 'icons', parts.knob.el, parts.eq.el, parts.knobOff.el, parts.range.el)),
    cell('s4', 'Fader in a track ink, its meter and its window; a picker', h('div', 'icons', parts.fader.el, parts.picker.el)),
  );
  sheet.append(h('div', 'band', text(null, 'Groups and readouts', 'h2'), groups));

  // ---------- lists, menus, readings, the shell
  const readings = h('div', 'readings',
    kit.labelled('Connection', kit.reading('Not installed in this copy of NOTE', {lamp: false}).el),
    kit.labelled('Keyboard', kit.reading('Arturia KeyStep 37', {lamp: true}).el),
    kit.labelled('Version', kit.reading('0.1.0').el),
    kit.labelled('Songs', h('div', 'path-row', kit.path('~/Library/Application Support/NOTE/songs/late night ideas').el, kit.key('Show in Finder', {compact: true}))),
    h('div', 'pair', kit.labelled('Sample rate (readout)', kit.windowed({label: 'Sample rate', value: () => 48, unit: 'kHz', reserve: '000', min: 0, max: 999, step: 1, readout: true, compact: true}).el),
      kit.labelled('Latency trim (settable)', kit.windowed({label: 'Latency trim', value: () => S.trim, unit: 'ms', reserve: '-00', min: -50, max: 50, step: 1, steps: true, input: v => { S.trim = v; }}).el)));
  const mini = h('div', 'mini');
  const PAGES = ['audio', 'midi', 'export', 'assistant', 'general'].map(v => ({value: v, label: v === 'midi' ? 'MIDI' : v[0].toUpperCase() + v.slice(1)}));
  parts.shell = kit.shell({title: 'Settings', pages: {options: PAGES, value: () => S.page, choose: v => { S.page = v; note('page', v); parts.shell.setStatus('Page ' + v); }},
    status: 'Playing through MacBook Pro speakers. NOTE sets the sample rate and buffer from the device.',
    popOut: () => note('popOut', true), close: () => note('close', true),
    display: [{label: 'output', value: 'MacBook Pro speakers'}, {label: 'rate', value: '48 kHz'}, {label: 'buffer', value: '256'}]});
  parts.shell.body.append(h('div', 'pg', kit.columns(
    kit.section('Output',
      kit.labelled('Device', full(kit.picker({label: 'Output device', options: [{value: 'mbp', label: 'MacBook Pro speakers'}], value: () => 'mbp', choose() {}}).el)),
      kit.key('Test sound', {hint: 'plays a short chord'})),
    kit.section('Input',
      kit.labelled('Device', full(kit.picker({label: 'Input device', options: [{value: 'mic', label: 'MacBook Pro microphone'}], value: () => 'mic', choose() {}}).el)),
      kit.latch('Monitor', {on: () => false, set() {}}).el,
      kit.labelled('Latency trim', kit.windowed({label: 'Latency trim', value: () => S.trim, unit: 'ms', reserve: '-00', min: -50, max: 50, step: 1, steps: true, hint: 'drag or type',
        input: v => { S.trim = v; note('trimShell', v); }}).el)))));
  mini.append(parts.shell.root);
  parts.menuHost = h('div', 'menu-host', parts.menuKey);
  sheet.append(h('div', 'band', text(null, 'Lists, menus, readings, the shell', 'h2'), h('div', 'groups',
    cell('s5', 'Rows: open (lit, its keys shown), rest (keys hidden, room kept)', kit.list(parts.rows, {label: 'Songs'})),
    cell('s3', 'Rows without keys: the lit row is the chosen one', plain),
    cell('s4', 'Menu opened from a key: opener lit, right edges flush, 4 px below', parts.menuHost, parts.contextTarget),
    cell('s5', 'Readings and a path: no face, never pressable; a readout window has no keys', readings),
    cell('s7', 'The shell (Settings, Audio): head 56, the panel\u2019s display under it (the foot is gone), columns with a hairline', mini),
    cell('s4', 'Field', parts.field.el))));

  // ---------- Screens: the panel's display, a screen menu (the \u22ef Menu above is one), the readout forms, the drawn glyphs
  const disp = (rest, o = {}) => { const d = kit.display({rest, ...o}); d.el.style.width = '100%'; return d; };
  parts.restDisplay = disp([{label: 'key', value: 'C', ink: 'tempo'}, {label: 'mode', value: 'free'}, {label: 'scale', value: 'chromatic'}, {label: 'tempo', value: '100', ink: 'tempo'}]);
  parts.touchDisplay = disp([]); parts.touchDisplay.touch({label: 'Track 1 high', value: '+1.5', unit: 'dB', ink: deal.tracks[0].bg, hint: 'double-click resets'});
  parts.glyphDisplay = disp([{label: 'c f g h r w x 1 2', value: '\u2212 \u2318 \u21e7 \u2325 \u221e'}]);
  parts.bigDisplay = disp([]); parts.bigDisplay.touch({label: 'big', value: '+ achimort'});
  parts.screenPicker = kit.picker({label: 'Kit', options: PICKS, value: () => S.picker, choose: v => { S.picker = v; }, width: 180});
  parts.printedPicker = kit.picker({label: 'Kit, printed', options: PICKS, value: () => S.picker, choose: v => { S.picker = v; }, width: 168, screen: false});
  parts.screenKnob = kit.knob({label: 'Swing', min: 0, max: 1, setting: 'compact', screen: true, read: () => ({value: .24, text: '56%'}), input() {}});
  sheet.append(h('div', 'band', text(null, 'Screens: what the machine says', 'h2'), h('div', 'groups',
    cell('s6', 'The panel\u2019s display at rest: micro labels in the labels tint, values at full ink, neighbours never one ink', parts.restDisplay.el),
    cell('s6', 'Touched: the control\u2019s name, its value in the big figures, the hint beside it', parts.touchDisplay.el),
    cell('s4', 'Picker, screen form (the default): the value in a window, the chevron a key', kit.labelled('Kit', parts.screenPicker.el), kit.labelled('Printed form', parts.printedPicker.el)),
    cell('s4', 'Knob, compact, screen form; a reading, screen form; a readout', h('div', 'readings', parts.screenKnob.el, kit.labelled('Version', kit.reading('0.1.0', {screen: true}).el),
      kit.labelled('Tempo', kit.readout('120 bpm', {ink: 'tempo'}).el))),
    cell('s4', 'Drawn for the screens: micro c f g h r w x 1 2, small \u2212 \u2318 \u21e7 \u2325 \u221e, big + a c h i m o r t', parts.glyphDisplay.el, parts.bigDisplay.el))));

  document.body.append(root);
  return {root, state: S, log, parts, deal: deal.id};
}
const full = el => { el.classList.add('st-full'); return el; };
const defaultPct = t => { const n = Number(String(t).replace('%', '').trim()); return Number.isFinite(n) ? n / 100 : NaN; };
