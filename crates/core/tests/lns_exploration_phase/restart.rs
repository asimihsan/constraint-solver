// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Archive-restart exploration contracts.

#![expect(
    clippy::missing_assert_message,
    reason = "typed equality assertions display complete fixture evidence"
)]

use super::*;

#[test]
fn restart_sweep_uses_slack_and_preserves_best_so_far_authority() {
    let report = restart_report();
    assert_restart_slack(&report);
    assert_restart_best_authority(&report);
    assert_eq!(report.best_score.score.values()[0], 8);
    assert_eq!(report.latest_accepted_score.score.values()[0], 9);
}

#[test]
fn committed_restart_returns_its_selected_occurrence_even_when_best_is_earlier() {
    let mut problem = PhaseToy::new(10);
    let mut selector = SweepSelector::new(vec!["setup", "noise"]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(17, 4)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(
                LnsArchiveOptions::elite(2).with_restart_after_non_improving_iterations(2),
            )
            .with_exploration(
                LnsExplorationConfig::disabled()
                    .with_restart_iterations(1)
                    .with_operator_repeat_attempts(1)
                    .with_max_sequence_depth(1)
                    .with_acceptance_thresholds(two_level_thresholds(1, 0)),
            ),
        LnsDecisionEvidenceContext::new("run:restart-returned", "config:restart-returned")
            .expect("context"),
        &mut NoopObserver,
    )
    .expect("restart run should succeed");
    assert_eq!(
        report.final_state.policy,
        constraint_solver_core::LnsFinalStatePolicy::LastAccepted
    );
    assert_eq!(report.best_score.score.values()[0], 8);
    assert_eq!(report.returned_score.score.values()[0], 9);
    assert_eq!(problem.focus, 9);
    let stream = report.decision_stream.as_ref().expect("decision stream");
    let commit = stream
        .trajectory_commits()
        .last()
        .expect("installed restart");
    let applied = stream
        .applied_steps()
        .find(|event| event.result_visit == commit.trajectory_terminal_source_visit)
        .expect("installed restart has its own application");
    let origin = applied.selected_proposal.origin_token();
    let earlier_best = report.iterations[0]
        .best_promotion_origin
        .as_ref()
        .expect("the first ordinary step established the historical best");
    assert_ne!(earlier_best, &origin);
    assert_eq!(
        report.returned_state_origin,
        constraint_solver_core::LnsReturnedStateOrigin::Proposal {
            occurrence: constraint_solver_core::LnsProposalOccurrenceIdentity::from(&origin),
        },
    );
}

fn restart_report() -> constraint_solver_core::LnsReport {
    let mut problem = PhaseToy::new(10);
    let mut selector = SweepSelector::new(vec!["setup", "noise", "bad"]);
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &PhaseBackend,
        LnsOptions::synthetic(17, 8)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(
                LnsArchiveOptions::elite(2)
                    .with_selection_policy(LnsArchiveSelectionPolicy::RoundRobinElite)
                    .with_restart_after_non_improving_iterations(1),
            )
            .with_exploration(
                LnsExplorationConfig::disabled()
                    .with_restart_iterations(1)
                    .with_operator_repeat_attempts(1)
                    .with_max_sequence_depth(1)
                    .with_acceptance_thresholds(two_level_thresholds(1, 0)),
            ),
        LnsDecisionEvidenceContext::new("run:restart-best", "config:restart-best")
            .expect("context"),
        &mut NoopObserver,
    )
    .expect("LNS run should succeed")
}

fn assert_restart_slack(report: &constraint_solver_core::LnsReport) {
    for phase in &report.exploration_phases {
        phase
            .validate()
            .expect("producer restart run phase report should validate");
        fingerprints::assert_candidate_fingerprints(phase);
    }
    let restart = report
        .exploration_phases
        .iter()
        .find(|phase| {
            phase.phase_kind == LnsExplorationPhaseKind::Restart
                && phase.probes.iter().any(|probe| {
                    probe
                        .steps
                        .first()
                        .and_then(|step| step.acceptance.as_ref())
                        .is_some_and(|acceptance| {
                            acceptance.reason == AcceptanceReason::WithinPerLevelThresholds
                        })
                })
        })
        .expect("an archive restart should exercise per-level slack");
    let noise_probe = restart
        .probes
        .iter()
        .find(|probe| probe.sequence_key.steps == step_keys(&["noise"]))
        .expect("restart sweep should evaluate noise from restored root");
    let restart_candidates = restart
        .probes
        .iter()
        .flat_map(|probe| &probe.steps)
        .flat_map(|step| &step.candidate_evaluations)
        .collect::<Vec<_>>();
    assert!(
        restart_candidates
            .iter()
            .any(|candidate| candidate.selected()),
        "restart evidence retains its exact selected candidate"
    );
    assert!(
        restart_candidates
            .iter()
            .any(|candidate| !candidate.selected()),
        "restart evidence retains exact rejected candidate trials"
    );
    let acceptance = noise_probe.steps[0]
        .acceptance
        .as_ref()
        .expect("restart slack probe should carry acceptance evidence");
    assert_eq!(
        restart.decision,
        LnsExplorationPhaseDecision::CommittedProbe
    );
    assert_eq!(noise_probe.outcome, LnsExplorationProbeOutcome::Committed);
    assert_eq!(noise_probe.steps[0].candidate_evaluations.len(), 1);
    assert_eq!(
        acceptance.reason,
        AcceptanceReason::WithinPerLevelThresholds
    );
    assert_eq!(acceptance.deterioration, Some(vec![1, 0]));
    assert_eq!(acceptance.current.score.values(), &[8, 0]);
    assert_eq!(
        acceptance.parameters,
        AcceptancePolicyParameters::Late {
            history_len: 2,
            threshold_index: 0,
        }
    );
    let after_restart = report
        .iterations
        .iter()
        .find(|iteration| iteration.iteration > restart.iteration && iteration.acceptance.is_some())
        .expect("a steady-state decision follows the committed restart probe");
    assert_eq!(
        after_restart
            .acceptance
            .as_ref()
            .expect("filtered above")
            .parameters,
        AcceptancePolicyParameters::Late {
            history_len: 2,
            threshold_index: 1,
        },
        "the committed exploration observation advances the retained cursor exactly once"
    );
}

fn assert_restart_best_authority(report: &constraint_solver_core::LnsReport) {
    let phase = report
        .exploration_phases
        .iter()
        .find(|phase| {
            phase.phase_kind == LnsExplorationPhaseKind::Restart
                && phase.root_score != phase.best_so_far_before_phase
        })
        .expect("an archive restart should use a phase seed worse than best-so-far");
    let proposal = report
        .decision_stream
        .as_ref()
        .expect("decision stream")
        .proposal_decisions()
        .find(|proposal| {
            proposal.identity.step.execution
                == constraint_solver_core::LnsDecisionExecutionContext::Exploration(
                    LnsExplorationPhaseKind::Restart,
                )
                && proposal.identity.step.phase_instance_ordinal
                    == Some(phase.phase_instance_ordinal)
        })
        .expect("restart proposal evidence");
    assert_eq!(
        proposal.best_so_far_before_decision,
        phase.best_so_far_before_phase
    );
    assert_ne!(proposal.current_score, proposal.best_so_far_before_decision);
}
