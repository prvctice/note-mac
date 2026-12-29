/* The website's one door to the desktop app: NOTE's site, in a new tab, so what is being played stays. The rail's NOTE
   mark and Download key go there, and so does any control whose work only the app can do (Sound's Builder Download key,
   the drums' own sounds and kits, the Mixer's effects, the exports). src/app.ts sets it on the website; elsewhere (the
   desktop app) there is none. */
let opener: (() => void) | null = null;
/** The way there (null: none, as in the app). */
export function setGetApp(open: (() => void) | null): void { opener = open; }
/** Go there: whether there was a way. */
export function openGetApp(): boolean { if (!opener) return false; opener(); return true; }
/** The site's address: the play build's <meta name="note-download">, else NOTE's own. */
export function siteAddress(doc: Document): string {
  const v = doc.querySelector<HTMLMetaElement>('meta[name="note-download"]')?.content?.trim();
  return v && /^https?:\/\//i.test(v) ? v : 'https://prvctice.com/';
}
