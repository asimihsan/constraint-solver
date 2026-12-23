// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Diagram-synthetic LNS smoke ablation rows.

use constraint_solver_core::{
    CheckerStatus, CompletedLnsAblationRun, EvaluatedScore, EvaluationStatus, LnsAblationMode,
    LnsAblationNeighborhoodSet, LnsAblationRunRecord, LnsReport, LnsRunError, LnsUsefulnessMetrics,
    RunMetadata, RunTier, RuntimeMetrics,
};

use crate::{cp_repair_proof_report, lns_proof_report};

/// Builds smoke ablation rows from the existing diagram-synthetic proof runs.
pub fn diagram_synthetic_lns_ablation_rows() -> Result<Vec<LnsAblationRunRecord>, Box<LnsRunError>>
{
    let lane = lns_proof_report()?;
    let repair = cp_repair_proof_report()?;
    Ok(vec![
        row_from_lns_report(
            "diagram-synthetic-lns",
            &lane,
            checker_status_for_score(&lane.best_score),
        ),
        row_from_lns_report(
            "diagram-synthetic-cp-repair-small",
            &repair.small_backend,
            CheckerStatus::from_failure_count(repair.small_final_assignment_check.failures.len()),
        ),
        row_from_lns_report(
            "diagram-synthetic-cp-repair-pumpkin",
            &repair.pumpkin_backend,
            CheckerStatus::from_failure_count(repair.pumpkin_final_assignment_check.failures.len()),
        ),
    ])
}

fn row_from_lns_report(
    manifest_row: &'static str,
    report: &LnsReport,
    checker_status: CheckerStatus,
) -> LnsAblationRunRecord {
    let runtime = RuntimeMetrics::unavailable();
    LnsAblationRunRecord::completed(CompletedLnsAblationRun {
        run: RunMetadata::new(
            "diagram-synthetic",
            report.fixture.clone(),
            format!("hash:{}:{}", report.fixture, report.seed),
            report.seed,
            RunTier::Quick,
        )
        .with_manifest_row(manifest_row),
        fixture: report.fixture.clone().into(),
        mode: LnsAblationMode::CpLns {
            neighborhoods: LnsAblationNeighborhoodSet::One,
            destroy_size: None,
        },
        budget_contract: "budget:diagram-synthetic-ablation-proof-v1".into(),
        checker_contract: "checker:diagram-synthetic-ablation-proof-v1".into(),
        checker_status,
        domain_score: report.best_score.clone(),
        backend_estimate: LnsAblationRunRecord::backend_estimate_from_lns_report(report),
        metrics: LnsUsefulnessMetrics::from_lns_report(report, &runtime),
    })
}

fn checker_status_for_score(score: &EvaluatedScore) -> CheckerStatus {
    if score.status == EvaluationStatus::ModelFeasible {
        return CheckerStatus::Valid;
    }
    CheckerStatus::Invalid { failure_count: 1 }
}

#[cfg(test)]
mod tests {
    use constraint_solver_core::ObservedValue;

    use super::*;

    #[test]
    fn diagram_synthetic_ablation_rows_cover_lns_and_cp_repair_smokes() {
        let rows = diagram_synthetic_lns_ablation_rows()
            .unwrap_or_else(|error| panic!("diagram ablation should run: {error}"));

        assert_eq!(rows.len(), 3);
        assert!(
            rows.iter()
                .all(|row| row.checker_status == CheckerStatus::Valid)
        );
        assert!(
            rows.iter()
                .any(|row| row.fixture.as_str() == "diagram-lns-shared-lane")
        );
        assert!(
            rows.iter()
                .any(|row| row.fixture.as_str() == "diagram-label-cp-repair")
        );
        assert!(rows.iter().all(|row| matches!(
            row.metrics.repair_feasibility_rate,
            ObservedValue::Reported(_)
        )));
    }
}
