// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Terminal selector and no-continuation evidence contracts.

use super::*;

#[test]
fn mismatched_trajectory_installation_records_mismatch_then_live_compensation() {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_restore_offsets(vec![0, 1, 0]);
    let mut selector = NamedSelector::new(vec!["winner"]);
    let backend = BatchBackend::new(vec![(
        "winner",
        vec![CandidateSpec::new("candidate:winner", 4, 6)],
    )]);
    let mut observer = RecordingObserver::default();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(7, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(1)
                .with_operator_repeat_attempts(1),
        ),
        LnsDecisionEvidenceContext::new("run:install-failure", "config:install-failure")
            .expect("context"),
        &mut observer,
    )
    .expect("coherent compensated run");
    assert_eq!(problem.focus, 10);
    for phase in &report.exploration_phases {
        phase
            .validate()
            .expect("producer restore-failure phase report should validate");
    }
    assert_eq!(
        report.exploration_phases[0].decision,
        constraint_solver_core::LnsExplorationPhaseDecision::RestoreFailed
    );
    let mut stream = report.decision_stream.expect("stream");
    let restores = stream
        .events
        .iter()
        .filter_map(|event| match event {
            constraint_solver_core::LnsDecisionEvent::SearchableRestoreTransition(record) => {
                Some(record.as_ref())
            }
            constraint_solver_core::LnsDecisionEvent::Predecision(_)
            | constraint_solver_core::LnsDecisionEvent::SearchRunStartedTransition(_)
            | constraint_solver_core::LnsDecisionEvent::OperatorVisit(_)
            | constraint_solver_core::LnsDecisionEvent::PreLnsSelectionTransition(_)
            | constraint_solver_core::LnsDecisionEvent::TrialRollbackTransition(_)
            | constraint_solver_core::LnsDecisionEvent::StepDecision(_)
            | constraint_solver_core::LnsDecisionEvent::ProposalDecision(_)
            | constraint_solver_core::LnsDecisionEvent::AppliedStateTransition(_)
            | constraint_solver_core::LnsDecisionEvent::BestPromotion(_)
            | constraint_solver_core::LnsDecisionEvent::TrajectoryCommit(_)
            | constraint_solver_core::LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | constraint_solver_core::LnsDecisionEvent::ArchiveAction(_)
            | constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | constraint_solver_core::LnsDecisionEvent::ProposalRefinementLineage(_) => None,
        })
        .collect::<Vec<_>>();
    let failed = restores
        .iter()
        .find(|record| {
            record.kind == constraint_solver_core::SearchableRestoreKind::TrajectoryInstallation
        })
        .expect("failed installation");
    let compensated = restores
        .iter()
        .find(|record| record.kind == constraint_solver_core::SearchableRestoreKind::Compensation)
        .expect("compensation");
    assert_eq!(
        failed.outcome,
        constraint_solver_core::SearchableRestoreOutcome::Mismatched
    );
    assert!(failed.result_visit.is_none());
    assert_eq!(
        compensated.compensates_attempt_ordinal,
        Some(failed.attempt_ordinal)
    );
    assert_eq!(
        compensated.outcome,
        constraint_solver_core::SearchableRestoreOutcome::Compensated
    );
    assert!(compensated.result_visit.is_some());
    reject_unminted_restore_sources(&stream);
    assert_compensation_preserves_run_start(&mut stream, report.returned_state_origin);

    assert!(
        observer
            .events()
            .iter()
            .any(|event| matches!(event, LnsLifecycleEvent::ExplorationRootRestore { .. }))
    );
}

fn reject_unminted_restore_sources(stream: &LnsDecisionStream) {
    use constraint_solver_core::{
        LnsDecisionEvent, SearchStateVisitId, SearchStateVisitIdentity, SearchableRestoreKind,
    };

    for kind in [
        SearchableRestoreKind::ExplorationRoot,
        SearchableRestoreKind::Compensation,
    ] {
        let mut forged = stream.clone();
        let record = forged
            .events
            .iter_mut()
            .find_map(|event| {
                if let LnsDecisionEvent::SearchableRestoreTransition(transition) = event
                    && transition.kind == kind
                {
                    Some(transition.as_mut())
                } else {
                    None
                }
            })
            .expect("fixture contains both the root restoration and the compensation");
        assert_eq!(
            record.source_visit, None,
            "the producer records no external source"
        );
        record.source_visit = Some(SearchStateVisitIdentity {
            run_id: stream.run_id.clone(),
            ordinal: SearchStateVisitId(u64::MAX),
        });
        assert_eq!(
            forged.validate(),
            Err(LnsDecisionStreamError::InvalidRestoreAdvancement),
            "a restore cannot claim an unminted source visit"
        );
    }
}

fn assert_compensation_preserves_run_start(
    stream: &mut constraint_solver_core::LnsDecisionStream,
    origin: constraint_solver_core::LnsReturnedStateOrigin,
) {
    assert_eq!(
        origin,
        constraint_solver_core::LnsReturnedStateOrigin::RunStart,
        "no pre-LNS seed was installed"
    );
    let terminal = stream
        .events
        .last_mut()
        .and_then(|event| {
            if let constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(
                record,
            ) = event
            {
                Some(record)
            } else {
                None
            }
        })
        .expect("terminal closure after compensated installation");
    assert_eq!(
        terminal.source,
        constraint_solver_core::TerminalReturnedStateSource::RunStart,
        "compensation establishes a visit without changing its run-start source"
    );
    terminal.source = constraint_solver_core::TerminalReturnedStateSource::PreLnsSeed;
    assert!(
        matches!(
            stream.validate(),
            Err(constraint_solver_core::LnsDecisionStreamError::InvalidTerminalClosure),
        ),
        "the replay cannot invent a pre-LNS seed"
    );
}

#[test]
fn terminal_selector_ineligibility_after_prior_iteration_is_preserved() {
    let (mut problem, mut selector, backend, _options) = fixture();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2),
        LnsDecisionEvidenceContext::new("run:terminal-ineligible", "config:terminal-ineligible")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let stream = report.decision_stream.expect("stream");
    let steps = stream.step_decisions().collect::<Vec<_>>();
    assert_eq!(
        steps.len(),
        2,
        "accepted work and terminal eligibility are separate decisions"
    );
    assert_eq!(steps[1].identity.outer_iteration, 1);
    assert_eq!(
        steps[1].outcome,
        constraint_solver_core::LnsStepDecisionOutcome::Ineligible
    );
}

struct ExhaustingExplorationSelector {
    next_evidence_ordinal: u64,
}

impl constraint_solver_core::DecisionEvidenceBoundedSelector<MultiRepairProblem>
    for ExhaustingExplorationSelector
{
    fn decision_evidence_proposal_bound(
        &self,
        _options: &constraint_solver_core::LnsOptions,
    ) -> Result<
        constraint_solver_core::ProposalRealizationBound,
        constraint_solver_core::ProposalRealizationBoundError,
    > {
        Ok(constraint_solver_core::ProposalRealizationBound {
            max_realized_proposals: 1_000,
            max_operator_visits: 1_000,
        })
    }

    fn exploration_sweep_with_decision_evidence(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Result<
        constraint_solver_core::OperatorSelectionSweepResult,
        constraint_solver_core::OperatorSelectionTranscriptError,
    > {
        let ordinal = self.next_evidence_ordinal;
        self.next_evidence_ordinal = ordinal
            .checked_add(1)
            .ok_or(constraint_solver_core::OperatorSelectionTranscriptError::OccurrenceOverflow)?;
        let neighborhoods = constraint_solver_core::NeighborhoodSelector::exploration_sweep(
            self, problem, iteration, seed, rounds,
        )
        .unwrap_or_default();
        Ok(crate::exact_single_selector::sweep_result(
            neighborhoods,
            "exhausting-exploration-selector",
            ordinal,
        ))
    }
}

impl constraint_solver_core::NeighborhoodSelector<MultiRepairProblem>
    for ExhaustingExplorationSelector
{
    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<constraint_solver_core::Neighborhood> {
        None
    }
    fn exploration_sweep(
        &mut self,
        problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
        _rounds: u64,
    ) -> Option<Vec<constraint_solver_core::Neighborhood>> {
        Some(if problem.focus == 10 {
            vec![constraint_solver_core::Neighborhood::new(
                "pool",
                vec![constraint_solver_core::EntityId::from("entity:focus")],
            )]
        } else {
            Vec::new()
        })
    }
}

#[test]
fn no_continuation_is_preproposal_evidence_without_prefix_reprojection() {
    let (mut problem, _selector, backend, _options) = fixture();
    let mut selector = ExhaustingExplorationSelector {
        next_evidence_ordinal: 0,
    };
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(2)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(2),
        ),
        LnsDecisionEvidenceContext::new("run:no-continuation", "config:no-continuation")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    for phase in &report.exploration_phases {
        phase
            .validate()
            .expect("producer no-continuation phase report should validate");
    }
    assert!(report.exploration_phases.iter().any(|phase| {
        phase.probes.iter().any(|probe| {
            probe.outcome == constraint_solver_core::LnsExplorationProbeOutcome::NoContinuation
        })
    }));
    let stream = report.decision_stream.expect("stream");
    assert_eq!(
        stream.proposal_decisions().count(),
        2,
        "only the evaluated root pool is projected"
    );
    let continuations: Vec<_> = stream
        .step_decisions()
        .filter(|step| {
            step.outcome == constraint_solver_core::LnsStepDecisionOutcome::NoContinuation
        })
        .collect();
    let [continuation] = continuations.as_slice() else {
        panic!("one actual selected root has no continuation");
    };
    let applications: Vec<_> = stream.applied_steps().collect();
    let [applied] = applications.as_slice() else {
        panic!("one selected exploratory application");
    };
    let mut expected = applied.step.clone();
    expected.step_decision_ordinal += 1;
    assert!(expected.trajectory_ordinal.is_some());
    assert_eq!(continuation.identity, expected);
}

#[test]
fn independent_root_probes_share_sequence_depth_zero() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["root-a", "root-b"]);
    let backend = BatchBackend::new(vec![
        ("root-a", vec![CandidateSpec::new("candidate:a", 4, 6)]),
        ("root-b", vec![CandidateSpec::new("candidate:b", 5, 5)]),
    ]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(1),
        ),
        LnsDecisionEvidenceContext::new("run:root-probes", "config:root-probes").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let stream = report.decision_stream.expect("stream");
    let root_steps = stream
        .step_decisions()
        .filter(|event| {
            event.outcome == constraint_solver_core::LnsStepDecisionOutcome::ProposalsEvaluated
        })
        .collect::<Vec<_>>();
    assert_eq!(root_steps.len(), 2);
    assert!(root_steps.iter().all(|event| {
        event.identity.step_decision_ordinal == 0 && event.identity.trajectory_ordinal.is_some()
    }));
    assert_ne!(
        root_steps[0].identity.trajectory_ordinal,
        root_steps[1].identity.trajectory_ordinal
    );
    let root_visits = stream.operator_visits().collect::<Vec<_>>();
    let invocation_sources = root_visits
        .iter()
        .filter_map(|visit| match &visit.parent {
            constraint_solver_core::OperatorVisitParent::Neighborhood { source_visit, .. } => {
                Some(source_visit)
            }
            constraint_solver_core::OperatorVisitParent::PreLns { .. }
            | constraint_solver_core::OperatorVisitParent::ProposalRefinement { .. } => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(invocation_sources.len(), 2);
    assert_eq!(invocation_sources[0], invocation_sources[1]);
    assert!(
        stream
            .proposal_decisions()
            .any(|proposal| &proposal.source_visit != invocation_sources[0]),
        "proposal evaluation retains its trajectory-local source separately"
    );
}

#[test]
fn probe_budget_drops_remain_terminal_operator_visits() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let names = vec!["root-a", "root-b", "next-a", "next-b", "next-c", "next-d"];
    let mut selector = NamedSelector::new(names.clone());
    let backend = BatchBackend::new(
        names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                (
                    *name,
                    vec![CandidateSpec::new(
                        name,
                        i64::try_from(index).expect("fixture index") + 1,
                        9 - i64::try_from(index).expect("fixture index"),
                    )],
                )
            })
            .collect(),
    );
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(2)
                .with_max_sequence_depth(2),
        ),
        LnsDecisionEvidenceContext::new("run:dropped-visits", "config:dropped-visits")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let stream = report.decision_stream.expect("stream");
    let exhausted = stream
        .operator_visits()
        .filter(|visit| {
            visit.outcome
                == constraint_solver_core::OperatorVisitOutcome::DeterministicWorkExhausted {
                    code: constraint_solver_core::OperatorVisitWorkExhaustedCode::SearchWork,
                }
        })
        .collect::<Vec<_>>();
    assert!(
        exhausted.len() >= 3,
        "every selected continuation dropped by the one-probe reservoir remains visible"
    );
}

#[test]
fn barren_prefix_reuses_actual_exploration_occurrence() {
    exploration_occurrence::assert_barren_prefix_occurrence();
}

#[test]
fn installed_two_step_returns_terminal_exploration_occurrence() {
    exploration_occurrence::assert_installed_terminal_occurrence();
}
