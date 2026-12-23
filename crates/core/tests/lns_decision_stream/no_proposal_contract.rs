// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Pre-proposal repair failure evidence.

use super::*;
use constraint_solver_core::NeighborhoodSelector as _;
use evidence_sink::Diagnostic;

fn build_failure_cause() -> constraint_solver_core::CandidateSelectionRepairAssemblyError {
    constraint_solver_core::CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
        item: constraint_solver_core::EntityId::from("entity:frozen"),
        candidate: constraint_solver_core::EntityId::from("candidate:missing"),
    }
}

struct InfeasibleBackend;

struct UnsupportedBackend;

struct TimeoutBackend;

struct EvidenceBatchBackend<B> {
    inner: B,
    label: &'static str,
}

impl<B: RepairBatchBackend> RepairBatchBackend for EvidenceBatchBackend<B> {
    fn batch_backend_name(&self) -> &'static str {
        self.inner.batch_backend_name()
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        self.inner.batch_capabilities()
    }

    fn repair_batch(&self, subproblem: &RepairSubproblem) -> RepairBatch {
        self.inner.repair_batch(subproblem).with_evidence([
            constraint_solver_core::RepairEvidence::domain_label(self.label),
        ])
    }
}

struct BuildFailingProblem(MultiRepairProblem);

#[derive(Default)]
struct BuildFailureSelector {
    selected: bool,
    next_selection_ordinal: u64,
}

impl BuildFailureSelector {
    fn take_selection_ordinal(
        &mut self,
    ) -> Result<u64, constraint_solver_core::OperatorSelectionTranscriptError> {
        let ordinal = self.next_selection_ordinal;
        self.next_selection_ordinal = ordinal
            .checked_add(1)
            .ok_or(constraint_solver_core::OperatorSelectionTranscriptError::OccurrenceOverflow)?;
        Ok(ordinal)
    }
}

impl constraint_solver_core::NeighborhoodSelector<BuildFailingProblem> for BuildFailureSelector {
    fn selector_id(&self) -> &str {
        "build-failure-selector"
    }

    fn select(
        &mut self,
        _problem: &BuildFailingProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<constraint_solver_core::Neighborhood> {
        if std::mem::replace(&mut self.selected, true) {
            None
        } else {
            Some(constraint_solver_core::Neighborhood::new(
                "build-failure",
                vec![constraint_solver_core::EntityId::from("entity:focus")],
            ))
        }
    }

    fn exploration_sweep(
        &mut self,
        _problem: &BuildFailingProblem,
        _iteration: u64,
        _seed: u64,
        rounds: u64,
    ) -> Option<Vec<constraint_solver_core::Neighborhood>> {
        Some(
            (0..rounds)
                .map(|round| {
                    constraint_solver_core::Neighborhood::new(
                        format!("build-failure:{round}"),
                        vec![constraint_solver_core::EntityId::from("entity:focus")],
                    )
                })
                .collect(),
        )
    }
}

impl constraint_solver_core::DecisionEvidenceBoundedSelector<BuildFailingProblem>
    for BuildFailureSelector
{
    fn decision_evidence_proposal_bound(
        &self,
        _options: &LnsOptions,
    ) -> Result<
        constraint_solver_core::ProposalRealizationBound,
        constraint_solver_core::ProposalRealizationBoundError,
    > {
        Ok(constraint_solver_core::ProposalRealizationBound {
            max_realized_proposals: 2,
            max_operator_visits: 2,
        })
    }

    fn select_with_decision_evidence(
        &mut self,
        problem: &BuildFailingProblem,
        iteration: u64,
        seed: u64,
    ) -> Result<
        constraint_solver_core::OperatorSelectionAttemptResult,
        constraint_solver_core::OperatorSelectionTranscriptError,
    > {
        let ordinal = self.take_selection_ordinal()?;
        let neighborhood = self.select(problem, iteration, seed);
        Ok(crate::exact_single_selector::select_result(
            neighborhood,
            self.selector_id(),
            ordinal,
        ))
    }

    fn exploration_sweep_with_decision_evidence(
        &mut self,
        problem: &BuildFailingProblem,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Result<
        constraint_solver_core::OperatorSelectionSweepResult,
        constraint_solver_core::OperatorSelectionTranscriptError,
    > {
        let ordinal = self.take_selection_ordinal()?;
        let neighborhoods = self
            .exploration_sweep(problem, iteration, seed, rounds)
            .unwrap_or_default();
        Ok(crate::exact_single_selector::sweep_result(
            neighborhoods,
            self.selector_id(),
            ordinal,
        ))
    }
}

impl constraint_solver_core::LnsProblem for BuildFailingProblem {
    type RepairUndo = <MultiRepairProblem as constraint_solver_core::LnsProblem>::RepairUndo;
    type StateSnapshot = <MultiRepairProblem as constraint_solver_core::LnsProblem>::StateSnapshot;

    fn fixture_name(&self) -> &str {
        self.0.fixture_name()
    }

    fn current_score(&self) -> constraint_solver_core::EvaluatedScore {
        self.0.current_score()
    }

    fn build_repair_subproblem(
        &self,
        _neighborhood: &constraint_solver_core::Neighborhood,
    ) -> Result<RepairSubproblem, constraint_solver_core::LnsRepairBuildFailure> {
        Err(build_failure_cause().into_lns_build_failure())
    }

    fn apply_repair_assignment(
        &mut self,
        context: constraint_solver_core::ProposalApplicationContext<'_>,
    ) -> Self::RepairUndo {
        self.0.apply_repair_assignment(context)
    }

    fn undo_repair_assignment(&mut self, undo: Self::RepairUndo) {
        self.0.undo_repair_assignment(undo);
    }

    fn snapshot_state(&self) -> Option<Self::StateSnapshot> {
        self.0.snapshot_state()
    }

    fn restore_state(
        &mut self,
        snapshot: Self::StateSnapshot,
    ) -> Result<(), constraint_solver_core::LnsStateRestoreError> {
        self.0.restore_state(snapshot)
    }

    fn state_fingerprint(&self) -> Option<constraint_solver_core::StateFingerprint> {
        self.0.state_fingerprint()
    }
}

impl RepairBatchBackend for InfeasibleBackend {
    fn batch_backend_name(&self) -> &'static str {
        "infeasible-fixture"
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities::default()
    }

    fn repair_batch(&self, _subproblem: &RepairSubproblem) -> RepairBatch {
        RepairBatch::infeasible(vec![ViolationKey::from("violation:model")])
    }
}

impl RepairBatchBackend for UnsupportedBackend {
    fn batch_backend_name(&self) -> &'static str {
        "unsupported-fixture"
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities::default()
    }

    fn repair_batch(&self, _subproblem: &RepairSubproblem) -> RepairBatch {
        RepairBatch::unsupported("fixture unsupported scope")
    }
}

impl RepairBatchBackend for TimeoutBackend {
    fn batch_backend_name(&self) -> &'static str {
        "timeout-fixture"
    }

    fn batch_capabilities(&self) -> RepairCapabilities {
        RepairCapabilities::default()
    }

    fn repair_batch(&self, _subproblem: &RepairSubproblem) -> RepairBatch {
        RepairBatch::timeout()
    }
}

#[test]
fn infeasible_repair_attempt_is_a_step_decision_without_synthetic_proposal() {
    let mut problem = MultiRepairProblem::new(10);
    let mut selector = NamedSelector::new(vec!["infeasible"]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &InfeasibleBackend,
        LnsOptions::synthetic(31, 1),
        LnsDecisionEvidenceContext::new("run:no-proposal", "config:no-proposal").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let stream = report.decision_stream.expect("stream");
    assert!(stream.proposal_decisions().next().is_none());
    assert!(matches!(
        &stream.step_decisions().next().expect("step").outcome,
        constraint_solver_core::LnsStepDecisionOutcome::NoProposal(
            constraint_solver_core::LnsRepairStatus::Built {
                outcome: constraint_solver_core::LnsBuiltRepairStatus::Infeasible { .. },
                ..
            }
        )
    ));
    assert!(matches!(
        stream.operator_visits().next().expect("visit").outcome,
        constraint_solver_core::OperatorVisitOutcome::EligibleNoProposal {
            reason: constraint_solver_core::OperatorVisitNoProposalReason::Infeasible
        }
    ));
}

#[test]
fn batch_evidence_reaches_iteration_reports_for_every_terminal_status() {
    fn assert_evidence<B: RepairBatchBackend>(backend: B, label: &'static str) {
        let mut problem = MultiRepairProblem::new(10);
        let mut selector = NamedSelector::new(vec!["batch-evidence"]);
        let evidence_backend = EvidenceBatchBackend {
            inner: backend,
            label,
        };
        let report = run_lns_with_decision_evidence(
            &mut problem,
            &mut selector,
            &evidence_backend,
            LnsOptions::synthetic(31, 1),
            LnsDecisionEvidenceContext::new(format!("run:{label}"), "config:batch-evidence")
                .expect("context"),
            &mut RecordingObserver::default(),
        )
        .expect("run");
        let expected = constraint_solver_core::RepairEvidence::domain_label(label);
        assert_eq!(
            report.iterations[0]
                .backend_evidence
                .iter()
                .filter(|evidence| *evidence == &expected)
                .count(),
            1
        );
        assert!(
            report.iterations[0]
                .candidate_evaluations
                .iter()
                .all(|candidate| !candidate.backend_evidence.contains(&expected))
        );
    }

    assert_evidence(InfeasibleBackend, "batch-evidence:infeasible");
    assert_evidence(UnsupportedBackend, "batch-evidence:unsupported");
    assert_evidence(TimeoutBackend, "batch-evidence:timeout");
    assert_evidence(
        BatchBackend::new(vec![(
            "batch-evidence",
            vec![
                CandidateSpec::new("candidate:repaired:first", 0, 1),
                CandidateSpec::new("candidate:repaired:second", 1, 2),
            ],
        )]),
        "batch-evidence:repaired",
    );
}

#[test]
fn backend_zero_proposal_statuses_preserve_typed_visit_outcomes() {
    fn assert_outcome<B: RepairBatchBackend>(
        backend: &B,
        run_id: &str,
        expected: constraint_solver_core::OperatorVisitOutcome,
    ) {
        let mut problem = MultiRepairProblem::new(10);
        let mut selector = NamedSelector::new(vec!["no-proposal"]);
        let report = run_lns_with_decision_evidence(
            &mut problem,
            &mut selector,
            backend,
            LnsOptions::synthetic(31, 1),
            LnsDecisionEvidenceContext::new(run_id, "config:no-proposal-status").expect("context"),
            &mut RecordingObserver::default(),
        )
        .expect("run");
        assert_eq!(
            report
                .decision_stream
                .expect("stream")
                .operator_visits()
                .next()
                .expect("visit")
                .outcome,
            expected
        );
    }

    assert_outcome(
        &UnsupportedBackend,
        "run:no-proposal-status:unsupported",
        constraint_solver_core::OperatorVisitOutcome::Unsupported {
            code: constraint_solver_core::OperatorVisitUnsupportedCode::Scope,
        },
    );
    assert_outcome(
        &TimeoutBackend,
        "run:no-proposal-status:timeout",
        constraint_solver_core::OperatorVisitOutcome::Failed {
            code: constraint_solver_core::OperatorVisitFailureCode::BackendTimeout,
        },
    );
}

#[test]
fn build_failure_finalizes_the_invoked_visit_without_a_proposal() {
    let mut problem = BuildFailingProblem(MultiRepairProblem::new(10).with_fingerprints());
    let mut selector = BuildFailureSelector::default();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &InfeasibleBackend,
        LnsOptions::synthetic(31, 1),
        LnsDecisionEvidenceContext::new("run:build-failure", "config:build-failure")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run");
    let stream = report.decision_stream.expect("stream");
    assert!(stream.proposal_decisions().next().is_none());
    assert!(matches!(
        &stream.step_decisions().next().expect("step").outcome,
        constraint_solver_core::LnsStepDecisionOutcome::NoProposal(
            constraint_solver_core::LnsRepairStatus::BuildFailed { .. }
        )
    ));
    assert_eq!(stream.operator_visits().count(), 1);
    assert!(matches!(
        stream.operator_visits().next().expect("visit").outcome,
        constraint_solver_core::OperatorVisitOutcome::Failed {
            code: constraint_solver_core::OperatorVisitFailureCode::MalformedOutput
        }
    ));

    let decoded = LnsDecisionStream::from_json(
        &serde_json::to_vec(&stream).expect("serialize build-failure stream"),
    )
    .expect("decode build-failure stream");
    let constraint_solver_core::LnsStepDecisionOutcome::NoProposal(
        constraint_solver_core::LnsRepairStatus::BuildFailed {
            failure: decoded_failure,
        },
    ) = &decoded
        .step_decisions()
        .next()
        .expect("decoded step")
        .outcome
    else {
        panic!("expected decoded build failure");
    };
    let expected_diagnostic = serde_json::to_value(Diagnostic::of((), &build_failure_cause()))
        .expect("direct diagnostic serializes");
    assert_eq!(
        serde_json::to_value(decoded_failure).expect("decoded failure serializes"),
        expected_diagnostic,
        "no-proposal serde must retain every typed operand"
    );
}

#[test]
fn barren_exploration_and_ordinary_build_failures_have_distinct_evidence() {
    let mut problem = BuildFailingProblem(MultiRepairProblem::new(10).with_fingerprints());
    let mut selector = BuildFailureSelector::default();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &InfeasibleBackend,
        LnsOptions::synthetic(31, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(1),
        ),
        LnsDecisionEvidenceContext::new(
            "run:exploration-build-failure",
            "config:exploration-build-failure",
        )
        .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("failed exploration repairs still produce a valid decision stream");
    let phase = report
        .exploration_phases
        .first()
        .expect("failed exploration repair should produce one phase");
    assert_eq!(
        phase.decision,
        constraint_solver_core::LnsExplorationPhaseDecision::NoAcceptedProbe
    );
    phase
        .validate()
        .expect("producer no-accepted-probe report should validate");
    let stream = report.decision_stream.expect("stream");
    let bytes = serde_json::to_vec(&stream).expect("serialize decision stream");
    let decoded = LnsDecisionStream::from_json(&bytes).expect("decode decision stream");
    decoded.validate().expect("decoded lifecycle is valid");
    let failed_steps = decoded
        .step_decisions()
        .filter(|step| {
            matches!(
                step.outcome,
                constraint_solver_core::LnsStepDecisionOutcome::NoProposal(
                    constraint_solver_core::LnsRepairStatus::BuildFailed { .. }
                )
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(report.iterations.len(), 1);
    assert_eq!(report.iterations[0].iteration, 0);
    assert_eq!(failed_steps.len(), 2);
    assert_eq!(failed_steps[0].identity.outer_iteration, 0);
    assert_eq!(failed_steps[1].identity.outer_iteration, 0);
    assert_eq!(failed_steps[0].identity.trajectory_ordinal, Some(0));
    assert_eq!(failed_steps[1].identity.trajectory_ordinal, None);
    assert_eq!(failed_steps[0].identity.step_decision_ordinal, 0);
    assert_eq!(failed_steps[1].identity.step_decision_ordinal, 0);
    assert_ne!(failed_steps[0].identity, failed_steps[1].identity);
    let occurrences = decoded
        .operator_visits()
        .map(|visit| match &visit.parent {
            constraint_solver_core::OperatorVisitParent::Neighborhood { occurrence, .. } => {
                occurrence.clone()
            }
            parent @ (constraint_solver_core::OperatorVisitParent::PreLns { .. }
            | constraint_solver_core::OperatorVisitParent::ProposalRefinement {
                ..
            }) => {
                panic!("expected neighborhood visit, got {parent:?}");
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(occurrences.len(), 2);
    assert_eq!(occurrences[0].selection_ordinal, 0);
    assert_eq!(occurrences[1].selection_ordinal, 1);
    assert_eq!(
        occurrences[0].kind,
        constraint_solver_core::OperatorSelectionVisitKind::Sweep
    );
    assert_eq!(
        occurrences[1].kind,
        constraint_solver_core::OperatorSelectionVisitKind::Selected
    );
    let expected_diagnostic = serde_json::to_value(Diagnostic::of((), &build_failure_cause()))
        .expect("whole build-failure cause serializes");
    for step in failed_steps {
        let constraint_solver_core::LnsStepDecisionOutcome::NoProposal(
            constraint_solver_core::LnsRepairStatus::BuildFailed { failure },
        ) = &step.outcome
        else {
            panic!("expected a whole build failure");
        };
        assert_eq!(
            serde_json::to_value(failure).expect("decoded whole failure serializes"),
            expected_diagnostic
        );
    }
}
