/* The website's one door to the desktop app: "NOTE on the web" (src/ui/web-about.ts), opened by the rail's Download key
   and by any control whose work only the app can do (Sound's Builder Download key, the drums' own sounds and kits). Its
   opener is set once that plate exists (src/app.ts); elsewhere (the desktop app) there is none. Quiet by design: the
   control stays where the app shows it and leads here, it does not advertise. */
let opener: (() => void) | null = null;
/** The plate's opener (null: none, as in the app). */
export function setGetApp(open: (() => void) | null): void { opener = open; }
/** Open the plate: whether there was one to open. */
export function openGetApp(): boolean { if (!opener) return false; opener(); return true; }
