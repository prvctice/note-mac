# Technical release procedure

Use the [Mac build guide](docs/release/BUILD.md) to package NOTE for macOS and the
[plug-in guide](plugins/instrument/README.md) to build NOTE Instruments. The commands below
build and preview the web player and the Mac app’s front end locally. They do not publish anything.

## Build and verify

Complete the [source setup](README.md#build-from-source) and run `npm test`.
Run `npm run fetch:media` to include the Signal, Shimmer and Blue Hour clips for local playback.
To build without them, add `--without-media` to each build command: Signal and Shimmer then use stills, and Blue Hour does not open.
Check the [media terms](scenes/signal/assets/CREDITS.md) before distributing a build.

```sh
# Build the Mac app’s front end in artifacts/desktop-frontend/
node scripts/build-release.mjs --desktop --base=/

# Build and serve the web player at http://127.0.0.1:8080/note/
node scripts/build-release.mjs --play --base=/note/ --out=dist/play --download=https://prvctice.com/note/download/
node scripts/serve-play.mjs dist/play/site --base=/note/
```

The `--download` URL sets the web player’s **Get the app** link. Omit it to hide the link.
`--no-live-cameras` leaves out Signal and Shimmer’s **Live** source, for a site whose content security policy does not allow the camera providers.
The builder checks the desktop protocol, compiles TypeScript and WebAssembly, and generates
any missing Cumulus cloud templates. TypeScript compiles to JavaScript beside each source file.
Only the compiled scripts ship. The builder uses the nearest `node_modules/typescript` or the
path supplied by `--typescript` or `NOTE_TYPESCRIPT`. Each build prints its content-derived
release ID and writes `site/`, `manifest.json`, and `headers.json` to its output directory.

Publish only the files listed in the manifest beneath `site/`. Do not sync the working tree. Both products ship the synthesized stock instruments. The release builder follows scene dependencies and excludes development files and filesystem metadata.

### Runtime references

The builder starts from its allowlist and follows what shipped JS/HTML/CSS actually loads: static and dynamic `import()` with literal specifiers and `new URL('<literal>', import.meta.url)` (resolved against the module), plus literal `fetch()`/loader paths, `assets/…`, `scenes/…` and asset-extension strings (resolved against the page, then the file). Whole-line and block comments are ignored. Paths composed at runtime (`'assets/scenes/'+id`) are printed as folders with their published file count and are never included wholesale; those files stay on the explicit list. References into `tests/`, `docs/`, `versions/`, `artifacts/`, `demos/local/` and similar are reported and never published. A reference with no source file stops the build. `--list` prints the file set and this report without writing a release.

`verify-release.mjs` rescans every published JS/HTML/CSS file and fails with `file:line` for any module or asset reference that is not in the package, and for any referenced folder with no published files. The verifier recognizes filenames written inside exported sessions. It also recognizes the optional web engine hook on desktop. Absolute URLs are not checked. Run `node tests/release-references.mjs` after changing either script.

Every JavaScript and stylesheet reference gets the same content-derived version, including nested modules and dynamically loaded styles. The release ID covers the generated service worker, including its offline file list. Verify hashes immediately before upload. Security headers are configuration outputs, not scripts; apply them at the eventual hosting layer. Do not publicly upload the manifest, headers file, or local test harness as app assets.

## Install and offline play

`manifest.webmanifest` (icons in `assets/icons/`, rendered from the logo by `node scripts/render-app-icons.mjs`) makes NOTE installable; `index.html` carries the iOS tags and `viewport-fit=cover`, and the casing widens by `env(safe-area-inset-*)` (zero on desktop, so desktop layout is unchanged).

`sw.js` gives offline play. The builder stamps it with the release ID and a precache list with subresource integrity: entry pages, the module entry `src/app.js` and every module it imports statically (`bootModules`: what a page evaluates before it plays, so the reload after a first, uncontrolled visit boots offline), the app scripts (`src/`), styles (`styles/`) and page-script scenes, icons, tray posters, and the opening scene (Constellation) with the shared-pool renderer, following module imports only. Ordinary assets have a 2 MiB precache limit. The interface core has a 4 MiB budget and the Play audio engine has a 16 MiB budget. Play also precaches the bundled instrument definitions under the versioned URL the host requests. The worker carries integrity hashes for versioned scripts, stylesheets, WASM modules and Play instrument definitions. At runtime, `?v=` URLs are cache-first, other same-origin GETs under `/note/` are stale-while-revalidate, navigations are network-first with the cached entry page as the offline fallback. Range requests, video/audio elements, `api/`, `__checks/`, POSTs and other origins are never cached. Integrity makes an install during a half-finished upload fail and retry later rather than cache mixed files. `verify-release.mjs` checks the stamp, every precache entry and its integrity, that the entry's whole static graph is precached, that every published script and stylesheet has a matching versioned integrity, and the manifest icons.

### Update lifecycle

Files keep stable paths and a release is told apart only by its `?v=<id>` query, so after a deploy the server answers an old page's `main.js?v=<old>` with the new bytes. The worker makes each release atomic per page:

1. **One cache per release, keyed with the query.** `note-shell-<id>` holds that release's entries under their full `?v=<id>` URLs. A `?v=<id>` request is answered from that release's cache whichever worker handles it, so a page of the new release loaded through the old worker gets the new release's precached files, online or not.
2. **Integrity on the network.** When a worker fetches its own release's versioned file (a lazily loaded scene module, say), the request carries that file's integrity. If a later deploy has already replaced it, the worker answers 409 with `X-Note-Stale: 1` and posts `note-stale` to the page; `scene-notice.js` (which also compares the live index's release with the page's) then shows "NOTE has been updated. Reload to open this scene.", whose Reload asks a waiting worker of the served release to take over and reloads. The page never runs a mix of releases. Another release's versioned file passes through from the network and is never written into this release's cache.
3. **No take-over of open pages.** A new worker installs beside the old one and waits (no automatic `skipWaiting`, no `clients.claim`). It activates when every page of the old release has closed, or when a fresh page of its own release is the only page open: `startup.js` posts `{type:'note-activate', release}` after registering, when a new worker finishes installing and when the page becomes visible again, and the waiting worker calls `skipWaiting` only if the release matches and that page is the only window in scope (it looks again for about a second first, since a tab closed a moment ago can still be listed). In practice: reload a single NOTE tab after a deploy and it loads the new release at once (its HTML comes from the network) and hands the new worker control; with several tabs open, the old ones keep their release until they close.
4. **Old caches go on activate.** By then no page of an older release is open, so `activate` deletes every other `note-shell-*` cache. An install that finds its cache deleted underneath it fails and retries.

Unversioned files (images, demo data, meshes) are shared by path between releases and remain stale-while-revalidate; they are content, not code, and may come from either release during the overlap. The unbuilt worker (`?sw=1`) is network-first and still takes over at once. `tests/offline-shell.mjs` runs the real `sw.js` through two simulated releases and asserts that no page receives another release's script.

`startup.js` registers the worker only when its `sw.js` reference carries a release version, so an unbuilt checkout never keeps one; `?sw=1` tries the network-first dev worker locally, `?sw=0` removes the worker and its caches anywhere.

Deploying: upload `sw.js` with the entry HTML, last. Serve `manifest.webmanifest` as `application/manifest+json` (S3 may guess `application/octet-stream`; browsers still accept it, but set it explicitly). The CSP is unchanged: `worker-src 'self' blob:` covers the worker and `default-src 'self'` covers the manifest. Rolling back to a release built before `sw.js` existed leaves installed workers in place; that is harmless (navigations go to the network first and other release ids miss the cache), and a later release with `sw.js` replaces them.

## Hosting contract and rollback

- Serve HTML, JS, CSS, JSON, SVG, FLAC and text licenses with the correct MIME types. Use gzip/Brotli for text, not already-compressed FLAC.
- Apply the settings in `headers.json`. Both builds block geolocation access and allow same-origin camera and MIDI access. The web player blocks microphone access. The desktop front end allows same-origin microphone access.
- Use HTTPS in production. Localhost's secure-context exception is for development only.
- Start with `Cache-Control: public, max-age=0, must-revalidate`. The current layout uses stable file paths plus release queries, so **do not set year-long immutable caching** on those paths. For longer CDN caching, first move whole releases beneath versioned paths and test that routing.
- Upload assets before entry HTML; invalidate changed HTML/JS/CSS at the CDN when it is configured. Test a returning visitor with an old tab as well as a fresh visitor.
- Keep the previous complete release folder and its header configuration. Roll back by restoring its full manifest, entry HTML, and headers, then invalidating the same paths. Avoid deleting assets needed by still-open tabs during an update.
- Browser settings are scoped to the origin. Pages under different paths on the same origin share local storage.
- Monitor availability and asset transfer costs. The web player runs without an application server.

## Local checks

See the [testing guide](docs/testing.md) for the scope of `npm test`, `npm run test:ui`
and `npm run test:full`. For the web player, check that you can [save and reopen a
`.notesong` file](docs/web/WEB-SAVE.md) and [export MIDI](docs/web/WEB-EXPORT.md).
Test the Mac app’s local song library and audio exports separately.
Physical-device checks are in [device acceptance](docs/device-acceptance.md).
