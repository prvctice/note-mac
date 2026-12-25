/* The case's color on the page before its first paint. A classic script (no import or export) in <head> of index.html and
   panel.html. src/ui/look.ts owns the choice (storage.ts caseColor and caseShade) and everything after this, by the same
   rules; the colors are styles/instrument-tokens.css [data-case] and [data-shade]. The desktop app only: the website
   stays black. */
(() => {
  try {
    const asked = new URLSearchParams(location.search), root = document.documentElement.dataset, panel = asked.has('panel');
    if (asked.get('desktop') !== '1') return;
    if (panel) root.page = 'panel';
    const color = localStorage.getItem('note.case.v1'), shade = localStorage.getItem('note.case-shade.v1') === 'light' ? 'light' : 'dark';
    // A panel's own window is all panel: black in the dark shade, as it is without a case.
    if (!color || !['white', 'yellow', 'orange', 'red', 'pink', 'blue', 'green'].includes(color) || panel && shade === 'dark') return;
    root.case = color; root.shade = shade;
  } catch (_) { /* no storage: black */ }
})();
