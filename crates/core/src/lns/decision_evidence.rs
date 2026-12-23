// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical proposal-decision and applied-step evidence.

#[path = "decision_evidence/builder.rs"]
mod builder;
#[path = "decision_evidence/capacity.rs"]
mod capacity;
#[path = "decision_evidence/context.rs"]
mod context;
#[path = "decision_evidence/continuation.rs"]
mod continuation;
#[path = "decision_evidence/decode.rs"]
mod decode;
#[path = "decision_evidence/event_access.rs"]
mod event_access;
#[path = "decision_evidence/lifecycle_model.rs"]
mod lifecycle_model;
#[cfg(test)]
#[path = "decision_evidence/lifecycle_replay_tests.rs"]
mod lifecycle_replay_tests;
#[path = "decision_evidence/lifecycle_validation.rs"]
mod lifecycle_validation;
#[path = "decision_evidence/model.rs"]
mod model;
#[path = "decision_evidence/online.rs"]
mod online;
#[path = "decision_evidence/operator_visit.rs"]
mod operator_visit;
#[path = "decision_evidence/predecision.rs"]
mod predecision;
#[path = "decision_evidence/projection.rs"]
mod projection;
#[path = "decision_evidence/proposal_objective_validation.rs"]
mod proposal_objective_validation;
#[path = "decision_evidence/proposal_projection.rs"]
mod proposal_projection;
#[path = "decision_evidence/proposal_validation.rs"]
mod proposal_validation;
#[path = "decision_evidence/refinement_lineage.rs"]
mod refinement_lineage;
#[path = "decision_evidence/refinement_lineage_validation.rs"]
mod refinement_lineage_validation;
#[path = "decision_evidence/refinement_rollback_validation.rs"]
mod refinement_rollback_validation;
#[path = "decision_evidence/sink.rs"]
mod sink;
#[path = "decision_evidence/stream.rs"]
mod stream;
#[path = "decision_evidence/stream_model.rs"]
mod stream_model;
#[path = "decision_evidence/validation.rs"]
mod validation;

pub use capacity::{
    DecisionEvidenceBoundedSelector, LnsDecisionEvidenceCapacity, LnsDecisionEvidenceCapacityError,
};
pub use constraint_solver_model::{
    DOMAIN_EVIDENCE_REF_SCHEMA_VERSION, DomainEvidenceDigest, DomainEvidenceDigestAlgorithm,
    DomainEvidenceDigestEncoding, DomainEvidenceRef, DomainEvidenceRefValidationError,
    ValidatedDomainEvidenceRef,
};
pub use context::{
    LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION, LnsDecisionEvidenceContext,
    LnsDecisionEvidenceContextError, ObjectiveObservationCapture,
};
pub use continuation::{
    PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION, PredecisionContinuationCommitment,
    PredecisionContinuationDigest, PredecisionContinuationError, PredecisionContinuationHead,
    PredecisionContinuationIdentity, PredecisionContinuationInput, PredecisionContinuationPermit,
};
pub use lifecycle_model::{
    DecisionRecordOrdinal, LifecycleReplay, LnsDecisionRunId, RestoreDisposition,
    SearchRunStartedTransition, SearchSource, SearchStateAuthority, SearchStateVisitId,
    SearchStateVisitIdentity, SearchableRestoreKind, SearchableRestoreOutcome,
    SearchableRestoreTransition, TerminalReturnedStateSource, TerminalReturnedStateTransition,
    TrajectoryInstallationTransition, TrialRollbackTransition,
};
pub use model::{
    LNS_DECISION_STREAM_SCHEMA_VERSION, LnsAppliedStepDisposition, LnsAppliedStepEvent,
    LnsArchiveDecisionEvent, LnsBestPromotionEvent, LnsDecisionExecutionContext,
    LnsDecisionStreamError, LnsMeasuredProposalEvaluation, LnsProposalDecisionEvent,
    LnsProposalDecisionIdentity, LnsProposalDisposition, LnsProposalOriginToken,
    LnsStepDecisionEvent, LnsStepDecisionIdentity, LnsStepDecisionOutcome, LnsStepSelectionReason,
    LnsTrajectoryCommitEvent, OperatorVisitSourceRule, VisitContinuityViolation,
};
pub(in crate::lns) use operator_visit::validate_domain_evidence_refs;
pub use operator_visit::{
    OPERATOR_VISIT_EVENT_SCHEMA_VERSION, OperatorSelectionVisitKind,
    OperatorSelectionVisitOccurrence, OperatorVisitEvent, OperatorVisitFailureCode,
    OperatorVisitId, OperatorVisitIneligibleReason, OperatorVisitNoProposalReason,
    OperatorVisitOutcome, OperatorVisitParent, OperatorVisitParentId, OperatorVisitSequence,
    OperatorVisitUnsupportedCode, OperatorVisitValidationError, OperatorVisitWorkExhaustedCode,
    PreRefinementCandidateOccurrence, RefinementPathStep, SearchOperatorRole,
};
pub use predecision::{
    LnsPredecisionEvent, PREDECISION_EVENT_SCHEMA_VERSION, PredecisionConfigurationSelectedEvent,
    PredecisionEventContext, PredecisionEventValidationError, PredecisionNeighborhoodDomainEvent,
    PredecisionOperatorDomainEvent, PredecisionProposalPoolEvent, PredecisionRepairDomainEvent,
    PredecisionRunStartEvent,
};
pub use proposal_objective_validation::LnsProposalObjectiveValidationError;
pub use proposal_validation::{
    LnsProposalDecisionEvidenceField, LnsProposalDecisionIdentityField,
    LnsProposalDecisionScoreRole, LnsProposalDecisionValidationError,
};
pub use refinement_lineage::{
    CONVERGENT_REFINEMENT_ALIAS_SCHEMA_VERSION, PROPOSAL_REFINEMENT_LINEAGE_SCHEMA_VERSION,
    ProposalRefinementLineageEvent, REFINEMENT_LAYER_TRANSITION_SCHEMA_VERSION,
    REFINEMENT_ROLLBACK_BOUNDARY_SCHEMA_VERSION, RefinementLayerTransition, RefinementOutputNode,
    RefinementRollbackBoundary, RefinementVisitDisposition, RefinementVisitTransition,
    RetainedRefinementLineage, UnchangedRefinementOutput,
};
pub use sink::DisabledLnsDecisionEventSink;
pub use stream_model::{LnsDecisionEvent, LnsDecisionStream};

#[expect(
    clippy::redundant_pub_crate,
    reason = "frontdoor consumes these private implementation authorities"
)]
pub(crate) use capacity::preflight as preflight_decision_evidence_capacity;
pub(in crate::lns) use capacity::preflight_with_predecision as preflight_predecision_evidence_capacity;
#[expect(
    clippy::redundant_pub_crate,
    reason = "frontdoor consumes these private implementation authorities"
)]
pub(crate) use online::OnlineDecisionObserver;
