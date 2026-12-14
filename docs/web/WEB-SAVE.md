# Song files in the browser

In Tracks, choose **⋯ → Save song as file…** to download a local `.notesong` copy. **⋯ → Open song file…** reads one from the device. The browser and desktop app share this format. The web accepts song archives up to 64 MiB. NOTE opens a song in the current tab, so save a copy to keep changes between visits.

| Action | Mac shortcut | Windows or Linux shortcut |
| --- | --- | --- |
| Open song file | ⌘O | Ctrl+O |
| Save song as file | ⇧⌘S | Ctrl+Shift+S |
| Export MIDI | ⌥⇧⌘E | Ctrl+Alt+Shift+E |

The rail shows **Not saved** after an edit and **Saved** after opening a song or starting a download of its current version. Clicking the rail label downloads a copy. If there are unsaved changes, opening another file asks for confirmation and closing or reloading the tab asks the browser to show its leave warning. Cancelling the picker, cancelling the confirmation, or choosing an invalid archive keeps the current song.

The web host advertises `songFiles` for open and download. The desktop song library uses a separate `songs` capability. MIDI export remains available in the same menu. Audio, video, stems and editable DAWproject exports are in the desktop app.

## Checking the file workflow

With the web WASM assets built, run `node scripts/build-ts.mjs`, then `node tests/web/web-save.mjs` and `node tests/web/song-files-ui.mjs`. The browser test uses private Chrome and a temporary downloads folder. Pass `--keep` to retain both archives for a native reopen.
