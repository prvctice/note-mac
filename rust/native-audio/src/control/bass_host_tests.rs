//! The bass on the desktop engine, rendered offline through the live host:
//! what sounds, on which channel, what a recording keeps and what the
//! player's own instrument does beside it.
use super::*;
use crate::render::{Renderer, BLOCK};
use note_core::chords::{Performance, Settings};
use note_core::looper::Command;
use note_dsp::mixer::Mix;

const RATE: u32 = 48000;
/// The bass's own channel: past the tracks'.
const OWN: u64 = TRACKS as u64;
const PIANO: &str = "note-electric-piano";
/// C, Am, F and G, by the keys that play them in C major.
const ROUND: [u8; 4] = [60, 69, 65, 67];
const BASS: bus::Owner = bus::Owner::Bass;
/// The recorded bass, on the song's second track.
const TAKE: bus::Owner = bus::Owner::Loop(Some(1));
/// Seconds a beat at 100 BPM.
const BEAT: f64 = 0.6;

struct Room {
    renderer: Renderer,
    host: Host,
    heard: Vec<f32>,
    events: std::sync::mpsc::Receiver<VisualEvent>,
    /// The notes as they sounded: when, whose and which.
    sounded: Vec<(f64, bus::Owner, f64)>,
    /// The bass's lights on now.
    lit: Vec<u32>,
}
/// A voice's start: when, its note, velocity and mixer channel, its plan slot.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Start {
    at: f64,
    midi: f64,
    velocity: f64,
    channel: u64,
    slot: u64,
}
impl Room {
    /// The player on Electric piano, C major, a chord for every key.
    fn new(bass: Mode, sound: Sound) -> Self {
        Self::hearing(Mix::FULL, bass, sound)
    }
    /// The same with only `mix` of what plays heard.
    fn hearing(mix: Mix, bass: Mode, sound: Sound) -> Self {
        let (renderer, port) = Renderer::with_mix(RATE, mix).unwrap();
        let mut host = Host::interactive(port, RATE, None).unwrap();
        let (sender, events) = std::sync::mpsc::sync_channel(200_000);
        host.attach_visual_events(sender).unwrap();
        for id in [PIANO, "note-bass", "note-pocket-bass"] {
            host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
        }
        let mut room = Self { renderer, host, heard: vec![], events, sounded: vec![], lit: vec![] };
        room.host.set_loop_tempo(100.0).unwrap();
        room.run(0.1);
        room.host.set_track_instrument(0, Choice::Custom(PIANO.into())).unwrap();
        room.host.loop_command(Command::Arm(0.0)).unwrap();
        room.set(bass, sound);
        room.run(0.4);
        room
    }
    fn set(&mut self, bass: Mode, bass_sound: Sound) {
        self.host
            .configure_chords(Settings {
                shown: true,
                key_mode: true,
                performance: Performance::Chord,
                bass,
                bass_sound,
                ..Settings::default()
            })
            .unwrap();
    }
    fn run(&mut self, seconds: f64) {
        let end = self.host.now() + seconds;
        self.to(end);
    }
    fn to(&mut self, end: f64) {
        let mut buffer = [0.0f32; BLOCK * 2];
        while self.host.now() < end - 1e-9 {
            self.renderer.output(&mut buffer, 2, true);
            self.heard.extend_from_slice(&buffer);
            self.host.pump(self.host.now()).unwrap();
            for e in self.events.try_iter() {
                match e.kind {
                    VisualEventKind::VoiceOn { midi, owner, .. } => {
                        let at = e.audio_frame as f64 / f64::from(RATE);
                        self.sounded.push((at, owner, midi));
                    }
                    VisualEventKind::LightOn { light, owner: bus::Owner::Bass, .. } => self.lit.push(light),
                    VisualEventKind::LightOff { light, .. } => self.lit.retain(|l| *l != light),
                    _ => {}
                }
            }
        }
        assert_eq!(self.host.port.shared.fault.load(Ordering::Acquire), 0);
    }
    fn starts(&self) -> Vec<Start> {
        self.host
            .commands
            .iter()
            .filter(|c| c["intent"]["kind"] == "start-custom")
            .map(|c| Start {
                at: c["intent"]["requestedTime"].as_f64().unwrap(),
                midi: c["intent"]["midi"].as_f64().unwrap(),
                velocity: c["intent"]["velocity"].as_f64().unwrap(),
                channel: c["intent"]["destination"].as_u64().unwrap(),
                slot: c["intent"]["slot"].as_u64().unwrap(),
            })
            .collect()
    }
    /// The notes started on a mixer channel from `from`.
    fn channel(&self, channel: u64, from: f64) -> Vec<f64> {
        self.starts().iter().filter(|s| s.channel == channel && s.at >= from).map(|s| s.midi).collect()
    }
    /// The notes `owner` sounded from `from`, in order.
    fn line(&self, owner: bus::Owner, from: f64) -> Vec<f64> {
        self.sounded.iter().filter(|s| s.1 == owner && s.0 >= from - 1e-6).map(|s| s.2).collect()
    }
    /// Each chord of the round for a bar, the next taking over `late`
    /// seconds after the bar line.
    fn round(&mut self, start: f64, late: f64) {
        for (bar, key) in ROUND.into_iter().enumerate() {
            self.to(start + bar as f64 * 4.0 * BEAT + if bar > 0 { late } else { 0.0 });
            if bar > 0 {
                self.host.player_off(ROUND[bar - 1]).unwrap();
            }
            self.host.player_on(key, 0.8).unwrap();
        }
        self.to(start + 16.0 * BEAT - 0.02);
        self.host.player_off(ROUND[3]).unwrap();
    }
    fn view(&self) -> LoopSnapshot {
        self.host.loop_snapshot().unwrap().clone()
    }
    fn in_use(&self) -> usize {
        self.view().state.tracks_in_use.unwrap()
    }
    fn close(mut self) {
        self.host.stop("test-close").unwrap();
        self.run(crate::render::DRAIN_SECONDS);
        assert!(self.host.drained_but_tails(), "{}", self.host.cleanup());
    }
}

#[test]
fn a_chord_brings_its_root_on_its_own_channel_and_takes_it_away() {
    let mut room = Room::new(Mode::Walking, Sound::Bass);
    room.host.player_on(69, 0.8).unwrap();
    room.run(1.5);
    // Stopped, it holds the root in every mode, struck with the chord.
    let starts = room.starts();
    let chord: Vec<Start> = starts.iter().copied().filter(|s| s.channel == 0).collect();
    let bass: Vec<Start> = starts.iter().copied().filter(|s| s.channel == OWN).collect();
    assert_eq!((chord.len(), bass.len(), starts.len()), (3, 1, 4));
    assert_eq!(bass[0].midi, 33.0);
    assert!((bass[0].at - chord[0].at).abs() < 1e-9, "{starts:?}");
    // Softer than the hands, never faint.
    let touch = bass[0].velocity / chord[0].velocity;
    assert!((0.6..0.8).contains(&touch), "{touch}");
    // The chord's name and the player's held notes are the chord's alone.
    assert_eq!(room.host.turn_view().lit_notes.len(), 3);
    assert_eq!(room.host.snapshot().held, 3);
    room.host.player_off(69).unwrap();
    room.run(3.0);
    assert!(room.host.bass.sounding.is_none());
    assert_eq!(room.host.voices.len(), 0);
    assert!(room.lit.is_empty());
    // Off, a chord is only the chord.
    room.set(Mode::Off, Sound::Bass);
    let before = room.starts().len();
    room.host.player_on(60, 0.8).unwrap();
    room.run(0.3);
    assert_eq!(room.starts().len(), before + 3);
    room.host.player_off(60).unwrap();
    room.close();
}
#[test]
fn a_note_it_cannot_play_is_left_out_and_everything_plays_on() {
    let mut room = Room::new(Mode::Root, Sound::Bass);
    let bass = |room: &Room| room.starts().iter().filter(|s| s.channel == OWN).count();
    // Its instrument refuses a note with no velocity.
    let now = room.host.now();
    room.host.bass_on(33, f64::NAN, None, now).unwrap();
    room.run(0.2);
    assert_eq!((bass(&room), room.host.bass.refused), (0, 1));
    room.host.player_on(69, 0.8).unwrap();
    room.run(0.5);
    assert_eq!((room.starts().len(), bass(&room)), (4, 1), "the next as ever");
    room.host.player_off(69).unwrap();
    room.close();
}
#[test]
fn turning_it_off_or_closing_with_a_chord_down_ends_its_note() {
    let mut room = Room::new(Mode::Root, Sound::PocketBass);
    room.host.player_on(60, 0.8).unwrap();
    room.run(0.3);
    assert!(room.host.bass.sounding.is_some());
    room.set(Mode::Off, Sound::PocketBass);
    room.run(0.1);
    assert!(room.host.bass.sounding.is_none());
    room.set(Mode::Root, Sound::Bass);
    room.run(0.3);
    assert!(room.host.bass.sounding.is_some());
    room.close();
}
/// The same playing with and without the bass, the player's track heard
/// alone: it is the same to the last bit.
#[test]
fn the_players_instrument_is_the_same_to_the_bit_with_the_bass_on_and_off() {
    for (instrument, hands) in [(PIANO, 0.8), ("note-bass", 0.6)] {
        let render = |bass: Mode| {
            let _same_noise = crate::render::SeededEntropy::enter(7);
            let hands_alone = Mix { isolate: Some(0), master: false, space: true, shared: None };
            let mut room = Room::hearing(hands_alone, bass, Sound::Bass);
            room.host.set_track_instrument(0, Choice::Custom(instrument.into())).unwrap();
            room.run(0.3);
            room.host.loop_command(Command::Record).unwrap();
            let start = room.host.now();
            for (i, key) in ROUND.into_iter().enumerate() {
                room.host.player_on(key, hands).unwrap();
                room.to(start + (i + 1) as f64 * 0.9);
                room.host.player_off(key).unwrap();
            }
            room.run(1.0);
            let others = room.starts().iter().filter(|s| s.channel == OWN).count();
            (std::mem::take(&mut room.heard), others)
        };
        let (without, none) = render(Mode::Off);
        let (with, notes) = render(Mode::Walking);
        assert_eq!(none, 0);
        assert!(notes >= 5, "{notes}");
        assert!(without.iter().any(|s| s.abs() > 0.01));
        let differs = without.iter().zip(&with).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
        assert_eq!((without.len(), differs), (with.len(), 0), "{instrument}");
    }
}
#[test]
fn a_take_keeps_the_bass_on_a_new_track_and_its_playback_quiets_the_live_one() {
    let mut room = Room::new(Mode::Walking, Sound::Bass);
    room.host.loop_command(Command::Record).unwrap();
    let start = room.host.now();
    room.round(start, -0.02);
    let live = room.line(BASS, start);
    assert_eq!(live.len(), 16, "{live:?}");
    room.host.loop_command(Command::Record).unwrap();
    let stopped = room.host.now();
    let view = room.view();
    assert_eq!(view.instrument_ids[1].as_deref(), Some("note-bass"));
    assert_eq!((room.in_use(), view.state.tracks[0].layers, view.state.tracks[1].layers), (2, 1, 1));
    // It plays round again, chords and bass, note for note, from the first.
    room.run(16.0 * BEAT + 0.3);
    assert_eq!(room.line(TAKE, stopped)[..16], live[..]);
    // Chords over it: the recorded bass has the line to itself.
    let over = room.host.now();
    let phase = (over - stopped) / (16.0 * BEAT);
    room.host.player_on(60, 0.8).unwrap();
    room.run(3.0 * BEAT);
    room.host.player_off(60).unwrap();
    assert!(room.line(BASS, over).is_empty(), "{phase} {:?}", room.line(BASS, over));
    // Turned off in the Mixer, it leaves the line to the live one.
    room.host.loop_command(Command::Mute(1.0, true)).unwrap();
    room.host.player_on(60, 0.8).unwrap();
    room.run(2.0 * BEAT);
    room.host.player_off(60).unwrap();
    assert!(!room.line(BASS, over).is_empty());
    room.host.loop_command(Command::Stop(String::new())).unwrap();
    // One undo for the mute, one for the take: chords, bass and its track.
    while room.view().state.tracks[0].layers > 0 {
        assert!(room.view().can_undo);
        assert_eq!(room.view().state.tracks[1].layers, 1);
        room.host.loop_command(Command::Undo).unwrap();
    }
    assert_eq!((room.in_use(), room.view().state.tracks[1].layers), (1, 0));
    room.host.loop_command(Command::Redo).unwrap();
    let view = room.view();
    assert_eq!((room.in_use(), view.state.tracks[0].layers, view.state.tracks[1].layers), (2, 1, 1));
    assert_eq!(view.instrument_ids[1].as_deref(), Some("note-bass"));
    room.close();
}
/// Changes played 40 ms after the bar line: the old root, struck on the line,
/// stops as the new one lands, and the take has the new roots alone.
#[test]
fn a_late_change_stops_the_old_root_and_is_recorded_clean() {
    let mut room = Room::new(Mode::Root, Sound::Bass);
    room.host.loop_command(Command::Record).unwrap();
    let start = room.host.now();
    room.round(start, 0.04);
    room.host.loop_command(Command::Stop(String::new())).unwrap();
    assert_eq!(room.line(BASS, start), [36.0, 36.0, 33.0, 33.0, 29.0, 29.0, 31.0]);
    let rows = &room.host.commands;
    let voice = |c: &Value| (c["slot"].clone(), c["generation"].clone());
    let struck: Vec<_> = rows
        .iter()
        .filter(|c| c["intent"]["kind"] == "start-custom" && c["intent"]["destination"] == OWN)
        .map(voice)
        .collect();
    let stopped = rows
        .iter()
        .filter(|c| c["intent"]["kind"] == "envelope" && c["intent"]["endKind"] == "Stop")
        .filter(|c| struck.contains(&voice(c)))
        .count();
    assert_eq!(stopped, 3);
    let view = room.view();
    let doc = view.document.as_ref().as_ref().unwrap();
    let bass: Vec<f64> =
        doc.layers.iter().filter(|l| l.track == 1.0).flat_map(|l| l.notes.iter().map(|n| n.midi)).collect();
    assert_eq!(bass, [36.0, 33.0, 29.0, 31.0]);
    room.close();
}
/// Recall has what the hands played, the same with the bass on and off.
#[test]
fn recall_keeps_the_chords_and_not_the_bass() {
    use crate::control::recall_host::RecallResult;
    use note_core::recall::RecallAction;
    let phrase = |bass| {
        let mut room = Room::new(bass, Sound::Bass);
        let start = room.host.now();
        room.round(start, 0.0);
        room.run(0.1);
        assert_eq!(room.line(BASS, start).is_empty(), bass == Mode::Off);
        let RecallResult::View(view) = room.host.recall(RecallAction::Open).unwrap() else { panic!("a view") };
        room.host.recall(RecallAction::Close { token: view.token }).unwrap();
        room.close();
        (view.count, view.seconds, view.marks)
    };
    let without = phrase(Mode::Off);
    assert!(without.0 >= 12, "four chords: {without:?}");
    assert_eq!(phrase(Mode::Walking), without);
}
#[test]
fn laps_round_a_cycle_keep_the_bass_with_each_take() {
    let mut room = Room::new(Mode::Root, Sound::PocketBass);
    room.host.loop_command(Command::SetLength(4.0)).unwrap();
    room.host.loop_command(Command::Record).unwrap();
    // The recording starts with its first note.
    let start = room.host.now();
    for (lap, key) in [60u8, 69, 65].into_iter().enumerate() {
        room.to(start + lap as f64 * 4.0 * BEAT + if lap > 0 { 0.03 } else { 0.0 });
        room.host.player_on(key, 0.8).unwrap();
        room.to(start + (lap + 1) as f64 * 4.0 * BEAT - 0.1);
        room.host.player_off(key).unwrap();
    }
    // Every lap's root was heard live, over none of the laps before.
    assert_eq!(room.line(BASS, start), [36.0, 33.0, 29.0]);
    assert!(room.line(TAKE, start).is_empty());
    room.host.loop_command(Command::Stop(String::new())).unwrap();
    let view = room.view();
    let doc = view.document.as_ref().as_ref().unwrap();
    let bass: Vec<(Option<bool>, f64)> =
        doc.layers.iter().filter(|l| l.track == 1.0).map(|l| (l.active, l.notes[0].midi)).collect();
    assert_eq!(bass, [(Some(false), 36.0), (Some(false), 33.0), (Some(true), 29.0)]);
    room.host.loop_command(Command::Undo).unwrap();
    assert_eq!((room.in_use(), room.view().state.tracks[1].layers), (1, 0));
    room.close();
}
#[test]
fn with_every_track_in_use_it_sounds_and_one_sentence_says_it_was_not_kept() {
    let mut room = Room::new(Mode::Fifth, Sound::Bass);
    for _ in 1..TRACKS {
        room.host.loop_command(Command::AddTrack).unwrap();
    }
    room.host.loop_command(Command::Arm(0.0)).unwrap();
    for track in 1..TRACKS {
        room.host.set_track_instrument(track, Choice::Custom(PIANO.into())).unwrap();
    }
    room.run(0.1);
    room.host.loop_command(Command::Record).unwrap();
    let start = room.host.now();
    room.host.player_on(60, 0.8).unwrap();
    room.to(start + 4.0 * BEAT);
    room.host.player_off(60).unwrap();
    room.host.loop_command(Command::Stop(String::new())).unwrap();
    assert_eq!(room.line(BASS, start), [36.0, 31.0]);
    let view = room.view();
    assert_eq!(view.state.message, "The bass was not recorded: every track is in use.");
    assert_eq!(view.state.tracks.iter().map(|t| t.layers).sum::<usize>(), 1);
    // The next publication no longer says it.
    room.host.loop_command(Command::Play).unwrap();
    assert_eq!(room.view().state.message, "");
    room.close();
}
/// The live bass plays through a track set to it when the song has one: at
/// that track's own controls, on its channel.
#[test]
fn it_plays_through_a_track_set_to_it() {
    let mut room = Room::new(Mode::Root, Sound::Bass);
    room.host.loop_command(Command::AddTrack).unwrap();
    room.host.set_track_instrument(1, Choice::Custom("note-bass".into())).unwrap();
    room.host.loop_command(Command::Arm(0.0)).unwrap();
    room.run(0.2);
    let from = room.host.now();
    room.host.player_on(60, 0.8).unwrap();
    room.run(0.3);
    room.host.player_off(60).unwrap();
    assert_eq!((room.channel(1, from), room.channel(OWN, from)), (vec![36.0], vec![]));
    // Under the hands, it is theirs: the bass keeps to its own.
    room.host.loop_command(Command::Arm(1.0)).unwrap();
    room.run(0.1);
    let from = room.host.now();
    room.host.player_on(60, 0.8).unwrap();
    room.run(0.3);
    room.host.player_off(60).unwrap();
    assert_eq!((room.channel(1, from).len(), room.channel(OWN, from)), (3, vec![36.0]));
    room.close();
}
/// An arpeggio at full speed over a walking bass at 200 BPM: its notes join,
/// its few tails are its own, and the player's are cut no more than without.
#[test]
fn its_notes_join_and_its_tails_never_cost_the_player_one() {
    let play = |bass: Mode| {
        let mut room = Room::new(bass, Sound::Bass);
        room.host.set_loop_tempo(200.0).unwrap();
        room.host
            .configure_chords(Settings {
                performance: Performance::Arp,
                range: 2,
                ..room.host.chord_settings().clone()
            })
            .unwrap();
        room.host.loop_command(Command::Record).unwrap();
        let start = room.host.now();
        room.host.player_on(60, 0.9).unwrap();
        let mut most = 0;
        while room.host.now() < start + 8.0 {
            room.run(0.02);
            let host = &room.host;
            let alive = host.bass.tails.iter().filter(|t| host.voices.get(**t).is_some_and(|v| !v.state().ended));
            most = most.max(alive.count() + usize::from(host.bass.sounding.is_some()));
        }
        room.host.player_off(60).unwrap();
        room.run(0.5);
        (room.host.stopped_release_tails, room.host.refused_voice_starts, most, room)
    };
    let (cut, refused, none, room) = play(Mode::Off);
    room.close();
    let (cut_with, refused_with, most, room) = play(Mode::Walking);
    assert_eq!((none, cut, refused), (0, cut_with, refused_with));
    assert!((2..=TAILS + 1).contains(&most), "{most}");
    // Each note ends where the next begins.
    let on: Vec<f64> = room.sounded.iter().filter(|s| s.1 == BASS).map(|s| s.0).collect();
    assert!(on.len() >= 26, "{}", on.len());
    assert!(on[1..].windows(2).all(|w| (w[1] - w[0] - 0.3).abs() < 0.012), "{on:?}");
    room.close();
}

/// Listening equivalents (run by hand: `cargo test --lib bass_render --
/// --ignored --nocapture`, BASS_RENDER_DIR=<dir> to keep the WAVs): C Am F G
/// for two rounds at 100 BPM in every mode, on Electric piano and Piano, the
/// chords and the bass apart and together; then the take of it, played back.
/// Levels, the most voices alive and the line's onsets printed.
#[test]
#[ignore]
fn bass_render() {
    let dir = std::env::var_os("BASS_RENDER_DIR").map(std::path::PathBuf::from);
    let db = |v: f64| 20.0 * v.max(1e-9).log10();
    let level = |frames: &[f32]| {
        let peak = frames.iter().fold(0.0f32, |p, v| p.max(v.abs()));
        let rms = (frames.iter().map(|v| f64::from(v * v)).sum::<f64>() / frames.len().max(1) as f64).sqrt();
        (db(f64::from(peak)), db(rms))
    };
    let write = |name: &str, frames: &[f32]| {
        let Some(dir) = &dir else { return };
        std::fs::create_dir_all(dir).unwrap();
        let data = (frames.len() * 4) as u32;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + data).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend([3u16, 2].iter().flat_map(|v| v.to_le_bytes()));
        bytes.extend([RATE, RATE * 8].iter().flat_map(|v| v.to_le_bytes()));
        bytes.extend([8u16, 32].iter().flat_map(|v| v.to_le_bytes()));
        bytes.extend(b"data");
        bytes.extend(data.to_le_bytes());
        bytes.extend(frames.iter().flat_map(|v| v.to_le_bytes()));
        std::fs::write(dir.join(format!("{name}.wav")), bytes).unwrap();
    };
    let strip = |isolate| Mix { isolate: Some(isolate), master: false, space: true, shared: None };
    println!("mode, sound and hands           part     peak dBFS   RMS dBFS  voices");
    for (instrument, sound) in [(PIANO, Sound::Bass), (PIANO, Sound::PocketBass), ("note-piano", Sound::Bass)] {
        for mode in [Mode::Root, Mode::Fifth, Mode::Walking] {
            for (part, mix) in [("both", Mix::FULL), ("chords", strip(0)), ("bass", strip(TRACKS)), ("take", strip(1))] {
                let _same_noise = crate::render::SeededEntropy::enter(7);
                let mut room = Room::hearing(mix, mode, sound);
                room.host.put_instrument(instrument, note_instrument::suite(instrument).unwrap()).unwrap();
                room.run(0.2);
                room.host.set_track_instrument(0, Choice::Custom(instrument.into())).unwrap();
                room.run(0.3);
                room.host.loop_command(Command::Record).unwrap();
                let start = room.host.now();
                let from = room.heard.len();
                room.round(start, -0.02);
                room.to(start + 16.0 * BEAT - 0.01);
                let mut most = 0;
                for (i, key) in ROUND.into_iter().enumerate() {
                    room.to(start + (16 + 4 * i) as f64 * BEAT - 0.01);
                    room.host.player_on(key, 0.8).unwrap();
                    room.to(start + (20 + 4 * i) as f64 * BEAT - 0.02);
                    room.host.player_off(key).unwrap();
                    most = most.max(room.host.voices.len());
                }
                let line = room.line(BASS, start);
                room.host.loop_command(Command::Record).unwrap();
                let taken = room.heard.len();
                room.run(32.0 * BEAT);
                let part_of = if part == "take" { &room.heard[taken..] } else { &room.heard[from..taken] };
                let (peak, rms) = level(part_of);
                let name = format!("{}-{mode:?}-{sound:?}", instrument.trim_start_matches("note-"));
                println!("{name:32}{part:8} {peak:9.1}  {rms:9.1}  {most:6}");
                write(&format!("{name}-{part}"), part_of);
                if part == "both" {
                    println!("  {line:?}");
                }
            }
        }
    }
}
