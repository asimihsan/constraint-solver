// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Proposal-local objective binding and wire-shape contracts.

#![expect(
    clippy::shadow_unrelated,
    clippy::wildcard_enum_match_arm,
    reason = "malformed-stream tests repeatedly select and mutate the one proposal variant"
)]

use super::*;
use crate::capacity_contracts::{ScriptedEvaluator, objective_context};
use constraint_solver_core::{
    CheckerStatus, CompletedLnsAblationRun, DecisionEvidenceBoundedSelector, LnsAblationMode,
    LnsAblationNeighborhoodSet, LnsAblationRunRecord, LnsDecisionStreamError, LnsOperatorAction,
    LnsOperatorId, LnsProposalDisposition, LnsProposalObjectiveValidationError,
    LnsUsefulnessMetrics, ObjectiveObservationRole, ObjectiveOwnerKey,
    ObjectiveOwnershipDeclaration, ObservabilityMissingReason, ObservedValue,
    OperatorSelectionDebugMode, OperatorSelectionEvidence, OperatorSelectionPolicyKind,
    OwnedObjectiveDelta, ProposalRealizationBound, RepairPoolBoundCapability, RepairPoolOptions,
    RunMetadata, RunTier, SelectorId, lns::run_lns_with_decision_and_objective_evidence,
};

fn enabled_stream() -> LnsDecisionStream {
    let (mut problem, mut selector, backend, options) = fixture();
    let mut evaluator = ScriptedEvaluator::valid();
    run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        objective_context("run:proposal-objectives"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect("objective-aware run")
    .decision_stream
    .expect("decision stream")
}

#[test]
fn enabled_proposals_bind_current_candidate_and_best_exactly_once() {
    let stream = enabled_stream();

    for proposal in stream.proposal_decisions() {
        let roles = proposal
            .objective_bindings()
            .iter()
            .map(|binding| binding.role)
            .collect::<Vec<_>>();
        assert_eq!(
            roles,
            vec![
                ObjectiveObservationRole::Current,
                ObjectiveObservationRole::Candidate,
                ObjectiveObservationRole::BestSoFar,
            ]
        );
        assert_eq!(proposal.owned_objective_deltas(), []);
        proposal.validate().expect("valid objective proposal");
    }
}

#[test]
fn disabled_proposals_omit_objective_fields_from_json() {
    let (mut problem, mut selector, backend, options) = fixture();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:no-objectives", "config:no-objectives")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("ordinary run");
    let stream = report.decision_stream.expect("decision stream");
    let stream_value = serde_json::to_value(&stream).expect("serialize stream");
    assert!(stream_value.get("objective_observation").is_none());
    for proposal in stream.proposal_decisions() {
        let value = serde_json::to_value(proposal).expect("serialize proposal");
        let measured = &value["evaluation"]["evaluated"];
        assert!(measured.is_object(), "fixture contains measured proposals");
        assert!(measured.get("objective_bindings").is_none());
        assert!(measured.get("owned_objective_deltas").is_none());
    }
}

#[test]
fn enabled_stale_proposal_retains_no_unattempted_measurement() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["stale"]);
    let backend = BatchBackend::new(vec![(
        "stale",
        vec![CandidateSpec::new("candidate:stale", 0, 0).with_fingerprint("focus:other")],
    )]);
    let mut evaluator = ScriptedEvaluator::valid();
    let report = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1),
        objective_context("run:stale-objectives"),
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect("stale objective run");
    let stream = report.decision_stream.expect("stream");
    let proposal = stream.proposal_decisions().next().expect("stale proposal");
    assert_eq!(proposal.disposition, LnsProposalDisposition::Stale);
    assert_eq!(proposal.objective_bindings(), []);
    assert!(matches!(
        proposal.evaluation,
        constraint_solver_core::TrialMeasurement::NotEvaluated
    ));
    assert_eq!(proposal.owned_objective_deltas(), []);
    stream.validate().expect("valid stale objective stream");
}

#[test]
fn cross_validation_rejects_binding_and_attribution_tampering() {
    let mut invalid_binding = enabled_stream();
    let proposal = invalid_binding
        .events
        .iter_mut()
        .find_map(|event| match event {
            constraint_solver_core::LnsDecisionEvent::ProposalDecision(proposal) => Some(proposal),
            _ => None,
        })
        .expect("proposal");
    proposal
        .evaluation
        .measured_mut()
        .expect("measured proposal")
        .objective_bindings[0]
        .snapshot
        .observations[0]
        .normalized_value += 1;
    assert!(matches!(
        invalid_binding.validate(),
        Err(LnsDecisionStreamError::InvalidProposalObjectiveEvidence {
            source: LnsProposalObjectiveValidationError::InvalidBinding { .. }
        })
    ));

    let mut invalid_delta = enabled_stream();
    let proposal = invalid_delta
        .events
        .iter_mut()
        .find_map(|event| match event {
            constraint_solver_core::LnsDecisionEvent::ProposalDecision(proposal) => Some(proposal),
            _ => None,
        })
        .expect("proposal");
    proposal
        .evaluation
        .measured_mut()
        .expect("measured proposal")
        .owned_objective_deltas
        .push(OwnedObjectiveDelta {
            component_id: "hard".into(),
            delta: -1,
            matched_owners: vec![ObjectiveOwnerKey::CanonicalAction(LnsOperatorId::from(
                "operator:forged",
            ))],
        });
    let invalid_delta_error = invalid_delta.validate();
    assert!(
        matches!(
            invalid_delta_error,
            Err(LnsDecisionStreamError::InvalidProposalObjectiveEvidence {
                source: LnsProposalObjectiveValidationError::DeltaMismatch
            })
        ),
        "unexpected validation result: {invalid_delta_error:?}"
    );
}

#[test]
fn ablation_projects_rejected_unselected_and_selected_vectors_exactly_once() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = ExactOwnedSelector;
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![
            CandidateSpec::new("candidate:rejected", 11, 0),
            CandidateSpec::new("candidate:unselected", 5, 0),
            CandidateSpec::new("candidate:selected", 0, 10),
        ],
    )]);
    let mut contract = capacity_contracts::objective_contract();
    contract.ownership = vec![ObjectiveOwnershipDeclaration {
        owner: ObjectiveOwnerKey::CanonicalAction(LnsOperatorId::from("operator:pool")),
        component_id: "hard".into(),
    }];
    let context = LnsDecisionEvidenceContext::new("run:ablation-owned", "config:owned")
        .expect("context")
        .with_objective_observation_contract(contract)
        .expect("contract");
    let mut evaluator = ScriptedEvaluator::valid();
    let report = run_lns_with_decision_and_objective_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1),
        context,
        &mut evaluator,
        &mut RecordingObserver::default(),
    )
    .expect("owned objective run");
    let stream = report.decision_stream.as_ref().expect("stream");
    assert_eq!(
        stream
            .proposal_decisions()
            .map(|proposal| proposal.disposition)
            .collect::<Vec<_>>(),
        vec![
            LnsProposalDisposition::AcceptanceRejected,
            LnsProposalDisposition::AcceptedUnselected,
            LnsProposalDisposition::SelectedApplied,
        ]
    );

    let row = LnsAblationRunRecord::completed(CompletedLnsAblationRun {
        run: RunMetadata::new("ablation", "owned", "hash:owned", 17, RunTier::Quick),
        fixture: "fixture:owned".into(),
        mode: LnsAblationMode::CpLns {
            neighborhoods: LnsAblationNeighborhoodSet::One,
            destroy_size: None,
        },
        budget_contract: "budget:owned".into(),
        checker_contract: "checker:owned".into(),
        checker_status: CheckerStatus::Valid,
        domain_score: report.best_score.clone(),
        backend_estimate: ObservedValue::unavailable(
            ObservabilityMissingReason::BackendDidNotReport,
        ),
        metrics: LnsUsefulnessMetrics::unavailable(),
    })
    .with_owned_objective_deltas_from_stream(stream)
    .expect("exact ablation projection");

    let expected = stream
        .proposal_decisions()
        .flat_map(|proposal| {
            proposal
                .owned_objective_deltas()
                .iter()
                .map(move |delta| (proposal.identity.clone(), delta.clone()))
        })
        .collect::<Vec<_>>();
    assert_eq!(row.owned_objective_deltas.len(), expected.len());
    assert_eq!(row.owned_objective_deltas.len(), 3);
    for (projected, (proposal, delta)) in row.owned_objective_deltas.iter().zip(expected) {
        assert_eq!(projected.run_id, stream.run_id);
        assert_eq!(projected.proposal, proposal);
        assert_eq!(projected.component_id, delta.component_id);
        assert_eq!(projected.delta, delta.delta);
        assert_eq!(projected.matched_owners, delta.matched_owners);
    }
}

struct ExactOwnedSelector;

impl constraint_solver_core::NeighborhoodSelector<MultiRepairProblem> for ExactOwnedSelector {
    fn selector_id(&self) -> &str {
        "selector:exact"
    }

    fn repair_pool_bound_capability(&self) -> RepairPoolBoundCapability {
        RepairPoolBoundCapability::Explicit(
            std::num::NonZeroUsize::new(3).expect("nonzero pool bound"),
        )
    }

    fn select(
        &mut self,
        _problem: &MultiRepairProblem,
        _iteration: u64,
        _seed: u64,
    ) -> Option<constraint_solver_core::Neighborhood> {
        Some(owned_neighborhood())
    }
}

impl DecisionEvidenceBoundedSelector<MultiRepairProblem> for ExactOwnedSelector {
    fn decision_evidence_proposal_bound(
        &self,
        _options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, constraint_solver_core::ProposalRealizationBoundError>
    {
        Ok(ProposalRealizationBound {
            max_realized_proposals: 3,
            max_operator_visits: 1,
        })
    }

    fn select_with_decision_evidence(
        &mut self,
        _problem: &MultiRepairProblem,
        iteration: u64,
        _seed: u64,
    ) -> Result<
        constraint_solver_core::OperatorSelectionAttemptResult,
        constraint_solver_core::OperatorSelectionTranscriptError,
    > {
        let mut result = crate::exact_single_selector::select_result(
            Some(owned_neighborhood()),
            "selector:exact",
            iteration,
        );
        result.transcript.attempts[0].action.repair_pool = Some(RepairPoolOptions::up_to(
            std::num::NonZeroUsize::new(3).expect("nonzero pool size"),
        ));
        Ok(result)
    }
}

fn owned_neighborhood() -> constraint_solver_core::Neighborhood {
    let mut action = LnsOperatorAction::new(
        "operator:pool",
        constraint_solver_core::DestroyOperatorKind::selector("selector:exact"),
    );
    action.repair_pool = Some(RepairPoolOptions::up_to(
        std::num::NonZeroUsize::new(3).expect("nonzero pool size"),
    ));
    constraint_solver_core::Neighborhood::new("pool", vec!["entity:focus".into()])
        .with_operator_selection(OperatorSelectionEvidence {
            selector_id: SelectorId::from("selector:exact"),
            policy: OperatorSelectionPolicyKind::RoundRobin,
            debug_mode: OperatorSelectionDebugMode::None,
            iteration: 0,
            selected_action: action,
            selected_record_index: 0,
            eligible_count: 1,
            ineligible_count: 0,
            selected_weight: 1,
            selected_probability_per_mille: 1_000,
            rng: None,
            ucb_scheme: None,
            ucb_epsilon_floor: None,
            dirichlet_scheme: None,
            dirichlet_decision: None,
            records: Vec::new(),
        })
}
