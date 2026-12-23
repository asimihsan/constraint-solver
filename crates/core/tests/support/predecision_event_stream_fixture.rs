// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Authority-backed fixtures for predecision event-stream tests.

#![expect(clippy::expect_used, reason = "test fixtures fail loudly")]
#![allow(
    dead_code,
    missing_docs,
    unreachable_pub,
    reason = "shared integration-test fixture exposes helpers to multiple parity tests"
)]
#![expect(
    clippy::as_conversions,
    clippy::default_trait_access,
    clippy::min_ident_chars,
    clippy::panic,
    clippy::shadow_reuse,
    clippy::wildcard_enum_match_arm,
    reason = "compact fixture helpers mirror the closed wire enum"
)]

use constraint_solver_core::{
    CompletionOracle, DecisionRecordOrdinal, DestroyOperatorKind, DomainClassification,
    DomainDimensionManifest, DomainScope, EvaluationStatus, ExhaustivenessManifest,
    FiniteEnumeratedDimension, FiniteOccurrenceDecision, LnsBuiltRepairStatus, LnsDecisionEvent,
    LnsDecisionExecutionContext, LnsDecisionStream, LnsEvidencePolicyConfig, LnsOperatorAction,
    LnsOperatorId, LnsPredecisionEvent, LnsRepairStatus, LnsStepDecisionEvent,
    LnsStepDecisionIdentity, LnsStepDecisionOutcome, MultiLevelScore, Neighborhood,
    OPERATOR_VISIT_EVENT_SCHEMA_VERSION, OperatorEligibility, OperatorExhaustivenessManifest,
    OperatorRegistry, OperatorSelectionRecord, OperatorSelectionVisitKind,
    OperatorSelectionVisitOccurrence, OperatorVisitEvent, OperatorVisitId,
    OperatorVisitNoProposalReason, OperatorVisitOutcome, OperatorVisitParent,
    PREDECISION_EVENT_SCHEMA_VERSION, PredecisionConfigurationEntry,
    PredecisionConfigurationSelectedEvent, PredecisionConfigurationSelection,
    PredecisionDomainDisposition, PredecisionEventContext, PredecisionFactoredDomain,
    PredecisionNeighborhoodDomainEvent, PredecisionOperatorDomain, PredecisionOperatorDomainEvent,
    PredecisionOperatorEntry, PredecisionProposalPool, PredecisionProposalPoolEvent,
    PredecisionRepairDomainEvent, PredecisionRunStartAuthority, PredecisionRunStartEvent,
    PredecisionSearchConfigurationDomain, PredecisionStateRef, RepairSubproblem, ScoreSchema,
    SearchOperatorRole, SearchRunStartedTransition, SearchStateVisitId, SearchStateVisitIdentity,
    TerminalReturnedStateSource, TerminalReturnedStateTransition,
};

pub const RUN_ID: &str = "run:capture-stream";
pub const CONFIG_ID: &str = "config:capture";

pub fn state() -> PredecisionStateRef {
    state_with_payload(b"capture:canonical-state", coordinate())
}

pub fn state_with_payload(
    payload: &[u8],
    coordinate: LnsStepDecisionIdentity,
) -> PredecisionStateRef {
    PredecisionStateRef::from_canonical_bytes(
        payload,
        "policy:capture",
        "domain:capture",
        SearchStateVisitIdentity {
            run_id: RUN_ID.into(),
            ordinal: SearchStateVisitId::RUN_START,
        },
        coordinate,
    )
    .expect("state fixture validates")
}

pub fn coordinate() -> LnsStepDecisionIdentity {
    LnsStepDecisionIdentity {
        run_id: RUN_ID.into(),
        outer_iteration: 0,
        execution: LnsDecisionExecutionContext::Ordinary,
        phase_instance_ordinal: None,
        trajectory_ordinal: None,
        step_decision_ordinal: 0,
    }
}

fn manifest(operator_id: &str, dimension_id: &str, cardinality: u64) -> ExhaustivenessManifest {
    let operator = LnsOperatorId::from(operator_id);
    ExhaustivenessManifest {
        schema_version: constraint_solver_core::EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "schema:capture".into(),
        operator_registry_identity: "registry:capture".into(),
        model_state_identity: "state:capture".into(),
        configuration_identity: "config:capture".into(),
        work_policy_identity: "work:capture".into(),
        generator_identity: "generator:capture".into(),
        ordering_identity: "ordering:capture".into(),
        deduplication_identity: "dedup:capture".into(),
        proof_checker_identity: "checker:capture".into(),
        sampling_policy_identity: "sampling:capture".into(),
        registry: OperatorRegistry {
            operator_ids: vec![operator.clone()],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id: operator,
            dimensions: vec![DomainDimensionManifest {
                dimension_id: dimension_id.into(),
                classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                    cardinality,
                    value_source_identity: "source:capture".into(),
                }),
            }],
        }],
    }
}

fn certified_domain(
    state: &PredecisionStateRef,
    dimension_id: &str,
    rows: &[PredecisionConfigurationEntry],
) -> PredecisionSearchConfigurationDomain {
    let manifest = manifest("operator:capture", dimension_id, rows.len() as u64);
    let context = constraint_solver_core::OracleValidationContext::for_predecision(
        &manifest,
        state,
        "deterministic:capture",
    )
    .expect("oracle context");
    let outcome = constraint_solver_core::enumerate_finite(
        DomainScope::new("operator:capture", dimension_id).expect("scope"),
        rows.len() as u64,
        rows,
        |row| {
            Ok(FiniteOccurrenceDecision::Candidate {
                fingerprint: serde_json::to_vec(row).expect("row JSON"),
            })
        },
    )
    .expect("enumeration");
    let certificate = CompletionOracle::new()
        .certify_finite(&context, outcome)
        .expect("certificate");
    PredecisionSearchConfigurationDomain::certify_and_seal(
        &CompletionOracle::new(),
        &context,
        certificate,
        state.clone(),
        "ordering:capture",
        rows.to_vec(),
    )
    .expect("configuration domain")
}

pub fn action(id: &str) -> LnsOperatorAction {
    LnsOperatorAction::new(id, DestroyOperatorKind::domain(format!("family:{id}")))
}

pub fn authority(state: &PredecisionStateRef) -> PredecisionRunStartAuthority {
    let configurations = certified_domain(
        state,
        "configuration",
        &[
            PredecisionConfigurationEntry::eligible(0, CONFIG_ID),
            PredecisionConfigurationEntry::eligible(1, "config:alternative"),
        ],
    );
    PredecisionRunStartAuthority {
        state: state.clone(),
        configurations,
    }
}

fn operator_domain(
    state: &PredecisionStateRef,
    selected: &LnsOperatorAction,
) -> PredecisionOperatorDomain {
    let manifest = manifest(selected.operator_id.as_str(), "action", 1);
    let context = constraint_solver_core::OracleValidationContext::for_predecision(
        &manifest,
        state,
        "deterministic:capture",
    )
    .expect("operator context");
    let entries = vec![PredecisionOperatorEntry::eligible(0, selected.clone())];
    let outcome = constraint_solver_core::enumerate_finite(
        DomainScope::new(selected.operator_id.as_str(), "action").expect("scope"),
        1,
        &entries,
        |row| {
            Ok(FiniteOccurrenceDecision::Candidate {
                fingerprint: serde_json::to_vec(row).expect("row JSON"),
            })
        },
    )
    .expect("operator enumeration");
    let certificate = CompletionOracle::new()
        .certify_finite(&context, outcome)
        .expect("operator certificate");
    PredecisionOperatorDomain::certify_and_seal(
        &CompletionOracle::new(),
        &context,
        certificate,
        state.clone(),
        "ordering:capture-operator",
        entries,
    )
    .expect("operator domain")
}

fn factored_domain(
    state: &PredecisionStateRef,
    selected: &LnsOperatorAction,
) -> PredecisionFactoredDomain {
    let manifest = manifest(selected.operator_id.as_str(), "repair", 0);
    let classification = manifest.validate().expect("manifest classification");
    PredecisionFactoredDomain::seal(
        state.clone(),
        selected.clone(),
        manifest,
        classification,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        PredecisionDomainDisposition::Unsupported {
            reason: constraint_solver_core::PredecisionUnsupportedReason::CapabilityUnavailable,
        },
        0,
    )
    .expect("factored domain")
}

fn proposal_pool(state: &PredecisionStateRef) -> PredecisionProposalPool {
    PredecisionProposalPool::seal(
        state.clone(),
        Vec::new(),
        PredecisionDomainDisposition::Empty {
            reason: "no proposals in fixture".into(),
        },
    )
    .expect("proposal pool")
}

fn context(observer_ordinal: u64) -> PredecisionEventContext {
    PredecisionEventContext {
        run_id: RUN_ID.into(),
        branch_id: "branch:root".into(),
        parent_event_ordinal: None,
        visit: SearchStateVisitIdentity {
            run_id: RUN_ID.into(),
            ordinal: SearchStateVisitId::RUN_START,
        },
        policy_id: "policy:capture".into(),
        observer_ordinal,
    }
}

pub fn chain_for_config(config_id: &str) -> Vec<LnsDecisionEvent> {
    let state = state();
    let authority = authority(&state);
    let selection =
        PredecisionConfigurationSelection::new(&authority, config_id).expect("selection authority");
    let selected_action = action("operator:capture");
    let operator = operator_domain(&state, &selected_action);
    let neighborhood = factored_domain(&state, &selected_action);
    let repair = factored_domain(&state, &selected_action);
    let pool = proposal_pool(&state);
    let ctx = |ordinal| context(ordinal);
    vec![
        LnsDecisionEvent::Predecision(Box::new(LnsPredecisionEvent::RunStart(Box::new(
            PredecisionRunStartEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(1),
                context: ctx(1),
                state: state.clone(),
                domain: authority.configurations.clone(),
            },
        )))),
        LnsDecisionEvent::Predecision(Box::new(LnsPredecisionEvent::ConfigurationSelected(
            Box::new(PredecisionConfigurationSelectedEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(2),
                context: ctx(2),
                state: state.clone(),
                domain_digest: authority.configurations.digest().clone(),
                effective_config_id: config_id.into(),
                selection,
            }),
        ))),
        LnsDecisionEvent::Predecision(Box::new(LnsPredecisionEvent::OperatorDomain(Box::new(
            PredecisionOperatorDomainEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(3),
                context: ctx(3),
                state: state.clone(),
                effective_config_id: config_id.into(),
                domain: operator,
            },
        )))),
        LnsDecisionEvent::Predecision(Box::new(LnsPredecisionEvent::NeighborhoodDomain(Box::new(
            PredecisionNeighborhoodDomainEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(4),
                context: ctx(4),
                state: state.clone(),
                effective_config_id: config_id.into(),
                selected_action: selected_action.clone(),
                occurrence: OperatorSelectionVisitOccurrence {
                    kind: OperatorSelectionVisitKind::Selected,
                    selection_ordinal: 0,
                    sweep_round: None,
                    record_index: 0,
                },
                domain: neighborhood,
            },
        )))),
        LnsDecisionEvent::Predecision(Box::new(LnsPredecisionEvent::RepairDomain(Box::new(
            PredecisionRepairDomainEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(5),
                context: ctx(5),
                state: state.clone(),
                effective_config_id: config_id.into(),
                selected_action,
                request_digest: [1; 32],
                domain: repair,
            },
        )))),
        LnsDecisionEvent::Predecision(Box::new(LnsPredecisionEvent::ProposalPool(Box::new(
            PredecisionProposalPoolEvent {
                schema_version: PREDECISION_EVENT_SCHEMA_VERSION,
                record_ordinal: DecisionRecordOrdinal(6),
                context: ctx(6),
                state,
                effective_config_id: config_id.into(),
                selected_action: action("operator:capture"),
                pool,
            },
        )))),
    ]
}

pub fn stream() -> LnsDecisionStream {
    stream_for_config(CONFIG_ID)
}

pub fn stream_for_config(config_id: &str) -> LnsDecisionStream {
    let schema = ScoreSchema::new("capture-stream", 1, ["hard"]).expect("schema");
    let score = MultiLevelScore::from_values(schema, [0])
        .expect("score")
        .evaluated(EvaluationStatus::ModelFeasible);
    let start = SearchRunStartedTransition {
        record_ordinal: DecisionRecordOrdinal(0),
        visit: SearchStateVisitIdentity {
            run_id: RUN_ID.into(),
            ordinal: SearchStateVisitId::RUN_START,
        },
        initial_score: score.clone(),
        initial_fingerprint: None,
    };
    let terminal = TerminalReturnedStateTransition {
        record_ordinal: DecisionRecordOrdinal(9),
        last_searchable_visit: start.visit.clone(),
        source: TerminalReturnedStateSource::RunStart,
        requested_restore_outcome: None,
        compensation_outcome: None,
        returned_score: score.clone(),
        returned_fingerprint: None,
    };
    let source_visit = start.visit.clone();
    let mut events = vec![LnsDecisionEvent::SearchRunStartedTransition(Box::new(
        start,
    ))];
    events.extend(chain_for_config(config_id));
    events.extend(ordinary_join_events(&source_visit, &score));
    events.push(LnsDecisionEvent::TerminalReturnedStateTransition(Box::new(
        terminal,
    )));
    LnsDecisionStream {
        schema_version: constraint_solver_core::LNS_DECISION_STREAM_SCHEMA_VERSION,
        run_id: RUN_ID.into(),
        effective_config_id: config_id.into(),
        objective_observation: Default::default(),
        evidence_policy: LnsEvidencePolicyConfig::default(),
        events,
    }
}

fn ordinary_join_events(
    source_visit: &SearchStateVisitIdentity,
    score: &constraint_solver_core::EvaluatedScore,
) -> [LnsDecisionEvent; 2] {
    let selected_action = action("operator:capture");
    let neighborhood = Neighborhood::new("capture:no-proposal", Vec::new());
    let subproblem = RepairSubproblem::new("capture:no-proposal", Vec::new(), score.clone());
    let step = coordinate();
    let occurrence = OperatorSelectionVisitOccurrence {
        kind: OperatorSelectionVisitKind::Selected,
        selection_ordinal: 0,
        sweep_round: None,
        record_index: 0,
    };
    let parent = OperatorVisitParent::Neighborhood {
        step: step.clone(),
        occurrence,
        selection_record: Box::new(OperatorSelectionRecord {
            operator_id: selected_action.operator_id.clone(),
            eligibility: OperatorEligibility::Eligible,
            static_weight: 1,
            current_weight: 1,
            probability_per_mille: 1_000,
            segment: Default::default(),
            latest_reaction: None,
            ucb: None,
            dirichlet: None,
            selected: true,
        }),
        action: Box::new(selected_action),
        source_visit: source_visit.clone(),
    };
    let visit = OperatorVisitEvent {
        record_ordinal: DecisionRecordOrdinal(8),
        schema_version: OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
        id: OperatorVisitId {
            run_id: RUN_ID.into(),
            parent: parent.parent_id(),
            parent_visit_ordinal: 0,
        },
        role: SearchOperatorRole::NeighborhoodRepair,
        parent,
        outcome: OperatorVisitOutcome::EligibleNoProposal {
            reason: OperatorVisitNoProposalReason::EmptyBatch,
        },
        domain_evidence: Vec::new(),
        pre_lns_work: None,
        refinement_work: None,
    };
    [
        LnsDecisionEvent::StepDecision(Box::new(LnsStepDecisionEvent {
            record_ordinal: DecisionRecordOrdinal(7),
            identity: step,
            neighborhood: Some(neighborhood),
            outcome: LnsStepDecisionOutcome::NoProposal(LnsRepairStatus::built(
                &subproblem,
                LnsBuiltRepairStatus::Unsupported {
                    reason: "fixture has no proposals".into(),
                },
            )),
        })),
        LnsDecisionEvent::OperatorVisit(Box::new(visit)),
    ]
}

pub fn renumber(stream: &mut LnsDecisionStream) {
    for (ordinal, event) in stream.events.iter_mut().enumerate() {
        let ordinal = DecisionRecordOrdinal(ordinal as u64);
        match event {
            LnsDecisionEvent::Predecision(record) => match record.as_mut() {
                LnsPredecisionEvent::RunStart(r) => r.record_ordinal = ordinal,
                LnsPredecisionEvent::ConfigurationSelected(r) => r.record_ordinal = ordinal,
                LnsPredecisionEvent::OperatorDomain(r) => r.record_ordinal = ordinal,
                LnsPredecisionEvent::NeighborhoodDomain(r) => r.record_ordinal = ordinal,
                LnsPredecisionEvent::RepairDomain(r) => r.record_ordinal = ordinal,
                LnsPredecisionEvent::ProposalPool(r) => r.record_ordinal = ordinal,
            },
            LnsDecisionEvent::SearchRunStartedTransition(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::OperatorVisit(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::PreLnsSelectionTransition(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::ProposalRefinementLineage(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::TrialRollbackTransition(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::StepDecision(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::ProposalDecision(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::AppliedStateTransition(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::BestPromotion(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::TrajectoryCommit(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::TrajectoryInstallationTransition(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::ArchiveAction(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::SearchableRestoreTransition(r) => r.record_ordinal = ordinal,
            LnsDecisionEvent::TerminalReturnedStateTransition(r) => r.record_ordinal = ordinal,
        }
    }
}

pub fn predecision_mut(event: &mut LnsDecisionEvent) -> Option<&mut LnsPredecisionEvent> {
    match event {
        LnsDecisionEvent::Predecision(record) => Some(record.as_mut()),
        _ => None,
    }
}

pub fn event_context_mut(event: &mut LnsDecisionEvent) -> &mut PredecisionEventContext {
    match event {
        LnsDecisionEvent::Predecision(record) => match record.as_mut() {
            LnsPredecisionEvent::RunStart(r) => &mut r.context,
            LnsPredecisionEvent::ConfigurationSelected(r) => &mut r.context,
            LnsPredecisionEvent::OperatorDomain(r) => &mut r.context,
            LnsPredecisionEvent::NeighborhoodDomain(r) => &mut r.context,
            LnsPredecisionEvent::RepairDomain(r) => &mut r.context,
            LnsPredecisionEvent::ProposalPool(r) => &mut r.context,
        },
        _ => panic!("not a predecision event"),
    }
}
