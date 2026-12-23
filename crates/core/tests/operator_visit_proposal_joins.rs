// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact operator-visit, proposal, application, and domain-reference joins.

#![expect(
    clippy::expect_used,
    dead_code,
    reason = "shared contract fixtures expose helpers unused by this focused suite"
)]

#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;

use constraint_solver_core::{
    DOMAIN_EVIDENCE_REF_SCHEMA_VERSION, DomainEvidenceDigest, DomainEvidenceDigestAlgorithm,
    DomainEvidenceDigestEncoding, DomainEvidenceRef, LnsDecisionEvent, LnsDecisionEvidenceContext,
    LnsDecisionStreamError, LnsLifecycleEvent, LnsLifecycleObserver, LnsOptions, Neighborhood,
    NeighborhoodSelector, OperatorSelectionAttemptResult, OperatorSelectionSweepResult,
    OperatorSelectionTranscriptError, ProposalRealizationBound, ProposalRealizationBoundError,
    run_lns_with_decision_evidence, run_lns_with_validated_config_and_decision_evidence,
};
use lns_multi_repair_support::{BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector};

#[derive(Default)]
struct Observer;

impl LnsLifecycleObserver for Observer {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

struct EvidenceSelector {
    inner: NamedSelector,
    references: Vec<DomainEvidenceRef>,
}

struct RepeatingOrdinalSelector {
    inner: NamedSelector,
}

#[derive(Default)]
struct LegacyOnlySelector {
    select_calls: usize,
}

impl NeighborhoodSelector<MultiRepairProblem> for LegacyOnlySelector {
    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<Neighborhood> {
        self.select_calls += 1;
        Some(Neighborhood::new("legacy", Vec::new()))
    }
}

impl constraint_solver_core::DecisionEvidenceBoundedSelector<MultiRepairProblem>
    for LegacyOnlySelector
{
    fn decision_evidence_proposal_bound(
        &self,
        _options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        Ok(ProposalRealizationBound {
            max_realized_proposals: 1,
            max_operator_visits: 1,
        })
    }
}

impl NeighborhoodSelector<MultiRepairProblem> for RepeatingOrdinalSelector {
    fn select(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
    ) -> Option<Neighborhood> {
        self.inner.select(problem, iteration, seed)
    }
}

impl constraint_solver_core::DecisionEvidenceBoundedSelector<MultiRepairProblem>
    for RepeatingOrdinalSelector
{
    fn decision_evidence_proposal_bound(
        &self,
        options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        self.inner.decision_evidence_proposal_bound(options)
    }

    fn select_with_decision_evidence(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
    ) -> Result<OperatorSelectionAttemptResult, OperatorSelectionTranscriptError> {
        let mut result = self
            .inner
            .select_with_decision_evidence(problem, iteration, seed)?;
        result.transcript.selection_ordinal = 0;
        for attempt in &mut result.transcript.attempts {
            attempt.occurrence.selection_ordinal = 0;
            attempt.selected_receipt = result.neighborhood.as_ref().map(|neighborhood| {
                constraint_solver_core::SelectedNeighborhoodReceipt::new(
                    attempt.occurrence.clone(),
                    neighborhood,
                )
            });
        }
        Ok(result)
    }
}

impl EvidenceSelector {
    fn new(references: Vec<DomainEvidenceRef>) -> Self {
        Self {
            inner: NamedSelector::new(vec!["pool"]),
            references,
        }
    }
}

impl NeighborhoodSelector<MultiRepairProblem> for EvidenceSelector {
    fn selector_id(&self) -> &str {
        self.inner.selector_id()
    }

    fn select(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
    ) -> Option<Neighborhood> {
        self.inner.select(problem, iteration, seed)
    }

    fn exploration_sweep(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        self.inner
            .exploration_sweep(problem, iteration, seed, rounds)
    }
}

impl constraint_solver_core::DecisionEvidenceBoundedSelector<MultiRepairProblem>
    for EvidenceSelector
{
    fn decision_evidence_proposal_bound(
        &self,
        options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        self.inner.decision_evidence_proposal_bound(options)
    }

    fn select_with_decision_evidence(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
    ) -> Result<OperatorSelectionAttemptResult, OperatorSelectionTranscriptError> {
        let mut result = self
            .inner
            .select_with_decision_evidence(problem, iteration, seed)?;
        for attempt in &mut result.transcript.attempts {
            attempt.domain_evidence.clone_from(&self.references);
        }
        Ok(result)
    }

    fn exploration_sweep_with_decision_evidence(
        &mut self,
        problem: &MultiRepairProblem,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Result<OperatorSelectionSweepResult, OperatorSelectionTranscriptError> {
        self.inner
            .exploration_sweep_with_decision_evidence(problem, iteration, seed, rounds)
    }
}

fn reference(bytes: u64) -> DomainEvidenceRef {
    DomainEvidenceRef {
        schema_version: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
        evidence_kind: "fixture-domain".to_owned(),
        evidence_schema_version: 1,
        subject_id: "subject:one".to_owned(),
        payload_digest: DomainEvidenceDigest {
            algorithm: DomainEvidenceDigestAlgorithm::Sha256,
            encoding: DomainEvidenceDigestEncoding::LowerHex,
            value: "a".repeat(64),
        },
        payload_bytes: bytes,
        subject_count: 1,
    }
}

fn run(
    references: Vec<DomainEvidenceRef>,
) -> (
    MultiRepairProblem,
    constraint_solver_core::LnsDecisionStream,
) {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_application_recorder();
    let mut selector = EvidenceSelector::new(references);
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![CandidateSpec::new("candidate:selected", 0, 10)],
    )]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1),
        LnsDecisionEvidenceContext::new("run:joins", "config:joins").expect("context"),
        &mut Observer,
    )
    .expect("evidence run");
    (problem, report.decision_stream.expect("stream"))
}

#[test]
fn repeated_custom_selection_ordinal_is_rejected_by_run_authority() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = RepeatingOrdinalSelector {
        inner: NamedSelector::new(vec!["pool"]),
    };
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![CandidateSpec::new("candidate:repeat", 9, 1)],
    )]);
    let error = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 2),
        LnsDecisionEvidenceContext::new("run:repeat-ordinal", "config:repeat-ordinal")
            .expect("context"),
        &mut Observer,
    )
    .expect_err("the second request must not reuse occurrence zero");

    assert!(matches!(
        error,
        constraint_solver_core::LnsRunError::DecisionStream(
            LnsDecisionStreamError::InvalidOperatorSelectionTranscript
        )
    ));
}

#[test]
fn domain_reference_is_identical_across_visit_proposal_application_and_applied_step() {
    let expected = vec![reference(12)];
    let (problem, stream) = run(expected.clone());
    let visit = stream.operator_visits().next().expect("visit");
    let proposal = stream.proposal_decisions().next().expect("proposal");
    let applied = stream.applied_steps().next().expect("applied");
    assert_eq!(visit.domain_evidence, expected);
    assert_eq!(
        proposal.identity.producing_operator_visit.as_ref(),
        Some(&visit.id)
    );
    assert_eq!(proposal.identity.domain_evidence, expected);
    assert_eq!(applied.selected_proposal, proposal.identity);
    for (_role, origin) in problem.application_callbacks() {
        assert_eq!(origin.producing_operator_visit.as_ref(), Some(&visit.id));
        assert_eq!(origin.domain_evidence, expected);
    }
}

#[test]
fn validator_rejects_missing_dangling_domain_mismatch_and_count_mismatch() {
    let (_, stream) = run(Vec::new());

    let mut missing = stream.clone();
    proposal_mut(&mut missing).identity.producing_operator_visit = None;
    assert_eq!(
        missing.validate(),
        Err(LnsDecisionStreamError::MissingProducingOperatorVisit)
    );

    let mut dangling = stream.clone();
    proposal_mut(&mut dangling)
        .identity
        .producing_operator_visit
        .as_mut()
        .expect("producer")
        .parent_visit_ordinal = 9;
    assert_eq!(
        dangling.validate(),
        Err(LnsDecisionStreamError::DanglingProducingOperatorVisit)
    );

    let mut evidence = stream.clone();
    proposal_mut(&mut evidence).identity.domain_evidence = vec![reference(1)];
    assert_eq!(
        evidence.validate(),
        Err(LnsDecisionStreamError::MismatchedDomainEvidence)
    );

    let mut count = stream;
    let visit = count
        .events
        .iter_mut()
        .find_map(|event| {
            if let LnsDecisionEvent::OperatorVisit(visit) = event {
                Some(visit)
            } else {
                None
            }
        })
        .expect("visit");
    let proposal_count = if let constraint_solver_core::OperatorVisitOutcome::CandidatesRealized {
        proposal_count,
    } = &mut visit.outcome
    {
        Some(proposal_count)
    } else {
        None
    }
    .expect("visit must realize candidates");
    *proposal_count += 1;
    assert_eq!(
        count.validate(),
        Err(LnsDecisionStreamError::MismatchedOperatorVisitProposalCount)
    );
}

#[test]
fn invalid_reference_policy_fails_before_domain_mutation() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = EvidenceSelector::new(vec![reference(64 * 1024 + 1)]);
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![CandidateSpec::new("candidate:selected", 0, 10)],
    )]);
    let mut config = constraint_solver_core::LnsSearchConfig::synthetic(17, 1);
    config.evidence.max_referenced_payload_bytes_per_visit = 4;
    let error = run_lns_with_validated_config_and_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        config.validate().expect("validated config"),
        LnsDecisionEvidenceContext::new("run:invalid", "config:invalid").expect("context"),
        &mut Observer,
    )
    .expect_err("policy violation");
    assert_eq!(
        error,
        constraint_solver_core::LnsRunError::OperatorSelectionTranscript(
            OperatorSelectionTranscriptError::InvalidDecisionEvidence
        )
    );
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert_eq!(problem.undo_values, Vec::<i64>::new());
}

#[test]
fn selector_without_exact_transcript_fails_before_selection_or_domain_mutation() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = LegacyOnlySelector::default();
    let backend = BatchBackend::new(Vec::new());
    let error = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1),
        LnsDecisionEvidenceContext::new("run:legacy-selector", "config:legacy-selector")
            .expect("context"),
        &mut Observer,
    )
    .expect_err("missing exact transcript");
    assert_eq!(
        error,
        constraint_solver_core::LnsRunError::OperatorSelectionTranscript(
            OperatorSelectionTranscriptError::ExactTranscriptUnavailable
        )
    );
    assert_eq!(selector.select_calls, 0);
    assert_eq!(problem.applied_values, Vec::<i64>::new());
    assert_eq!(problem.undo_values, Vec::<i64>::new());
}

fn proposal_mut(
    stream: &mut constraint_solver_core::LnsDecisionStream,
) -> &mut constraint_solver_core::LnsProposalDecisionEvent {
    stream
        .events
        .iter_mut()
        .find_map(|event| {
            if let LnsDecisionEvent::ProposalDecision(proposal) = event {
                Some(proposal.as_mut())
            } else {
                None
            }
        })
        .expect("proposal")
}
