//! Native adapter regression tests for the shared Rhodes voice controller.
use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Renderer, BLOCK};
    fn fixture() -> (Renderer, Host) {
        let (r, p) = Renderer::new(48000).unwrap();
        let mut h = Host::interactive(p, 48000, None).unwrap();
        h.select_instrument(Instrument::Rhodes).unwrap();
        (r, h)
    }
    fn step(r: &mut Renderer, h: &mut Host, blocks: usize) {
        for _ in 0..blocks {
            r.output(&mut [0.0; BLOCK * 2], 2, false);
            h.pump(h.now()).unwrap();
        }
    }
    #[test]
    fn ending_a_voice_cancels_its_own_cleanup_timers() {
        let (mut renderer, mut host) = fixture();
        let ep = "note-electric-piano";
        host.put_instrument(ep, note_instrument::suite(ep).unwrap()).unwrap();
        host.set_track_instrument(0, Choice::Custom(ep.into())).unwrap();
        step(&mut renderer, &mut host, 4);
        let voice = |h: &mut Host, key| {
            h.build_voice_for(key, 0.7, h.now(), bus::Owner::Player)
                .unwrap()
        };
        let first = voice(&mut host, 60.0);
        let second = voice(&mut host, 64.0);
        host.voice_command(first, voice::Command::Release { at: None })
            .unwrap();
        host.voice_command(second, voice::Command::Release { at: None })
            .unwrap();
        host.voice_command(first, voice::Command::Stop).unwrap();
        let tick = host
            .timers
            .interval(0.0, 60.0, TimerKind::Tick(60.0))
            .unwrap();
        assert_eq!(host.timers.len(), 4);
        // The renderer may finish a voice before its release or stop timer fires.
        host.voice_command(first, voice::Command::Clean).unwrap();
        assert_eq!(
            host.timers.len(),
            2,
            "the second voice and the song timer still run"
        );
        assert!(host.voices.get(second).is_some());
        assert_eq!(
            host.voices.active_leases(),
            2,
            "renderer receipts still own both slots"
        );
        assert!(host.timers.cancel(tick));
        host.stop("window-close").unwrap();
        step(&mut renderer, &mut host, 24);
        assert!(
            host.timers.is_empty(),
            "the short stop timer retired its release fallback"
        );
        assert!(host.drained_but_tails(), "{}", host.cleanup());
        assert_eq!(host.voices.counts().forced, 0);
    }

    #[test]
    fn rhodes_release_bend_level_and_stop_use_five_sources_and_actual_output_value() {
        let (mut r, mut h) = fixture();
        let id = h
            .build_voice_for(60.0, 0.7, 0.012, bus::Owner::Player)
            .unwrap();
        step(&mut r, &mut h, 30);
        h.voice_command(id, voice::Command::Release { at: None })
            .unwrap();
        step(&mut r, &mut h, 10);
        h.voice_command(id, voice::Command::PitchBend(1.5)).unwrap();
        h.voice_command(id, voice::Command::Volume(0.42)).unwrap();
        step(&mut r, &mut h, 1);
        let token = h.voices.get(id).unwrap().token();
        let value = h.port.shared.rhodes_output_value(token).unwrap();
        assert!(value > 0.0001 && value < 1.0);
        h.voice_command(id, voice::Command::Stop).unwrap();
        let sent = h.sent;
        h.voice_command(id, voice::Command::Stop).unwrap();
        assert_eq!(h.sent, sent);
        step(&mut r, &mut h, 180);
        let commands = h
            .commands
            .iter()
            .filter(|row| row["slot"] == token.slot && row["generation"] == token.generation)
            .collect::<Vec<_>>();
        let detunes = commands
            .iter()
            .filter(|row| row["intent"]["kind"] == "detune")
            .map(|row| row["intent"]["mode"].as_u64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(detunes, [0, 1, 2, 3]);
        let envelopes = commands
            .iter()
            .filter(|row| row["intent"]["kind"] == "exponential-envelope")
            .collect::<Vec<_>>();
        assert_eq!(envelopes.len(), 2);
        assert_eq!(envelopes[1]["intent"]["held"], f64::from(value));
        assert!((envelopes[1]["intent"]["duration"].as_f64().unwrap() - 0.006).abs() < 1e-12);
        assert!(commands.iter().any(|row| row["intent"]["kind"] == "volume"));
        assert!(!commands
            .iter()
            .any(|row| row["intent"]["kind"] == "envelope"));
        assert_eq!(
            commands
                .iter()
                .filter(|row| row["intent"]["kind"] == "clean-mode")
                .count(),
            5
        );
        assert_eq!(h.voices.counts().logical_ended, 1);
        assert!(h.voices.is_empty());
        assert!(h.timers.is_empty());
        assert_eq!(h.voices.active_leases(), 0);
    }
    #[test]
    fn logical_timers_can_finish_while_rendering_is_suspended_without_reusing_the_lease() {
        let (mut r, mut h) = fixture();
        let id = h
            .build_voice_for(60.0, 0.7, 0.1, bus::Owner::Player)
            .unwrap();
        h.voice_command(id, voice::Command::Release { at: None })
            .unwrap();
        h.voice_command(id, voice::Command::Stop).unwrap();
        h.pump(0.05).unwrap();
        assert!(h.voices.is_empty());
        assert_eq!(h.voices.counts().logical_ended, 1);
        assert_eq!(h.voices.active_leases(), 1);
        h.pump(1.0).unwrap();
        assert!(h.timers.is_empty());
        assert_eq!(h.voices.counts().logical_ended, 1);
        r.output(&mut [0.0; BLOCK * 2], 2, false);
        h.collect().unwrap();
        assert_eq!(h.voices.active_leases(), 0);
    }
    #[test]
    fn published_values_and_old_effects_cannot_address_a_reused_generation() {
        let (mut r, mut h) = fixture();
        let first = h
            .build_voice_for(60.0, 0.7, 0.012, bus::Owner::Player)
            .unwrap();
        let old = h.voices.get(first).unwrap().token();
        step(&mut r, &mut h, 5);
        h.voice_command(first, voice::Command::Clean).unwrap();
        step(&mut r, &mut h, 1);
        let next = h
            .build_voice_for(64.0, 0.7, h.now() + 0.012, bus::Owner::Player)
            .unwrap();
        let new = h.voices.get(next).unwrap().token();
        assert_eq!(old.slot, new.slot);
        assert_ne!(old.generation, new.generation);
        assert!(h.port.shared.rhodes_output_value(new).is_none());
        step(&mut r, &mut h, 10);
        assert!(h.port.shared.rhodes_output_value(old).is_none());
        assert_eq!(h.port.shared.rhodes_output_value(new), Some(1.0));
        h.port
            .commands
            .push(Message {
                token: old,
                control: super::super::Control::Render(RenderCommand::ExponentialEnvelope {
                    at: h.now(),
                    held: 0.0001,
                    duration: 0.0,
                }),
            })
            .unwrap();
        step(&mut r, &mut h, 1);
        assert_eq!(h.port.shared.rhodes_output_value(new), Some(1.0));
        assert!(h.commands.iter().any(|row| row["slot"] == old.slot
            && row["generation"] == old.generation
            && row["status"] == "Stale"));
        h.voice_command(next, voice::Command::Clean).unwrap();
        step(&mut r, &mut h, 1);
        assert_eq!(h.voices.active_leases(), 0);
    }
}
