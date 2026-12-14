# The web engine's speed: nothing allocated on the audio thread, songs that keep up

The browser runs the whole engine on the AudioWorklet's one thread: the
page's batches (the song's notes, key-ups, cancels, clicks), the player's
keys and pedal, the pull and the service all happen inside `process()`,
which has **2.67 ms** for a 128-frame quantum at 48 kHz. This step made
that thread allocation-free, measured what songs cost in WebAssembly, and
extended the web's overload relief to songs. Branch `web/engine`, after
019dd91e.

## 1. Nothing allocated on the audio thread

### Where it allocated

A counting allocator with a backtrace per allocation (a throwaway test,
not kept) over the song-and-player run below found, per call: the note
bus (`NoteBus::begin` building a fresh `VecDeque` of steps, `Emit`
cloning its subscriber list and collecting the calls, every
`prepend(vec![..])`, a new `Rc` group per pitch lit afresh and a new `Rc`
light per press), the transport queue (an `Rc` per entry, its weak-reference
map, a cancellation's kept list and a new list per commit, and
`note_owner`'s `format!("loop:{track}")` plus the owner's own `Vec<u16>`),
the voice session (`Session::commit`: an `Rc<RefCell<Voice>>` and a map
node per voice), and the web session's own books (a map node per sounding
voice and per queued note, each voice's timer list, the service's list of
due voices, a mono voice's instrument name as a `String`, the pedal's and
`release_all`'s lists taken out of the track).

Before: song note-on 5.3, key-up 7.6, cancel 5.1 allocations a call;
the player's play/release about 12.7; service 3.8 a call when a voice
ended (`rust/web-session/tests/allocations.rs`, 019dd91e).

### What changed (shared code, one copy, both hosts)

| Where | Was | Now | Made ahead | At capacity |
|---|---|---|---|---|
| `note_core::transport::TransportQueue` | `Rc<RefCell<Vec<Rc<Entry>>>>`, `BTreeMap<u32, Weak<Entry>>`, `BTreeMap` of cancellations | lists of plain entries in a pool with holder counts (the shared `Rc` list), each entry's identity a serial (the `Rc`), the live index `id → serial` (the weak map), cancellations in a `Vec` | `QUEUE_CAPACITY` = 512 entries per list, 2 lists (the queue's and one cancellation's), 4 cancellations | a list grows as the `Vec` did (one allocation); a third list (a cancellation inside a cancellation, the browser adapter's reentrancy only) is made. Nothing refused |
| `transport::Owner` | `Vec<u16>` | up to 22 UTF-16 units inline, a longer one on the heap; `note_owner` writes `loop:<track>` in place | every name the hosts make | a longer name (only a browser page's own owner names) allocates, as before |
| `note_core::note_bus::NoteBus` | fresh steps, groups and lights per operation | `NoteBus::operation()` + `begin_in(&mut op, command)`: a host keeps one operation and starts each command in its storage; lights and groups are `Rc` cells kept in pools, a cell nothing else holds (count 1) is reused (an operation still holding an old light or group keeps it out of reuse, so `Rc` identity means what it meant); `Emit` pushes its calls in place; `prepend` takes arrays | `max_voices + 8` lights and groups (each group room for 4 owners), the held registry the same, the operation `2·(max_voices+8) + 4·subscribers + 16` steps | a cell is made (one allocation), as before. Nothing refused |
| `note_audio_control::session::Session` | `BTreeMap<u32, Rc<RefCell<Voice>>>` | the live voices in id order in a `Vec` (binary search), their cells reused once nothing else holds them (`Voice::unused` fills the spares) | `2·N` voices (N = 96: the renderer's voices and as many ended but not yet cleaned up), N spare cells | the `Vec` grows / a cell is made (one allocation). Nothing refused |
| `note_sound_core::MonoVoice` | `instrument: String` | `Cow<'static, str>`: a stock instrument's id is borrowed; the desktop passes its custom ids owned, as before; `MonoVoices::with_capacity` | the web session: 96 | as before |
| `HeldNotes` | | `with_capacity` | | as before |
| `note_web_session::WebSession` (web only) | `BTreeMap`s of sounding voices and queued notes, `Vec::new` timer lists, `mem::take` of the pedal's and the keys' lists, a collected list of due voices | the same books in storage made ahead: sounding voices in id order with timer lists recycled from ended voices, queued notes in id order, the bus's kept operation, scratch lists | 192 sounding voices (4 timers each), 512 queued notes, 64 keys and held notes per track, 96 mono voices | as before (one allocation). Nothing refused |

No case refuses where it used to grow: every capacity is a point past
which storage grows exactly as before, never a limit. So nothing the
desktop can reach behaves differently; it only allocates less (its bus,
queue and session are the same types, built by the same constructors).

Iteration orders are kept where they are observable: sounding voices and
queued notes in id order (as the maps iterated), the queue's stable time
order and its `Array.filter` cancellation semantics (captured length, live
indices into the captured list, the commit replacing the list, nested
cancellations committing over each other).

### Proof

| Check | Result |
|---|---|
| `rust/src/transport.rs` `storage_made_ahead_answers_as_the_queue_it_replaced` | the old queue is kept as a test oracle; 300 random runs of 200 operations each (ids reused, owners nested by scope, nested and aborted cancellations, adds and drains inside a cancellation): every answer equal (`pop_due`, `contains`, `next_cancelled`, `len`, the live index's size) |
| `rust/src/note_bus.rs` `storage_made_ahead_answers_as_the_bus_it_replaced` | the old bus core (019dd91e) is kept as `rust/src/note_bus_reference.rs` (test-only); 240 runs, over 50,000 steps compared: random commands of every kind (on with given or built voices, off, release-all, drag, bend, pulses) on 6 pitches and 5 owners, caps 2/3/8/32, 0–2 subscribers, up to three operations in flight advanced in any order, some ready gates refused: every action equal (`Debug`), `held_voices` and every `voice_at` equal after every step |
| `render_hashes` | **152 of 152 identical** to `song-control-lift/after` (sha256 `7ff891bb…57a3fe`) |
| note-core | 508 → 512 pass: the same 508 and the 4 new tests |
| audio-control | 28 pass, the same set |
| native-audio (`--no-fail-fast`) | 471 pass, 1 fail, 11 ignored: the same set before and after (the fail is the known `bounce::tests::every_stock_kit_groove_sits_with_the_stock_piano`) |
| `web_session_parity.rs` | 14 pass, bit-identical |
| src-tauri | 102 pass, the same set |
| `cargo check --target wasm32-unknown-unknown` (note-core) | builds |
| `rust/web-session/tests/allocations.rs` `a_songs_scheduled_notes_and_cancels` | 9,000 quanta: two song notes every three quanta across four tracks (each a note-on and a key-up ahead), a cancel every 400, the player's four-note chord every 20 quanta on the armed track with the pedal down 150 of every 250 (past the bus's 32-voice cap, retriggers under the pedal), the armed track switched to the Bass (mono) halfway; up to 91 voices, 74 queued. **0 allocations** in 6,000 note-ons, 6,000 key-ups, 22 cancels, 3,672 player calls, 9,000 pulls, 9,000 services |
| `allocations.rs` `where_the_session_allocates` | every stock instrument: play/release **0** (was about 12.7 a call); asserted now |

A page's batch is the same calls (`song_on`, `song_off`, `click`,
`cancel_clicks`, `song_cancel`) applied together in one quantum, so it
allocates nothing either (beyond the message objects the page posts,
which are JavaScript's). Still allocating, by design and not on these
paths: a pad or knob move, the Sound square's first choice, an instrument
change (WEB-HOST.md, "The audio thread").

Output: `$NOTE_SCRATCH/tmp-ui-build/web-speed/{before,after}/`
(`results-*.txt`, `test-*.txt`, `render_hashes.txt`, `allocations.txt`).

### The intermittent native-audio failure

`control::audio_tracks::e2e::keys_and_voice_land_on_the_beat_at_every_buffer_step`
failed once in the last full-suite run (`web-song/final`: the clicks at
3.6 s missing, 15 of 16 recorded) and passed run alone. Run alone here 10
times at a load of about 4.5: **10 of 10 pass** (2 s each). It also passed
in both full runs of this step.

It is timing-fragile by construction, not a fault of this branch. The
test drives a simulated device clock from its own thread as fast as the
CPU allows (`Rig::step` renders and pushes input with no waiting), while
the take is written by a real thread, `note-audio-takes`, that polls every
3 ms (`writer.rs` `POLL`). The input reaches it through a record ring of
1,024 blocks (`capture.rs` `RECORD_BLOCKS`, 5.5 s of audio); when the ring
is full, blocks are dropped and the take gets zeros in their place
(`dropped_frames`, `RecorderEvent::Overflow`). A five-second take is
simulated in well under a second of wall time, so a writer thread starved
for that long (a full parallel suite, load 12) loses a stretch mid-take:
exactly a missing click in the middle, as seen. The branch's changes to
the native host since d29d0f1d
(`git log -p d29d0f1d..HEAD -- rust/native-audio/src rust/src/transport.rs rust/src/note_bus.rs`:
e688a5f9) are behaviour-identical refactors (the owner names through
`transport::note_owner`, the prebuilt start through
`transport::prebuilt_start`, the drum owner's constant) and touch nothing
in audio input or take writing. To make the test robust (not done here):
pace the simulated clock against the writer (wait while the ring is over
half full), or assert no `Overflow` event with a message that says so.

## 2. Songs that keep up

### How it is measured

`tests/web/engine-speed.mjs` (a measurement, not a pass/fail test): pure
Node, no browser and no audio device. The play build's engine
WebAssembly (`rust/browser-audio`, feature `desktop`, profile `web`,
`+simd128`) through the production session code
(`src/web/engine-session.js`), driven by the page's song control
(`src/web/control.js` over `note_core.wasm`) as `host.js` drives it: each
pump's ops as one batch, applied at the next quantum. Each quantum is
timed with `performance.now()` around the batch, the pull and the service
(the worklet's work); the control's pumps (the page's thread) are not.
The first 2 s are left out; then 10 s. Node 22's V8 is the WebAssembly
engine Chromium runs.

- Songs (`rust/web-session/tests/speed.rs`'s): four tracks, 8 beats looped
  at 120 bpm. **Light**: a note a beat per track, 0.9 beats long.
  **Dense**: two notes every half beat per track, 1.5 and 2 beats long.
- Instruments: each of the five most expensive (Electric piano, Clav,
  Waves, Phase 77, Bells) on all four tracks, and the speed test's mix
  (Piano, Electric piano, Organ, Bass).
- **+ chord**: the player holds a heavy pedal chord on the armed track
  (track 1): the pedal down, eight keys (C3 E3 G3 B3 D4 E4 G4 B4) struck
  every 2 s (each strike retriggers the last).
- This Mac (Apple silicon), load average 2.2–3.5 during the runs.

### Before and after relief (ms per 128-frame quantum; budget 2.67)

| song | instrument | voices | median | p95 | p99 | over budget | relief on: voices | median | p95 | p99 | over budget | voices stopped in 10 s | deepest level |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| light | Mix (Piano, EP, Organ, Bass) | 19 | 1.47 | 1.62 | 1.67 | 0.1 % | 19 | 1.50 | 1.64 | 1.71 | 0.0 % | 0 | – |
| dense | Mix | 50 | 2.32 | 2.55 | 2.62 | 0.2 % | 50 | 2.14 | 2.39 | 2.52 | 0.0 % | 70 | 2 |
| light + chord | Mix | 30 | 1.68 | 1.84 | 1.92 | 0.1 % | 30 | 1.71 | 1.87 | 1.95 | 0.0 % | 0 | – |
| dense + chord | Mix | 59 | 2.53 | 2.76 | 2.90 | 16.9 % | 56 | 2.21 | 2.43 | 2.51 | 0.0 % | 95 | 3 |
| light | Electric piano | 25 | 1.66 | 1.97 | 2.02 | 0.0 % | 25 | 1.68 | 2.01 | 2.08 | 0.1 % | 0 | – |
| dense | Electric piano | 59 | 2.93 | 3.22 | 3.34 | 75.3 % | 50 | 2.17 | 2.51 | 2.67 | 1.0 % | 201 | 3 |
| light + chord | Electric piano | 40 | 2.22 | 2.41 | 2.54 | 0.1 % | 40 | 2.12 | 2.39 | 2.52 | 0.1 % | 13 | 1 |
| dense + chord | Electric piano | 68 | 3.30 | 3.62 | 3.75 | 97.8 % | 53 | 2.17 | 2.53 | 2.69 | 1.2 % | 243 | 3 |
| light | Clav | 8 | 1.22 | 1.45 | 1.52 | 0.0 % | 8 | 1.21 | 1.44 | 1.52 | 0.0 % | 0 | – |
| dense | Clav | 32 | 2.20 | 2.72 | 2.82 | 6.2 % | 32 | 2.01 | 2.51 | 2.66 | 0.9 % | 133 | 3 |
| light + chord | Clav | 24 | 1.72 | 2.04 | 2.31 | 0.0 % | 24 | 1.72 | 2.02 | 2.28 | 0.0 % | 0 | – |
| dense + chord | Clav | 44 | 2.71 | 3.26 | 3.40 | 54.7 % | 42 | 2.15 | 2.67 | 2.93 | 4.9 % | 234 | 4 |
| light | Waves | 16 | 1.56 | 1.79 | 1.86 | 0.0 % | 16 | 1.55 | 1.78 | 1.82 | 0.0 % | 0 | – |
| dense | Waves | 52 | 2.99 | 3.36 | 3.48 | 73.9 % | 49 | 2.15 | 2.60 | 2.67 | 1.1 % | 239 | 3 |
| light + chord | Waves | 32 | 2.02 | 2.48 | 2.55 | 0.2 % | 32 | 1.88 | 2.37 | 2.50 | 0.0 % | 30 | 4 |
| dense + chord | Waves | 68 | 3.55 | 4.02 | 4.20 | 97.7 % | 50 | 2.14 | 2.69 | 2.85 | 6.3 % | 269 | 4 |
| light | Phase 77 | 12 | 1.36 | 1.54 | 1.57 | 0.0 % | 12 | 1.36 | 1.56 | 1.62 | 0.1 % | 0 | – |
| dense | Phase 77 | 44 | 2.53 | 2.85 | 2.95 | 29.6 % | 40 | 2.13 | 2.51 | 2.70 | 1.3 % | 178 | 3 |
| light + chord | Phase 77 | 24 | 1.72 | 1.99 | 2.08 | 0.0 % | 24 | 1.74 | 2.00 | 2.12 | 0.0 % | 0 | – |
| dense + chord | Phase 77 | 48 | 2.82 | 3.19 | 3.34 | 65.1 % | 48 | 2.19 | 2.57 | 2.75 | 2.7 % | 216 | 3 |
| light | Bells | 8 | 1.16 | 1.38 | 1.43 | 0.0 % | 8 | 1.16 | 1.38 | 1.42 | 0.0 % | 0 | – |
| dense | Bells | 32 | 2.01 | 2.35 | 2.44 | 0.1 % | 32 | 2.01 | 2.33 | 2.37 | 0.1 % | 0 | – |
| light + chord | Bells | 24 | 1.55 | 1.90 | 2.07 | 0.1 % | 24 | 1.54 | 1.88 | 2.04 | 0.0 % | 0 | – |
| dense + chord | Bells | 48 | 2.41 | 2.83 | 3.03 | 15.7 % | 48 | 2.05 | 2.54 | 2.74 | 2.1 % | 165 | 4 |

"voices": the most sounding at once in the renderer (held, ringing and
fading). "deepest level": how far down relief's order it went (below).
Raw: `$NOTE_SCRATCH/tmp-ui-build/web-speed/{before,after}/speed-*.json`.

Light songs, with or without the player's chord, keep up on every
instrument without relief. Dense four-track songs on the expensive
instruments do not: the Electric piano and Waves run over budget in three
quanta of four, nearly every quantum with the chord. With relief they run
at a median of 2.1–2.2 ms with 0–6 % of quanta over (single quanta, which
the device buffer of two quanta per callback absorbs when its neighbour is
cheap). The price is audible on the dense songs: tails shortened, and on
most (level 3) song notes on the other tracks cut short; with the Clav,
Waves and Bells under the chord it reached the player's own tails.

For comparison, natively (`speed.rs`, the test profile: opt-level 3, no
LTO; same load): dense mix mean 2.57 ms, light mix 1.52. The WebAssembly
here (LTO, one codegen unit, simd128) is not slower: the dense mix's mean
is 2.31. The "1.4–1.9× native" of WEB-HOST.md compared other builds.

> **Read section 4 first.** Every reading in this section was taken 2–12 s
> after the engine started. In that window every installed instrument's
> bus chain is still settling (the mixer runs a fresh chain on silence
> for its tail plus 4 s, then lets it sleep). A song that has been playing
> for half a minute costs about 0.5–0.7 ms a quantum less than these
> tables show, and nothing playing costs 0.10 ms, not 0.92.

### Where the time goes (in the start-up window: see section 4)

| What | WebAssembly, ms per quantum |
|---|---|
| Nothing playing (fixed) | **0.92**, the same with one track or four, any instrument (`idle:*`, `idle1:*`) |
| per voice held (`held8/16/32`, pedal) | Electric piano 0.037, Waves 0.040, Bells / Phase 77 ~0.04, Clav 0.054, Piano ~0.012 |
| per pull, beyond its frames | ~0: 128 frames cost 0.911 / 0.918 / 0.910 ms pulled as 1 × 128, 2 × 64 or 4 × 32 (idle; 1.163 / 1.161 / 1.162 with 16 voices); `service` alone 0.1 µs |

The fixed 0.92 ms (a third of the budget) is the mixer's bus chains
running on silence: a Node CPU profile of the idle engine puts 83 % of its
time in `Chain::process`, of which the oversampled waveshaper's
filter (`waveshaper::History::convolve_many`, 29 % self, and
`Shaper::process_pair`, 10 %), the LFOs' `sin` (9 %), the reverbs, the
compressors. All ten stock instruments are installed at start (so a choice
is instant), each with its own bus chain, and the mixer runs every bus
every frame whether anything plays on it or not.

Skipping a chain whose input is silent is not bit-identical in general:
its LFOs and wobbles advance with time (a skipped chain resumes at another
phase), a waveshaper's bias and a tape model's state settle on non-zero
values, and noise blocks advance their generators. It would need each
block to prove it is at an exact fixed point under silence (most with an
LFO never are). Not done: see the options below.

### Overload relief, as implemented

`src/web/relief.js` (shared by the worklet, `engine-processor.js`, and the
speed reading): a running mean of the render time (1/32 per quantum);
relief turns on over **90 %** of the quantum's time and off under **75 %**;
while on it stops one voice every 8th quantum, every 2nd while the mean is
over the whole quantum (new: songs make tails faster than one per 8
quanta). Which voice: `WebSession::shed_tails`, in the owner's order,
oldest first within each (a tail decays as it ages, so the oldest of an
instrument is the quietest; the session has no per-voice level), each with
the shared short fade:

1. the release tails of song notes on tracks the player is not playing;
2. the release tails of song notes on the armed track;
3. song notes still sounding (not yet let go) on tracks the player is not
   playing (never a voice built ahead for a note not yet due);
4. the player's own release tails.

Never: a key the player holds, a key the pedal holds, a song note held on
the armed track. A stopped song note's later key-up finds its voice gone
and does nothing; the bus forgets it at that key-up, as for any voice that
ended. Each voice is marked at its start as the song's (the looper's, an
audition) or the player's.

When even that is not enough (only what relief never touches is left, or
it cannot stop voices fast enough): the quantum overruns. The browser's
output then has a gap (an audible click or dropout); the engine does not
fault or stall: the next `process()` carries on from its own frame clock,
so the song stays in time and the notes in tune, with dropouts, and relief
keeps stopping what it may.

What the page sees: each state message's `relief: {on, engaged, shed,
load, level}` (`level` the deepest place in the order reached while on;
0 off), read through `levels().relief` on the host; `host.js` logs
`NOTE: the engine cannot keep up; shortening <what>.` when the level
deepens. The session's own count, `WebSession::relief_shed()`
(`note_suite_relief`).

Relief is web-only: the desktop never calls it, and the parity tests now
assert in every block that the session's relief count is 0
(`web_session_parity.rs` `Web::block`): the 14 pass bit-identical.
Tests: `rust/web-session/tests/session.rs`
`overload_relief_shortens_the_songs_tails_first_and_never_the_players_keys`
(a song tail on another track, one on the armed track, held song notes on
two other tracks, the player's tail, a held key, a pedal key, a held song
note on the armed track: stopped in the order 1, 2, 3, 3, 4; the three it
never touches sound on) and the stage-8 test, now also counting.

### What a machine can carry

On this Mac (budget 2.67 ms, relief from 2.4 ms): 0.92 ms fixed leaves
about 1.5 ms, about **37 voices** of the Electric piano, Waves, Bells or
Phase 77, 27 of the Clav, over 100 of the Piano. A four-track song of the
mix's kind (about 50 voices) keeps up without help; a dense four-track
song on one expensive instrument (50–68 voices) keeps up only with relief
shortening its tails and cutting some held notes on the other tracks; a
light four-track song with the player's eight-key pedal chord keeps up on
every instrument without relief.

At half this speed (`--slow=2`: every cost taken twice, relief seeing
it): the fixed cost alone is 1.84 ms (69 % of the budget), leaving room
for about **7 voices** of the expensive instruments, 5 of the Clav, about
23 of the Piano.

| half speed, relief on | voices | median | p99 | over budget | deepest level |
|---|---|---|---|---|---|
| nothing playing | 0 | 1.85 | 2.05 | 0 % | – |
| light mix | 9 | 2.26 | 2.64 | 0.7 % | 3 |
| dense mix | 28 | 2.58 | 3.19 | 34.6 % | 3 |
| light mix + chord | 17 | 2.52 | 3.03 | 22.4 % | 4 |
| light, Electric piano | 13 | 2.07 | 2.53 | 0 % | 3 |
| light, Electric piano + chord | 17 | 2.73 | 3.27 | 64.1 % | 4 |
| 8 held keys, Electric piano | 8 | 2.53 | 2.71 | 2.0 % | – |
| 16 held keys, Electric piano | 16 | 3.13 | 3.38 | 84.8 % | – |

So a half-speed machine carries a light song only by cutting its notes
short, and cannot carry the player's chord over one at all: sixteen held
keys alone are over budget, and relief may not touch them.

### A larger render quantum

Measured: an engine pull costs its frames and nothing more (above: 128
frames cost the same pulled as one, two or four pulls; `service` 0.1 µs).
So accumulating 256 or 512 frames per engine pull would not cut the
engine's work at all. What a larger device buffer does buy is slack: a
quantum over its time is absorbed when the other quanta in the same
callback are cheap (stage 8: with `latencyHint: 'playback'`, eight quanta
per callback, the heavy cases' real-time ratio held where single quanta
ran over). That costs latency (2.7 ms per extra 128 frames, 21 ms at
`playback`) and changes the key response; not changed here.

### Performance tradeoffs

1. **Run only the buses of instruments a track plays.** Measured later
   (section 4): not worth building. The mixer already does this on both
   hosts once a bus has been silent for its tail plus 4 s. What follows is
   the original estimate, kept for the record. The ten installed
   instruments' chains cost most of the 0.92 ms fixed per quantum; with
   four in use, roughly 0.4–0.5 ms a quantum would come back (estimated
   from the profile: about 0.07 ms per idle bus; not built), which on a
   half-speed machine is the difference between 7 and about 20 voices.
   Audible cost: none you would hear in a note, but an instrument chosen
   later starts its slow movements (tape wobble, chorus and phaser LFOs)
   from rest rather than from where they would have drifted to, so the
   output is no longer bit-identical to the desktop unless the desktop does
   the same (then some reference renders change and need re-approving).
2. **A proven-silent fast path per chain block** (each block skips while
   its input is silent and its state is at an exact fixed point): keeps the
   bits, but only for blocks without time-driven movement, and it is a
   large, careful change across the chain's block types. Saves part of
   the same 0.92 ms.
3. **Relief's depth.** On dense songs it now regularly reaches level 3:
   song notes on the other tracks end early (you hear notes cut, not just
   tails). The alternative is to stop at level 2 and accept dropouts
   instead. Which is less bad is a taste call.
4. **The Clav's and Bells' modal math** (WEB-HOST.md stage 10: `sin` and
   `pow` per mode per frame): a sine table and a running decay would make
   them cheaper on both hosts; it changes their sound very slightly
   (rounding), so the reference renders change.

No option lowers quality globally (rate, oversampling, cheaper variants);
none is needed for light songs on a machine like this one.

## Drums (docs/web/WEB-DRUMS.md)

The engine now installs the default drum kit with the suite (as the
desktop app's device session does): its bus costs about 0.05–0.07 ms a
quantum idle; a busy groove about 0.1 ms more. Drum hits allocate nothing
on the audio thread (a kit change does: it compiles the kit). Relief never
stops a drum hit: the order above is unchanged and none of its levels can
pick one. Readings: WEB-DRUMS.md, "Speed".

## 3. The "unknown instrument" warning

`NOTE: unknown instrument "note-piano"; playing Rhodes instead.` comes
from `resolve` in `src/audio/rust-instrument-catalog.ts` the first time
an id that is neither the website catalog's nor named by the host is
resolved. The previous fix installed the host's names
(`library.ts` `nameHostInstruments`) when the engine's audio adapter and
the instrument selection were built. But before either, `main.ts` loads
the saved settings (`settingsModel.load()`), whose `InstrumentMinimums`
step calls `NoteInstruments.applyMinimums(settings)`, which resolves
`settings.instrument`: the stock Piano's id, `note-piano`, once the host
has chosen it and the page has saved it (a first visit's default is the
website's `rhodes` and does not warn, which is why it appears on a reload).
Reproduced without a browser (the catalog over `note_core.wasm` in Node):
`applyMinimums({instrument: 'note-piano'})` logs exactly that warning from
`resolve ← applyMinimums`; named first, it does not.

Fix at the cause: the host's names are installed when the platform is
chosen (`src/platform/index.ts`: `if (desktop) nameHostInstruments(...)`),
which is evaluated before `main.ts`'s body and after `rust-app.ts`
installs the catalog (none of `rust-app.ts`'s static imports reaches the
platform, the desktop client or the library: checked over its import
graph). The adapter-time call in `createDesktopAudio` is gone; the
instrument selection's call stays (idempotent).

Nothing the user sees or hears took the fallback's values: the fallback's
minimum attack is 0 ms, so `applyMinimums` changed nothing; names shown
(the readout, the Tracks band) are read later, after the naming; the
engine plays instruments by id.

## 4. Idle instruments already sleep: the 0.92 ms was the start-up window

The plan was to let the web run only the bus chains of instruments in
use (option 1 above; the owner approved it for the web only). Measuring
before building showed it is **not worth building**. The estimate came
from the measurement window, not from the songs. Nothing was changed in
the engine; branch `web/engine` after 6e398513.

### What the mixer already does (both hosts, shared code)

`note_dsp::mixer` (`rust/dsp/src/mixer.rs`, `process_with_monitor`):
each bus chain counts the frames its input has been silent (no onset,
both channels under 1e-10, no live swap draining). Past the chain's
`tail_frames()` plus `CHAIN_IDLE_SECONDS` (4 s) the chain stops running
and the bus gives silence. The next sound or onset wakes it in the same
frame. A parameter change (`set_chain_params`) also wakes it, so it can
glide in silence. Racks do the same (`run_rack`).

A **freshly configured** chain starts counting from 0 (`FRESH`), so it
runs on silence for its whole tail plus 4 s before it may sleep. That is
deliberate (the comment on `FRESH`, and the test
`a_fresh_chain_settles_in_silence_and_a_parameter_change_wakes_it`). A
prepared chain's wow, flutter, delay wobble and reverb modulation start
from rest, and its parameters glide from their prepared values. When
chains once started asleep, that settling landed on the first note: a
tape's wow read three times its depth, and an echo came in under its
level.

The suite installs ten instruments and the default kit when the engine
starts, so all of them settle together. Most stock chains' tails are a
few seconds, so most sleep 8–12 s after the engine starts. The plate
reverb caches its longest possible tail (about 24 s), so the last ones
sleep at about 28 s. The old readings (2–12 s after start) all fell
inside that window.

Nothing playing, as 2 s means over 42 s (ms per quantum, this Mac):

```text
1.10 1.08 1.06 1.07 0.72 0.33 0.26 0.25 0.18 0.18 0.18 0.18 0.18 0.18 0.13 0.10 0.10 …
```

### Start-up window and steady state (ms per 128-frame quantum; budget 2.67)

`tests/web/engine-speed.mjs` now takes `--skip=<s>` (default 2, as before).
"start" is `--skip=2` (the old window); "steady" is `--skip=30`, the
same song once the start-up has passed. Both are 10 s, relief off, the
same engine (6e398513), this Mac, load 2.0–4.9 (each run's load is in
`load.txt`).

| case | voices | start median | start p99 | start over | steady median | steady p99 | steady over |
|---|---|---|---|---|---|---|---|
| nothing playing | 0 | 1.04 | 1.16 | 0 % | **0.09** | 0.13 | 0 % |
| drums alone | 9 | 1.09 | 1.21 | 0 % | 0.24 | 0.28 | 0 % |
| light mix | 19 | 1.65 | 1.86 | 0 % | 1.06 | 1.21 | 0 % |
| dense mix | 50 | 2.53 | 2.89 | 19.7 % | 1.96 | 2.18 | 0 % |
| light mix + chord | 30 | 1.85 | 2.10 | 0 % | 1.26 | 1.55 | 0 % |
| dense mix + chord | 59 | 2.71 | 3.13 | 57.8 % | 2.15 | 2.46 | 0.1 % |
| light mix + drums | 27 | 1.69 | 1.98 | 0.3 % | 1.29 | 1.54 | 0.1 % |
| dense mix + drums | 59 | 2.57 | 3.09 | 30.4 % | 2.15 | 2.43 | 0 % |
| light Electric piano | 25 | 1.84 | 2.25 | 0.2 % | 1.09 | 1.28 | 0 % |
| dense Electric piano | 59 | 3.16 | 3.68 | 85.9 % | 2.36 | 2.73 | 1.7 % |
| light Electric piano + chord | 40 | 2.40 | 2.70 | 1.9 % | 1.60 | 1.93 | 0 % |
| dense Electric piano + chord | 68 | 3.50 | 4.50 | 99.9 % | 2.73 | 3.09 | 62.2 % |
| dense Electric piano + drums | 67 | 3.17 | 3.60 | 91.8 % | 2.52 | 2.87 | 13.5 % |
| light Clav | 8 | 1.36 | 1.80 | 0 % | 0.47 | 0.75 | 0 % |
| dense Clav | 32 | 2.44 | 3.39 | 27.5 % | 1.57 | 2.13 | 0 % |
| light Clav + chord | 24 | 1.87 | 2.51 | 0.1 % | 1.02 | 1.68 | 0.3 % |
| dense Clav + chord | 44 | 2.90 | 3.63 | 66.9 % | 2.15 | 2.76 | 3.8 % |
| light Waves | 16 | 1.71 | 2.06 | 0.4 % | 0.83 | 1.09 | 0 % |
| dense Waves | 52 | 3.16 | 3.69 | 77.1 % | 2.41 | 2.92 | 11.8 % |
| light Waves + chord | 32 | 2.16 | 2.79 | 4.9 % | 1.52 | 2.09 | 0.5 % |
| dense Waves + chord | 68 | 3.70 | 4.34 | 99.3 % | 3.01 | 3.54 | 92.5 % |
| light Phase 77 | 12 | 1.51 | 1.84 | 0.2 % | 0.60 | 0.76 | 0 % |
| dense Phase 77 | 44 | 2.72 | 3.35 | 55.9 % | 1.89 | 2.22 | 0 % |
| light Phase 77 + chord | 24 | 1.90 | 3.24 | 1.8 % | 0.97 | 1.38 | 0.3 % |
| dense Phase 77 + chord | 48–52 | 3.02 | 3.83 | 69.9 % | 2.19 | 2.64 | 0.9 % |
| light Bells | 8 | 1.28 | 1.56 | 0.1 % | 0.42 | 0.62 | 0 % |
| dense Bells | 32 | 2.14 | 2.58 | 0.5 % | 1.35 | 1.61 | 0 % |
| light Bells + chord | 24 | 1.66 | 2.19 | 0 % | 0.80 | 1.29 | 0 % |
| dense Bells + chord | 48 | 2.53 | 3.16 | 28.5 % | 1.75 | 2.31 | 0.2 % |

The start-up window costs **0.5–0.9 ms a quantum** on every case, which is
the settling of the instruments that are not in use. Once it has passed,
the instruments not in use cost nothing: nothing playing is **0.09 ms**,
and that figure includes the room, the master, the limiter and every
bus's head. The new switch could only have saved part of that 0.09 ms in
steady state. That is far under the 0.2 ms floor set for building it, so
it was not built. The 0.4–0.5 ms estimate (option 1) is real, but the
mixer already takes it, about 8–28 s after the engine starts.

With relief on (`--relief`). Relief's counts cover the whole run, the
start window included:

| case | start median | start over | steady median | steady over | relief engaged, voices stopped, deepest level (whole run) |
|---|---|---|---|---|---|
| dense mix | 2.14 | 0.1 % | 1.97 | 0 % | 6, 133, 3 |
| dense mix + chord | 2.16 | 0.5 % | 2.10 | 0.5 % | 10, 205, 3 |
| dense Electric piano | 2.17 | 1.3 % | 2.15 | 1.0 % | 27, 537, 3 |
| dense Electric piano + chord | 2.12 | 3.0 % | 2.16 | 0.7 % | 33, 717, 3 |
| dense Waves + chord | 2.20 | 4.5 % | 2.19 | 1.3 % | 25, 864, 4 |

The three dense single-instrument songs still need relief in steady
state, on one expensive instrument across all four tracks: dense Electric
piano + chord, dense Waves, and dense Waves + chord. That is the voices'
own cost, not idle buses.

### Half speed (`--slow=2`, relief on)

| case | start: voices, median, over | steady: voices, median, over |
|---|---|---|
| nothing playing | 0, 2.08, 0.6 % | 0, **0.19**, 0 % |
| light mix | 16, 2.44, 12.7 % | 19, 2.10, 0 % |
| dense mix | 25, 2.76, 63.4 % | 28, 2.20, 4.0 % |
| light mix + chord | 17, 2.71, 54.6 % | 29, 2.08, 0.7 % |
| light Electric piano | 17, 2.26, 0.5 % | 24, 1.92, 0 % |
| light Electric piano + chord | 21, 2.98, 60.3 % | 25, 2.01, 1.0 % |
| 8 held keys, Electric piano | 8, 2.76, 57.6 % | 8, **0.98**, 0 % |
| 16 held keys, Electric piano | 16, 3.36, 70.1 % | 16, **1.50**, 0 % |

### What a machine can carry (corrected)

On this Mac in steady state, the fixed cost is about 0.1 ms, which leaves
about 2.3 ms before relief (from 2.4 ms). That is about **55 voices** of
the Electric piano, Waves, Bells or Phase 77 (about 0.04 ms each), about
40 of the Clav, and the Piano's well past the 96-voice pool.

A machine half as fast has a fixed cost of about 0.2 ms. That leaves room
for about **25 voices** of the expensive instruments, not 7. Sixteen held
Electric piano keys run at 1.5 ms (they were over budget in 70 % of
quanta in the old window). A light song with the player's chord keeps up
there, with relief trimming tails.

Both machines are tight during the first 8–28 s after the engine starts,
and during the first tail-plus-4 s after an unused instrument's chain is
configured again (for example a Sound-square move on it). In that window
relief may cut tails and notes that it would not need to cut later.

### If the start-up window matters (the owner's call; not built)

The only remaining gain is that window. One way to remove it on the web
only, behind a host switch the desktop never turns on: a chain that has
heard **no sound** since it was configured has an empty tail. It could
sleep once it has settled, for example after 1–2 s of the 4 s idle time,
instead of after its tail plus 4 s. The settling that the `FRESH` comment
protects is kept, and nothing that ever sounded is shortened.

- **Gain:** the start-up window drops from 8–28 s to about 1–2 s, worth
  0.5–0.9 ms a quantum during that window and nothing afterwards.
- **Audible cost:** an instrument first played between about 2 s and 28 s
  after the engine starts begins with its slow movement (wow, chorus and
  phaser phase) where it stopped settling, not where it would have
  drifted to. That is the same cost as after 28 s today, just reached
  sooner.
- **Desktop:** unchanged.
- **Proof it would need:** the parity tests with the switch off, and the
  steady-state equality above.

Why "run only instruments in use" as first planned is worse than what
exists:

- An unused bus kept from running at all would have to start cold when
  its instrument comes into use. Its settling would then land on the
  first note: the tape-wow and echo-level fault the `FRESH` rule fixed.
  That is an audible cost beyond the LFO phase the owner accepted.
- The only way around that is to settle the chain before the first note,
  which delays the note.

### Proof and files

- No engine code changed. The desktop's renders, the parity tests and
  allocations are untouched by construction, so they were not re-run.
  `render_hashes` stays as in WEB-DRUMS.md (152 of 152, sha256
  `7ff891bb…57a3fe`).
- Changed: `tests/web/engine-speed.mjs` (`--skip`) and this document.
- Readings: `$NOTE_SCRATCH/tmp-ui-build/web-idle/speed/`
  (`<instrument>-skip{2,30}.{txt,json}`, `extra-*`, `half-*`, `relief-*`,
  `load.txt`). The engine WebAssembly measured, built at 6e398513:
  `$NOTE_SCRATCH/tmp-ui-build/web-idle/wasm-before/`.

## In a browser (not done here)

No browser was opened in this step. On the play build
(`$NOTE_SCRATCH/tmp-ui-build/play-build-next/site`); (sound) marks a
step that plays sound:

1. Load the page twice (the second load reads the saved settings): the
   console shows no `unknown instrument` warning; the Display and the
   Tracks band name "Piano".
2. A light four-track song playing (sound): `levels().relief.level` stays
   0, no "cannot keep up" line in the console.
3. A dense song on the Electric piano or Waves on every track (sound): the
   console may show "NOTE: the engine cannot keep up; shortening the
   song's tails on other tracks." and deeper levels; listen for tails
   shortened and notes on other tracks ending early, and for dropouts.
4. During 3, hold a pedal chord on the armed track (sound): the chord
   never stops early; only its own release tails may shorten (level 4).
5. Recording, playback and editing as in WEB-TIMELINE.md's checklist
   (sound): unchanged (the bus and queue are the same rules).

## 5. The page's own work: the song control and the state lane (2026-11-21)

Web users said the visuals stopped, "especially if I tried to record", and
that older computers were choppy. The cause was on the page's main thread,
not in the AudioWorklet: every `desktop_state` poll (ten a second) rebuilt
the whole song. Branch `web/engine` after 418ebe00.

### How it is measured

`tests/perf/control-speed.mjs` (a measurement, not a pass/fail test): pure
Node, the built `note_core.wasm` through `src/web/control.js`, as
`src/web/host.js` runs it. Each call the page makes periodically is timed
with `performance.now()`: the pumps (the timers', the engine state
message's, the recording keys' captures) and the state polls, each poll
including what the host does with the lanes (`src/web/state-lane.js`;
`--host=legacy`: the host's code at 418ebe00, plus `client.ts`'s second
`JSON.stringify` to count bytes). The song: four tracks, 480 beats at 120
bpm (four minutes), a part every 8 bars, two notes a beat (3,840 notes),
a drum groove. Recording: 600 notes already in the pass, one key held;
`recording+keys` goes on playing four notes a second. 4 s measured; this
Mac (Apple silicon), Node 22 (Chromium's V8), load average 3–6.

```text
node --expose-gc tests/perf/control-speed.mjs                          # after
node --expose-gc tests/perf/control-speed.mjs <418ebe00 core> --host=legacy --control=<418ebe00 control.js>
```

Readings: `$NOTE_SCRATCH/tmp-ui-build/control-speed/`
(`before.{txt,json}`, `after.{txt,json}`, `profiles.txt`, the cores).

### Before (418ebe00)

One pump with nothing due 0.003 ms; one state poll with nothing changed
**18.5 ms**.

| case | pumps/s | pumps ms/s | polls/s | poll mean ms | poll worst | polls ms/s | **total ms/s** |
|---|---|---|---|---|---|---|---|
| empty song | 123 | 0.39 | 10 | 0.05 | 0.10 | 0.54 | 0.9 |
| song, stopped | 123 | 0.53 | 10 | 18.6 | 19.4 | 186 | **187** |
| playing | 123 | 1.74 | 10 | 18.7 | 19.2 | 187 | **188** |
| recording (600-note pass) | 123 | 1.84 | 10 | 35.2 | 38.5 | 352 | **354** |
| recording + keys | 131 | 2.23 | 10 | 35.2 | 38.6 | 352 | **355** |

A fifth of the main thread at rest and a third while recording, in 18–38
ms blocks ten times a second: frames dropped on every poll, and on a
slower machine (or a longer song) the page fell behind its own timers.
Where a poll's 18 ms went (stopped, 3,840 notes): the control building
the lanes as `serde_json::Value`s and serialising them, 14.7 ms (628 KB:
notes 328 KB, document 250 KB); parsing 1.6 ms; the host's stringify to
compare 1.3 ms and `structuredClone` 2.9 ms (only when changed); the
page's stringify again to count bytes. Recording doubled it: the live
region changed the loop lane on every poll, so it was rebuilt, compared,
cloned and sent whole, notes and document included.

### After

One pump with nothing due 0.004 ms; one state poll with nothing changed
**0.035 ms**.

| case | pumps/s | pumps ms/s | polls/s | poll mean ms | poll worst | polls ms/s | **total ms/s** |
|---|---|---|---|---|---|---|---|
| empty song | 0 | 0 | 10 | 0.04 | 0.07 | 0.37 | 0.4 |
| song, stopped | 0 | 0 | 10 | 0.04 | 0.06 | 0.35 | **0.35** |
| playing | 39 | 1.49 | 10 | 0.04 | 0.08 | 0.41 | **1.9** |
| recording (600-note pass) | 40 | 1.25 | 10 | 0.16 | 0.23 | 1.58 | **2.8** |
| recording + keys | 48 | 1.42 | 10 | 0.16 | 0.18 | 1.55 | **3.0** |

None of it grows with the song unless the song changes. An edit that
changes the song costs one song part on the next poll (7 ms at 3,840
notes: serialised once, parsed once), not ten a second.

### What changed

- **The lanes by revision** (`rust/src/web_control.rs` `lanes_since`,
  call kind 7; `src/web/control.js` `lanesSince`; `src/web/state-lane.js`).
  The control keeps each part of the lanes serialised with a revision:
  the song (notes, takes, document) moves with the loop revision; the
  loop's small part (regions, instruments, quantize) when one of them
  moves; the pass's drafted notes only when they change, and then only
  the notes drafted since (`{from, notes}`) to a host that holds the rest;
  the pass's open notes (keys held, growing with the playhead) with the
  transport; transport, click and mixer when their JSON changes. The host
  passes the revisions it holds and gets only the parts that moved; it
  composes the desktop's lanes from them, the same shapes and values, an
  unchanged part being the same object as before. Its own small lanes
  (health, sound fields, library…) are still compared by JSON and copied,
  as before (the host changes them in place). ABI version 3: a page and a
  core from different builds refuse each other at start.
- **Pumps when due.** Every control answer carries `next` (when the
  control's next timer is due, renderer seconds; null when none runs). The
  host sets one page timer for it, and the engine's state message (about
  23 a second, for a page in the background) pumps only when one is due.
  Stopped with the click off, nothing is pumped. Safe for timing: the
  player's keys never went through the pump (they go straight to the
  worklet, captures come back on the engine's message and are handled at
  once); the looper ticks every 25 ms and schedules the song's notes 100
  ms ahead (`TIMING[0]`, lead 12 ms), the metronome its clicks 120 ms
  ahead, so the tick only needs to run within tens of ms of its moment.
  The 10 ms poll ran it up to 10 ms late; a timer at the due moment runs
  it a few ms late at most (the renderer's clock moves in 2.7 ms steps;
  a timer that fires a hair early looks again after 2 ms). A busy main
  thread delays both equally.
- **No second stringify.** `client.ts` counted every answer's bytes with
  `JSON.stringify` (the whole song on a full state, on the desktop too);
  now only on a page opened with `?laneBytes`.
- **The interface's canvases at 60 a second.** `createFrameCap()`
  (`src/core/frame-loop.ts`) is the scene loop's cap, now shared: the
  Display, the timeline and the Mixer's live meters ask it on each
  `requestAnimationFrame`, so on a 120 Hz screen they draw every second
  callback. A timeline gesture draws every callback (drag feedback at the
  screen's rate).
- The desktop: `client.ts` and the canvases are shared; the native host's
  delivery (`src-tauri/src/delivery.rs`) is untouched. It already keeps
  the loop by `Arc` identity, but while a pass records its regions are
  rebuilt every refresh, so it sends the whole loop lane (notes, document)
  on every poll during recording; the same parts-by-revision rule would
  fix that there (not done: it changes the desktop's wire).

### The core's build profile (measured, not changed)

| `note_core.wasm` | bytes | brotli | gzip | poll, nothing changed (whole lanes, 418ebe00 way) | poll after an edit (new way) | after: recording, total ms/s |
|---|---|---|---|---|---|---|
| `opt-level = "z"` (kept) | 2,919,440 | 685,503 | 910,516 | 19.9 ms | 7.1 ms | 3.1 |
| `"s"` | 3,638,678 | 776,037 | 1,058,311 | 13.7 ms | 4.8 ms | 2.4 |
| `3` | 4,749,289 | 902,722 | 1,287,336 | 10.5 ms | 3.6 ms | 2.0 |
| `3` + `simd128` | 4,685,943 | 898,106 | 1,272,962 | 9.8 ms | 3.6 ms | 1.8 |

With the lanes by revision the profile no longer matters for the
periodic work (1.8–3.1 ms a second in every build); it only speeds the
one-off rebuild after an edit. `3` is over the play build's 4 MiB
precache limit for this file (`RUST_CORE_PRECACHE_LIMIT`) and +32 %
brotli; `"s"` is +90 KB brotli (+13 %) for about a third off an edit's
rebuild. `simd128` adds nothing here. Kept at `"z"`: the owner's call if
long songs' edits matter more than the download.

### Proof

- `rust/src/web_control_tests.rs`: the lanes composed from `lanes_since`
  equal `loop_lane`, `transport_lane`, `click_lane`, `drums_lane` and
  `mixer_lane` after every one of 100+ steps (a long song loaded, drums,
  the Mixer, the click, playing, a recording pass with 40 keys, each
  held across polls, undo, redo, a track removed and restored, a tempo,
  cleared; a fresh host); a poll with nothing changed sends no part; a
  held key sends no drafted note; each drafted note travels once; a host
  two changes behind gets the whole pass; `next_due` stopped and playing.
  `cargo test` in `rust/`: 529 passed (15 in `web_control`, 3 new).
- `tests/state-lane.mjs` (Node, the built core): 146 steps of a scripted
  session, the page's deltas (and a second page polling every third
  step) compared with the 418ebe00 host's deltas: identical.
- `rust/web-session` (`cargo test --release`): all pass;
  `rust/native-audio` `web_session_parity`: 20 passed.
- `tests/frame-cap.cjs`, `tests/scene-registry.cjs`,
  `tests/rust-timeline-view.mjs`, `tests/typescript-build.mjs`,
  `tests/core-storage.cjs`: pass.

### In a browser (not done here)

1. A long song (several minutes, thousands of notes) playing and then
   recording on the play build: the scene and the timeline keep moving;
   the Performance panel shows no 18–38 ms task every 100 ms.
2. Playback, the click and count-in sound on time (sound), in the
   foreground and with the tab in the background (the engine's message
   pumps it there).
3. On a 120 Hz screen: the Display, timeline and Mixer meters animate
   smoothly; dragging a part or note follows the pointer.

## 6. Older computers: resting chains, SIMD and the worklet's garbage (2026-11-21)

Users on older computers hear choppy sound. Branch `web/engine` after
8a0964d7: 94b75d14 (waveshaper SIMD), 1ec344b2 (resting chains),
55dbc898 (the worklet's JavaScript), 8d8ed464 (the reading's new cases).

### Measured first (8a0964d7)

Section 4 holds: nothing playing costs about 1.05 ms a quantum for the
first 8-28 s and 0.10 ms after. Two corrections to what this document
said:

- **An instrument change does not restart the window on the web.**
  Selecting another stock instrument on every track 30 s in
  (`idle:mix:change`) costs 0.10 ms, as before the change: the suite's
  chains are installed once and a selection only routes. A **Sound square
  move** does (`idle:mix:square`: 0.47 ms, its chains configured again).
- **The mixer's sleep was never bit-identical to running.** A chain the
  mixer puts to sleep (tail plus 4 s) stops its LFOs, wobble and wander
  where they are and drops whatever residue its reverb still holds (under
  1e-10); waking, it carries on from there. That is unchanged here (it is
  what the engine has always played), and it is not what "resting" below
  does.

### What changed

**1. Bus chains rest on silence, bit for bit** (shared engine, both hosts;
`note_dsp::chain::Chain::process`). A chain hearing exact silence asks
every 128 frames whether every block, fed zeros, would play exact zeros
with its signal state staying as it is: delay lines all zero, filter
histories under 1e-60 (no stable section can lift that to an f32's
1e-45), no switch or mix glide, a saturation's shaper at its bias's
operating point (a step on a copy leaves its histories as they are) and
its DC blocker past that point's offset. Then each frame only moves what
`process` would have moved on the silence: LFO, sweep and rotor phases
(their step, no sine), the tape's wander and dropout generators, control
clocks and glides, the loudness tracking's and compressors' decay, the
faint filter histories decaying. So a resting chain *is* the running
chain: the same state every frame, so it wakes exactly where running would
have been (the LFO phases included). It wakes at the next non-zero input
or a parameter or switch moved by hand. Blocks that do not know when they
rest (noise floor, limiter, dynamic EQ, impulse, spring, amp, crush,
flanger, soundboard, string resonance, a compressor keyed by anything but
its own input) keep their chain running, as before. The mixer's own sleep
is untouched, so the output equals what the engine played before in
every case.

A freshly made stock chain now rests after:

| chain | rests after |
|---|---|
| Bells, Waves, Strings, Tight kit | 0.003 s |
| Clav, Bass, Analog synth | 0.28 s |
| Electric piano | 0.55 s |
| Organ | 0.90 s |
| Piano, Phase 77, Basement kit, Boom kit | not before the mixer's sleep (tail plus 4 s), as before |
| Dust kit | never (its noise floor crackles on, by design) |

Why the four do not: a biased saturation (tube curve, or a tape curve
with bias) starts by letting the f32 table's rounding of its operating
point (about 1e-8) through its DC blocker for about 0.1 s. In most
chains a later bias-0 saturation quantises that to exact zero. In these
four it reaches the reverb, whose input all-passes (`diffusion` over
0.69, a loop gain over 0.5) then hold the smallest f32 subnormal (1.4e-45)
going round for ever. That never plays (the late lines' shelves flush
under 1e-30) but it is state, so the reverb never rests exactly. See
"Lighter mode", option 5.

**2. The waveshaper's convolutions in WebAssembly SIMD**
(`rust/dsp/src/waveshaper.rs`, `History::convolve_many`). The NEON
path's lanes in the same order through `core::arch::wasm32`
(`f64x2_promote_low_f32x4`, multiply, add: simd128 has no fused
multiply-add, so the sums are the scalar sums bit for bit). The only
NEON/SSE twin in the engine.

**3. The worklet's own JavaScript makes nothing per quantum**
(`src/web/engine-processor.js`, `engine-session.js`). The state, hits and
captures messages are kept and refilled (`stateInto`, `hitsInto`,
`capturesInto`; their objects from pools), read through one float64 view
of the memory; applied messages leave the queue in place (no splice);
`Date.now()` is read only for relief (the only clock a worklet scope has).
postMessage copies what it is posted, so the page receives the same
arrays and objects as before. Driven in Node by a stand-in worklet scope
for 20,000 quanta (keys, drum pads, reports): every message and every
sample identical to the processor before; V8 collections over the run 9
before, 2 after.

### Proof the sound is unchanged

| check | result |
|---|---|
| `render_hashes` (152 renders) | sha256 `ba3eb474…6231d` before and after: identical |
| engine WebAssembly before (8a0964d7) against after, 22 scripted sessions in Node (every stock instrument's phrase; silence then notes at 2.7 s; a Sound square move in silence; a knob; notes after 20 s, past every tail plus 4 s; four tracks with notes on one, an instrument change, the pedal; drum pads) | 22 of 22 bit-identical (also with the SIMD alone) |
| `rust/instrument/tests/chain_rest.rs` | every stock instrument, kit and character chain and five hand-built chains (1x and 4x saturation, motor, chorus feedback, band-pass envelope, 8-stage phaser, keyed compressors, plate, delay, reverb with every filter in use, organ body), three 16 s sessions each (long silences, impulses, quiet and loud bursts, -0.0 silence, parameter moves, switches, resets), resting against `set_resting(false)`: bit-identical |
| `rust/web-session/tests/rest.rs` | whole web sessions both ways (each instrument: notes late, a square move, a knob, notes after 20 s; four tracks: silent tracks, an instrument change, the pedal, square moves): bit-identical |
| `web_session_parity` | 20 pass |

### Speed (ms per 128-frame quantum; budget 2.67)

`tests/web/engine-speed.mjs`, the play build's engine (feature desktop,
profile web, simd128) in Node 22, this Mac (Apple silicon), the same
cases before and after. Before: load 3.4-5.2; after: load 5.4-6.5.
Readings: `$NOTE_SCRATCH/tmp-ui-build/web-cpu/{before,after}/speed/`.

| case | before median | before p99 | after median | after p99 |
|---|---|---|---|---|
| nothing playing, the first second (`idle:mix`, `--skip=0`) | 1.06 | 1.17 | **0.43** | 0.61 |
| nothing playing, after 30 s | 0.10 | 0.12 | 0.10 | 0.29 |
| after an instrument change (at 30 s, the next 2 s) | 0.10 | 0.14 | 0.10 | 0.17 |
| after a Sound square move on every track (at 30 s, the next 2 s) | 0.47 | 0.53 | **0.23** | 0.45 |
| light four-track mix (2-8 s) | 1.74 | 1.96 | **1.23** | 1.49 |
| dense four-track mix (2-8 s) | 2.69 (56 % over) | 3.04 | **2.18** (2.4 % over) | 3.06 |
| dense mix + drums (2-8 s) | 2.76 (72 % over) | 4.55 | **2.16** (0 % over) | 2.42 |
| dense mix, after 30 s | 2.11 | 2.57 | **1.92** | 2.25 |
| dense mix + drums, after 30 s | 2.30 | 2.71 | **2.12** | 4.54 (one stall) |

Held voices, the pedal down on track 1, 2-5 s after start (where an older
computer chokes):

| instrument | voices | before median | before p99 | before over | after median | after p99 | after over |
|---|---|---|---|---|---|---|---|
| Piano | 8 | 1.26 | 1.36 | 0.0 % | **0.58** | 0.64 | 0.0 % |
| Piano | 16 | 1.34 | 1.44 | 0.0 % | **0.66** | 0.74 | 0.0 % |
| Piano | 32 | 1.41 | 1.53 | 0.0 % | **0.73** | 0.86 | 0.0 % |
| Electric piano | 8 | 1.41 | 1.51 | 0.0 % | **0.80** | 0.92 | 0.0 % |
| Electric piano | 16 | 1.72 | 1.83 | 0.0 % | **1.10** | 1.18 | 0.0 % |
| Electric piano | 32 | 2.33 | 2.52 | 0.0 % | **1.67** | 1.81 | 0.0 % |
| Organ | 8 | 1.47 | 1.60 | 0.0 % | **0.86** | 0.97 | 0.0 % |
| Organ | 16 | 1.82 | 1.99 | 0.0 % | **1.24** | 1.37 | 0.0 % |
| Organ | 32 | 2.48 | 2.72 | 1.7 % | **1.97** | 2.61 | 0.9 % |
| Clav | 8 | 1.54 | 1.62 | 0.0 % | **0.96** | 1.05 | 0.0 % |
| Clav | 16 | 2.06 | 2.29 | 0.0 % | **1.47** | 1.63 | 0.0 % |
| Clav | 32 | 3.10 | 3.66 | 99.9 % | **2.27** | 2.57 | 0.5 % |
| Bells | 8 | 1.40 | 1.63 | 0.0 % | **0.77** | 0.87 | 0.0 % |
| Bells | 16 | 1.71 | 2.00 | 0.0 % | **1.11** | 1.26 | 0.0 % |
| Bells | 32 | 2.38 | 2.76 | 2.9 % | **1.74** | 1.89 | 0.0 % |
| Waves | 8 | 1.41 | 1.60 | 0.1 % | **0.82** | 0.96 | 0.0 % |
| Waves | 16 | 1.76 | 2.00 | 0.1 % | **1.16** | 1.32 | 0.0 % |
| Waves | 32 | 2.48 | 2.95 | 19.6 % | **1.83** | 2.04 | 0.0 % |
| Bass | 8 | 1.31 | 1.65 | 0.0 % | **0.68** | 0.78 | 0.0 % |
| Bass | 16 | 1.46 | 1.76 | 0.0 % | **0.84** | 0.97 | 0.0 % |
| Bass | 32 | 1.64 | 1.85 | 0.1 % | **1.02** | 1.20 | 0.0 % |
| Analog synth | 8 | 1.34 | 1.52 | 0.0 % | **0.76** | 0.87 | 0.0 % |
| Analog synth | 16 | 1.61 | 1.85 | 0.1 % | **1.01** | 1.10 | 0.0 % |
| Analog synth | 32 | 2.12 | 2.31 | 0.1 % | **1.55** | 1.89 | 0.4 % |
| Strings | 8 | 1.28 | 1.52 | 0.2 % | **0.64** | 0.89 | 0.0 % |
| Strings | 16 | 1.49 | 1.65 | 0.0 % | **0.82** | 1.02 | 0.0 % |
| Strings | 32 | 2.04 | 2.25 | 0.0 % | **1.35** | 1.56 | 0.0 % |
| Phase 77 | 8 | 1.49 | 1.65 | 0.0 % | **0.75** | 1.26 | 0.0 % |
| Phase 77 | 16 | 1.86 | 2.28 | 0.3 % | **1.10** | 1.20 | 0.0 % |
| Phase 77 | 32 | 2.50 | 2.79 | 8.6 % | **1.68** | 1.85 | 0.0 % |

Where it came from: the SIMD alone takes 0.15-0.3 ms off a quantum while
voices play (held 16 Electric piano 1.75 → 1.57, held 32 Clav 3.12 →
2.83, idle start 1.04 → 0.89); resting takes the start-up window from
about 0.9 ms to about 0.3 ms (the four chains that cannot rest, about
0.075 ms each, and about 5-8 µs a quantum for each resting chain's
clocks). In steady state (after 30 s) the mixer's sleep already did most
of it; there the gain is the SIMD.

### Lighter mode for slow machines: a costed proposal (not built)

None of these is built; each changes the sound, and the owner has not
approved any. Costs are WebAssembly ms per quantum measured above, or
native ns per frame per running chain
(`$NOTE_SCRATCH/tmp-ui-build/web-cpu/after/block-costs.txt`; the
WebAssembly costs about 1.5-2x native).

1. **A lower voice cap (96 now).** Each held voice costs, in WebAssembly:
   Piano 0.007 ms, Bass 0.014, Strings 0.028, Synth 0.033, Electric piano
   0.036, Phase 77 0.039, Bells 0.040, Waves 0.042, Organ 0.046, Clav
   0.054 (held 8 → 32). Dense four-track songs reach 50-68 voices; a cap
   of 32 would take about 20-35 voices × 0.03-0.05 = 0.6-1.5 ms off their
   worst quanta. Audible: older notes stolen sooner, so tails and pedal
   chords cut (relief already does this in the owner's order only when
   needed, which is gentler).
2. **Bus saturation at 1x instead of 2x/4x.** Per playing chain 30-190
   ns a frame natively (Electric piano 508 → 317, Analog synth 476 → 350,
   kits 428-456 → 236-263; Piano 265 → 206), so about 0.01-0.05 ms a
   quantum per playing track in WebAssembly, 0.05-0.15 ms for four tracks.
   Audible: aliasing from the driven tube and tape curves (at 18 dB of
   drive 2x keeps aliases near -39 dBc, 4x under -60; 1x is clearly
   grainier on bright, driven notes).
3. **No instrument room on a slow machine** (drop the bus reverb or plate):
   70-115 ns a frame per playing chain natively (about 0.02-0.03 ms a
   quantum each in WebAssembly). Audible: each instrument loses its own
   room; the song's shared room stays. A large change in character.
4. **Skip the room on idle tracks**: resting already does this exactly
   for the chains that can rest; what is left is the four in section
   "What changed" (option 5) during their start-up, and any chain's
   tail after it played (until the mixer's sleep). Little left to gain.
5. **Let the Piano, Phase 77 and the Basement and Boom kits rest from the
   start** (a numerics change, not a sound change): either flush the
   reverb's input all-passes under 1e-30 as its late lines already are, or
   start a biased saturation's DC blocker at its operating point so the
   1e-8 offset never leaves it. About 0.075 ms a quantum per chain while
   they would otherwise run (0.43 → about 0.2 ms in the start-up window
   and after each square move). Audible: nothing (the first changes
   values under 1e-30, about -600 dBFS; the second removes a -130 dBFS
   offset pulse at a chain's start), but output bits change, so
   `render_hashes` and the parity references would need re-approving.
6. **A larger device buffer** (`latencyHint: 'balanced'` or
   `'playback'`): no CPU saved, but a slow quantum is absorbed by its
   neighbours (section 2). Costs 5-21 ms of key latency.

### Only a real browser or real ears can confirm

- That the AudioWorklet's own timing in Chrome, Safari and Firefox
  follows Node's (the readings are V8 in Node, no browser).
- That an older computer no longer chokes in the first seconds after the
  page starts (the start-up window is where it chopped).
- Nothing to listen for: every output was compared bit for bit.

## 7. Picture cost pass, 2026-11-22

Acting on the audit of the picture's cost (the per-scene table and ranked findings of the second performance audit).
The constraint: at full quality every scene draws exactly the picture the owner approved. Only changes whose full-quality
result is identical by construction were made; the rest is listed below as owed. Nothing here was seen or timed on a
real screen: no browser, WebKit, Chrome or GPU was run. Every change has a headless Node test (fakes count the work).

### The picture governor (src/core/scene-quality.ts)

The Rust model (mean frame interval over 2 s windows, 1.3x/1.1x of the learned refresh, 3 slow windows to engage) is
unchanged. Around every automatic governor a JS layer adds a second limit, the **hitch scale**; the scale drawn is
`min(Rust scale, hitch scale)`:

| Input | Where it comes from | Effect |
|---|---|---|
| Long frames | the same drawn-frame intervals the Rust model samples | a frame longer than 2.5x the previous 1 s window's median (one that missed about two refreshes) is a long frame; 3 in a window (2 while recording) make it rough |
| Audio pressure | `reportPicturePressure({audio})`, fed by `src/core/picture-pressure.ts` from the host's health | any frame drawn while the audio is strained makes the window rough |
| The take | the transport's phase (`recording`, `overdubbing`) | steps after 1 rough window instead of 2; recovers after 16 calm windows instead of 8 |

Steps: down 0.1 from what is drawn now (to the policy floor, 0.5) after 2 rough 1 s windows in a row (1 while
recording); up 0.05 after 8 calm windows in a row (16 while recording). Long frames are not counted for 3 s after the
governor is made or restarted (a scene entered: its loading hitches); gaps over 200 ms (pauses, as in the Rust policy)
and hidden pages are ignored. A machine in trouble now steps down within about 2 s (1 s while recording) instead of the
model's 9-19 s; rough and calm windows that alternate never move it (tested). `?quality=off` and fixed numbers ignore
the layer; a film's hold freezes it as before.

**Full quality is unchanged:** with no long frames and no pressure the hitch scale stays exactly 1, so the scale is the
Rust model's, as before (`tests/picture-governor.cjs`: a healthy minute and single dropped refreshes never move it; the
existing `tests/scene-quality.cjs` passes unchanged).

**Published** (one value, `pictureQuality()`: level `full | reduced | fixed | held`, scale, reason
`none | frame-time | long-frames | audio-pressure | recording | recovered | fixed`, the Rust and hitch scales, the last
window's long-frame count, the audio and take inputs). It is on the page as
`<html data-picture-quality data-picture-scale data-picture-reason data-picture-audio data-picture-take>` (written on
change only, `src/core/scene-wiring.ts`), in `NoteDesktop.diagnostics().picture`, in the test readings
(`__vizi.pictureQuality`) and on the stats line (`settings.showStats`) when it is not at full or the audio is strained.

**Audio pressure, per host** (`src/core/picture-pressure.ts`, fed on every events poll by `src/app.ts`):
- Web: `health.audioPressure.relief`, the worklet's overload relief (`src/web/host.js`): strained while it is on.
- Desktop: the native engine publishes no live counter yet. The reader takes `health.audioPressure.overruns` (output
  callbacks that missed their deadline) and `health.audioPressure.lateNotes` (notes rendered after their due frame),
  both cumulative counts, and holds the audio strained for 1 s after either rises (the first value is a baseline; a
  count that goes down, an engine restart, is a new one). **Owed to a Rust pass:** add both to `Health` in
  `src/platform/protocol.generated.ts`'s source and publish them from the audio callback; nothing else is needed on the
  page. Until then the desktop's audio always reads clear; the take still counts.
- The web's relief still sheds the player's tails before the picture has stepped down (relief acts within a few
  quanta, the governor within 2 s). Making the picture go first is owed (below).

**Coverage:** Pool, Aquarium, Galaxy and the Dance Floor are now quality entries with a `setRenderScale`; every scene
but Living Garden (its own controller) has the governor. At scale 1 each applies nothing new: Pool keeps the pixel ratio
it was made with (`baseRatio * 1`), Aquarium's ratio is its old expression times 1, the Dance Floor applies nothing at
1 (each stage's `activate()` sets its own ratio as before), Galaxy's surface size is its old expression times 1 (tested
to the pixel for several windows and pixel ratios). Below 1 the resolution drops (Galaxy's fields reallocate once, as
on a window resize).

### Work skipped whose result is identical

| Change | Why the full-quality picture is identical |
|---|---|
| Signal copies a video into its texture only when it has a new picture (`scenes/gl/video-frames.ts`, used for the shot and for a loaded video file) | The texture already holds the frame it was last given. A copy is made for a video not copied yet (whatever its state), a seek that has landed, a presented frame where the browser announces them (`requestVideoFrameCallback`), else when its `currentTime` moved; a paused video's picture is the one at its `currentTime`. One caveat, not a pixel change by design: where frames are announced, a frame is copied in the rendering update whose callbacks announced it, which is the update it is presented in. Uploads: 24 a second for a 24 fps shot (was 60), none while paused or seeking (was one per frame). Shimmer keeps its own, stricter rule. |
| Pool's canvas is not multisampled (`antialias:false`) | Every scene pass draws into its own (not multisampled) target; the canvas receives only the full-screen post quad (tested from the source), so all its pixels are fully covered and the resolve returns the shaded value. Caveat: the quad is two triangles; along their shared diagonal a multisampled pixel averaged both triangles' shading of the same pixel centre, which can differ from one triangle's in the last bits of the interpolated `vUv` (the grain uses `gl_FragCoord`, so it is unaffected). At worst a 1/255 step on a one-pixel diagonal line: listed for a pixel comparison below. three's own multisampled targets do not follow the canvas setting (transmission is always 4 samples; only XR reads it: tested). |
| Shimmer skips the treatment's passes (emitters, their blur, gusts, composite, halation: 8 of 16 draws) when `Math.fround(treat) === 0` | The final pass draws `mix(plain, treated, u_treat)`; the uniform is a 32-bit float, so once treat rounds to 0.0 (below 2^-150, about 62 s after the last gust at tau 0.6 s) the result is exactly `plain` (x*1 + y*0, or x + (y-x)*0, with a finite y). The threshold is exact zero, not "below one 8-bit step": a contribution below 1/255 can still move a value across a rounding boundary. The skipped passes keep no state between frames (each reads only this frame's source, analysis and fixed fields: tested from the shaders), and the source, analysis and samples still run every frame. One honest caveat: the sampled analysis is read back asynchronously, and when it lands depends on how busy the GPU is (already so today); a lighter GPU can make it land a frame sooner. |
| Shimmer's sample reads fill kept buffers; its blur kernels are made once per sigma | Same values, same sort, same order; a new analysis copies them. At rest no Float32Array is made per frame (was 5 per read plus 6 kernels a frame; tested). |
| The main loop asks for the take's canvas only while a film take records | `captureFrame` copies nothing without a film surface (its gate), and `activeCanvas()` is a read-only query; the recorder now says `filming`. |
| The audio-track input meters draw on the 60-a-second cap | Like the Display, timeline and Mixer meters: identical at 60 Hz; on a 120 Hz screen they paint every other refresh (a meter, not the scene). |

Also in this pass (not picture cost): the website's sound line goes only when the host says sound runs (`audioUnlock`
'running'), and the web's recovery screen says "Sound stopped in this browser. Reload the page to start again."

### Owed: needs a real screen

Each needs the packaged app (WKWebView) and Chrome, at 1440x900 and a 5K (2560x1440 @2x) window, with nothing else
heavy running.

1. **Frame-time log per scene, before and after this pass.** Run each scene 10 s at rest, 20 s of chords, a Signal cut
   and a Shimmer dissolve, with `?quality=off` (the picture at full) and with `auto`. Log every rAF interval (a
   `PerformanceObserver` is not enough: wrap `requestAnimationFrame` in the page) and report p50, p95, max and the
   count over 2x the median. Expect: Signal's cut freezes gone, Shimmer at rest cheaper, Pool lighter on a 5K window.
2. **The governor in the field.** With `?quality=auto`, log `pictureQuality()` (or watch `data-picture-*` in Web
   Inspector) through: a heavy scene at 5K, a dense chord on the web until relief engages, and a take recording. Check
   that it steps within about 2 s of trouble, comes back after about 8 s, and does not flap.
3. **Pixel comparisons at full quality** (same seed, `?quality=off`, the film path's fake clock, a frame read back):
   Pool before and after `antialias:false` (the quad's diagonal); Shimmer at rest a minute after the last note, before
   and after (expected byte-identical); Signal over a shot and a cut, before and after (expected identical frames,
   maybe one frame of timing at a seek).
4. **GL call counts in a browser** (a `WebGL2RenderingContext.prototype` wrapper): `texImage2D` per second for Signal,
   draws per frame for Shimmer at rest (expected 8), to confirm the Node fakes match.

### Owed: not done in this pass

- The piano keys' `backdrop-filter` (D1): needs a pixel comparison of the keyboard band in a real browser.
- Cumulus at full quality on a 5K screen (14.7 MP): any cap changes the look; the owner's call.
- The Dance Floor keeps canvas multisampling: its cast mode draws the scene straight to the canvas (only balls mode
  goes through a post quad, and one context serves both).
- Signal's sort skip at zero mask (S3) is not identical: skipping a sort tick changes which frame the next sort reads,
  so the ribbons differ once notes play. Needs a pixel comparison, or the owner's call.
- Signal's and Prism's `preserveDrawingBuffer:false`: identical on screen, but a take's film copies the canvas after a
  frame in which Signal drew nothing (no picture yet) as black instead of the last picture. Needs the take checked.
- Prism's identity filaments pass (PR2), Pool's history copy fold, Aquarium's per-look volume shader, Cumulus's
  dirty-range uploads, the scenes' per-frame `getBoundingClientRect`/dataset writes and garbage (Signal, Night
  Passage, Aquarium, Dance Floor, Constellation's orb light): not done; each looks identical by construction but needs
  its own reading and test.
- The JSON round trips through the WASM scene registry per frame (F0), the desktop lanes at rest (L2), the desktop
  recording lane (E1), `note_core.wasm` compiled twice on the web (W1): Rust or host work.
- Making the picture give way before the web's relief sheds sound (relief acts in milliseconds, the governor in
  seconds): a faster path from relief to the governor, or relief that waits a window; the owner should approve the
  order.
- Pauses of 200 ms to 1 s (Signal's suspected WebKit freezes) are not counted as long frames, consistent with the Rust
  policy's gap; a real-screen log (above) should say whether they should be.

### Proof

All headless Node (`NOTE_TEST_CORE=rust node -r ./tests/lib/rust-test-backend.cjs tests/<file>`):
`picture-governor.cjs`, `picture-pressure.mjs`, `picture-coverage.mjs`, `picture-video-frames.mjs`,
`picture-shimmer-rest.mjs`, `picture-idle-loops.mjs`, `web-sound-hint.mjs`, `web-recovery-words.mjs`, and the
additions to `rust-recorder.mjs`. `tests/lib/fake-media.mjs` gained `media.record(name, args)` to count GL calls.

## 8. Web audio path fixes, 2026-11-23

From the read-only web audio audit of 23857ba7 (six fixes the owner approved; declined: forcing the AudioContext's
sample rate, spreading kit changes across quanta, a latency setting). Headless proof only; what needs a real browser is
said under each.

### Square preparation (audit finding 2)

- The worklet's `session.prepare()` (one Sound-square publication built and prepared between quanta while there is
  room) now runs inside the span relief times (`engine-processor.js` `process`: render, `prepareAhead`, then
  `relieve` with the whole time). Before, the time was taken before it ran, so relief's mean never saw it.
- The engine prepares a track's first move only for an instrument whose square the page shows: one that declares no
  player controls (the Phase 77: `Installed::square` in `rust/web-session`). Every other instrument shows a pad
  instead; a square move on one is still built when it is made, as before. Nothing heard changes (preparation never
  changes what is heard).
- Proof: `tests/web-engine-processor.mjs` (load 0.000 ms after 16 two-millisecond steps before, counted after);
  `rust/web-session/tests/session.rs` `the_square_is_prepared_ahead_only_where_the_page_shows_it` (track 0 on the
  Piano had a prepared move after install before; none after, the Phase 77's track only).
- Needs a browser: the cost of one step in Chrome on a slow machine (about 1 ms here, guessed from native).

### The live-key lead (audit finding 5)

- `rust/web-session` started every live key (and the editor's audition) at now + 12 ms, the desktop's lead for a
  control thread that may be a callback behind its renderer. On the web the session applies a key on the renderer's
  own thread at a quantum boundary, so the page's engine (`rust/browser-audio` `suite::new_engine`, used by
  `note_suite_new`) now sets `WEB_LIVE_LEAD_SECONDS` (`TIMING[3]`, 2 ms). The session's default stays 12 ms, so the
  desktop parity renders (`rust/native-audio/tests/web_session_parity.rs`) are unchanged; `rust/web-session` is not on
  the desktop engine's path (a dev-dependency of `native-audio`'s tests only). Song notes keep their own moments; live
  drum pads keep `TIMING[2]` (not part of this change).
- Proof: `rust/browser-audio/tests/suite_lead.rs` (feature `desktop`): key to first sample 27.48 ms before, 17.48 ms
  after (the rest is the renderer's look-ahead and the Piano's attack); the session's default still 27.48 ms.
- Needs a browser: nothing new; a key still waits for the device callback after the one it lands in.

### A key's age (audit finding 4)

- The interface sends each live note's On and Off with `age` (ms since its key or pointer event, `src/desktop/client.ts`,
  commit ec582ccf); the desktop session stamps the note that much earlier. The web host ignored it, so a key that
  waited for a busy main thread was recorded late by that wait. `src/web/host.js` now turns `age` into the event's
  moment (`playedAt`, held to a second like the desktop) and `heard()` reckons from it. Sound is unchanged: only
  where recording puts the note.
- Live drum pads too (desktop protocol 42): `drumHit` carries `age` the same way (`Message::played_age`), the
  desktop session stamps the hit that much earlier and the web host hands the song control the hit `heard` at the
  event's moment. The hit still sounds on arrival.
- Proof: `tests/web-host-key-age.mjs` (an On 30 ms old and an Off 40 ms old were stamped 0.0 ms earlier before; 30.0
  and 40.0 ms after; a pad hit 30 ms old 0.0 ms before, 30.0 ms after), `tests/desktop-note-latency.mjs` (a pad hit
  leaves with its age), `rust/desktop-protocol` `a_played_input_carries_its_age`.

### A failed service is retried (audit finding 11)

- Any `Err` from the session's `service()` (the work after each block) made the processor fault until reload. It is
  now a named machine (`src/web/service-health.js`, docs/state-machines/web-scenes.md B10): retried on the next quanta,
  healthy again when it works, and given up (a reported fault) only after 64 failures in a row. The renderer's own
  faults stay final.
- Proof: `tests/web-engine-processor.mjs` (before: the first failed service posted an error and the processor faulted).
- Not changed: the causes inside `service` (a song note due before its plan binds, a full queue) still return their
  error; they are now retried instead of fatal.

### Start-up compiles (audit finding 8 a, b)

- `src/core/wasm-module.ts` `compileWasm`: a WebAssembly file is compiled while it downloads
  (`WebAssembly.compileStreaming`, which also lets the browser reuse its compiled code on a repeat visit) when the
  response says `application/wasm`; from its bytes as before when it does not, when the browser lacks streaming, or
  when it refuses the stream (a TypeError: fetched again, then compiled from bytes). One compile per address per page.
- The web engine (`note_engine.wasm`) was already compiled once on the page and handed to the worklet as a module (the
  processor only instantiates it); it now streams. The interface core (`note_core.wasm`) was fetched and compiled twice
  on the web, once by the app (`src/rust-app.ts`) and once by the host's song control; both now share one compile. The
  app's loader is the desktop app's too: there it streams if its web view serves `application/wasm`, else it compiles
  from bytes as before.
- Not changed: the engine is still built in the processor's constructor (`note_suite_new` + `note_suite_install`).
  Moving it to the first `process()` call would still run on the audio thread (an AudioWorklet has no other), and
  spreading the install across quanta is not a small change.
- Proof: `tests/web-wasm-compile.mjs` (before: the core fetched twice, nothing streamed). Needs a browser: the code
  cache on a repeat visit, and that the static host serves `application/wasm` (if it does not, nothing streams).

### What gives way first: the picture, then voices (audit finding 3)

> **Corrected 2026-11-23 (same day):** the 2 s grace is gone (`GRACE_SECONDS = 0`). The browser stress run measured a held Waves chord over budget in 43-47 % of quanta with the grace against about 2 % without it, peak voices 62 against 38: the picture cannot give the audio thread its time back. Voices are shed as soon as the strain begins, as before; the picture now steps on its first strained window at the same time (it used to wait 2 s). The phases stay.

- Before: relief shed voices within about 0.1 s of the mean passing 90 % of the quantum; the picture governor stepped
  down only after two strained one-second windows (about 2 s), so 40-200 voices could go before the picture softened.
- Now one owner, the worklet's relief (`src/web/relief.js`, docs/state-machines/web-scenes.md B11), keeps the audio's
  strain as one phase: `clear` → `strained` (the mean over 90 %, as relief's old trigger) → `relieving` (still strained
  `GRACE_SECONDS` = 2 s after it began) → `clear` (under 75 %, from either). The processor publishes the phase in each
  state message; the web host puts it in health (`audioPressure.strain`, replacing the old `relief` flag);
  `src/core/picture-pressure.ts` reads `strained` and `relieving` as strained audio; the governor
  (`src/core/scene-quality.ts`, `PICTURE_POLICY.stepsStrained` = 1) steps down on the first strained window instead
  of the second. So the picture's first step comes within about 1.1 s (one window, the 16-quantum state message and the
  25 ms poll), and voices are shed only if the strain is still there at 2 s. While strained and not relieving no voice
  is shed; the Sound square's preparation waits for `clear`. Thresholds, shedding order and rates are unchanged.
- No scene's look at full quality changes: with no strain the governor never moves (`tests/picture-governor.cjs`
  "full quality" case unchanged).
- Proof: `tests/web-audio-strain.mjs` (strained 0.22 s after the load rose, first voice 2.00 s after that; before, the
  test could not load: there was no grace and voices went at once), `tests/picture-governor.cjs` (one strained second
  now steps: failed before), `tests/picture-pressure.mjs` (the new published shape).
- Risk the audit named, and the owner accepted: during the 2 s grace a machine whose DSP alone is over budget drops
  out instead of trimming tails. Not built: shedding at once when the mean is over the whole quantum (the audit's
  option); the brief asked for the grace without exceptions. Needs a real slow machine to judge.
