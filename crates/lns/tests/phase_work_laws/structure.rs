// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn malformed_suffix_reports_expected_and_observed_blockers() {
    let result = Vector::try_from_components(PhaseWorkComponents {
        selection: PhaseWork::decode_failed(
            SelectionUnits(2),
            SelectionUnits(1),
            TestFailure {
                operation: "select".into(),
                operand: vec![1],
            },
        ),
        realization: PhaseWork::decode_unavailable(
            RealizationUnits(2),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Backend),
        ),
        repair_construction: PhaseWork::decode_unavailable(
            RepairUnits(2),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
        backend: PhaseWork::decode_unavailable(
            BackendSearch {
                candidates: 2,
                restarts: 2,
            },
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
        materialization: PhaseWork::decode_unavailable(
            MaterializationWork {
                writes: 2,
                changed_values: 2,
            },
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
        evaluation: PhaseWork::decode_unavailable(
            EvaluationUnits(2),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
        validation: PhaseWork::decode_unavailable(
            ValidationUnits(2),
            PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
        ),
    });
    assert_eq!(
        result,
        Err(WorkVectorStructureError::WrongBlockedSuffix {
            phase: PhaseKind::Realization,
            expected_blocker: PhaseKind::Selection,
            reported: WorkPhaseReport::Realization(PhaseWork::decode_unavailable(
                RealizationUnits(2),
                PhaseUnavailableCause::BlockedBy(PhaseKind::Backend),
            )),
        })
    );
}
