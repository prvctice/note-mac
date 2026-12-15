//! Dedicated monitor-only click lane. Prepared queues and the shared DSP route
//! have one callback owner; reports return ownership to the ordinary thread.
use super::*;
use note_core::music_settings::DEFAULT_METRONOME_VOLUME;
use note_dsp::click_route::{self, Command, IngressError, Operation, Report, Route};

pub const CLICK_VOICES: usize = 64;
const QUEUED: usize = 256;
const REPORTS: usize = 1024;
#[derive(Clone, Copy, Debug)]
pub enum ClickAck {
    Report(Report),
    Refused {
        command: Command,
        error: IngressError,
    },
}
pub struct ClickPort {
    pub commands: Producer<Command>,
    pub reports: Consumer<ClickAck>,
    volume: Arc<AtomicU32>,
}
impl ClickPort {
    /// The current monitor percentage applies to both queued and active ticks.
    /// This scalar is independent of command order and cannot fill the queue.
    pub fn set_volume(&self, percent: u8) {
        if percent <= 100 {
            self.volume.store(u32::from(percent), Ordering::Relaxed);
        }
    }
    pub fn volume(&self) -> u8 {
        self.volume.load(Ordering::Relaxed) as u8
    }
}
pub(super) struct ClickRenderer {
    route: Box<Route<CLICK_VOICES, QUEUED, REPORTS>>,
    commands: Consumer<Command>,
    reports: Producer<ClickAck>,
    volume: Arc<AtomicU32>,
    gain: f32,
    max_step: f32,
    sounding: bool,
}
impl ClickRenderer {
    pub(super) fn observe_suspension(
        &mut self,
        marker: click_route::ObservedSuspension,
    ) -> Result<(), click_route::SuspensionError> {
        // Its first process already anchors an unpulled route to the actual
        // callback frame. No live click history or resume-report credit exists.
        if self.route.start_frame().is_none() {
            return Ok(());
        }
        self.route.observe_suspension(marker)
    }
    pub(super) fn new(rate: u32, frame: u64) -> Result<(Self, ClickPort), String> {
        let (commands, incoming) = RingBuffer::new(QUEUED);
        let (reports, outgoing) = RingBuffer::new(REPORTS);
        let volume = Arc::new(AtomicU32::new(u32::from(DEFAULT_METRONOME_VOLUME)));
        Ok((
            Self {
                volume: Arc::clone(&volume),
                gain: f32::from(DEFAULT_METRONOME_VOLUME) / 100.0,
                max_step: 1.0 / (0.005 * rate as f32),
                sounding: false,
                route: Box::new(
                    Route::new(rate as f64, frame).map_err(|e| format!("Click route: {e:?}"))?,
                ),
                commands: incoming,
                reports,
            },
            ClickPort {
                commands,
                reports: outgoing,
                volume,
            },
        ))
    }
    fn apply_volume(&mut self, left: &mut [f32], right: &mut [f32]) {
        // Change immediately between clicks so even the first attack honors
        // mute. During a tick, slew by at most full scale in five milliseconds.
        let target = self.volume.load(Ordering::Relaxed) as f32 / 100.0;
        if !self.sounding {
            self.gain = target;
        }
        self.sounding =
            left.last().is_some_and(|s| *s != 0.0) || right.last().is_some_and(|s| *s != 0.0);
        if self.gain == target {
            if target != 1.0 {
                for sample in left.iter_mut().chain(right.iter_mut()) {
                    *sample *= target;
                }
            }
            return;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.gain += (target - self.gain).clamp(-self.max_step, self.max_step);
            *l *= self.gain;
            *r *= self.gain;
        }
    }
    pub(super) fn process(
        &mut self,
        shared: &Shared,
        frame: u64,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        for _ in 0..QUEUED {
            // Preserve the next command until its refusal could be reported.
            if self.reports.slots() == 0 {
                shared.fail(Fault::Click);
                return;
            }
            let Ok(command) = self.commands.pop() else {
                break;
            };
            if let Err(error) = self.route.submit(command) {
                let _ = self.reports.push(ClickAck::Refused { command, error });
                // A completed source can race a later cancel; its retirement
                // report is authoritative. Other refusal is a terminal fault.
                if !(command.operation == Operation::Cancel && error == IngressError::StaleToken) {
                    shared.fail(Fault::Click);
                }
            }
        }
        if self.route.process(frame, left, right) != click_route::RenderStatus::Running {
            shared.fail(Fault::Click);
        }
        self.apply_volume(left, right);
        while self.route.pending_reports() != 0 {
            if self.reports.slots() == 0 {
                shared.fail(Fault::Click);
                break;
            }
            let report = self.route.pop_report().unwrap();
            match report {
                // A click that reached the renderer after its frame (the
                // host's control thread was held up) is skipped and counted
                // with the late notes: one missing tick, not the end of the
                // music. The route has already retired it.
                Report::Rejected {
                    error: click_route::Rejection::Dsp(note_dsp::click::Error::MissedRenderDeadline),
                    ..
                } => {
                    shared.late_starts.fetch_add(1, Ordering::Relaxed);
                }
                Report::Rejected { .. } => shared.fail(Fault::Click),
                _ => {}
            }
            let _ = self.reports.push(ClickAck::Report(report));
        }
        shared
            .click_active
            .store(self.route.retained() as u32, Ordering::Release);
    }
}
impl Drop for ClickRenderer {
    fn drop(&mut self) {
        // Renderer destruction happens only after pulls stop, on the device
        // owner. Fault cleanup remains explicit in Host::after_device_drop.
        self.route.dispose_control();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_dsp::click::ClickParams;
    #[test]
    fn queued_beats_and_accents_use_the_current_gain_from_the_first_sample() {
        let render = |accent, percent: Option<u8>| {
            let (mut click, mut port) = ClickRenderer::new(48000, 0).unwrap();
            let shared = Shared::default();
            port.commands
                .push(Command {
                    sequence: 1,
                    token: VoiceToken {
                        slot: 1,
                        generation: 1,
                    },
                    call_frame: 0,
                    operation: Operation::Start(ClickParams { at: 0.006, accent }),
                })
                .unwrap();
            let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
            click.process(&shared, 0, &mut left, &mut right);
            assert!(left.iter().all(|s| *s == 0.0));
            if let Some(percent) = percent {
                port.set_volume(percent);
            }
            click.process(&shared, BLOCK as u64, &mut left, &mut right);
            assert_eq!(shared.fault(), None);
            assert_eq!(left, right);
            left
        };
        for accent in [false, true] {
            let full = render(accent, Some(100));
            assert!(full.iter().any(|s| s.abs() > 1.0));
            assert_eq!(render(accent, None), full.map(|s| s * 0.25));
            assert_eq!(render(accent, Some(0)), [0.0; BLOCK]);
            assert_eq!(render(accent, Some(255)), render(accent, None));
        }
    }
    #[test]
    fn changing_gain_during_a_click_slews_to_exact_silence() {
        let (mut click, port) = ClickRenderer::new(48000, 0).unwrap();
        port.set_volume(100);
        let (mut left, mut right) = ([1.0; BLOCK], [1.0; BLOCK]);
        click.apply_volume(&mut left, &mut right);
        assert_eq!(left, [1.0; BLOCK]);
        port.set_volume(0);
        click.apply_volume(&mut left, &mut right);
        assert_eq!(left, right);
        assert!(left[0] > 0.99 && left[0] < 1.0);
        assert!(left.windows(2).all(|w| w[0] >= w[1] && w[0] - w[1] < 0.005));
        assert_eq!(left[BLOCK - 1], 0.0);
    }
    #[test]
    fn a_missed_click_is_skipped_counted_and_reports_its_original_deadline() {
        let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let mut output = [0.0f32; BLOCK * 2];
        renderer.output(&mut output, 2, true);
        port.capture.pop().unwrap();
        let command = Command {
            sequence: 1,
            token: VoiceToken {
                slot: 1,
                generation: 1,
            },
            call_frame: 0,
            operation: Operation::Start(ClickParams {
                at: 0.001,
                accent: true,
            }),
        };
        port.click.commands.push(command).unwrap();
        renderer.output(&mut output, 2, true);
        assert!(output.iter().all(|s| *s == 0.0));
        // Skipped and counted; the engine goes on (it used to fault).
        assert_eq!(port.shared.fault(), None);
        assert_eq!(port.shared.late_starts.load(Ordering::Acquire), 1);
        let mut rejected = false;
        let mut retired = false;
        while let Ok(ack) = port.click.reports.pop() {
            match ack {
                ClickAck::Report(Report::Rejected {
                    command: actual,
                    error: click_route::Rejection::Dsp(note_dsp::click::Error::MissedRenderDeadline),
                    ..
                }) => {
                    assert_eq!(actual, command);
                    rejected = true;
                }
                ClickAck::Report(Report::Retired { token, .. }) => {
                    assert_eq!(token, command.token);
                    retired = true;
                }
                _ => {}
            }
        }
        assert!(rejected && retired);
        assert!(port.capture.pop().is_ok(), "the chunk rendered");
    }
    #[test]
    fn click_mix_leaves_instrument_capture_bit_exact() {
        let (mut a, mut plain) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let (mut b, mut clicked) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        for port in [&mut plain, &mut clicked] {
            port.commands
                .push(Message {
                    token: VoiceToken {
                        slot: 1,
                        generation: 1,
                    },
                    control: Control::Start {
                        params: GlassParams {
                            start_time: 0.012,
                            ..GlassParams::default()
                        },
                        destination: 0,
                    },
                })
                .unwrap();
        }
        clicked
            .click
            .commands
            .push(Command {
                sequence: 1,
                token: VoiceToken {
                    slot: 1,
                    generation: 1,
                },
                call_frame: 0,
                operation: Operation::Start(ClickParams {
                    at: 0.012,
                    accent: true,
                }),
            })
            .unwrap();
        let mut different = false;
        for _ in 0..32 {
            let mut ao = [0.0f32; BLOCK * 2];
            let mut bo = [0.0f32; BLOCK * 2];
            a.output(&mut ao, 2, true);
            b.output(&mut bo, 2, true);
            different |= ao != bo;
            let ap = plain.capture.pop().unwrap();
            let bp = clicked.capture.pop().unwrap();
            assert_eq!(ap.frame, bp.frame);
            assert_eq!(ap.left, bp.left);
            assert_eq!(ap.right, bp.right);
        }
        assert!(different);
    }
}
