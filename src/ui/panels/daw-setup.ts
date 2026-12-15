// Offline instructions for NOTE's virtual MIDI source on this Mac. These choices
// never configure a host or opt in to an output. See docs/DAW-SETUP.md for sources.
import {h, key, picker, setting} from '../kit.js';

interface Guide {
  app: string;
  input: string;
  instrument: string;
  record: string;
  timing?: string;
  audio?: string;
}

const steinberg = {
  input: 'Choose Project → Add Track → Instrument. Pick a plug-in and select NOTE under Input Routing.',
  instrument: 'Add the track. Turn on Monitor and Record Enable. You can also change the input in the Inspector.',
  record: 'Click Record on the transport, then play in NOTE.'
};
const studio = {
  input: 'In Preferences → External Devices, choose Add → New Keyboard. Name it NOTE, set Receive From to NOTE and leave Send To empty.',
  instrument: 'Drag an instrument from the Browser to an empty track area. Choose NOTE as its input. Enable Monitor and Record Enable.',
  record: 'Click Record on the transport, then play in NOTE.'
};

const guides: Guide[] = [
  {app: 'Ableton Live',
    input: 'In Live’s Settings → Link, Tempo & MIDI, enable Track for the NOTE input.',
    instrument: 'Load an instrument on a MIDI track. Choose MIDI From → NOTE → All Channels, set Monitor to Auto and arm the track.',
    record: 'Click Arrangement Record in Live and play in NOTE. Stop in Live and double-click the clip to edit the notes.',
    timing: 'Enable Link and Start Stop Sync in Live, then Sync Start/Stop in NOTE. Play and Stop sync when NOTE has a part to play. Start Arrangement Record in Live.',
    audio: 'In Live 12.4 or later, enable Link and Link Audio in both apps. On an audio track choose Audio From → Link Audio → NOTE → Mix. Set Monitor to Off if listening in NOTE. Arm the audio track and click Arrangement Record.'},
  {app: 'Bitwig Studio',
    input: 'Open Dashboard → Settings → Controllers. Add a Generic MIDI Keyboard and assign NOTE as its input port.',
    instrument: 'Load an instrument on a track. Select that keyboard as the input, arm the track and set monitoring to Auto.',
    record: 'Turn on Global Record and press Play to record in the Arranger. Play in NOTE.',
    timing: 'In Settings → Synchronization, set Transport Sync (IN) to Ableton Link. Turn on Link in the transport.'},
  {app: 'Cubase', ...steinberg,
    timing: 'In Cubase Pro 16, click Activate Ableton Link on the transport bar. This disables the project tempo track.'},
  {app: 'Digital Performer',
    input: 'In DP 12, choose Project → Add Track → Instrument Track and select a synth.',
    instrument: 'Record-enable the track and turn on MIDI Patch Thru. With Studio → Multi Record off, the input is Any. With it on, choose NOTE and the desired channel.',
    record: 'Click Record in the Control Panel and play in NOTE.'},
  {app: 'Fender Studio Pro', ...studio,
    timing: 'Choose Preferences → Advanced → Synchronization → Activate Ableton Link.'},
  {app: 'FL Studio',
    input: 'Open Options → MIDI settings. Select NOTE under Input and turn on Enable.',
    instrument: 'Choose an empty pattern and select an instrument in the Channel Rack. If switching apps cuts the sound, disable Auto close in Audio settings.',
    record: 'Right-click Record and check Note. Click Record, then Play. Play in NOTE and check the channel’s Piano roll.'},
  {app: 'GarageBand',
    input: 'Add a Software Instrument track in GarageBand. It listens to available MIDI inputs automatically.',
    instrument: 'Choose a sound in the Library and leave that track selected. Play a key in NOTE to hear it.',
    record: 'Press R in GarageBand, then play in NOTE. Stop in GarageBand to see the recorded region.'},
  {app: 'Logic Pro',
    input: 'Create a software instrument track and choose a patch in the Library.',
    instrument: 'Select the track. In the Track inspector choose MIDI In Port → NOTE. Turn on Record Enable.',
    record: 'Press R in Logic, then play in NOTE. Stop in Logic to see the MIDI region.',
    timing: 'Control-click Sync on Logic’s control bar and choose Ableton Link. If Sync is hidden, add it in Customize Control Bar.'},
  {app: 'Maschine',
    input: 'Open Maschine standalone. In Preferences → MIDI → Input, switch on the status for NOTE.',
    instrument: 'Select a Sound with an instrument. The default Focus input mode sends notes to that Sound.',
    record: 'Select an empty Pattern. Click Play, then Record in the header and play in NOTE.',
    timing: 'Turn on LINK in the Maschine header.'},
  {app: 'MPC Beats',
    input: 'Choose MPC Beats → Preferences → MIDI/Sync. Under Input Ports enable Master for NOTE.',
    instrument: 'Select a track with a playable plug-in program. Master sends your notes to the selected program.',
    record: 'Choose an empty sequence. Click Record, then Play Start and play in NOTE. Use Overdub to add to an existing sequence.'},
  {app: 'Nuendo', ...steinberg},
  {app: 'Pro Tools',
    input: 'Choose Setup → MIDI → Input Devices and enable NOTE.',
    instrument: 'Create an Instrument track and insert a virtual instrument. Choose NOTE on all channels as the MIDI input. Enable Options → MIDI Thru and arm the track.',
    record: 'Click Record, then Play in the transport. Play in NOTE.',
    timing: 'Show Ableton Link from the Transport window menu and click Link. Conductor can make the session lead the tempo.'},
  {app: 'REAPER',
    input: 'Open Preferences → Audio → MIDI Inputs. Right-click NOTE and enable input.',
    instrument: 'Choose Insert → Virtual instrument on new track. Set the track input to MIDI → NOTE → All channels. Arm it and turn on input monitoring.',
    record: 'Click Record in REAPER and play in NOTE.'},
  {app: 'Reason',
    input: 'In Reason’s Settings → MIDI, find NOTE under Easy MIDI Inputs and make sure it’s enabled.',
    instrument: 'Create an instrument. Click its device icon in the sequencer to give it Master Keyboard Input. Check that the note lane’s Record Enable button is red.',
    record: 'Click Record on Reason’s transport and play in NOTE.',
    timing: 'Choose Options → Sync → Ableton Link in Reason.'},
  {app: 'Studio One', ...studio,
    timing: 'In Studio One Pro 7, enable Ableton Link in the synchronization settings.'},
  {app: 'Waveform',
    input: 'In Settings → MIDI Devices, enable NOTE as an input.',
    instrument: 'Choose NOTE on an empty track. Enable Input Monitoring in the input properties and drag a synth before Volume & Pan.',
    record: 'Click the red R on the input to arm it. Click Record in the transport and play in NOTE.',
    timing: 'Turn on Ableton Link in Waveform Pro 14.'},
  {app: 'Other DAW',
    input: 'Enable NOTE in the app’s MIDI input settings. If the port is missing, refresh the input list after turning on MIDI Out.',
    instrument: 'Load an instrument on a MIDI or instrument track. Choose NOTE on all channels, enable input monitoring and arm the track.',
    record: 'Start recording in the receiving app and play in NOTE. Check the track for a MIDI clip.'}
];

export function dawSetup() {
  let selected: Guide | null = null;
  const steps = h('ol');
  const timing = h('p');
  const audio = h('p');
  const done = key('Done', {compact: true, run: () => {
    show(null);
    choice.el.focus();
  }});
  const title = h('div', 'daw-heading', h('strong', null, 'Record MIDI'), done);
  const channels = h('p', null, h('strong', null, 'Channels'), ' NOTE sends tracks 1–6 on matching channels and drums on channel 10.');
  const detail = h('div', 'daw-steps', title, steps, channels, timing, audio);
  detail.id = 'settings-daw-steps';
  detail.hidden = true;
  steps.setAttribute('aria-live', 'polite');
  const choice = picker<Guide | null>({
    label: 'DAW setup guide', width: 260, value: () => selected,
    options: [{value: null, label: 'Choose a DAW'}, ...guides.map(value => ({value, label: value.app}))],
    items: () => guides.map(g => ({label: g.app, checked: g === selected, run: () => show(g)})),
    choose: show, hint: 'show recording steps without changing any connections'
  });
  choice.el.id = 'settings-daw-guide';
  choice.el.setAttribute('aria-controls', detail.id);
  const row = setting('Setup guide', choice.el, 'Choose your recording app to see the steps.');
  const block = h('div', 'daw-guide', row, detail);
  function show(guide: Guide | null) {
    selected = guide;
    choice.sync();
    detail.hidden = !guide;
    if (!guide) return;
    steps.replaceChildren(...['Turn on MIDI Out in NOTE. Keep the track unmuted. Link is optional.', guide.input, guide.instrument, guide.record]
      .map(text => h('li', null, text)));
    timing.replaceChildren(h('strong', null, 'Tempo'), ' ', guide.timing
      ? 'Turn on Link in NOTE. ' + guide.timing
      : 'Set the same BPM in both apps. You can play and record MIDI without Link.');
    audio.replaceChildren(h('strong', null, 'NOTE sound'), ' ', guide.audio ||
      'Choose File → Export universal folder… in NOTE. Open info.txt for the tempo and import steps. Use Mix.wav for the full mix or “As heard” for separate tracks.');
    block.scrollIntoView({block: 'nearest'});
  }
  return block;
}
