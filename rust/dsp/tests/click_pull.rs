use note_dsp::click::{ClickParams, Error};
use note_dsp::click_route::{
    Command, Operation, Rejection, RenderStatus, Report, Retirement, Route,
};
use note_dsp::live_timing::VoiceToken;

fn command(operation: Operation, call_frame: u64) -> Command {
    Command {
        sequence: 1,
        token: VoiceToken {
            slot: 1,
            generation: 1,
        },
        call_frame,
        operation,
    }
}

#[test]
fn original_source_first_pull_is_distinct_from_missed_strict_delivery() {
    let params = ClickParams {
        at: 4497.25 / 48000.0,
        accent: true,
    };
    for original in [false, true] {
        let mut route = Route::<1, 4, 8>::new(48000.0, 4480).unwrap();
        route
            .submit(command(
                if original {
                    Operation::StartAtFirstPull(params)
                } else {
                    Operation::Start(params)
                },
                4480,
            ))
            .unwrap();
        let mut left = [0.0; 128];
        let mut right = left;
        assert_eq!(
            route.process(4864, &mut left, &mut right),
            RenderStatus::Running
        );
        assert_eq!(left, right);
        assert_eq!(route.pop_report(), Some(Report::Started { frame: 4864 }));
        if original {
            assert!(left.iter().any(|sample| *sample != 0.0));
            assert!(matches!(
                route.pop_report(),
                Some(Report::Applied { frame: 4864, .. })
            ));
            assert_eq!(route.occupied(), 1);
        } else {
            assert_eq!(left, [0.0; 128]);
            assert!(matches!(
                route.pop_report(),
                Some(Report::Rejected {
                    error: Rejection::Dsp(Error::MissedRenderDeadline),
                    ..
                })
            ));
            assert!(matches!(
                route.pop_report(),
                Some(Report::Retired {
                    reason: Retirement::StartRejected,
                    ..
                })
            ));
            assert_eq!(route.occupied(), 0);
        }
    }
}

#[test]
fn original_source_cancelled_before_first_pull_never_sounds_or_leaks() {
    let mut route = Route::<1, 4, 8>::new(48000.0, 4480).unwrap();
    route
        .submit(command(
            Operation::StartAtFirstPull(ClickParams {
                at: 4497.25 / 48000.0,
                accent: true,
            }),
            4480,
        ))
        .unwrap();
    route
        .submit(Command {
            sequence: 2,
            operation: Operation::Cancel,
            ..command(Operation::Cancel, 4480)
        })
        .unwrap();
    let mut left = [1.0; 128];
    let mut right = left;
    assert_eq!(
        route.process(4864, &mut left, &mut right),
        RenderStatus::Running
    );
    assert_eq!(left, [0.0; 128]);
    assert_eq!(right, left);
    assert_eq!(route.occupied(), 0);
    let mut retired = 0;
    while let Some(report) = route.pop_report() {
        if matches!(
            report,
            Report::Retired {
                reason: Retirement::Cancelled,
                ..
            }
        ) {
            retired += 1;
        }
    }
    assert_eq!(retired, 1);
    assert_eq!(route.reserved_reports(), 0);
}

#[test]
fn original_source_operation_does_not_accept_a_future_call_clock() {
    let mut route = Route::<1, 4, 8>::new(48000.0, 0).unwrap();
    route
        .submit(command(
            Operation::StartAtFirstPull(ClickParams {
                at: 0.1,
                accent: true,
            }),
            512,
        ))
        .unwrap();
    assert_eq!(
        route.process(256, &mut [0.0; 128], &mut [0.0; 128]),
        RenderStatus::Running
    );
    route.pop_report();
    assert!(matches!(
        route.pop_report(),
        Some(Report::Rejected {
            error: Rejection::Dsp(Error::FutureCallFrame),
            ..
        })
    ));
    assert!(matches!(
        route.pop_report(),
        Some(Report::Retired {
            reason: Retirement::StartRejected,
            ..
        })
    ));
    assert_eq!(route.occupied(), 0);
}
