// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::redundant_pub_crate,
    reason = "the private support module exports fixtures only to its parent law root"
)]

use super::*;

pub(super) fn completed_selection() -> SelectionReport {
    PhaseWork::decode_completed(SelectionUnits(3), SelectionUnits(0))
}

pub(super) fn completed_realization() -> RealizationReport {
    PhaseWork::decode_completed(RealizationUnits(3), RealizationUnits(0))
}

pub(super) fn completed_repair() -> RepairReport {
    PhaseWork::decode_completed(RepairUnits(3), RepairUnits(0))
}

pub(super) fn completed_backend() -> BackendReport {
    PhaseWork::decode_completed(
        BackendSearch {
            candidates: 3,
            restarts: 3,
        },
        BackendSearch {
            candidates: 0,
            restarts: 0,
        },
    )
}

pub(super) fn completed_materialization() -> MaterializationReport {
    PhaseWork::decode_completed(
        MaterializationWork {
            writes: 3,
            changed_values: 3,
        },
        MaterializationWork {
            writes: 0,
            changed_values: 0,
        },
    )
}

pub(super) fn completed_evaluation() -> EvaluationReport {
    PhaseWork::decode_completed(EvaluationUnits(3), EvaluationUnits(0))
}

pub(super) fn blocked_selection() -> RealizationReport {
    PhaseWork::decode_unavailable(
        RealizationUnits(3),
        PhaseUnavailableCause::BlockedBy(PhaseKind::Selection),
    )
}

pub(super) fn blocked_realization() -> RepairReport {
    PhaseWork::decode_unavailable(
        RepairUnits(3),
        PhaseUnavailableCause::BlockedBy(PhaseKind::Realization),
    )
}

pub(super) fn blocked_backend() -> MaterializationReport {
    PhaseWork::decode_unavailable(
        MaterializationWork {
            writes: 3,
            changed_values: 3,
        },
        PhaseUnavailableCause::BlockedBy(PhaseKind::Backend),
    )
}

pub(super) fn blocked_materialization() -> EvaluationReport {
    PhaseWork::decode_unavailable(
        EvaluationUnits(3),
        PhaseUnavailableCause::BlockedBy(PhaseKind::Materialization),
    )
}

pub(super) fn blocked_evaluation() -> ValidationReport {
    PhaseWork::decode_unavailable(
        ValidationUnits(3),
        PhaseUnavailableCause::BlockedBy(PhaseKind::Evaluation),
    )
}
