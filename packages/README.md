# NOTE Toolkit

Open the gallery, move a fader or try a new palette, then choose **Code** to take just that example.
Each built folder works on its own. The web modules use standard JavaScript imports and have no runtime npm dependencies.

| I want to… | Copy from the build | Start here |
| --- | --- | --- |
| Make a panel with NOTE controls | `ui/` | [Component library](ui/README.md) |
| Pick readable colors or generate a palette | `color/` | [Color system](color/README.md) |
| Play the instruments or render stereo samples | `audio/` (optional build) | [NOTE Audio](audio/README.md) · Glimmer for JavaScript |

## Using a built copy

The [build instructions](#building-from-the-note-source-tree) produce the gallery and standalone folders.

Open `index.html` directly in Chrome to explore the gallery. It works offline.
For your own page, copy the folders you need beside your HTML and serve that directory on localhost or HTTPS.
For example, run `python3 -m http.server 8000 --bind 127.0.0.1` there and visit
[localhost](http://127.0.0.1:8000/). Use a module script for the examples. Each folder has its own README.

Keep the folders intact. You can also install them from disk with npm, for example
`npm install ./ui ./color`, then import `@note/ui`, `@note/ui/style.css` and `@note/color` in a bundler.
The names refer to these local packages. Copy the audio assets to your public directory if your bundler
doesn't preserve URLs relative to modules.

## Building from the NOTE source tree

Run these commands from the repository root with Node 22 or newer. The optional build tools install under
`packages/`. You can skip the desktop setup entirely.

```sh
npm ci --prefix packages
npm run build:parts
npm run test:parts
```

This replaces `dist/parts/` with the gallery, UI and color folders. For the full toolkit, install Rust and run

```sh
rustup target add wasm32-unknown-unknown
npm run build:parts -- --audio
npm run test:parts -- --browser
```

The browser checks use Chrome. They test a temporary copy of the output, including the code in the gallery.
Audio builds also test live playback in muted Chrome and offline rendering in Node.
For fast local iteration, add `--wasm=/path/to/engine.wasm` after `--audio` to reuse a web engine built from the same source.

## Editing the source

- `packages/ui/index.js` exposes controls from `src/ui/kit.ts`. Styles come from `styles/kit.css` and the shared design tokens.
- `packages/color/index.js` uses the shared rules in `src/ui/palette.ts`. The app supplies saved preferences through `src/ui/note-deal.ts`.
- `packages/audio/index.js` wraps `src/web/engine-session.js`. The stock instruments live in `rust/instrument/suite/`, with the browser target in `rust/browser-audio/`.
- `packages/gallery/` contains the examples. The build uses the same modules it writes to the output.

NOTE is GPL-3.0-or-later. Keep the license, notices and matching source with redistributions.
The notices cover the wider project. The gallery bundles the modules for offline use.
