/* Help's "Show the guide again" (src/ui/panels/help-panel.ts): the first-run guide (src/ui/first-run-guide.ts) runs in the
   main window; a Help popped out into a window of its own asks the main window over the panel bridge ('guide', start).
   Its own module, so a panel's window (which has no store) never loads the guide. */
import {bridgeClient} from './panel-bridge.js';

let here: {start(): void} | null = null;
/** The main window's guide registers itself. */
export function guideIsHere(guide: {start(): void}): void { here = guide; }
/** Run the guide from step 1: here, or in the main window. */
export function replayGuide(): void { if (here) here.start(); else bridgeClient('guide').ask('start'); }
