// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Public projection of typed preparation failures.

use constraint_solver_model::{
    CandidateSelectionOutcome, CandidateSelectionPoolRequest, CandidateSelectionResidualEvidence,
};

use super::{ReportContext, failure};
use crate::engine::SearchFailure;
use crate::preparation::{PrepareError, PrepareInvariant};

pub(crate) fn preparation_failure(
    context: &ReportContext<'_>,
    cause: PrepareInvariant,
) -> CandidateSelectionOutcome {
    let failure = match cause {
        PrepareInvariant::MissingItem { .. }
        | PrepareInvariant::CandidateOrdinal { .. }
        | PrepareInvariant::SharedItemKey { .. }
        | PrepareInvariant::MissingSingleton { .. } => {
            SearchFailure::InvariantViolation(crate::engine::SearchInvariant::Preparation(cause))
        }
    };
    let evidence = vec![failure::evidence(
        constraint_solver_model::CandidateSelectionBackendFailurePhase::Preparation,
        failure,
    )];
    let common = context.backend_failed_before_search();
    CandidateSelectionOutcome::unknown_without_solution_from_common()
        .problem(context.index().problem().name.as_str())
        .common(common)
        .residual_evidence(CandidateSelectionResidualEvidence::from_events(evidence))
        .call()
}

/// Exhaustively projects every typed preparation failure into a public pool
/// report without conflating internal defects with unsupported models.
pub(crate) fn preparation_error_pool(
    error: PrepareError,
    budget: constraint_solver_model::CpSolveBudget,
    pool: CandidateSelectionPoolRequest,
) -> CandidateSelectionOutcome {
    match error {
        PrepareError::InternalInvariant { index, cause } => {
            let context = ReportContext::builder()
                .index(&index)
                .budget(budget)
                .pool(pool)
                .build();
            preparation_failure(&context, cause)
        }
    }
}
