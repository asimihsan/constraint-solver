// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Terminal returned-state closure contracts.

use constraint_solver_core::{
    LnsDecisionEvidenceContext, LnsFinalStateOutcome, LnsFinalStatePolicy,
    LnsLifecycleRestoreOutcome, LnsOptions, MultiLevelAcceptancePolicyConfig,
    TerminalReturnedStateSource, run_lns_with_decision_evidence,
};

use super::{
    RecordingObserver,
    lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector},
};

#[test]
fn failed_terminal_restore_and_compensation_do_not_mint_a_searchable_visit() {
    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        (
            "late-worse",
            vec![CandidateSpec::new("candidate:late-worse", 6, 0)],
        ),
    ]);
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    problem.restore_error = Some(constraint_solver_core::LnsStateRestoreError::Rejected);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut NamedSelector::new(vec!["best", "late-worse"]),
        &backend,
        LnsOptions::synthetic(41, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
        LnsDecisionEvidenceContext::new("run:terminal-failure", "config:terminal-failure")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    assert_eq!(
        report.final_state.outcome,
        LnsFinalStateOutcome::RestoreRejected
    );
    let stream = report.decision_stream.expect("stream");
    let constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(terminal) =
        stream.events.last().expect("terminal closure")
    else {
        panic!("last record must be terminal closure");
    };
    assert_eq!(terminal.source, TerminalReturnedStateSource::LastAccepted);
    assert_eq!(
        terminal.requested_restore_outcome,
        Some(LnsLifecycleRestoreOutcome::Rejected)
    );
    assert_eq!(
        terminal.compensation_outcome,
        Some(LnsLifecycleRestoreOutcome::Rejected)
    );
    assert_eq!(
        terminal.last_searchable_visit,
        stream
            .applied_steps()
            .last()
            .expect("late accepted visit")
            .result_visit
    );
}
