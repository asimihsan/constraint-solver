// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

fn blocked_after_selection(selection: SelectionReport, allowance: [u64; 9]) -> Vector {
    Vector::try_from_components(PhaseWorkComponents {
        selection,
        realization: PhaseWork::decode_unavailable(
            RealizationUnits(allowance[1]),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
        repair_construction: PhaseWork::decode_unavailable(
            RepairUnits(allowance[2]),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
        backend: PhaseWork::decode_unavailable(
            BackendSearch {
                candidates: allowance[3],
                restarts: allowance[4],
            },
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
        materialization: PhaseWork::decode_unavailable(
            MaterializationWork {
                writes: allowance[5],
                changed_values: allowance[6],
            },
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
        evaluation: PhaseWork::decode_unavailable(
            EvaluationUnits(allowance[7]),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
        validation: PhaseWork::decode_unavailable(
            ValidationUnits(allowance[8]),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
    })
    .expect("suffix names its exact first blocker")
}

#[test]
fn executed_pass_retains_work_and_replays_as_a_distinct_stop() {
    let allowance = [3; 9];
    let vector = Vector::try_from_components(PhaseWorkComponents {
        selection: PhaseWork::decode_completed(SelectionUnits(3), SelectionUnits(1)),
        realization: PhaseWork::decode_passed(RealizationUnits(3), RealizationUnits(2)),
        repair_construction: PhaseWork::decode_unavailable(
            RepairUnits(3),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
        ),
        backend: PhaseWork::decode_unavailable(
            BackendSearch {
                candidates: 3,
                restarts: 3,
            },
            PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
        ),
        materialization: PhaseWork::decode_unavailable(
            MaterializationWork {
                writes: 3,
                changed_values: 3,
            },
            PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
        ),
        evaluation: PhaseWork::decode_unavailable(
            EvaluationUnits(3),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
        ),
        validation: PhaseWork::decode_unavailable(
            ValidationUnits(3),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
        ),
    })
    .expect("executed pass has one exact blocked suffix");

    assert_eq!(
        vector.first_stop(),
        Some((
            PhaseKind::Realization,
            constraint_solver_lns::work::PhaseStopClass::ExecutedPass
        ))
    );
    assert!(matches!(
        vector.realization().outcome(),
        PhaseWorkOutcome::Executed {
            used: RealizationUnits(2),
            disposition: ExecutionDisposition::Passed,
        }
    ));
    let mut replay = CheckedPhaseWorkReplay::new(&budget(allowance));
    replay
        .apply(&vector)
        .expect("executed pass charges its prefix");
    assert_eq!(replay.remaining().selection(), &SelectionUnits(2));
    assert_eq!(replay.remaining().realization(), &RealizationUnits(1));
    assert_eq!(replay.remaining().repair_construction(), &RepairUnits(3));
}

#[test]
fn executed_failure_retains_owned_operands_and_spent_work() {
    let allowance = [3; 9];
    let failure = TestFailure {
        operation: "select".into(),
        operand: vec![17, 23],
    };
    let vector = blocked_after_selection(
        PhaseWork::decode_failed(SelectionUnits(3), SelectionUnits(2), failure.clone()),
        allowance,
    );
    let PhaseWorkOutcome::Executed { used, disposition } = vector.selection().outcome() else {
        panic!("selection executed")
    };
    assert_eq!(used, &SelectionUnits(2));
    assert_eq!(disposition, &ExecutionDisposition::Failed(failure));
    let initial = budget(allowance);
    let mut replay = CheckedPhaseWorkReplay::new(&initial);
    replay
        .apply(&vector)
        .expect("executed failure still charges work");
    assert_eq!(replay.remaining().selection(), &SelectionUnits(1));
}

#[test]
fn replay_commits_valid_prefix_before_later_backend_error() {
    let vector = Vector::try_from_components(PhaseWorkComponents {
        selection: PhaseWork::decode_completed(SelectionUnits(3), SelectionUnits(1)),
        realization: PhaseWork::decode_completed(RealizationUnits(3), RealizationUnits(1)),
        repair_construction: PhaseWork::decode_completed(RepairUnits(3), RepairUnits(0)),
        backend: PhaseWork::decode_failed(
            BackendSearch {
                candidates: 3,
                restarts: 3,
            },
            BackendSearch {
                candidates: 4,
                restarts: 0,
            },
            TestFailure {
                operation: "backend".into(),
                operand: vec![31, 37],
            },
        ),
        materialization: PhaseWork::decode_unavailable(
            MaterializationWork {
                writes: 3,
                changed_values: 3,
            },
            PhaseUnavailableCause::BlockedBy(PhaseKind::Backend),
        ),
        evaluation: PhaseWork::decode_unavailable(
            EvaluationUnits(3),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Backend),
        ),
        validation: PhaseWork::decode_unavailable(
            ValidationUnits(3),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Backend),
        ),
    })
    .expect("backend failure has a valid blocked suffix");
    let initial = budget([3; 9]);
    let mut replay = CheckedPhaseWorkReplay::new(&initial);
    let error = replay
        .apply(&vector)
        .expect_err("backend work exceeds candidates");
    assert!(matches!(
        error,
        WorkAccountingError::Backend(PhaseAccountingError::InvalidUsed { .. })
    ));
    assert_eq!(replay.remaining().selection(), &SelectionUnits(2));
    assert_eq!(replay.remaining().realization(), &RealizationUnits(2));
    assert_eq!(replay.remaining().repair_construction(), &RepairUnits(3));
    assert_eq!(
        replay.remaining().backend(),
        &BackendSearch {
            candidates: 3,
            restarts: 3
        }
    );
}

#[test]
fn false_allowance_exhaustion_is_rejected_without_advancing_cursor() {
    let allowance = [3; 9];
    let vector = blocked_after_selection(
        PhaseWork::decode_unavailable(SelectionUnits(3), PhaseUnavailableCause::AllowanceExhausted),
        allowance,
    );
    let initial = budget(allowance);
    let mut replay = CheckedPhaseWorkReplay::new(&initial);
    let before = replay.remaining().clone();
    let error = replay
        .apply(&vector)
        .expect_err("nonzero allowance can start selection");
    assert_eq!(
        error,
        WorkAccountingError::Selection(PhaseAccountingError::FalseAllowanceExhaustion {
            remaining: SelectionUnits(3),
            reported: PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::AllowanceExhausted),
        })
    );
    assert_eq!(replay.remaining(), &before);
}

#[test]
fn blocked_exhausted_suffix_is_not_replayed_as_a_reached_phase() {
    let allowance = [3, 0, 3, 3, 3, 3, 3, 3, 3];
    let vector = blocked_after_selection(
        PhaseWork::decode_unavailable(
            SelectionUnits(3),
            PhaseUnavailableCause::PreconditionFailed(TestPrecondition {
                entity: "selection".into(),
                blockers: vec![8],
            }),
        ),
        allowance,
    );
    let initial = budget(allowance);
    let mut replay = CheckedPhaseWorkReplay::new(&initial);

    replay
        .apply(&vector)
        .expect("an unreachable exhausted suffix retains its allowance");

    assert_eq!(replay.remaining(), &initial.remaining());
}

#[test]
fn blocked_suffix_still_requires_exact_observed_allowances() {
    let initial = budget([3, 0, 3, 3, 3, 3, 3, 3, 3]);
    let vector = blocked_after_selection(
        PhaseWork::decode_unavailable(
            SelectionUnits(3),
            PhaseUnavailableCause::PreconditionFailed(TestPrecondition {
                entity: "selection".into(),
                blockers: vec![13],
            }),
        ),
        [3, 99, 3, 3, 3, 3, 3, 3, 3],
    );
    let mut replay = CheckedPhaseWorkReplay::new(&initial);

    let error = replay
        .apply(&vector)
        .expect_err("blocked suffix allowances remain exact observations");

    assert_eq!(
        error,
        WorkAccountingError::Realization(PhaseAccountingError::AllowanceMismatch {
            expected: RealizationUnits(0),
            reported: RealizationUnits(99),
        })
    );
    assert_eq!(replay.remaining(), &initial.remaining());
}

fn exhausted_budget(phase: PhaseKind) -> Budget {
    match phase {
        PhaseKind::Selection => budget([0, 3, 3, 3, 3, 3, 3, 3, 3]),
        PhaseKind::Realization => budget([3, 0, 3, 3, 3, 3, 3, 3, 3]),
        PhaseKind::RepairConstruction => budget([3, 3, 0, 3, 3, 3, 3, 3, 3]),
        PhaseKind::Backend => budget([3, 3, 3, 0, 0, 3, 3, 3, 3]),
        PhaseKind::Materialization => budget([3, 3, 3, 3, 3, 0, 0, 3, 3]),
        PhaseKind::Evaluation => budget([3, 3, 3, 3, 3, 3, 3, 0, 3]),
        PhaseKind::Validation => budget([3, 3, 3, 3, 3, 3, 3, 3, 0]),
    }
}

macro_rules! assert_exhausted_rejects_execution {
    ($phase:expr, $remaining:pat, $error:ident) => {{
        let mut replay = CheckedPhaseWorkReplay::new(&exhausted_budget($phase));
        let error = replay
            .apply(&exhausted_vector($phase, ExhaustionFixture::Executed))
            .expect_err("executed work at exhausted allowance must fail closed");
        match error {
            WorkAccountingError::$error(PhaseAccountingError::ExhaustedAllowanceHasOutcome {
                remaining,
                reported: PhaseWorkOutcome::Executed { .. },
            }) => assert!(matches!(remaining, $remaining)),
            other => panic!("unexpected exhaustion error: {other:?}"),
        }
    }};
}

#[test]
#[expect(
    clippy::cognitive_complexity,
    reason = "one law intentionally enumerates all seven heterogeneous phase shapes"
)]
fn exhausted_allowance_rejects_executed_receipts_for_every_phase_shape() {
    assert_exhausted_rejects_execution!(PhaseKind::Selection, SelectionUnits(0), Selection);
    assert_exhausted_rejects_execution!(PhaseKind::Realization, RealizationUnits(0), Realization);
    assert_exhausted_rejects_execution!(
        PhaseKind::RepairConstruction,
        RepairUnits(0),
        RepairConstruction
    );
    assert_exhausted_rejects_execution!(
        PhaseKind::Backend,
        BackendSearch {
            candidates: 0,
            restarts: 0
        },
        Backend
    );
    assert_exhausted_rejects_execution!(
        PhaseKind::Materialization,
        MaterializationWork {
            writes: 0,
            changed_values: 0
        },
        Materialization
    );
    assert_exhausted_rejects_execution!(PhaseKind::Evaluation, EvaluationUnits(0), Evaluation);
    assert_exhausted_rejects_execution!(PhaseKind::Validation, ValidationUnits(0), Validation);
}

#[test]
fn exact_exhaustion_is_accepted_for_every_phase_shape() {
    for phase in PhaseKind::ALL {
        let mut replay = CheckedPhaseWorkReplay::new(&exhausted_budget(phase));
        replay
            .apply(&exhausted_vector(phase, ExhaustionFixture::Exact))
            .expect("the exact exhausted outcome must retain the exhausted allowance");
    }
}
