// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator-selection data records.

pub use constraint_solver_model::OperatorIneligibilityReason;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    CpSolveBudget, LnsOperatorId, RepairConfigId, RepairMode, RepairOperatorId, RepairPoolOptions,
    RngEvidence, SelectorId,
};

use super::super::{DestroySeverity, NeighborhoodSizeBucket, OperatorCreditAssignment};
use super::dirichlet_selection::{DirichletArmSample, DirichletDecisionEvidence};
use super::policy::{OperatorSelectionDebugMode, OperatorSelectionPolicyKind};
use super::segment::{OperatorRewardReaction, OperatorSegmentEvidence};
use super::ucb::UcbArmEvidence;

/// Solver-neutral destroy or neighborhood family used by an operator action.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DestroyOperatorKind {
    /// A direct neighborhood selector identified the repair scope.
    Selector {
        /// Stable selector ID.
        selector_id: SelectorId,
    },
    /// A sampled neighborhood family and optional sampler produced the scope.
    SamplingFamily {
        /// Destroy/operator family that generated the sampled neighborhood.
        destroy_family: SelectorId,
        /// Sampler that produced the sampled neighborhood.
        producer_sampler: Option<SelectorId>,
    },
    /// Domain-specific destroy family named by a stable ID.
    Domain {
        /// Stable domain-owned destroy family ID.
        family_id: SelectorId,
    },
}

impl DestroyOperatorKind {
    /// Creates a direct-selector destroy family.
    #[must_use]
    pub fn selector(selector_id: impl Into<SelectorId>) -> Self {
        Self::Selector {
            selector_id: selector_id.into(),
        }
    }

    /// Creates a domain-owned destroy family.
    #[must_use]
    pub fn domain(family_id: impl Into<SelectorId>) -> Self {
        Self::Domain {
            family_id: family_id.into(),
        }
    }

    /// Returns the stable family ID that should match reward-credit rows.
    #[must_use]
    pub const fn family_id(&self) -> &SelectorId {
        match self {
            Self::Selector { selector_id } => selector_id,
            Self::SamplingFamily { destroy_family, .. } => destroy_family,
            Self::Domain { family_id } => family_id,
        }
    }
}

/// Generic action selected by an LNS operator portfolio.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, bon::Builder)]
#[builder(on(String, into))]
pub struct LnsOperatorAction {
    /// Stable action ID used in reports and reward joins.
    #[builder(with = |operator_id: impl Into<LnsOperatorId>| operator_id.into())]
    pub operator_id: LnsOperatorId,
    /// Destroy or neighborhood family.
    pub destroy: DestroyOperatorKind,
    /// Solver-neutral repair operator family.
    #[builder(default = RepairOperatorId::from("repair:default"))]
    pub repair_operator_id: RepairOperatorId,
    /// Solver-neutral repair configuration.
    #[builder(default = RepairConfigId::from("repair-config:default"))]
    pub repair_config_id: RepairConfigId,
    /// Coarse size bucket selected by policy, when known before repair.
    pub size_bucket: Option<NeighborhoodSizeBucket>,
    /// Coarse destroy severity selected by policy, when known before repair.
    pub destroy_severity: Option<DestroySeverity>,
    /// Requested repair mode, when this action fixes it.
    pub repair_mode: Option<RepairMode>,
    /// Requested repair budget, when this action fixes it.
    pub repair_budget: Option<CpSolveBudget>,
    /// Requested repair-candidate pool, when this action fixes it.
    pub repair_pool: Option<RepairPoolOptions>,
}

/// Intrinsic identity failure for one complete operator action.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum LnsOperatorActionValidationError {
    /// The stable action identity is blank.
    #[error("LNS operator action ID must not be blank")]
    EmptyOperatorId,
    /// The destroy-family identity is blank.
    #[error("LNS operator destroy-family ID must not be blank")]
    EmptyDestroyFamilyId,
    /// The repair-operator identity is blank.
    #[error("LNS operator repair-operator ID must not be blank")]
    EmptyRepairOperatorId,
    /// The repair-configuration identity is blank.
    #[error("LNS operator repair-configuration ID must not be blank")]
    EmptyRepairConfigId,
}

impl LnsOperatorAction {
    /// Creates an action from its required identity and destroy family.
    #[must_use]
    pub fn new(operator_id: impl Into<LnsOperatorId>, destroy: DestroyOperatorKind) -> Self {
        Self {
            operator_id: operator_id.into(),
            destroy,
            repair_operator_id: RepairOperatorId::from("repair:default"),
            repair_config_id: RepairConfigId::from("repair-config:default"),
            size_bucket: None,
            destroy_severity: None,
            repair_mode: None,
            repair_budget: None,
            repair_pool: None,
        }
    }

    /// Validates the complete identity required at every action boundary.
    pub fn validate(&self) -> Result<(), LnsOperatorActionValidationError> {
        if self.operator_id.as_str().trim().is_empty() {
            return Err(LnsOperatorActionValidationError::EmptyOperatorId);
        }
        if self.destroy.family_id().as_str().trim().is_empty() {
            return Err(LnsOperatorActionValidationError::EmptyDestroyFamilyId);
        }
        if self.repair_operator_id.as_str().trim().is_empty() {
            return Err(LnsOperatorActionValidationError::EmptyRepairOperatorId);
        }
        if self.repair_config_id.as_str().trim().is_empty() {
            return Err(LnsOperatorActionValidationError::EmptyRepairConfigId);
        }
        Ok(())
    }

    /// Returns whether a reward-credit row can update this action.
    #[must_use]
    pub fn matches_credit(&self, credit: &OperatorCreditAssignment) -> bool {
        self.matches_selector_or_family(credit)
            && optional_matches(self.size_bucket, credit.size_bucket)
            && optional_matches(self.destroy_severity, credit.destroy_severity)
            && optional_matches(self.repair_mode, credit.repair_mode)
            && optional_matches(self.repair_budget, credit.repair_budget)
            && self.matches_producer_sampler(credit)
            && optional_matches(
                Some(&self.repair_operator_id),
                credit.repair_operator_id.as_ref(),
            )
            && optional_matches(
                Some(&self.repair_config_id),
                credit.repair_config_id.as_ref(),
            )
            && self.matches_repair_pool(credit.requested_repair_candidate_count)
    }

    fn matches_selector_or_family(&self, credit: &OperatorCreditAssignment) -> bool {
        let action_id = self.operator_id.as_str();
        let family_id = self.destroy.family_id().as_str();
        credit
            .selector_id
            .as_ref()
            .is_some_and(|id| id.as_str() == action_id || id.as_str() == family_id)
            || credit
                .destroy_family
                .as_ref()
                .is_some_and(|id| id.as_str() == action_id || id.as_str() == family_id)
    }

    fn matches_repair_pool(&self, count: Option<usize>) -> bool {
        self.repair_pool
            .map(RepairPoolOptions::max_candidate_count)
            .is_none_or(|requested| count.is_none_or(|actual| actual == requested))
    }

    fn matches_producer_sampler(&self, credit: &OperatorCreditAssignment) -> bool {
        match &self.destroy {
            DestroyOperatorKind::SamplingFamily {
                producer_sampler, ..
            } => optional_matches(producer_sampler.as_ref(), credit.producer_sampler.as_ref()),
            DestroyOperatorKind::Selector { .. } | DestroyOperatorKind::Domain { .. } => true,
        }
    }
}

fn optional_matches<T: Eq>(expected: Option<T>, actual: Option<T>) -> bool {
    expected.is_none_or(|value| actual.is_none_or(|actual_value| actual_value == value))
}

/// Why an action was or was not eligible for one selection decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorEligibility {
    /// Action was eligible for selection.
    Eligible,
    /// Action was skipped with a typed reason.
    Ineligible {
        /// Typed ineligibility reason.
        reason: OperatorIneligibilityReason,
    },
}

impl OperatorEligibility {
    /// Returns true if this record is eligible.
    #[must_use]
    pub const fn is_eligible(&self) -> bool {
        matches!(self, Self::Eligible)
    }
}

/// Per-action row recorded for one operator-selection decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorSelectionRecord {
    /// Operator action ID.
    pub operator_id: LnsOperatorId,
    /// Eligibility for this decision.
    pub eligibility: OperatorEligibility,
    /// Static baseline weight.
    pub static_weight: u32,
    /// Current adaptive weight.
    pub current_weight: u32,
    /// Effective selection probability in per-mille.
    pub probability_per_mille: u16,
    /// Current reward segment evidence.
    pub segment: OperatorSegmentEvidence,
    /// Latest completed segment reaction for this action.
    pub latest_reaction: Option<OperatorRewardReaction>,
    /// Retained UCB arm state and score when the effective policy is UCB.
    pub ucb: Option<UcbArmEvidence>,
    /// Sampled `(Num, Den)` rational pair for this arm when the effective
    /// policy is `dirichlet-ts/v1` and this arm was sampled (eligible and past
    /// cold start); absent otherwise so non-Dirichlet payloads stay
    /// byte-identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirichlet: Option<DirichletArmSample>,
    /// Whether this action was selected.
    pub selected: bool,
}

/// Typed evidence for one operator-selection decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorSelectionEvidence {
    /// Portfolio selector ID.
    pub selector_id: SelectorId,
    /// Effective policy after debug overrides.
    pub policy: OperatorSelectionPolicyKind,
    /// Debug override used for this decision.
    pub debug_mode: OperatorSelectionDebugMode,
    /// LNS iteration.
    pub iteration: u64,
    /// Selected action, retained once so repair allocation stays executable.
    pub selected_action: LnsOperatorAction,
    /// Selected row index inside [`Self::records`].
    pub selected_record_index: u64,
    /// Number of eligible actions.
    pub eligible_count: usize,
    /// Number of ineligible actions.
    pub ineligible_count: usize,
    /// Weight used for the selected action.
    pub selected_weight: u32,
    /// Effective selection probability for the selected action.
    pub selected_probability_per_mille: u16,
    /// RNG stream that drove randomized selection or tie-breaking.
    pub rng: Option<RngEvidence>,
    /// Scoring-scheme label when discounted (`integer-ucb-log2/v2`) UCB
    /// scored this decision; absent on the exact v1 path so v1 payloads stay
    /// byte-identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ucb_scheme: Option<String>,
    /// Epsilon-floor draw for this decision; present only when the UCB
    /// policy configures a nonzero `epsilon_floor_per_mille`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ucb_epsilon_floor: Option<super::ucb_discounted::UcbEpsilonFloorEvidence>,
    /// Scheme label when `dirichlet-ts/v1` drove this decision; absent on every
    /// other policy so their evidence payloads stay byte-identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirichlet_scheme: Option<String>,
    /// Per-decision Dirichlet sampler evidence (RNG words, rejection counts,
    /// normal-cache state); present only when a `dirichlet-ts/v1` decision
    /// actually sampled (not a cold-start decision).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirichlet_decision: Option<DirichletDecisionEvidence>,
    /// Decision rows in stable registration order.
    pub records: Vec<OperatorSelectionRecord>,
}

impl OperatorSelectionEvidence {
    /// Returns the selected action.
    #[must_use]
    pub const fn selected_action(&self) -> &LnsOperatorAction {
        &self.selected_action
    }
}
