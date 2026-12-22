//! Native effects for shared Organ controls, destination shape and key ownership.
use super::*;
use crate::render::{OrganControl, TRACKS};
use note_core::mixer::{Channel, Shape};
use note_dsp::organ::Options;

impl Host {
    pub fn set_organ(&mut self, settings: OrganSettings) -> Result<()> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        if !settings.valid() {
            return Err("Invalid Organ settings.".into());
        }
        if self.organ == settings {
            return Ok(());
        }
        // The Organ definition's cabinet says what each setting name means.
        let organ = note_audio_render::instruments()?;
        let speed =
            (self.organ.rotary != settings.rotary).then(|| organ.organ_speed(&settings.rotary));
        let chorus =
            (self.organ.chorus != settings.chorus).then(|| organ.organ_chorus(&settings.chorus));
        if speed.is_some() || chorus.is_some() {
            self.port
                .commands
                .organ(OrganControl {
                    speed,
                    chorus,
                    requested_at: self.now(),
                })
                .map_err(|_| "Control queue full; Organ settings were not changed.".to_owned())?;
            self.sent += 1;
        }
        self.organ = settings;
        self.settings_changed()
    }
    /// The note-start Organ data: the registration (the Organ definition's
    /// variation for the setting name) and the ledger's first-key decision.
    pub(super) fn organ_options(&self, percussion: bool) -> Result<Options> {
        Ok(Options {
            registration: note_audio_render::instruments()?
                .organ_registration(&self.organ.registration),
            percussion,
        })
    }
    pub(super) fn voice_destination(&self, owner: bus::Owner) -> usize {
        let (kind, track) = match owner {
            // Drums play past the track strips (drum_host.rs): the
            // non-track destination, through their kit's own bus.
            // So does the chords' bass while no track is set to it (bass_host.rs).
            bus::Owner::Drums | bus::Owner::Bass => return TRACKS as usize,
            bus::Owner::Demo => ("demo", None),
            // Recall uses the non-track output, so a mono preview cannot
            // steal a key or write live controls onto the armed instrument.
            bus::Owner::Loop(None) if self.recall.preview.is_some() => return TRACKS as usize,
            bus::Owner::Loop(None) => ("player", None),
            bus::Owner::Loop(Some(track)) => ("loop", Some(track.into())),
            bus::Owner::Player => ("player", None),
        };
        let armed = self
            .looping
            .as_ref()
            .and_then(|s| s.snapshot.as_ref())
            .map(|s| s.state.armed as f64);
        match Shape::new(TRACKS).channel_for(kind, track, armed) {
            Channel::Track(track) => track as usize,
            Channel::Backing => TRACKS as usize,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Renderer, BLOCK};
    use note_dsp::organ_cabinet::Speed;
    fn fixture() -> (Renderer, Host) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        (renderer, Host::interactive(port, 48000, None).unwrap())
    }
    fn drain(renderer: &mut Renderer, host: &mut Host) {
        host.stop("organ-test-close-held").unwrap();
        let mut output = [0.0; BLOCK * 2];
        for _ in 0..(crate::render::DRAIN_SECONDS * 48000.0 / BLOCK as f64).ceil() as usize {
            renderer.output(&mut output, 2, false);
            host.pump(host.now()).unwrap();
        }
        assert!(host.drained());
        assert_eq!(host.organ_keys.retained(), 0);
        assert_eq!(
            host.voices.counts().logical_ended,
            host.voices.counts().render_retired
        );
    }
    #[test]
    fn percussion_follows_shared_track_destinations_and_scheduled_key_releases() {
        let (mut renderer, mut host) = fixture();
        host.select_instrument(Instrument::Organ).unwrap();
        host.set_track_instrument(1, Instrument::Organ).unwrap();
        let player = host
            .build_voice_for(60.0, 0.7, 0.012, bus::Owner::Player)
            .unwrap();
        let overlapping = host
            .build_voice_for(64.0, 0.7, 0.012, bus::Owner::Loop(Some(0)))
            .unwrap();
        host.build_voice_for(67.0, 0.7, 0.012, bus::Owner::Loop(Some(1)))
            .unwrap();
        host.build_voice_for(72.0, 0.7, 0.012, bus::Owner::Demo)
            .unwrap();
        host.voice_command(player, voice::Command::Release { at: Some(0.020) })
            .unwrap();
        host.voice_command(overlapping, voice::Command::Release { at: Some(0.030) })
            .unwrap();
        host.build_voice_for(65.0, 0.7, 0.040, bus::Owner::Loop(Some(0)))
            .unwrap();
        let mut output = [0.0; BLOCK * 2];
        renderer.output(&mut output, 2, false);
        host.collect().unwrap();
        let starts = host
            .commands
            .iter()
            .filter(|row| row["intent"]["kind"] == "start")
            .map(|row| {
                (
                    row["intent"]["destination"].as_u64().unwrap(),
                    row["intent"]["percussion"].as_bool().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            starts,
            [(0, true), (0, false), (1, true), (TRACKS as u64, true), (0, true)]
        );
        drain(&mut renderer, &mut host);
    }
    #[test]
    fn organ_targets_share_voice_queue_order_and_registration_is_captured_at_start() {
        let (mut renderer, mut host) = fixture();
        host.select_instrument(Instrument::Organ).unwrap();
        let initial = host.settings_revision();
        let settings = OrganSettings {
            registration: "jazz".into(),
            chorus: "wide".into(),
            rotary: "fast".into(),
        };
        host.set_organ(settings.clone()).unwrap();
        host.set_organ(settings.clone()).unwrap();
        assert_eq!(host.settings_revision(), initial + 1);
        host.build_voice_for(60.0, 0.7, 0.012, bus::Owner::Player)
            .unwrap();
        host.set_organ(OrganSettings {
            registration: "gospel".into(),
            chorus: "off".into(),
            ..settings.clone()
        })
        .unwrap();
        host.build_voice_for(64.0, 0.7, 0.012, bus::Owner::Player)
            .unwrap();
        let mut output = [0.0; BLOCK * 2];
        renderer.output(&mut output, 2, false);
        host.collect().unwrap();
        let rows = host
            .commands
            .iter()
            .filter(|row| row["intent"]["kind"] != "mixer-control")
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0]["intent"]["kind"], "organ-control");
        assert_eq!(rows[0]["intent"]["speed"], 1);
        assert_eq!(rows[0]["intent"]["chorus"], 2);
        assert!(rows[0].get("slot").is_none());
        assert_eq!(rows[1]["intent"]["registration"], 1);
        assert_eq!(rows[2]["intent"]["chorus"], 0);
        assert!(rows[2]["intent"]["speed"].is_null());
        assert_eq!(rows[3]["intent"]["registration"], 2);
        assert_eq!(rows[3]["intent"]["percussion"], false);
        assert!(rows.iter().all(|r| r["status"] == "Ok"));
        drain(&mut renderer, &mut host);
    }
    #[test]
    fn rejected_controls_and_full_queue_leave_settings_and_key_reservations_intact() {
        let (_renderer, mut host) = fixture();
        host.select_instrument(Instrument::Organ).unwrap();
        let initial = host.music_settings();
        let revision = host.settings_revision();
        assert!(host
            .set_organ(OrganSettings {
                chorus: "unknown".into(),
                ..Default::default()
            })
            .is_err());
        let packet = OrganControl {
            speed: Some(Speed::Slow),
            chorus: None,
            requested_at: 0.0,
        };
        while host.port.commands.organ(packet).is_ok() {}
        assert!(host
            .set_organ(OrganSettings {
                rotary: "fast".into(),
                ..Default::default()
            })
            .is_err());
        assert_eq!(host.music_settings(), initial);
        assert_eq!(host.settings_revision(), revision);
        assert!(host
            .build_voice_for(60.0, 0.7, 0.012, bus::Owner::Player)
            .is_err());
        assert_eq!(host.organ_keys.retained(), 0);
        assert_eq!(host.voices.active_leases(), 0);
        assert!(host.voices.is_empty());
    }
}
