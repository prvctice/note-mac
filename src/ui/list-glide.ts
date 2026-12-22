/* The lines of a list (its rows and its folders' headers) changing places as one movement: the Visual panel's favorites.

   change(make, led) makes the change at once, in the page as in the state, and then shows the lines gliding from where
   they were to where they now are, after a beat for the eye to see the star answer. The rows it is about (`led`) pass
   over the others, which close up and open in the same time on the same curve (--note-dur-glide, --note-ease). A header
   that comes fades in where the rows make room for it; one that goes fades under them. A led row whose place is out of
   view (scrolled away, or in a closed folder) leaves toward it and fades at the edge; the list never scrolls for it.

   The layout is read once before a change and once after it, at rest (atRest: where the lines stand, not where a glide
   draws them). A change made while lines still glide adds its own movement to theirs, so nothing stops, snaps or waits
   its turn. Only transform and opacity are animated, by the browser, and nothing is left when it ends. Reduced motion
   (the tokens are 0): the change alone.

   Styled in styles/kit.css (.glide). */

/** The beat (ms) between a change and the lines moving: the star is seen to answer first. */
export const BEAT = 100;

/** Read `root`'s layout as it stands, without its lines' glides. */
export function atRest<T>(root: HTMLElement, read: () => T): T {
  if (root.classList.contains('at-rest') || !root.getElementsByClassName('glide').length) return read();
  root.classList.add('at-rest');
  try { return read(); } finally { root.classList.remove('at-rest'); }
}

const ms = (v: string): number => { const n = parseFloat(v) || 0; return /\d\s*s$/.test(v.trim()) ? n * 1000 : n; };

export interface ListGlide { change(make: () => void, led: readonly HTMLElement[]): void }

export function listGlide(o: {
  list: HTMLElement;
  /** Its rows and headers, and the headers alone. */
  lines: string; heads: string;
  /** The box its lines are seen through. */
  view(): HTMLElement;
}): ListGlide {
  const {list} = o;
  /** How many glides are under way on a line; the rows on their way out of view (their glide does not end at their place). */
  const under = new Map<HTMLElement, number>(), leaving = new Map<HTMLElement, Animation>();
  const places = () => new Map([...list.querySelectorAll<HTMLElement>(o.lines)].filter(e => e.getClientRects().length).map(e => [e, e.getBoundingClientRect()]));

  function run(el: HTMLElement, frames: Keyframe[], timing: KeyframeAnimationOptions, end?: () => void): Animation {
    const a = el.animate(frames, timing);
    under.set(el, (under.get(el) ?? 0) + 1); el.classList.add('glide');
    a.onfinish = a.oncancel = () => {
      a.onfinish = a.oncancel = null; end?.();
      const left = under.get(el)! - 1;
      if (left) { under.set(el, left); return; }
      under.delete(el); el.classList.remove('glide');
    };
    return a;
  }
  /** A led row goes over the others. As it arrives, what it carried (the plate it had under the pointer, an unlit star)
      fades. */
  const landing = new Map<HTMLElement, Animation>();
  function carry(el: HTMLElement, plate: boolean, timing: KeyframeAnimationOptions): void {
    landing.get(el)?.cancel();
    el.classList.remove('lands'); el.classList.add('travels'); el.classList.toggle('held', plate);
    const near = el.animate([], {duration: BEAT + Number(timing.duration) * .6});
    landing.set(el, near);
    near.onfinish = () => {
      el.classList.add('lands');
      const fades = el.getAnimations({subtree: true}).map(a => a.finished);
      void Promise.allSettled(fades).then(() => { if (landing.get(el) === near) { landing.delete(el); el.classList.remove('travels', 'lands', 'held'); } });
    };
  }
  /** A picture of something that is gone, or goes where it cannot be seen, laid at `at` in `host` until it has faded. */
  function ghost(of: HTMLElement, at: DOMRect, host: HTMLElement, frames: Keyframe[], timing: KeyframeAnimationOptions, before: Node | null = null, end?: () => void): void {
    const g = of.cloneNode(true) as HTMLElement, drawn = of.querySelectorAll('canvas');
    g.querySelectorAll('canvas').forEach((c, i) => { if (drawn[i].width) c.getContext('2d')?.drawImage(drawn[i], 0, 0); });
    for (const e of [g, ...g.querySelectorAll<HTMLElement>('*')]) for (const name of ['id', 'data-folder', 'data-scene-id']) e.removeAttribute(name);
    g.classList.remove('glide', 'travels', 'lands', 'held'); g.classList.add('glide-ghost'); g.hidden = false; g.inert = true; g.setAttribute('aria-hidden', 'true');
    host.insertBefore(g, before);
    Object.assign(g.style, {top: '0', left: '0', right: 'auto', bottom: 'auto', width: at.width + 'px', height: at.height + 'px'});
    const zero = g.getBoundingClientRect();
    g.style.top = at.top - zero.top + 'px'; g.style.left = at.left - zero.left + 'px';
    const a = g.animate(frames, timing);
    a.onfinish = a.oncancel = () => { g.remove(); end?.(); };
  }
  const OUT = [{opacity: 1}, {opacity: 0}], IN = [{opacity: 0}, {opacity: 1}];
  /** How much of the way the rows go before a header shows where they were (and, going, how soon it is gone under them). */
  const CLEAR = .4;

  function change(make: () => void, led: readonly HTMLElement[]): void {
    const css = getComputedStyle(list), duration = ms(css.getPropertyValue('--note-dur-glide')), easing = css.getPropertyValue('--note-ease').trim();
    if (!duration || document.hidden || !list.getClientRects().length) { make(); return; }
    const timing: KeyframeAnimationOptions = {duration, delay: BEAT, easing, fill: 'backwards'};
    const by = (d: number) => ({transform: `translateY(${d}px)`}), there = {transform: 'none'};
    /** From `d` px off to its place, on top of the glide it may already be in. */
    const glide = (el: HTMLElement, d: number) => run(el, [by(d), there], {...timing, composite: under.has(el) ? 'add' : 'replace'});

    // What is seen now, then the change, then where it puts the lines.
    const pointed = led.filter(e => e.matches(':hover'));
    const seen = new Map([...under.keys()].map(e => [e, {r: e.getBoundingClientRect(), opacity: Number(getComputedStyle(e).opacity)}]));
    const view = o.view(), holder = view.parentElement!;
    /** What the scroller shows beside its view while it scrolls: its track and thumb, its cue. */
    const rim = () => new Map([...holder.children].filter((e): e is HTMLElement => e !== view && e instanceof HTMLElement && !e.hidden && !e.matches('.glide-ghost')).map(e => [e, e.getBoundingClientRect()]));
    atRest(view.closest<HTMLElement>('.kit-shell') ?? view, () => {
      const was = places(), around = rim(), foot = view.getBoundingClientRect().bottom; make();
      const now = places(), rimmed = rim(), frame = view.getBoundingClientRect();
      const shows = (r: DOMRect, bottom = frame.bottom) => r.bottom - frame.top > r.height / 3 && bottom - r.top > r.height / 3, showed = (r: DOMRect) => shows(r, foot);
      // (Even a sliver of a line at the view's edge moves with the rest.)
      const near = (r: DOMRect) => r.bottom > frame.top && r.top < Math.max(foot, frame.bottom);
      // Between middles: a row the panel's room makes lower keeps its name where it was.
      const middle = (r: DOMRect) => r.top + r.height / 2, off = (from: DOMRect, to: DOMRect) => middle(from) - middle(to);

      for (const [el, r] of was) if (!el.isConnected && showed(r)) ghost(el, r, list.parentElement!, [{opacity: seen.get(el)?.opacity ?? 1}, {opacity: 0, offset: 1 - CLEAR}, {opacity: 0}], timing, list);
      for (const [el, r] of now) {
        const from = was.get(el);
        // (So a plate does not shrink or grow in one frame where rows change height.)
        if (from && Math.abs(from.height - r.height) >= .5 && (el.classList.contains('lit') || pointed.includes(el))) el.animate([{transform: `scaleY(${from.height / r.height})`}, there], {...timing, pseudoElement: '::before'});
        if (!from) { if (shows(r)) run(el, [{opacity: 0}, {opacity: 0, offset: CLEAR}, {opacity: 1}], timing); }
        else if (!led.includes(el) && Math.abs(off(from, r)) >= .5 && (near(from) || near(r))) glide(el, off(from, r));
      }
      for (const el of led) {
        const from = was.get(el), back = leaving.get(el);
        if (!from) continue;
        el.classList.add('travels');
        // Into a closed folder: it shows on its way under the folder's header.
        const shut = el.parentElement!.hidden ? el.parentElement! : null;
        shut?.classList.add('takes');
        const to = el.getBoundingClientRect(), head = shut && now.get(shut.parentElement!.querySelector<HTMLElement>(o.heads)!);
        const goes = !shut && shows(to), h = to.height;
        // Past the view's edge toward a place out of view, or from one. What the row carries fades over the last of the
        // way; the row stays opaque, so nothing shows through it.
        const beyond = (top: number) => Math.min(frame.bottom, Math.max(frame.top - h, top));
        const fade = (way: number, out: boolean) => {
          const at = Math.min(1, 1.5 * h / Math.max(1, Math.abs(way)));
          for (const part of el.children) part.animate(out ? [{opacity: 1}, {opacity: 1, offset: 1 - at}, {opacity: 0}] : [{opacity: 0}, {opacity: 1, offset: at}, {opacity: 1}], timing);
        };
        if (back) {
          // Called back on its way out: from where it is, at once.
          back.cancel(); leaving.delete(el);
          for (const part of el.children) for (const a of part.getAnimations()) a.cancel();
          run(el, [by(off(seen.get(el)!.r, to)), there], {...timing, delay: 0});
        } else if (goes && showed(from)) glide(el, off(from, to));
        else if (goes) { const d = beyond(from.top) - to.top; run(el, [by(d), there], timing); fade(d, false); }
        else if (showed(from)) {
          const start = seen.get(el)?.r ?? from, end = beyond(head ? head.top : to.top);
          const a = run(el, [by(off(start, to)), by(end - to.top)], timing, () => { if (leaving.get(el) === a) leaving.delete(el); shut?.classList.remove('takes'); });
          leaving.set(el, a); fade(end - start.top, true);
        } else { el.classList.remove('travels'); shut?.classList.remove('takes'); continue; }
        carry(el, pointed.includes(el), timing);
      }

      // The list begins to scroll, or no longer does: its thumb and cue come, go and move in the same time. Where the
      // view now ends sooner, it goes on showing what it did under a cover that comes; later, under one that goes.
      for (const [e, r] of rimmed) {
        const from = around.get(e);
        if (!from) { e.animate(IN, timing); continue; }
        // (A thumb takes its new length on the way, too.)
        const d = from.top - r.top, scale = e.matches('.thumb.v') && r.height ? from.height / r.height : 1;
        if (Math.abs(d) >= .5 || Math.abs(scale - 1) * r.height >= .5) e.animate([{transform: `translateY(${d}px) scaleY(${scale})`}, there], {...timing, composite: e.getAnimations().length ? 'add' : 'replace'});
      }
      for (const [e, r] of around) if (!rimmed.has(e)) ghost(e, r, holder, OUT, timing);
      const less = foot - frame.bottom;
      if (Math.abs(less) >= 1 && !view.classList.contains('glide-view')) {
        const cover = document.createElement('div'), end = Math.min(foot, frame.bottom); cover.className = 'glide-cover';
        view.classList.add('glide-view'); if (less > 0) view.style.setProperty('--glide-hold', -less + 'px');
        ghost(cover, new DOMRect(frame.left, end, frame.width, Math.abs(less)), holder, less > 0 ? IN : OUT, timing, null, () => { view.classList.remove('glide-view'); view.style.removeProperty('--glide-hold'); });
      }
    });
  }
  return {change};
}
