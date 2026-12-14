use note_dsp::click::ClickParams;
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
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if WATCH.try_with(Cell::get).unwrap_or(false) {
            let _ = ALLOC.try_with(|count| count.set(count.get() + 1));
        }
        System.realloc(pointer, layout, size)
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        if WATCH.try_with(Cell::get).unwrap_or(false) {
            let _ = FREE.try_with(|count| count.set(count.get() + 1));
        }
        System.dealloc(pointer, layout)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
fn start() -> Command {
    Command {
        sequence: 1,
        token: VoiceToken {
            slot: 1,
            generation: 1,
        },
        call_frame: 0,
        operation: Operation::StartAtFirstPull(ClickParams {
            at: 0.0,
            accent: true,
        }),
    }
}
fn marker(epoch: u64, frame: u64, maximum_gap_frames: u64) -> ObservedSuspension {
    ObservedSuspension {
        epoch,
        frame,
        maximum_gap_frames,
    }
}
fn active() -> Route<1, 8, 16> {
    let mut route = Route::new(48_000.0, 0).unwrap();
    route.submit(start()).unwrap();
    assert_eq!(
        route.process(0, &mut [0.0; 128], &mut [0.0; 128]),
        RenderStatus::Running
    );
    while route.pop_report().is_some() {}
    route
}
#[test]
fn matching_observed_gap_preserves_ownership_and_reports_exact_clock() {
    let mut route = active();
    route.observe_suspension(marker(1, 384, 256)).unwrap();
    assert_eq!(route.reserved_reports(), 2);
    let mut left = [0.0; 128];
    let mut right = left;
    assert_eq!(
        route.process(384, &mut left, &mut right),
        RenderStatus::Running
    );
    assert_eq!(
        route.pop_report(),
        Some(Report::Resumed {
            epoch: 1,
            expected_frame: 128,
            applied_frame: 384
        })
    );
    assert_eq!(left, right);
    assert!(left.iter().any(|value| *value != 0.0));
    assert_eq!(
        (route.occupied(), route.retained(), route.reserved_reports()),
        (1, 1, 1)
    );
}
#[test]
fn zero_gap_observation_does_not_change_pcm_or_claim_missing_pulls() {
    let mut observed = active();
    let mut ordinary = active();
    observed.observe_suspension(marker(3, 128, 256)).unwrap();
    let mut left = [0.0; 128];
    let mut right = left;
    let mut expected = left;
    observed.process(128, &mut left, &mut right);
    ordinary.process(128, &mut expected, &mut right);
    assert_eq!(left, expected);
    assert_eq!(
        observed.pop_report(),
        Some(Report::Resumed {
            epoch: 3,
            expected_frame: 128,
            applied_frame: 128
        })
    );
    assert_eq!(observed.reserved_reports(), ordinary.reserved_reports());
}
#[test]
fn unexplained_backward_oversized_and_mismatched_gaps_fail_closed() {
    for (notice, frame) in [
        (None, 256),
        (None, 0),
        (Some(marker(1, 512, 256)), 512),
        (Some(marker(1, 384, 256)), 256),
    ] {
        let mut route = active();
        if let Some(notice) = notice {
            route.observe_suspension(notice).unwrap();
        }
        let mut left = [1.0; 128];
        let mut right = left;
        assert_eq!(
            route.process(frame, &mut left, &mut right),
            RenderStatus::Faulted(Fault::Clock {
                expected: 128,
                actual: frame
            })
        );
        assert_eq!(left, [0.0; 128]);
        assert_eq!(right, left);
        assert_eq!((route.occupied(), route.retained()), (1, 1));
        assert_eq!(
            route.observe_suspension(marker(2, 512, 512)),
            Err(SuspensionError::Faulted)
        );
        route.dispose_control();
        assert_eq!(
            (route.occupied(), route.retained(), route.reserved_reports()),
            (0, 0, 0)
        );
    }
}
#[test]
fn observation_replacement_uses_one_credit_and_epochs_never_wrap() {
    let mut route = active();
    route.observe_suspension(marker(1, 384, 256)).unwrap();
    route.observe_suspension(marker(2, 384, 256)).unwrap();
    assert_eq!(route.reserved_reports(), 2);
    assert_eq!(
        route.observe_suspension(marker(1, 384, 256)),
        Err(SuspensionError::Epoch)
    );
    assert_eq!(
        route.observe_suspension(marker(3, 256, 256)),
        Err(SuspensionError::Frame)
    );
    assert_eq!(
        route.observe_suspension(marker(3, 385, 256)),
        Err(SuspensionError::Frame)
    );
    for bound in [0, 129, 16_512] {
        assert_eq!(
            route.observe_suspension(marker(3, 384, bound)),
            Err(SuspensionError::Budget)
        );
    }
    assert_eq!(
        route.process(384, &mut [0.0; 128], &mut [0.0; 128]),
        RenderStatus::Running
    );
    assert_eq!(
        route.pop_report(),
        Some(Report::Resumed {
            epoch: 2,
            expected_frame: 128,
            applied_frame: 384
        })
    );
    route
        .observe_suspension(marker(u64::MAX, 512, 256))
        .unwrap();
    assert_eq!(
        route.observe_suspension(marker(0, 512, 256)),
        Err(SuspensionError::Epoch)
    );
    assert_eq!(
        route.observe_suspension(marker(1, 512, 256)),
        Err(SuspensionError::Epoch)
    );
}
#[test]
fn consumed_marker_cannot_authorize_a_second_gap() {
    let mut route = active();
    route.observe_suspension(marker(1, 128, 256)).unwrap();
    assert_eq!(
        route.process(128, &mut [0.0; 128], &mut [0.0; 128]),
        RenderStatus::Running
    );
    assert!(matches!(
        route.pop_report(),
        Some(Report::Resumed { epoch: 1, .. })
    ));
    assert_eq!(
        route.process(384, &mut [0.0; 128], &mut [0.0; 128]),
        RenderStatus::Faulted(Fault::Clock {
            expected: 256,
            actual: 384
        })
    );
    assert_eq!(route.occupied(), 1);
}
#[test]
fn report_capacity_refusal_preserves_epoch_and_lifetime_credit() {
    let mut route = Route::<1, 2, 3>::new(48_000.0, 0).unwrap();
    route.submit(start()).unwrap();
    assert_eq!(
        route.observe_suspension(marker(1, 0, 256)),
        Err(SuspensionError::ReportCapacity)
    );
    assert_eq!(route.reserved_reports(), 3);
    assert_eq!(
        route.process(0, &mut [0.0; 128], &mut [0.0; 128]),
        RenderStatus::Running
    );
    while route.pop_report().is_some() {}
    route.observe_suspension(marker(1, 128, 256)).unwrap();
    assert_eq!(route.reserved_reports(), 2);
    route.process(128, &mut [0.0; 128], &mut [0.0; 128]);
    assert_eq!(
        route.pop_report(),
        Some(Report::Resumed {
            epoch: 1,
            expected_frame: 128,
            applied_frame: 128
        })
    );
    assert_eq!((route.occupied(), route.reserved_reports()), (1, 1));
}
#[test]
fn cancellation_during_suspension_retires_once_at_the_actual_pull() {
    let mut route = active();
    route.observe_suspension(marker(1, 384, 256)).unwrap();
    route
        .submit(Command {
            sequence: 2,
            call_frame: 384,
            operation: Operation::Cancel,
            ..start()
        })
        .unwrap();
    let mut left = [1.0; 128];
    let mut right = left;
    assert_eq!(
        route.process(384, &mut left, &mut right),
        RenderStatus::Running
    );
    assert_eq!(left, [0.0; 128]);
    assert_eq!(right, left);
    let mut retired = 0;
    while let Some(report) = route.pop_report() {
        if let Report::Retired { frame, reason, .. } = report {
            assert_eq!(frame, 384);
            assert_eq!(reason, Retirement::Cancelled);
            retired += 1;
        }
    }
    assert_eq!(retired, 1);
    assert_eq!((route.occupied(), route.reserved_reports()), (0, 0));
}
#[test]
fn a_source_stop_inside_the_gap_finishes_without_emitting_or_losing_credit() {
    let mut route = Route::<1, 4, 8>::new(48_000.0, 0).unwrap();
    route.submit(start()).unwrap();
    route.process(0, &mut [0.0; 2816], &mut [0.0; 2816]);
    while route.pop_report().is_some() {}
    route.observe_suspension(marker(1, 3072, 256)).unwrap();
    let mut left = [1.0; 128];
    let mut right = left;
    assert_eq!(
        route.process(3072, &mut left, &mut right),
        RenderStatus::Running
    );
    assert_eq!(left, [0.0; 128]);
    assert!(matches!(route.pop_report(), Some(Report::Resumed { .. })));
    assert_eq!(
        route.pop_report(),
        Some(Report::Retired {
            token: VoiceToken {
                slot: 1,
                generation: 1
            },
            frame: 3072,
            reason: Retirement::Ended
        })
    );
    assert_eq!((route.occupied(), route.reserved_reports()), (0, 0));
}
#[test]
fn observe_resume_render_and_retirement_do_not_allocate_or_free() {
    let mut route = Route::<1, 4, 16>::new(48_000.0, 0).unwrap();
    let mut left = [0.0; 128];
    let mut right = left;
    ALLOC.with(|count| count.set(0));
    FREE.with(|count| count.set(0));
    WATCH.with(|watch| watch.set(true));
    let submitted = route.submit(start());
    let first = route.process(0, &mut left, &mut right);
    let observed = route.observe_suspension(marker(1, 384, 256));
    let resumed = route.process(384, &mut left, &mut right);
    while route.frame() < 3072 {
        let frame = route.frame();
        route.process(frame, &mut left, &mut right);
    }
    while route.pop_report().is_some() {}
    WATCH.with(|watch| watch.set(false));
    assert_eq!(submitted, Ok(()));
    assert_eq!(observed, Ok(()));
    assert_eq!(first, RenderStatus::Running);
    assert_eq!(resumed, RenderStatus::Running);
    assert_eq!((ALLOC.with(Cell::get), FREE.with(Cell::get)), (0, 0));
    assert_eq!((route.occupied(), route.reserved_reports()), (0, 0));
}
