# Desktop QA runs in the background

The `scripts/test-desktop-*.mjs` drivers start `NOTE QA.app` dozens of times
per run, by spawning `Contents/MacOS/note-desktop` directly (never `open`).
Each launch used to become the frontmost app with a Dock tile and the
keyboard, because tao activates the app with `activateIgnoringOtherApps(true)`
when it finishes launching and registers it as a regular app. A QA launch
stays out of the way of whoever is using the Mac (`src-tauri/src/background.rs`).

## What a QA launch does

A launch is QA when `NOTE_DESKTOP_QA_DIR` is set or the executable belongs to
the QA bundle (`com.prvctice.note.qa`), the same test `starts_with_sound` uses.
`NOTE.app` itself (`com.prvctice.note`) ignores every `NOTE_DESKTOP_QA_*` variable
(`src-tauri/src/qa.rs`). Use a QA or preview bundle.
Unless `NOTE_DESKTOP_QA_FOCUS` is set, it:

- **is an accessory app.** `ActivationPolicy::Accessory` is set on the built
  app before `run`, so tao applies it inside `applicationDidFinishLaunching`
  and the app is never a regular Dock app. The QA bundle's Info.plist also
  carries `LSUIElement` for the moment before that. (tao would reset an
  LSUIElement app to Regular without the policy.)
- **does not activate at launch.** `activate_ignoring_other_apps(false)`: it
  activates only if no other app is active, which never happens while
  someone is working.
- **creates its window hidden and unfocused**, then orders it in *behind*
  every other window (`orderBack:`). That call changes neither the key window
  nor the active app. The window is never hidden or minimized, because both
  stop WebKit's animation frames.
- **keeps rendering while covered.** WebKit treats an occluded window's page
  as hidden and stops its animation frames. A scene run on a locked Mac got none, even with background throttling disabled. Background
  QA turns off the WKWebView's window-occlusion detection, a private WebKit
  setting that is applied only when WebKit answers to it. The window stays on
  a screen, so the display link behind `requestAnimationFrame` is still there.
- **ignores the pointer during automated runs** (`NOTE_DESKTOP_QA_AUTORUN`),
  so a stray click on the desktop behind it never activates it. A QA bundle
  opened by hand stays clickable.

Why Accessory, not Prohibited: Prohibited is documented as an app that "may
not create windows". A window that WebKit renders and tests drive is exactly
what QA needs. Accessory is the documented agent-app mode, and it matches
`LSUIElement`. Not activating at launch covers the rest.

The real `NOTE.app` is unchanged: a normal foreground app, with the same
Info.plist bytes and the same window config.

## Tests that take focus by design

- **`NOTE_DESKTOP_QA_FOCUS`** (`tests/desktop/focus.js`) waits for the real
  window to gain OS focus, which the agent gives it with computer use. That
  launch keeps the old foreground behavior: Regular app, activated, Dock
  tile. It takes the keyboard by design, so ask the person at the Mac first.
  No `npm` script sets it.
- **The `failure-ui` close phase** shows the real native save-failure dialog
  for inspection through the OS. It is not in `test-desktop-close.mjs`'s
  case list.

## One-time check (launches the app once)

```sh
node scripts/check-qa-background.mjs --app="artifacts/desktop/NOTE QA.app"
```

The script records the frontmost app and launches the QA bundle once the way
the drivers do, with a temporary `NOTE_DESKTOP_QA_DIR`. For about 5 s it
checks that the frontmost app never changes, that NOTE QA has no Dock tile
(LaunchServices type `UIElement`), and that animation frames keep advancing
with the page `visible` and unfocused (`tests/desktop/probe.js`). It then
quits the app and prints PASS, FAIL or INCONCLUSIVE (if someone switched
apps meanwhile). `--autorun` adds `NOTE_DESKTOP_QA_AUTORUN` as every driver
does. Before launching, it refuses a bundle that lacks LSUIElement or the
background window code.
