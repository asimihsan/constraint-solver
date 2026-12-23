// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn lns_records_backend_status_without_accepting_candidate() {
    for (backend, expected_status, expected_stop) in [
        // An operator the backend cannot encode disqualifies that visit only;
        // the run then ends for the ordinary reason (no accepted move), like
        // a timeout or an infeasible core.
        (
            ScriptedRepair::Unsupported,
            LnsBuiltRepairStatus::Unsupported {
                reason: "scripted unsupported".to_owned(),
            },
            StopReason::NoAcceptedMove,
        ),
        (
            ScriptedRepair::Timeout,
            LnsBuiltRepairStatus::Timeout,
            StopReason::NoAcceptedMove,
        ),
        (
            ScriptedRepair::Infeasible,
            LnsBuiltRepairStatus::Infeasible {
                core: vec![ViolationKey::from("scripted-core")],
            },
            StopReason::NoAcceptedMove,
        ),
    ] {
        let mut problem = ToyLnsProblem::new(2);
        let mut selector = SingleNeighborhoodSelector { emitted: false };
        let report = run_lns(
            &mut problem,
            &mut selector,
            &RepairBackendBatchAdapter::new(&backend),
            LnsOptions::synthetic(11, 1),
        )
        .expect("LNS run should succeed");

        assert_eq!(problem.focus, 2);
        assert_eq!(report.accepted_count, 0);
        assert_eq!(report.stop_reason, expected_stop);
        assert_eq!(
            report.iterations[0].repair_status.built_outcome(),
            Some(&expected_status)
        );
        assert!(report.iterations[0].repair_status.scope().is_some());
        assert_eq!(report.iterations[0].post_apply_score, None);
    }
}

/// Conformance law: one unsupported operator must not consume the run.
///
/// Forward-checking an illegal move out of the move set is Cazenave et al.
/// 2025's prescription; aborting the whole search instead spends the entire
/// remaining budget on the first backend rejection. This is the law that would
/// have caught a real defect: an operator whose objective overflowed the
/// backend's i32 encoding terminated every run at iteration 2 of 8, which
/// presented as "the search is too weak" for months.
#[test]
fn an_unsupported_operator_leaves_the_remaining_budget_to_the_portfolio() {
    let horizon = 4;
    let mut problem = ToyLnsProblem::new(2);
    let mut selector = EveryIterationNeighborhoodSelector;
    let report = run_lns(
        &mut problem,
        &mut selector,
        &RepairBackendBatchAdapter::new(&ScriptedRepair::Unsupported),
        LnsOptions::synthetic(11, horizon),
    )
    .expect("LNS run should succeed");

    assert_eq!(
        report.iterations.len(),
        usize::try_from(horizon).expect("horizon fits usize"),
        "every iteration must still be attempted: {report:#?}"
    );
    assert!(
        report.iterations.iter().all(|iteration| matches!(
            iteration.repair_status,
            LnsRepairStatus::Built {
                outcome: LnsBuiltRepairStatus::Unsupported { .. },
                ..
            }
        )),
        "{report:#?}"
    );
    assert_ne!(report.stop_reason, StopReason::BackendUnavailable);
}
