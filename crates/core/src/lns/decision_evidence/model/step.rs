// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Step-decision identities and outcomes.

use serde::{Deserialize, Serialize};

use crate::lns::{LnsRepairStatus, Neighborhood};

use super::super::lifecycle_model::{DecisionRecordOrdinal, SearchStateVisitIdentity};
use super::LnsStepDecisionIdentity;

/// Which parent lifecycle rule rejected an operator visit's declared source.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorVisitSourceRule {
    /// A pre-LNS visit must be the first step and name the live state.
    PreLnsMustBeFirstAndLive,
    /// A neighborhood visit names a step that never issued a step decision.
    NeighborhoodStepNeverDecided,
    /// A neighborhood visit's source differs from the one its step recorded.
    NeighborhoodSourceDiffersFromStep {
        /// The step whose recorded source was contradicted.
        step: Box<LnsStepDecisionIdentity>,
        /// The source recorded when the step issued its decision.
        recorded: SearchStateVisitIdentity,
        /// The source the operator visit declared.
        observed: SearchStateVisitIdentity,
    },
    /// A refinement visit must follow an active step on the current trajectory.
    ProposalRefinementMustFollowActiveStep,
}

/// Outcome at the pre-proposal decision seam.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsStepDecisionOutcome {
    /// Exact operator visits were evaluated before repair realization.
    OperatorVisitsEvaluated,
    /// Exact operator visits completed without selecting repair work.
    NoOperatorProposal,
    /// Concrete repair proposals followed.
    ProposalsEvaluated,
    /// Repair completed without a proposal.
    NoProposal(LnsRepairStatus),
    /// No operator/neighborhood was eligible.
    Ineligible,
    /// An accepted exploration prefix had no eligible continuation.
    NoContinuation,
}

/// Pre-proposal eligibility/generation/repair-attempt event.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsStepDecisionEvent {
    /// Gap-free online record ordinal.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Canonical decision identity.
    pub identity: LnsStepDecisionIdentity,
    /// Generated neighborhood, absent when none was eligible.
    pub neighborhood: Option<Neighborhood>,
    /// Terminal pre-proposal outcome.
    pub outcome: LnsStepDecisionOutcome,
}
