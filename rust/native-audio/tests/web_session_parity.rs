//! The web session (`note_web_session::WebSession`, the browser build's
//! engine) against the desktop host it copies: the same script of live
//! events (choose an instrument, keys, the sustain pedal, the pad, the
//! knobs, the Sound square) played into a desktop `Host` offline and into
//! a `WebSession` natively, block by block, and the device output compared
//! sample for sample (docs/web/SOUND-CORE.md, "Against the desktop host").
//!
//! The desktop side is driven only through the entry points the app uses:
//! `Host::put_instrument` for each stock instrument (the order the web
//! session installs them, so both draw the same seeded host noise),
//! `Host::select_instrument`, `MidiPlayer` packets for keys and the pedal
//! (as a keyboard plays), `SoundAction::Controls` for the pad and knobs,
//! and for the Sound square the actions `src/desktop/square.ts` sends (the
//! instrument's own field or a shipped character for each field, then the
//! two axes). Nothing plays aloud: both render into buffers.
use note_native_audio::control::sound::{Field, SoundAction, SoundTarget};
use note_native_audio::control::{Choice, Host, MidiPlayer};
use note_native_audio::render::{Renderer, SeededEntropy, BLOCK};
use note_core::config::TRACK_COUNT;
use note_core::web_control::{Op, Scope, WebControl};
use note_web_session::{WebSession, CLICK_LOOP, CLICK_METRONOME, LIVE_KEYS, SUITE};

const RATE: u32 = 48000;
const SEED: u64 = 0x5eed_0f_ab1e;
/// Blocks both sides run before the script, the instruments bound.
const SETTLE_BLOCKS: usize = 24;

#[derive(Clone, Copy, Debug)]
enum Live {
    /// A key down: MIDI key and velocity byte.
    On(u8, u8),
    Off(u8),
    Pedal(bool),
    /// A player control by name (`pad_x`, `pad_y`, `k1`..`k3`).
    Control(&'static str, f64),
    /// The Sound square at (x, y).
    Square(f64, f64),
    /// The square's Reset: the instrument plays as it was made.
    SquareReset,
    /// The app's volume.
    Volume(f64),
    /// Another stock instrument chosen (its `SUITE` index).
    Select(usize),
    /// The Sound panel's attack, release (seconds) and Tone (0..1).
    Sound(f64, f64, f64),
    /// The click key (the page's `click` message without an action: a
    /// tap toggles the free metronome).
    ClickTap,
    /// The click switched on or off (`click`, `set`).
    ClickSet(bool),
    /// The tempo control (`tempo`).
    Tempo(f64),
}

/// The desktop host offline.
struct Desk {
    host: Host,
    renderer: Renderer,
    midi: MidiPlayer,
    /// The square's fields as `square.ts` holds them (axes per field).
    fields: Option<[[f64; 2]; 2]>,
    id: &'static str,
    refused_controls: u32,
}
impl Desk {
    fn new(id: &'static str) -> Self {
        let (renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive(port, RATE, None).unwrap();
        // The website holds fewer notes (its CPU); the policy past the limit
        // is one, so these compare the two at its number.
        host.hold_at_most(LIVE_KEYS);
        // The web session keeps every stock instrument loaded (ten of the
        // renderer's twelve plan slots); the desktop host parks the ones
        // used longest ago past `LOADED_TARGET` (eight), and one reloaded
        // on use draws its host noise again: another rendition of the same
        // instrument. Pinned here (as an audition pins one), every one
        // stays loaded, as in the web session.
        for (sid, _) in SUITE {
            host.pin_instrument(sid).unwrap();
        }
        for (sid, json) in SUITE {
            host.put_instrument(sid, json).unwrap();
        }
        host.select_instrument(Choice::Custom(id.to_owned()))
            .unwrap();
        Self {
            host,
            renderer,
            midi: MidiPlayer::default(),
            fields: None,
            id,
            refused_controls: 0,
        }
    }
    fn block(&mut self) -> Vec<f32> {
        let mut out = vec![0.0f32; BLOCK * 2];
        // Into this buffer only (no device): `true` keeps the samples, as
        // the web session's pull does.
        self.renderer.output(&mut out, 2, true);
        let now = self.host.now();
        self.host.pump(now).unwrap();
        out
    }
    fn apply(&mut self, event: Live) {
        match event {
            Live::On(key, velocity) => self
                .midi
                .packet(&mut self.host, &[0x90, key, velocity])
                .unwrap(),
            Live::Off(key) => self.midi.packet(&mut self.host, &[0x80, key, 0]).unwrap(),
            Live::Pedal(down) => self
                .midi
                .packet(&mut self.host, &[0xB0, 64, if down { 127 } else { 0 }])
                .unwrap(),
            Live::Control(name, value) => {
                // An instrument without that control refuses it (the Phase
                // 77 has none); the web session must refuse it too.
                let refused = self
                    .host
                    .sound(SoundAction::Controls {
                        target: SoundTarget::Track(0),
                        values: vec![(name.to_owned(), value)],
                    })
                    .is_err();
                self.refused_controls += u32::from(refused);
            }
            Live::Square(x, y) => self.square(x, y),
            Live::SquareReset => {
                // `square.ts`'s release: each field the track has goes.
                if self.fields.take().is_some() {
                    for field in [Field::Attitude, Field::Environment] {
                        self.host
                            .sound(SoundAction::Choose {
                                target: SoundTarget::Track(0),
                                field,
                                character: None,
                            })
                            .unwrap();
                    }
                }
            }
            Live::Select(index) => {
                self.host
                    .select_instrument(Choice::Custom(SUITE[index].0.to_owned()))
                    .unwrap();
                self.id = SUITE[index].0;
            }
            Live::Sound(attack, release, brightness) => {
                let sound = self.host.snapshot().sound;
                self.host
                    .set_sound(note_native_audio::control::SoundSettings {
                        attack,
                        release,
                        brightness,
                        ..sound
                    })
                    .unwrap();
            }
            Live::Volume(volume) => {
                let sound = self.host.snapshot().sound;
                self.host
                    .set_sound(note_native_audio::control::SoundSettings { volume, ..sound })
                    .unwrap();
            }
            // What the desktop shell makes of the page's messages
            // (`src-tauri` `translate`: `song_control::click_command`, and
            // `hand_tempo` for an admitted tempo).
            Live::ClickTap => {
                let command = note_core::song_control::click_command(None, None).unwrap();
                self.host.hand_click(command).unwrap();
            }
            Live::ClickSet(on) => {
                let command = note_core::song_control::click_command(Some("set"), Some(on)).unwrap();
                self.host.hand_click(command).unwrap();
            }
            Live::Tempo(bpm) => {
                assert!(note_core::song_control::admits_tempo(bpm));
                self.host.hand_tempo(bpm, None).unwrap();
            }
        }
    }
    /// What `square.ts` sends: the first move chooses both fields (the
    /// instrument's own, else Worn cassette and Small wood room), then
    /// each field's axes (x moved, y kept).
    fn square(&mut self, x: f64, y: f64) {
        let target = SoundTarget::Track(0);
        if self.fields.is_none() {
            let compiled = note_native_audio::note_instrument::compile(
                note_native_audio::note_instrument::suite(self.id).unwrap(),
            );
            let mut axes = [[0.0; 2]; 2];
            for (n, field) in [Field::Attitude, Field::Environment]
                .into_iter()
                .enumerate()
            {
                let own = compiled
                    .as_ref()
                    .ok()
                    .and_then(|c| c.chain())
                    .and_then(|c| c.field(field))
                    .map(|f| f.axes);
                let action = match own {
                    Some(a) => {
                        axes[n] = a;
                        SoundAction::Own { target, field }
                    }
                    None => {
                        let character = match field {
                            Field::Attitude => "worn-cassette",
                            Field::Environment => "small-wood-room",
                        };
                        axes[n] = self.character_axes(character, field);
                        SoundAction::Choose {
                            target,
                            field,
                            character: Some(character.to_owned()),
                        }
                    }
                };
                self.host.sound(action).unwrap();
            }
            self.fields = Some(axes);
        }
        let fields = self.fields.as_mut().unwrap();
        for (n, (field, value)) in [(Field::Attitude, x), (Field::Environment, y)]
            .into_iter()
            .enumerate()
        {
            fields[n][0] = value.clamp(0.0, 1.0);
            let [x, y] = fields[n];
            // Refused ("no running chain") once another instrument plays
            // that leaves the field out; the host keeps the position.
            let _ = self.host.sound(SoundAction::Axes {
                target,
                field,
                x,
                y,
            });
        }
    }
    fn character_axes(&self, id: &str, field: Field) -> [f64; 2] {
        let characters = note_sound_core_characters();
        characters.get(id, field).unwrap().info.axes
    }
}
fn note_sound_core_characters() -> note_sound_core::Characters {
    note_sound_core::Characters::shipped()
}

/// The web session, natively, with the page's song control
/// (`note_core::web_control`) driven as `src/web/host.js` drives it: each
/// page message and each pump gives one batch of ops, which the processor
/// applies to the session at the next quantum, the frame the control read
/// as the call's frame (`src/web/engine-session.js` `batch`).
struct Web {
    session: WebSession,
    control: WebControl,
    refused_controls: u32,
    /// Following the song as `host.js` `follow` does (the song tests): what
    /// each engine track plays and the track the player's keys play.
    follows: bool,
    engine: [Option<String>; TRACK_COUNT],
    play: usize,
}
impl Web {
    fn new(id: &str) -> Self {
        let mut session = WebSession::new(RATE, 0, SEED).unwrap();
        session.install_suite().unwrap();
        let index = SUITE.iter().position(|(s, _)| *s == id).unwrap();
        session.select(0, index).unwrap();
        let control = WebControl::new(session.now(), id).unwrap();
        Self {
            session,
            control,
            refused_controls: 0,
            follows: false,
            engine: std::array::from_fn(|i| (i == 0).then(|| id.to_owned())),
            play: 0,
        }
    }
    /// `host.js` `follow`: after each call, the player's keys play the armed
    /// track (the keys held on the track before let go), the armed track
    /// plays the player's instrument and every other its own (else the
    /// player's), one `select` per change (and one on the newly armed
    /// track, the player's choice there).
    fn follow(&mut self) {
        if !self.follows {
            return;
        }
        let armed = self.control.armed();
        let selection = self.control.selection().to_owned();
        let instruments = self.control.track_instruments().to_vec();
        let mut armed_now = false;
        if armed != self.play && armed < TRACK_COUNT {
            self.session.release_all(self.play).unwrap();
            self.play = armed;
            self.session.arm(armed).unwrap();
            armed_now = true;
        }
        for t in 0..TRACK_COUNT {
            let want = if t == self.play {
                selection.clone()
            } else {
                instruments.get(t).cloned().flatten().unwrap_or(selection.clone())
            };
            let Some(index) = SUITE.iter().position(|(s, _)| *s == want) else {
                continue;
            };
            if self.engine[t].as_deref() != Some(want.as_str()) || (t == self.play && armed_now) {
                self.session.select(t, index).unwrap();
                self.engine[t] = Some(want);
            }
        }
    }
    fn block(&mut self) -> Vec<f32> {
        assert_eq!(self.session.pull(BLOCK), 0);
        self.session.service().unwrap();
        // Overload relief (the browser processor's) is never engaged here:
        // nothing it would stop is ever stopped, so the bits are the
        // desktop's (docs/web/WEB-SPEED.md).
        assert_eq!(self.session.relief_shed(), (0, 0), "relief engaged in a parity run");
        let out = self.session.output[..BLOCK * 2].to_vec();
        // The page pumps the control on the renderer's clock.
        self.control.pump(self.session.now()).unwrap();
        self.batch();
        self.follow();
        out
    }
    /// The control's ops since the last batch, applied as the processor
    /// applies a batch message.
    fn batch(&mut self) {
        let call = self.session.frame();
        let scope = |s: Scope| match s {
            Scope::Loop => CLICK_LOOP,
            Scope::Metronome => CLICK_METRONOME,
        };
        for op in self.control.take_ops() {
            match op {
                Op::ClickVolume { percent } => self.session.set_click_volume(percent).unwrap(),
                Op::Click { at, accent, scope: s } => {
                    self.session.click(at, accent, scope(s), call).unwrap()
                }
                Op::CancelClicks { scope: s, from } => {
                    self.session.cancel_clicks(s.map(scope), from).unwrap()
                }
                Op::NoteOn {
                    midi,
                    velocity,
                    when,
                    track,
                } => self.session.song_on(track, midi, velocity, when).unwrap(),
                Op::NoteOff { midi, when, track } => {
                    self.session.song_off(track, midi, when).unwrap()
                }
                Op::RecallNote { on, midi, velocity } => {
                    self.session.recall_note(on, u32::from(midi), f64::from(velocity)).unwrap()
                }
                Op::CancelNotes { now } => self.session.song_cancel(now).unwrap(),
                Op::MoveTracks { moves } => self.session.song_move(&moves).unwrap(),
                Op::AuditionOn {
                    track,
                    midi,
                    velocity,
                } => self.session.audition_on(track, midi, velocity).unwrap(),
                Op::AuditionOff { track, midi } => self.session.audition_off(track, midi).unwrap(),
                Op::Hit {
                    voice,
                    pad,
                    velocity,
                    when,
                    step,
                    sound,
                } => self.session.hit(voice, pad, velocity, when, step, &sound).unwrap(),
                Op::PadHit {
                    voice,
                    pad,
                    velocity,
                    step,
                    sound,
                } => self.session.pad_hit(voice, pad, velocity, step, &sound).unwrap(),
                // The engine's kits by id (`engine-session.js` maps the id to
                // its index; one it has not got plays the default).
                Op::Drums { kit, level, pan, reverb, low_cut } => self.session.set_drums(kit.as_deref(), level, pan, reverb, low_cut).unwrap(),
                // The Mixer, as `engine-session.js` hands it on.
                Op::MuteGates { mask, deferred } => self.session.set_mute_gates(mask, deferred).unwrap(),
                Op::Strip { strip, key, value } => self.session.set_strip(strip, usize::from(key), value).unwrap(),
                Op::Strips { strips } => {
                    for (i, s) in strips.iter().enumerate() {
                        self.session.stage_strip(i, s.level, s.pan, [s.low, s.mid, s.high], (s.reverb, s.reverb_added), s.low_cut).unwrap();
                    }
                    self.session.send_strips().unwrap();
                }
                Op::Spectrum { strip } => self.session.set_spectrum(strip),
                // The page's own settings (`host.js` `restoreVoice`).
                Op::Voice { .. } | Op::SongSound { .. } => {}
            }
        }
    }
    fn message(&mut self, message: serde_json::Value) {
        self.control.at(self.session.now());
        self.control.message(&message).unwrap().expect("a control message");
        self.batch();
        self.follow();
    }
    fn apply(&mut self, event: Live) {
        // The player's keys play the armed track (`host.js` `playTrack`).
        let play = self.play;
        let s = &mut self.session;
        match event {
            // A MIDI velocity byte reaches the host as `v / 127` (the
            // shared pitch policy, `note_velocity(2, v)`).
            Live::On(key, velocity) => {
                s.play(play, f64::from(key), f64::from(velocity) / 127.0)
                    .unwrap();
            }
            Live::Off(key) => s.release(play, f64::from(key)).unwrap(),
            Live::Pedal(down) => s.pedal(play, down).unwrap(),
            Live::Control(name, value) => {
                let refused = s.set_controls(0, &[(name.to_owned(), value)]).is_err();
                self.refused_controls += u32::from(refused);
            }
            Live::Square(x, y) => s.square(0, x, y).unwrap(),
            Live::SquareReset => s.square_reset(0).unwrap(),
            Live::Volume(v) => s.set_volume(v).unwrap(),
            Live::Select(index) => s.select(0, index).unwrap(),
            Live::Sound(attack, release, brightness) => {
                s.set_sound(0, attack, release, brightness).unwrap()
            }
            Live::ClickTap => self.message(serde_json::json!({"type": "click"})),
            Live::ClickSet(on) => {
                self.message(serde_json::json!({"type": "click", "action": "set", "enabled": on}))
            }
            Live::Tempo(bpm) => self.message(serde_json::json!({"type": "tempo", "bpm": bpm})),
        }
    }
}

/// Both sides play `script` (events at block numbers) for `blocks` blocks
/// after settling: their device outputs.
fn play(id: &'static str, script: &[(usize, Live)], blocks: usize) -> (Vec<f32>, Vec<f32>) {
    let seeded = SeededEntropy::enter(SEED);
    let mut desk = Desk::new(id);
    drop(seeded);
    let mut web = Web::new(id);
    for _ in 0..SETTLE_BLOCKS {
        desk.block();
        web.block();
    }
    assert_eq!(desk.host.now(), web.session.now(), "the clocks agree");
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for n in 0..blocks {
        for (_, event) in script.iter().filter(|(at, _)| *at == n) {
            desk.apply(*event);
            web.apply(*event);
        }
        a.extend(desk.block());
        b.extend(web.block());
    }
    assert_eq!(
        desk.refused_controls, web.refused_controls,
        "{id}: the same moves refused"
    );
    (a, b)
}

/// The largest difference in dBFS (`-inf` when identical), the first
/// differing sample and the peak of the music.
fn compare(a: &[f32], b: &[f32]) -> (f64, Option<usize>, f64) {
    assert_eq!(a.len(), b.len());
    let mut worst = 0.0f64;
    let mut first = None;
    let mut peak = 0.0f64;
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        peak = peak.max(f64::from(x.abs()));
        if x.to_bits() != y.to_bits() {
            first.get_or_insert(i);
            worst = worst.max(f64::from((x - y).abs()));
        }
    }
    (20.0 * worst.log10(), first, 20.0 * peak.log10())
}

/// A phrase with pad, knob and Sound square moves: chords, a held note
/// through moves, the square reset and moved again, the volume, and the
/// mono instruments' legato (a note taking a held voice over, a lifted
/// key that was not sounding, a slide back to the key still down).
fn phrase() -> Vec<(usize, Live)> {
    use Live::*;
    vec![
        (0, On(48, 90)),
        (0, On(55, 70)),
        (2, On(64, 80)),
        (40, Control("pad_x", 0.8)),
        (60, Off(48)),
        (62, On(67, 100)),
        (70, Off(64)),
        (80, Control("k1", 0.2)),
        (90, Off(67)),
        (95, On(60, 60)),
        (100, Off(55)),
        (110, Square(0.75, 0.6)),
        (125, Control("pad_y", 0.3)),
        (140, On(72, 110)),
        (150, Off(60)),
        (160, Square(0.3, 0.9)),
        (175, Off(72)),
        (180, On(43, 85)),
        (182, On(47, 85)),
        (188, Off(43)),
        (200, Control("k2", 0.9)),
        (210, Off(47)),
        (220, On(50, 80)),
        (224, On(53, 95)),
        (232, Off(53)),
        (240, SquareReset),
        (244, Off(50)),
        (250, Control("k3", 0.65)),
        (255, On(62, 75)),
        (262, Square(0.9, 0.1)),
        (270, Volume(0.5)),
        (280, Off(62)),
    ]
}

/// The sustain pedal: notes let go under it ring on, a note restruck
/// under it, and all of them released as it lifts.
fn pedalled() -> Vec<(usize, Live)> {
    use Live::*;
    vec![
        (0, On(52, 80)),
        (4, Pedal(true)),
        (10, Off(52)),
        (20, On(59, 90)),
        (24, On(64, 70)),
        (30, Off(59)),
        (32, Off(64)),
        (50, On(64, 100)),
        (56, Off(64)),
        (80, Pedal(false)),
        (100, On(57, 85)),
        (110, Off(57)),
        (120, Pedal(true)),
        (124, On(45, 90)),
        (126, Off(45)),
        (160, Pedal(false)),
    ]
}

/// The Sound square moved, then another instrument chosen (the track keeps
/// its fields, rebuilt for it), played and moved there, then back.
fn instrument_changes(to: usize, back: usize) -> Vec<(usize, Live)> {
    use Live::*;
    vec![
        (0, On(52, 90)),
        (4, Square(0.8, 0.7)),
        (20, Off(52)),
        (30, Select(to)),
        (34, On(55, 80)),
        (40, Square(0.2, 0.4)),
        (60, Off(55)),
        (70, Select(back)),
        (72, On(57, 85)),
        (90, Square(0.6, 0.9)),
        (100, Off(57)),
        (110, SquareReset),
        (112, On(60, 70)),
        (130, Off(60)),
    ]
}

/// Play `script` on every stock instrument through both, and report each
/// one's largest difference (all must be bit-identical).
fn every_instrument(script: &[(usize, Live)], blocks: usize) {
    let mut report = Vec::new();
    let mut differing = Vec::new();
    for (id, _) in SUITE {
        let (desk, web) = play(id, script, blocks);
        let (worst, first, peak) = compare(&desk, &web);
        assert!(peak > -40.0, "{id} sounds ({peak:.1} dBFS)");
        report.push(format!(
            "{id}: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?}"
        ));
        if first.is_some() {
            differing.push(id);
        }
    }
    println!("{}", report.join("\n"));
    assert!(
        differing.is_empty(),
        "differ from the desktop: {differing:?}"
    );
}

#[test]
fn every_stock_instrument_plays_a_phrase_with_moves_as_the_desktop_host_does() {
    every_instrument(&phrase(), 320);
}

#[test]
fn a_track_keeps_its_sound_square_across_an_instrument_change_as_on_the_desktop() {
    // Each pair played twice: the plain instrument change in mid-phrase
    // (a release tail of the outgoing instrument ringing, the incoming one
    // chosen for the first time, then back), which must be bit-identical;
    // and the same with the Sound square moved before, during and after
    // it; both bit-identical.
    let plain = |to: usize, back: usize| -> Vec<(usize, Live)> {
        instrument_changes(to, back)
            .into_iter()
            .filter(|(_, e)| !matches!(e, Live::Square(..) | Live::SquareReset))
            .collect()
    };
    let mut report = Vec::new();
    let mut differing = Vec::new();
    for (n, (id, _)) in SUITE.iter().enumerate() {
        let to = (n + 1) % SUITE.len();
        let (desk, web) = play(id, &plain(to, n), 180);
        let (plain_worst, plain_first, _) = compare(&desk, &web);
        let (desk, web) = play(id, &instrument_changes(to, n), 180);
        let (worst, first, peak) = compare(&desk, &web);
        assert!(peak > -40.0, "{id} sounds ({peak:.1} dBFS)");
        report.push(format!(
            "{id} -> {}: plain change {plain_worst:.1} dBFS (first {plain_first:?}); with the square {worst:.1} dBFS (first {first:?})",
            SUITE[to].0
        ));
        if plain_first.is_some() || first.is_some() {
            differing.push(*id);
        }
    }
    println!("{}", report.join("\n"));
    assert!(
        differing.is_empty(),
        "an instrument change differs from the desktop: {differing:?}"
    );
}

#[test]
fn the_sound_panels_attack_release_and_tone_play_as_on_the_desktop() {
    // What the Sound panel's knobs send for an instrument without a pad
    // (the Phase 77's Release and Tone), on every stock instrument.
    use Live::*;
    let script = vec![
        (0, On(52, 90)),
        (10, Sound(0.004, 1.6, 0.35)),
        (12, Off(52)),
        (40, On(57, 80)),
        (60, Sound(0.05, 0.12, 0.9)),
        (62, On(60, 100)),
        (70, Off(57)),
        (90, Off(60)),
    ];
    every_instrument(&script, 160);
}

#[test]
fn the_sustain_pedal_holds_and_lets_go_as_on_the_desktop() {
    every_instrument(&pedalled(), 200);
}

#[test]
fn past_thirty_two_held_keys_the_oldest_is_let_go_as_on_the_desktop() {
    // 36 keys held at once on a bus of the website's 32, then all let go.
    use Live::*;
    let mut script = Vec::new();
    for n in 0..36u8 {
        script.push((usize::from(n) * 2, On(36 + n, 60 + n)));
    }
    for n in 0..36u8 {
        script.push((100 + usize::from(n), Off(36 + n)));
    }
    every_instrument(&script, 200);
}



/// An instrument chosen while keys are down and the pedal holds others:
/// the desktop's selection releases the player's notes first.
fn change_while_sounding(to: usize, back: usize) -> Vec<(usize, Live)> {
    use Live::*;
    vec![
        (0, On(48, 90)),
        (2, Pedal(true)),
        (4, On(55, 80)),
        (8, Off(55)),
        (10, On(64, 70)),
        (30, Select(to)),
        (34, On(60, 85)),
        (40, Off(64)),
        (44, Off(48)),
        (50, Pedal(false)),
        (60, Off(60)),
        (62, On(67, 95)),
        (70, Select(back)),
        (74, On(52, 75)),
        (90, Off(67)),
        (100, Off(52)),
    ]
}

#[test]
fn an_instrument_chosen_while_notes_sound_plays_as_on_the_desktop() {
    let mut report = Vec::new();
    let mut differing = Vec::new();
    for (n, (id, _)) in SUITE.iter().enumerate() {
        let to = (n + 1) % SUITE.len();
        let (desk, web) = play(id, &change_while_sounding(to, n), 180);
        let (worst, first, peak) = compare(&desk, &web);
        assert!(peak > -40.0, "{id} sounds ({peak:.1} dBFS)");
        report.push(format!(
            "{id} -> {}: {worst:.1} dBFS (first {first:?})",
            SUITE[to].0
        ));
        if first.is_some() {
            differing.push(*id);
        }
    }
    println!("{}", report.join("\n"));
    assert!(
        differing.is_empty(),
        "an instrument chosen mid-phrase differs from the desktop: {differing:?}"
    );
}

/// The metronome at `bpm`: switched on (the click key), a tempo change while
/// it runs, off in mid-bar and on again, with and without a held note
/// (`note`), and the click switched on while nothing plays (armed: silent).
fn metronome(bpm: f64, then: f64, note: bool) -> Vec<(usize, Live)> {
    use Live::*;
    let mut script = vec![
        (0, Tempo(bpm)),
        (3, ClickTap),
        (90, Tempo(then)),
        (170, ClickTap),
        (185, ClickSet(true)),
        (200, ClickSet(false)),
        (215, ClickTap),
        (300, ClickTap),
    ];
    if note {
        script.extend([(20, On(48, 90)), (60, On(55, 70)), (140, Off(48)), (230, Off(55)), (240, On(60, 100)), (280, Off(60))]);
    }
    script
}

#[test]
fn the_metronome_clicks_as_the_desktop_hosts_does() {
    // The click lane is the renderer's own (the same in both); the click
    // controller runs in the desktop host and in the web control. Tempos
    // across the range, a change while it runs (bpm, then), off in mid-bar.
    // The metronome is free and four to the bar on both hosts.
    let mut report = Vec::new();
    let mut differing = Vec::new();
    for (bpm, then) in [(60.0, 75.0), (100.0, 137.0), (137.0, 90.0), (200.0, 220.0)] {
        for note in [false, true] {
            let script = metronome(bpm, then, note);
            let seeded = SeededEntropy::enter(SEED);
            let mut desk = Desk::new(SUITE[0].0);
            drop(seeded);
            let mut web = Web::new(SUITE[0].0);
            for _ in 0..SETTLE_BLOCKS {
                desk.block();
                web.block();
            }
            let (mut a, mut b) = (Vec::new(), Vec::new());
            for n in 0..320 {
                for (_, event) in script.iter().filter(|(at, _)| *at == n) {
                    desk.apply(*event);
                    web.apply(*event);
                }
                a.extend(desk.block());
                b.extend(web.block());
            }
            let (worst, first, peak) = compare(&a, &b);
            // The clicks sound (the stretch before any note: clicks alone).
            let clicks = a[4 * BLOCK * 2..19 * BLOCK * 2]
                .iter()
                .fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(clicks > 0.01, "{bpm} bpm: the clicks sound ({clicks})");
            assert_eq!(web.session.late_clicks(), 0);
            report.push(format!(
                "{bpm} -> {then} bpm, {}: peak {peak:.1} dBFS, clicks {:.1} dBFS, difference {worst:.1} dBFS, first at {first:?}",
                if note { "with a held note" } else { "clicks alone" },
                20.0 * f64::from(clicks).log10()
            ));
            if first.is_some() {
                differing.push((bpm, note));
            }
        }
    }
    println!("{}", report.join("\n"));
    assert!(differing.is_empty(), "the metronome differs from the desktop: {differing:?}");
}

/// The page's three lanes as the desktop delivers them (`src-tauri`
/// `delivery.rs`: the host's snapshot in `note-desktop-protocol`'s wire
/// types; the song through `song_control::public_document`, as the desktop
/// writer and delivery read it).
fn desktop_lanes(host: &Host) -> serde_json::Value {
    use note_desktop_protocol as wire;
    use note_core::click_controller::ClickState;
    let s = host.snapshot();
    let l = s.looper.as_ref();
    let lane = l.map(|l| wire::LoopData {
        revision: l.revision,
        notes: l.notes.clone(),
        regions: l.regions.clone(),
        takes: l.takes.clone(),
        instruments: l.instrument_ids.to_vec(),
        quantize: l.quantize.to_vec(),
        quantize_strength: l.quantize_strength.to_vec(),
        document: l
            .document
            .as_ref()
            .as_ref()
            .map(note_core::song_control::public_document)
            .transpose()
            .unwrap(),
    });
    let transport = l.map(|l| wire::TransportState {
        state: l.state.clone(),
        position: l.position,
        at: l.at,
        rate: l.rate,
        tempo: l.tempo,
        pass: l.pass.clone(),
        can_undo: l.can_undo,
        can_redo: l.can_redo,
        answered: l.answered,
    });
    let click = wire::ClickState {
        enabled: s.click.enabled,
        beat: s.click.beat,
        count_in: s.click.count_in,
        volume: s.click.volume,
        state: match s.click.state {
            ClickState::Off => wire::ClickMode::Off,
            ClickState::Armed => wire::ClickMode::Armed,
            ClickState::Sounding => wire::ClickMode::Sounding,
        },
    };
    serde_json::json!({"loop": lane, "transport": transport, "click": click})
}
fn web_lanes(control: &WebControl) -> serde_json::Value {
    serde_json::json!({
        "loop": control.loop_lane().unwrap(),
        "transport": control.transport_lane(),
        "click": control.click_lane(),
    })
}
/// A page message as the desktop shell runs it (`src-tauri` `translate`,
/// then the session: a transport request answered whether it ran or was
/// refused): whether it was refused.
fn desktop_message(host: &mut Host, message: &serde_json::Value) -> bool {
    desktop_message_at(host, message, None)
}
/// The same, the message reaching the session at `mono_ns` (the desktop
/// session stamps transport commands as it stamps keys).
fn desktop_message_at(host: &mut Host, message: &serde_json::Value, mono_ns: Option<u64>) -> bool {
    use note_core::song_control as rules;
    let text = |k: &str| message.get(k).and_then(|v| v.as_str());
    let small = |k: &str| message.get(k).and_then(|v| v.as_u64()).map(|v| v as u8);
    let gesture = message.get("gesture").and_then(|v| v.as_u64());
    let result: Result<(), String> = match text("type").unwrap() {
        "loop" => {
            let r = rules::loop_command(
                text("action").unwrap(),
                small("track"),
                message.get("value").and_then(|v| v.as_f64()),
                gesture,
            )
            .map_err(str::to_owned)
            .and_then(|c| host.struck(mono_ns, |h| h.hand_loop(c)).map(|_| ()));
            if let Some(ticket) = message.get("ticket").and_then(|t| t.as_u64()) {
                host.answer_loop(ticket as u32);
            }
            r
        }
        "renameTrack" => host
            .hand_loop(
                rules::rename_track(small("track").unwrap(), text("name").map(str::to_owned))
                    .unwrap(),
            )
            .map(|_| ()),
        "tempo" => host.hand_tempo(message["bpm"].as_f64().unwrap(), gesture),
        "countIn" => host.set_count_in(small("bars").unwrap()),
        "clickVolume" => host.set_click_volume(small("percent").unwrap()),
        "click" => host.hand_click(
            rules::click_command(text("action"), message.get("enabled").and_then(|v| v.as_bool()))
                .unwrap(),
        ),
        "instrument" => host.hand_instrument(None, Choice::Custom(text("id").unwrap().to_owned())),
        "trackInstrument" => host.hand_instrument(
            Some(usize::from(small("track").unwrap())),
            Choice::Custom(text("id").unwrap().to_owned()),
        ),
        // The drum machine as `src-tauri` runs it: the shell's admission,
        // then the host (a live pad stamped by the session like a key).
        "drum" => {
            let edit: note_core::drum_machine::DrumEdit =
                serde_json::from_value(message["edit"].clone()).unwrap();
            rules::admits_drum_edit(&edit)
                .map_err(str::to_owned)
                .and_then(|_| host.hand_drum(edit, gesture))
                .map(|_| ())
        }
        "drumFill" => host.drum_fill(message["on"].as_bool().unwrap()),
        // The Mixer as `src-tauri` runs it: the shell's admission
        // (`song_control::mixer_message`), then the session's
        // `hand_mixer`; the display's strip; metering.
        "mixer" => rules::mixer_message(
            message["strip"].as_u64().unwrap() as usize,
            text("key").unwrap(),
            message["value"].as_f64().unwrap(),
        )
        .map_err(str::to_owned)
        .and_then(|(strip, key, value)| host.hand_mixer(strip, key, value, gesture)),
        "spectrum" => {
            host.set_spectrum(rules::spectrum_message(message["strip"].as_u64().map(|s| s as usize)));
            Ok(())
        }
        "metering" => {
            host.set_metering(message["enabled"].as_bool().unwrap());
            Ok(())
        }
        "drumHit" => {
            let pad = small("pad").unwrap();
            let velocity = message["velocity"].as_f64().unwrap();
            let strength = message.get("strength").and_then(|v| v.as_f64());
            assert!(rules::admits_drum_hit(pad, velocity, strength));
            let quantize = serde_json::from_value(message["quantize"].clone()).unwrap_or_default();
            let erase = message.get("erase").and_then(|v| v.as_bool()).unwrap_or(false);
            host.struck(mono_ns, |h| h.drum_hit(pad, velocity, quantize, strength.unwrap_or(1.0), erase))
        }
        other => panic!("{other}"),
    };
    host.settle_selection().unwrap();
    result.is_err()
}

#[test]
fn the_web_control_shows_the_song_as_the_desktop_delivers_it() {
    use serde_json::json;
    // Page messages in the order a person might send them, then a song
    // played (the web page cannot make one yet: loaded directly), on the
    // desktop host offline and on the web control at the same renderer
    // time; the three lanes compared as JSON after every step.
    let piano = SUITE[0].0;
    let seeded = SeededEntropy::enter(SEED);
    let mut desk = Desk::new(piano);
    drop(seeded);
    let mut web = Web::new(piano);
    // The desktop host starts on its default (the Glass) and was given the
    // Piano when it was built; the web control the same way here (on the
    // page it starts on the first stock instrument, and the page's
    // `initialize` chooses, as the last visit left it).
    web.control = WebControl::new(web.session.now(), "glass").unwrap();
    web.message(json!({"type": "instrument", "id": piano, "restored": true}));
    for _ in 0..SETTLE_BLOCKS {
        desk.block();
        web.block();
    }
    let compare_lanes = |desk: &Desk, web: &Web, step: &str| {
        let (a, b) = (desktop_lanes(&desk.host), web_lanes(&web.control));
        assert_eq!(a, b, "after {step}:\ndesktop {a:#}\nweb {b:#}");
    };
    compare_lanes(&desk, &web, "start");
    let steps = [
        json!({"type": "loop", "action": "addTrack", "ticket": 1}),
        json!({"type": "trackInstrument", "track": 1, "id": "note-organ"}),
        json!({"type": "loop", "action": "arm", "track": 1, "ticket": 2}),
        json!({"type": "instrument", "id": "note-clav"}),
        json!({"type": "renameTrack", "track": 1, "name": "Bass line"}),
        json!({"type": "loop", "action": "mute", "track": 1, "value": 1, "ticket": 3}),
        json!({"type": "loop", "action": "solo", "track": 0, "value": 1, "ticket": 4}),
        json!({"type": "tempo", "bpm": 132}),
        json!({"type": "countIn", "bars": 1}),
        json!({"type": "clickVolume", "percent": 37}),
        json!({"type": "click", "action": "set", "enabled": true}),
        json!({"type": "loop", "action": "addTrack", "ticket": 5}),
        json!({"type": "loop", "action": "removeTrack", "track": 1, "ticket": 6}),
        json!({"type": "loop", "action": "undo", "ticket": 7}),
        json!({"type": "loop", "action": "redo", "ticket": 8}),
        json!({"type": "loop", "action": "undo", "ticket": 9}),
        json!({"type": "loop", "action": "loop", "value": 0, "ticket": 10}),
        json!({"type": "loop", "action": "arm", "track": 9, "ticket": 11}),
        json!({"type": "loop", "action": "arm", "track": 0, "ticket": 12}),
        json!({"type": "loop", "action": "play", "ticket": 13}),
    ];
    for step in &steps {
        let refused = desktop_message(&mut desk.host, step);
        web.control.at(web.session.now());
        let web_refused = web.control.message(step).is_err();
        web.batch();
        assert_eq!(refused, web_refused, "{step}: refused alike");
        compare_lanes(&desk, &web, &step.to_string());
        desk.block();
        web.block();
        compare_lanes(&desk, &web, &format!("a block after {step}"));
    }
    // A song (two bars, two tracks): loaded, played, the tempo changed and
    // the click tapped while it plays, located, stopped.
    let song = note_core::loop_format::sanitize(
        &json!({"version": 2, "length": 8, "layers": [
            {"track": 0, "span": [0, 8], "notes": [
                {"id": 1, "beat": 0, "midi": 60, "duration": 1, "velocity": 0.7},
                {"id": 2, "beat": 4, "midi": 64, "duration": 1, "velocity": 0.7}]},
            {"track": 1, "span": [0, 8], "notes": [
                {"id": 3, "beat": 2, "midi": 48, "duration": 2, "velocity": 0.6}]}]}),
        note_core::config::TRACK_COUNT,
    )
    .unwrap();
    desk.host
        .loop_command(note_core::looper::Command::Load(song.clone().into(), String::new()))
        .unwrap();
    assert!(web.control.load(song.into()).unwrap());
    web.batch();
    compare_lanes(&desk, &web, "load");
    let later = [
        (0, json!({"type": "loop", "action": "play", "ticket": 14})),
        (60, json!({"type": "tempo", "bpm": 90})),
        (120, json!({"type": "click"})),
        (200, json!({"type": "loop", "action": "locate", "value": 2, "ticket": 15})),
        (260, json!({"type": "loop", "action": "stop", "ticket": 16})),
        (270, json!({"type": "loop", "action": "length", "value": 16, "ticket": 17})),
        (280, json!({"type": "loop", "action": "undo", "ticket": 18})),
    ];
    let mut positions = Vec::new();
    for n in 0..300 {
        for (_, step) in later.iter().filter(|(at, _)| *at == n) {
            assert!(!desktop_message(&mut desk.host, step), "{step}");
            web.control.at(web.session.now());
            web.control.message(step).unwrap();
            web.batch();
            compare_lanes(&desk, &web, &step.to_string());
        }
        desk.block();
        web.block();
        compare_lanes(&desk, &web, &format!("block {n} of the song"));
        positions.push(web.control.transport_lane()["position"].as_f64().unwrap());
    }
    // The playhead moved on the renderer's clock while it played.
    assert!(positions[50] > positions[10], "{positions:?}");
}

#[test]
fn the_click_with_a_playing_song_sounds_as_the_desktop_hosts_does() {
    use serde_json::json;
    // The click on (armed) and a song played: the looper's own clicks, on
    // the transport's beats, through the click controller (`LoopClick`) to
    // the click lane; a tempo change and the click tapped off and on while
    // it plays, a locate, a stop. The song's one track is muted (the web
    // does not play a song's notes yet), so all that sounds is the click.
    let song = note_core::loop_format::sanitize(
        &json!({"version": 2, "length": 8, "muted": [true], "layers": [
            {"track": 0, "span": [0, 8], "notes": [
                {"id": 1, "beat": 0, "midi": 60, "duration": 1, "velocity": 0.7},
                {"id": 2, "beat": 4, "midi": 64, "duration": 1, "velocity": 0.7}]}]}),
        note_core::config::TRACK_COUNT,
    )
    .unwrap();
    let mut report = Vec::new();
    for bpm in [72.0, 120.0, 176.0] {
        let seeded = SeededEntropy::enter(SEED);
        let mut desk = Desk::new(SUITE[0].0);
        drop(seeded);
        let mut web = Web::new(SUITE[0].0);
        for _ in 0..SETTLE_BLOCKS {
            desk.block();
            web.block();
        }
        desk.host
            .loop_command(note_core::looper::Command::Load(song.clone().into(), String::new()))
            .unwrap();
        assert!(web.control.load(song.clone().into()).unwrap());
        web.batch();
        let script = [
            (0, json!({"type": "tempo", "bpm": bpm})),
            (2, json!({"type": "click", "action": "set", "enabled": true})),
            (4, json!({"type": "loop", "action": "play", "ticket": 1})),
            (150, json!({"type": "tempo", "bpm": bpm * 1.25})),
            (260, json!({"type": "click"})),
            (300, json!({"type": "click"})),
            (380, json!({"type": "loop", "action": "locate", "value": 3, "ticket": 2})),
            (470, json!({"type": "loop", "action": "stop", "ticket": 3})),
        ];
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for n in 0..520 {
            for (_, step) in script.iter().filter(|(at, _)| *at == n) {
                assert!(!desktop_message(&mut desk.host, step), "{step}");
                web.control.at(web.session.now());
                web.control.message(step).unwrap();
                web.batch();
            }
            a.extend(desk.block());
            b.extend(web.block());
        }
        let (worst, first, peak) = compare(&a, &b);
        // The located beat's click (beat 3, from block 380).
        let clicks = a[380 * BLOCK * 2..470 * BLOCK * 2]
            .iter()
            .fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(clicks > 0.01, "{bpm} bpm: the song's clicks sound ({clicks})");
        assert_eq!(web.session.late_clicks(), 0);
        report.push(format!(
            "{bpm} bpm: peak {peak:.1} dBFS, clicks {:.1} dBFS, difference {worst:.1} dBFS, first at {first:?}",
            20.0 * f64::from(clicks).log10()
        ));
        assert!(first.is_none(), "{}", report.join("\n"));
    }
    println!("{}", report.join("\n"));
}


/// A song of four tracks, each on its own stock instrument (the Piano,
/// the Electric piano, the Organ, the Bass): overlapping notes, a pitch
/// repeated back to back and overlapping itself on one track, a chord held
/// across the cycle's start, played with the click on, looping a cycle,
/// the tempo changed while it plays, a track muted and another soloed and
/// both undone mid-play, a locate, the player's own key on the armed track
/// on top, a stop with tails ringing. On the desktop host offline and on
/// the web control driven as `host.js` drives it feeding the web session,
/// block by block from the same page messages: the device output compared
/// sample for sample.
fn song_document() -> note_core::looper::Document {
    use serde_json::json;
    let n = |id: u32, beat: f64, midi: u8, duration: f64, velocity: f64| {
        json!({"id": id, "beat": beat, "midi": midi, "duration": duration, "velocity": velocity})
    };
    note_core::loop_format::sanitize(
        &json!({"version": 2, "length": 8, "cycle": [2, 6],
            "instruments": ["note-piano", "note-electric-piano", "note-organ", "note-bass"],
            "layers": [
            {"track": 0, "span": [0, 8], "notes": [
                n(1, 0.0, 60, 1.0, 0.7), n(2, 1.0, 60, 1.0, 0.5), n(3, 2.0, 60, 0.5, 0.9),
                n(4, 2.5, 60, 1.5, 0.6), n(5, 0.5, 64, 3.0, 0.8), n(6, 4.0, 67, 2.0, 0.75),
                n(7, 5.5, 72, 0.25, 1.0), n(8, 6.0, 71, 2.0, 0.4)]},
            {"track": 1, "span": [0, 8], "notes": [
                n(11, 0.0, 48, 4.0, 0.6), n(12, 0.0, 55, 4.0, 0.6), n(13, 1.5, 63, 3.0, 0.5),
                n(14, 4.0, 50, 4.0, 0.7), n(15, 4.0, 57, 2.5, 0.7)]},
            {"track": 2, "span": [0, 8], "notes": [
                n(21, 2.0, 72, 2.0, 0.8), n(22, 3.0, 72, 2.0, 0.6), n(23, 3.5, 76, 0.5, 0.9),
                n(24, 6.0, 79, 1.5, 0.7)]},
            {"track": 3, "span": [0, 8], "notes": [
                n(31, 0.0, 36, 1.5, 0.9), n(32, 1.0, 43, 1.5, 0.8), n(33, 2.0, 41, 0.5, 0.85),
                n(34, 2.5, 41, 0.5, 0.85), n(35, 3.0, 38, 2.0, 0.9), n(36, 5.75, 40, 2.0, 0.7)]}]}),
        note_core::config::TRACK_COUNT,
    )
    .unwrap()
    .into()
}

/// Both hosts play `document` with `script` (page messages and player
/// keys at block numbers) for `blocks` blocks: their device outputs.
fn play_song(
    document: note_core::looper::Document,
    script: &[(usize, Step)],
    blocks: usize,
) -> (Vec<f32>, Vec<f32>, Web) {
    observe_song(document, script, blocks, |_, _| {})
}

fn observe_song(
    document: note_core::looper::Document,
    script: &[(usize, Step)],
    blocks: usize,
    mut observe: impl FnMut(usize, &Host),
) -> (Vec<f32>, Vec<f32>, Web) {
    let piano = SUITE[0].0;
    let seeded = SeededEntropy::enter(SEED);
    let mut desk = Desk::new(piano);
    drop(seeded);
    let mut web = Web::new(piano);
    web.follows = true;
    for _ in 0..SETTLE_BLOCKS {
        desk.block();
        web.block();
    }
    desk.host
        .loop_command(note_core::looper::Command::Load(document.clone(), String::new()))
        .unwrap();
    desk.host.settle_selection().unwrap();
    assert!(web.control.load(document).unwrap());
    web.batch();
    web.follow();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for n in 0..blocks {
        for (_, step) in script.iter().filter(|(at, _)| *at == n) {
            match step {
                Step::Page(message) => {
                    assert!(!desktop_message(&mut desk.host, message), "{message}");
                    web.message(message.clone());
                }
                Step::Key(event) => {
                    desk.apply(*event);
                    web.apply(*event);
                }
            }
        }
        a.extend(desk.block());
        b.extend(web.block());
        observe(n, &desk.host);
    }
    (a, b, web)
}
#[derive(Clone)]
enum Step {
    Page(serde_json::Value),
    Key(Live),
}

#[test]
fn six_doubled_parts_leave_the_live_chord_under_the_pedal_until_lifted() {
    use serde_json::json;
    use Step::*;
    // Six five-note parts enter together on top of four sustained live keys.
    // Under the 32-voice limit exactly two backing voices should release.
    let layers: Vec<_> = (0..6)
        .map(|track| {
            let notes: Vec<_> = [48, 52, 55, 59, 62]
                .into_iter()
                .enumerate()
                .map(|(i, midi)| {
                    json!({"id": 5 * track + i + 1, "beat": 0.5, "midi": midi,
                   "duration": 1.0, "velocity": 0.45})
                })
                .collect();
            json!({"track": track, "span": [0, 8], "notes": notes})
        })
        .collect();
    let document = note_core::loop_format::sanitize(
        &json!({"version": 2, "length": 8, "instruments": ["note-piano", "note-electric-piano",
            "note-organ", "note-strings", "note-reed-71", "note-parlor-poly"], "layers": layers}),
        TRACK_COUNT,
    )
    .unwrap()
    .into();
    let mut script = vec![
        (0, Page(json!({"type": "tempo", "bpm": 120}))),
        (
            2,
            Page(json!({"type": "loop", "action": "play", "ticket": 1})),
        ),
        (5, Key(Live::Pedal(true))),
    ];
    for key in [48, 52, 55, 59] {
        script.push((6, Key(Live::On(key, 80))));
        script.push((12, Key(Live::Off(key))));
    }
    // A retrigger under the pedal must survive the backing parts' note-offs
    // and the pedal lift. Only its own note-off ends the new key.
    script.extend([
        (100, Key(Live::On(59, 91))),
        (180, Key(Live::Pedal(false))),
        (200, Key(Live::Off(59))),
    ]);
    let mut held = Vec::new();
    let (desk, web, _) = observe_song(document, &script, 260, |n, host| {
        if matches!(n, 20 | 80 | 110 | 170 | 190 | 210) {
            held.push(host.snapshot().held);
        }
    });
    assert_eq!(held, [4, 32, 32, 4, 1, 0]);
    assert_eq!(
        compare(&desk, &web).1,
        None,
        "dense pedal work differs from the desktop"
    );
}

#[test]
fn a_songs_four_tracks_play_as_the_desktop_host_plays_them() {
    use serde_json::json;
    use Step::*;
    let script = vec![
        (0, Page(json!({"type": "tempo", "bpm": 150}))),
        (2, Page(json!({"type": "click", "action": "set", "enabled": true}))),
        (4, Page(json!({"type": "loop", "action": "loop", "value": 1, "ticket": 1}))),
        (6, Page(json!({"type": "loop", "action": "play", "ticket": 2}))),
        (250, Page(json!({"type": "tempo", "bpm": 132}))),
        (500, Page(json!({"type": "loop", "action": "mute", "track": 1, "value": 1, "ticket": 3}))),
        (700, Page(json!({"type": "loop", "action": "solo", "track": 2, "value": 1, "ticket": 4}))),
        (900, Page(json!({"type": "loop", "action": "solo", "track": 2, "value": 0, "ticket": 5}))),
        (905, Page(json!({"type": "loop", "action": "mute", "track": 1, "value": 0, "ticket": 6}))),
        (1100, Page(json!({"type": "loop", "action": "locate", "value": 1, "ticket": 7}))),
        (1200, Key(Live::On(67, 90))),
        (1210, Key(Live::On(60, 70))),
        (1260, Key(Live::Off(67))),
        (1290, Key(Live::Off(60))),
        (1500, Page(json!({"type": "loop", "action": "stop", "ticket": 8}))),
    ];
    let (desk, web, session) = play_song(song_document(), &script, 1750);
    let (worst, first, peak) = compare(&desk, &web);
    let rms = |v: &[f32]| (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
    // Every stretch sounds: the song before the mute, muted, soloed, after
    // the locate, after the stop (tails).
    for (from, to) in [(10, 490), (510, 690), (710, 890), (1110, 1490), (1500, 1560)] {
        let level = 20.0 * rms(&desk[from * BLOCK * 2..to * BLOCK * 2]).log10();
        println!("blocks {from}-{to}: {level:.1} dBFS rms");
        assert!(level > -50.0, "blocks {from}-{to} sound ({level:.1} dBFS)");
    }
    println!("song: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?} (block {:?})",
        first.map(|f| f / (BLOCK * 2)));
    assert_eq!(session.session.late_clicks(), 0);
    assert!(first.is_none(), "the song differs from the desktop");
}

#[test]
fn the_player_on_another_armed_track_and_instrument_changes_mid_song_play_as_on_the_desktop() {
    // The same song: track 2 armed while it plays (the player's keys and
    // choice move there: the Organ becomes the player's instrument), keys
    // played and held with the pedal on it, the Sound panel's choice (the
    // Strings) on the armed track, another track's instrument changed (the
    // Bass to the Analog synth) while its notes sound, a stop.
    use serde_json::json;
    use Step::*;
    let script = vec![
        (0, Page(json!({"type": "tempo", "bpm": 140}))),
        (4, Page(json!({"type": "loop", "action": "loop", "value": 1, "ticket": 1}))),
        (6, Page(json!({"type": "loop", "action": "play", "ticket": 2}))),
        (300, Page(json!({"type": "loop", "action": "arm", "track": 2, "ticket": 3}))),
        (320, Key(Live::On(64, 100))),
        (330, Key(Live::Pedal(true))),
        (340, Key(Live::Off(64))),
        (360, Key(Live::On(72, 80))),
        (380, Key(Live::Off(72))),
        (420, Key(Live::Pedal(false))),
        (600, Page(json!({"type": "instrument", "id": "note-strings"}))),
        (620, Key(Live::On(76, 90))),
        (700, Key(Live::Off(76))),
        (800, Page(json!({"type": "trackInstrument", "track": 3, "id": "note-synth"}))),
        (1100, Page(json!({"type": "loop", "action": "stop", "ticket": 4}))),
    ];
    let (desk, web, session) = play_song(song_document(), &script, 1300);
    let (worst, first, peak) = compare(&desk, &web);
    println!("song, armed 2: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?} (block {:?}); engine tracks {:?}",
        first.map(|f| f / (BLOCK * 2)), session.engine);
    assert_eq!(session.play, 2);
    assert_eq!(session.engine[2].as_deref(), Some("note-strings"));
    assert_eq!(session.engine[3].as_deref(), Some("note-synth"));
    assert!(first.is_none(), "the song differs from the desktop");
}

#[test]
fn the_panels_sound_on_a_first_visit_is_kept_across_an_instrument_change_as_on_the_desktop() {
    // A first visit: the page never chose the first instrument (the
    // engine's placeholder plays it), the Sound panel's Release and Tone
    // move, another instrument is chosen and the first again: on the
    // desktop the first keeps what the panel set (its stash); so must the
    // web session (it marks the instrument chosen when the panel sets it).
    use Live::*;
    let script = vec![
        (0, Sound(0.004, 1.6, 0.35)),
        (2, On(60, 90)),
        (10, Off(60)),
        (60, Select(1)),
        (62, On(64, 80)),
        (70, Off(64)),
        (100, Select(0)),
        (102, On(62, 100)),
        (110, Off(62)),
    ];
    let id = SUITE[0].0;
    let seeded = SeededEntropy::enter(SEED);
    let mut desk = Desk::new(id);
    drop(seeded);
    // As the page's first visit: the suite installed, nothing chosen.
    let mut session = WebSession::new(RATE, 0, SEED).unwrap();
    session.install_suite().unwrap();
    let control = WebControl::new(session.now(), id).unwrap();
    let mut web = Web {
        session,
        control,
        refused_controls: 0,
        follows: false,
        engine: std::array::from_fn(|i| (i == 0).then(|| id.to_owned())),
        play: 0,
    };
    for _ in 0..SETTLE_BLOCKS {
        desk.block();
        web.block();
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for n in 0..240 {
        for (_, event) in script.iter().filter(|(at, _)| *at == n) {
            desk.apply(*event);
            web.apply(*event);
        }
        a.extend(desk.block());
        b.extend(web.block());
    }
    let (worst, first, peak) = compare(&a, &b);
    println!("first visit: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?}");
    assert!(first.is_none(), "the panel's sound was lost on a first visit");
}


// ===== Recording: a scripted pass on both hosts.

/// The simulated device clock (as `loop_host_timing_tests.rs`): frame 0 at
/// `EPOCH_NS`, heard `OUTPUT_LATENCY_NS` after its callback; the process's
/// monotonic clock runs `MONO_BEHIND_NS` behind it. The web page's
/// `performance.now()` is that monotonic clock.
const EPOCH_NS: u64 = 5_000_000_000;
const OUTPUT_LATENCY_NS: u64 = 20_000_000;
const MONO_BEHIND_NS: u64 = 3_217_000_000;
fn device_ns(frame: u64) -> u64 {
    EPOCH_NS + (frame as f64 * 1e9 / f64::from(RATE)).round() as u64
}

#[derive(Clone)]
enum Take {
    /// A page message reaching the hosts `ago` ms after it was made
    /// (`None`: not stamped, as the desktop shell sends tempo, click…).
    Page(serde_json::Value, Option<f64>),
    /// A key (MIDI note on: key, velocity; off: velocity 0) or the pedal,
    /// played `ago` ms before it reaches the hosts.
    Key(Live, f64),
}

/// Both hosts with an output clock, the click and count-in set by the
/// script: the desktop host's anchor written at every callback (as the
/// device layer writes it); the web page's moment of each input from the
/// context's output timestamp (the same clock, `heard_from_output`).
fn record(
    script: &[(usize, Take)],
    blocks: usize,
    looks: &[usize],
) -> (Vec<f32>, Vec<f32>, Vec<serde_json::Value>, Web) {
    use note_native_audio::audio_input::AnchorCell;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    let piano = SUITE[0].0;
    let seeded = SeededEntropy::enter(SEED);
    let mut desk = Desk::new(piano);
    drop(seeded);
    let anchor = Arc::new(AnchorCell::new());
    desk.host.attach_output_clock(anchor.clone());
    let mut web = Web::new(piano);
    web.follows = true;
    // The desktop host starts on its default (the Glass) and was given the
    // Piano when it was built (its selection kept the Glass on the other
    // tracks); the web control the same way (as the lanes test).
    web.control = WebControl::new(web.session.now(), "glass").unwrap();
    web.message(serde_json::json!({"type": "instrument", "id": piano}));
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut seen = Vec::new();
    for n in 0..SETTLE_BLOCKS + blocks {
        let frame = web.session.frame();
        assert_eq!(desk.host.port.shared.frame.load(Ordering::Acquire), frame);
        let ns = device_ns(frame);
        // The desktop's anchor for the callback about to run.
        anchor.write(frame, ns + OUTPUT_LATENCY_NS, ns, ns - MONO_BEHIND_NS, RATE);
        // The page's output timestamp: the context's time `frame / RATE`
        // reaches the speaker at that performance time.
        let stamp = (frame as f64 / f64::from(RATE), (ns + OUTPUT_LATENCY_NS - MONO_BEHIND_NS) as f64 / 1e6);
        let latency = web.session.monitor_latency() as f64;
        let heard_web = |web: &Web, ago: f64| {
            let event_ms = (ns - MONO_BEHIND_NS) as f64 / 1e6 - ago;
            let _ = web;
            note_core::web_control::heard_from_output(RATE, stamp.0, stamp.1, event_ms, latency)
        };
        let mono = |ago: f64| (ns - MONO_BEHIND_NS) - (ago * 1e6).round() as u64;
        if n >= SETTLE_BLOCKS {
            for (_, take) in script.iter().filter(|(at, _)| *at == n - SETTLE_BLOCKS) {
                match take {
                    Take::Page(message, ago) => {
                        assert!(
                            !desktop_message_at(&mut desk.host, message, ago.map(mono)),
                            "{message}"
                        );
                        let mut m = message.clone();
                        if let Some(ago) = ago {
                            m["heard"] = serde_json::json!(heard_web(&web, *ago));
                        }
                        web.message(m);
                    }
                    Take::Key(event, ago) => {
                        let bytes = match *event {
                            Live::On(key, velocity) => vec![0x90, key, velocity],
                            Live::Off(key) => vec![0x80, key, 0],
                            Live::Pedal(down) => vec![0xB0, 64, if down { 127 } else { 0 }],
                            _ => unreachable!(),
                        };
                        desk.midi
                            .packet_at(&mut desk.host, &bytes, Some(mono(*ago)))
                            .unwrap();
                        let heard = heard_web(&web, *ago);
                        web.session.set_strike(heard);
                        web.apply(event.clone());
                        web.session.set_strike(None);
                        web.take_captures();
                    }
                }
                // The song after every step, alike.
                let (d, w) = (desktop_lanes(&desk.host), web_lanes(&web.control));
                assert_eq!(d, w, "after block {}'s step:\ndesktop {d:#}\nweb {w:#}", n - SETTLE_BLOCKS);
            }
            if looks.contains(&(n - SETTLE_BLOCKS)) {
                seen.push(web_lanes(&web.control));
            }
        }
        let x = desk.block();
        let y = web.block();
        if n >= SETTLE_BLOCKS {
            a.extend(x);
            b.extend(y);
        }
    }
    let (d, w) = (desktop_lanes(&desk.host), web_lanes(&web.control));
    assert_eq!(d, w, "at the end:\ndesktop {d:#}\nweb {w:#}");
    seen.push(w);
    (a, b, seen, web)
}
impl Web {
    /// The engine's captures to the song control, as `host.js` hands them
    /// on when the processor posts them.
    fn take_captures(&mut self) {
        let captures = self.session.captures().to_vec();
        self.session.clear_captures();
        for [on, midi, velocity, heard] in captures {
            self.control.at(self.session.now());
            self.control
                .capture(on == 1.0, midi, velocity, heard.is_finite().then_some(heard))
                .unwrap();
            self.batch();
            self.follow();
        }
    }
}

#[test]
fn a_recorded_pass_overdub_and_cycle_make_the_desktops_song_and_sound() {
    use serde_json::json;
    use Live::*;
    use Take::*;
    let t = |n: u32| n;
    let script = vec![
        (0, Page(json!({"type": "tempo", "bpm": 150}), None)),
        (1, Page(json!({"type": "countIn", "bars": 1}), None)),
        (2, Page(json!({"type": "click", "action": "set", "enabled": true}), None)),
        // The first take: the count-in (a bar), then notes struck a few
        // milliseconds before they reach the hosts, one held by the pedal.
        (10, Page(json!({"type": "loop", "action": "record", "ticket": t(1)}), Some(6.0))),
        (650, Key(On(60, 100), 4.0)),
        (700, Key(Off(60), 9.0)),
        (760, Key(On(64, 80), 7.0)),
        (800, Key(On(67, 90), 2.5)),
        (850, Key(Off(64), 3.0)),
        (900, Key(Off(67), 11.0)),
        (920, Key(Pedal(true), 1.0)),
        (930, Key(On(72, 70), 5.0)),
        (950, Key(Off(72), 5.0)),
        (1000, Key(Pedal(false), 8.0)),
        (1100, Key(On(48, 110), 3.0)),
        // Finished while a key is held: the take ends where it was heard.
        (1205, Page(json!({"type": "loop", "action": "finish", "ticket": t(2)}), Some(4.0))),
        (1240, Key(Off(48), 2.0)),
        // A second pass, overdubbing while the take loops, across its wrap
        // (a cycle pass).
        (1400, Page(json!({"type": "loop", "action": "record", "ticket": t(3)}), Some(5.0))),
        (1500, Key(On(55, 90), 6.0)),
        (1560, Key(Off(55), 6.0)),
        (1790, Key(On(62, 85), 3.0)),
        (1850, Key(Off(62), 4.0)),
        (2050, Key(On(57, 75), 2.0)),
        (2100, Key(Off(57), 2.0)),
        (2200, Page(json!({"type": "loop", "action": "stop", "ticket": t(4)}), Some(3.0))),
        // Undo the overdub; play what is left; stop.
        (2260, Page(json!({"type": "loop", "action": "undo", "ticket": t(5)}), Some(1.0))),
        (2300, Page(json!({"type": "loop", "action": "play", "ticket": t(6)}), Some(1.0))),
        (2700, Page(json!({"type": "loop", "action": "stop", "ticket": t(7)}), Some(1.0))),
    ];
    // Looked at: in the count-in, recording, after the finish, overdubbing
    // after the wrap, after the stop, after the undo (and the end).
    let looks = [300, 1000, 1300, 1900, 2250, 2280];
    let (desk, web, seen, w) = record(&script, 2800, &looks);
    let notes = |lanes: &serde_json::Value| {
        lanes["loop"]["document"]["layers"]
            .as_array()
            .map_or(0, |l| l.iter().map(|l| l["notes"].as_array().map_or(0, Vec::len)).sum::<usize>())
    };
    let phases: Vec<String> = seen
        .iter()
        .map(|l| format!("{} ({} notes, pass {})", l["transport"]["state"]["phase"], notes(l),
            l["transport"]["pass"].as_array().map_or(0, Vec::len)))
        .collect();
    println!("the song at blocks {looks:?} and the end: {}", phases.join("; "));
    assert_eq!(seen[0]["transport"]["state"]["phase"], "countIn");
    assert_eq!(seen[1]["transport"]["state"]["phase"], "recording");
    assert_eq!(notes(&seen[2]), 5, "the first take: five notes");
    assert_eq!(seen[3]["transport"]["state"]["phase"], "overdubbing");
    assert_eq!(notes(&seen[4]), 8, "the overdub added three");
    assert_eq!(notes(&seen[5]), 5, "undone");
    let (worst, first, peak) = compare(&desk, &web);
    println!("recording: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?} (block {:?}); captures lost {}",
        first.map(|f| f / (BLOCK * 2)), w.session.captures_lost());
    assert!(first.is_none(), "the recording's sound differs from the desktop");
}

// ===== Timeline editing: every edit kind on both hosts.

/// The desktop's answer to a page's `edit` (`src-tauri`: the shared wire
/// validation, the host's `apply_note_action`, `edits::receipt`'s shape) and
/// the web control's, as JSON (`Err`: the refusal's text).
fn edit_both(desk: &mut Desk, web: &mut Web, action: serde_json::Value, stale: bool) -> (Result<serde_json::Value, String>, Result<serde_json::Value, String>) {
    use note_core::timeline_notes::wire;
    use note_desktop_protocol as protocol;
    let lanes = desktop_lanes(&desk.host);
    let revision = lanes["loop"]["revision"].as_u64().unwrap() - u64::from(stale);
    let desktop = serde_json::from_value::<wire::TimelineAction>(action.clone())
        .map_err(|_| "Invalid desktop command".to_owned())
        .and_then(wire::note_action)
        .and_then(|a| desk.host.apply_note_action(revision, a))
        .map(|r| {
            use note_native_audio::control::EditRefusal as Why;
            serde_json::to_value(protocol::EditReceipt {
                revision: r.revision,
                accepted: r.accepted,
                refusal: r.refusal.map(|w| match w {
                    Why::Revision => protocol::EditRefusal::Revision,
                    Why::Pass => protocol::EditRefusal::Pass,
                    Why::Engine => protocol::EditRefusal::Engine,
                }),
                selection: r.selection,
                region: r.region,
                clipboard: r.clipboard.map(|c| serde_json::to_value(c).unwrap()),
            })
            .unwrap()
        });
    web.control.at(web.session.now());
    let answer = web
        .control
        .message(&serde_json::json!({"type": "edit", "revision": revision, "action": action}))
        .map(|v| v.unwrap());
    web.batch();
    web.follow();
    (desktop, answer)
}

#[test]
fn every_timeline_edit_makes_the_desktops_song_and_receipt() {
    use serde_json::json;
    let piano = SUITE[0].0;
    let seeded = SeededEntropy::enter(SEED);
    let mut desk = Desk::new(piano);
    drop(seeded);
    let mut web = Web::new(piano);
    web.follows = true;
    web.control = WebControl::new(web.session.now(), "glass").unwrap();
    web.message(json!({"type": "instrument", "id": piano}));
    for _ in 0..SETTLE_BLOCKS {
        desk.block();
        web.block();
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut run = |desk: &mut Desk, web: &mut Web, blocks: usize| {
        for _ in 0..blocks {
            a.extend(desk.block());
            b.extend(web.block());
        }
    };
    let note = |beat: f64, midi: f64, duration: f64| json!({"beat": beat, "midi": midi, "duration": duration, "velocity": 0.7});
    // The second track exists (a part moves there, a paste lands there).
    for step in [json!({"type": "loop", "action": "addTrack", "ticket": 1}), json!({"type": "trackInstrument", "track": 1, "id": "note-organ"})] {
        assert!(!desktop_message(&mut desk.host, &step));
        web.message(step);
    }
    let mut clipboard = serde_json::Value::Null;
    let mut steps: Vec<(serde_json::Value, bool)> = vec![
        (json!({"kind": "place", "track": 0, "at": 0, "notes": [note(0.0, 60.0, 1.0), note(1.0, 64.0, 1.0), note(2.0, 67.0, 2.0)], "initializeLength": 8}), false),
        (json!({"kind": "edit", "edits": [{"id": 1, "beat": 0.5, "velocity": 0.9}, {"id": 2, "midi": 65, "duration": 0.5}]}), false),
        (json!({"kind": "delete", "ids": [3]}), false),
        // Refused: made against an older revision.
        (json!({"kind": "delete", "ids": [1]}), true),
        // Refused by the wire validation, on both.
        (json!({"kind": "cycle", "start": 4, "end": 1}), false),
        (json!({"kind": "length", "length": 1e12}), false),
        (json!({"kind": "edit", "edits": [{"id": 1, "velocity": 2.0}]}), false),
        (json!({"kind": "cycle", "start": 0, "end": 4}), false),
        (json!({"kind": "length", "length": 12}), false),
        (json!({"kind": "locate", "at": 2}), false),
        (json!({"kind": "regionCopy", "layer": 0}), false),
        (json!({"kind": "regionDuplicate", "layer": 0}), false),
        (json!({"kind": "regionLoop", "layer": 0, "times": 2}), false),
        (json!({"kind": "regionSplit", "layer": 0, "at": 1}), false),
        (json!({"kind": "regionMove", "layer": 1, "delta": 1, "track": 1}), false),
        (json!({"kind": "regionTrim", "layer": 0, "start": 0, "end": 0.75}), false),
        (json!({"kind": "regionDelete", "layer": 1}), false),
        (json!("paste"), false),
        (json!({"kind": "chooseTake", "group": 1, "take": 1}), false),
        (json!({"kind": "deleteTake", "group": 1, "take": 1}), false),
        // Refused by the engine (no such part).
        (json!({"kind": "regionLoop", "layer": 40, "times": 2}), false),
        (json!({"kind": "clearTrack", "track": 1}), false),
        (json!({"kind": "place", "track": 1, "at": 4, "notes": [note(0.0, 48.0, 2.0), note(0.5, 55.0, 1.0)]}), false),
    ];
    let mut report = Vec::new();
    for (n, (mut action, stale)) in steps.drain(..).enumerate() {
        if action == json!("paste") {
            action = json!({"kind": "regionPaste", "clip": clipboard.clone(), "track": 1, "at": 8});
        }
        let (d, w) = edit_both(&mut desk, &mut web, action.clone(), stale);
        assert_eq!(d, w, "edit {n} {action}: the receipts differ");
        if let Ok(r) = &d {
            if let Some(c) = r.get("clipboard") {
                clipboard = c.clone();
            }
        }
        report.push(format!("{}: {}", action["kind"], match &d {
            Ok(r) => format!("accepted {} {}", r["accepted"], r.get("refusal").map_or(String::new(), |w| w.to_string())),
            Err(e) => format!("refused: {e}"),
        }));
        let (dl, wl) = (desktop_lanes(&desk.host), web_lanes(&web.control));
        assert_eq!(dl, wl, "after edit {n} {action}:\ndesktop {dl:#}\nweb {wl:#}");
        run(&mut desk, &mut web, 4);
        let (dl, wl) = (desktop_lanes(&desk.host), web_lanes(&web.control));
        assert_eq!(dl, wl, "a moment after edit {n} {action}");
    }
    // The note audition (the editor's), then the edited song played.
    desk.host.audition_on(1, 50, 0.8).unwrap();
    web.message(json!({"type": "auditionOn", "track": 1, "midi": 50, "velocity": 0.8}));
    run(&mut desk, &mut web, 60);
    desk.host.audition_on(1, 53, 0.6).unwrap();
    web.message(json!({"type": "auditionOn", "track": 1, "midi": 53, "velocity": 0.6}));
    run(&mut desk, &mut web, 60);
    desk.host.audition_off().unwrap();
    web.message(json!({"type": "auditionOff"}));
    run(&mut desk, &mut web, 60);
    for step in [json!({"type": "loop", "action": "play", "ticket": 2})] {
        assert!(!desktop_message(&mut desk.host, &step));
        web.message(step);
    }
    run(&mut desk, &mut web, 900);
    // An edit during a pass is refused (Pass) on both; the audition too.
    for step in [json!({"type": "loop", "action": "stop", "ticket": 3}), json!({"type": "countIn", "bars": 1}), json!({"type": "loop", "action": "record", "ticket": 4})] {
        assert!(!desktop_message(&mut desk.host, &step));
        web.message(step);
    }
    run(&mut desk, &mut web, 20);
    let (d, w) = edit_both(&mut desk, &mut web, json!({"kind": "delete", "ids": [1]}), false);
    assert_eq!(d, w);
    assert_eq!(d.as_ref().unwrap()["refusal"], "pass");
    desk.host.audition_on(0, 70, 0.8).unwrap();
    web.message(json!({"type": "auditionOn", "track": 0, "midi": 70, "velocity": 0.8}));
    run(&mut desk, &mut web, 60);
    let stop = json!({"type": "loop", "action": "stop", "ticket": 5});
    assert!(!desktop_message(&mut desk.host, &stop));
    web.message(stop);
    run(&mut desk, &mut web, 200);
    println!("{}", report.join("\n"));
    let (dl, wl) = (desktop_lanes(&desk.host), web_lanes(&web.control));
    assert_eq!(dl, wl, "at the end");
    let (worst, first, peak) = compare(&a, &b);
    println!("editing: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?} (block {:?})", first.map(|f| f / (BLOCK * 2)));
    assert!(peak > -40.0, "the audition and the song sound");
    assert!(first.is_none(), "the edited song's sound differs from the desktop");
}


// ===== Drums: the stock kits' patterns, live pads and Fill on both hosts.

/// The drum edits a person makes on the panel for a groove on `kit`: a
/// kick, a snare, closed and open hats (one choke group), a ratcheted hat,
/// a crash, a tom with a velocity; then the kit chosen.
fn groove(kit: &str) -> Vec<serde_json::Value> {
    use serde_json::json;
    let paint = |voice: u8, steps: &[u8], velocity: Option<f64>| {
        json!({"type": "drum", "edit": {"kind": "paint", "pattern": 0, "voice": voice, "steps": steps, "on": true, "velocity": velocity}, "gesture": null})
    };
    vec![
        paint(0, &[0, 6, 8, 11], Some(0.95)),
        paint(2, &[4, 12], None),
        paint(4, &[0, 2, 4, 8, 10, 12], Some(0.6)),
        paint(5, &[6, 14], Some(0.7)),
        paint(4, &[15], None),
        json!({"type": "drum", "edit": {"kind": "setSteps", "pattern": 0, "voice": 4, "steps": [15], "change": {"ratchet": 3}}, "gesture": null}),
        paint(9, &[0], Some(0.8)),
        paint(7, &[13, 14], Some(0.5)),
        json!({"type": "drum", "edit": {"kind": "setKit", "kit": kit}, "gesture": null}),
    ]
}

/// Both hosts with live pads (the desktop app's device session and the web
/// page both install the default kit at once), the song `document` loaded,
/// the drum edits `drums` made, then `script` (page messages and keys at
/// block numbers) for `blocks` blocks: the device outputs, and the web side.
/// Host noise stays seeded the whole run: a kit change draws it again.
fn play_drums(
    document: Option<note_core::looper::Document>,
    drums: &[serde_json::Value],
    script: &[(usize, Step)],
    blocks: usize,
) -> (Vec<f32>, Vec<f32>, Web) {
    let piano = SUITE[0].0;
    let _seeded = SeededEntropy::enter(SEED);
    let mut desk = Desk::new(piano);
    desk.host.ready_drum_pads().unwrap();
    let mut web = Web::new(piano);
    web.session.ready_drum_pads().unwrap();
    web.follows = true;
    // The desktop host starts on its default (the Glass) and was given the
    // Piano when it was built; the web control the same way (as the lanes
    // test).
    web.control = WebControl::new(web.session.now(), "glass").unwrap();
    web.message(serde_json::json!({"type": "instrument", "id": piano}));
    let ids: Vec<_> = note_web_session::drum_kits().iter().map(|(id, _)| id.clone()).collect();
    web.message(serde_json::json!({"type": "drumKits", "ids": ids}));
    for _ in 0..SETTLE_BLOCKS {
        desk.block();
        web.block();
    }
    if let Some(document) = document {
        desk.host
            .loop_command(note_core::looper::Command::Load(document.clone(), String::new()))
            .unwrap();
        desk.host.settle_selection().unwrap();
        assert!(web.control.load(document).unwrap());
        web.batch();
        web.follow();
    }
    for message in drums {
        assert!(!desktop_message(&mut desk.host, message), "{message}");
        web.message(message.clone());
        let (d, w) = (desktop_lanes(&desk.host), web_lanes(&web.control));
        assert_eq!(d, w, "after {message}");
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for n in 0..blocks {
        for (_, step) in script.iter().filter(|(at, _)| *at == n) {
            match step {
                Step::Page(message) => {
                    assert!(!desktop_message(&mut desk.host, message), "{message}");
                    web.message(message.clone());
                    let (d, w) = (desktop_lanes(&desk.host), web_lanes(&web.control));
                    assert_eq!(d, w, "after block {n}'s {message}");
                }
                Step::Key(event) => {
                    desk.apply(*event);
                    web.apply(*event);
                    // The engine's presses and releases to the song control
                    // (recorded during a pass), as `host.js` hands them on.
                    web.take_captures();
                }
            }
        }
        a.extend(desk.block());
        b.extend(web.block());
    }
    (a, b, web)
}

#[test]
fn every_stock_kit_plays_a_song_with_drums_as_the_desktop_host_plays_it() {
    // The four-track song with a groove on each stock kit: the click on, the
    // cycle looping, played, the tempo changed while it plays, stopped in
    // mid-bar and played again, live pads over it (the default quantize),
    // Fill held, a pass recorded with pads and a key, stopped, undone,
    // played, stopped with tails ringing.
    use serde_json::json;
    use Step::*;
    let pad = |pad: u8, velocity: f64| Page(json!({"type": "drumHit", "pad": pad, "velocity": velocity, "quantize": "sixteenth", "strength": 1.0, "erase": false}));
    let script = vec![
        (0, Page(json!({"type": "tempo", "bpm": 120}))),
        (2, Page(json!({"type": "click", "action": "set", "enabled": true}))),
        (4, Page(json!({"type": "loop", "action": "loop", "value": 1, "ticket": 1}))),
        (6, Page(json!({"type": "loop", "action": "play", "ticket": 2}))),
        (300, Page(json!({"type": "tempo", "bpm": 138}))),
        (520, Page(json!({"type": "loop", "action": "stop", "ticket": 3}))),
        (560, pad(38, 0.9)),
        (575, pad(49, 0.7)),
        (600, Page(json!({"type": "loop", "action": "play", "ticket": 4}))),
        (700, pad(38, 0.8)),
        (712, pad(42, 0.5)),
        (760, Page(json!({"type": "drumFill", "on": true}))),
        (900, Page(json!({"type": "drumFill", "on": false}))),
        (1000, Page(json!({"type": "loop", "action": "record", "ticket": 5}))),
        (1150, pad(39, 0.9)),
        (1190, pad(46, 0.6)),
        (1220, Key(Live::On(64, 90))),
        (1260, Key(Live::Off(64))),
        (1400, Page(json!({"type": "loop", "action": "stop", "ticket": 6}))),
        (1420, Page(json!({"type": "loop", "action": "undo", "ticket": 7}))),
        (1440, Page(json!({"type": "loop", "action": "play", "ticket": 8}))),
        (1700, Page(json!({"type": "loop", "action": "stop", "ticket": 9}))),
    ];
    let mut report = Vec::new();
    let mut differing = Vec::new();
    for (kit, _) in note_web_session::drum_kits() {
        let (desk, web, w) = play_drums(Some(song_document()), &groove(kit), &script, 1900);
        let (worst, first, peak) = compare(&desk, &web);
        let (refused, _) = w.session.drum_voices();
        assert_eq!(w.session.drum_kit(), Some(kit.as_str()), "the song's kit installed");
        report.push(format!(
            "{kit}: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?} (block {:?}); drum hits refused {refused}",
            first.map(|f| f / (BLOCK * 2))
        ));
        assert!(peak > -30.0, "{kit} sounds");
        assert!(w.session.hits_seen() > 80, "{kit}: the drums played ({} hits)", w.session.hits_seen());
        if first.is_some() {
            differing.push(kit.clone());
        }
    }
    println!("{}", report.join("\n"));
    assert!(differing.is_empty(), "the drums differ from the desktop: {differing:?}");
}

#[test]
fn a_drums_only_groove_with_the_metronome_and_kit_changes_plays_as_on_the_desktop() {
    // No song but the drums: each kit's groove with the metronome, the kit
    // changed while it plays (the old kit's hits ring out on its plan), a
    // tempo change, a stop in mid-bar, pads while stopped and playing.
    use serde_json::json;
    use Step::*;
    let kits: Vec<String> = note_web_session::drum_kits().iter().map(|(id, _)| id.clone()).collect();
    let set_kit = |kit: &str| Page(json!({"type": "drum", "edit": {"kind": "setKit", "kit": kit}, "gesture": null}));
    let pad = |pad: u8| Page(json!({"type": "drumHit", "pad": pad, "velocity": 0.85, "quantize": "sixteenth", "strength": 0.5, "erase": false}));
    let script = vec![
        (0, Page(json!({"type": "tempo", "bpm": 96}))),
        (1, Page(json!({"type": "click"}))),
        (40, pad(36)),
        (50, Page(json!({"type": "loop", "action": "play", "ticket": 1}))),
        (250, set_kit(&kits[1])),
        (420, Page(json!({"type": "tempo", "bpm": 150}))),
        (500, set_kit(&kits[2])),
        (610, Page(json!({"type": "loop", "action": "stop", "ticket": 2}))),
        (640, pad(42)),
        (650, pad(46)),
        (660, pad(42)),
        (700, set_kit(&kits[3])),
        (720, Page(json!({"type": "loop", "action": "play", "ticket": 3}))),
        (900, set_kit(&kits[0])),
        (1100, Page(json!({"type": "loop", "action": "stop", "ticket": 4}))),
        (1120, Page(json!({"type": "click"}))),
    ];
    let (desk, web, w) = play_drums(None, &groove(&kits[0]), &script, 1300);
    let (worst, first, peak) = compare(&desk, &web);
    println!(
        "drums alone, kits changed: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?} (block {:?}); hits refused {}",
        first.map(|f| f / (BLOCK * 2)),
        w.session.drum_voices().0
    );
    assert!(peak > -30.0);
    assert!(w.session.hits_seen() > 40, "the drums played ({} hits)", w.session.hits_seen());
    assert_eq!(w.session.late_clicks(), 0);
    assert!(first.is_none(), "the drums differ from the desktop");
}

#[test]
fn dense_ratchets_refuse_the_same_hits_as_on_the_desktop() {
    // Every voice on every step with eight ratchets at 220 bpm: far past the
    // drum voices' cap, so hits are refused and choked voices cleaned, by
    // onset; both hosts must refuse the same and sound the same.
    use serde_json::json;
    use Step::*;
    let mut drums = Vec::new();
    for voice in 0..12u8 {
        let steps: Vec<u8> = (0..16).collect();
        drums.push(json!({"type": "drum", "edit": {"kind": "paint", "pattern": 0, "voice": voice, "steps": steps, "on": true, "velocity": null}, "gesture": null}));
        drums.push(json!({"type": "drum", "edit": {"kind": "setSteps", "pattern": 0, "voice": voice, "steps": steps, "change": {"ratchet": 8}}, "gesture": null}));
    }
    let script = vec![
        (0, Page(json!({"type": "tempo", "bpm": 220}))),
        (2, Page(json!({"type": "loop", "action": "play", "ticket": 1}))),
        (400, Page(json!({"type": "loop", "action": "stop", "ticket": 2}))),
    ];
    let (desk, web, w) = play_drums(None, &drums, &script, 600);
    let (worst, first, peak) = compare(&desk, &web);
    let (refused, _) = w.session.drum_voices();
    println!("dense ratchets: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?}; refused {refused}, hits {}", w.session.hits_seen());
    assert!(refused > 0, "dense enough to refuse");
    assert!(first.is_none(), "the dense drums differ from the desktop");
}


// ===== The Mixer: strips, the drums' strip, the master, meters (docs/web/WEB-MIXER.md).

/// [`play_drums`] with the Mixer: both hosts metering from the start (the
/// page asks once the Mixer shows; the web session always meters), the
/// meters each publishes compared after every block, the strips (the
/// desktop's mixer settings, the web control's) after every page message.
/// The device outputs, how many meter publications were compared, the web
/// side.
fn play_mix(
    document: note_core::looper::Document,
    drums: &[serde_json::Value],
    script: &[(usize, Step)],
    blocks: usize,
) -> (Vec<f32>, Vec<f32>, usize, Option<usize>, Web, Vec<Option<note_native_audio::render::MeterFrame>>) {
    let piano = SUITE[0].0;
    let _seeded = SeededEntropy::enter(SEED);
    let mut desk = Desk::new(piano);
    desk.host.ready_drum_pads().unwrap();
    assert!(!desktop_message(&mut desk.host, &serde_json::json!({"type": "metering", "enabled": true})));
    let mut web = Web::new(piano);
    web.session.ready_drum_pads().unwrap();
    web.follows = true;
    web.control = WebControl::new(web.session.now(), "glass").unwrap();
    web.message(serde_json::json!({"type": "instrument", "id": piano}));
    web.message(serde_json::json!({"type": "metering", "enabled": true}));
    let ids: Vec<_> = note_web_session::drum_kits().iter().map(|(id, _)| id.clone()).collect();
    web.message(serde_json::json!({"type": "drumKits", "ids": ids}));
    for _ in 0..SETTLE_BLOCKS {
        desk.block();
        web.block();
    }
    desk.host
        .loop_command(note_core::looper::Command::Load(document.clone(), String::new()))
        .unwrap();
    desk.host.settle_selection().unwrap();
    assert!(web.control.load(document).unwrap());
    web.batch();
    web.follow();
    let strips = |desk: &Desk, web: &Web| {
        assert_eq!(desk.host.music_settings().mixer, *web.control.mixer(), "the strips");
    };
    for message in drums {
        assert!(!desktop_message(&mut desk.host, message), "{message}");
        web.message(message.clone());
        assert_eq!(desktop_lanes(&desk.host), web_lanes(&web.control), "after {message}");
    }
    let (mut a, mut b, mut compared, mut differs, mut frames) = (Vec::new(), Vec::new(), 0, None, Vec::new());
    for n in 0..blocks {
        for (_, step) in script.iter().filter(|(at, _)| *at == n) {
            match step {
                Step::Page(message) => {
                    assert!(!desktop_message(&mut desk.host, message), "{message}");
                    web.message(message.clone());
                    assert_eq!(desktop_lanes(&desk.host), web_lanes(&web.control), "after block {n}'s {message}");
                    strips(&desk, &web);
                }
                Step::Key(event) => {
                    desk.apply(*event);
                    web.apply(*event);
                    web.take_captures();
                }
            }
        }
        a.extend(desk.block());
        b.extend(web.block());
        let (d, w) = (desk.host.snapshot().mixer_meters, web.session.meter_frame());
        frames.push(w);
        if let Some(d) = d {
            if Some(d) != w && differs.is_none() {
                println!("block {n}: the meters differ:\n desktop {d:?}\n web     {w:?}");
                differs = Some(n);
            }
            compared += 1;
        }
    }
    (a, b, compared, differs, web, frames)
}

#[test]
fn a_song_with_drums_mixed_while_it_plays_and_stopped_sounds_and_meters_as_on_the_desktop() {
    // The four-track song with a groove (Basement): every strip's level,
    // pan and EQ, the master's level and EQ, the drums' strip (level, pan,
    // mute, solo), the tracks' mute and solo, moved while it plays and while
    // it is stopped; the display's spectrum on a track, the master, a
    // track again, none. (A track removed: the next test.)
    use serde_json::json;
    use Step::*;
    let mix = |strip: u64, key: &str, value: f64| Page(json!({"type": "mixer", "strip": strip, "key": key, "value": value}));
    let drums = |change: serde_json::Value| Page(json!({"type": "drum", "edit": {"kind": "setStrip", "change": change}, "gesture": 7}));
    let lp = |action: &str, track: Option<u8>, value: Option<f64>, ticket: u32| Page(json!({"type": "loop", "action": action, "track": track, "value": value, "ticket": ticket}));
    let master = note_core::config::TRACK_COUNT as u64;
    let script = vec![
        (0, Page(json!({"type": "tempo", "bpm": 120}))),
        (1, mix(0, "level", -6.0)),
        (1, mix(master, "high", 2.5)),
        (2, lp("loop", None, Some(1.0), 1)),
        (4, lp("play", None, None, 2)),
        (5, Page(json!({"type": "spectrum", "strip": 1}))),
        (60, mix(1, "pan", -0.7)),
        (61, mix(1, "pan", -0.7)),
        (90, mix(2, "low", 6.0)),
        (91, mix(2, "mid", -4.5)),
        (92, mix(2, "high", 9.0)),
        (120, mix(3, "level", -60.0)),
        (150, drums(json!({"level": -9.0}))),
        (151, drums(json!({"pan": 0.5}))),
        (180, mix(master, "level", -3.0)),
        (181, Page(json!({"type": "spectrum", "strip": master}))),
        (200, lp("mute", Some(0), Some(1.0), 3)),
        (240, lp("solo", Some(1), Some(1.0), 4)),
        (280, drums(json!({"solo": true}))),
        (320, lp("solo", Some(1), Some(0.0), 5)),
        (340, drums(json!({"mute": true}))),
        (380, drums(json!({"mute": false, "solo": false}))),
        (381, lp("mute", Some(0), Some(0.0), 6)),
        (400, mix(3, "level", 4.0)),
        (401, mix(0, "level", 12.0)),
        (430, mix(1, "pan", 1.5)),
        (460, mix(master, "low", -12.0)),
        (461, mix(master, "low", -20.0)),
        (520, lp("stop", None, None, 7)),
        (530, mix(0, "level", -20.0)),
        (531, mix(master, "level", 0.0)),
        (532, drums(json!({"level": 3.0, "pan": -1.0}))),
        (540, Page(json!({"type": "spectrum", "strip": null}))),
        (560, lp("play", None, None, 8)),
        (600, Page(json!({"type": "spectrum", "strip": 2}))),
        (900, mix(2, "level", -12.0)),
        (1000, lp("stop", None, None, 11)),
        (1010, mix(1, "level", 0.0)),
        (1060, lp("play", None, None, 12)),
        (1300, lp("stop", None, None, 13)),
    ];
    let (desk, web, compared, differs, w, frames) = play_mix(song_document(), &groove("note-kit-basement"), &script, 1500);
    let (worst, first, peak) = compare(&desk, &web);
    println!(
        "the Mixer: peak {peak:.1} dBFS, difference {worst:.1} dBFS, first at {first:?} (block {:?}); the meters equal at all {compared} blocks; {} hits",
        first.map(|f| f / (BLOCK * 2)),
        w.session.hits_seen()
    );
    assert!(peak > -30.0, "it sounds");
    assert!(compared > 500, "the meters were compared ({compared})");
    assert_eq!(differs, None, "the meters the page is told differ from the desktop's");
    assert!(w.session.hits_seen() > 40, "the drums played ({})", w.session.hits_seen());
    assert!(first.is_none(), "the mixed song differs from the desktop");
    // The moves were heard: Track 4 (−60 dB from block 120: off) quiet on its
    // strip until it comes back up at 400; the display's spectrum on the
    // strips asked for, none while none was.
    let at = |n: usize| frames[n].unwrap();
    assert!(at(110).strips[3].peak > -40.0 && at(300).strips[3].peak == f64::NEG_INFINITY && at(480).strips[3].peak > -40.0,
        "Track 4's fader: {:?} {:?} {:?}", at(110).strips[3], at(300).strips[3], at(480).strips[3]);
    assert_eq!(at(100).spectrum.map(|s| s.strip), Some(1));
    assert_eq!(at(300).spectrum.map(|s| s.strip), Some(TRACK_COUNT as u8), "the master");
    assert_eq!(at(560).spectrum, None);
    assert_eq!(at(700).spectrum.map(|s| s.strip), Some(2));
    assert!(at(300).drums.peak.is_finite(), "the drums' meter");
    // The strips the page is told (the desktop's preferences), equal.
    let m = w.control.mixer();
    assert_eq!(m.strips()[0].level, -20.0);
    assert_eq!(m.strips()[1].pan, Some(1.0), "clamped");
    assert_eq!(m.get("master").unwrap().low, -12.0, "clamped");
}

#[test]
fn six_tracks_keep_sounding_in_time_under_mute_and_solo() {
    use serde_json::json;
    use Step::Page;
    let instruments = [
        "note-piano", "note-organ", "note-electric-piano",
        "note-reed-71", "note-pocket-bass", "note-parlor-poly",
    ];
    let layers = [60, 67, 72, 64, 40, 55].into_iter().enumerate().map(|(track, midi)| {
        json!({"track": track, "span": [0, 8], "notes": [
            {"id": track + 1, "beat": 0, "midi": midi, "duration": 6, "velocity": 0.8}
        ]})
    }).collect::<Vec<_>>();
    let document = note_core::loop_format::sanitize_audio(
        &json!({"version": 6, "length": 8, "tracks": instruments.len(),
            "instruments": instruments, "layers": layers}),
        TRACK_COUNT,
    ).unwrap().into();
    let script = [
        (1, Page(json!({"type": "loop", "action": "arm", "track": 5, "ticket": 1}))),
        (2, Page(json!({"type": "loop", "action": "play", "ticket": 2}))),
        (100, Page(json!({"type": "loop", "action": "mute", "track": 4, "value": 1, "ticket": 3}))),
        (160, Page(json!({"type": "loop", "action": "solo", "track": 5, "value": 1, "ticket": 4}))),
        (240, Page(json!({"type": "loop", "action": "solo", "track": 5, "value": 0, "ticket": 5}))),
        (260, Page(json!({"type": "loop", "action": "mute", "track": 4, "value": 0, "ticket": 6}))),
    ];
    let (desk, web, compared, differs, w, frames) = play_mix(document, &[], &script, 380);
    assert_eq!(w.play, 5);
    assert_eq!(w.engine.each_ref().map(|id| id.as_deref().unwrap()), instruments);
    assert_eq!(compare(&desk, &web).1, None, "first differing device sample");
    assert!(compared > 100);
    assert_eq!(differs, None, "first differing meter block");
    let peak = |block: usize, track: usize| frames[block].unwrap().strips[track].peak;
    for t in 0..instruments.len() {
        assert!(peak(90, t).is_finite(), "track {t} started");
        assert_eq!(peak(220, t).is_finite(), t == 5, "only the sixth track is soloed");
    }
    assert_eq!(peak(150, 4), f64::NEG_INFINITY, "the fifth track muted");
    assert!(peak(350, 4).is_finite(), "the fifth track resumed its held note");
}

#[test]
fn strips_follow_their_tracks_as_on_the_desktop() {
    // Each track's strip set apart, then Track 2 removed from the middle
    // (Tracks 3 and 4 move up, their strips with them, a new last track
    // at its default), its undo (all back), the removal again and a redo:
    // the strips (the desktop host's mixer, the web control's) equal after
    // every message (`play_mix`), and where each went. The sound is not
    // compared here: removing a track changes the instruments of the places
    // after it, and an instrument change is not yet bit-identical to the
    // desktop's (docs/web/WEB-MIXER.md).

    use serde_json::json;
    use Step::*;
    let mix = |strip: u64, key: &str, value: f64| Page(json!({"type": "mixer", "strip": strip, "key": key, "value": value}));
    let lp = |action: &str, track: Option<u8>, ticket: u32| Page(json!({"type": "loop", "action": action, "track": track, "ticket": ticket}));
    let script = vec![
        (0, mix(0, "level", -1.0)),
        (0, mix(1, "level", -2.0)),
        (0, mix(1, "pan", -0.25)),
        (0, mix(2, "level", -3.0)),
        (0, mix(2, "high", 4.0)),
        (0, mix(3, "level", -4.0)),
        (0, mix(3, "pan", 0.75)),
        (0, mix(TRACK_COUNT as u64, "level", -5.0)),
        (2, lp("play", None, 1)),
        (100, lp("stop", None, 2)),
        (110, lp("removeTrack", Some(1), 3)),
        (120, lp("undo", None, 4)),
        (130, lp("removeTrack", Some(1), 5)),
        (140, lp("undo", None, 6)),
        (150, lp("redo", None, 7)),
    ];
    let level = |w: &Web| w.control.mixer().strips().iter().map(|s| (s.level, s.pan)).collect::<Vec<_>>();
    let (_, _, _, _, w, _) = play_mix(song_document(), &groove("note-kit-basement"), &script, 160);
    let mut expected = vec![(0.0, Some(0.0)); TRACK_COUNT];
    expected[..3].copy_from_slice(&[(-1.0, Some(0.0)), (-3.0, Some(0.0)), (-4.0, Some(0.75))]);
    expected.push((-5.0, None));
    assert_eq!(
        level(&w),
        expected,
        "Tracks 3 and 4 moved up with their strips; the new last track at its default; the master stays"
    );
    assert_eq!(w.control.mixer().strips()[1].high, 4.0, "the whole strip moved");
}

#[test]
fn mixer_refusals_are_the_desktops() {
    // Refused on both (the master's pan, a strip past the master, an
    // unknown key, a value that is not a number), with the same words.
    use serde_json::json;
    let piano = SUITE[0].0;
    let _seeded = SeededEntropy::enter(SEED);
    let mut desk = Desk::new(piano);
    let mut web = Web::new(piano);
    let master = note_core::config::TRACK_COUNT;
    for (strip, key, value) in [(master, "pan", 0.3), (master + 1, "level", 0.0), (0, "volume", 1.0), (0, "level", f64::NAN)] {
        let message = json!({"type": "mixer", "strip": strip, "key": key, "value": value});
        let desktop = note_core::song_control::mixer_message(strip, key, value)
            .map_err(str::to_owned)
            .and_then(|(s, k, v)| desk.host.hand_mixer(s, k, v, None));
        // `value` NaN is null on the wire (JSON has no NaN): the shell
        // could not parse it; the web control refuses it as not a command.
        let web_answer = web.control.message(&message);
        assert!(desktop.is_err() && web_answer.is_err(), "{message}: {desktop:?} {web_answer:?}");
        assert_eq!(desktop.unwrap_err(), web_answer.unwrap_err(), "{message}");
    }
    assert_eq!(desk.host.music_settings().mixer, *web.control.mixer(), "nothing changed");
    assert!(web.control.take_ops().is_empty());
}
