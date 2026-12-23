// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Checked proposal-realization bounds for finalized operator portfolios.

use std::{collections::BTreeSet, num::NonZeroUsize};

use serde::{Deserialize, Serialize};

use crate::{
    LnsOperatorId, LnsOptions, RepairConfigId, RepairPoolBoundCapability, RepairPoolOptions,
};

use super::OperatorSelectionSlot;

/// Checked inclusive upper bound on repair-pool candidates whose domain
/// apply/evaluate path may run during one LNS run.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProposalRealizationBound {
    /// Maximum realized proposals. Seed states and zero-candidate attempts are excluded.
    pub max_realized_proposals: u64,
    /// Maximum exact selector-slot invocations, including zero-proposal attempts.
    pub max_operator_visits: u64,
}

/// Stable checked-arithmetic operation identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProposalBoundArithmeticOperation {
    /// Checked addition.
    Add,
    /// Checked multiplication.
    Multiply,
}

/// Stable checked-bound failure.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProposalRealizationBoundError {
    /// A selector has no registered actions.
    #[error("operator portfolio is empty")]
    EmptyPortfolio,
    /// A child selector has no immutable repair-pool-width contract.
    #[error("action {action_id} uses unsupported dynamic repair-pool selector {selector_id}")]
    UnsupportedDynamicRepairPool {
        /// Stable action identity.
        action_id: LnsOperatorId,
        /// Stable child selector identity.
        selector_id: String,
    },
    /// A native `usize` source width cannot be represented canonically as `u64`.
    #[error("action {action_id} repair-pool width exceeds canonical u64")]
    SourceWidthExceedsU64 {
        /// Stable action identity; the target-specific source value is deliberately omitted.
        action_id: LnsOperatorId,
    },
    /// A registered action has no stable repair-configuration identity.
    #[error("action {action_id} at index {index} has an empty repair-config identity")]
    EmptyRepairConfigIdentity {
        /// Registration-order action index.
        index: u64,
        /// Stable action identity.
        action_id: LnsOperatorId,
    },
    /// Checked canonical arithmetic overflowed.
    #[error("proposal-bound {operation:?} overflow for {left} and {right}")]
    ArithmeticOverflow {
        /// Operation that overflowed.
        operation: ProposalBoundArithmeticOperation,
        /// Left canonical operand.
        left: u64,
        /// Right canonical operand.
        right: u64,
    },
}

/// Opaque validated selector-owned authority used by the pure calculator.
///
/// Its contents are immutable and its constructors are private. Serialized
/// evidence is represented by [`ProposalBoundProjectionEvidence`] and cannot
/// be converted back into this authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProposalBoundProjection {
    actions: Vec<ProjectedAction>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ProjectedAction {
    action_id: LnsOperatorId,
    repair_config_id: RepairConfigId,
    max_candidates: u64,
}

impl ProposalBoundProjection {
    pub(super) fn from_slots<P>(
        slots: &[OperatorSelectionSlot<P>],
    ) -> Result<Self, ProposalRealizationBoundError> {
        if slots.is_empty() {
            return Err(ProposalRealizationBoundError::EmptyPortfolio);
        }
        u64::try_from(slots.len()).map_err(|_conversion_error| {
            ProposalRealizationBoundError::ArithmeticOverflow {
                operation: ProposalBoundArithmeticOperation::Add,
                left: u64::MAX,
                right: 1,
            }
        })?;
        let actions = slots
            .iter()
            .enumerate()
            .map(|(index, slot)| projected_action(index, slot))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { actions })
    }

    /// Returns a distinct untrusted serializable evidence record.
    #[must_use]
    pub fn evidence(&self) -> ProposalBoundProjectionEvidence {
        ProposalBoundProjectionEvidence {
            registered_action_count: u64::try_from(self.actions.len()).unwrap_or(u64::MAX),
            actions: self
                .actions
                .iter()
                .map(|action| ProposalBoundProjectionRecord {
                    action_id: action.action_id.clone(),
                    repair_config_id: action.repair_config_id.clone(),
                    max_candidates: action.max_candidates,
                })
                .collect(),
        }
    }

    /// Purely calculates the inclusive per-run bound from this validated
    /// projection and complete finalized LNS options.
    pub fn proposal_realization_bound(
        &self,
        options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        calculate_proposal_realization_bound(self, options)
    }
}

fn projected_action<P>(
    index: usize,
    slot: &OperatorSelectionSlot<P>,
) -> Result<ProjectedAction, ProposalRealizationBoundError> {
    let action = slot.action();
    if action.repair_config_id.as_str().is_empty() {
        return Err(ProposalRealizationBoundError::EmptyRepairConfigIdentity {
            index: u64::try_from(index).unwrap_or(u64::MAX),
            action_id: action.operator_id.clone(),
        });
    }
    let width = match action.repair_pool {
        Some(explicit) => explicit.max_candidates,
        None => match slot.repair_pool_bound_capability() {
            RepairPoolBoundCapability::UsesDefault => RepairPoolOptions::default().max_candidates,
            RepairPoolBoundCapability::Explicit(explicit) => explicit,
            RepairPoolBoundCapability::UnsupportedDynamicRepairPool => {
                return Err(
                    ProposalRealizationBoundError::UnsupportedDynamicRepairPool {
                        action_id: action.operator_id.clone(),
                        selector_id: slot.selector_id().to_owned(),
                    },
                );
            }
        },
    };
    Ok(ProjectedAction {
        action_id: action.operator_id.clone(),
        repair_config_id: action.repair_config_id.clone(),
        max_candidates: canonical_width(action.operator_id.clone(), width)?,
    })
}

fn canonical_width(
    action_id: LnsOperatorId,
    width: NonZeroUsize,
) -> Result<u64, ProposalRealizationBoundError> {
    canonical_source_width(action_id, width.get())
}

fn canonical_source_width<Width>(
    action_id: LnsOperatorId,
    width: Width,
) -> Result<u64, ProposalRealizationBoundError>
where
    Width: TryInto<u64>,
{
    width.try_into().map_err(|_conversion_error| {
        ProposalRealizationBoundError::SourceWidthExceedsU64 { action_id }
    })
}

/// Untrusted canonical evidence for one projected action.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProposalBoundProjectionRecord {
    /// Stable action identity.
    pub action_id: LnsOperatorId,
    /// Stable repair-configuration identity.
    pub repair_config_id: RepairConfigId,
    /// Effective maximum realized candidates after precedence resolution.
    pub max_candidates: u64,
}

/// Untrusted canonical projection evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProposalBoundProjectionEvidence {
    /// Registered action count.
    pub registered_action_count: u64,
    /// Registration-ordered action records.
    pub actions: Vec<ProposalBoundProjectionRecord>,
}

/// Stable validation failure for untrusted projection evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ProposalBoundProjectionWireError {
    /// The declared count does not match the record count.
    #[error("declared action count {declared} differs from actual {actual}")]
    ActionCountMismatch {
        /// Declared canonical count.
        declared: u64,
        /// Number of records present.
        actual: u64,
    },
    /// An action identity is empty.
    #[error("action identity at index {index} is empty")]
    EmptyActionIdentity {
        /// Registration-order record index.
        index: u64,
    },
    /// An action identity occurs more than once.
    #[error("duplicate action identity {action_id}")]
    DuplicateActionIdentity {
        /// Repeated stable action identity.
        action_id: LnsOperatorId,
    },
    /// A record has no stable repair-configuration identity.
    #[error("action {action_id} at index {index} has an empty repair-config identity")]
    EmptyRepairConfigIdentity {
        /// Registration-order record index.
        index: u64,
        /// Stable action identity.
        action_id: LnsOperatorId,
    },
    /// A projected maximum must be nonzero.
    #[error("action {action_id} has a zero repair-pool maximum")]
    ZeroMaximum {
        /// Stable action identity owning the invalid maximum.
        action_id: LnsOperatorId,
    },
}

impl ProposalBoundProjectionEvidence {
    /// Validates untrusted wire evidence without granting calculator authority.
    pub fn validate(&self) -> Result<(), ProposalBoundProjectionWireError> {
        let actual = u64::try_from(self.actions.len()).unwrap_or(u64::MAX);
        if actual != self.registered_action_count {
            return Err(ProposalBoundProjectionWireError::ActionCountMismatch {
                declared: self.registered_action_count,
                actual,
            });
        }
        let mut identities = BTreeSet::new();
        for (index, action) in self.actions.iter().enumerate() {
            if action.action_id.as_str().is_empty() {
                return Err(ProposalBoundProjectionWireError::EmptyActionIdentity {
                    index: u64::try_from(index).unwrap_or(u64::MAX),
                });
            }
            if !identities.insert(action.action_id.clone()) {
                return Err(ProposalBoundProjectionWireError::DuplicateActionIdentity {
                    action_id: action.action_id.clone(),
                });
            }
            if action.repair_config_id.as_str().is_empty() {
                return Err(
                    ProposalBoundProjectionWireError::EmptyRepairConfigIdentity {
                        index: u64::try_from(index).unwrap_or(u64::MAX),
                        action_id: action.action_id.clone(),
                    },
                );
            }
            if action.max_candidates == 0 {
                return Err(ProposalBoundProjectionWireError::ZeroMaximum {
                    action_id: action.action_id.clone(),
                });
            }
        }
        Ok(())
    }
}

pub(super) fn calculate_proposal_realization_bound(
    projection: &ProposalBoundProjection,
    options: &LnsOptions,
) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
    let (sum_widths, max_width) =
        projection
            .actions
            .iter()
            .try_fold((0_u64, 0_u64), |(sum, maximum), action| {
                Ok((
                    checked_add(sum, action.max_candidates)?,
                    maximum.max(action.max_candidates),
                ))
            })?;
    let schedule = super::super::archive::maximal_schedule(options);
    let ordinary = checked_mul(schedule.ordinary_iterations(), max_width)?;
    let startup = phase_total(
        schedule.startup_phases(),
        options.exploration.startup_iterations,
        options,
        sum_widths,
        max_width,
    )?;
    let restart = phase_total(
        schedule.restart_phases(),
        options.exploration.restart_iterations,
        options,
        sum_widths,
        max_width,
    )?;
    let max_realized_proposals = checked_add(checked_add(ordinary, startup)?, restart)?;
    let slot_count = u64::try_from(projection.actions.len()).map_err(|_error| {
        ProposalRealizationBoundError::ArithmeticOverflow {
            operation: ProposalBoundArithmeticOperation::Add,
            left: u64::MAX,
            right: 1,
        }
    })?;
    let ordinary_visits = checked_mul(schedule.ordinary_iterations(), slot_count)?;
    let startup_visits = operator_visit_phase_total(
        schedule.startup_phases(),
        options.exploration.startup_iterations,
        options,
        slot_count,
    )?;
    let restart_visits = operator_visit_phase_total(
        schedule.restart_phases(),
        options.exploration.restart_iterations,
        options,
        slot_count,
    )?;
    let max_operator_visits = checked_add(
        checked_add(ordinary_visits, startup_visits)?,
        restart_visits,
    )?;
    Ok(ProposalRealizationBound {
        max_realized_proposals,
        max_operator_visits,
    })
}

fn operator_visit_phase_total(
    phase_count: u64,
    continuation_budget: u64,
    options: &LnsOptions,
    slot_count: u64,
) -> Result<u64, ProposalRealizationBoundError> {
    if phase_count == 0 {
        return Ok(0);
    }
    let coverage = checked_mul(
        u64::from(options.exploration.effective_operator_repeat_attempts()),
        slot_count,
    )?;
    let continuations = if options.exploration.effective_max_sequence_depth() == 1 {
        0
    } else {
        checked_mul(continuation_budget, slot_count)?
    };
    checked_mul(phase_count, checked_add(coverage, continuations)?)
}

fn phase_total(
    phase_count: u64,
    continuation_budget: u64,
    options: &LnsOptions,
    sum_widths: u64,
    max_width: u64,
) -> Result<u64, ProposalRealizationBoundError> {
    if phase_count == 0 {
        return Ok(0);
    }
    let repeats = u64::from(options.exploration.effective_operator_repeat_attempts());
    let coverage = checked_mul(repeats, sum_widths)?;
    let continuations = if options.exploration.effective_max_sequence_depth() == 1 {
        0
    } else {
        checked_mul(continuation_budget, max_width)?
    };
    checked_mul(phase_count, checked_add(coverage, continuations)?)
}

fn checked_add(left: u64, right: u64) -> Result<u64, ProposalRealizationBoundError> {
    left.checked_add(right)
        .ok_or(ProposalRealizationBoundError::ArithmeticOverflow {
            operation: ProposalBoundArithmeticOperation::Add,
            left,
            right,
        })
}

fn checked_mul(left: u64, right: u64) -> Result<u64, ProposalRealizationBoundError> {
    left.checked_mul(right)
        .ok_or(ProposalRealizationBoundError::ArithmeticOverflow {
            operation: ProposalBoundArithmeticOperation::Multiply,
            left,
            right,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_conversion_overflow_is_distinct_from_arithmetic_overflow() {
        assert_eq!(
            canonical_source_width(LnsOperatorId::from("op:source-overflow"), u128::MAX),
            Err(ProposalRealizationBoundError::SourceWidthExceedsU64 {
                action_id: LnsOperatorId::from("op:source-overflow"),
            })
        );
    }
}
