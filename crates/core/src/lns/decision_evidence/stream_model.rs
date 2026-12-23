// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical decision stream envelope and closed record variants.

use serde::{Deserialize, Serialize};

use super::model::{
    LnsAppliedStepEvent, LnsArchiveDecisionEvent, LnsBestPromotionEvent, LnsProposalDecisionEvent,
    LnsStepDecisionEvent, LnsTrajectoryCommitEvent,
};
use super::{
    LnsPredecisionEvent, OperatorVisitEvent, ProposalRefinementLineageEvent,
    SearchRunStartedTransition, SearchableRestoreTransition, TerminalReturnedStateTransition,
    TrajectoryInstallationTransition, TrialRollbackTransition,
};

/// One record in canonical execution order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", content = "record", rename_all = "kebab-case")]
pub enum LnsDecisionEvent {
    /// A domain available before one solver choice.
    Predecision(Box<LnsPredecisionEvent>),
    /// First and unique evidence-run entry-state anchor.
    SearchRunStartedTransition(Box<SearchRunStartedTransition>),
    /// One exact configured or selector-owned operator invocation.
    OperatorVisit(Box<OperatorVisitEvent>),
    /// One pre-LNS visit selection and optional coherent-state transition.
    PreLnsSelectionTransition(Box<crate::PreLnsSelectionTransition>),
    /// Final retained refinement paths and discarded convergence aliases.
    ProposalRefinementLineage(Box<ProposalRefinementLineageEvent>),
    /// Successful reversible trial rollback.
    TrialRollbackTransition(Box<TrialRollbackTransition>),
    /// Pre-proposal step decision.
    StepDecision(Box<LnsStepDecisionEvent>),
    /// Final concrete proposal decision.
    ProposalDecision(Box<LnsProposalDecisionEvent>),
    /// Selected and applied proposal.
    AppliedStateTransition(Box<LnsAppliedStepEvent>),
    /// Live best-so-far promotion.
    BestPromotion(Box<LnsBestPromotionEvent>),
    /// Winning speculative trajectory installation.
    TrajectoryCommit(Box<LnsTrajectoryCommitEvent>),
    /// Installation of a winning trajectory into live search.
    TrajectoryInstallationTransition(Box<TrajectoryInstallationTransition>),
    /// Archive action after the owning step or trajectory commit.
    ArchiveAction(Box<LnsArchiveDecisionEvent>),
    /// Searchable restore attempt and its explicit outcome.
    SearchableRestoreTransition(Box<SearchableRestoreTransition>),
    /// Terminal returned-state resolution; always the final record.
    TerminalReturnedStateTransition(Box<TerminalReturnedStateTransition>),
}

/// Solver-owned canonical decision stream.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsDecisionStream {
    /// Stream schema version.
    pub schema_version: u32,
    /// Caller-owned deterministic run identity.
    pub run_id: String,
    /// Caller-owned effective-configuration identity.
    pub effective_config_id: String,
    /// Exact objective contract used by proposal evidence; omitted when disabled.
    #[serde(
        default,
        skip_serializing_if = "super::ObjectiveObservationCapture::is_disabled"
    )]
    pub objective_observation: super::ObjectiveObservationCapture,
    /// Exact configured maxima used to validate caller-owned evidence references.
    pub evidence_policy: crate::LnsEvidencePolicyConfig,
    /// Typed records in canonical execution and intra-decision order.
    pub events: Vec<LnsDecisionEvent>,
}
