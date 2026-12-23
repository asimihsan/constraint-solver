// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Optional rollback fingerprint capture has fixed cost per candidate pool.

use super::*;

#[test]
fn ordinary_pool_captures_one_rollback_baseline_even_when_the_domain_returns_none() {
    for fingerprints in [false, true] {
        for candidate_count in [1, 3] {
            assert_one_pool_baseline(fingerprints, candidate_count);
        }
    }
}

fn assert_one_pool_baseline(fingerprints: bool, candidate_count: usize) {
    let candidates = [
        CandidateSpec::new("candidate:a", 5, 0),
        CandidateSpec::new("candidate:b", 4, 0),
        CandidateSpec::new("candidate:c", 3, 0),
    ]
    .into_iter()
    .take(candidate_count)
    .collect();
    let backend = BatchBackend::new(vec![("pool", candidates)]);
    let options = LnsOptions::synthetic(17, 1);
    let mut plain_problem = MultiRepairProblem::new(10);
    plain_problem.fingerprints = fingerprints;
    let plain = run_lns_with_decision_evidence(
        &mut plain_problem,
        &mut NamedSelector::new(vec!["pool"]),
        &backend,
        options.clone(),
        LnsDecisionEvidenceContext::new("run:plain-pool", "config:plain").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("plain pool");

    let mut problem = MultiRepairProblem::new(10);
    problem.fingerprints = fingerprints;
    let mut evaluator = ScriptedEvaluator::valid();
    let report = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut NamedSelector::new(vec!["pool"]),
        &backend,
        options,
        objective_context("run:objective-pool"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect("objective pool");

    assert_eq!(
        problem.fingerprint_observation_calls(),
        plain_problem.fingerprint_observation_calls() + 1,
        "capture one pool baseline, including an observed None, independently of pool size"
    );
    assert_eq!(
        evaluator.calls,
        candidate_count + 2,
        "capture only run start, each trial, and the selected commit"
    );
    assert_eq!(
        report.iterations[0].candidate_evaluations.len(),
        candidate_count,
        "every supplied candidate reaches a completed evaluation"
    );
    assert!(
        report.iterations[0]
            .candidate_evaluations
            .iter()
            .all(|candidate| candidate.pre_fingerprint.is_none()),
        "rollback capture must not enable optional reported fingerprints"
    );
    assert_eq!(
        report.best_score, plain.best_score,
        "objective capture must preserve the winning score"
    );
    assert_eq!(
        problem.focus, plain_problem.focus,
        "objective capture must preserve the installed state"
    );
    assert_eq!(
        problem.applied_values, plain_problem.applied_values,
        "objective capture must preserve actual trial and commit applications"
    );
    assert_eq!(
        problem.undo_values, plain_problem.undo_values,
        "objective capture must preserve each real trial rollback"
    );
}
