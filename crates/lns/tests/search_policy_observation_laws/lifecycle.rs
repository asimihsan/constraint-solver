// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Independent lifecycle-shape and pause/resume observation laws.

use super::*;

#[test]
fn generated_grant_partitions_preserve_observation_exactly() {
    proptest::proptest!(|(grants in proptest::collection::vec(1_u8..=4, 1..=8))| {
        let (uninterrupted_engine, uninterrupted_log) =
            engine(StepDownOperator, 8, 8, StoppingRule::none(), 100);
        let uninterrupted = uninterrupted_engine.run_to_terminal();

        let (partitioned_engine, partitioned_log) =
            engine(StepDownOperator, 8, 8, StoppingRule::none(), 100);
        let mut pending = Some(partitioned_engine);
        let mut report = None;
        for installment in &grants {
            let current = pending.take().expect("the generated run is still live");
            match current.advance(IterationGrant::iterations(
                std::num::NonZeroU64::new(u64::from(*installment)).expect("generated grant"),
            )) {
                Advance::Terminal(done) => {
                    report = Some(done);
                    break;
                }
                Advance::Paused(paused) => pending = Some(paused),
            }
        }
        let final_report = report.unwrap_or_else(|| {
            pending
                .expect("the generated run remains resumable")
                .run_to_terminal()
        });
        assert_observation(&uninterrupted, &uninterrupted_log, 8);
        assert_observation(&final_report, &partitioned_log, 8);
        assert_eq!(
            uninterrupted.recorder().events(),
            final_report.recorder().events(),
            "pausing must not alter the lifecycle event stream"
        );
        assert_eq!(
            &*uninterrupted_log.borrow(),
            &*partitioned_log.borrow(),
            "pausing must not alter composite observation"
        );
    });
}

#[test]
fn one_observe_call_dispatches_destroy_then_portfolio_once() {
    let (engine, _) = engine(StepDownOperator, 2, 1, StoppingRule::none(), 10);
    let start = engine
        .recorder()
        .events()
        .first()
        .expect("engine construction records the start event");
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut policy = SearchPolicyState::new(
        TrackingPolicy {
            role: Role::Destroy,
            log: Rc::clone(&log),
        },
        TrackingPolicy {
            role: Role::Portfolio,
            log: Rc::clone(&log),
        },
    );

    policy.observe(start);

    assert_eq!(
        &*log.borrow(),
        &expanded_shape(&[EventKind::Start]),
        "one composite observe call dispatches each child exactly once"
    );
}
