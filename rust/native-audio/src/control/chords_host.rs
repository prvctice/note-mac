//! The chord performer on the desktop engine (`note_core::chords`). Every
//! player note (the on-screen keys, the computer keys, the scene, a MIDI
//! keyboard) passes through it, and so do the plate's keys. A key it plays
//! becomes the notes it plans: they go on the note bus as the player's, so
//! they sound, light the keys and the scene, and record like any note. The
//! ones it plans ahead (a strum's later notes, an arpeggio's steps) are built
//! ahead on the audio clock with their exact start, as a song's notes are,
//! and record where they sound.
use super::*;
use note_core::chords::{Button, Clock, Face, Out, Performer, Settings};

#[derive(Debug)]
pub(super) struct ChordHost {
    pub performer: Performer,
    /// How many chords sound each pitch (two chords may share one: the
    /// pitch ends with the last).
    counts: [u16; 128],
    /// The pitches each chord sounds now (started and not let go).
    sounding: BTreeMap<u32, Vec<u8>>,
    /// Where the note being put on the bus records (the moment the performer
    /// gave it), while it is put there.
    capture_at: Option<f64>,
    /// The face last published.
    published: Option<Face>,
    /// The voice each pitch's last strike started: a re-strike replaces it
    /// as a key does (the same string struck again), never stacks on its tail.
    struck: [Option<u32>; 128],
}
impl Default for ChordHost {
    fn default() -> Self {
        Self {
            performer: Performer::new(),
            counts: [0; 128],
            sounding: BTreeMap::new(),
            capture_at: None,
            published: None,
            struck: [None; 128],
        }
    }
}
/// The transport owner of one chord's planned notes: withdrawing them
/// withdraws that chord's alone.
pub(super) fn owner(chord: u32) -> transport::Owner {
    transport::Owner::from(format!("chord:{chord}").as_str())
}

impl Host {
    fn chord_clock(&mut self) -> Result<Clock> {
        Ok(Clock {
            now: self.now(),
            lead: self.live_lead(),
            bpm: self.click_tempo(),
            beat: self.loop_beat()?,
            strike: self.strike_at(),
        })
    }
    /// Play → Chords and Key mode, as the page keeps them.
    pub fn configure_chords(&mut self, settings: Settings) -> Result<()> {
        let clock = self.chord_clock()?;
        let out = self.chords.performer.configure(settings, &clock);
        self.run_chords(out)
    }
    pub fn chord_settings(&self) -> &Settings {
        self.chords.performer.settings()
    }
    /// A plate key down or up (`tap`: a pointer's press, which latches).
    pub fn chord_plate(&mut self, button: Button, down: bool, tap: bool) -> Result<()> {
        let clock = self.chord_clock()?;
        let out = self.chords.performer.plate(button, down, tap, &clock);
        self.run_chords(out)
    }
    /// Whether a MIDI keyboard's note is one of the plate's keys (the low
    /// octave): it is not bent into the key, and plays no note.
    pub(super) fn chord_low_key(&self, midi: u8) -> bool {
        self.chords.performer.low_key(midi)
    }
    /// Whether a MIDI note went down as a plate key and is still down.
    pub(super) fn chord_low_held(&self, midi: u8) -> bool {
        self.chords.performer.low_held(midi)
    }
    /// A low-octave plate key down, or lifted (its finger, under the pedal).
    pub(super) fn chord_low(&mut self, midi: u8, down: bool) -> Result<()> {
        let clock = self.chord_clock()?;
        let out = self.chords.performer.low(midi, down, &clock);
        self.run_chords(out)
    }
    /// A low-octave note's release: whether it was a plate key.
    pub(super) fn chord_low_end(&mut self, midi: u8) -> Result<bool> {
        let clock = self.chord_clock()?;
        let Some(out) = self.chords.performer.low_end(midi, &clock) else {
            return Ok(false);
        };
        self.run_chords(out)?;
        Ok(true)
    }
    /// A player's key, through the performer: whether it took it (it plays
    /// the key's chord, or a performance of it).
    pub(super) fn chord_press(&mut self, midi: u8, velocity: f64) -> Result<bool> {
        if !self.chords.performer.listens() {
            return Ok(false);
        }
        let clock = self.chord_clock()?;
        let Some(out) = self.chords.performer.press(midi, velocity, &clock) else {
            return Ok(false);
        };
        // The page asked for a voice at this key; the chord's notes answer
        // instead (each with its own voice), so its request ends here.
        let frame = self.port.shared.frame.load(Ordering::Acquire);
        if let Some(visual) = self.visual.as_mut() {
            visual.publish(
                VisualEventKind::VoiceRefused {
                    midi: f64::from(midi),
                    owner: bus::Owner::Player,
                },
                frame,
                self.wall,
            );
        }
        self.run_chords(out)?;
        Ok(true)
    }
    /// A player's key let go: whether it was one the performer plays.
    pub(super) fn chord_release(&mut self, midi: u8) -> Result<bool> {
        let clock = self.chord_clock()?;
        let Some(out) = self.chords.performer.release(midi, &clock) else {
            return Ok(false);
        };
        self.run_chords(out)?;
        Ok(true)
    }
    /// The next steps of the arpeggios and patterns held (as the host pumps).
    pub(super) fn chords_tick(&mut self) -> Result<()> {
        if self.stopped() || !self.chords.performer.cycling() {
            return Ok(());
        }
        let clock = self.chord_clock()?;
        let out = self.chords.performer.tick(&clock);
        self.run_chords(out)
    }
    /// The player's release (focus lost, a new instrument, closing): every
    /// chord ends.
    pub(super) fn chords_release_all(&mut self) -> Result<()> {
        let out = self.chords.performer.release_all();
        self.run_chords(out)
    }
    /// After the bus let every player note go: nothing of the chords sounds.
    pub(super) fn chords_released(&mut self) {
        self.chords.counts = [0; 128];
        self.chords.sounding.clear();
        self.chords.struck = [None; 128];
    }
    /// Where the note being put on the bus records, if the performer gave it.
    pub(super) fn chord_capture_at(&self) -> Option<f64> {
        self.chords.capture_at
    }
    fn run_chords(&mut self, out: Vec<Out>) -> Result<()> {
        for o in out {
            match o {
                Out::On {
                    chord,
                    midi,
                    velocity,
                    at,
                    record,
                } => {
                    let now = self.now();
                    // A note due with the key itself starts as a key's does
                    // (built now, at the live lead); a later one is built ahead
                    // to start exactly when it is due.
                    if at <= now + self.live_lead() + 1e-6 {
                        self.chord_note_on(chord, midi, velocity, None, Some(record))?;
                        continue;
                    }
                    let voice = if transport::should_prebuild(now, Some(at))
                        && self.voice_capacity_available()
                    {
                        let start = self.prebuilt_start(at);
                        Some(self.build_voice_for(
                            f64::from(midi),
                            velocity,
                            start,
                            bus::Owner::Player,
                        )?)
                    } else {
                        None
                    };
                    self.schedule_owned(
                        Some(at),
                        Pending::ChordOn {
                            chord,
                            midi,
                            velocity,
                            voice,
                            record,
                        },
                        owner(chord),
                    )?;
                }
                Out::Off {
                    chord,
                    midi,
                    at,
                    record,
                } => self.schedule_owned(
                    Some(at),
                    Pending::ChordOff {
                        chord,
                        midi,
                        record,
                    },
                    owner(chord),
                )?,
                Out::End { chord } => self.end_chord(chord)?,
                // A chord took the key over: the key's own note goes, unless
                // a chord sounds its pitch now.
                Out::Lift { midi } => {
                    if self.chords.counts[usize::from(midi & 127)] == 0 {
                        self.bus_command(bus::Command::Off {
                            midi: f64::from(midi),
                            at: None,
                            owner: bus::Owner::Player,
                        })?;
                    }
                }
            }
        }
        self.publish_chord_face();
        // The bass hears every chord as it is played, let go or changed.
        self.bass_tick()
    }
    /// A chord's note starts (now, or when its planned moment is due).
    pub(super) fn chord_note_on(
        &mut self,
        chord: u32,
        midi: u8,
        velocity: f64,
        voice: Option<u32>,
        record: Option<f64>,
    ) -> Result<()> {
        self.prepare_live_audition(velocity)?;
        let count = &mut self.chords.counts[usize::from(midi & 127)];
        *count = count.saturating_add(1);
        self.chords.sounding.entry(chord).or_default().push(midi);
        self.chords.capture_at = record;
        let result = self.bus_command(bus::Command::On(bus::Note {
            midi: f64::from(midi),
            velocity,
            owner: bus::Owner::Player,
            x: None,
            y: None,
            voice,
        }));
        self.chords.capture_at = None;
        result?;
        // A pitch struck again replaces its last strike, as a key does: the
        // bus lets a held one go, and its tail (or one already letting go)
        // stops with the shared short fade as the new strike starts. Pattern
        // and Arp re-strike every step; stacked tails piled up past the
        // limiter (Piano Pattern measured -1.1 dBFS against -5.3 for the chord).
        let new = self.bus.voice_at(f64::from(midi), bus::Owner::Player);
        let previous = std::mem::replace(&mut self.chords.struck[usize::from(midi & 127)], new);
        if let Some(previous) = previous.filter(|p| Some(*p) != new) {
            if self.voices.get(previous).is_some_and(|v| !v.state().ended) {
                self.voice_command(previous, voice::Command::Stop)?;
            }
        }
        Ok(())
    }
    /// A chord's note ends (its step's length is up): the pitch is let go
    /// when no other chord sounds it.
    pub(super) fn chord_note_off(&mut self, chord: u32, midi: u8, record: Option<f64>) -> Result<()> {
        let Some(list) = self.chords.sounding.get_mut(&chord) else {
            return Ok(());
        };
        let Some(at) = list.iter().position(|m| *m == midi) else {
            return Ok(());
        };
        list.swap_remove(at);
        self.pitch_off(midi, record)
    }
    fn pitch_off(&mut self, midi: u8, record: Option<f64>) -> Result<()> {
        let count = &mut self.chords.counts[usize::from(midi & 127)];
        *count = count.saturating_sub(1);
        if *count > 0 {
            return Ok(());
        }
        self.chords.capture_at = record;
        let result = self.bus_command(bus::Command::Off {
            midi: f64::from(midi),
            at: None,
            owner: bus::Owner::Player,
        });
        self.chords.capture_at = None;
        result
    }
    /// A chord ends: its notes still to come are withdrawn (their voices
    /// built ahead stop unheard) and the ones sounding are let go now.
    fn end_chord(&mut self, chord: u32) -> Result<()> {
        let now = self.now();
        self.cancel_source(now, owner(chord))?;
        for midi in self.chords.sounding.remove(&chord).unwrap_or_default() {
            self.pitch_off(midi, None)?;
        }
        Ok(())
    }
    fn publish_chord_face(&mut self) {
        let face = self.chords.performer.face();
        if self.chords.published == Some(face) {
            return;
        }
        self.chords.published = Some(face);
        let frame = self.port.shared.frame.load(Ordering::Acquire);
        if let Some(visual) = self.visual.as_mut() {
            visual.publish(VisualEventKind::Chord(face), frame, self.wall);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Renderer, BLOCK};
    use note_core::chords::{Performance, Rate};

    fn step(renderer: &mut Renderer, host: &mut Host, seconds: f64, out: &mut Vec<f32>) {
        let end = host.now() + seconds;
        let mut buffer = [0.0f32; BLOCK * 2];
        while host.now() < end {
            renderer.output(&mut buffer, 2, false);
            out.extend_from_slice(&buffer);
            host.pump(host.now()).unwrap();
        }
    }
    fn starts(host: &Host) -> Vec<(f64, f64)> {
        host.commands
            .iter()
            .filter(|c| c["intent"]["kind"] == "start")
            .filter_map(|c| Some((c["intent"]["midi"].as_f64()?, c["intent"]["requestedTime"].as_f64()?)))
            .collect()
    }
    fn chords(performance: Performance) -> Settings {
        Settings {
            shown: true,
            performance,
            rate: Rate::Sixteenth,
            ..Settings::default()
        }
    }
    #[test]
    fn a_held_type_turns_a_key_into_its_chord_and_letting_go_ends_every_note() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let mut out = Vec::new();
        step(&mut renderer, &mut host, 0.05, &mut out);
        host.configure_chords(chords(Performance::Chord)).unwrap();
        host.chord_plate(Button::Min, true, false).unwrap();
        host.chord_plate(Button::Seven, true, false).unwrap();
        host.player_on(62, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.05, &mut out);
        let mut midis: Vec<f64> = starts(&host).iter().map(|s| s.0).collect();
        midis.sort_by(f64::total_cmp);
        assert_eq!(midis, [62.0, 65.0, 69.0, 72.0]);
        assert_eq!(host.turn_view().lit_notes.len(), 4);
        host.player_off(62).unwrap();
        step(&mut renderer, &mut host, 0.05, &mut out);
        assert!(host.turn_view().lit_notes.is_empty());
        // No type held (and the last one's grace over): the key plays its
        // own note, as always.
        host.chord_plate(Button::Min, false, false).unwrap();
        host.chord_plate(Button::Seven, false, false).unwrap();
        step(&mut renderer, &mut host, note_core::chords::TYPE_GRACE + 0.05, &mut out);
        let before = starts(&host).len();
        host.player_on(64, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.05, &mut out);
        assert_eq!(starts(&host).len(), before + 1);
        host.player_off(64).unwrap();
        host.stop("test-close").unwrap();
        step(&mut renderer, &mut host, crate::render::DRAIN_SECONDS, &mut out);
        assert!(host.drained());
    }
    fn lit(host: &mut Host) -> Vec<f64> {
        let mut lit = host.turn_view().lit_notes;
        lit.sort_by(f64::total_cmp);
        lit
    }
    #[test]
    fn a_chord_change_mid_gesture_strikes_once_and_a_late_type_takes_a_bare_key_over() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let mut out = Vec::new();
        step(&mut renderer, &mut host, 0.05, &mut out);
        host.configure_chords(chords(Performance::Chord)).unwrap();
        host.chord_plate(Button::Maj, true, false).unwrap();
        host.player_on(60, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.05, &mut out);
        assert_eq!(lit(&mut host), [60.0, 64.0, 67.0]);
        // Both fingers lift; the key lands first (it waits for its type) and
        // the type a moment later: one A sus, the waiting A major withdrawn.
        host.chord_plate(Button::Maj, false, false).unwrap();
        host.player_off(60).unwrap();
        step(&mut renderer, &mut host, 0.02, &mut out);
        host.player_on(69, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.01, &mut out);
        let typed = host.now();
        host.chord_plate(Button::Sus, true, false).unwrap();
        step(&mut renderer, &mut host, 0.1, &mut out);
        assert_eq!(lit(&mut host), [69.0, 74.0, 76.0]);
        // The waiting A major's voices, built ahead, stopped before they
        // began: never heard.
        let withdrawn: Vec<f64> = starts(&host).iter().filter(|s| s.0 == 73.0).map(|s| s.1).collect();
        assert!(withdrawn.iter().all(|t| *t > typed), "{withdrawn:?}");
        let unheard = host
            .commands
            .iter()
            .filter(|c| c["intent"]["kind"] == "envelope" && c["intent"]["endKind"] == "Stop")
            .filter(|c| c["intent"]["held"].as_f64() == Some(0.0))
            .filter(|c| c["intent"]["requestedTime"].as_f64().is_some_and(|t| t <= typed + 0.01))
            .count();
        assert!(unheard >= withdrawn.len() * 3, "{unheard} stopped unheard");
        host.player_off(69).unwrap();
        host.chord_plate(Button::Sus, false, false).unwrap();
        step(&mut renderer, &mut host, 0.05, &mut out);
        assert!(lit(&mut host).is_empty());
        // Type first while the old key is still down, the new key just
        // after: the held key's waiting re-strike (C sus) is withdrawn
        // unheard; A sus is the one strike.
        step(&mut renderer, &mut host, note_core::chords::TYPE_GRACE, &mut out);
        host.chord_plate(Button::Maj, true, false).unwrap();
        host.player_on(60, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.1, &mut out);
        assert_eq!(lit(&mut host), [60.0, 64.0, 67.0]);
        let typed = host.now();
        host.chord_plate(Button::Sus, true, false).unwrap();
        step(&mut renderer, &mut host, 0.01, &mut out);
        assert_eq!(lit(&mut host), [60.0, 64.0, 67.0], "the held chord sounds on while it waits");
        host.player_on(69, 0.8).unwrap();
        host.player_off(60).unwrap();
        host.chord_plate(Button::Maj, false, false).unwrap();
        step(&mut renderer, &mut host, 0.1, &mut out);
        assert_eq!(lit(&mut host), [69.0, 74.0, 76.0]);
        let withdrawn: Vec<f64> = starts(&host).iter().filter(|s| s.0 == 65.0 && s.1 > typed).map(|s| s.1).collect();
        let planned = typed + host.live_lead() + note_core::chords::SETTLE - 1e-3;
        assert!(withdrawn.iter().all(|t| *t >= planned), "C sus never struck: {withdrawn:?}");
        let unheard = host
            .commands
            .iter()
            .filter(|c| c["intent"]["kind"] == "envelope" && c["intent"]["endKind"] == "Stop")
            .filter(|c| c["intent"]["held"].as_f64() == Some(0.0))
            .filter(|c| c["intent"]["requestedTime"].as_f64().is_some_and(|t| t > typed))
            .count();
        assert!(unheard >= withdrawn.len() * 3, "{unheard} stopped unheard");
        host.player_off(69).unwrap();
        host.chord_plate(Button::Sus, false, false).unwrap();
        step(&mut renderer, &mut host, 0.05, &mut out);
        assert!(lit(&mut host).is_empty());
        // After the grace a key is its own note; a type just after turns it
        // into the chord, and letting the key go ends all of it.
        step(&mut renderer, &mut host, note_core::chords::TYPE_GRACE, &mut out);
        host.player_on(62, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.01, &mut out);
        assert_eq!(lit(&mut host), [62.0]);
        host.chord_plate(Button::Min, true, false).unwrap();
        step(&mut renderer, &mut host, 0.05, &mut out);
        assert_eq!(lit(&mut host), [62.0, 65.0, 69.0]);
        host.player_off(62).unwrap();
        step(&mut renderer, &mut host, 0.05, &mut out);
        assert!(lit(&mut host).is_empty());
        host.stop("test-close").unwrap();
        step(&mut renderer, &mut host, crate::render::DRAIN_SECONDS, &mut out);
        assert!(host.drained());
    }
    #[test]
    fn a_strum_is_built_ahead_to_the_millisecond_and_an_arp_stops_with_the_key() {
        let (mut renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let mut out = Vec::new();
        step(&mut renderer, &mut host, 0.05, &mut out);
        host.configure_chords(Settings { key_mode: true, ..chords(Performance::Strum) }).unwrap();
        host.player_on(60, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.2, &mut out);
        let s = starts(&host);
        assert_eq!(s.iter().map(|s| s.0).collect::<Vec<_>>(), [60.0, 64.0, 67.0]);
        // The later notes start exactly a strum's gap after the first.
        assert!((s[2].1 - s[1].1 - 0.025).abs() < 1e-6, "{s:?}");
        host.player_off(60).unwrap();
        step(&mut renderer, &mut host, 0.1, &mut out);
        assert!(host.turn_view().lit_notes.is_empty());
        host.configure_chords(Settings { key_mode: true, ..chords(Performance::Arp) }).unwrap();
        let before = starts(&host).len();
        host.player_on(60, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.5, &mut out);
        let arp = starts(&host)[before..].to_vec();
        // 100 bpm 1/16: 0.15 s a step; four in half a second, and the next
        // built ahead (the performer plans 0.12 s on).
        assert!((4..=5).contains(&arp.len()), "{arp:?}");
        assert!(arp.windows(2).all(|w| (w[1].1 - w[0].1 - 0.15).abs() < 1e-6), "{arp:?}");
        // Every arp step re-strikes a pitch still letting go (the strum's, then
        // its own C): each strike stops that tail with the short fade, never
        // stacks on it.
        let stops = host
            .commands
            .iter()
            .filter(|c| c["intent"]["kind"] == "envelope" && c["intent"]["endKind"] == "Stop")
            .filter(|c| c["intent"]["requestedTime"].as_f64().is_some_and(|t| t >= arp[0].1 - 0.05))
            .count();
        assert!(stops >= 4, "{stops} re-strikes stopped their tails");
        host.player_off(60).unwrap();
        let after = starts(&host).len();
        step(&mut renderer, &mut host, 0.5, &mut out);
        assert_eq!(starts(&host).len(), after, "nothing more after the key is let go");
        assert!(host.turn_view().lit_notes.is_empty());
        host.stop("test-close").unwrap();
        step(&mut renderer, &mut host, crate::render::DRAIN_SECONDS, &mut out);
        assert!(host.drained());
    }

    /// Listening equivalents (run by hand: `cargo test -p note-native-audio
    /// chords_render -- --ignored --nocapture`, CHORDS_RENDER_DIR=<dir> to
    /// keep the WAVs): Dm7 held on D3 for two seconds on Electric piano and
    /// Piano in every performance, through the live host and renderer into
    /// the capture; then a 5-note ninth at full velocity on every stock
    /// instrument for headroom. Peaks, RMS and the onsets' spacing printed.
    #[test]
    #[ignore]
    fn chords_render() {
        const RATE: u32 = 48000;
        let dir = std::env::var_os("CHORDS_RENDER_DIR").map(std::path::PathBuf::from);
        let db = |v: f64| 20.0 * v.max(1e-9).log10();
        let render = |id: &str, settings: Settings, plate: &[Button], velocity: f64, hold: f64| {
            let (mut renderer, port) = Renderer::new(RATE).unwrap();
            let mut host = Host::interactive(port, RATE, Some(hold + 3.0)).unwrap();
            let (sender, receiver) = std::sync::mpsc::sync_channel(100_000);
            host.attach_visual_events(sender).unwrap();
            host.set_loop_tempo(120.0).unwrap();
            host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
            let mut out = Vec::new();
            step(&mut renderer, &mut host, 0.1, &mut out);
            host.set_track_instrument(0, crate::control::Choice::Custom(id.into())).unwrap();
            host.loop_command(note_core::looper::Command::Arm(0.0)).unwrap();
            step(&mut renderer, &mut host, 0.4, &mut out);
            host.configure_chords(settings).unwrap();
            for b in plate {
                host.chord_plate(*b, true, false).unwrap();
            }
            let from = host.now();
            host.commands.clear();
            host.player_on(50, velocity).unwrap();
            // The most voices alive at once while held (re-strikes stacking show here).
            let mut most = 0;
            let until = host.now() + hold;
            while host.now() < until {
                step(&mut renderer, &mut host, 0.01, &mut out);
                most = most.max(host.voices.len());
            }
            host.player_off(50).unwrap();
            step(&mut renderer, &mut host, 2.0, &mut out);
            assert_eq!(host.port.shared.fault.load(std::sync::atomic::Ordering::Acquire), 0);
            let frames = host.capture.frames();
            let a = (from * f64::from(RATE)) as usize;
            let tail: Vec<[f32; 2]> = frames[a.min(frames.len())..].to_vec();
            let peak = tail.iter().map(|f| f[0].abs().max(f[1].abs()) as f64).fold(0.0, f64::max);
            let held = &tail[..((hold * f64::from(RATE)) as usize).min(tail.len())];
            let rms = (held.iter().map(|f| f64::from(f[0] * f[0] + f[1] * f[1]) * 0.5).sum::<f64>() / held.len().max(1) as f64).sqrt();
            // The voices as they started, on the audio clock (the visual lane's frames).
            let mut onsets: Vec<f64> = receiver
                .try_iter()
                .filter(|e| matches!(e.kind, VisualEventKind::VoiceOn { .. }))
                .map(|e| e.audio_frame as f64 / f64::from(RATE) - from)
                .filter(|t| *t >= -0.001)
                .collect();
            onsets.sort_by(f64::total_cmp);
            (peak, rms, onsets, tail, most)
        };
        let write = |name: &str, frames: &[[f32; 2]]| {
            let Some(dir) = &dir else { return };
            std::fs::create_dir_all(dir).unwrap();
            let mut bytes = Vec::new();
            let data = (frames.len() * 8) as u32;
            bytes.extend_from_slice(b"RIFF");
            bytes.extend_from_slice(&(36 + data).to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());
            bytes.extend_from_slice(&3u16.to_le_bytes());
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&RATE.to_le_bytes());
            bytes.extend_from_slice(&(RATE * 8).to_le_bytes());
            bytes.extend_from_slice(&8u16.to_le_bytes());
            bytes.extend_from_slice(&32u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&data.to_le_bytes());
            for f in frames {
                bytes.extend_from_slice(&f[0].to_le_bytes());
                bytes.extend_from_slice(&f[1].to_le_bytes());
            }
            std::fs::write(dir.join(format!("{name}.wav")), bytes).unwrap();
        };
        let performances = [
            ("chord", Performance::Chord, Rate::Sixteenth, 1),
            ("strum", Performance::Strum, Rate::Sixteenth, 1),
            ("slop", Performance::Slop, Rate::Sixteenth, 1),
            ("arp-16-2oct", Performance::Arp, Rate::Sixteenth, 2),
            ("pattern", Performance::Pattern, Rate::Sixteenth, 1),
            ("harp", Performance::Harp, Rate::Sixteenth, 1),
        ];
        println!("instrument            performance   peak dBFS  held RMS dBFS  notes  voices  first gaps (ms)");
        for id in ["note-electric-piano", "note-piano", "note-organ"] {
            for (name, performance, rate, range) in performances {
                let settings = Settings { shown: true, performance, rate, range, ..Settings::default() };
                let (peak, rms, onsets, tail, most) = render(id, settings, &[Button::Min, Button::Seven], 0.8, 2.0);
                let gaps: Vec<String> = onsets.windows(2).take(8).map(|w| format!("{:.1}", (w[1] - w[0]) * 1000.0)).collect();
                println!("{id:21} {name:13} {:9.1}  {:13.1}  {:5}  {:6}  {}", db(peak), db(rms), onsets.len(), most, gaps.join(" "));
                write(&format!("{id}-dm7-{name}"), &tail);
            }
        }
        if std::env::var_os("CHORDS_RENDER_QUICK").is_some() {
            return;
        }
        println!("\nheadroom: Dm9 (5 notes) at velocity 1.0, Chord, against one note at 1.0");
        for (id, _) in note_instrument::SUITE {
            let settings = Settings { shown: true, ..Settings::default() };
            let (peak, rms, onsets, tail, _) = render(id, settings.clone(), &[Button::Min, Button::Seven, Button::Nine], 1.0, 1.5);
            let (one, _, _, _, _) = render(id, settings, &[], 1.0, 1.5);
            println!("{id:21} notes {}  peak {:6.1} dBFS  one note {:6.1} dBFS  held RMS {:6.1}", onsets.len(), db(peak), db(one), db(rms));
            write(&format!("{id}-dm9-full"), &tail);
        }
    }
}
