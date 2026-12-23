// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared request admission, graph preparation, search and projection.

#[cfg(feature = "retention-study")]
use constraint_solver_model::AssignmentCoverageStudyMechanism;
use constraint_solver_model::{
    CandidateSelectionContradictionRetention, CandidateSelectionOutcome,
    CandidateSelectionSolveRequest, CandidateSelectionTerminalCause,
};

use super::{InferencePolicy, unsupported_objective, unsupported_tuple_objective};
use crate::{
    learning::{LearnedNogoodPolicy, LearnedNogoodStatistics},
    preparation::{PrepareOutcome, PreparedConflictGraph},
    report,
};

pub(super) fn solve_request_with_optional_mechanism(
    request: CandidateSelectionSolveRequest,
    policy: InferencePolicy,
    learning: LearnedNogoodPolicy,
    retention: CandidateSelectionContradictionRetention,
    #[cfg(feature = "retention-study")] mechanism: Option<AssignmentCoverageStudyMechanism>,
    #[cfg(not(feature = "retention-study"))] _mechanism: Option<()>,
    #[cfg(feature = "search-study")] mac_support: Option<
        &mut crate::mac_support_study::MacSupportWork,
    >,
) -> (CandidateSelectionOutcome, LearnedNogoodStatistics) {
    let budget = request.budget();
    let pool = request.pool();
    let admitted = {
        let context = report::ReportContext::builder()
            .index(request.model().index())
            .budget(budget)
            .pool(pool)
            .build();
        let index = context.index();
        // The admission itself is the check: `AdmittedBudget` has no
        // wall-clock case, so refusing here is what makes the engine unable to
        // meet one rather than having to invent a stop for it.
        let Some(admitted) = crate::engine::AdmittedBudget::admit(budget) else {
            return (
                report::unsupported_indexed(
                    &context,
                    "conflict-graph backend does not support wall-clock time budgets",
                    CandidateSelectionTerminalCause::UnsupportedBudget { budget },
                ),
                LearnedNogoodStatistics::default(),
            );
        };
        if let Some(tuple) = unsupported_tuple_objective(index) {
            return (
                report::unsupported_indexed(
                    &context,
                    "conflict-graph backend requires non-negative tuple cost contribution",
                    CandidateSelectionTerminalCause::NegativeTupleContribution {
                        cost: tuple.cost().clone(),
                    },
                ),
                LearnedNogoodStatistics::default(),
            );
        }
        if let Some(cost) = unsupported_objective(index) {
            let reason = format!(
                "conflict-graph backend requires non-negative unary cost contribution for {}",
                cost.feature
            );
            let cause = CandidateSelectionTerminalCause::NegativeUnaryContribution {
                candidate: cost.candidate.clone(),
                weight: cost.weight,
                value: cost.value,
            };
            return (
                report::unsupported_indexed(&context, reason, cause),
                LearnedNogoodStatistics::default(),
            );
        }
        admitted
    };
    let prepared = match PreparedConflictGraph::prepare(request.into_model().into_index()) {
        Ok(PrepareOutcome::Ready(graph)) => graph,
        Ok(PrepareOutcome::Infeasible(graph)) => {
            let context = report::ReportContext::builder()
                .index(&graph.index)
                .budget(budget)
                .pool(pool)
                .build();
            return (
                report::from_search(
                    &context,
                    crate::engine::SearchOutcome::exhausted(
                        constraint_solver_model::CandidateSelectionSearchWork::default(),
                    ),
                ),
                LearnedNogoodStatistics::default(),
            );
        }
        Err(error) => {
            return (
                report::preparation_error_pool(error, budget, pool),
                LearnedNogoodStatistics::default(),
            );
        }
    };
    let context = report::ReportContext::builder()
        .index(&prepared.index)
        .budget(budget)
        .pool(pool)
        .build();
    let base_search_options = crate::engine::SearchOptions::new(
        admitted,
        pool.capacity(),
        policy,
        learning,
        retention,
        pool.policy(),
    );
    #[cfg(feature = "retention-study")]
    let search_options = base_search_options.with_retention_mechanism(
        mechanism.unwrap_or(AssignmentCoverageStudyMechanism::Incremental),
    );
    #[cfg(not(feature = "retention-study"))]
    let search_options = base_search_options;
    let (search_outcome, learned) = run_search(
        &prepared,
        search_options,
        #[cfg(feature = "search-study")]
        mac_support,
    );
    (report::from_search(&context, search_outcome), learned)
}

fn run_search(
    prepared: &PreparedConflictGraph,
    options: crate::engine::SearchOptions,
    #[cfg(feature = "search-study")] mac_support: Option<
        &mut crate::mac_support_study::MacSupportWork,
    >,
) -> (crate::engine::SearchOutcome, LearnedNogoodStatistics) {
    #[cfg(feature = "search-study")]
    let mut outcome = mac_support.map_or_else(
        || crate::engine::solve(prepared, options),
        |work| crate::engine::solve_with_mac_support(prepared, options, work),
    );
    #[cfg(not(feature = "search-study"))]
    let mut outcome = crate::engine::solve(prepared, options);
    let learned = outcome.take_learned_statistics().project(&prepared.index);
    (outcome, learned)
}
