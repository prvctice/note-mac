# Mixer racks: protocol and data model (for the Mixer screens)

Every Mixer strip — the tracks, Drums, Master and the song's shared channels — has its own **rack**: a chain of up to eight effect **units** the
player adds from a menu, reorders, switches off, removes and turns knob by knob; or loads by name from a **saved chain**.
The engine half is built (desktop protocol **version 33**, which also carries the Sound square's own fields). This page is what the screens need. Types are generated in
`src/platform/protocol.generated.ts`; the fake host (`tests/lib/fake-desktop.mjs`) answers every command;
`tests/desktop-ui/mixer-rack-protocol.mjs` is a worked example of the calls.

## Where a rack plays

- **Track**: instrument (its own attitude and environment, as today) → **rack** → the song room. A track with a rack
  plays through its own sound slot (its input bus), so its rack hears that track alone. The strip's existing EQ, pan and
  fader sit *before* the instrument's chain in this engine (they always have), so they are before the rack too.
- **Drums**: drum machine → its kit chain → **rack** → the drums' fader and pan.
- **Shared channel**: what the strips send it → its low cut → **rack** → its fader and pan → the mix (docs/gain-staging.md).
  A track that sends to one plays through its own sound slot, as one with a rack does.
- **Master**: mix → master EQ and level → **rack** → make-up gain → the output's true-peak limiter (always last).
- The Mixer's meter and live spectrum of a track with a rack read *after* the rack (what the strip plays). Drums and
  Master already read after it.

## Messages (page → engine)

`{type: 'rack', action: RackAction, gesture?: number | null}` → reply `RackState` (every strip afterward).
Client helper: `desktopRack(action, gesture)` in `src/desktop/client.ts` (also `NoteDesktop.rack`).

`strip` is `{kind: 'track', track: 0..3}`, `{kind: 'drums'}`, `{kind: 'master'}` or `{kind: 'shared', track: id}` (a shared channel, by its id). Units are named by `id`
(stable while they move); positions count from the top (0).

| action | fields | does |
| --- | --- | --- |
| `add` | `strip, type, at?` | the menu's unit of `type` at `at` (absent: the end), with its rack default |
| `remove` | `strip, unit` | removes it (its tail rings out) |
| `move` | `strip, from, to` | reorders |
| `setOn` | `strip, unit, on` | off = bypassed (click-free; a reverb/echo rings out) |
| `set` | `strip, unit, param, value` | one parameter (`param` is the key: `rate`, `bands.0.gain_db`), clamped |
| `setOption` | `strip, unit, option, value` | one of the option's `choices` (`stages`, `cabinet` …) |
| `load` | `strip, chain` | fills the rack with a saved chain's units (by id) |
| `saveAs` | `strip, name` | writes the rack as the player's chain (`<library>/chains/<id>.json`) |
| `clear` | `strip` | removes every unit |
| `shared` | `edit` | one edit of the shared channels (below) |
| `volume` | `strip, points, revision` | replaces the strip's volume lane: `[beat, gain]` points, none to clear it; refused when the song is past `revision` |
| `lane` | `strip, to, points, revision` | the same for another control: `to` is `pan`, `reverb`, `lowCut`, `send<id>` or `fx:<unit>.<param>`, each point's value a place from 0 to 1 along the control's travel (docs/gain-staging.md) |
| `readChains` | (none) | reads the player's saved chains again (after a chain file was imported, renamed or deleted: `src-tauri/src/library_files.rs`); no strip changes |

`edit` is `{kind: 'add'}`, `{kind: 'remove', id}`, `{kind: 'rename', id, name}`,
`{kind: 'set', id, control: 'level' | 'pan' | 'lowCut', value}` (dB, −1 to 1, Hz), `{kind: 'mute' | 'solo', id, on}` or
`{kind: 'send', id, strip, value}` (what a track or the drums send, 0 to 1). A new channel is "Shared N", with no sends.
Mute and solo are not undo steps, as a track's are not.

**Gestures (undo).** Every edit is an undo step of the song (⌘Z). A knob drag sends all its `set`s with one
`gesture` number and becomes one step; use a fresh number per drag (e.g. `nextGesture()` from
`src/drums/drum-client.ts`, as the drums' strip does). Structure edits need no gesture. Coalesce a drag as the drums'
strip does (`sendDrums` in `src/ui/panels/mixer-panel.ts`): one request in flight, the newest value sent when it
answers. Each `set` the engine takes glides there with the parameter's own glide.

**Errors** come back as plain sentences to show as they are, e.g. "A strip holds 8 effects. Remove one to add another.",
"That is more than one strip can run. Remove one, or use a lighter one.",
"That is more than the engine can run at once: every rack together would need 500 of 480. Remove an effect from
another strip first."

```js
const T0 = {kind: 'track', track: 0};
await desktopRack({kind: 'add', strip: T0, type: 'phaser'});
const g = nextGesture();                              // one per drag
for (const v of dragValues) await desktopRack({kind: 'set', strip: T0, unit: 'phaser', param: 'rate', value: v}, g);
await desktopRack({kind: 'setOn', strip: T0, unit: 'phaser', on: false});
await desktopRack({kind: 'load', strip: {kind: 'master'}, chain: 'master-tape-glue'});
```

## State (engine → page)

State lane `racks` (`snapshot.racks`), also the reply of every `rack` message:

```
RackState {revision, strips: RackStripView[], shared: SharedChannel[], menu: RackMenuGroup[], chains: RackChainInfo[],
           maxUnits: 8, stripBudget: 160, sessionBudget: 480, sessionCost, notice}
SharedChannel {id, name, level?, pan?, lowCut?, mute?, solo?, sends?: {track0: 0.4, drums: 0.2}}
RackStripView {strip, chain (saved chain id) | null, name | null, changed (edited since loaded), cost, units}
RackUnitView {id, type, name ("Room reverb"), on, cost, options: RackOption[], params: RackParam[]}
RackParam {key, id, label, unit, min, max, default, value, text ("0.4 Hz"), display, front (0..4 | null), glide}
RackOption {name, value, choices}
RackMenuGroup {name, units: [{type, name, cost}]};  RackChainInfo {id, name, description, builtin, units, cost}
```

- `strips` are the tracks, the drums, the master, then the shared channels in the order of `shared`. Absent fields of a
  shared channel are at rest (0 dB, centre, off).
- The meters lane carries `shared` while metering: each channel's peak, rms and its units' reductions.
- `params` come with the **front** ones first, in order (`front` 0,1,2…); the rest (`front: null`) go behind ⋯.
- `text` is the value as the unit shows it; `display` says how to show a value the page computes while dragging:
  `{kind:'hz'}` "0.4 Hz"/"4.5 kHz"; `{kind:'seconds'}` "2.1 s"; `{kind:'ms', scale}` value×scale "20 ms";
  `{kind:'db'}` "+2.5"/"−1.0"; `{kind:'ratio'}` "3:1"; `{kind:'percent', from, to}` 0–100 across from→to;
  `{kind:'plain', suffix}` "12 bits". `min`/`max` are the knob's ends in the engine's unit.
- `default` is the menu's value (a double-click goes back to it).
- `notice`: a rack a song brought that could not play (e.g. over the session's budget), in words.
- `cost` / `sessionCost` are bus chain units (6.25 ns per frame each).

## The menu and front controls (one table: `rust/instrument/src/rack.rs`)

| group | type → name | front controls (label: parameter) |
| --- | --- | --- |
| Level and tone | `eq` EQ | Low · Mid · High: the gains of its first low shelf, peak and high shelf (an EQ without one gets it at 0 dB; the menu's: 100 Hz, 1 kHz, 5 kHz; its 12 kHz Air shelf is behind ⋯) |
| | `compressor` Compressor | Squeeze: ratio · Attack · Release · Gain: make-up |
| | `limiter` Limiter | Ceiling · Push: gain into it · Release |
| Color | `saturation` Saturation | Drive · Tone · Output · Mix |
| | `tape` Tape | Drive (0–100) · Wow · Flutter · Tone: high loss (hiss is behind ⋯, off) |
| | `amp` Amp | Drive · Bass · Middle · Treble |
| | `crush` Crush | Rate · Bits · Jitter · Mix |
| Movement | `phaser` Phaser | Rate · Depth · Feedback · Mix |
| | `flanger` Flanger | Rate · Depth · Feedback · Mix |
| | `chorus` Chorus | Rate · Depth · Spread · Mix |
| | `tremolo` Tremolo | Rate · Depth · Shape · Spread |
| | `rotary` Rotary | Speed · Doppler · Width · Mix |
| | `envelope_filter` Envelope filter | Sense · Range · Peak · Mix |
| Space | `delay` Delay | Time · Feedback · Tone · Mix |
| | `plate` Plate | Decay · Pre-delay · Tone · Mix |
| | `spring` Spring | Decay · Tone · Drive · Mix |
| | `reverb` Room reverb | Size · Decay · Pre-delay · Mix |
| | `width` Width | Width · Mono bass · Mix |

Options with choices: phaser `stages` 4/6/8; amp `cabinet` combo/suitcase/bass/none; spring `springs` 2/3; flanger
`through_zero`; envelope filter `shape`; crush `filter` none/sampler; saturation `curve`, `oversampling`; compressor
`detector`. A saved chain may also carry Level (`gain`), Ensemble, Noise floor, Transient, Motion and Dynamic EQ units
(they show the same way; the menu does not add them).

Rack defaults (as the menu adds a unit): every value written; tape hiss −120 dBFS (the block's minimum) and every
noise off; Phaser audible and slow (0.4 Hz, mix 50); Limiter transparent (−1 dB ceiling, no push); Plate mix 22.

## Limits

- 8 units a strip; a strip's rack costs at most **160** units; every rack together at most **480** (an off unit
  counts: it may be switched back on).
- Measured (`callback_cost strings-bass 20`, 256-frame callbacks at 48 kHz, back-to-back on a loaded Mac,
  load ≈10; mean of the callback's share of its budget): no racks 13.3–13.5 %; a typical song (Phased seventies on
  Track 1, Master: tape glue) 17.6–17.8 %; six racks of eight units (420 units, four playing tracks, drums, master)
  52.5–53.9 % against 40.6–43.0 % for the same racks with every unit switched off (the racks' own work ≈ 0.65 ms of a
  5.33 ms callback). Worst cases under that load: see the build report.

## Tails, bypass, remove

- **Off (bypass)**: a 20 ms crossfade. A reverb, plate, spring, delay, chorus or rotary stops hearing new sound but
  **rings out** its tail while the dry signal returns to full; other units crossfade to their dry signal. Once fully off
  (and rung out) the unit costs nothing. Back on: a non-ringing unit starts from a clean state.
- **Remove, add, move, option, load, clear**: the whole new rack is prepared off the audio thread and crossfaded in
  over 20 ms; the old rack keeps playing its tails out (so a removed reverb **rings out** too).
- **Values** glide with each parameter's own glide (`glide`).

## The song

Racks are part of the song: `LoopData.racks` (`SongRacks {tracks: (Rack|null)[], drums?, master?}`,
`Rack {chain?, name?, edited?, units: RackUnit[]}`, `RackUnit {type, id, on?, options?, values}`), format **version 7**.
A song with shared channels adds
`SongRacks.shared: SharedChannel[]` (each with its `rack`), and one with lanes other than volume adds
`SongRacks.lanes: {'<strip>:<to>': [beat, place][]}` beside `volume`; both are **version 10**. A lane goes with its track, its effect or its shared channel. A song without effects saves exactly as before (no `racks`, its old version). Racks and sends move with their tracks when a track
is removed; a duplicated track sends what its original does; each track owns its own. The export plays them.

## Saved chains

`note.chain/1`: `{format, id, name, description?, units: [block with plain numbers, "on"?: false]}`. Shipped (at most four named units each, no level
trim, no flat EQ; each within 1 dB of the character it was made from: `rust/instrument-lab/examples/rack_chains.rs`):
Phased seventies (Saturation, Phaser, EQ), Worn cassette (Saturation, Tape with no hiss, Compressor, Width), Warm tube
studio (Saturation, Compressor, Saturation, EQ), Seventies plate (Plate), Spring tank (Spring), Small wood room (Room
reverb), Master: tape glue (Compressor, Tape, Limiter), Master: clean and loud (Compressor, Limiter). The player's own: the library's
`chains/` folder. The MCP server lists, reads and writes them (`list_chains`, `get_chain`, `put_chain`). The Mixer's
chooser renames, deletes (to the Trash), exports and imports them as `.notechain` files (protocol 38); a strip keeps its
own copy of the units, so no song changes.
