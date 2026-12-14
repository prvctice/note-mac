// The panels' layout checks, in the page (shared by tests/desktop-ui/panel-fit.mjs and panel-sweep.mjs): LIB (where
// things are, against the docked panel's body), COMMON(which) (a list of failures for the checks named), ALL (every check).
export const LIB = `(() => {
  const shell = document.querySelector('#side-panel .kit-shell'), scroll = shell.querySelector(':scope > .body > .scroll'), B = scroll.getBoundingClientRect();
  const shown = e => !!e && e.getClientRects().length > 0 && e.getBoundingClientRect().width > 0;
  const box = e => { const r = e.getBoundingClientRect(); return [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)]; };
  // Inside the body's visible box (1 px of grace) and not clipped by a box inside it that scrolls.
  const visible = e => {
    if (!shown(e)) return false;
    const r = e.getBoundingClientRect();
    if (r.top < B.top - 1 || r.bottom > B.bottom + 1 || r.left < B.left - 1 || r.right > B.right + 1) return false;
    for (let a = e.parentElement; a && a !== scroll; a = a.parentElement) {
      const s = getComputedStyle(a); if (s.display === 'contents' || !/(auto|scroll|hidden)/.test(s.overflowY + s.overflowX)) continue;
      const c = a.getBoundingClientRect(); if (r.top < c.top - 1 || r.bottom > c.bottom + 1 || r.left < c.left - 1 || r.right > c.right + 1) return false;
    }
    return true;
  };
  // In the body's content: reachable by scrolling it.
  // (In a panel's own kit scroller that fills the body, the drum machine's: by scrolling that.)
  const reachable = e => shown(e) && scroll.contains(e) && (() => { const r = e.getBoundingClientRect(), own = e.closest('.kit-scroller > .scroll'), sc = own && scroll.contains(own) ? own : scroll, S = sc.getBoundingClientRect();
    return r.bottom <= S.top + sc.scrollHeight - sc.scrollTop + 1 && r.right <= B.right + 1; })();
  const scrolls = e => { const s = getComputedStyle(e); return /(auto|scroll)/.test(s.overflowY) && e.scrollHeight > e.clientHeight + 1; };
  return {shell, scroll, B, shown, box, visible, reachable, scrolls, short: shell.classList.contains('short'), W: Math.round(B.width), H: Math.round(B.height)};
})()`;

// The common checks, in the page: a list of failures.
export const COMMON = `(async (which) => {
  const L = ${LIB}, out = [];
  const name = e => (e.getAttribute('aria-label') || e.textContent || e.className).toString().trim().replace(/\\s+/g, ' ').slice(0, 40);
  if (which.includes('sideways') && L.scroll.scrollWidth > L.scroll.clientWidth + 1) out.push('the body scrolls sideways by ' + (L.scroll.scrollWidth - L.scroll.clientWidth));
  // A panel's own kit scroller filling the body (the drum machine's): the same rules for it.
  const own = L.scroll.querySelector(':scope > .dm .dm-view > .scroll');
  if (own && which.includes('sideways') && own.scrollWidth > own.clientWidth + 1) out.push('the panel scrolls sideways by ' + (own.scrollWidth - own.clientWidth) + ': ' + [...own.querySelectorAll('*')].filter(e => e.getBoundingClientRect().right > own.getBoundingClientRect().right + 1).slice(0, 4).map(e => e.className.toString().slice(0, 30)).join(', '));
  if (own && which.includes('cue') && own.scrollHeight > own.clientHeight + 1 && own.scrollTop + own.clientHeight < own.scrollHeight - 1) {
    const cue = own.parentElement.querySelector(':scope > .kit-more'); if (!cue || cue.hidden || !L.shown(cue)) out.push('the panel has more below and does not say so');
  }
  if (which.includes('head')) {
    const head = L.shell.querySelector(':scope > .head'), R = L.shell.getBoundingClientRect();
    const items = [head.querySelector(':scope > .title'), ...head.querySelectorAll('button, .kit-sel')].filter(e => L.shown(e) && !e.closest('.kit-sel > *') && !(e.matches('button') && e.parentElement.matches('.kit-sel')));
    const r = items.map(e => [name(e), e.getBoundingClientRect()]);
    for (const [n, b] of r) if (b.right > R.right + 1 || b.left < R.left - 1) out.push('a head item outside the panel: ' + n);
    for (let i = 0; i < r.length; i++) for (let j = i + 1; j < r.length; j++) {
      const [na, a] = r[i], [nb, b] = r[j];
      if (a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1) out.push('head items overlap: ' + na + ' / ' + nb);
    }
  }
  if (which.includes('nested')) {
    const scrollers = [L.scroll, ...L.scroll.querySelectorAll('*')].filter(e => L.shown(e) && L.scrolls(e));
    for (const e of scrollers) {
      if (e === L.scroll) continue;
      for (let a = e.parentElement; a; a = a.parentElement) {
        if (L.scrolls(a)) { out.push('a scroller inside a scroller: ' + (e.className || e.tagName) + ' in ' + (a.className || a.tagName)); break; }
        if (a === L.scroll) break;
      }
    }
  }
  if (which.includes('edge')) {
    // No control runs past the body's content edge (the Setting form stacks first; DIRECTION.md, The kit). Inside a box
    // that scrolls across on purpose (the drum grid's view in a narrow window), that box's edge.
    const S = getComputedStyle(L.scroll), edge = L.B.left + L.scroll.clientWidth - parseFloat(S.paddingRight || '0');
    const controls = [...L.scroll.querySelectorAll('.kit-key, .kit-sel, .kit-picker, .kit-win, .kit-knob, .kit-field, .kit-fader, .kit-oct')].filter(L.shown);
    for (const e of controls) {
      const sc = e.closest('.kit-scroller > .scroll'); if (sc && L.scroll.contains(sc) && sc.scrollWidth > sc.clientWidth + 1) continue;
      const r = e.getBoundingClientRect(); if (r.right > edge + 1) out.push('a control past the body edge: ' + name(e) + ' (' + Math.round(r.right - edge) + ' px)');
    }
  }
  if (which.includes('labels')) {
    const labels = [...L.scroll.querySelectorAll('.kit-key, .kit-knob .lab, .kit-section > .sh, .kit-ctl > .lab, .mx-name, .sound-folder .name, .kit-row .name')].filter(L.shown);
    for (const e of labels) if (e.scrollWidth > e.clientWidth + 1) out.push('a label cut: ' + name(e) + ' (' + e.scrollWidth + ' in ' + e.clientWidth + ')');
  }
  if (which.includes('selectors')) {
    // Every selector (the head's pages too): no option's words wrap, come within 8 px of its key's edge (a figure or a
    // single letter in a dense row: 2 px), or come within 8 px of a neighbour's (figures: 4) (the kit's rule: a selector shows the longest forms that fit; DIRECTION.md, The kit).
    for (const g of [...L.shell.querySelectorAll('.kit-sel')].filter(L.shown)) {
      const keys = [...g.querySelectorAll(':scope > .kit-key')].filter(L.shown);
      let last = null;
      for (const k of keys) {
        const lab = k.querySelector('.kit-label'); if (!lab) continue;
        const K = k.getBoundingClientRect(), W = lab.getBoundingClientRect(), lines = lab.getClientRects().length, lh = parseFloat(getComputedStyle(lab).lineHeight) || 18;
        const words = lab.textContent;
        if (lines > 1 || W.height > lh * 1.5) out.push('a selector key whose words wrap: ' + words);
        // Words keep 8 px at each side; a figure or a single letter (a pattern's number, a bank's letter, in their dense rows)
        // keeps 3 px, never touching the edge.
        else if (Math.min(W.left - K.left, K.right - W.right) < (/[A-Za-z]{2}/.test(words) ? 7.5 : 1.5)) out.push('a selector key whose words come within ' + (/[A-Za-z]{2}/.test(words) ? 8 : 2) + ' px of its edge: ' + words + ' (' + Math.round(W.left - K.left) + '/' + Math.round(K.right - W.right) + ')');
        if (last && Math.abs(last.top - W.top) < 4 && W.left < last.right + (/[A-Za-z]{2}/.test(words) ? 8 : 4)) out.push('selector words touching a neighbour: ' + words);
        last = W;
      }
    }
  }
  if (which.includes('cue')) {
    // Real content below the view: a control, a line of text or a row lower than the view's foot (a page's padding or
    // minimum height is not content; inside a list that scrolls itself, nothing lower than the list's box counts).
    const V = L.scroll.getBoundingClientRect(), foot = V.top + L.scroll.clientHeight;
    const below = [...L.scroll.querySelectorAll('*')].filter(e => (!e.childElementCount || [...e.childNodes].some(n => n.nodeType === 3 && n.textContent.trim())) && L.shown(e)).some(e => {
      const r = e.getBoundingClientRect(), box = e.closest('.kit-scroller'), b = box && L.scroll.contains(box) ? Math.min(r.bottom, box.getBoundingClientRect().bottom) : r.bottom;
      return r.height > 0 && b > foot + 1; });
    const cue = L.shell.querySelector(':scope > .body > .kit-more'), says = !!cue && !cue.hidden && L.shown(cue);
    if (below && !says) out.push('the body has more below and does not say so');
    if (!below && says) out.push('the body says More with nothing below');
  }
  if (which.includes('hints')) {
    // Every control that names itself, touched: its hint (or the page's) printed in a form its writer gave, or none.
    const disp = L.shell.querySelector('.kit-display'), canvas = disp?.querySelector('canvas');
    const said = [];
    const read = () => { canvas?.kitRepaint?.(); return disp?.dataset.hintShown || ''; };
    said.push(['(rest)', read()]);
    const controls = [...L.scroll.querySelectorAll('.kit-key, .kit-knob, .kit-sel, .kit-oct, .kit-win, .kit-picker, .kit-fader, .kit-row > .main, .kit-field, #bpm-display, #sound-pad-surface, .sound-folder')].filter(L.shown);
    for (const c of controls) {
      c.dispatchEvent(new PointerEvent('pointerenter', {bubbles: false}));
      said.push([name(c), read()]);
      c.dispatchEvent(new PointerEvent('pointerleave', {bubbles: false}));
    }
    read();
    for (const [what, text] of said) if (/…\\s*$/.test(text) || /\\.\\.$/.test(text)) out.push('a hint cut: ' + what + ': "' + text + '"');
    window.__fitHints = said.filter(([, t]) => t).length + '/' + said.length;
  }
  return out;
})`;

export const ALL = ['sideways', 'nested', 'labels', 'selectors', 'cue', 'hints', 'head', 'edge'];
