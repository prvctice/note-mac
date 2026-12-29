# MIDI controllers in NOTE for Mac

Plug a controller in and play. Every keyboard and controller that is connected plays the selected instrument. There is nothing to choose.

Open Settings with ⌘, and choose MIDI to see them. A lit row is playing. Press it to turn that one off, and press again to turn it on. A device turned off stays off after a restart. One that is unplugged is waited for and comes back by itself. Unplugging lets go of the keys and pedal held on that device only. A note held on two keyboards sounds until both let go, and either pedal holds every keyboard's notes.

A controller plugged in while NOTE is running says "connected" for a moment. Devices already there at launch say nothing. One that is unplugged says "disconnected".

Companion ports are left closed, so a controller does not play each note twice or play its buttons as notes: ports named DAW, MCU, HUI or Mackie, and the Mac's IAC bus. Press such a row to play it as an input of its own. Press Look again to scan at once.

Each device keeps its own key response, learned controls and channel. All channels is the usual choice. The Channel picker filters the notes and controls of the keyboard last played. It does not select a mixer strip.

## Key response

Start with **Normal**. For the same keystroke, **Soft** plays quieter and **Hard** plays louder. All three reach full strength on a maximum strike. Your choice applies to incoming keys and new recordings. Existing takes and drum pads keep their velocities.

**Custom…** opens the curve editor and recalls your last custom setting. Play a key to see what the keyboard sends and what NOTE plays. The white curve moves as you drag the slider. Move all the way right to use the keyboard’s original velocities. Changes save automatically for this keyboard. Press **Done** to close the graph. Select a preset whenever you like.

For MIDI Out, Link and the setup guide, open **Settings → DAW**.

## Pickup

A hardware knob or strip does not know where the control on screen is. So the Sound pad, the three named knobs, learned Sound controls, Master, the shared armed-track knob, pan and EQ do not move when first touched. They follow once the hardware passes the current value, and the on-screen hint says which way to move, on the 0–127 MIDI scale. After another instrument, preset or track, the hardware has to pass the value again. Relative encoders never jump, so they respond at once, and so does the mod wheel.

## Mod wheel and aftertouch

The mod wheel (CC1) moves the Sound pad up and down on every controller, unless you have assigned that CC1 to something else. At rest the pad is where you set it. Pushing the wheel lifts it from there toward the top, and letting it back down returns it. The setting itself is not changed or saved. With several wheels the highest one counts.

Aftertouch adds to the same movement, more gently: full pressure covers half of what the wheel leaves. Pressure on separate keys counts as the hardest key held, because the pad belongs to the whole track. Aftertouch on channel 10, where drum pads play, is ignored.

## MiniLab 37

Plug it in and **Minilab37 MIDI** plays. NOTE listens for Shift + pad transport controls and Mackie buttons on the companion DAW input even if it appears later or reconnects independently. Pairing requires exactly one MiniLab MIDI input and one MiniLab DAW input. Use the keyboard's ARTURIA program (Shift + Pad 3). Use All channels so the keys, sliders and modulation strip can send on different channels. Reserve channel 10 for the drum pads. If the piano keys sound like chords, briefly tap Hold while pressing Shift and check that Chord mode is off. Oct− and Oct+ together center the keyboard. In NOTE, Free mode with C selected plays all twelve pitches without transposition. If only the low octave plays chords, turn off Low octave plays chords in Chords.

| Control | Assignment |
| --- | --- |
| Large dial | Turn to move the blue outline and diamond through the instruments in the order Sound lists them. The selected instrument keeps playing until you click the dial. |
| Shift + dial | Browse occupied preset slots for the current instrument. Shift-click recalls one. Save slots in Sound first. |
| Knobs 1–2 | X and Y on the current instrument’s Sound pad |
| Knobs 3–5 | The three named Sound knobs, such as Hammer, Pedal and Tape on Piano |
| Knobs 6–8 | Master level, armed track pan and armed track level |
| Four sliders | Track levels 1–4, or 5–6 on the second bank when track 5 or 6 is armed. Only existing tracks respond. |
| Modulation strip | Lifts Sound pad Y from your setting and returns it at rest. On Electric piano this adds tremolo. On Piano it changes room size. Use All channels, since the strip can send CC1 on channel 13. |
| Pad bank A | Kick, snare, closed hat, open hat, clap, rim, low tom, mid tom |
| Pad bank B | High tom, crash, ride, percussion, kick, snare, closed hat, open hat |
| Hold Shift + pads | Top right toggles Loop. The bottom row has Stop, Play and Record, from left to right. Play needs a song with something to play. Stop also ends a recording. |
| DAW port | MiniLab CC 105–108 and Mackie Loop, Stop, Play and Record. Mackie rewind and fast-forward select adjacent tracks. |

The four track faders respond immediately, even when their physical positions differ from the mix. A learned fader for a specific track works the same way. The bottom is off, about three quarters is 0 dB, and the top is +6 dB. The factory switch controls the default knobs, sliders, modulation and transport. Channel 10 drum routing is separate. Selecting Channel 10 explicitly plays those notes as keys instead.

NOTE sends the candidate name to the MiniLab 37 display while you browse and the playing name after selection. It uses the paired DAW output and leaves the keyboard program alone. The keyboard may show its own controls instead, depending on its current program.

## Record the wheels

Record some notes on a MIDI track and move the pitch or modulation strip. For a clear first test, choose Analog synth and move the Sound pad up toward Brass so the chord sustains. Bend the pitch, let it return to center and sweep modulation. Stop, then play the take with the keyboard disconnected.

Pitch bend, the mod wheel and aftertouch travel with the recorded part, from every controller. The take keeps the pad height you heard, so it plays back without the controller. The sound of a sweep depends on the instrument. A pluck can fade before you finish the gesture.

The desktop player and audio export follow the movements. Song MIDI export writes pitch bend, and the recorded pad height as CC1. A receiving synth decides how to interpret CC1. Keep a separate copy before editing the song in an older version, which can drop the wheel data when saving.

## MIDI Learn

Option-click an instrument knob or Level in Sound, or a track or Master fader, pan or EQ in Mixer, then move a hardware control. Sound follows the armed instrument. Glide is one assignment for all four synths. Mixer stays with the strip you clicked.

For other targets open Settings → MIDI → Controllers. Select an action, choose Absolute for ordinary knobs and faders or Relative for incremental encoders, press Learn and move a control within 20 seconds. Each learned binding uses the selected device ID and name, MIDI channel and CC number. If a USB port ID changes, NOTE restores the mapping by name only when exactly one connected input and one saved mapping match that name. A control learned on one device does nothing on another. The first message during Learn assigns the control. Forget removes learned controls for that action and restores factory behavior. Assign Unassigned to silence a factory control. Sustain, emergency reset messages and MiniLab Shift remain reserved.

MIDI input shows the most recent note, pad or controller and its action. Watch it while testing an unfamiliar keyboard. Buttons should send a nonzero press and zero release. Browse actions expect a relative dial. Other keyboards can use General MIDI drum notes on channel 10. Arbitrary pad-note learning, LED feedback and HUI transport are not implemented in this preview.

## Playing on the web

In a browser with Web MIDI, allow MIDI access and play a key. Open Sound and choose MIDI for Soft, Normal or Hard. Normal matches the Mac app. Choose Custom to see what your keyboard sends and adjust how it plays. The browser saves the response for each keyboard on this device. With multiple keyboards, play the one you want to adjust first. Channel 10 keeps its original pad velocities.

### Relative encoders

On a learned relative encoder, a single tick moves Sound by half a percent of its range. Faster turns can send several ticks per message, capped at five. Relative mixer level moves in 0.1 dB steps around unity and larger steps further down. A turn that crosses 0 dB lands there first. Absolute controls, factory mappings, instrument browsing and pickup retain their existing behavior.
