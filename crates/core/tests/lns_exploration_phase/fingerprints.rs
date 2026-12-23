// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exploration candidate fingerprint capture and projection contracts.

use super::*;
use constraint_solver_core::{LnsLifecycleEvent, LnsLifecycleObserver};

#[derive(Default)]
struct FingerprintObserver {
    trial_rollbacks: Vec<constraint_solver_core::LnsLifecycleIdentity>,
}

impl LnsLifecycleObserver for FingerprintObserver {
    fn on_lifecycle_event(&mut self, event: &LnsLifecycleEvent) {
        if let LnsLifecycleEvent::TrialRolledBack(identity) = event {
            self.trial_rollbacks.push(identity.clone());
        }
    }
}

#[test]
fn exploration_captures_each_trial_post_fingerprint_once_and_reuses_it() {
    let mut problem = PhaseToy::new(10);
    let mut selector = SweepSelector::new(vec!["setup", "finish", "noise"]);
    let mut observer = FingerprintObserver::default();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(19, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(1),
        ),
        LnsDecisionEvidenceContext::new("run:fingerprint-once", "config:fingerprint-once")
            .expect("context"),
        &mut observer,
    )
    .expect("exploration run should succeed");

    assert_report_and_lifecycle_join(&report, &observer, true);
    assert_eq!(
        problem.trial_fingerprint_call_count.get(),
        problem.trial_application_count.get(),
        "each exploration trial performs exactly one post-apply fingerprint call"
    );
}

#[test]
fn exploration_retains_typed_absence_when_post_apply_fingerprint_is_unavailable() {
    let mut problem = PhaseToy::new(10);
    problem.trial_fingerprint_available = false;
    let mut selector = SweepSelector::new(vec!["setup", "finish"]);
    let mut observer = FingerprintObserver::default();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(23, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(1),
        ),
        LnsDecisionEvidenceContext::new(
            "run:fingerprint-unavailable",
            "config:fingerprint-unavailable",
        )
        .expect("context"),
        &mut observer,
    )
    .expect("exploration tolerates unavailable post-apply fingerprints");

    let candidates = exploration_candidates(&report);
    assert!(!candidates.is_empty(), "fixture evaluates candidates");
    assert!(
        candidates
            .iter()
            .all(|candidate| candidate.post_fingerprint().is_none()),
        "candidate reports preserve typed fingerprint absence"
    );
    assert_report_and_lifecycle_join(&report, &observer, false);
    assert_eq!(
        problem.trial_fingerprint_call_count.get(),
        problem.trial_application_count.get(),
        "unavailable fingerprints are still queried exactly once per trial"
    );
}

#[test]
fn ordinary_lns_keeps_fingerprint_capture_conditional() {
    let mut problem = PhaseToy::new(10);
    let mut selector = SweepSelector::new(vec!["setup"]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(7, 1),
        LnsDecisionEvidenceContext::new("run:ordinary", "config:ordinary").expect("context"),
        &mut NoopObserver,
    )
    .expect("ordinary LNS run should succeed");
    let candidates = report
        .iterations
        .iter()
        .flat_map(|iteration| &iteration.candidate_evaluations)
        .collect::<Vec<_>>();
    assert!(
        !candidates.is_empty(),
        "fixture evaluates ordinary candidates"
    );
    assert!(
        candidates.iter().all(|candidate| {
            candidate.pre_fingerprint.is_none() && candidate.post_fingerprint().is_none()
        }),
        "ordinary LNS keeps the existing memory/staleness-gated report policy"
    );
}

/// Asserts fixture-known pre- and post-state identities for every candidate.
pub fn assert_candidate_fingerprints(phase: &constraint_solver_core::LnsExplorationPhaseReport) {
    let mut observed_candidate = false;
    for step in phase.probes.iter().flat_map(|probe| &probe.steps) {
        let expected_pre =
            StateFingerprint::new(format!("focus:{}", step.pre_repair_score.score.values()[0]));
        for candidate in &step.candidate_evaluations {
            observed_candidate = true;
            assert_eq!(
                candidate.pre_fingerprint.as_ref(),
                Some(&expected_pre),
                "candidate pre-state joins the exact step source"
            );
            let expected_post = StateFingerprint::new(format!(
                "focus:{}",
                candidate
                    .post_apply_score()
                    .expect("applied candidate retains its score")
                    .score
                    .values()[0]
            ));
            assert_eq!(
                candidate.post_fingerprint(),
                Some(&expected_post),
                "candidate post-state joins the exact applied fixture state"
            );
        }
    }
    assert!(
        observed_candidate,
        "fixture evaluates exploration candidates"
    );
}

fn assert_report_and_lifecycle_join(
    report: &constraint_solver_core::LnsReport,
    observer: &FingerprintObserver,
    require_selected_and_rejected: bool,
) {
    let candidates = exploration_candidates(report);
    assert_eq!(
        observer.trial_rollbacks.len(),
        candidates.len(),
        "every exploration candidate has one trial rollback lifecycle receipt"
    );
    if require_selected_and_rejected {
        assert!(
            candidates.iter().any(|candidate| candidate.selected()),
            "fixture retains a selected exploration candidate"
        );
        assert!(
            candidates.iter().any(|candidate| !candidate.selected()),
            "fixture retains rejected exploration candidates"
        );
    }
    let mut unmatched_lifecycle = observer.trial_rollbacks.clone();
    for candidate in candidates {
        let lifecycle_index = unmatched_lifecycle
            .iter()
            .position(|identity| {
                identity.candidate_id.as_ref() == Some(&candidate.candidate_id)
                    && identity.assignment_fingerprint.as_ref()
                        == Some(&candidate.assignment_fingerprint)
                    && identity.pre_score
                        == *candidate
                            .post_apply_score()
                            .expect("applied candidate retains its score")
            })
            .expect("candidate report has one exact lifecycle identity match");
        let lifecycle = unmatched_lifecycle.remove(lifecycle_index);
        assert_eq!(
            lifecycle.pre_fingerprint.as_ref(),
            candidate.post_fingerprint(),
            "candidate report and rollback source project the same captured post-state"
        );
    }
    assert!(
        unmatched_lifecycle.is_empty(),
        "no unmatched trial lifecycle identities remain"
    );
}

fn exploration_candidates(
    report: &constraint_solver_core::LnsReport,
) -> Vec<&constraint_solver_core::RepairCandidateEvaluation> {
    report
        .exploration_phases
        .iter()
        .flat_map(|phase| &phase.probes)
        .flat_map(|probe| &probe.steps)
        .flat_map(|step| &step.candidate_evaluations)
        .collect()
}
