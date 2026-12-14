/* This page's release id. The release builder (scripts/build-release.mjs, stampVersions) versions every script URL it
   ships with the release's 16-hex id, the entry tag and each import specifier alike (`src/app.js?v=<id>`,
   `'./core/release.js?v=<id>'`), so a module's own import.meta.url names the release it belongs to whatever loaded it.
   A working copy's modules carry no id (or a hand cache tag on a tag), so they name none. Import-only, definitions only. */

/** The 16-hex release id in a URL's `?v=`, else ''. */
export function releaseOf(url: string): string {
  return (/[?&]v=([0-9a-f]{16})(?:[&#]|$)/.exec(url) || [])[1] || '';
}

/** The release this module (and so the page) came from: a built release's id, else 'dev' (takes, session.json, exports). */
export function appRelease(url: string = import.meta.url): string {
  return releaseOf(url) || 'dev';
}
