// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    LnsOperatorAction, ObjectiveComponentId, ValidatedObjectiveObservationContract,
    ValidatedObjectiveObservationSnapshot, objective_owner_keys,
};

use super::ObjectiveOwnerKey;

/// Exact `candidate - current` movement owned by every matching proposal identity.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OwnedObjectiveDelta {
    /// Component observed exactly once in the delta vector.
    pub component_id: ObjectiveComponentId,
    /// Candidate minus current normalized value; negative is improvement.
    pub delta: i64,
    /// Every declared owner matching the exact proposal action.
    pub matched_owners: Vec<ObjectiveOwnerKey>,
}

/// Typed attribution failure; malformed evidence is never silently omitted.
#[derive(Clone, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
pub enum ObjectiveAttributionError {
    /// Current snapshot is bound to another contract.
    #[error("current snapshot does not match the objective contract")]
    CurrentContractMismatch,
    /// Candidate snapshot is bound to another contract.
    #[error("candidate snapshot does not match the objective contract")]
    CandidateContractMismatch,
    /// Validated operands do not expose the same canonical component ledger.
    #[error("objective snapshots have different component ledgers")]
    ComponentLedgerMismatch,
    /// A component's exact subject set changed between operands.
    #[error("objective subjects changed for component {component_id:?}")]
    SubjectSetMismatch {
        /// Component with differing subjects.
        component_id: ObjectiveComponentId,
    },
    /// Candidate-minus-current subtraction does not fit in `i64`.
    #[error("objective delta overflowed for component {component_id:?}")]
    DeltaOverflow {
        /// Component whose delta overflowed.
        component_id: ObjectiveComponentId,
    },
}

/// Computes each owned component exactly once in canonical component order.
pub fn compute_owned_objective_deltas(
    contract: &ValidatedObjectiveObservationContract,
    current: &ValidatedObjectiveObservationSnapshot,
    candidate: &ValidatedObjectiveObservationSnapshot,
    action: &LnsOperatorAction,
) -> Result<Vec<OwnedObjectiveDelta>, ObjectiveAttributionError> {
    if current.contract_digest() != contract.digest() {
        return Err(ObjectiveAttributionError::CurrentContractMismatch);
    }
    if candidate.contract_digest() != contract.digest() {
        return Err(ObjectiveAttributionError::CandidateContractMismatch);
    }
    let proposal_keys = objective_owner_keys(action);
    let owner_index = contract.owner_index();
    let mut result = Vec::with_capacity(owner_index.owned_component_count());
    // Both operands validated against this contract's digest, so each ledger
    // is the contract catalog in canonical order and zips positionally with
    // the frozen per-contract owner index.
    for ((before, after), declared_owners) in current
        .snapshot()
        .observations
        .iter()
        .zip(&candidate.snapshot().observations)
        .zip(owner_index.owners_by_component_ordinal())
    {
        if before.component_id != after.component_id {
            return Err(ObjectiveAttributionError::ComponentLedgerMismatch);
        }
        if before.subjects != after.subjects {
            return Err(ObjectiveAttributionError::SubjectSetMismatch {
                component_id: before.component_id.clone(),
            });
        }
        let matched_owners = declared_owners
            .iter()
            .filter(|owner| proposal_keys.contains(*owner))
            .cloned()
            .collect::<Vec<_>>();
        if matched_owners.is_empty() {
            continue;
        }
        let delta =
            i64::try_from(i128::from(after.normalized_value) - i128::from(before.normalized_value))
                .map_err(|_conversion| ObjectiveAttributionError::DeltaOverflow {
                    component_id: before.component_id.clone(),
                })?;
        result.push(OwnedObjectiveDelta {
            component_id: before.component_id.clone(),
            delta,
            matched_owners,
        });
    }
    Ok(result)
}
