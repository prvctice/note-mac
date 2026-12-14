# Inside NOTE

**Owner-confirmed approach: original UI and Three.js/Canvas visuals, with the
shared Rust engine underneath. Phase 1 is accepted. The November 4 Phase 2
checkpoint adds independent delivery lanes, native two-track save/reopen,
acknowledged timeline edits/history, native Backing playback, MIDI input and
the native Devices service boundary.**
Use the revised phases and
the Phase 2 handoff for the runnable artifact,
evidence, limitations and next assigned run.

## Current desktop checkpoint

![Current desktop architecture](NOTE-ARCHITECTURE.svg)

Solid connections below are implemented. This is the current desktop architecture,
not a diagram of a completed rewrite. Original Record/Stop controls now pass
real native keyboard/pointer recording and reopen; all eleven scenes pass
cold/warm functional visits. Media/Library integration and remaining
physical-device, listening, wider gesture and visual acceptance are still open. The website still uses its existing Web Audio
synthesis backend; website Rust audio adoption is Phase 4.

```mermaid
flowchart TB
    subgraph frontend["Retained frontend inside the desktop WebView"]
        originalUi["Original HTML, CSS and TypeScript UI and page inputs"]
        adapters["Desktop API adapters and read-only state mirrors"]
        originalVisuals["Original Ink, Three.js and Canvas scenes"]
        originalUi <-->|"Intents and acknowledged state"| adapters
        adapters -->|"Ordered native note and release events"| originalVisuals
    end
    subgraph nativeProcess["Native Rust process"]
        gateway["Tauri bridge, Rust-generated protocol version 12"]
        musicOwner["Shared Rust music and session worker"]
        sampleWorkers["Bounded sample preparation workers"]
        midiPorts["Native MIDI ports and bounded ingress"]
        midiPorts -->|"Shared Rust input policy; independent of the WebView"| musicOwner
        subgraph audioCallback["Audio callback: no JS or JSON"]
            dsp["Rust instruments, mixer and DSP"]
            device["CPAL and system audio output"]
            dsp --> device
        end
        gateway <-->|"Bounded commands; event, delta and meter lanes"| musicOwner
        musicOwner <-->|"Ordered atomic save and paused restore"| sessionFiles["Native loop and preferences files"]
        musicOwner <-->|"Prepare and retire sample ownership"| sampleWorkers
        musicOwner <-->|"Timestamped DSP commands and receipts"| dsp
    end
    adapters <-->|"Commands, native clocks and visual feedback"| gateway
```

The frontend keeps layout, focus, scene rendering and visual envelopes, including
its already accepted Rust/WASM helpers. Rust owns musical notes, voice lifetimes,
selection, tempo and transport. Pending canvas input handles track commands until
the native receipt; they create no synthesizer, held musical state or scheduler.

This replaces the earlier target that required Rust-drawn native UI and scene
renderers. The original interface/renderers are retained product components.
The previous map and its evidence history remain in Git at c8bc4c4; detailed
engine evidence is indexed in [the implementation ledger](rust/IMPLEMENTATION.md).

## System ownership

| System | Shared/retained implementation | Desktop host | Website host |
| --- | --- | --- | --- |
| UI | Original HTML/CSS/TypeScript, controls, layouts, input/focus presentation | Original local frontend in the implemented Tauri 2 host | Same frontend in a browser |
| Visuals | Existing Three.js/Canvas scenes, assets, animation and accepted Rust helpers already used by them | Existing renderers in the webview | Existing renderers in the browser |
| Music engine | Rust NoteBus, transport, sequencing/looping, edit/history, voices, DSP/mixer and shared musical/session rules | Native Rust engine and audio device | Same Rust systems compiled to WASM, with browser audio/AudioWorklet services |
| State boundary | One authoritative owner for each musical field; typed commands, acknowledgments, snapshots/events | Frontend adapter to Rust service | Existing/revised WASM adapters |
| Platform services | Host-specific files/devices/input/media/encoding | Native services plus supported webview capabilities | Browser APIs and storage/media services |

Presentation-only state can stay frontend-owned. Existing shared Rust models
need not be reversed. Retire duplicated musical-core implementations after the
replacement is accepted; retaining the original UI/visual code is intentional.

## How the systems connect

1. Original UI/input sends intent through a compatible frontend-facing adapter.
2. Rust owns musical commands, note lifetimes, transport, loop/edit history,
   voice processing and mixer state. Audio is scheduled on its audio clock.
3. Separate lanes return timestamped events (25 ms), revision deltas (100 ms)
   and meters (50 ms) through the adapter to the existing UI and visual listeners.
4. Existing Three.js/Canvas renderers draw frames. They do not run the native
   audio callback or become a competing musical state/transport authority.
5. Storage/media adapters preserve existing formats, recording taps and export
   workflows. Desktop and browser capabilities need explicit checks.

For desktop, synchronous frontend getters may use a read-only snapshot cache.
They must not create a second frontend NoteBus/Looper/Transport authority.
The original loop/setup capture now reads a detached public native document;
MIDI-only Backing import and acknowledged prepared loop replacement also work.
Transactional whole-setup/Library recall remains pending. A cached getter does
not acknowledge a pending edit or replace an ordered native save/capture receipt.
The separate loop/tempo capture receipt
now reads the native owner at a command barrier, without waiting for this cache.
Its settings revision is captured at the same command position. The
[prepared loop-load service](../rust/native-window/src/loop_load.rs) checks both revisions before
commitment and cancels on close, reload or a superseding request.
The native music capture receipt reads preferences,
tracks, Backing transport and mute/lock at one FIFO point. Frontend presentation
and menu metadata still need guarded composition for whole-setup capture.
Native close also waits for the frontend's existing command queue before its
final recording/save barrier. An unresponsive interface keeps the window open
for a recovery decision, with held-note release independent of frontend tasks.
Define audio/visual clock mapping and command ordering before splitting work.
Commands/events cross IPC; the native audio callback does not call JS or
serialize audio through JSON. Asset/media transfer uses a separate bounded path.

This preserves the clean music/visual/UI separation needed for future product
variants. A listening-focused version can reuse these systems later; it is not
part of the current implementation scope.

## Current implementation and limits

| Area | Authoritative evidence/current limit |
| --- | --- |
| Shared music/application models | Existing Rust owners and independent reference checks; [ledger](rust/IMPLEMENTATION.md) |
| Native engine | Nine instruments, sample preparation, mixer/room/master and note/loop/edit/save foundations; [Piano/Felt](../rust/native-audio/src/control/piano_host.rs), [mixer](rust/NATIVE-MIXER.md), [voice session](rust/VOICE-SESSION.md) |
| Native test harness | Package f38b33a569e0c8b6; 131 tests and fresh hard-muted Piano/Felt/SoundPort device runs. It is an egui harness, not the newly agreed product frontend |
| Browser Rust audio | Real worklet/session/preparation evidence exists; [boundary](rust/BROWSER-AUDIO-BOUNDARY.md), [session](rust/BROWSER-VOICE-SESSION.md), [preparation](rust/AUDIO-PREPARATION-SERVICES.md). The full website still selects its previous Web Audio backend |
| Desktop webview bridge | Original frontend/assets, native Piano/Felt, bus and transport; independent events/state/meters, generated wire types and one platform object. Native two-track record/save/process-reopen and timeline edit/history/clipboard/take checks pass; full gesture/device/media acceptance remains pending |
| Media/devices | MIDI export and browser workflows provide foundations. Native MIDI now has original controls and virtual-port acceptance; physical MIDI/output, microphone/external media, recording/export and full sessions remain product gates |
| Graphics | Keep all 11 original scene implementations. Verify desktop webview compatibility and timing; no native renderer rewrite is required |
| Release | Local evidence is not a clean-checkout release, push or deployment. Current production must be reverified before any later release |

Tracks retains the GarageBand workflow acceptance standard.
The owner reported existing issues; preserving appearance does not require
preserving broken recording/editing behavior.

## Visible checkpoint and next boundary

The original frontend now runs in a desktop shell, with Piano/Felt actually rendered
by the native Rust engine and original Ink/Three.js scenes receiving its event
feedback. Keyboard/canvas input, original scene loading, focus loss, closing a
held voice, and native process recovery have dedicated checks. The original Backing controls now
use the shared native Rust sequencer; see its checkpoint. This establishes
the bridge proof; it does not establish complete Tracks, device or media parity.

The phase plan separates the accepted bridge proof, desktop
music integration, media/files, website Rust audio adoption and release acceptance.
The owner authorized overnight continuation and checkpoint commits until checking
in. The first Phase 2 block targets the native two-part recording/save/reopen path;
that path is verified, while the wider editing/device/media gates remain open.
See the current handoff for evidence and limits.

## Work set aside

Do not continue recreating UI panels in egui, the native Ink compositor or the
other native scene renderers. The existing diagnostic app/tests and reusable
Rust algorithms remain available. No broad deletion is authorized or necessary.

The full original frontend/media experience remains required. Keeping the
renderers removes their porting work; it does not prove MIDI, media capture,
audio-clock bridging or browser Rust-backend adoption is already integrated.

## Where a change belongs

| Change | Start here |
| --- | --- |
| Musical rules, sequencing, notes or editing | rust/src/ and existing looper/timeline/input owners |
| Voices, DSP, mix or sample ownership | rust/dsp/, rust/audio-render/, rust/audio-control/, rust/audio-assets/ |
| Native engine services | rust/native-audio/; reusable service currently in rust/native-window/src/session.rs |
| Desktop frontend host/bridge | src-tauri/; shared session service exposed by rust/native-window/src/lib.rs |
| Platform composition and wire contract | src/platform/index.ts, rust/desktop-protocol/ and scripts/generate-desktop-protocol.mjs |
| Frontend engine adapter | src/desktop/; src/core/main.ts composes the original UI through the selected platform |
| UI design or visual rendering | Existing index.html, styles/, src/ui/ and scenes/; preserve original implementations |
| Sessions, recordings or files | Existing shared session/recorder/take models plus original frontend and platform services |

The 14 shared Piano preparation dependencies are now committed; preserve the
five set-aside `.pending` drafts and the historical backup. Work continues in
reviewable packages under the current overnight authorization.
