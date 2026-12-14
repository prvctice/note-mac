//! Dedicated monitor-only click lane. Prepared queues and the shared DSP route
//! have one callback owner; reports return ownership to the ordinary thread.
use super::*;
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
}
pub(super) struct ClickRenderer {
    route: Box<Route<CLICK_VOICES, QUEUED, REPORTS>>,
    commands: Consumer<Command>,
    reports: Producer<ClickAck>,
}
impl ClickRenderer {
    pub(super) fn new(rate: u32) -> Result<(Self, ClickPort), String> {
        let (commands, incoming) = RingBuffer::new(QUEUED);
        let (reports, outgoing) = RingBuffer::new(REPORTS);
        Ok((
            Self {
                route: Box::new(
                    Route::new(rate as f64, 0).map_err(|e| format!("Click route: {e:?}"))?,
                ),
                commands: incoming,
                reports,
            },
            ClickPort {
                commands,
                reports: outgoing,
            },
        ))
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
                shared.fail(7);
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
                    shared.fail(7);
                }
            }
        }
        if self.route.process(frame, left, right) != click_route::RenderStatus::Running {
            shared.fail(7);
        }
        while self.route.pending_reports() != 0 {
            if self.reports.slots() == 0 {
                shared.fail(7);
                break;
            }
            let report = self.route.pop_report().unwrap();
            if matches!(report, Report::Rejected { .. }) {
                shared.fail(7);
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
