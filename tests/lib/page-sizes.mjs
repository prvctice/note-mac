// The real desktop page sizes (usability stage D). The app's main window has no native title bar: the page covers the
// whole window and draws its own 32 px title strip at the top (src/ui/home/title-strip.ts; the fake host's desktopPath
// asks for it with ?strip=1, as the app does), so the page is the window and the instrument lays out in the page less
// the strip. Every headless layout test and picture uses these sizes, named by their window ("1440×900 window").
// The website's sizes are its own (no strip).
//   import {DESKTOP_PAGES, pageOf, windowName, STRIP} from '../lib/page-sizes.mjs';

/** The page's own title strip: the height above the instrument. */
export const STRIP = 32;

/** The desktop windows tested, smallest first: the minimum (960×680), 1280×800, the default (1440×900), a zoomed
    window on a 14-inch MacBook (about 1512×949), a 16-inch MacBook's (1728×1117), and a 2560×1440 display. */
export const DESKTOP_PAGES = [
  {window: '960x680', width: 960, height: 680},
  {window: '1280x800', width: 1280, height: 800},
  {window: '1440x900', width: 1440, height: 900},
  {window: '1512x949', width: 1512, height: 949},
  {window: '1728x1117', width: 1728, height: 1117},
  {window: '2560x1440', width: 2560, height: 1440},
];

/** The page a window size names: '1440x900' → the 1440×900 page. */
export function pageOf(size) {
  const s = String(size).replace('×', 'x');
  const known = DESKTOP_PAGES.find(p => p.window === s);
  if (known) return known;
  const [width, height] = s.split('x').map(Number);
  return {window: `${width}x${height}`, width, height};
}

/** The instrument's height in a page: the page less the strip. */
export const under = p => p.height - STRIP;

/** "1440×900 window". */
export const windowName = p => `${p.window.replace('x', '×')} window`;
