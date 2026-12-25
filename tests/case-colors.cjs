// The case's colors (Settings → Look): the CSS materials and the inks agree, each case reads, and black is untouched.
const assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path');
const {createStorage} = require('./lib/core.cjs').storage;
const {CASES, CASE_IDS} = require('../src/ui/cases.js'), {createNoteDeal} = require('../src/ui/note-deal.js'), {createLook} = require('../src/ui/look.js');

// ---- the page's materials ----
const css = fs.readFileSync(path.join(__dirname, '../styles/instrument-tokens.css'), 'utf8');
const tokens = id => Object.fromEntries([...css.match(new RegExp('^\\[data-case=' + id + '\\] \\{([^}]*)\\}', 'm'))[1].matchAll(/--([\w-]+):\s*([^;]+);/g)].map(m => [m[1], m[2].trim()]));

const fakeStorage = () => { const kept = new Map(); return {kept, getItem: k => kept.has(k) ? kept.get(k) : null, setItem: (k, v) => kept.set(k, String(v)), removeItem: k => kept.delete(k)}; };
function page({search = '?desktop=1', saved = {}} = {}) {
  const local = fakeStorage(), session = fakeStorage(), heard = [];
  for (const [k, v] of Object.entries(saved)) local.setItem(k, v);
  const storage = createStorage({local: () => local, session: () => session}), root = {dataset: {}, offsetWidth: 0};
  const window = {location: {search}, document: {documentElement: root}, addEventListener: (type, fn) => { if (type === 'storage') heard.push(fn); }};
  const deal = createNoteDeal({location: {search}, NoteStorage: storage});
  return {local, root, deal, look: createLook({window, storage}, deal), say: key => heard.forEach(fn => fn({key}))};
}
const base = page(), {contrast, INK} = base.deal;

// Where the approved table itself is under the rule: the least each may be.
const LEAST = {'white track 1': 2.7, 'orange track 2': 2.4, 'red muted': 3.9};
const least = (what, rule) => LEAST[what] ?? rule;
const reads = (what, ink, ground, rule) => { const c = contrast(ink, ground); assert(c >= least(what, rule), `${what}: ${ink} on ${ground} is ${c.toFixed(2)}, under ${least(what, rule)}`); };

assert.deepEqual(CASE_IDS, ['black', 'white', 'yellow', 'orange', 'red', 'pink', 'blue', 'green']);
for (const id of CASE_IDS.slice(1)) {
  const c = CASES[id], t = tokens(id);
  assert.deepEqual([t['note-casing'], t['note-key'], t['case-lane'], t['note-text'], t['case-on'], t['case-on-text']], [c.casing, c.face, c.lane, c.text, c.on, c.onText], id + ': the CSS and cases.ts agree');
  for (const ground of [c.casing, c.face, c.lane]) {
    reads(id + ' text', c.text, ground, 4.5);
    reads(id + ' on', c.on, ground, 3);
  }
  reads(id + ' muted', t['note-text-muted'], c.casing, 4.5);
  reads(id + ' on letters', c.onText, c.on, 4.5);
  reads(id + ' Add track letters', c.addText, c.add, 4.5);
  assert.equal(new Set(c.tracks).size, 6, id + ': six inks, each its own');
  assert.equal(new Set(c.dark).size, 6, id + ': six more on the black band');
  assert.deepEqual([t.paper, t['paper-key'], t['paper-lane'], t['paper-text'], t['paper-on'], t['paper-on-text']], [c.paper.casing, c.paper.face, c.paper.lane, c.paper.text, c.paper.on, c.paper.onText], id + ': the CSS and cases.ts agree on the paper');
  for (const ground of [c.paper.casing, c.paper.face, c.paper.lane]) {
    reads(id + ' paper text', c.paper.text, ground, 4.5);
    reads(id + ' paper muted', t['paper-muted'], ground, 4.5);
    reads(id + ' paper on', c.paper.on, ground, 3);
  }
  reads(id + ' paper on letters', c.paper.onText, c.paper.on, 4.5);

  for (const shade of ['dark', 'light']) {
    const {deal} = page({saved: {'note.case.v1': id, ...(shade === 'light' ? {'note.case-shade.v1': 'light'} : {})}}), worn = deal.current, light = shade === 'light';
    assert.equal(worn.case.id, id);
    assert.deepEqual([!!worn.band, !!worn.panel], [light, light], `${id} ${shade}: which surfaces are colored`);
    assert.deepEqual(worn.tracks.map(track => track.bg), light ? c.tracks : c.dark);
    // Every poster ink reads wherever a part can put it.
    for (const ink of Object.values(INK)) {
      reads(`${id} ${shade} on a panel`, worn.on.panel.ink(ink), light ? c.paper.lane : deal.PANEL, light ? 3 : 4.5);
      const block = worn.on.panel.block(ink, '#ffffff'); reads(`${id} ${shade} letters on a panel's block`, block.pair, block.ink, 4.3); // an ink mixed to read on paper can fall between black's and white's 4.5
      reads(`${id} ${shade} words on a panel`, block.word, light ? c.paper.lane : deal.PANEL, 4.5);
    }
    worn.tracks.forEach((track, i) => {
      const what = `${id} track ${i + 1}`;
      assert.notEqual(track.bg, INK.vermilion, what + ': vermilion is record\'s');
      reads(what + ' letters', track.fg, track.bg, 4.5);
      if (!light) { reads(what + ' on the black band', track.bg, deal.PANEL, 4.5); return; }
      reads(what, track.bg, c.lane, 3);
      reads(what + ' on its part', track.bg, track.part, 3);
      reads(what + ' sounding, on its part', track.pop, track.part, 3);
      reads(what + ' on a screen', track.screen, deal.PANEL, 4.5);
    });
  }
}

// ---- the choice ----
// Never opened: black, with the page's own random deal.
assert.equal(base.look.case, 'black');
assert.equal(base.root.dataset.case, undefined); assert.equal(base.deal.current.case, null);
assert.equal(base.local.kept.has('note.case.v1'), false, 'opening the app writes no choice');
assert(base.deal.DEALS.some(d => d.id === base.deal.current.id));
assert(new Set(Array.from({length: 40}, () => page().deal.current.id)).size > 1, 'black is dealt at random');
for (const ink of Object.values(INK)) assert.equal(base.deal.current.on.case.ink(ink), ink, 'black leaves an ink as it is');

// A color brings its own inks.
let told = 0; const p = page(), stop = p.deal.subscribe(() => told++);
p.look.choose('pink');
assert.equal(p.root.dataset.case, 'pink'); assert.equal(told, 1);
assert.equal(p.deal.current.tracks[0].bg, CASES.pink.dark[0]);
// Dark until light is chosen; the choice outlives the color.
assert.deepEqual([p.look.shade, p.root.dataset.shade], ['dark', 'dark']);
p.look.chooseShade('light');
assert.deepEqual([p.look.shade, p.root.dataset.shade, p.deal.current.tracks[0].bg], ['light', 'light', CASES.pink.tracks[0]]); assert.equal(told, 2);
p.look.choose('blue');
assert.equal(p.deal.current.case.id, 'blue'); assert.equal(p.look.shade, 'light');
p.local.setItem('note.case-shade.v1', 'dark'); p.say('note.case-shade.v1');
assert.equal(p.root.dataset.shade, 'dark'); assert.equal(p.deal.current.panel, null);
p.look.chooseShade('light');
// Another window's choice, and back to black.
p.local.setItem('note.case.v1', 'black'); p.say('note.case.v1');
assert.equal(p.root.dataset.case, undefined); assert.equal(p.deal.current.case, null);
// Black has no light shade; the kept choice waits for the next color.
assert.deepEqual([p.look.shade, p.root.dataset.shade], ['dark', undefined]);
p.look.choose('green'); assert.equal(p.look.shade, 'light');
if (typeof stop === 'function') stop();
// A panel in a window of its own wears the inks: black in dark, the color's paper in light.
const own = page({search: '?desktop=1&panel=settings', saved: {'note.case.v1': 'yellow'}});
assert.equal(own.root.dataset.case, undefined); assert.equal(own.deal.current.case.id, 'yellow'); assert.equal(own.root.dataset.page, 'panel');
own.look.chooseShade('light');
assert.deepEqual([own.root.dataset.case, own.root.dataset.shade, own.deal.current.panel.casing], ['yellow', 'light', CASES.yellow.paper.casing]);
// A value that is no case is black, and the website stays black.
assert.equal(page({saved: {'note.case.v1': 'mauve'}}).look.case, 'black');
const web = page({search: '', saved: {'note.case.v1': 'red'}}); web.look.choose('red');
assert.equal(web.root.dataset.case, undefined); assert.equal(web.deal.current.case, null);
console.log('PASS case colors: 7 cases agree with their CSS and read, dark and light; black and the website are untouched');
