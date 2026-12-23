// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! One validated, interned candidate-selection value for backend consumers.

use super::{CandidateSelectionProblem, backend_index::CandidateSelectionIndex};
use crate::CandidateSelectionValidationError;

/// Owned validation boundary shared by support, preflight, and solve paths.
///
/// The value owns the validated dense index and its cloned canonical source
/// descriptors. Callers pass this value through backend stages instead of
/// rebuilding an index for every stage; no lifetime ties the model to a raw
/// caller-owned problem after construction.
#[derive(Debug)]
pub struct ValidatedCandidateModel {
    index: CandidateSelectionIndex,
}

impl ValidatedCandidateModel {
    /// Validates and interns a problem exactly once for this operation.
    pub fn new(
        problem: &CandidateSelectionProblem,
    ) -> Result<Self, CandidateSelectionValidationError> {
        Ok(Self {
            index: CandidateSelectionIndex::new(problem)?,
        })
    }

    /// Returns the immutable dense index consumed by backend stages.
    #[must_use]
    pub const fn index(&self) -> &CandidateSelectionIndex {
        &self.index
    }

    /// Returns the validated source problem.
    #[must_use]
    pub const fn problem(&self) -> &CandidateSelectionProblem {
        self.index.problem()
    }

    /// Consumes this validated model and transfers its owned index to a
    /// backend preparation boundary.
    #[must_use]
    pub fn into_index(self) -> CandidateSelectionIndex {
        self.index
    }
}

#[cfg(test)]
mod tests {
    use super::ValidatedCandidateModel;
    use crate::{CandidateSelectionProblem, CandidateSelectionValidationCause};

    #[test]
    fn empty_problem_identity_is_rejected_at_the_model_boundary() {
        let error = ValidatedCandidateModel::new(&CandidateSelectionProblem::new(""))
            .expect_err("empty identity must not produce a validated model");
        assert_eq!(
            error.validation_cause(),
            &CandidateSelectionValidationCause::EmptyProblemIdentity { byte_len: 0 }
        );
    }
}
