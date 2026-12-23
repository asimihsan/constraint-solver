// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS multi-repair candidate scoring contract tests.

use constraint_solver_core::{
    AcceptanceOutcome, LnsFinalStateOutcome, LnsFinalStatePolicy, LnsOptions,
    MultiLevelAcceptancePolicyConfig, RepairCandidateEvaluationOutcome, RepairEvidence,
    RepairFingerprintStatus, RepairPoolStatus, run_lns,
};

#[expect(
    dead_code,
    reason = "multi-repair support reuses only the shared focus helpers from this module"
)]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;

use lns_multi_repair_support::{
    BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector, evaluation, value_tabu_key,
};

#[test]
fn domain_rescore_selects_best_candidate_instead_of_backend_estimate() {
    let mut problem = MultiRepairProblem::new(10);
    let mut selector = NamedSelector::new(vec!["rank"]);
    let backend = BatchBackend::new(vec![(
        "rank",
        vec![
            CandidateSpec::new("candidate:backend-best", 9, 0),
            CandidateSpec::new("candidate:domain-best", 0, 99),
        ],
    )]);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(21, 1),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 0);
    let iteration = &report.iterations[0];
    assert_eq!(
        iteration
            .selected_candidate_id
            .as_ref()
            .map(constraint_solver_core::RepairCandidateId::as_str),
        Some("candidate:domain-best")
    );
    assert_eq!(iteration.candidate_evaluations.len(), 2);
    assert!(
        iteration
            .backend_evidence
            .contains(&RepairEvidence::RepairPoolStatus {
                status: RepairPoolStatus::Exhausted,
            })
    );
    assert!(
        iteration
            .backend_evidence
            .contains(&RepairEvidence::RepairPoolRequestedCandidateCount { count: 8 })
    );
    assert!(
        iteration
            .backend_evidence
            .contains(&RepairEvidence::RepairPoolReturnedCandidateCount { count: 2 })
    );
    assert!(
        iteration
            .backend_evidence
            .contains(&RepairEvidence::RepairPoolEvaluatedCandidateCount { count: 2 })
    );
    let evidence: &[constraint_solver_model::RepairEvidence] = &iteration.backend_evidence;
    let wire = serde_json::to_vec(evidence).expect("encode the real solver's repair evidence");
    let decoded: Vec<constraint_solver_model::RepairEvidence> =
        serde_json::from_slice(&wire).expect("read the real solver's evidence through the model");
    assert_eq!(
        decoded.as_slice(),
        evidence,
        "the model preserves the complete pool evidence produced by the engine"
    );
    assert_eq!(
        evaluation(iteration, "candidate:backend-best")
            .repair_score_estimate
            .as_ref()
            .map(|score| score.values()[0]),
        Some(0)
    );
    assert_eq!(
        evaluation(iteration, "candidate:backend-best").repair_pool_rank,
        0
    );
    assert_eq!(
        evaluation(iteration, "candidate:domain-best").repair_pool_rank,
        1
    );
    assert!(
        evaluation(iteration, "candidate:domain-best")
            .assignment_fingerprint
            .as_str()
            .contains("entity:focus")
    );
    assert!(!evaluation(iteration, "candidate:backend-best").selected());
    assert!(evaluation(iteration, "candidate:domain-best").selected());
}

#[test]
fn pairwise_surrogate_estimate_does_not_bypass_domain_rescore_or_final_state() {
    let mut problem = MultiRepairProblem::new(10);
    let mut selector = NamedSelector::new(vec!["best", "worse"]);
    let backend = BatchBackend::new(vec![
        (
            "best",
            vec![
                CandidateSpec::new("candidate:pairwise-surrogate-favorite", 5, -100),
                CandidateSpec::new("candidate:domain-best", 0, 50),
            ],
        ),
        (
            "worse",
            vec![CandidateSpec::new("candidate:accepted-worse", 4, -200)],
        ),
    ]);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(21, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
    )
    .expect("LNS run should succeed");

    let first_iteration = &report.iterations[0];
    assert!(!evaluation(first_iteration, "candidate:pairwise-surrogate-favorite").selected());
    assert!(evaluation(first_iteration, "candidate:domain-best").selected());
    assert_eq!(
        evaluation(first_iteration, "candidate:pairwise-surrogate-favorite")
            .repair_score_estimate
            .as_ref()
            .map(|score| score.values()[0]),
        Some(-100)
    );
    assert_eq!(report.latest_accepted_score.score.values()[0], 4);
    assert_eq!(report.best_score.score.values()[0], 0);
    assert_eq!(report.returned_score.score.values()[0], 0);
    assert_eq!(problem.focus, 0);
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::RestoredBestKnown
    );
}

#[test]
fn memory_rejected_candidate_does_not_reject_whole_batch() {
    let mut problem = MultiRepairProblem::new(5).with_value_tabu_keys();
    let mut selector = NamedSelector::new(vec!["memory"]);
    let backend = BatchBackend::new(vec![(
        "memory",
        vec![
            CandidateSpec::new("candidate:tabu", 6, 0),
            CandidateSpec::new("candidate:viable", 0, 1),
        ],
    )]);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(21, 1)
            .with_tabu_tenure(3)
            .with_initial_tabu_key(value_tabu_key(6)),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 0);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    let iteration = &report.iterations[0];
    assert_eq!(
        evaluation(iteration, "candidate:tabu").outcome(),
        RepairCandidateEvaluationOutcome::RejectedByMemory
    );
    assert!(evaluation(iteration, "candidate:viable").selected());
}

#[test]
fn late_acceptance_observes_only_selected_candidate() {
    let mut problem = MultiRepairProblem::new(5);
    let mut selector = NamedSelector::new(vec!["first", "second"]);
    let backend = BatchBackend::new(vec![
        (
            "first",
            vec![
                CandidateSpec::new("candidate:unselected", 4, 0),
                CandidateSpec::new("candidate:selected", 3, 1),
            ],
        ),
        (
            "second",
            vec![CandidateSpec::new("candidate:threshold-probe", 4, 0)],
        ),
    ]);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(21, 2).with_acceptance(MultiLevelAcceptancePolicyConfig::late(1)),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 3);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    assert!(evaluation(&report.iterations[0], "candidate:selected").selected());
    let probe = evaluation(&report.iterations[1], "candidate:threshold-probe");
    assert_eq!(
        probe
            .acceptance()
            .map(|acceptance_report| acceptance_report.outcome),
        Some(AcceptanceOutcome::Rejected)
    );
    assert_eq!(
        probe.outcome(),
        RepairCandidateEvaluationOutcome::RejectedByAcceptance
    );
}

#[test]
fn tabu_memory_remembers_only_selected_accepted_candidate() {
    let mut problem = MultiRepairProblem::new(5).with_value_tabu_keys();
    let mut selector = NamedSelector::new(vec!["first", "second"]);
    let backend = BatchBackend::new(vec![
        (
            "first",
            vec![
                CandidateSpec::new("candidate:not-selected", 4, 0),
                CandidateSpec::new("candidate:selected", 0, 1),
            ],
        ),
        (
            "second",
            vec![CandidateSpec::new("candidate:not-selected-again", 4, 0)],
        ),
    ]);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(21, 2).with_tabu_tenure(3),
    )
    .expect("LNS run should succeed");

    let second = evaluation(&report.iterations[1], "candidate:not-selected-again");
    assert_eq!(
        second.outcome(),
        RepairCandidateEvaluationOutcome::RejectedByAcceptance
    );
    assert!(
        !second
            .memory()
            .and_then(|memory| memory.tabu.as_ref())
            .is_some_and(|tabu| tabu.rejected)
    );
}

#[test]
fn candidate_fingerprints_cover_missing_matching_and_stale() {
    let mut problem = MultiRepairProblem::new(5).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["fingerprint"]);
    let backend = BatchBackend::new(vec![(
        "fingerprint",
        vec![
            CandidateSpec::new("candidate:stale", 1, 0).with_fingerprint("focus:old"),
            CandidateSpec::new("candidate:missing", 3, 0),
            CandidateSpec::new("candidate:matching", 0, 1).with_fingerprint("focus:5"),
        ],
    )]);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(21, 1),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 0);
    let iteration = &report.iterations[0];
    assert!(matches!(
        evaluation(iteration, "candidate:stale").fingerprint_status,
        RepairFingerprintStatus::Stale { .. }
    ));
    assert_eq!(
        evaluation(iteration, "candidate:stale").outcome(),
        RepairCandidateEvaluationOutcome::RejectedByStaleFingerprint
    );
    assert_eq!(
        evaluation(iteration, "candidate:stale").post_apply_score(),
        None
    );
    assert_eq!(
        evaluation(iteration, "candidate:missing").fingerprint_status,
        RepairFingerprintStatus::Missing {
            candidate_present: false,
            current_present: true,
        }
    );
    assert!(matches!(
        evaluation(iteration, "candidate:matching").fingerprint_status,
        RepairFingerprintStatus::Matching { .. }
    ));
    assert!(evaluation(iteration, "candidate:matching").selected());
}

#[test]
fn rejected_and_non_selected_candidates_are_undone_cleanly() {
    let mut problem = MultiRepairProblem::new(5);
    let mut selector = NamedSelector::new(vec!["undo"]);
    let backend = BatchBackend::new(vec![(
        "undo",
        vec![
            CandidateSpec::new("candidate:rejected", 6, 0),
            CandidateSpec::new("candidate:not-selected", 4, 1),
            CandidateSpec::new("candidate:selected", 0, 2),
        ],
    )]);

    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(21, 1),
    )
    .expect("LNS run should succeed");

    assert_eq!(problem.focus, 0);
    assert_eq!(problem.applied_values, vec![6, 4, 0, 0]);
    assert_eq!(problem.undo_values, vec![6, 4, 0]);
    assert_eq!(report.accepted_count, 1);
    assert_eq!(report.rejected_count, 1);
    assert!(evaluation(&report.iterations[0], "candidate:selected").selected());
}
