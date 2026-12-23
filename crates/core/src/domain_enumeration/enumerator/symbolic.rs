// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use thiserror::Error;

use super::{SymbolicBackendResult, SymbolicRequestRole};

/// Fail-closed symbolic role validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum SymbolicValidationError {
    /// Value proof cannot certify exhaustive tree coverage.
    #[error("value optimality is insufficient for exhaustive tree coverage")]
    ValueProofForTree,
    /// Backend returned no checked proof.
    #[error("symbolic backend result is not proof-complete")]
    Unproven,
}

/// Validates symbolic result role without interpreting domain semantics.
pub fn validate_symbolic_result(
    role: SymbolicRequestRole,
    result: SymbolicBackendResult,
) -> Result<SymbolicBackendResult, SymbolicValidationError> {
    match (role, result) {
        (SymbolicRequestRole::ValueOracle, SymbolicBackendResult::ValueOptimality(certificate)) => {
            Ok(SymbolicBackendResult::ValueOptimality(certificate))
        }
        (
            SymbolicRequestRole::ExhaustiveTree,
            SymbolicBackendResult::AllLegalAssignments(certificate),
        ) => Ok(SymbolicBackendResult::AllLegalAssignments(certificate)),
        (_, SymbolicBackendResult::Infeasibility(certificate)) => {
            Ok(SymbolicBackendResult::Infeasibility(certificate))
        }
        (SymbolicRequestRole::ExhaustiveTree, SymbolicBackendResult::ValueOptimality(_)) => {
            Err(SymbolicValidationError::ValueProofForTree)
        }
        (
            _,
            SymbolicBackendResult::Unknown
            | SymbolicBackendResult::Truncated
            | SymbolicBackendResult::AllLegalAssignments(_),
        ) => Err(SymbolicValidationError::Unproven),
    }
}
