/* The Edit menu's commands on what has the focus: the Tracks band (transport-ui.ts), or a side panel with something of
   its own to edit (the drum grid: SidePanel.edits), docked and focused, or alone in its own window. Each page (src/app.ts,
   src/panel-app.ts) says which, and both halves of the menu follow it:

   Duplicate, Split, Delete and Select All are NOTE's own items (src-tauri/src/menu.rs), which call the page of the window
   in front. watchEdits tells the menu which of them apply now, so one that would do nothing is grey.

   Cut, Copy and Paste are the system's, so that text fields keep them. For music WebKit makes them active when the page
   prevents the default of beforecut, beforecopy or beforepaste, and then sends cut, copy or paste to the page
   (connectClipboard). ⌘X, ⌘C and ⌘V pressed over music never get that far: the page's own key handlers take the key
   first, and a handled key never reaches the menu. */
export type EditName = 'cut' | 'copy' | 'paste' | 'delete' | 'duplicate' | 'split' | 'selectAll';
export interface EditTarget {
  /** It would do something now. */
  can(name: EditName): boolean;
  /** Do it, or say why not: true for either, so that a key it answers goes no further. */
  run(name: EditName): boolean;
}
/** Which of the menu's edits apply now; one left out is the main window's to say. */
export interface MenuEdits {duplicate?: boolean; split?: boolean; delete?: boolean}

export const TEXT_FIELDS = 'input,textarea,select,[contenteditable]:not([contenteditable="false"])';
export const inText = (doc: Document): boolean => !!doc.activeElement?.closest?.(TEXT_FIELDS);

/** Cut, Copy and Paste from the menu bar, for `target` (null: nothing here takes them, the system's stands). */
export function connectClipboard(doc: Document, target: () => EditTarget | null): void {
  for (const name of ['cut', 'copy', 'paste'] as const) {
    // Text is the system's: a focused field, or words selected on the page.
    const here = (): EditTarget | null => inText(doc) || (name !== 'paste' && String(doc.getSelection?.() || '')) ? null : target();
    doc.addEventListener('before' + name, event => { if (here()?.can(name)) event.preventDefault(); });
    doc.addEventListener(name, event => { const at = here(); if (at?.can(name)) { event.preventDefault(); at.run(name); } });
  }
}

/** How long after a press, a key or a change the menu is told (they come in bursts). */
const SETTLE_MS = 80;
/** Tells the menu bar which edits apply: `now` read again after each press, key, move of the focus or change (`follow`),
    and sent when it differs from what was sent last. */
export function watchEdits(o: {document: Document; now(): MenuEdits; send(edits: MenuEdits): void; follow(fn: () => void): void}): void {
  let sent = '', timer: ReturnType<typeof setTimeout> | null = null;
  const tell = () => {
    timer = null;
    const edits = o.now(), key = JSON.stringify(edits);
    if (key !== sent) { sent = key; o.send(edits); }
  };
  const soon = () => { timer ??= setTimeout(tell, SETTLE_MS); };
  for (const type of ['pointerup', 'keyup', 'focusin', 'focusout']) o.document.addEventListener(type, soon, true);
  o.follow(soon); soon();
}
