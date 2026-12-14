//! The note editor's audition: a note pressed or dragged on the timeline
//! sounds through its own track's instrument (as GarageBand plays a note you
//! move), never through the live player. One note at a time, owned as the
//! track's playback (`Owner::Loop(Some(track))`): the looper captures only the
//! player's notes, so an audition is never recorded. While a pass runs (count
//! in, waiting, recording, overdubbing) nothing auditions, and a pass that
//! begins ends the one sounding (`refresh_loop`). `release_player` (the release
//! lane: blur, close, a full queue) ends it too, so it can never be stranded.
use super::{Host, Result};
use note_core::{note_bus as bus, pitch};

/// The note sounding for the editor: its track and pitch (the bus key).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Audition {
    track: u32,
    midi: u8,
}

/// The looper's velocity source for its own notes: an audition is heard as
/// the track plays the note back.
const LOOP_SOURCE: u32 = 7;

impl Host {
    /// Sound `midi` at `velocity` (0–1, the note's own) through `track`'s
    /// instrument, ending the note auditioned before. Refused quietly while a
    /// pass runs or the host has stopped.
    pub fn audition_on(&mut self, track: usize, midi: u8, velocity: f64) -> Result<()> {
        if track >= note_core::config::TRACK_COUNT
            || midi > 127
            || !velocity.is_finite()
            || !(0.0..=1.0).contains(&velocity)
        {
            return Err("Invalid audition note.".into());
        }
        self.audition_off()?;
        if self.stopped() || self.loop_in_pass() {
            return Ok(());
        }
        self.prepare_live_audition(velocity)?;
        let owner = bus::Owner::Loop(Some(track as u32));
        self.audition = Some(Audition {
            track: track as u32,
            midi,
        });
        self.bus_command(bus::Command::On(bus::Note {
            midi: f64::from(midi),
            velocity: pitch::note_velocity(LOOP_SOURCE, velocity),
            owner,
            x: None,
            y: None,
            voice: None,
        }))
    }
    /// End the auditioned note, if any (idempotent).
    pub fn audition_off(&mut self) -> Result<()> {
        let Some(Audition { track, midi }) = self.audition.take() else {
            return Ok(());
        };
        self.bus_command(bus::Command::Off {
            midi: f64::from(midi),
            at: None,
            owner: bus::Owner::Loop(Some(track)),
        })
    }
    /// The note auditioned now, as (track, midi).
    pub fn auditioning(&self) -> Option<(usize, u8)> {
        self.audition.map(|a| (a.track as usize, a.midi))
    }
}

#[cfg(test)]
mod tests {
    use crate::control::Host;
    use crate::render::Renderer;
    use note_core::looper::Command;
    use note_core::note_bus as bus;

    fn fixture() -> (Renderer, Host) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.set_loop_tempo(120.0).unwrap();
        (renderer, host)
    }
    fn sounding(host: &Host, midi: f64, track: u32) -> bool {
        host.bus
            .voice_at(midi, bus::Owner::Loop(Some(track)))
            .is_some()
    }

    #[test]
    fn an_audition_sounds_on_its_track_and_ends_when_released() {
        let (_renderer, mut host) = fixture();
        host.audition_on(1, 64, 0.8).unwrap();
        assert!(sounding(&host, 64.0, 1), "the track's own owner plays it");
        assert!(host.bus.voice_at(64.0, bus::Owner::Player).is_none());
        assert_eq!(host.auditioning(), Some((1, 64)));
        host.audition_off().unwrap();
        assert!(!sounding(&host, 64.0, 1));
        assert_eq!(host.auditioning(), None);
        host.audition_off().unwrap(); // idempotent
    }
    #[test]
    fn a_new_pitch_replaces_the_old_one() {
        let (_renderer, mut host) = fixture();
        host.audition_on(0, 60, 0.7).unwrap();
        host.audition_on(0, 62, 0.7).unwrap();
        assert!(!sounding(&host, 60.0, 0), "the previous pitch stops");
        assert!(sounding(&host, 62.0, 0));
        assert_eq!(host.auditioning(), Some((0, 62)));
        host.audition_off().unwrap();
    }
    #[test]
    fn the_release_lane_ends_an_audition() {
        let (_renderer, mut host) = fixture();
        host.audition_on(0, 67, 0.5).unwrap();
        host.release_player().unwrap();
        assert!(!sounding(&host, 67.0, 0));
        assert_eq!(host.auditioning(), None);
    }
    #[test]
    fn nothing_auditions_during_a_pass_and_a_pass_ends_an_audition() {
        let (_renderer, mut host) = fixture();
        host.audition_on(0, 60, 0.7).unwrap();
        assert!(sounding(&host, 60.0, 0));
        host.loop_command(Command::Record).unwrap();
        assert!(host.loop_in_pass());
        assert!(!sounding(&host, 60.0, 0), "a pass that begins ends it");
        assert_eq!(host.auditioning(), None);
        host.audition_on(0, 62, 0.7).unwrap();
        assert!(!sounding(&host, 62.0, 0), "refused while the pass runs");
        assert_eq!(host.auditioning(), None);
        host.loop_command(Command::Stop(String::new())).unwrap();
        assert!(host.snapshot().looper.unwrap().pass.is_empty());
    }
    #[test]
    fn an_audition_is_never_captured_into_a_take() {
        let (_renderer, mut host) = fixture();
        host.audition_on(0, 60, 0.7).unwrap();
        host.audition_off().unwrap();
        host.loop_command(Command::Record).unwrap();
        host.audition_on(0, 64, 0.7).unwrap();
        host.audition_off().unwrap();
        let view = host.snapshot().looper.unwrap();
        assert!(view.pass.is_empty(), "no audition reaches the pass");
        host.loop_command(Command::Stop(String::new())).unwrap();
        assert_eq!(host.snapshot().looper.unwrap().notes.len(), 0);
    }
    #[test]
    fn invalid_notes_are_refused() {
        let (_renderer, mut host) = fixture();
        assert!(host.audition_on(99, 60, 0.5).is_err());
        assert!(host.audition_on(0, 128, 0.5).is_err());
        assert!(host.audition_on(0, 60, f64::NAN).is_err());
        assert!(host.audition_on(0, 60, 1.5).is_err());
        assert_eq!(host.auditioning(), None);
    }
}
