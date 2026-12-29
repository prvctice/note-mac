/* Mac releases, newest first. Home's What's new lists them; the signed updater shows the newest one's notes before it
   installs. A release says what was added and what was fixed, one plain line each: no title, no selling. A fix names
   what was wrong. */
/**
 * `notes` is the same lists as text, for the updater (at most 650 characters: scripts/release-mac.mjs).
 * @typedef {{readonly version: string, readonly added: readonly string[], readonly fixed: readonly string[], readonly notes: string}} Release
 */

/** @param {string} version @param {{added?: readonly string[], fixed?: readonly string[]}} changes @returns {Release} */
function release(version, {added = [], fixed = []}) {
  /** @param {string} name @param {readonly string[]} lines */
  const list = (name, lines) => lines.length ? [[name, ...lines.map(line => '• ' + line)].join('\n')] : [];
  return {version, added, fixed, notes: [...list('Added', added), ...list('Fixed', fixed)].join('\n\n')};
}

/** @type {readonly Release[]} */
export const releases = [
  release('0.12.0', {
    added: [
      'Whiskers, a visual',
      'Time signatures',
      'A piano roll with velocities',
      'Triplets and quantize strength',
      'Move, copy, insert or delete bars across every track',
      'Reverb and low cut for each track',
      'Shared effects with sends',
      'Automation for most controls',
      'Volume and fades on recordings',
      'Loudness in the Mixer and Export',
      'Several MIDI controllers at once',
      'Daily backups and Recently deleted',
    ],
    fixed: [
      'Loop takes lost pitch and mod wheel moves',
      'Choosing an instrument changed the reverb on recordings',
      'Notes stuck when changing windows',
      'A damaged song could stop NOTE from saving',
      'The playhead moved unevenly',
    ],
  }),
  release('0.11.0', {
    added: [
      'Eight colors for NOTE in Settings → Look',
      'Dark or Light for every color except black',
      'Signal and Shimmer export as video',
    ],
    fixed: [
      'Exported videos could miss Dance Floor’s dancers or Cumulus’s clouds',
      'The Mixer lost its left margin with five or more tracks',
      'The buttons beside the tracks were out of line',
      'Rounded corners came in different sizes',
      'The window’s border was wider at the sides than at the bottom',
    ],
  }),
  release('0.10.0', {
    added: [
      'Reed 71, Pocket Bass and Parlor Poly instruments',
      'Static and Halation visuals, favorite visuals',
      'Glide on Star Saw, Parlor Poly and Waves',
      'Knob and pad moves are recorded',
      'Drop audio files on a track',
      'Recordings follow the song’s tempo',
      'A bass that follows the chords',
      'Warm and Loud finishes in Export',
      'Undo for sounds, the mixer and tempo',
      'Updates download by themselves',
    ],
    fixed: [
      'Recordings landed slightly late',
      'Recall split a phrase when a knob moved',
      'The Envelope filter did nothing',
      'Sound stayed off after replugging headphones',
      'The loop stayed after its take was deleted',
      'Quitting could end an export without asking',
    ],
  }),
  release('0.9.30', {
    added: [
      'Live camera in the Signal and Shimmer visuals, with Mirror',
      'Blue Hour, an ocean visual',
    ],
    fixed: [
      'MIDI controllers plugged in after launch were not found',
      'The Visual panel closed when it was made narrow',
    ],
  }),
  release('0.9.29', {
    added: [
      'Studio Piano, the new starting sound, with Muted to Open, room size and Wood controls',
      'Piano is still available, and songs that use it are unchanged',
    ],
  }),
  release('0.9.28', {
    fixed: [
      'Single notes could jump out of Piano chords',
      'Piano could buzz on short, hard strikes and repeated notes',
      'A MIDI clip with a trimmed start could not move to the start of the song',
    ],
  }),
  release('0.9.27', {
    fixed: [
      'Piano rang unevenly from key to key',
      'Low notes were rough on Electric piano and Bells',
      'Analog synth responded too little to a light touch',
      'Instruments made from a recording could cut the start or end of a note short',
    ],
  }),
  release('0.9.26', {
    added: [
      'Pitch and modulation wheels are recorded, and included in playback, audio exports and MIDI exports',
      'The MiniLab 37 dial browses instruments. Press it to select',
      'Look again, in Settings → MIDI, scans for a missing keyboard',
    ],
  }),
  release('0.9.25', {
    added: [
      'Keyboard response in Settings → MIDI: Soft, Normal, Hard or Custom, remembered for each keyboard',
      'Settings → DAW, which now holds MIDI Out and Link',
    ],
  }),
  release('0.9.24', {
    added: [
      'MIDI Learn for knobs, faders and buttons, in Settings → MIDI → Controllers',
      'MiniLab 37 controls for mixer levels, pads and transport',
      'Keyboards reconnect by themselves and keep their channel',
    ],
    fixed: [
      'Hard strikes on Piano were harsh, most of all on C♯4',
    ],
  }),
  release('0.9.23', {
    added: [
      'Three presets for each instrument, in Sound',
      'Duplicate a track with or without its content, in its ⋯ menu',
      'Instrument settings are remembered before anything is recorded',
    ],
  }),
  release('0.9.22', {
    added: [
      'Click volume for the metronome and count-in. Click the tempo display to change it. At 0%, the beat lights keep going',
    ],
  }),
  release('0.9.21', {
    added: [
      'Star Saw, a synth with a phaser, in Sound → System',
    ],
  }),
  release('0.9.20', {
    added: [
      'File → Export universal folder: aligned WAV tracks, MIDI where available, a reference mix and import instructions',
    ],
    fixed: [
      'Record was available in MIDI Only mode, where the DAW does the recording',
    ],
  }),
  release('0.9.19', {
    added: [
      'Setup guides for 16 recording apps, in Settings → DAW',
      'MIDI Out, Link and Link Audio',
      'Microphone recording. Choose Audio on an empty track',
    ],
  }),
];
