# The library's live state file

The running app writes `library-status.json` in the library root, next to the
`instruments/` folder (normally `~/Library/Application Support/NOTE/library-status.json`;
`NOTE_LIBRARY_DIR` moves it with the library). It says what the app made of each
instrument folder, for readers that cannot see the engine (the MCP server).

- Written by `Library::pump` (`rust/native-audio/src/library/mod.rs`, `status_document`)
  whenever the listing changes, as a whole file (written to `.library-status.json.tmp`,
  then renamed), so a reader never sees half a file.
- Absent until the app has run once with this build; stale when the app is not running
  (`written` says when).

```json
{
  "format": "note.library-status/1",
  "revision": 42,
  "written": 1794780334097,
  "instruments": [
    {
      "id": "phase-77",
      "name": "Phase 77",
      "stock": false,
      "origin": "builder",
      "state": "playing",
      "loaded": true,
      "generation": 18,
      "reason": null,
      "errors": [],
      "warnings": []
    }
  ]
}
```

| Field | Meaning |
| --- | --- |
| `format` | Always `note.library-status/1`; a reader refuses another. |
| `revision` | The listing's revision; it moves on every change. |
| `written` | When the file was written (ms since 1970). |
| `stock` | A suite instrument that ships with the app (no folder). |
| `origin` | `recording`, `builder` (note-mcp) or `import`. |
| `state` | `loading` (being read or installed), `playing` (loaded and bound: it plays now), `parked` (checked and ready; nothing uses it, so it holds no recordings and loads when a track or the player uses it), `last-good` (its latest files were refused; the previous good version plays on), `refused` (it cannot play; see `reason`). |
| `loaded` | Holds an engine slot and its recordings now. |
| `generation` | The installed version number (null before the first). |
| `reason` | The app's own plain sentence for a `last-good` or `refused` state, else null. |
| `errors`, `warnings` | `{file, path, message}`: the file, the JSON path (or null), and the message. |

The library is not capped: any number of instruments are listed; only the ones in use
(the open song's tracks, the player's selection, the song's drum kit, a moment's
audition) are loaded (`rust/native-audio/src/control/residency.rs`).
