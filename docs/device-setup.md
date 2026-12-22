# Audio and MIDI devices

Permissions are asked for only when you connect. Input and monitoring are never turned on by themselves at launch.

## Mac app

Choose the output, buffer and input under **Settings → Audio**, and the keyboard under **Settings → MIDI**. See [audio tracks](rust/AUDIO-TRACKS.md) for recording a microphone or interface and [MIDI controllers](midi-controllers.md) for mapping and key response. Monitoring starts off at every launch. Buffer size, drivers and phantom power otherwise belong to macOS or the interface.

## Browser

The web player's **Audio & MIDI** panel ([`device-setup.ts`](../src/input/device-setup.ts)) offers the input, output and keyboard.

- Input processing asks for echo cancellation, noise suppression and automatic gain control to be off; the browser and device decide what they support. Channel choices are those the browser exposes.
- Input gain runs from -24 to +12 dB. Turn down the hardware gain first if the source itself distorts.
- Monitoring is off by default and switches off when the input changes or the page is hidden. Use either an interface's direct monitoring or this, not both.
- Output selection is offered where the browser supports it; otherwise use the system's sound settings.

## MIDI behaviour

- Note velocity, sustain (CC64), 14-bit pitch bend (±2 semitones, on every held or sustained note) and channel filtering are supported. Permissions use `sysex: false`.
- Keyboards can be connected after the page or app has loaded. The chosen one is remembered and selected again when it returns. Unplugging releases its notes, lifts the pedal and centres the wheel without switching to another keyboard.
- CC120 and CC123 release everything; CC121 centres the wheel and lifts the pedal.
- Running status, velocity-0 note-off and real-time bytes between messages are handled.

Real microphones, interfaces and keyboards still need a hardware check: see [device acceptance](device-acceptance.md).
