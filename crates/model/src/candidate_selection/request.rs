// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! One consuming candidate-selection solve request and request-bound replay.

use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

use super::ValidatedCandidateModel;
use super::pool::CandidateSelectionPoolPolicy;
use super::{CandidateSelectionContradiction, CandidateSelectionContradictionReplayError};
use crate::CpSolveBudget;

/// Complete request for bounded candidate-pool retention.
///
/// Capacity and tie policy travel together so a backend cannot solve under
/// one pool contract and report under another.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct CandidateSelectionPoolRequest {
    capacity: NonZeroUsize,
    policy: CandidateSelectionPoolPolicy,
}

impl CandidateSelectionPoolRequest {
    /// Creates a pool request with a non-zero retained-solution capacity.
    #[must_use]
    pub const fn new(capacity: NonZeroUsize, policy: CandidateSelectionPoolPolicy) -> Self {
        Self { capacity, policy }
    }

    /// Returns the requested retained-solution capacity.
    #[must_use]
    pub const fn capacity(self) -> NonZeroUsize {
        self.capacity
    }

    /// Returns the equal-score retention policy.
    #[must_use]
    pub const fn policy(self) -> CandidateSelectionPoolPolicy {
        self.policy
    }
}

/// One owned, validated candidate-selection transaction.
///
/// The backend consumes this value, so support/preflight and solve cannot
/// receive different models, budgets, or pool requests.
#[derive(Debug)]
pub struct CandidateSelectionSolveRequest {
    model: ValidatedCandidateModel,
    budget: CpSolveBudget,
    pool: CandidateSelectionPoolRequest,
}

#[bon::bon]
impl CandidateSelectionSolveRequest {
    /// Builds one consuming request from its complete typed inputs.
    #[builder]
    pub fn new(
        model: ValidatedCandidateModel,
        budget: CpSolveBudget,
        #[builder(default = CandidateSelectionPoolRequest::new(
            NonZeroUsize::MIN,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder
        ))]
        pool: CandidateSelectionPoolRequest,
    ) -> Self {
        Self {
            model,
            budget,
            pool,
        }
    }

    /// Returns the validated model owned by this transaction.
    #[must_use]
    pub const fn model(&self) -> &ValidatedCandidateModel {
        &self.model
    }

    /// Returns the deterministic solve budget.
    #[must_use]
    pub const fn budget(&self) -> CpSolveBudget {
        self.budget
    }

    /// Returns the requested retained-solution capacity.
    #[must_use]
    pub const fn requested_solutions(&self) -> NonZeroUsize {
        self.pool.capacity()
    }

    /// Returns the equal-score retention policy for this pool.
    #[must_use]
    pub const fn pool_policy(&self) -> CandidateSelectionPoolPolicy {
        self.pool.policy()
    }

    /// Returns the complete bounded-pool request.
    #[must_use]
    pub const fn pool(&self) -> CandidateSelectionPoolRequest {
        self.pool
    }

    /// Consumes the request and transfers its validated model to a backend.
    #[must_use]
    pub fn into_model(self) -> ValidatedCandidateModel {
        self.model
    }

    /// Replays one retained contradiction against this exact validated request.
    pub fn replay_contradiction(
        &self,
        contradiction: &CandidateSelectionContradiction,
    ) -> Result<(), CandidateSelectionContradictionReplayError> {
        contradiction.bind_to(self.model.index())?.replay()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionProblem};

    #[test]
    fn request_and_backend_share_one_validated_model() {
        use crate::CandidateSelectionBackend as _;

        super::super::backend_index::CandidateSelectionIndex::reset_validation_passes();
        let problem =
            CandidateSelectionProblem::new("single-pass").with_item(CandidateSelectionItem::new(
                "item",
                vec![CandidateSelectionCandidate::new("candidate")],
            ));
        let model = ValidatedCandidateModel::new(&problem).expect("valid model");
        let request = CandidateSelectionSolveRequest::builder()
            .model(model)
            .budget(CpSolveBudget::unbounded())
            .build();
        let _outcome = crate::SmallCandidateSelectionBackend.solve_request(request);
        assert_eq!(
            super::super::backend_index::CandidateSelectionIndex::validation_passes(),
            1
        );
    }
}
