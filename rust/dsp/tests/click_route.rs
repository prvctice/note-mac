//! Staged controller proof; root exports click_route and activates this file.
use note_dsp::click::{ClickEngine, ClickId, ClickParams};
use note_dsp::click_route::*;
use note_dsp::live_timing::VoiceToken;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
struct Counter;
thread_local! {
    static WATCH: Cell<bool> = const { Cell::new(false) };
    static ALLOC: Cell<usize> = const { Cell::new(0) };
    static FREE: Cell<usize> = const { Cell::new(0) };
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if WATCH.try_with(Cell::get).unwrap_or(false) {
            let _ = ALLOC.try_with(|count| count.set(count.get() + 1));
        }
        System.alloc(layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if WATCH.try_with(Cell::get).unwrap_or(false) {
            let _ = ALLOC.try_with(|count| count.set(count.get() + 1));
        }
        System.realloc(ptr, layout, size)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if WATCH.try_with(Cell::get).unwrap_or(false) {
            let _ = FREE.try_with(|count| count.set(count.get() + 1));
        }
        System.dealloc(ptr, layout)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
fn start(sequence: u64, slot: u32, generation: u32, call_frame: u64, at: f64) -> Command {
    Command {
        sequence,
        token: VoiceToken { slot, generation },
        call_frame,
        operation: Operation::Start(ClickParams { at, accent: true }),
    }
}
fn cancel(sequence: u64, slot: u32, generation: u32, call_frame: u64) -> Command {
    Command {
        sequence,
        token: VoiceToken { slot, generation },
        call_frame,
        operation: Operation::Cancel,
    }
}
fn drain<const V: usize, const C: usize, const R: usize>(
    route: &mut Route<V, C, R>,
) -> Vec<Report> {
    let mut reports = Vec::new();
    while let Some(report) = route.pop_report() {
        reports.push(report);
    }
    reports
}
#[test]
fn delayed_delivery_preserves_direct_pcm_and_actual_clock() {
    for rate in [44100.0, 48000.0] {
        for (call, delivery, at) in [
            (0, 128, 0.010013),
            (0, 2048, 2048.25 / rate),
            (512, 512, 600.2 / rate),
            (1664, 1664, 0.0),
            (4096, 4224, 0.0),
        ] {
            let mut direct = ClickEngine::<1>::at_frame(rate, call).unwrap();
            direct
                .start(ClickId(1), ClickParams { at, accent: true })
                .unwrap();
            let mut before = vec![0.0; (delivery - call) as usize];
            let mut right = before.clone();
            direct.process(&mut before, &mut right).unwrap();
            assert!(before.iter().all(|v| *v == 0.0));
            let mut route = Route::<1, 8, 16>::new(rate, call).unwrap();
            route.submit(start(1, 1, 1, call, at)).unwrap();
            let mut expected = [0.0; 8192];
            let mut expected_right = expected;
            direct.process(&mut expected, &mut expected_right).unwrap();
            let mut actual = [0.0; 8192];
            let mut actual_right = actual;
            assert_eq!(
                route.process(delivery, &mut actual, &mut actual_right),
                RenderStatus::Running
            );
            assert_eq!(actual, expected);
            assert_eq!(actual_right, expected_right);
            assert_eq!(route.start_frame(), Some(delivery));
            assert_eq!(route.occupied(), 0);
            let reports = drain(&mut route);
            assert!(matches!(reports[0],Report::Started{frame}if frame==delivery));
            assert!(
                matches!(reports[1],Report::Applied{command,frame}if command.call_frame==call&&frame==delivery)
            );
            assert_eq!(route.reserved_reports(), 0);
        }
    }
}
#[test]
fn report_saturation_refuses_ingress_without_losing_retirement() {
    let mut route = Route::<1, 8, 5>::new(48000.0, 0).unwrap();
    route.submit(start(1, 1, 1, 0, 0.1)).unwrap();
    route.submit(cancel(2, 1, 1, 0)).unwrap();
    route.submit(cancel(3, 1, 1, 0)).unwrap();
    assert_eq!(
        route.submit(cancel(4, 1, 1, 0)),
        Err(IngressError::ReportCapacity)
    );
    assert_eq!(
        (route.queued(), route.occupied(), route.reserved_reports()),
        (3, 1, 5)
    );
    assert_eq!(
        route.process(0, &mut [0.0; 128], &mut [0.0; 128]),
        RenderStatus::Running
    );
    assert_eq!(
        (
            route.pending_reports(),
            route.reserved_reports(),
            route.occupied(),
            route.retained()
        ),
        (5, 0, 0, 0)
    );
    assert_eq!(
        route.submit(start(5, 1, 2, 128, 0.2)),
        Err(IngressError::ReportCapacity)
    );
    let reports = drain(&mut route);
    assert!(matches!(
        reports[3],
        Report::Retired {
            reason: Retirement::Cancelled,
            ..
        }
    ));
    assert!(matches!(
        reports[4],
        Report::Rejected {
            error: Rejection::StaleToken,
            ..
        }
    ));
    route.submit(start(6, 1, 2, 128, 0.2)).unwrap();
    assert_eq!(route.queued(), 1);
    assert_eq!(route.occupied(), 1);
    route.dispose_control();
    assert_eq!(route.reserved_reports(), 0);
}
#[test]
fn natural_end_has_reserved_report_even_when_polling_stops() {
    let mut route = Route::<1, 8, 3>::new(48000.0, 0).unwrap();
    route.submit(start(1, 1, 1, 0, 0.0)).unwrap();
    assert_eq!(
        route.process(0, &mut [0.0; 128], &mut [0.0; 128]),
        RenderStatus::Running
    );
    assert_eq!((route.pending_reports(), route.reserved_reports()), (2, 1));
    assert_eq!(
        route.submit(cancel(2, 1, 1, 128)),
        Err(IngressError::ReportCapacity)
    );
    assert_eq!(
        route.process(128, &mut [0.0; 4096], &mut [0.0; 4096]),
        RenderStatus::Running
    );
    assert_eq!(
        (
            route.pending_reports(),
            route.reserved_reports(),
            route.occupied(),
            route.retained()
        ),
        (3, 0, 0, 0)
    );
    assert!(matches!(
        drain(&mut route)[2],
        Report::Retired {
            reason: Retirement::Ended,
            frame: 2880,
            ..
        }
    ));
}
#[test]
fn quiet_releases_pending_credits_and_preserves_exactly_once_reports() {
    let mut route = Route::<2, 8, 8>::new(48000.0, 4096).unwrap();
    route.submit(start(1, 1, 1, 4096, 1.0)).unwrap();
    route.submit(start(2, 2, 1, 4096, 1.0)).unwrap();
    route.submit(cancel(3, 1, 1, 4096)).unwrap();
    route.submit(cancel(4, 1, 1, 4096)).unwrap();
    route.quiet_control().unwrap();
    route.quiet_control().unwrap();
    assert_eq!(
        (
            route.queued(),
            route.occupied(),
            route.retained(),
            route.pending_reports(),
            route.reserved_reports()
        ),
        (0, 0, 0, 2, 1)
    );
    assert_eq!(
        drain(&mut route)
            .iter()
            .filter(|r| matches!(
                r,
                Report::Retired {
                    reason: Retirement::Quiet,
                    ..
                }
            ))
            .count(),
        2
    );
    assert_eq!(
        route.process(4096, &mut [0.0; 128], &mut [0.0; 128]),
        RenderStatus::Running
    );
    assert_eq!(route.reserved_reports(), 0);
    assert_eq!(drain(&mut route).len(), 1);
    route.dispose_control();
    route.dispose_control();
    assert!(route.disposed());
}
#[test]
fn clock_fault_retains_resources_until_explicit_control_disposal() {
    let mut route = Route::<2, 8, 16>::new(48000.0, 0).unwrap();
    route.submit(start(1, 1, 1, 0, 0.01)).unwrap();
    route.process(0, &mut [0.0; 128], &mut [0.0; 128]);
    route.submit(start(2, 2, 1, 128, 0.2)).unwrap();
    let mut left = [1.0; 128];
    let mut right = left;
    assert_eq!(
        route.process(384, &mut left, &mut right),
        RenderStatus::Faulted(Fault::Clock {
            expected: 128,
            actual: 384
        })
    );
    assert_eq!(left, [0.0; 128]);
    assert_eq!(right, left);
    assert_eq!(
        (
            route.frame(),
            route.occupied(),
            route.queued(),
            route.retained()
        ),
        (128, 2, 1, 1)
    );
    assert_eq!(
        route.submit(cancel(3, 1, 1, 384)),
        Err(IngressError::Faulted)
    );
    route.dispose_control();
    assert_eq!(
        (
            route.occupied(),
            route.queued(),
            route.retained(),
            route.pending_reports(),
            route.reserved_reports()
        ),
        (0, 0, 0, 0, 0)
    );
    assert_eq!(
        route.process(384, &mut left, &mut right),
        RenderStatus::Disposed
    );
}
#[test]
fn invalid_generation_and_late_delivery_do_not_retime_or_replace() {
    let mut route = Route::<1, 4, 16>::new(48000.0, 512).unwrap();
    route.submit(start(1, 1, 1, 0, 0.0)).unwrap();
    assert_eq!(
        route.submit(start(2, 1, 2, 512, 1.0)),
        Err(IngressError::StaleOrOccupied)
    );
    route.process(512, &mut [0.0; 128], &mut [0.0; 128]);
    assert_eq!(route.late_starts(), 1);
    assert_eq!(route.occupied(), 0);
    let reports = drain(&mut route);
    assert!(matches!(
        reports[1],
        Report::Rejected {
            error: Rejection::Dsp(note_dsp::click::Error::MissedRenderDeadline),
            ..
        }
    ));
    assert!(matches!(
        reports[2],
        Report::Retired {
            reason: Retirement::StartRejected,
            ..
        }
    ));
    assert_eq!(
        route.submit(start(3, 1, 1, 640, 1.0)),
        Err(IngressError::StaleOrOccupied)
    );
    route.submit(start(4, 1, 2, 640, 1.0)).unwrap();
    assert_eq!(
        route.submit(cancel(5, 1, 1, 640)),
        Err(IngressError::StaleToken)
    );
    assert_eq!(route.occupied(), 1);
    route.dispose_control();
}
#[test]
fn callback_ingress_render_cancel_reuse_and_fault_allocate_and_free_nothing() {
    let mut route = Route::<4, 32, 64>::new(48000.0, 0).unwrap();
    let mut sequence = 0;
    let mut left = [0.0; 128];
    let mut right = left;
    WATCH.with(|watch| watch.set(true));
    for generation in 1..=1000 {
        let frame = route.frame();
        for slot in 1..=4 {
            sequence += 1;
            route
                .submit(start(
                    sequence,
                    slot,
                    generation,
                    frame,
                    (frame + 256) as f64 / 48000.0,
                ))
                .unwrap();
        }
        for _ in 0..4 {
            for slot in 1..=4 {
                sequence += 1;
                route
                    .submit(cancel(sequence, slot, generation, frame))
                    .unwrap();
            }
        }
        assert_eq!(
            route.process(frame, &mut left, &mut right),
            RenderStatus::Running
        );
        let mut retired = 0;
        while let Some(report) = route.pop_report() {
            if matches!(report, Report::Retired { .. }) {
                retired += 1;
            }
        }
        assert_eq!(retired, 4);
        assert_eq!(
            (route.occupied(), route.queued(), route.reserved_reports()),
            (0, 0, 0)
        );
    }
    let frame = route.frame();
    sequence += 1;
    route
        .submit(start(
            sequence,
            1,
            1001,
            frame,
            (frame + 256) as f64 / 48000.0,
        ))
        .unwrap();
    route.process(frame, &mut left, &mut right);
    assert!(matches!(
        route.process(frame + 256, &mut left, &mut right),
        RenderStatus::Faulted(_)
    ));
    WATCH.with(|watch| watch.set(false));
    assert_eq!(ALLOC.with(Cell::get), 0);
    assert_eq!(FREE.with(Cell::get), 0);
    assert_eq!(
        route.occupied(),
        1,
        "fault retained native ownership without destructor work"
    );
    route.dispose_control();
}
