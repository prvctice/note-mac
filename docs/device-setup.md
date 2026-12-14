# Hardware setup and verification

Sound → Devices groups Input, Output and MIDI keyboard using the existing menu system. Device permissions are requested only when the user connects. Input and monitoring are never automatically enabled on reload.

## Audio

- Choose the microphone or interface, connect, then use the meter to check signal. Enumeration labels become available after permission. Unplugging stops the input and shows recovery instructions.
- Input processing requests echo cancellation, noise suppression and automatic gain control off. The browser/device ultimately determines supported capture settings.
- Channel choices reflect the channel count exposed by the browser. A hardware interface may expose only a stereo pair; NOTE cannot select channels the browser does not expose.
- Input gain ranges from -24 to +12 dB. Clipping indication holds for 1.5 seconds. Adjust hardware gain first when the source itself is distorted.
- The input routes separately to recording capture and optional speaker monitoring. Monitoring defaults off and switches off when changing inputs or hiding the page. Interface direct monitoring should remain the only monitor path if used.
- The sampler uses the same selected input and can clone an active stream. Disconnecting the input also ends these clones.
- Output selection is offered when both AudioContext.setSinkId and selectAudioOutput are available. Otherwise use system sound settings. Test sound is a short, quiet tone.
- No driver installation, ASIO control, phantom-power control, or hardware buffer setting is implied. Those belong to the operating system or interface.

## MIDI

Device selection, channel filtering, note velocity, sustain and pitch bend are supported. Permissions use sysex:false.

- Hot-plug: keyboards connected or disconnected after load appear in the list without a reload. The chosen keyboard is remembered (by id, and by name for ports that come back with a new id, also across reloads) and re-selected when it reappears. Unplugging releases its held and sustained notes, lifts the pedal and centres the wheel, without silently switching to another keyboard.
- Pitch bend (0xE0, 14-bit) uses the canvas drag-bend path and range (±2 semitones) on every note the keyboard holds or sustains; a note struck with the wheel bent starts bent. Bends are recorded into takes, so the Session export's Played track carries them.
- Stuck notes: CC120 (all sound off) and CC123 (all notes off) release keys and pedal; CC121 (reset all controllers) centres the wheel and lifts the pedal. Losing window focus or hiding the page releases everything. Release held notes remains as a panic button.
- Parsing handles running status (within and across packets), note-on velocity 0 as note-off, and real-time bytes (clock, active sensing) interleaved with messages.
- Velocity maps linearly (velocity/127) into the same voice curves as the onscreen keys (which span 0.2–1.0). Measured at the pre-master bus, velocity 1–30 sounds 12–18 dB below velocity 127 on Rhodes, Grand piano, Felt and Wurlitzer (Organ ignores velocity); soft playing is never inaudible.
- Mod wheel (CC1) has no expression target in NOTE; it is passed on as a generic controller event and otherwise ignored.

Backing and loop notes are scheduled on the audio clock with 100 ms look-ahead, so they land on the grid to the sample; the scene light for each note fires when it sounds. The AudioContext is created with latencyHint 'interactive' (headless Chrome on macOS reports baseLatency 5.3 ms at 48 kHz).

## Verification boundary

Automated controller tests cover permission denial, cancelled permission completion, unplugging, device replacement, mono channel routing, monitoring defaults and cleanup. MIDI tests cover selection, sustained notes on unplug, channels, all-notes-off, running status, velocity-0 note-off, 14-bit bend, CC121 and remembered-device hot-plug (tests/midi-devices.cjs, tests/midi-input.cjs); tests/transport-scheduling.cjs covers look-ahead timing. The browser audio fixture renders a known signal through the actual Web Audio graph and compares capture/speaker levels with monitoring off/on.

Physical microphone/interface/MIDI hardware, round-trip latency, OS driver behavior, and device-specific channel exposure still require hardware QA. Run the fixture at tests/device-audio-browser.html; run node tests/device-setup.cjs and node tests/midi-devices.cjs.

References: https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getUserMedia, https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/selectAudioOutput, https://developer.mozilla.org/en-US/docs/Web/API/AudioContext/setSinkId, https://www.w3.org/TR/webmidi/
