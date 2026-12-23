// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Candidate observability carries transport facts without runtime objective authority.

use super::*;
use constraint_solver_core::{
    CandidateRejectionReason, LnsCandidateObservabilityRecord, LnsObservabilityOptions,
    LnsObservabilityRecords, RunMetadata, RunTier,
};

#[test]
fn objective_enabled_mixed_candidate_observability_roundtrips_without_runtime_state() {
    let report = run_ordinary(
        &mut MultiRepairProblem::new(10).with_fingerprints(),
        &mut RefusalEvaluator {
            refuse_values: vec![8],
            ..RefusalEvaluator::default()
        },
        vec![
            CandidateSpec::new("refused", 8, 0),
            CandidateSpec::new("selected", 4, 1),
        ],
        &mut RefusalObserver::default(),
    )
    .expect("objective-enabled mixed refusal and measured run");
    let candidates = &report.iterations[0].candidate_evaluations;
    assert_eq!(candidates.len(), 2);
    assert!(candidates[0].refusal().is_some());
    assert!(
        candidates[1]
            .objective_evidence()
            .expect("the measured source must exercise runtime objective authority")
            .candidate
            .is_some(),
        "a score-only source would miss skipped runtime state in the projection"
    );

    let records = LnsObservabilityRecords::from_report(
        &report,
        LnsObservabilityOptions::new(RunMetadata::new(
            "lns-refusals",
            "objective-observability",
            "config:trial-refusals",
            73,
            RunTier::Dev,
        )),
    );
    assert_eq!(records.candidates.len(), 2);
    let refused = &records.candidates[0];
    assert_eq!(refused.evaluation.refusal(), candidates[0].refusal());
    assert!(refused.post_apply_score().is_none());
    assert_eq!(
        refused.rejection_reason(),
        Some(CandidateRejectionReason::EvaluationRefused)
    );
    let measured = &records.candidates[1];
    assert!(measured.selected());
    assert_eq!(
        measured.post_apply_score(),
        candidates[1].post_apply_score()
    );
    assert_eq!(measured.score_delta(), candidates[1].score_delta());

    for row in &records.candidates {
        let line = serde_json::to_string(row).expect("candidate JSONL row");
        let decoded: LnsCandidateObservabilityRecord =
            serde_json::from_str(&line).expect("candidate JSONL reader");
        assert_eq!(
            &decoded,
            row,
            "candidate {} must retain every transported fact without hidden runtime state",
            row.candidate_id.as_str()
        );
    }
}
