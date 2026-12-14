# Device acceptance

What desktop emulation cannot prove. Run on the release URL (https, `/note/`), not localhost. Write down device, OS and browser version, and the release id (About, or `sw.js?v=` in the network panel).

Devices: iPhone (Safari), iPad (Safari, ideally one with a home indicator), one Android phone (Chrome). Peripherals: a USB MIDI keyboard with sustain pedal, a Bluetooth MIDI controller if you own one, wired headphones, the built-in mic.

## 1. Install and launch
- [ ] iPhone/iPad: Share → Add to Home Screen. Icon is the white mark on the dark casing, crisp, no white corners. Name reads NOTE.
- [ ] Android: Install app (menu). Maskable icon fills the launcher shape; the mark is not clipped.
- [ ] Launch from the icon: no browser bars, status bar is dark and translucent over the casing, no white flash on start.
- [ ] Portrait: scene title and readout sit below the status bar/notch; keys sit above the home indicator; nothing is cut off at either end.
- [ ] Landscape (both directions): keys, rail and frame clear the notch and rounded corners; the far-left and far-right keys play.

## 2. Rotation
- [ ] Rotate while holding a chord, while the scene tray is open, and while a menu is open. Layout settles in under a second; held notes release or keep sounding as they would on desktop; nothing ends up under the notch.
- [ ] Rotate during a recording: the film keeps its original frame (see Recording contract in RELEASE.md).

## 3. Touch, latency, MIDI
- [ ] Tap each key in one octave quickly with one finger, then a three-finger chord. Every note sounds; no double-tap zoom, no page scroll or bounce.
- [ ] Latency feel: tap a key along with a metronome at 100 BPM for 30 s. It should feel immediate; note anything that feels late (compare Rhodes and Grand piano).
- [ ] USB MIDI (iPad/Android; iPhone with a USB-C/Lightning adapter): plug in, notes play at the right velocity; unplug mid-chord releases everything.
- [ ] Sustain pedal: hold, play, release — notes ring then stop; unplugging with the pedal down does not leave notes stuck.
- [ ] Bluetooth MIDI: pair in system settings first, then reopen NOTE; it appears as an input. Note latency compared with USB.
- [ ] Mic: choose the microphone as an audio input (docs/device-setup.md). Permission prompt appears once; level moves; denying it leaves the instrument playable.

## 4. Offline
- [ ] Open the app online once and wait ten seconds (the shell, about 6.5 MB, downloads in the background).
- [ ] Airplane mode, force-quit, launch from the icon: the instrument opens on Constellation and plays. Pool also works.
- [ ] Scenes you have not opened while online do not load offline (the scene stays dark). Open a scene once online and it then works offline. Signal footage needs the network. Play the stock piano with the engine available offline.
- [ ] Back online after a new deploy: the next launch or reload uses the new release (check the `sw.js?v=` id). If anything looks stuck, open `/note/?sw=0` once, then reload.

## 5. Heat and endurance (15 minutes per heavy scene)
For each of Aquarium, Living Garden, Night Passage, Signal and Constellation: plugged in, brightness at 75%, play continuously (or run an accompaniment) for 15 minutes.
- [ ] Note the time when the device feels warm, any frame-rate drop you can see, any audio crackle, and whether iOS dims the screen or Android shows a heat warning.
- [ ] Repeat the worst scene on battery; note battery drop over 15 minutes.
- [ ] No "graphics were interrupted" message, no reload, no audio dropout after the device is locked and unlocked.

## 6. Recording and export on the device
- [ ] Record a 2-minute take with keys and the scene. Stop, play it back in the shelf.
- [ ] Download the film and the WAV. iOS: they land in Files (or the share sheet); Android: Downloads. Both play in the system player with sound in both channels.
- [ ] Lock the screen during a recording: the take stops with a clear message and what was captured is still downloadable.
- [ ] Reload after saving: the take is still in the shelf.

## 7. MIDI keyboard (needs real hardware)
Headless tests drive the real Web MIDI code with a simulated port; these need a physical keyboard. Use a USB keyboard with pitch wheel and sustain pedal (and a Bluetooth controller if available).
- [ ] Pitch wheel: hold a chord, sweep the wheel fully up and down. Pitch follows smoothly to ±2 semitones with no zipper noise or clicks; releasing the wheel returns exactly to pitch.
- [ ] Strike a note with the wheel already bent: it starts bent. Record a take doing this, export the Session zip, open the MIDI in a DAW: the Played track shows the bends, with bend range 2.
- [ ] Hot-plug: open NOTE with the keyboard unplugged, connect MIDI, plug it in: it appears and plays without a reload. Unplug mid-chord with the pedal down: everything stops; plug it back in: it is selected again and plays.
- [ ] With two keyboards, unplug the selected one: NOTE does not switch to the other; choose the other from the list and it plays.
- [ ] Reload the page with two keyboards connected: after Connect, the last chosen keyboard is selected.
- [ ] Soft playing: play as quietly as the keyboard allows (velocity under 20). Notes are quiet but clearly audible on Rhodes, Grand piano and Organ.
- [ ] Keyboards that send MIDI clock or active sensing: no stuck notes, no extra notes, the activity lamp only flickers when you play.
- [ ] Panic: the keyboard's all-notes-off (or a DAW sending CC123) releases everything, including pedal-held notes.
- [ ] Switch to another app while holding keys and the pedal, come back: nothing is left ringing.
- [ ] Mod wheel does nothing (expected).
- [ ] Timing feel: play along with an accompaniment and the metronome for a minute; backing, click and loop feel locked together. Bluetooth MIDI input latency is the OS's and the controller's; note it compared with USB.

Record results (pass, fail, notes) with the release id. Anything failing here is a release blocker for the devices it affects.
